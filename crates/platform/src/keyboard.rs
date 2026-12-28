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
impl Layout {
    /// При потере фокуса на мгновение оставляем последнее известное значение.
    pub fn updated(&self, id: u16) -> Option<Self> {
        (id != 0 && id != self.language_id).then(|| from_language_id(id))
    }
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
    from_language_id(current_language_id())
}

/// Для обычной сверки достаточно идентификатора без выделения строк и чтения локали.
pub fn current_language_id() -> u16 {
    window_language_id(unsafe { GetForegroundWindow() })
}

fn window_language_id(foreground: windows::Win32::Foundation::HWND) -> u16 {
    if foreground.is_invalid() {
        return 0;
    }
    unsafe {
        let thread = GetWindowThreadProcessId(foreground, None);
        if thread == 0 {
            return 0;
        }
        // Встроенное поле другого потока может иметь собственную раскладку.
        let mut gui = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(thread, &mut gui).is_ok() && !gui.hwndFocus.is_invalid() && gui.hwndFocus != foreground {
            let focused = GetWindowThreadProcessId(gui.hwndFocus, None);
            if focused != 0 && focused != thread {
                let id = GetKeyboardLayout(focused).0 as u16;
                if id != 0 {
                    return id;
                }
            }
        }
        GetKeyboardLayout(thread).0 as u16
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_sync_ignores_missing_focus_and_duplicate_notifications() {
        let ru = from_language_id(0x0419);
        assert!(ru.updated(window_language_id(Default::default())).is_none());
        assert!(ru.updated(0x0419).is_none());
        let us = ru.updated(0x0409).unwrap();
        assert_eq!(us.flag, Flag::UnitedStates);
        assert!(us.updated(0).is_none());
        let uk = us.updated(0x0809).unwrap();
        assert_eq!(uk.flag, Flag::UnitedKingdom);
        assert_eq!(uk.updated(0x0419).unwrap(), ru);
    }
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
