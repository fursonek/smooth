// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Runtime asset discovery for `nekodrop-radio*.exe`, `awdld.exe`, and `wintun.dll`.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct RuntimeAssets {
    pub root: PathBuf,
    pub radio_dir: PathBuf,
    pub awdld: PathBuf,
    pub wintun: PathBuf,
}

impl RuntimeAssets {
    pub fn radio_exe(&self, exe_name: &str) -> Option<PathBuf> {
        let p = self.radio_dir.join(exe_name);
        p.is_file().then_some(p)
    }

    pub fn discover(explicit_dir: Option<&Path>) -> Result<Self, String> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(p) = explicit_dir {
            candidates.push(p.to_path_buf());
        }
        if let Some(env_dir) = std::env::var_os("NEKODROP_RUNTIME_DIR") {
            candidates.push(PathBuf::from(env_dir));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.to_path_buf());
            }
        }
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            candidates.push(PathBuf::from(pf).join("nekodrop"));
        }

        for root in candidates {
            let radio_dir = root.join("radio");
            let awdld = root.join("awdl").join("awdld.exe");
            let wintun = root.join("awdl").join("wintun.dll");
            let has_radio_exe = std::fs::read_dir(&radio_dir).ok().is_some_and(|entries| {
                entries.flatten().any(|entry| {
                    let name = entry.file_name();
                    let s = name.to_string_lossy().to_ascii_lowercase();
                    s.starts_with("nekodrop-radio") && s.ends_with(".exe") && entry.path().is_file()
                })
            });
            if has_radio_exe && awdld.is_file() && wintun.is_file() {
                return Ok(Self {
                    root,
                    radio_dir,
                    awdld,
                    wintun,
                });
            }
        }

        Err("Missing NekoDrop radio backend, awdld or Wintun runtime".into())
    }
}
