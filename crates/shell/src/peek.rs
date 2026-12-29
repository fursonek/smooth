//! A temporary compositor mirror. Only this process's inert host is positioned or shown;
//! source windows never receive an activate, restore, move, visibility or Z-order command.
use smooth_compose::thumbs::previewable;
use smooth_platform::util::hwnd;
use std::mem::size_of;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
pub struct Peek(Option<Mirror>);

struct Mirror {
    host: HWND,
    source: HWND,
    under: HWND,
    thread: u32,
    process: u32,
    thumbnail: Option<isize>,
    bounds: Option<RECT>,
}

fn usable(r: RECT) -> bool {
    r.right > r.left && r.bottom > r.top
}

fn restore_bounds(normal: RECT, maximized: bool, tool: bool, m: MONITORINFO) -> RECT {
    if maximized || !usable(normal) {
        return m.rcWork;
    }
    // WINDOWPLACEMENT is in workspace coordinates except for tool windows.
    let dx = if tool { 0 } else { m.rcWork.left - m.rcMonitor.left };
    let dy = if tool { 0 } else { m.rcWork.top - m.rcMonitor.top };
    RECT { left: normal.left + dx, right: normal.right + dx, top: normal.top + dy, bottom: normal.bottom + dy }
}

/// Screen pixels in our per-monitor-DPI-aware process; no logical-unit conversion.
fn bounds(source: HWND) -> Option<RECT> {
    unsafe {
        if !previewable(source) || !IsWindowVisible(source).as_bool() {
            return None;
        }
        if IsIconic(source).as_bool() {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            GetWindowPlacement(source, &mut p).ok()?;
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(MonitorFromWindow(source, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() {
                return None;
            }
            let tool = GetWindowLongW(source, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
            let r = restore_bounds(p.rcNormalPosition, p.flags.contains(WPF_RESTORETOMAXIMIZED), tool, m);
            return Some(if MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_invalid() { m.rcWork } else { r }).filter(|r| usable(*r));
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(source, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_err() || !usable(r) {
            GetWindowRect(source, &mut r).ok()?;
        }
        Some(r).filter(|r| usable(*r))
    }
}

impl Mirror {
    fn new(under: HWND, source: HWND, r: RECT) -> Result<Self> {
        unsafe {
            // Layered + transparent means hit tests, even across processes, pass through.
            // This is not the source's owner, and not in Alt+Tab or the taskbar.
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            let host = CreateWindowExW(style, w!("STATIC"), w!(""), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, None, None)?;
            let mut process = 0;
            let thread = GetWindowThreadProcessId(source, Some(&mut process));
            let mut mirror = Self { host, source, under, process, thread, thumbnail: None, bounds: None };
            if thread == 0 {
                return Err(Error::from(E_FAIL));
            }
            SetLayeredWindowAttributes(host, COLORREF(0), 255, LWA_ALPHA)?;
            // Don't tell the shell that a fullscreen video/game has started.
            let _ = SetPropW(host, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
            let on = BOOL(1);
            let _ = DwmSetWindowAttribute(host, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as _, 4);
            let id = DwmRegisterThumbnail(host, source)?;
            mirror.thumbnail = Some(id);
            let size = DwmQueryThumbnailSourceSize(id)?;
            if size.cx < 2 || size.cy < 2 {
                return Err(Error::from(E_FAIL));
            }
            mirror.place(r)?;
            Ok(mirror)
        }
    }

    fn place(&mut self, r: RECT) -> Result<()> {
        if self.bounds == Some(r) {
            return Ok(());
        }
        unsafe {
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let p = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY,
                rcDestination: RECT { left: 0, top: 0, right: w, bottom: h },
                fVisible: true.into(),
                opacity: 255,
                ..Default::default()
            };
            DwmUpdateThumbnailProperties(self.thumbnail.unwrap(), &p)?;
            // Below our flyout (and its input window), above normal app windows.
            SetWindowPos(self.host, Some(self.under), r.left, r.top, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW)?;
            self.bounds = Some(r);
            Ok(())
        }
    }
}

impl Drop for Mirror {
    fn drop(&mut self) {
        unsafe {
            let _ = ShowWindow(self.host, SW_HIDE);
            if let Some(id) = self.thumbnail.take() {
                let _ = DwmUnregisterThumbnail(id);
            }
            let _ = DestroyWindow(self.host);
        }
    }
}

impl Peek {
    pub fn source(&self) -> Option<isize> {
        self.0.as_ref().map(|m| m.source.0 as isize)
    }
    pub fn show(&mut self, under: isize, source: isize) {
        if self.0.as_ref().is_some_and(|m| m.source == hwnd(source) && m.under == hwnd(under)) {
            self.refresh();
            return;
        }
        self.clear();
        let (under, source) = (hwnd(under), hwnd(source));
        if let Some(r) = bounds(source) {
            self.0 = Mirror::new(under, source, r).ok();
        }
    }
    /// Only on normal shell refreshes while hovering. DWM streams updates itself.
    pub fn refresh(&mut self) {
        if let Some(m) = self.0.as_mut() {
            let mut pid = 0;
            let thread = unsafe { GetWindowThreadProcessId(m.source, Some(&mut pid)) };
            if thread != m.thread || pid != m.process || bounds(m.source).is_none_or(|r| m.place(r).is_err()) {
                self.clear();
            }
        }
    }
    pub fn clear(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT { left: x, top: y, right: x + w, bottom: y + h }
    }

    struct Synthetic(HWND);
    impl Synthetic {
        fn new(label: PCWSTR, x: i32) -> Self {
            unsafe {
                // Never activate or display on any real monitor.
                let x = GetSystemMetrics(SM_XVIRTUALSCREEN) - 1100 - x;
                let y = GetSystemMetrics(SM_YVIRTUALSCREEN) - 1100;
                let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), label, WS_POPUP, x, y, 320, 180, None, None, None, None).unwrap();
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                Self(h)
            }
        }
        fn raw(&self) -> isize {
            self.0 .0 as isize
        }
    }
    impl Drop for Synthetic {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    #[test]
    fn preview_dwm_uses_only_synthetic_sources_and_releases_host_on_leave() {
        let under = Synthetic::new(w!("Test flyout"), 0);
        let a = Synthetic::new(w!("A"), 360);
        let b = Synthetic::new(w!("B"), 720);
        let mut peek = Peek::default();
        unsafe {
            SetWindowPos(under.0, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE).unwrap();
            let stable = |h| {
                let mut r = RECT::default();
                GetWindowRect(h, &mut r).unwrap();
                r
            };
            let before = stable(a.0);
            peek.show(under.raw(), a.raw());
            let a_host = peek.0.as_ref().expect("live DWM thumbnail for A").host;
            assert_eq!(stable(a_host), bounds(a.0).unwrap());
            let ex = WINDOW_EX_STYLE(GetWindowLongW(a_host, GWL_EXSTYLE) as u32);
            assert!(ex.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW));
            assert_ne!(GetForegroundWindow(), a_host);
            assert_ne!(GetForegroundWindow(), a.0);
            assert_eq!(stable(a.0), before);
            peek.show(under.raw(), b.raw());
            assert_eq!(peek.source(), Some(b.raw()));
            assert!(!IsWindow(Some(a_host)).as_bool());
            let b_host = peek.0.as_ref().unwrap().host;
            DwmFlush().unwrap();
            peek.clear();
            assert!(!IsWindow(Some(b_host)).as_bool());
            assert_eq!(stable(a.0), before);
            assert_ne!(GetForegroundWindow(), b.0);

            // Never restore the source: only present it to an offscreen test destination.
            let _ = ShowWindow(b.0, SW_SHOWMINNOACTIVE);
            assert!(IsIconic(b.0).as_bool());
            let minimized = Mirror::new(under.0, b.0, before).expect("DWM can register a minimized synthetic HWND");
            DwmFlush().unwrap();
            drop(minimized);
            assert!(IsIconic(b.0).as_bool());

            peek.show(under.raw(), a.raw());
            assert!(peek.source().is_some());
            SetWindowDisplayAffinity(a.0, WDA_EXCLUDEFROMCAPTURE).unwrap();
            peek.refresh();
            assert_eq!(peek.source(), None);
            assert!(!previewable(a.0));
            peek.show(under.raw(), a.raw());
            assert_eq!(peek.source(), None);
            let gone = a.0;
            drop(a);
            assert!(!previewable(gone));
        }
    }

    #[test]
    fn preview_workspace_to_screen_handles_negative_monitors_and_taskbars() {
        let m = MONITORINFO { rcMonitor: r(-1920, 0, 1920, 1080), rcWork: r(-1900, 44, 1900, 1036), ..Default::default() };
        let normal = r(-1800, 100, 800, 440);
        assert_eq!(restore_bounds(normal, false, false, m), r(-1780, 144, 800, 440));
        assert_eq!(restore_bounds(normal, false, true, m), normal);
        assert_eq!(restore_bounds(normal, true, false, m), m.rcWork);
        assert_eq!(restore_bounds(RECT::default(), false, false, m), m.rcWork);
    }
}
