// From the end of hub-core/src/lib.rs, as it is there.
use serde::{Deserialize, Serialize};

/// A driver result: the JS drivers throw `Error(message)`; here the message is the `Err`.
pub type Res<T> = Result<T, String>;

/// Earbud levels (INZONE Buds): left, right and the case, each when the device reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Parts {
    pub left: Option<u8>,
    pub right: Option<u8>,
    #[serde(rename = "case")]
    pub case: Option<u8>,
}

/// One battery reading, as the drivers report it (`{ capacity, charging, voltageMv?, parts?, model? }`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    /// 0-100.
    pub capacity: u8,
    /// `None` when the device doesn't say (JS `charging: null`); the poller then infers it.
    pub charging: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voltage_mv: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Parts>,
    /// The device behind a dock or receiver, when its driver says which (the Razer Mouse Dock
    /// Pro's docked mouse, #336; upgrade-electron e726285). The card shows it under the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<Model>,
}

/// A device model name (`Reading::model`). Kept `Copy` like the rest of a reading: each distinct
/// name is stored once for the life of the app, and there are only a few (the mice a dock names).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model(&'static str);

impl Model {
    pub fn new(name: &str) -> Self {
        static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
        let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(known) = names.iter().find(|n| **n == name) {
            return Model(known);
        }
        let kept: &'static str = Box::leak(name.to_owned().into_boxed_str());
        names.push(kept);
        Model(kept)
    }

    pub fn as_str(&self) -> &'static str {
        self.0
    }
}

impl Serialize for Model {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for Model {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Model::new(&String::deserialize(d)?))
    }
}

impl Reading {
    /// A level with a known charging state.
    pub fn new(capacity: u8, charging: bool) -> Self {
        Reading { capacity, charging: Some(charging), voltage_mv: None, parts: None, model: None }
    }

    /// A level from a device that doesn't say whether it charges.
    pub fn level(capacity: u8) -> Self {
        Reading { capacity, charging: None, voltage_mv: None, parts: None, model: None }
    }

    pub fn with_voltage(mut self, mv: u32) -> Self {
        self.voltage_mv = Some(mv);
        self
    }
}
