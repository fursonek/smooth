//! Windows keyboard profiles and the thread that actually owns the focused control.
use crate::util::{hwnd, id, reg_bytes, reg_keys, reg_text, reg_u32, text};
use smooth_core::layoutdock::{catalog, ordered, Layout};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER as USER, HKEY_LOCAL_MACHINE as MACHINE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Same encoding as LayoutDock's INI: virtual key below, MOD_* flags above.
pub fn valid_shortcut(binding: u32) -> bool {
    if matches!(binding, 0 | crate::keys::ALT_SHIFT | crate::keys::CAPS) {
        return true;
    }
    let k = VIRTUAL_KEY(binding as u16);
    let mods = binding >> 16;
    if mods > 15 || !(8..=254).contains(&k.0) || modifier(k) || matches!(k, VK_F12 | VK_PACKET | VK_PROCESSKEY | VK_ESCAPE) {
        return false;
    }
    if k == VK_DELETE && mods & 3 == 3 || k == VK_L && mods & MOD_WIN.0 != 0 {
        return false;
    }
    mods & (MOD_CONTROL.0 | MOD_ALT.0 | MOD_WIN.0) != 0 || matches!(k, VK_CAPITAL | VK_SCROLL | VK_PAUSE) || (VK_F1.0..=VK_F24.0).contains(&k.0)
}

pub fn modifier(k: VIRTUAL_KEY) -> bool {
    matches!(k, VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_MENU | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN)
}

pub fn shortcut_name(binding: u32) -> String {
    let mut parts = Vec::new();
    for (flag, name) in [(MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Win")] {
        if (binding >> 16) & flag.0 != 0 {
            parts.push(name.to_owned());
        }
    }
    let vk = binding & 0xffff;
    if vk != 0 {
        let scan = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX) };
        let mut buf = [0; 64];
        let bits = ((scan & 255) << 16) | if scan > 255 { 1 << 24 } else { 0 };
        unsafe { GetKeyNameTextW(bits as i32, &mut buf) };
        parts.push(match vk {
            0x30..=0x39 | 0x41..=0x5a => (vk as u8 as char).to_string(),
            crate::keys::CAPS => "CapsLock".into(),
            _ if buf[0] == 0 => format!("VK {vk}"),
            _ => text(&buf),
        });
    }
    parts.join(" + ")
}

pub fn standalone() -> bool {
    unsafe { FindWindowW(w!("LayoutDock.Controller.v1"), None).is_ok() }
}

pub fn loaded() -> Vec<isize> {
    let mut ids = vec![];
    for _ in 0..3 {
        let count = unsafe { GetKeyboardLayoutList(None) };
        if count <= 0 {
            break;
        }
        let mut handles = vec![HKL::default(); count as usize];
        let n = unsafe { GetKeyboardLayoutList(Some(&mut handles)) };
        ids.clear();
        for h in handles.iter().take(n.max(0) as usize) {
            let id = h.0 as isize;
            if id != 0 && !ids.contains(&id) {
                ids.push(id);
            }
        }
        if unsafe { GetKeyboardLayoutList(None) } <= count {
            break;
        }
    }
    ids
}

/// The switcher stores its order separately from the order in which keyboards were loaded.
fn preferences() -> Vec<(u16, Vec<u32>)> {
    const SORT: &str = r"Software\Microsoft\CTF\SortOrder";
    let mut languages: Vec<_> = (0..).map_while(|i| reg_text(USER, &format!(r"{SORT}\Language"), &format!("{i:08x}"))).filter_map(|s| u16::from_str_radix(&s, 16).ok()).collect();
    if languages.is_empty() {
        if let Some(bytes) = reg_bytes(USER, r"Control Panel\International\User Profile", "Languages") {
            let tags: Vec<_> = bytes.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
            for tag in tags.split(|c| *c == 0).filter(|t| !t.is_empty()) {
                let mut name = [0u16; 85];
                if unsafe { ResolveLocaleName(&HSTRING::from(String::from_utf16_lossy(tag)), Some(&mut name)) } > 0 {
                    languages.push(unsafe { LocaleNameToLCID(PCWSTR(name.as_ptr()), 0) } as u16);
                }
            }
        }
    }
    languages
        .into_iter()
        .map(|lang| {
            let base = format!(r"{SORT}\AssemblyItem\0x{lang:08x}\{{34745C63-B2F0-4784-8B67-5E12C8701A31}}");
            let mut keys = reg_keys(USER, &base);
            keys.sort();
            let variants = keys.iter().filter_map(|k| reg_u32(USER, &format!(r"{base}\{k}"), "KeyboardLayout")).collect();
            (lang, variants)
        })
        .collect()
}

