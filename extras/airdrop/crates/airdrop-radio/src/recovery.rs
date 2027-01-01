// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Persistent recovery snapshot so a crashed takeover can cleanly hand back the Wi-Fi card.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoverySnapshot {
    pub instance_id: String,
    pub hardware_id: String,
    pub vendor_inf: String,
    pub previous_wifi_profile: Option<String>,
}

pub fn recovery_path() -> PathBuf {
    // Never consume the legacy user-writable recovery snapshot as SYSTEM.
    if std::env::current_exe().is_ok_and(|p| p == std::path::Path::new(r"C:\Program Files\SmoothAirDrop\airdrop-send.exe")) {
        return PathBuf::from(r"C:\Program Files\SmoothAirDrop\recovery.json");
    }
    let base = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    base.join("nekodrop-send").join("recovery.json")
}

pub fn save(snap: &RecoverySnapshot) {
    let path = recovery_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(snap) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, &bytes).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}

pub fn load() -> Option<RecoverySnapshot> {
    let raw = fs::read(recovery_path()).ok()?;
    serde_json::from_slice(&raw).ok()
}

pub fn clear() {
    let _ = fs::remove_file(recovery_path());
}
