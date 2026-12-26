//! Keyboard languages: the layouts installed for this user, the one in use, and switching.
use crate::util;
use windows::core::*;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Globalization::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::Win32::UI::WindowsAndMessaging::*;

const LAYOUTS: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";
const PRELOAD: &str = r"Keyboard Layout\Preload";
const SUBSTITUTES: &str = r"Keyboard Layout\Substitutes";

/// One keyboard language installed for this user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The input locale identifier, as Windows passes it around.
    pub hkl: u32,
    /// Three letters for the language, as Windows writes them: `ENG`, `POL`.
    pub code: String,
    /// Two letters of the region: `US`, `PL`.
    pub region: String,
    /// Name of the layout: `US`, `Polish (Programmers)`.
    pub name: String,
    /// Full name of the language: `English (United States)`.
    pub language: String,
}

impl Layout {
    /// What a list of keyboard languages shows for this one: `ENG  US`.
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            self.code.clone()
        } else {
            format!("{}  {}", self.code, self.name)
        }
    }
    /// Everything about it, in one line.
    pub fn full(&self) -> String {
        if self.name.is_empty() || self.name == self.region || self.language.contains(&self.name) {
            self.language.clone()
        } else {
            format!("{} · {}", self.language, self.name)
        }
    }
}

/// The input locale identifier a KLID (`00010415`) stands for, given the `Layout Id` of its key.
fn hkl_of(klid: u32, layout_id: Option<u32>) -> u32 {
    let langid = klid & 0xffff;
    let hi = match layout_id.map(|id| id & 0x0fff).filter(|id| *id != 0) {
        Some(id) => 0xf000 | id,
        None => langid,
    };
    (hi << 16) | langid
}

fn klid(s: &str) -> Option<u32> {
    let s = s.trim();
    (s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(s, 16).ok()).flatten()
}

/// A string from the locale table, or nothing if Windows does not know it.
fn info(langid: u16, kind: u32) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetLocaleInfoW(langid as u32, kind, Some(&mut b)) };
    if n > 0 {
        util::text(&b[..n as usize])
    } else {
        String::new()
    }
}

/// What the language of a LANGID is called: code, region, full name.
fn names(langid: u16) -> (String, String, String) {
    let mut code = info(langid, LOCALE_SISO639LANGNAME2).to_uppercase();
    if code.is_empty() {
        code = info(langid, LOCALE_SABBREVLANGNAME).chars().take(3).collect::<String>().to_uppercase();
    }
    if code.is_empty() {
        code = info(langid, LOCALE_SISO639LANGNAME).to_uppercase();
    }
    if code.is_empty() {
        code = format!("{langid:04X}");
    }
    let region = info(langid, LOCALE_SISO3166CTRYNAME).to_uppercase();
    let mut language = info(langid, LOCALE_SLOCALIZEDDISPLAYNAME);
    if language.is_empty() {
        language = info(langid, LOCALE_SENGLISHDISPLAYNAME);
    }
    if language.is_empty() {
        language = code.clone();
    }
    (code, region, language)
}

/// Replace an indirect string such as `@C:\Windows\system32\input.dll,-5000`.
fn indirect(s: &str) -> Option<String> {
    let s = s.trim();
    if !s.starts_with('@') {
        return (!s.is_empty()).then(|| s.to_string());
    }
    let src = HSTRING::from(s);
    let mut b = [0u16; 256];
    unsafe { SHLoadIndirectString(PCWSTR(src.as_ptr()), &mut b, None).ok()? };
    let out = util::text(&b);
    (!out.is_empty()).then_some(out)
}

