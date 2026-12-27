//! Readings from BatteryHub's versioned snapshot and single-poll JSON output.
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeviceKind {
    Mouse,
    Touchpad,
    Headset,
    Keyboard,
    Gamepad,
    Phone,
    Speaker,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peripheral {
    pub name: String,
    pub kind: DeviceKind,
    pub percent: Option<u8>,
    pub level: String,
    pub detail: String,
    pub charging: bool,
    pub live: bool,
}

impl Peripheral {
    /// Display text for the battery level, preferring coarse text over illustrative numbers.
    pub fn level_label(&self) -> Option<String> {
        let level = self.level.trim();
        if !level.is_empty() {
            return Some(level.to_string());
        }
        self.percent.map(crate::i18n::percent)
    }
}

#[derive(Deserialize)]
struct Snapshot {
    version: u32,
    devices: Vec<Reading>,
}

#[derive(Deserialize)]
struct Reading {
    name: String,
    #[serde(default)]
    kind: DeviceKind,
    percent: Option<i64>,
    #[serde(default, alias = "levelText")]
    level: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    charging: bool,
    #[serde(default)]
    asleep: bool,
    connected: Option<bool>,
    live: Option<bool>,
}

pub fn snapshot(json: &[u8]) -> Option<Vec<Peripheral>> {
    let snapshot: Snapshot = serde_json::from_slice(json).ok()?;
    (snapshot.version == 1).then(|| readings(snapshot.devices))
}

pub fn poll(json: &[u8]) -> Option<Vec<Peripheral>> {
    Some(readings(serde_json::from_slice(json).ok()?))
}

fn readings(devices: Vec<Reading>) -> Vec<Peripheral> {
    devices
        .into_iter()
        .filter_map(|d| {
            let percent = d.percent.and_then(|p| u8::try_from(p).ok()).filter(|p| *p <= 100);
            let live = d.connected.unwrap_or(true) && !d.asleep && (d.live.unwrap_or(true) || (percent.is_none() && d.charging));
            let charging = live && d.charging;
            let detail = if live { d.detail } else { String::new() };
            let level = d.level.trim().to_string();
            if d.name.trim().is_empty() || (percent.is_none() && level.is_empty() && detail.is_empty() && !charging) {
                return None;
            }
            Some(Peripheral { name: d.name, kind: d.kind, percent, level, detail, charging, live })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_keeps_last_known_level_without_live_charging() {
        let json = br#"{"version":1,"devices":[
            {"name":"Mouse","kind":"mouse","percent":81,"connected":true,"live":false,"charging":true},
            {"name":"Controller","percent":-1,"levelText":"Full","live":true},
            {"name":"Headset","percent":-1,"live":false,"charging":true}
        ]}"#;
        let devices = snapshot(json).unwrap();
        assert_eq!(devices[0], Peripheral { name: "Mouse".into(), kind: DeviceKind::Mouse, percent: Some(81), ..Default::default() });
        assert_eq!(devices[1].level, "Full");
        assert!(devices[1].live);
        assert!(devices[2].charging && devices[2].percent.is_none());
        assert!(snapshot(br#"{"version":2,"devices":[]}"#).is_none());
    }

    #[test]
    fn one_shot_keeps_low_and_multi_battery_readings() {
        let json = br#"[
            {"name":"Earbuds","kind":"headset","percent":0,"detail":"L 0%, R 82%","charging":true,"connected":true},
            {"name":"Unreported","percent":255},
            {"name":"Charging only","percent":-1,"charging":true},
            {"name":"Sleeping","kind":"future-device","percent":53,"asleep":true}
        ]"#;
        let devices = poll(json).unwrap();
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].percent, Some(0));
        assert_eq!(devices[0].kind, DeviceKind::Headset);
        assert_eq!(devices[0].detail, "L 0%, R 82%");
        assert!(devices[0].charging);
        assert!(devices[1].charging && devices[1].percent.is_none());
        assert!(!devices[2].live);
        assert_eq!(devices[2].kind, DeviceKind::Other);
        assert!(poll(b"[]").unwrap().is_empty());
        assert!(poll(b"bad JSON").is_none());
    }

    #[test]
    fn level_label_prefers_nonempty_text_over_illustrative_percent() {
        let medium = Peripheral { name: "Xbox".into(), kind: DeviceKind::Gamepad, percent: Some(60), level: "Medium".into(), live: true, ..Default::default() };
        let empty = Peripheral { name: "Xbox".into(), kind: DeviceKind::Gamepad, percent: Some(5), level: "Empty".into(), live: true, ..Default::default() };
        let numeric = Peripheral { name: "Mouse".into(), kind: DeviceKind::Mouse, percent: Some(81), level: "   ".into(), live: true, ..Default::default() };
        let detail_only = Peripheral { name: "Earbuds".into(), kind: DeviceKind::Headset, detail: "L 40%, R 80%".into(), live: true, ..Default::default() };
        assert_eq!(medium.level_label().as_deref(), Some("Medium"));
        assert_eq!(empty.level_label().as_deref(), Some("Empty"));
        assert_eq!(numeric.level_label().as_deref(), Some("81%"));
        assert_eq!(detail_only.level_label(), None);

        let devices = poll(br#"[{"name":"Blank","percent":-1,"levelText":"   "},{"name":"Trimmed","percent":60,"levelText":" Medium "}]"#).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].level, "Medium");
        assert_eq!(devices[0].percent, Some(60));
    }
}
