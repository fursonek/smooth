//! What the input method of the foreground window is doing: Chinese or English mode, and which
//! input method it is. This is what the language indicator in the notification area says.
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::Ime::{ImmGetDefaultIMEWnd, IME_CMODE_NATIVE};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_IME_CONTROL};

/// The two short labels of the language indicator, such as `中` and `拼`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ime {
    pub mode: String,
    pub method: String,
}

impl Ime {
    pub fn is_empty(&self) -> bool {
        self.mode.is_empty()
    }
    /// Both labels in one line, for screen readers and tooltips.
    pub fn label(&self) -> String {
        [self.mode.as_str(), self.method.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
    }
}

// Not named in the windows crate, though stable since Windows 95.
const IMC_GETCONVERSIONMODE: usize = 1;
const IMC_GETOPENSTATUS: usize = 5;

fn query(hwnd: HWND, what: usize) -> Option<usize> {
    if hwnd.0.is_null() {
        return None;
    }
    let mut out = 0usize;
    let ok = unsafe { SendMessageTimeoutW(hwnd, WM_IME_CONTROL, WPARAM(what), LPARAM(0), SMTO_ABORTIFHUNG, 80, Some(&mut out)) };
    (ok.0 != 0).then_some(out)
}

fn labels(lang: u16, open: bool, native: bool) -> (String, String) {
    let primary = lang & 0x03ff;
    match primary {
        0x04 => {
            let mode = if open && native { "中" } else { "英" };
            let method = if matches!(lang, 0x0404 | 0x0c04 | 0x1404) { "注" } else { "拼" };
            (mode.into(), method.into())
        }
        0x11 => (if open && native { "あ" } else { "英" }.into(), "日".into()),
        0x12 => (if open && native { "한" } else { "英" }.into(), String::new()),
        _ => ("英".into(), String::new()),
    }
}

/// Read the input method state of the foreground window. Cheap enough to poll a few times a second.
pub fn current() -> Ime {
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        return Ime::default();
    }
    let lang = unsafe {
        let thread = GetWindowThreadProcessId(fg, None);
        let hkl = GetKeyboardLayout(thread);
        (hkl.0 as usize & 0xffff) as u16
    };
    let imwnd = unsafe { ImmGetDefaultIMEWnd(fg) };
    let native = query(imwnd, IMC_GETCONVERSIONMODE).is_some_and(|mode| (mode as u32 & IME_CMODE_NATIVE.0) != 0);
    let open = query(imwnd, IMC_GETOPENSTATUS).is_none_or(|status| status != 0);
    let (mode, method) = labels(lang, open, native);
    Ime { mode, method }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chinese_and_english_modes_have_two_labels() {
        assert_eq!(labels(0x0804, true, true), ("中".into(), "拼".into()));
        assert_eq!(labels(0x0804, true, false), ("英".into(), "拼".into()));
        assert_eq!(labels(0x0804, false, true), ("英".into(), "拼".into()));
        assert_eq!(labels(0x0404, true, true), ("中".into(), "注".into()));
        assert_eq!(labels(0x0409, true, false), ("英".into(), String::new()));
        assert_eq!(labels(0x0411, true, true), ("あ".into(), "日".into()));
        let ime = Ime { mode: "中".into(), method: "拼".into() };
        assert_eq!(ime.label(), "中 拼");
        assert!(Ime::default().is_empty());
    }
}
