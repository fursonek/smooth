//! The keyboard layouts, and the one of the window that has the keyboard.
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Layout {
    /// Two capital letters for each there is to switch between, such as `EN` or `RU`
    pub all: Vec<String>,
    /// Which of them the window that has the keyboard is using
    pub at: usize,
    /// What Windows calls each of them
    pub handles: Vec<isize>,
}
impl Layout {
    pub fn code(&self) -> &str {
        self.all.get(self.at).map_or("", |c| c.as_str())
    }
    pub fn count(&self) -> usize {
        self.all.len()
    }
    /// The one a step forwards or backwards from `from` leads to.
    pub fn after(&self, from: usize, back: bool) -> usize {
        let n = self.all.len().max(1);
        (from + if back { n - 1 } else { 1 }) % n
    }
}

/// `EN` for the layout of language `0x0409`
fn code(lang: u16) -> String {
    let mut b = [0u16; 16];
    // Not the locale of the user: the layout carries its own language.
    let n = unsafe { GetLocaleInfoW(lang as u32, LOCALE_SISO639LANGNAME, Some(&mut b)) };
    String::from_utf16_lossy(&b[..(n.max(1) as usize - 1).min(b.len())]).to_uppercase()
}

pub fn current() -> Layout {
    unsafe {
        let front = GetForegroundWindow();
        let thread = GetWindowThreadProcessId(front, None);
        let now = GetKeyboardLayout(thread);
        let mut list = vec![HKL::default(); GetKeyboardLayoutList(None).max(0) as usize];
        let n = GetKeyboardLayoutList(Some(&mut list)).max(0) as usize;
        list.truncate(n);
        let at = list.iter().position(|l| *l == now).or_else(|| list.iter().position(|l| l.0 as usize & 0xffff == now.0 as usize & 0xffff)).unwrap_or(0);
        Layout { all: list.iter().map(|l| code((l.0 as usize & 0xffff) as u16)).collect(), at, handles: list.iter().map(|l| l.0 as isize).collect() }
    }
}

/// Asks the window that has the keyboard to use this one of `Layout::handles`.
pub fn choose(handle: isize) {
    unsafe {
        let front = GetForegroundWindow();
        if front.is_invalid() {
            return;
        }
        let to = HKL(handle as *mut _);
        // Our own windows are not asked but told.
        if GetWindowThreadProcessId(front, None) == windows::Win32::System::Threading::GetCurrentThreadId() {
            let _ = ActivateKeyboardLayout(to, ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0));
        } else {
            let _ = PostMessageW(Some(front), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(handle));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_the_language() {
        assert_eq!((code(0x0409), code(0x0419), code(0x0415)), ("EN".to_string(), "RU".to_string(), "PL".to_string()));
    }
    #[test]
    fn goes_round() {
        let l = Layout { all: vec!["EN".into(), "RU".into(), "PL".into()], ..Default::default() };
        assert_eq!([l.after(0, false), l.after(2, false), l.after(0, true), l.after(1, true)], [1, 0, 2, 0]);
        assert_eq!(Layout::default().after(0, false), 0);
    }
}
