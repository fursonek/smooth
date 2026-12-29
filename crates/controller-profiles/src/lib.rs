//! Controller profiles (Standard, Driving, and user-created custom layouts)
//! with validation, safe template duplication, and schema migration.

use controller_core::{ControlTarget, SensorCalibration, SteeringConfig, StickConfig, TriggerConfig};
use controller_layout::{ControllerLayout, Orientation};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PROFILE_SCHEMA_VERSION: u32 = 1;
pub const STANDARD_PROFILE_ID: &str = "builtin.standard";
pub const DRIVING_PROFILE_ID: &str = "builtin.driving";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    Standard,
    Driving,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControllerProfile {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub kind: ProfileKind,
    #[serde(default)]
    pub built_in: bool,
    pub layout: ControllerLayout,
    pub left_stick: StickConfig,
    pub right_stick: StickConfig,
    pub left_trigger: TriggerConfig,
    pub right_trigger: TriggerConfig,
    pub steering: SteeringConfig,
    #[serde(default)]
    pub calibration: SensorCalibration,
    /// Optional per-element target remapping overrides (`element_id -> ControlTarget`).
    #[serde(default)]
    pub mappings: BTreeMap<String, ControlTarget>,
    /// Target input send rate in Hz (`60..=120`).
    #[serde(default = "default_tick_hz")]
    pub tick_hz: u16,
    #[serde(default)]
    pub haptics: bool,
}

fn default_tick_hz() -> u16 {
    60
}

impl ControllerProfile {
    /// Built-in Standard Xbox-style controller template.
    pub fn standard() -> Self {
        Self {
            schema_version: PROFILE_SCHEMA_VERSION,
            id: STANDARD_PROFILE_ID.into(),
            name: "Standard Controller".into(),
            kind: ProfileKind::Standard,
            built_in: true,
            layout: ControllerLayout::standard_xbox(),
            left_stick: StickConfig::default(),
            right_stick: StickConfig::default(),
            left_trigger: TriggerConfig::default(),
            right_trigger: TriggerConfig::default(),
            steering: SteeringConfig::default(),
            calibration: SensorCalibration::default(),
            mappings: BTreeMap::new(),
            tick_hz: 60,
            haptics: true,
        }
    }

    /// Built-in Driving / Racing controller template (steering wheel + dual analog pedals).
    pub fn driving() -> Self {
        Self {
            schema_version: PROFILE_SCHEMA_VERSION,
            id: DRIVING_PROFILE_ID.into(),
            name: "Driving Controller".into(),
            kind: ProfileKind::Driving,
            built_in: true,
            layout: ControllerLayout::driving_racing(),
            left_stick: StickConfig::default(),
            right_stick: StickConfig { deadzone: 0.1, ..StickConfig::default() },
            left_trigger: TriggerConfig { deadzone: 0.02, outer_deadzone: 0.96, sensitivity: 1.0, curve: controller_core::ResponseCurve::SCurve },
            right_trigger: TriggerConfig { deadzone: 0.02, outer_deadzone: 0.96, sensitivity: 1.0, curve: controller_core::ResponseCurve::SCurve },
            steering: SteeringConfig::default(),
            calibration: SensorCalibration::default(),
            mappings: BTreeMap::new(),
            tick_hz: 60,
            haptics: true,
        }
    }

    /// Creates a blank custom controller profile.
    pub fn custom_blank(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            schema_version: PROFILE_SCHEMA_VERSION,
            id: id.into(),
            name: name.into(),
            kind: ProfileKind::Custom,
            built_in: false,
            layout: ControllerLayout::blank(Orientation::Landscape),
            left_stick: StickConfig::default(),
            right_stick: StickConfig::default(),
            left_trigger: TriggerConfig::default(),
            right_trigger: TriggerConfig::default(),
            steering: SteeringConfig::default(),
            calibration: SensorCalibration::default(),
            mappings: BTreeMap::new(),
            tick_hz: 60,
            haptics: true,
        }
    }

    /// Duplicates a template safely into a new editable custom profile without mutating the source.
    pub fn duplicate_as_custom(&self, new_id: impl Into<String>, new_name: impl Into<String>) -> Self {
        let mut copy = self.clone();
        copy.id = new_id.into();
        copy.name = new_name.into();
        copy.kind = ProfileKind::Custom;
        copy.built_in = false;
        copy
    }

    /// Resolves the active `ControlTarget` for an element, respecting user remappings.
    pub fn resolve_target(&self, element_id: &str, default_target: ControlTarget) -> ControlTarget {
        self.mappings.get(element_id).copied().unwrap_or(default_target)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version == 0 || self.schema_version > PROFILE_SCHEMA_VERSION {
            return Err(format!("unsupported profile schema version {}", self.schema_version));
        }
        if self.id.trim().is_empty() {
            return Err("profile id cannot be empty".into());
        }
        if self.name.trim().is_empty() {
            return Err("profile name cannot be empty".into());
        }
        if !(60..=120).contains(&self.tick_hz) {
            return Err(format!("tick_hz {} must be between 60 and 120", self.tick_hz));
        }
        self.layout.validate()
    }

    /// Parses a profile JSON document and migrates older schemas forward.
    pub fn from_json_migrated(raw: &str) -> Result<Self, String> {
        let mut value: serde_json::Value = serde_json::from_str(raw).map_err(|e| format!("invalid profile json: {e}"))?;
        let ver = value.get("schema_version").and_then(|v| v.as_u64()).unwrap_or(0);
        if ver == 0 {
            if let Some(obj) = value.as_object_mut() {
                obj.insert("schema_version".into(), serde_json::json!(PROFILE_SCHEMA_VERSION));
                obj.entry("tick_hz").or_insert_with(|| serde_json::json!(60));
                obj.entry("haptics").or_insert_with(|| serde_json::json!(true));
            }
        }
        let profile: Self = serde_json::from_value(value).map_err(|e| format!("profile decode failed: {e}"))?;
        profile.validate()?;
        Ok(profile)
    }
}

