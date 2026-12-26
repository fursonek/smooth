//! Keyboard input languages and layouts (Windows-style indicator and switcher).
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SISO639LANGNAME, LOCALE_SLOCALIZEDDISPLAYNAME};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, PostMessageW, GUITHREADINFO, WM_INPUTLANGCHANGEREQUEST};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub hkl: isize,
    /// Short uppercase code shown on the bar (e.g. `EN`, `FA`, `PL`).
    pub code: String,
    /// Full localized name shown in the switcher popup and tooltip.
    pub name: String,
}

fn locale_string(lcid: u32, lctype: u32) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetLocaleInfoW(lcid, lctype, Some(&mut buf)) };
    if n <= 1 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(n as usize - 1)])
}

/// Installed keyboard input layouts, deduplicated by primary language ID (`LANGID`).
pub fn layouts() -> Vec<Layout> {
    let count = unsafe { GetKeyboardLayoutList(None) };
    if count <= 0 {
        return vec![];
    }
    let mut raw = vec![HKL::default(); count as usize];
    let got = unsafe { GetKeyboardLayoutList(Some(&mut raw)) };
    if got <= 0 {
        return vec![];
    }
    raw.truncate(got as usize);
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for hkl in raw {
        let val = hkl.0 as isize;
        let lang_id = (val as usize & 0xFFFF) as u32;
        if lang_id == 0 || seen.contains(&lang_id) {
            continue;
        }
        seen.push(lang_id);
        let iso = locale_string(lang_id, LOCALE_SISO639LANGNAME).to_uppercase();
        let code = if iso.is_empty() { format!("{lang_id:X}") } else { iso };
        let name = locale_string(lang_id, LOCALE_SLOCALIZEDDISPLAYNAME);
        let name = if name.is_empty() { code.clone() } else { name };
        out.push(Layout { hkl: val, code, name });
    }
    out
}

/// Primary language ID (`LANGID`) of the active keyboard layout for `target` (or the foreground window).
pub fn active_lang(target: isize) -> u32 {
    unsafe {
        let hw = if target != 0 { HWND(target as *mut _) } else { GetForegroundWindow() };
        let tid = if !hw.0.is_null() { GetWindowThreadProcessId(hw, None) } else { 0 };
        let hkl = GetKeyboardLayout(tid);
        (hkl.0 as usize & 0xFFFF) as u32
    }
}

/// Ask the target window (or its focused control) to switch to keyboard layout `hkl`.
pub fn switch(target: isize, hkl: isize) {
    unsafe {
        let hw = if target != 0 { HWND(target as *mut _) } else { GetForegroundWindow() };
        if hw.0.is_null() {
            return;
        }
        let tid = GetWindowThreadProcessId(hw, None);
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let dst = if tid != 0 && GetGUIThreadInfo(tid, &mut info).is_ok() && !info.hwndFocus.0.is_null() {
            info.hwndFocus
        } else {
            hw
        };
        let _ = PostMessageW(Some(dst), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl));
        // Also notify the top-level window so apps like Chrome/Electron pick up the change immediately.
        if dst != hw {
            let _ = PostMessageW(Some(hw), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl));
        }
    }
}
