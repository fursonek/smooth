//! The keyboard layouts Windows has, the one of the window in front, and how to switch it.
use crate::util::text;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, WM_INPUTLANGCHANGEREQUEST};
use std::ffi::c_void;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Windows' handle for this layout, which is what switching takes.
    pub hkl: usize,
    /// The ISO 639 code Windows gives it, in capitals: EN, RU, PL.
    pub code: String,
    /// What Windows calls it in English, such as English (United States).
    pub name: String,
}

fn locale(langid: u32, kind: u32) -> Option<String> {
    let mut b = [0u16; 128];
    let n = unsafe { GetLocaleInfoW(langid, kind, Some(&mut b)) };
    let n = n.max(0) as usize;
    (n > 1 && n <= b.len()).then(|| text(&b[..n]))
}

fn from_hkl(hkl: HKL) -> Option<Layout> {
    if hkl.is_invalid() {
        return None;
    }
    let langid = (hkl.0 as usize & 0xffff) as u32;
    let code = locale(langid, LOCALE_SISO639LANGNAME)?.to_uppercase();
    let name = locale(langid, LOCALE_SENGLISHDISPLAYNAME).unwrap_or_else(|| code.clone());
    Some(Layout { hkl: hkl.0 as usize, code, name })
}

/// Every keyboard layout installed for this user.
pub fn all() -> Vec<Layout> {
    unsafe {
        let n = GetKeyboardLayoutList(None);
        if n <= 0 {
            return vec![];
        }
        let mut raw = vec![HKL(std::ptr::null_mut()); n as usize];
        let n = GetKeyboardLayoutList(Some(&mut raw)).max(0) as usize;
        raw.truncate(n);
        let mut seen = std::collections::HashSet::new();
        raw.into_iter().filter_map(from_hkl).filter(|l| seen.insert(l.hkl)).collect()
    }
}

/// The layout keys go to in window `h`. `None` when Windows does not say.
pub fn of_window(h: isize) -> Option<Layout> {
    if h == 0 {
        return None;
    }
    unsafe {
        let thread = GetWindowThreadProcessId(HWND(h as *mut c_void), None);
        if thread == 0 {
            return None;
        }
        from_hkl(GetKeyboardLayout(thread))
    }
}

/// The layout keys go to in the window in front. `None` when Windows does not say.
pub fn current() -> Option<Layout> {
    unsafe {
        let front = GetForegroundWindow();
        if !front.0.is_null() {
            if let Some(l) = of_window(front.0 as isize) {
                return Some(l);
            }
        }
        from_hkl(GetKeyboardLayout(0))
    }
}

/// Ask window `h` to switch to layout `hkl`.
pub fn switch(h: isize, hkl: usize) -> bool {
    if h == 0 || hkl == 0 {
        return false;
    }
    unsafe { PostMessageW(Some(HWND(h as *mut c_void)), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl as isize)).is_ok() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_the_common_layouts() {
        for (langid, code) in [(0x0409, "EN"), (0x0419, "RU"), (0x0415, "PL")] {
            let code_now = super::locale(langid, windows::Win32::Globalization::LOCALE_SISO639LANGNAME).unwrap().to_uppercase();
            assert_eq!(code_now, code);
            assert!(super::locale(langid, windows::Win32::Globalization::LOCALE_SENGLISHDISPLAYNAME).is_some());
        }
    }
    #[test]
    fn lists_the_installed_layouts() {
        let all = super::all();
        assert!(!all.is_empty());
        assert!(all.iter().all(|l| l.hkl != 0 && !l.code.is_empty() && !l.name.is_empty()));
    }
}
