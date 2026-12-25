//! Hiding the Windows taskbar, and always being able to bring it back.
//!
//! Before anything is hidden the original state is written to a file. As long as that file
//! exists the taskbar is ours to restore: on exit, by the guard process, or on the next start.
use crate::util::data_dir;
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn note() -> PathBuf {
    data_dir().join("taskbar.txt")
}

/// Explorer's taskbars. The tray host of this app has the same class name and must not be touched.
pub fn explorer_bars() -> Vec<HWND> {
    let mut out = vec![];
    unsafe {
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut after = None;
            while let Ok(h) = FindWindowExW(None, after, class, None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != GetCurrentProcessId() && crate::util::process_path(pid).is_some_and(|p| p.to_lowercase().ends_with("\\explorer.exe")) {
                    out.push(h);
                }
                after = Some(h);
            }
        }
    }
    out
}

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}
fn set_state(state: u32) {
    if let Some(h) = explorer_bars().first() {
        let mut d = data(*h);
        d.lParam = LPARAM(state as isize);
        crate::tray::yield_to_explorer(|| unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) });
    }
}

pub fn hidden() -> bool {
    note().exists()
}
pub fn hide() -> std::io::Result<()> {
    if !hidden() {
        let state = crate::tray::yield_to_explorer(|| unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) }) as u32;
        smooth_core::store::write_atomic(&note(), state.to_string().as_bytes())?;
        set_state(ABS_AUTOHIDE);
    }
    cover();
    Ok(())
}
/// Hide what Explorer has shown again.
pub fn cover() {
    if !hidden() {
        return;
    }
    for h in explorer_bars() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                // Not waiting: if Explorer hangs, the bar must not hang with it.
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
        }
    }
}
/// After Explorer restarted: its new taskbar knows nothing of the old one.
pub fn cover_again() {
    if hidden() {
        set_state(ABS_AUTOHIDE);
        cover();
    }
}
/// Put everything back. Safe to call at any time, from any process.
pub fn restore() {
    let Ok(t) = std::fs::read_to_string(note()) else { return };
    let bars = explorer_bars();
    if bars.is_empty() {
        // Explorer is not running; it will start with a visible taskbar and the note stays for later.
        return;
    }
    // Forget first: the watcher must not hide it again.
    let _ = std::fs::remove_file(note());
    for h in &bars {
        unsafe {
            let _ = ShowWindow(*h, SW_SHOWNA);
        }
    }
    set_state(t.trim().parse().unwrap_or(ABS_ALWAYSONTOP));
}

/// A taskbar that hides itself can come back stuck in view, until the pointer passes over it.
/// Called once things have calmed down after `restore`.
pub fn settle() {
    let stuck = || unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        explorer_bars().into_iter().any(|h| {
            let mut r = RECT::default();
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let ok = IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool();
            let s = m.rcMonitor;
            let inside = (r.right.min(s.right) - r.left.max(s.left)).max(0) * (r.bottom.min(s.bottom) - r.top.max(s.top)).max(0);
            // In use, or meant to be there: not stuck.
            ok && inside * 2 > (r.right - r.left) * (r.bottom - r.top) && !PtInRect(&r, p).as_bool()
        })
    };
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) } as u32;
    if state & ABS_AUTOHIDE != 0 && !hidden() && stuck() {
        set_state(ABS_ALWAYSONTOP);
        set_state(state);
    }
}

/// Reserves a strip along the screen edge, so maximised windows do not go under the bar.
pub struct Strip {
    hwnd: HWND,
    pub message: u32,
}
impl Strip {
    pub fn new(h: isize, message: u32) -> Strip {
        let hwnd = crate::util::hwnd(h);
        let mut d = data(hwnd);
        d.uCallbackMessage = message;
        crate::tray::yield_to_explorer(|| unsafe { SHAppBarMessage(ABM_NEW, &mut d) });
        Strip { hwnd, message }
    }
    pub fn set(&self, m: &crate::util::Monitor, top: bool, height: i32) {
        let mut d = data(self.hwnd);
        d.uEdge = if top { ABE_TOP } else { ABE_BOTTOM };
        d.rc = RECT { left: m.x, right: m.x + m.w, top: m.y, bottom: m.y + m.h };
        if top {
            d.rc.bottom = m.y + height;
        } else {
            d.rc.top = m.y + m.h - height;
        }
        crate::tray::yield_to_explorer(|| unsafe {
            // No ABM_QUERYPOS: the bar's place is fixed, only the reservation matters.
            SHAppBarMessage(ABM_SETPOS, &mut d);
        });
    }
}
impl Drop for Strip {
    fn drop(&mut self) {
        crate::tray::yield_to_explorer(|| unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(self.hwnd)) });
    }
}
