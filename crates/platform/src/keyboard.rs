//! Активная раскладка именно окна ввода, а не потока панели Smooth.
use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SISO639LANGNAME, LOCALE_SLOCALIZEDDISPLAYNAME};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flag {
    Russia,
    UnitedStates,
    UnitedKingdom,
    #[default]
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub language_id: u16,
    pub code: String,
    pub name: String,
    pub flag: Flag,
}
impl Default for Layout {
    fn default() -> Self {
        Self { language_id: 0, code: "—".into(), name: "Раскладка недоступна".into(), flag: Flag::Other }
    }
}
fn locale(id: u16, field: u32) -> Option<String> {
    let mut buffer = [0u16; 128];
    let n = unsafe { GetLocaleInfoW(u32::from(id), field, Some(&mut buffer)) };
    (n > 1).then(|| String::from_utf16_lossy(&buffer[..n.saturating_sub(1) as usize]))
}
pub fn from_language_id(id: u16) -> Layout {
    if id == 0 {
        return Layout::default();
    }
    let flag = match id {
        0x0419 => Flag::Russia,
        0x0409 => Flag::UnitedStates,
        0x0809 => Flag::UnitedKingdom,
        _ => Flag::Other,
    };
    let code = locale(id, LOCALE_SISO639LANGNAME).map(|s| s.to_uppercase()).unwrap_or_else(|| format!("{id:04X}"));
    let name = locale(id, LOCALE_SLOCALIZEDDISPLAYNAME).unwrap_or_else(|| code.clone());
    Layout { language_id: id, code, name, flag }
}
pub fn current() -> Layout {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_invalid() {
            return Layout::default();
        }
        let mut thread = GetWindowThreadProcessId(foreground, None);
        if thread == 0 {
            return Layout::default();
        }
        // Встроенное поле другого потока может иметь собственную раскладку.
        let mut gui = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(thread, &mut gui).is_ok() && !gui.hwndFocus.is_invalid() {
            let focused = GetWindowThreadProcessId(gui.hwndFocus, None);
            if focused != 0 {
                thread = focused;
            }
        }
        let layout = GetKeyboardLayout(thread);
        if layout.0.is_null() {
            return Layout::default();
        }
        from_language_id((layout.0 as usize & 0xffff) as u16)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn russian_and_english_are_distinct() {
        let ru = from_language_id(0x0419);
        let us = from_language_id(0x0409);
        let uk = from_language_id(0x0809);
        assert_eq!((ru.code.as_str(), ru.flag), ("RU", Flag::Russia));
        assert_eq!((us.code.as_str(), us.flag), ("EN", Flag::UnitedStates));
        assert_eq!((uk.code.as_str(), uk.flag), ("EN", Flag::UnitedKingdom));
    }
    #[test]
    fn other_languages_and_no_input_do_not_fake_english() {
        assert_eq!(from_language_id(0x0407).code, "DE");
        assert_eq!(from_language_id(0).code, "—");
        assert_eq!(from_language_id(0).flag, Flag::Other);
    }
}
