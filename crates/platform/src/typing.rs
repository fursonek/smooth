//! The language the keyboard types in, and changing it.
use crate::util::language_name;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// A language as Windows numbers them.
pub type Language = u16;

fn of(k: HKL) -> Language {
    k.0 as usize as u16
}
/// The window that gets what is typed. In a Store app it belongs to another program than the one in front.
fn target() -> HWND {
    unsafe {
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        match GetGUIThreadInfo(0, &mut i) {
            Ok(()) if !i.hwndFocus.is_invalid() => i.hwndFocus,
            _ => GetForegroundWindow(),
        }
    }
}
/// The language of the window that is typed in: each can have its own. `None` if there is none, or it does not say.
pub fn language() -> Option<Language> {
    unsafe {
        let mut h = target();
        let mut class = [0u16; 32];
        let n = GetClassNameW(h, &mut class).max(0) as usize;
        if String::from_utf16_lossy(&class[..n]) == "ConsoleWindowClass" {
            // Windows names the program in the console as its owner, which never hears of a change. This one does.
            let ime = ImmGetDefaultIMEWnd(h);
            if !ime.is_invalid() {
                h = ime;
            }
        }
        let thread = GetWindowThreadProcessId(h, None);
        // 0 would mean ourselves.
        (thread != 0).then(|| of(GetKeyboardLayout(thread))).filter(|l| *l != 0)
    }
}
fn layouts() -> Vec<HKL> {
    let mut all = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut all)) }.max(0) as usize;
    // A language with several keyboards is still one language.
    let mut out: Vec<HKL> = vec![];
    for k in &all[..n.min(all.len())] {
        if out.iter().all(|o| of(*o) != of(*k)) {
            out.push(*k);
        }
    }
    out
}
/// Those the user can switch between.
pub fn languages() -> Vec<Language> {
    layouts().into_iter().map(of).collect()
}
/// What a language calls itself, without the country.
pub fn name(l: Language) -> String {
    let mut b = [0u16; 128];
    unsafe { GetLocaleInfoEx(&HSTRING::from(language_name(l)), LOCALE_SNATIVELANGUAGENAME, Some(&mut b)) };
    crate::util::text(&b)
}
/// Ask the window that is typed in for the next language. It may refuse, as those that run as administrator do.
pub fn next() {
    let all = layouts();
    let at = language().and_then(|l| all.iter().position(|k| of(*k) == l));
    let Some(k) = all.get(at.map_or(0, |i| (i + 1) % all.len())) else { return };
    unsafe {
        let _ = PostMessageW(Some(target()), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(k.0 as isize));
    }
}
