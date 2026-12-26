//! Active window keyboard layout detection (Win32, Terminal, and Store/UWP windows).
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId};

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// For UWP/Store apps hosted inside `ApplicationFrameWindow`, the real input thread belongs to a child window owned by another process.
fn input_thread(hwnd: HWND) -> u32 {
    let mut host_pid = 0u32;
    let host_tid = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut host_pid)) };
    if class_name(hwnd) != "ApplicationFrameWindow" {
        return host_tid;
    }

    struct Search {
        host_pid: u32,
        core_tid: u32,
        other_tid: u32,
    }
    unsafe extern "system" fn find_child(child: HWND, param: LPARAM) -> BOOL {
        let s = unsafe { &mut *(param.0 as *mut Search) };
        let mut pid = 0u32;
        let tid = unsafe { GetWindowThreadProcessId(child, Some(&mut pid)) };
        if pid != 0 && pid != s.host_pid && tid != 0 {
            if class_name(child) == "Windows.UI.Core.CoreWindow" {
                s.core_tid = tid;
                return BOOL(0);
            }
            if s.other_tid == 0 {
                s.other_tid = tid;
            }
        }
        BOOL(1)
    }

    let mut search = Search { host_pid, core_tid: 0, other_tid: 0 };
    unsafe {
        let _ = EnumChildWindows(Some(hwnd), Some(find_child), LPARAM(&mut search as *mut _ as isize));
    }
    if search.core_tid != 0 {
        search.core_tid
    } else if search.other_tid != 0 {
        search.other_tid
    } else {
        host_tid
    }
}

/// BCP-47 locale tag (e.g. `"en-US"`, `"ar-EG"`) of the keyboard layout active in the foreground window.
pub fn foreground_locale() -> Option<String> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    let tid = input_thread(hwnd);
    if tid == 0 {
        return None;
    }
    let hkl = unsafe { GetKeyboardLayout(tid) };
    let lang = (hkl.0 as usize & 0xffff) as u16;
    if lang == 0 {
        return None;
    }
    let name = crate::util::language_name(lang);
    (!name.is_empty()).then_some(name)
}