/// Manages built-in templates plus user custom profiles. Built-in templates cannot be overwritten.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProfileStore {
    pub schema_version: u32,
    pub active_id: String,
    pub custom: Vec<ControllerProfile>,
}

impl Default for ProfileStore {
    fn default() -> Self {
        Self { schema_version: PROFILE_SCHEMA_VERSION, active_id: STANDARD_PROFILE_ID.into(), custom: Vec::new() }
    }
}

impl ProfileStore {
    pub fn all_profiles(&self) -> Vec<ControllerProfile> {
        let mut out = vec![ControllerProfile::standard(), ControllerProfile::driving()];
        out.extend(self.custom.iter().cloned());
        out
    }

    pub fn active(&self) -> ControllerProfile {
        self.find(&self.active_id).unwrap_or_else(ControllerProfile::standard)
    }

    pub fn find(&self, id: &str) -> Option<ControllerProfile> {
        match id {
            STANDARD_PROFILE_ID => Some(ControllerProfile::standard()),
            DRIVING_PROFILE_ID => Some(ControllerProfile::driving()),
            _ => self.custom.iter().find(|p| p.id == id).cloned(),
        }
    }

    /// Saves a custom profile. Rejects overwriting built-in template IDs.
    pub fn save_custom(&mut self, profile: ControllerProfile) -> Result<(), String> {
        if profile.built_in || profile.id == STANDARD_PROFILE_ID || profile.id == DRIVING_PROFILE_ID {
            return Err("built-in templates cannot be overwritten; duplicate first".into());
        }
        profile.validate()?;
        if let Some(slot) = self.custom.iter_mut().find(|p| p.id == profile.id) {
            *slot = profile;
        } else {
            self.custom.push(profile);
        }
        Ok(())
    }

    pub fn delete_custom(&mut self, id: &str) -> bool {
        if id == STANDARD_PROFILE_ID || id == DRIVING_PROFILE_ID {
            return false;
        }
        let before = self.custom.len();
        self.custom.retain(|p| p.id != id);
        if self.active_id == id {
            self.active_id = STANDARD_PROFILE_ID.into();
        }
        self.custom.len() < before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_profiles_validate_and_protect_templates() {
        let mut store = ProfileStore::default();
        assert!(ControllerProfile::standard().validate().is_ok());
        assert!(ControllerProfile::driving().validate().is_ok());
        assert!(store.save_custom(ControllerProfile::standard()).is_err());

        let custom = ControllerProfile::driving().duplicate_as_custom("custom.forza", "Forza Custom");
        store.save_custom(custom).unwrap();
        assert!(store.find("custom.forza").is_some());
        assert!(store.delete_custom("custom.forza"));
        assert!(!store.delete_custom(STANDARD_PROFILE_ID));
    }

    #[test]
    fn schema_zero_migrates_cleanly() {
        let mut v = serde_json::to_value(ControllerProfile::standard()).unwrap();
        v.as_object_mut().unwrap().remove("schema_version");
        v.as_object_mut().unwrap().remove("tick_hz");
        let raw = serde_json::to_string(&v).unwrap();
        let migrated = ControllerProfile::from_json_migrated(&raw).unwrap();
        assert_eq!(migrated.schema_version, PROFILE_SCHEMA_VERSION);
        assert_eq!(migrated.tick_hz, 60);
    }
}