fn describe(id: isize) -> (isize, String, String, String) {
    let lang = id as u16;
    let locale = |field| {
        let mut buf = [0u16; 256];
        unsafe { GetLocaleInfoW(lang as u32, field, Some(&mut buf)) };
        text(&buf)
    };
    let mut base = locale(LOCALE_SISO639LANGNAME).to_uppercase();
    if base.is_empty() {
        base = "KB".into();
    }
    let region = locale(LOCALE_SISO3166CTRYNAME).to_uppercase();
    let mut name = locale(LOCALE_SLOCALIZEDDISPLAYNAME);
    const KEYBOARDS: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";
    let device = (id >> 16) as u16;
    let key = if device & 0xf000 == 0xf000 {
        reg_keys(MACHINE, KEYBOARDS).into_iter().find(|k| {
            k.to_lowercase().ends_with(&format!("{lang:04x}")) && reg_text(MACHINE, &format!(r"{KEYBOARDS}\{k}"), "Layout Id").and_then(|s| u16::from_str_radix(&s, 16).ok()) == Some(device & 0xfff)
        })
    } else {
        Some(format!("{device:08x}"))
    };
    if let Some(keyboard) = key.and_then(|k| reg_text(MACHINE, &format!(r"{KEYBOARDS}\{k}"), "Layout Text")) {
        name.push_str(&format!(" — {keyboard}"));
    } else {
        name.push_str(&format!(" [{:08X}]", id as u32));
    }
    (id, base, region, name)
}

pub fn installed() -> Vec<isize> {
    ordered(loaded(), &preferences())
}

pub fn layouts(ids: &[isize]) -> Vec<Layout> {
    catalog(ids.iter().copied().map(describe).collect())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Target {
    foreground: isize,
    focus: isize,
    thread: u32,
}

pub fn focused() -> Option<(Target, isize)> {
    unsafe {
        let front = GetForegroundWindow();
        let owner = GetWindowThreadProcessId(front, None);
        if owner == 0 {
            return None;
        }
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let focus = if GetGUIThreadInfo(owner, &mut info).is_ok() && !info.hwndFocus.is_invalid() { info.hwndFocus } else { front };
        let thread = GetWindowThreadProcessId(focus, None);
        if thread == 0 || GetForegroundWindow() != front {
            return None;
        }
        let layout = GetKeyboardLayout(thread);
        (!layout.0.is_null()).then_some((Target { foreground: id(front), focus: id(focus), thread }, layout.0 as isize))
    }
}

impl Target {
    /// Some inline editors consume the message without forwarding it. Only try the parent
    /// when it is still the same input thread, never another app or a broadcast.
    fn has_parent(self) -> bool {
        self.focus != self.foreground && unsafe { GetWindowThreadProcessId(hwnd(self.foreground), None) } == self.thread
    }
    pub fn request(self, layout: isize, parent: bool) -> bool {
        if focused().is_none_or(|(now, _)| now != self) || parent && !self.has_parent() {
            return false;
        }
        let to = if parent { self.foreground } else { self.focus };
        unsafe { PostMessageW(Some(hwnd(to)), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(layout)).is_ok() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn printable_keys_need_a_modifier_and_reserved_keys_are_rejected() {
        for bad in [0x41, (4 << 16) | 0x41, 0x7b, (8 << 16) | 0x4c, (3 << 16) | 0x2e, u32::MAX, 2 << 16] {
            assert!(!valid_shortcut(bad));
        }
        for good in [0, crate::keys::CAPS, 327680, (3 << 16) | 0x4b, 0x77] {
            assert!(valid_shortcut(good));
        }
        assert_eq!(shortcut_name(327680), "Alt + Shift");
        assert_eq!(shortcut_name((3 << 16) | 0x4b), "Ctrl + Alt + K");
    }
}