fn layout_name(klid: &str, fallback: &str) -> String {
    let path = format!(r"{LAYOUTS}\{klid}");
    util::reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Display Name")
        .and_then(|s| indirect(&s))
        .or_else(|| util::reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Text").map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

fn of_klid(klid: &str, v: u32) -> Layout {
    let path = format!(r"{LAYOUTS}\{klid}");
    let id = util::reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Id").and_then(|s| u32::from_str_radix(s.trim(), 16).ok());
    let (code, region, language) = names((v & 0xffff) as u16);
    let name = layout_name(klid, &language);
    Layout { hkl: hkl_of(v, id), code, region, name, language }
}

/// A layout known only by its handle, named after its language.
fn bare(hkl: u32) -> Layout {
    let (code, region, language) = names((hkl & 0xffff) as u16);
    Layout { hkl, code, region, name: language.clone(), language }
}

fn norm(h: HKL) -> u32 {
    h.0 as usize as u32
}

/// The keyboard layouts currently loaded, in Windows' own order.
fn loaded() -> Vec<u32> {
    unsafe {
        let n = GetKeyboardLayoutList(None);
        if n <= 0 {
            return vec![];
        }
        let mut list = vec![HKL(std::ptr::null_mut()); n as usize];
        let got = GetKeyboardLayoutList(Some(&mut list));
        list.into_iter().take(got.max(0) as usize).map(norm).filter(|h| *h != 0 && *h != u32::MAX).collect()
    }
}

/// The keyboard languages installed for this user, in the order Windows cycles through them.
pub fn layouts() -> Vec<Layout> {
    let mut out: Vec<Layout> = vec![];
    // The same list Settings > Time and language keeps, in its own order.
    for i in 1..=64 {
        let Some(raw) = util::reg_text(HKEY_CURRENT_USER, PRELOAD, &i.to_string()) else { break };
        let Some(mut v) = klid(&raw) else { continue };
        if let Some(s) = util::reg_text(HKEY_CURRENT_USER, SUBSTITUTES, &format!("{v:08X}")).and_then(|s| klid(&s)) {
            v = s;
        }
        let l = of_klid(&format!("{v:08X}"), v);
        if !out.iter().any(|x| x.hkl == l.hkl) {
            out.push(l);
        }
    }
    if out.is_empty() {
        for h in loaded() {
            if !out.iter().any(|x| x.hkl == h) {
                out.push(bare(h));
            }
        }
    }
    // A layout a program loaded and selected still has to be shown.
    let cur = current();
    if cur != 0 && !out.iter().any(|x| x.hkl == cur) {
        out.push(bare(cur));
    }
    out
}

/// The input locale identifier of the window that has the keyboard, or of this thread.
pub fn current() -> u32 {
    unsafe {
        let fg = GetForegroundWindow();
        let tid = if fg.0.is_null() { 0 } else { GetWindowThreadProcessId(fg, None) };
        norm(if tid != 0 { GetKeyboardLayout(tid) } else { GetKeyboardLayout(0) })
    }
}

/// Make this program's own windows type in `hkl` too, so search and fields already match.
pub fn adopt(hkl: u32) {
    if hkl == 0 {
        return;
    }
    unsafe {
        if norm(GetKeyboardLayout(0)) != hkl {
            let _ = ActivateKeyboardLayout(HKL(hkl as usize as *mut core::ffi::c_void), ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0));
        }
    }
}

/// Switch the keyboard language, asking `window` (the program the user was in) to change with us.
pub fn switch(hkl: u32, window: isize) -> bool {
    if hkl == 0 {
        return false;
    }
    adopt(hkl);
    window != 0 && crate::wins::exists(window) && unsafe { PostMessageW(Some(util::hwnd(window)), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl as isize)).is_ok() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_klid_names_one_handle() {
        assert_eq!(hkl_of(0x0000_0409, None), 0x0409_0409);
        assert_eq!(hkl_of(0x0001_0409, Some(0x0001)), 0xf001_0409);
        assert_eq!(hkl_of(0x0001_0415, Some(0x0007)), 0xf007_0415);
        assert_eq!(hkl_of(0x0000_0419, Some(0)), 0x0419_0419);
        assert_eq!((klid("00010415"), klid(" 00000409 "), klid("0001041"), klid("nothing!")), (Some(0x0001_0415), Some(0x0000_0409), None, None));
    }
    #[test]
    fn names_read_as_windows_writes_them() {
        let us = Layout { hkl: 0x0409_0409, code: "ENG".into(), region: "US".into(), name: "US".into(), language: "English (United States)".into() };
        let pl = Layout { hkl: 0xf007_0415, code: "POL".into(), region: "PL".into(), name: "Polish (Programmers)".into(), language: "Polish (Poland)".into() };
        assert_eq!((us.label(), us.full()), ("ENG  US".into(), "English (United States)".into()));
        assert_eq!((pl.label(), pl.full()), ("POL  Polish (Programmers)".into(), "Polish (Poland) · Polish (Programmers)".into()));
    }
    #[test]
    fn installed_layouts_have_names() {
        let list = layouts();
        assert!(!list.is_empty());
        for l in &list {
            assert!(l.hkl != 0 && !l.code.is_empty() && !l.name.is_empty() && !l.language.is_empty(), "{l:?}");
        }
    }
}
