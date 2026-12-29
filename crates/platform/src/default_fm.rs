//! Optional, reversible user-level (`HKCU\Software\Classes`) registration to make
//! Smooth File Explorer the handler for supported Directory/Drive shell open actions.
//!
//! Safety guarantees:
//! - Never modifies `HKLM`, never replaces `explorer.exe`, never disables the Windows shell.
//! - Never enabled automatically; callers must explicitly ask after user confirmation.
//! - Saves previous `HKCU` values to `%LOCALAPPDATA%\Smooth\default_fm_backup.json` before
//!   writing anything, and restores/removes only Smooth's own entries on disable.
//! - Documents clearly that `Win+E`, OS common file dialogs, and protected shell namespaces
//!   (Control Panel, This PC, Recycle Bin) continue using Windows Explorer.
use crate::util::{data_dir, reg_delete, reg_set_text, reg_text};
use std::fs;
use std::path::PathBuf;
use windows::core::HSTRING;
use windows::Win32::System::Registry::{RegDeleteKeyW, HKEY_CURRENT_USER};

const DIR_OPEN: &str = r"Software\Classes\Directory\shell\open";
const DIR_OPEN_CMD: &str = r"Software\Classes\Directory\shell\open\command";
const DRIVE_OPEN: &str = r"Software\Classes\Drive\shell\open";
const DRIVE_OPEN_CMD: &str = r"Software\Classes\Drive\shell\open\command";

fn backup_path() -> PathBuf {
    data_dir().join("default_fm_backup.json")
}

/// Returns `true` if Smooth's `--files` command is currently registered in `HKCU`.
pub fn is_enabled() -> bool {
    reg_text(HKEY_CURRENT_USER, DIR_OPEN_CMD, "")
        .is_some_and(|v| v.to_lowercase().contains("smooth") && v.to_lowercase().contains("--files"))
}

/// Register Smooth File Explorer for user-level Directory and Drive `open` verbs.
/// Saves the previous values first so `disable()` restores them accurately.
pub fn enable(exe_path: &str) -> Result<(), String> {
    let cmd = format!("\"{exe_path}\" --files \"%1\"");
    if !backup_path().exists() {
        let backup = serde_json::json!({
            "dir_shell_default": reg_text(HKEY_CURRENT_USER, r"Software\Classes\Directory\shell", ""),
            "dir_open_cmd": reg_text(HKEY_CURRENT_USER, DIR_OPEN_CMD, ""),
            "drive_shell_default": reg_text(HKEY_CURRENT_USER, r"Software\Classes\Drive\shell", ""),
            "drive_open_cmd": reg_text(HKEY_CURRENT_USER, DRIVE_OPEN_CMD, ""),
        });
        let _ = fs::create_dir_all(data_dir());
        let json = serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?;
        fs::write(backup_path(), json).map_err(|e| e.to_string())?;
    }

    reg_set_text(HKEY_CURRENT_USER, r"Software\Classes\Directory\shell", "", "open")
        .map_err(|e| e.message())?;
    reg_set_text(HKEY_CURRENT_USER, DIR_OPEN, "", "Open with Smooth File Explorer")
        .map_err(|e| e.message())?;
    reg_set_text(HKEY_CURRENT_USER, DIR_OPEN_CMD, "", &cmd)
        .map_err(|e| e.message())?;

    reg_set_text(HKEY_CURRENT_USER, r"Software\Classes\Drive\shell", "", "open")
        .map_err(|e| e.message())?;
    reg_set_text(HKEY_CURRENT_USER, DRIVE_OPEN, "", "Open with Smooth File Explorer")
        .map_err(|e| e.message())?;
    reg_set_text(HKEY_CURRENT_USER, DRIVE_OPEN_CMD, "", &cmd)
        .map_err(|e| e.message())?;

    Ok(())
}

/// Restore the previously backed-up `HKCU` values and remove Smooth's own entries.
pub fn disable() -> Result<(), String> {
    let v: serde_json::Value = fs::read_to_string(backup_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(serde_json::Value::Null);
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).map(String::from);

    restore_key_value(r"Software\Classes\Directory\shell", get("dir_shell_default"));
    restore_cmd(DIR_OPEN_CMD, DIR_OPEN, get("dir_open_cmd"));
    restore_key_value(r"Software\Classes\Drive\shell", get("drive_shell_default"));
    restore_cmd(DRIVE_OPEN_CMD, DRIVE_OPEN, get("drive_open_cmd"));

    let _ = fs::remove_file(backup_path());
    Ok(())
}

fn restore_key_value(subkey: &str, prev: Option<String>) {
    match prev {
        Some(v) => {
            let _ = reg_set_text(HKEY_CURRENT_USER, subkey, "", &v);
        }
        None => {
            reg_delete(HKEY_CURRENT_USER, subkey, "");
        }
    }
}

fn restore_cmd(cmd_key: &str, parent_key: &str, prev: Option<String>) {
    match prev {
        Some(v) => {
            let _ = reg_set_text(HKEY_CURRENT_USER, cmd_key, "", &v);
        }
        None => {
            unsafe {
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(cmd_key));
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(parent_key));
            }
        }
    }
}
