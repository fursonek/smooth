//! The input language of another program's window, and asking it for the next one.
//!
//! A layout belongs to a thread, not to the computer, so what is shown is always the
//! language of the window that was in front last. Nothing here takes the keyboard away
//! from it: the change is a posted message, the same one Windows posts for Win+Space.
use crate::util::hwnd;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What the bar shows for one window's input language.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    /// Short enough for the bar: `あ`, `A`, `ENG`.
    pub label: String,
    /// The language in words, for whoever asks.
    pub name: String,
}

/// Not in the `windows` crate: ask an input method editor whether it is open.
const IMC_GETOPENSTATUS: usize = 0x0005;

fn layouts() -> Vec<HKL> {
    unsafe {
        let n = GetKeyboardLayoutList(None);
        if n <= 0 {
            return vec![];
        }
        let mut all = vec![HKL::default(); n as usize];
        let got = GetKeyboardLayoutList(Some(&mut all));
        all.truncate(got.max(0) as usize);
        all
    }
}

/// The window of `window`'s thread that has the keyboard, or `window` itself.
fn focused(window: HWND) -> HWND {
    unsafe {
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(GetWindowThreadProcessId(window, None), &mut info).is_ok() && !info.hwndFocus.is_invalid() {
            info.hwndFocus
        } else {
            window
        }
    }
}

fn locale(langid: u16, what: u32) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetLocaleInfoW(langid as u32, what, Some(&mut b)) };
    // The count includes the zero at the end.
    String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize])
}

/// Whether the editor of `window` is open, when it has one. A program that does not answer
/// is not waited for: the label is worth less than a bar that stays still.
fn ime_open(window: HWND) -> Option<bool> {
    unsafe {
        let ime = ImmGetDefaultIMEWnd(window);
        if ime.is_invalid() {
            return None;
        }
        let mut out = 0usize;
        let sent = SendMessageTimeoutW(ime, WM_IME_CONTROL, WPARAM(IMC_GETOPENSTATUS), LPARAM(0), SMTO_ABORTIFHUNG, 100, Some(&mut out));
        (sent.0 != 0).then_some(out != 0)
    }
}

/// The input language of `window`, or nothing when there is only one to have: then the
/// taskbar shows nothing either, and neither does the bar.
pub fn of(window: isize) -> Option<Input> {
    if window == 0 || !smooth_core::input::shown(layouts().len()) {
        return None;
    }
    let w = hwnd(window);
    let layout = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(w, None)) };
    if layout.is_invalid() {
        return None;
    }
    let langid = layout.0 as usize as u16;
    let code = locale(langid, LOCALE_SISO639LANGNAME2);
    if code.is_empty() {
        return None;
    }
    let name = locale(langid, LOCALE_SLOCALIZEDDISPLAYNAME);
    Some(Input { label: smooth_core::input::label(langid, &code, ime_open(focused(w))), name })
}

/// Ask `window` for the next input language, as Win+Space would. The program may say no;
/// the bar reads the answer back either way.
pub fn cycle(window: isize) {
    if window == 0 {
        return;
    }
    let w = hwnd(window);
    let all: Vec<usize> = layouts().iter().map(|l| l.0 as usize).collect();
    let now = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(w, None)) }.0 as usize;
    if let Some(next) = smooth_core::input::next(&all, &now) {
        unsafe {
            let _ = PostMessageW(Some(focused(w)), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(*next as isize));
        }
    }
}
