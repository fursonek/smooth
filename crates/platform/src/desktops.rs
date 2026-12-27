//! Windows virtual desktops, read from the registry and queried via the public
//! `IVirtualDesktopManager` interface.
use crate::{keys, util, Post};
use std::cell::RefCell;
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{GUID, HSTRING};
use windows::Win32::Foundation::{CloseHandle, WAIT_FAILED};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_D, VK_F4, VK_LCONTROL, VK_LEFT, VK_LWIN, VK_RIGHT, VK_TAB};
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};

const ROOT: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Desktop {
    /// Uppercase braced GUID `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` (or `"default"`).
    pub id: String,
    /// Custom name set by the user in Windows, or empty if unnamed.
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Desktops {
    pub list: Vec<Desktop>,
    /// Index into `list` of the currently active desktop.
    pub active: usize,
}
impl Default for Desktops {
    fn default() -> Self {
        Self { list: vec![Desktop { id: "default".into(), name: String::new() }], active: 0 }
    }
}

fn format_guid_bytes(b: &[u8; 16]) -> String {
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    format!("{{{d1:08X}-{d2:04X}-{d3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}", b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15])
}

fn format_guid(g: GUID) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7]
    )
}

fn parse_guids(bytes: &[u8]) -> Vec<String> {
    bytes.as_chunks::<16>().0.iter().map(format_guid_bytes).collect()
}

fn active_index(ids: &[String], current: Option<&str>) -> usize {
    current.and_then(|cur| ids.iter().position(|id| id == cur)).unwrap_or(0)
}

/// Read the current virtual desktop list, custom names, and active index from the registry.
pub fn snapshot() -> Desktops {
    let ids = util::reg_bytes(HKEY_CURRENT_USER, ROOT, "VirtualDesktopIDs").map(|b| parse_guids(&b)).unwrap_or_default();
    if ids.is_empty() {
        return Desktops::default();
    }
    let cur = util::reg_bytes(HKEY_CURRENT_USER, ROOT, "CurrentVirtualDesktop").and_then(|b| <[u8; 16]>::try_from(b).ok()).map(|b| format_guid_bytes(&b));
    let active = active_index(&ids, cur.as_deref());
    let list = ids
        .into_iter()
        .map(|id| {
            let name = util::reg_text(HKEY_CURRENT_USER, &format!("{ROOT}\\Desktops\\{id}"), "Name").map(|s| s.trim().to_string()).unwrap_or_default();
            Desktop { id, name }
        })
        .collect();
    Desktops { list, active }
}

/// Reports the current desktops immediately and on every registry change, sleeping in between.
pub fn watch(post: Post<Desktops>) {
    util::thread("desktops", move || unsafe {
        let mut last = snapshot();
        post(last.clone());
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(ROOT), None, KEY_NOTIFY | KEY_READ, &mut k).is_err() {
            return;
        }
        let Ok(e) = CreateEventW(None, false, false, None) else {
            let _ = RegCloseKey(k);
            return;
        };
        loop {
            if RegNotifyChangeKeyValue(k, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, Some(e), true).is_err() {
                break;
            }
            let now = snapshot();
            if now != last {
                last = now.clone();
                post(now);
            }
            if WaitForSingleObject(e, INFINITE) == WAIT_FAILED {
                break;
            }
        }
        let _ = CloseHandle(e);
        let _ = RegCloseKey(k);
    });
}

/// Look up which virtual desktop owns a window, using the public `IVirtualDesktopManager`.
pub fn window_desktop_id(hwnd: isize) -> Option<String> {
    thread_local! {
        static MGR: RefCell<Option<IVirtualDesktopManager>> = const { RefCell::new(None) };
    }
    MGR.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER) }.ok();
        }
        let mgr = slot.as_ref()?;
        let guid = unsafe { mgr.GetWindowDesktopId(util::hwnd(hwnd)) }.ok()?;
        if guid == GUID::zeroed() {
            return None;
        }
        Some(format_guid(guid))
    })
}

/// Switch left (`delta < 0`) or right (`delta > 0`) by `|delta|` desktops.
pub fn switch_by(delta: isize) {
    static SWITCH_LOCK: Mutex<()> = Mutex::new(());
    if delta == 0 {
        return;
    }
    let steps = delta.unsigned_abs();
    let arrow = if delta > 0 { VK_RIGHT } else { VK_LEFT };
    if steps == 1 {
        let _g = SWITCH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        keys::send_keys(&[(VK_LCONTROL, false), (VK_LWIN, false), (arrow, false), (arrow, true), (VK_LWIN, true), (VK_LCONTROL, true)]);
        return;
    }
    util::thread("desktop-switch", move || {
        let _g = SWITCH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        keys::send_keys(&[(VK_LCONTROL, false), (VK_LWIN, false)]);
        for i in 0..steps {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
            keys::send_keys(&[(arrow, false), (arrow, true)]);
        }
        keys::send_keys(&[(VK_LWIN, true), (VK_LCONTROL, true)]);
    });
}

pub fn add() {
    keys::send_keys(&[(VK_LCONTROL, false), (VK_LWIN, false), (VK_D, false), (VK_D, true), (VK_LWIN, true), (VK_LCONTROL, true)]);
}

pub fn close() {
    keys::send_keys(&[(VK_LCONTROL, false), (VK_LWIN, false), (VK_F4, false), (VK_F4, true), (VK_LWIN, true), (VK_LCONTROL, true)]);
}

pub fn task_view() {
    keys::send_keys(&[(VK_LWIN, false), (VK_TAB, false), (VK_TAB, true), (VK_LWIN, true)]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_parses_windows_guid_bytes() {
        let raw: [u8; 16] = [0xE9, 0x7D, 0xC4, 0x1E, 0xD0, 0x7F, 0x08, 0x49, 0xBB, 0x01, 0x0D, 0x64, 0xAB, 0x0A, 0xFC, 0x7A];
        assert_eq!(format_guid_bytes(&raw), "{1EC47DE9-7FD0-4908-BB01-0D64AB0AFC7A}");
        let mut two = Vec::from(raw);
        two.extend_from_slice(&[0x40, 0x21, 0x34, 0xC8, 0xF0, 0x4C, 0xD0, 0x47, 0xA2, 0xB2, 0x6C, 0xA1, 0x17, 0x0E, 0xB8, 0x86]);
        two.extend_from_slice(&[0xAA, 0xBB]);
        let parsed = parse_guids(&two);
        assert_eq!(parsed, vec!["{1EC47DE9-7FD0-4908-BB01-0D64AB0AFC7A}".to_string(), "{C8342140-4CF0-47D0-A2B2-6CA1170EB886}".to_string()]);
        assert_eq!(active_index(&parsed, Some("{C8342140-4CF0-47D0-A2B2-6CA1170EB886}")), 1);
        assert_eq!(active_index(&parsed, Some("{00000000-0000-0000-0000-000000000000}")), 0);
        assert_eq!(active_index(&parsed, None), 0);
    }

    #[test]
    fn formats_guid_struct() {
        let g = GUID::from_u128(0x1ec47de9_7fd0_4908_bb01_0d64ab0afc7a);
        assert_eq!(format_guid(g), "{1EC47DE9-7FD0-4908-BB01-0D64AB0AFC7A}");
    }
}
