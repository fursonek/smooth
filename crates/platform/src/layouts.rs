//! The languages of the keyboard: which there are, which one is in use, and changing it.
use crate::util::{hwnd, reg_keys, reg_text, text};
use windows::core::{HSTRING, PCWSTR};
use windows::Globalization::Language;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub id: isize,
    /// What the taskbar of Windows shows, like ENG or ع.
    pub short: String,
    pub name: String,
}

const LAYOUTS: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";

/// The lower half of a layout's id is its language, the upper half says which keyboard.
fn split(id: isize) -> (u32, u32) {
    (id as u32 & 0xFFFF, id as u32 >> 16)
}
fn locale(language: u32, what: u32) -> Option<String> {
    let (mut name, mut b) = ([0u16; 85], [0u16; 128]);
    unsafe {
        (LCIDToLocaleName(language, Some(&mut name), 0) > 0).then_some(())?;
        (GetLocaleInfoEx(PCWSTR(name.as_ptr()), what, Some(&mut b)) > 0).then(|| text(&b))
    }
}
/// The language's own letters where it has them. Older versions of Windows do not know, three Latin letters do there.
fn short(language: u32) -> Option<String> {
    let own = locale(language, LOCALE_SNAME).and_then(|n| Language::CreateLanguage(&HSTRING::from(n)).and_then(|l| l.AbbreviatedName()).ok());
    own.map(|n| n.to_string()).filter(|n| !n.is_empty()).or_else(|| locale(language, LOCALE_SISO639LANGNAME2).map(|n| n.to_uppercase()))
}
/// What tells two keyboards of one language apart, like "United States-International".
fn keyboard(id: isize) -> Option<String> {
    let (_, which) = split(id);
    let read = |key: &str, value: &str| reg_text(HKEY_LOCAL_MACHINE, &format!(r"{LAYOUTS}\{key}"), value);
    let key = if which & 0xF000 == 0xF000 {
        reg_keys(HKEY_LOCAL_MACHINE, LAYOUTS).into_iter().find(|k| read(k, "Layout Id").and_then(|v| u32::from_str_radix(&v, 16).ok()) == Some(which & 0xFFF))?
    } else {
        format!("{which:08x}")
    };
    read(&key, "Layout Text")
}

/// Those the user can choose from.
pub fn list() -> Vec<Layout> {
    let mut ids = vec![HKL::default(); unsafe { GetKeyboardLayoutList(None) }.max(0) as usize];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut ids)) }.max(0) as usize;
    ids.truncate(n);
    let ids: Vec<isize> = ids.iter().map(|k| k.0 as isize).collect();
    ids.iter()
        .map(|&id| {
            let (language, _) = split(id);
            let short = short(language).unwrap_or_else(|| "?".into());
            let mut name = locale(language, LOCALE_SLOCALIZEDDISPLAYNAME).unwrap_or_else(|| short.clone());
            if ids.iter().filter(|i| split(**i).0 == language).count() > 1 {
                name.extend(keyboard(id).map(|k| format!(", {k}")));
            }
            Layout { id, short, name }
        })
        .collect()
}

/// Is Alt+Shift what changes the language? It is, unless the user chose something else in Windows.
pub fn alt_shift() -> bool {
    let read = |v| reg_text(HKEY_CURRENT_USER, r"Keyboard Layout\Toggle", v);
    read("Language Hotkey").or_else(|| read("Hotkey")).is_none_or(|v| v == "1")
}

/// The one a step forwards or backwards from `from` leads to.
pub fn after(all: &[Layout], from: isize, back: bool) -> Option<isize> {
    let n = all.len();
    let at = all.iter().position(|l| l.id == from).unwrap_or(0);
    (n > 0).then(|| all[(at + if back { n - 1 } else { 1 }) % n].id)
}

/// The part of a window that has the keyboard. Apps from the Store leave it to another thread than that of their frame.
fn focused(h: isize) -> HWND {
    let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let known = unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(hwnd(h), None), &mut i) }.is_ok();
    if known && !i.hwndFocus.is_invalid() {
        i.hwndFocus
    } else {
        hwnd(h)
    }
}
/// The one a window uses. Consoles of the old kind do not tell.
pub fn of(h: isize) -> Option<isize> {
    let k = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(focused(h), None)) };
    (h != 0 && !k.is_invalid()).then_some(k.0 as isize)
}
/// Ask a window to use this one.
pub fn choose(h: isize, id: isize) {
    unsafe {
        // Our own windows are not asked but told.
        if GetWindowThreadProcessId(hwnd(h), None) == GetCurrentThreadId() {
            let _ = ActivateKeyboardLayout(HKL(id as *mut _), ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0));
            return;
        }
        let _ = PostMessageW(Some(focused(h)), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn goes_round() {
        let all: Vec<Layout> = [10, 20, 30].map(|id| Layout { id, short: String::new(), name: String::new() }).into();
        assert_eq!([after(&all, 10, false), after(&all, 30, false), after(&all, 10, true), after(&all, 20, true)], [Some(20), Some(10), Some(30), Some(10)]);
        assert_eq!(after(&[], 10, false), None);
    }
    #[test]
    fn names_of_languages_and_keyboards() {
        assert_eq!(short(0x040C).as_deref(), Some("FRA"));
        assert!(matches!(short(0x0401).as_deref(), Some("ع" | "ARA")));
        assert_eq!(split(0x0409_0409), (0x409, 0x409));
        // Handles are sign-extended; this is the international keyboard of the United States.
        let id = 0xF001_0409u32 as i32 as isize;
        assert_eq!(split(id), (0x409, 0xF001));
        assert_eq!(keyboard(id).as_deref(), Some("United States-International"));
        assert_eq!(keyboard(0x0409_0409).as_deref(), Some("US"));
    }
}
