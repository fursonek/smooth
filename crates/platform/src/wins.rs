//! Open windows: which there are, whose they are, and what can be done with them.
use crate::image::{self, Pixels};
use crate::util::{file_stem, hwnd, id, process_path, reg_keys, reg_text, text};
use crate::Post;
use smooth_core::layout::land;
use smooth_core::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    /// The app's own id if it has one.
    pub aumid: String,
    pub exe: String,
    pub pid: u32,
    pub minimized: bool,
    pub monitor: isize,
}

#[derive(Clone)]
struct Owner {
    aumid: String,
    exe: String,
    pid: u32,
}

/// Remembers who owns which window, so listing them is cheap.
#[derive(Default)]
pub struct Lister {
    owners: RefCell<HashMap<isize, Owner>>,
}

fn class(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
fn cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut _ as _, 4);
    }
    v != 0
}
pub fn title(h: isize) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd(h), &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// A transparent window that lets clicks through.
fn click_through(ex: WINDOW_EX_STYLE) -> bool {
    ex.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED)
}
/// Overlays that never take focus or clicks do not count as full-screen apps.
fn overlay_style(ex: WINDOW_EX_STYLE) -> bool {
    click_through(ex) || ex.contains(WS_EX_NOACTIVATE)
}

/// Would the taskbar show it?
fn on_taskbar(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        if click_through(ex) {
            return false;
        }
        let forced = ex.contains(WS_EX_APPWINDOW);
        if !forced && (ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid())) {
            return false;
        }
        // Apps may ask the taskbar to leave a window out.
        if !GetPropW(h, w!("ITaskList_Deleted")).is_invalid() || cloaked(h) {
            return false;
        }
        !matches!(class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}

fn window_aumid(h: HWND) -> Option<String> {
    unsafe {
        let s: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let v = s.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let t = v.to_string();
        (!t.is_empty()).then_some(t)
    }
}
fn process_aumid(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 256], 256u32);
        let r = GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr())));
        let _ = CloseHandle(p);
        r.is_ok().then(|| text(&b))
    }
}
fn owner_of(h: HWND) -> Owner {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // Store apps live inside a frame that belongs to someone else.
        if class(h) == "ApplicationFrameWindow" {
            if let Ok(c) = FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) {
                GetWindowThreadProcessId(c, Some(&mut pid));
            }
        }
        Owner { aumid: window_aumid(h).or_else(|| process_aumid(pid)).unwrap_or_default(), exe: process_path(pid).unwrap_or_default(), pid }
    }
}

impl Lister {
    /// Front to back.
    pub fn list(&self) -> Vec<Win> {
        unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
            unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
            true.into()
        }
        let mut all: Vec<HWND> = Vec::with_capacity(256);
        unsafe {
            let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
        }
        let mut owners = self.owners.borrow_mut();
        let out: Vec<Win> = all
            .into_iter()
            .filter(|h| on_taskbar(*h))
            .filter_map(|h| {
                let t = title(id(h));
                if t.is_empty() {
                    return None;
                }
                let o = owners.entry(id(h)).or_insert_with(|| owner_of(h)).clone();
                let monitor = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize };
                Some(Win { hwnd: id(h), title: t, aumid: o.aumid, exe: o.exe, pid: o.pid, minimized: unsafe { IsIconic(h).as_bool() }, monitor })
            })
            .collect();
        let live: std::collections::HashSet<isize> = out.iter().map(|w| w.hwnd).collect();
        owners.retain(|h, _| live.contains(h));
        out
    }
}

/// The icon a window shows for itself. It may have to answer first, so not for the thread of the interface.
pub fn icon(h: isize) -> Option<Pixels> {
    let w = hwnd(h);
    let asked = |kind: u32| unsafe {
        let mut out = 0usize;
        SendMessageTimeoutW(w, WM_GETICON, WPARAM(kind as usize), LPARAM(0), SMTO_ABORTIFHUNG, 300, Some(&mut out));
        out
    };
    let of_class = |i| unsafe { GetClassLongPtrW(w, i) };
    // These belong to the window and are not ours to destroy.
    let read = |i: usize| (i != 0).then(|| image::from_hicon(HICON(i as _))).flatten();
    let own = [ICON_BIG, ICON_SMALL2, ICON_SMALL].into_iter().find_map(|k| read(asked(k)));
    own.or_else(|| [GCLP_HICON, GCLP_HICONSM].into_iter().find_map(|i| read(of_class(i)))).map(image::trim)
}

pub fn foreground() -> isize {
    unsafe { id(GetForegroundWindow()) }
}
/// Does the program in front show a menu? `known` are the windows on the taskbar, which are none.
pub fn menu_of(process: u32, known: impl Fn(isize) -> bool) -> bool {
    let h = foreground();
    if process == 0 || pid(hwnd(h)) != process {
        return false;
    }
    unsafe {
        // An ordinary menu belongs to a window that stays hidden, others are a window themselves.
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let open = GetGUIThreadInfo(GetWindowThreadProcessId(hwnd(h), None), &mut i).is_ok() && (i.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE)).0 != 0;
        open || !known(h) && IsWindowVisible(hwnd(h)).as_bool() && !IsIconic(hwnd(h)).as_bool()
    }
}
/// The window itself, or the main one if it is a dialog of it.
pub fn root_owner(h: isize) -> isize {
    unsafe { id(GetAncestor(hwnd(h), GA_ROOTOWNER)) }
}
pub fn pid(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}
pub fn exists(h: isize) -> bool {
    unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}
pub fn activate(h: isize) {
    unsafe {
        let w = hwnd(h);
        // Windows refuses this for programs that run as administrator, but lets us switch to them,
        // which brings them back as well.
        if IsIconic(w).as_bool() && !ShowWindowAsync(w, SW_RESTORE).as_bool() {
            crate::util::foreground(w);
            SwitchToThisWindow(w, true);
        }
    }
    front(h);
}
/// Give it the keyboard, whatever state it is in.
pub fn front(h: isize) {
    // Bring its open dialog, if there is one.
    crate::util::foreground(unsafe { GetLastActivePopup(hwnd(h)) });
}

/// Let whoever wants to come to the front, as far as this is ours to give.
pub fn let_forward() {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Where a window ends up when it is dropped somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    pub monitor: isize,
    /// What will be seen of it, on the desktop.
    pub seen: Rect,
    /// Its real place, which includes the invisible edges that are there to be grabbed.
    place: Rect,
    maximized: bool,
}
fn from(r: RECT) -> Rect {
    rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowFrame {
    pub screen: isize,
    pub bounds: Rect,
    /// Visible part in coordinates of the full (including resize borders) DWM surface.
    pub crop: Rect,
    pub maximized: bool,
}

/// If the query fails, assume DWM will animate. Two overlapping paths look worse
/// than leaving one native action alone.
pub fn native_minimise_animation() -> bool {
    let size = size_of::<ANIMATIONINFO>() as u32;
    let mut info = ANIMATIONINFO { cbSize: size, iMinAnimate: 1 };
    unsafe { SystemParametersInfoW(SPI_GETANIMATION, size, Some(&mut info as *mut _ as _), Default::default()).is_err() || info.iMinAnimate != 0 }
}

pub fn minimized(h: isize) -> bool {
    unsafe { IsIconic(hwnd(h)).as_bool() }
}

/// Leave owned popups, layered surfaces, protected content, splash screens
/// and exclusive fullscreen windows entirely to their applications.
pub fn can_present(h: isize) -> bool {
    let w = hwnd(h);
    unsafe {
        let mut affinity = 0;
        let ex = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32);
        (ex & (WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)).0 == 0
            && !IsIconic(w).as_bool()
            && root_owner(h) == h
            && on_taskbar(w)
            && !title(h).is_empty()
            && GetWindowDisplayAffinity(w, &mut affinity).is_ok()
            && affinity == 0
            && fullscreen(h).is_none()
    }
}

/// Sample the actual restored frame without forcing a paint in another process.
/// An empty invalid region alone does not mean that a GPU client has presented.
pub fn painted_bounds(h: isize) -> Option<Rect> {
    let w = hwnd(h);
    unsafe {
        if !IsWindowVisible(w).as_bool() || cloaked(w) || GetUpdateRect(w, None, false).as_bool() {
            return None;
        }
        let mut bounds = RECT::default();
        DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut bounds as *mut _ as _, size_of::<RECT>() as u32).ok()?;
        (bounds.right > bounds.left && bounds.bottom > bounds.top).then(|| from(bounds))
    }
}

// Fixed-size client frames can have only two caption buttons. Resolve
// their class and styles outside the low-level mouse hook.
static COMPACT: std::sync::RwLock<Vec<(isize, u32)>> = std::sync::RwLock::new(Vec::new());

pub fn track_compact_frames(windows: &[Win]) {
    let frames = windows
        .iter()
        .filter(|w| {
            let window = hwnd(w.hwnd);
            let style = WINDOW_STYLE(unsafe { GetWindowLongW(window, GWL_STYLE) } as u32);
            let mut affinity = 0;
            style.contains(WS_MINIMIZEBOX | WS_SYSMENU)
                && (style & (WS_MAXIMIZEBOX | WS_THICKFRAME | WS_CHILD)).0 == 0
                && class(window) == "Chrome_WidgetWin_1"
                && unsafe { GetWindowDisplayAffinity(window, &mut affinity) }.is_ok()
                && affinity == 0
        })
        .map(|w| (w.hwnd, w.pid))
        .collect();
    if let Ok(mut cache) = COMPACT.write() {
        *cache = frames;
    }
}

pub fn compact_frame(h: isize) -> bool {
    h != 0 && COMPACT.try_read().is_ok_and(|list| list.iter().any(|&(win, owner)| win == h && pid(hwnd(h)) == owner))
}

fn compact_button(r: RECT, p: POINT, dpi: u32, rtl: bool) -> CaptionButton {
    if !in_button(r, p) {
        return CaptionButton::Other;
    }
    let slot = (44.0 * dpi.max(96) as f32 / 96.0).round() as i32;
    let x = if rtl { p.x - r.left } else { r.right - 1 - p.x };
    if p.y - r.top >= slot || x >= slot * 2 {
        CaptionButton::Other
    } else if x < slot {
        CaptionButton::Close
    } else {
        CaptionButton::Minimise
    }
}

/// Only identify the gesture. The application always receives the original
/// mouse input and must confirm the state change before we animate.
pub(crate) fn pointer_caption(h: isize, p: POINT) -> CaptionButton {
    let w = hwnd(h);
    unsafe {
        let mut r = RECT::default();
        if w.is_invalid() || GetWindowRect(w, &mut r).is_err() || !in_button(r, p) {
            return CaptionButton::Other;
        }
        let dpi = GetDpiForWindow(w).max(96);
        let rtl = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32).contains(WS_EX_LAYOUTRTL);
        if compact_frame(h) {
            return compact_button(r, p, dpi, rtl);
        }
        let dx = if rtl { p.x - r.left } else { r.right - p.x };
        let scale = dpi as f32 / 96.0;
        if dx as f32 <= 52.0 * scale && (p.y - r.top) as f32 <= 40.0 * scale {
            CaptionButton::Close
        } else {
            CaptionButton::Other
        }
    }
}

/// Avoid registering a thumbnail just to learn the size of a closing window.
pub fn close_bounds(h: isize) -> Option<(isize, Rect, bool)> {
    unsafe {
        let w = hwnd(h);
        let mut bounds = RECT::default();
        DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut bounds as *mut _ as _, size_of::<RECT>() as u32).ok()?;
        Some((id_of(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST)), from(bounds), IsZoomed(w).as_bool()))
    }
}

pub fn disappeared(h: isize, owner: u32) -> bool {
    let w = hwnd(h);
    unsafe { !IsWindow(Some(w)).as_bool() || pid(w) != owner || !IsWindowVisible(w).as_bool() }
}

pub fn waiting_for_dialog(h: isize) -> bool {
    let front = foreground();
    if front == 0 || front == h {
        return false;
    }
    let window = hwnd(h);
    unsafe { root_owner(front) == h || IsWindow(Some(window)).as_bool() && !windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(window).as_bool() }
}

/// One transient frame for an explicit close gesture. The shared DWM
/// thumbnail can go blank as soon as the source HWND is destroyed. Limit
/// readback to the visible foreground frame and never write pixels to disk.
pub fn closing_pixels(h: isize, owner: u32, frame: Rect, bounds: Rect) -> Option<Vec<u8>> {
    let w = hwnd(h);
    let (x, y, width, height) = (bounds.x as i32, bounds.y as i32, bounds.w as i32, bounds.h as i32);
    if width < 96 || height < 64 || width.checked_mul(height)? > 16_777_216 || bounds.x < frame.x || bounds.y < frame.y || bounds.right() > frame.right() || bounds.bottom() > frame.bottom() {
        return None;
    }
    unsafe {
        let valid = || {
            let mut affinity = 0;
            let mut visible = RECT::default();
            foreground() == h
                && pid(w) == owner
                && IsWindowVisible(w).as_bool()
                && !IsIconic(w).as_bool()
                && !cloaked(w)
                && !WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32).contains(WS_EX_LAYERED)
                && GetWindowDisplayAffinity(w, &mut affinity).is_ok()
                && affinity == 0
                && DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut visible as *mut _ as _, size_of::<RECT>() as u32).is_ok()
                && from(visible) == frame
        };
        if !valid() {
            return None;
        }
        let src = GetDC(None);
        if src.is_invalid() {
            return None;
        }
        let dst = CreateCompatibleDC(Some(src));
        if dst.is_invalid() {
            ReleaseDC(None, src);
            return None;
        }
        let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let pixels = CreateDIBSection(Some(src), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok().and_then(|image| {
            let old = SelectObject(dst, image.into());
            let ok = !old.is_invalid() && !bits.is_null() && BitBlt(dst, 0, 0, width, height, Some(src), x, y, SRCCOPY).is_ok() && GdiFlush().as_bool() && valid();
            let data = ok.then(|| std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize).to_vec());
            if !old.is_invalid() {
                SelectObject(dst, old);
            }
            let _ = DeleteObject(image.into());
            data
        });
        let _ = DeleteDC(dst);
        ReleaseDC(None, src);
        let mut pixels = pixels?;
        for pixel in pixels.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
        Some(pixels)
    }
}

/// A minimised window's current rectangle can be at (-32000,-32000). Use its restore
/// placement instead, converting workspace coordinates to desktop coordinates once.
pub fn frame(h: isize, destination: isize, remembered: Option<WindowFrame>) -> Option<WindowFrame> {
    unsafe {
        let w = hwnd(h);
        if !IsWindowVisible(w).as_bool() || cloaked(w) || hung(h) {
            return None;
        }
        let monitor = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let thumb = DwmRegisterThumbnail(hwnd(destination), w).ok()?;
        let size = DwmQueryThumbnailSourceSize(thumb);
        let _ = DwmUnregisterThumbnail(thumb);
        let size = size.ok()?;
        let (width, height) = (size.cx as f32, size.cy as f32);
        if width < 32.0 || height < 24.0 {
            return None;
        }
        let display = from(info.rcMonitor);
        let near = |x: f32, y: f32| (x - y).abs() <= 4.0;
        let same_size = |r: Rect| near(r.w, width) && near(r.h, height);
        let (bounds, crop, maximized) = if minimized(h) {
            // Snap layouts and custom title bars don't necessarily use the restore
            // rectangle reported by GetWindowPlacement. Prefer the last visible frame.
            if let Some(previous) = remembered.filter(|f| f.screen == id_of(monitor) && same_size(f.bounds)) {
                return Some(previous);
            }
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            GetWindowPlacement(w, &mut p).ok()?;
            let work = from(info.rcWork);
            if p.flags.contains(WPF_RESTORETOMAXIMIZED) || same_size(work) {
                let dpi = GetDpiForWindow(w);
                let side = (GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)).max(0) as f32;
                (work, rect(side, side, width, height), true)
            } else {
                let raw = from(p.rcNormalPosition).offset(work.x - display.x, work.y - display.y);
                // Use the real thumbnail size. Borderless apps can still have WS_THICKFRAME.
                let side = ((raw.w - width) * 0.5).round().clamp(0.0, 40.0);
                let top = (raw.h - height - side).clamp(0.0, 40.0);
                if (raw.w - width).abs() > 80.0 || (raw.h - height).abs() > 80.0 {
                    return None;
                }
                (rect(raw.x + side, raw.y + top, width, height), rect(side, top, width, height), false)
            }
        } else {
            let mut raw = RECT::default();
            let mut visible = RECT::default();
            GetWindowRect(w, &mut raw).ok()?;
            DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut visible as *mut _ as _, size_of::<RECT>() as u32).ok()?;
            let seen = from(visible);
            let left = (visible.left - raw.left).max(0) as f32;
            let top = (visible.top - raw.top).max(0) as f32;
            let crop = if same_size(from(raw)) && !same_size(seen) {
                // Some borderless windows publish their raw dimensions as thumbnail size.
                rect(left, top, seen.w.min(width - left), seen.h.min(height - top))
            } else if (seen.w - width).abs() <= 32.0 && (seen.h - height).abs() <= 32.0 {
                rect(left, top, width, height)
            } else {
                return None;
            };
            (seen, crop, IsZoomed(w).as_bool())
        };
        // A partially off-screen window is common. Clip it to the overlay when the
        // missing area is off the desktop, but don't cut through a second monitor.
        if bounds.w < 32.0
            || bounds.h < 24.0
            || crop.w < 1.0
            || crop.h < 1.0
            || (bounds.w - crop.w).abs() > 48.0
            || (bounds.h - crop.h).abs() > 48.0
            || bounds.right() <= display.x
            || bounds.bottom() <= display.y
            || bounds.x >= display.right()
            || bounds.y >= display.bottom()
        {
            return None;
        }
        if GetSystemMetrics(SM_CMONITORS) > 1 {
            for x in [bounds.x + 12.0, bounds.right() - 12.0] {
                for y in [bounds.y + 12.0, bounds.bottom() - 12.0] {
                    let other = MonitorFromPoint(POINT { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONULL);
                    if !other.0.is_null() && other != monitor {
                        return None;
                    }
                }
            }
        }
        Some(WindowFrame { screen: id_of(monitor), bounds, crop, maximized })
    }
}

/// Suppress DWM on the one window whose animation Smooth is preparing.
/// Drop the guard on cancellation as well as on a completed state change.
pub struct TransitionGuard {
    window: isize,
    owner: u32,
}

impl TransitionGuard {
    pub fn acquire(window: isize) -> Option<Self> {
        let owner = pid(hwnd(window));
        if owner == 0 || !Self::set(window, true) {
            return None;
        }
        Some(Self { window, owner })
    }

    fn set(window: isize, disabled: bool) -> bool {
        let value = BOOL::from(disabled);
        unsafe { DwmSetWindowAttribute(hwnd(window), DWMWA_TRANSITIONS_FORCEDISABLED, &value as *const _ as _, size_of::<BOOL>() as u32).is_ok() }
    }
}

impl Drop for TransitionGuard {
    fn drop(&mut self) {
        if self.owner != 0 && pid(hwnd(self.window)) == self.owner {
            Self::set(self.window, false);
        }
    }
}

/// Where window `h` goes when it is dropped at that point of the desktop. A maximised one stays
/// maximised and a full-screen one full-screen, so on the screen they are on they go nowhere.
/// Others keep their size.
pub fn landing(h: isize, x: i32, y: i32) -> Option<Landing> {
    unsafe {
        let w = hwnd(h);
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(w, &mut p).ok()?;
        let info = |m: HMONITOR| {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(m, &mut i).as_bool().then_some(i)
        };
        let dpi = |m: HMONITOR| {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            x as f32
        };
        let (was, to) = (MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST));
        let (old, new) = (info(was)?, info(to)?);
        let hidden = IsIconic(w).as_bool();
        let maximized = IsZoomed(w).as_bool() || hidden && p.flags.contains(WPF_RESTORETOMAXIMIZED);
        if maximized && !hidden && was == to {
            return None;
        }
        let mut place = from(p.rcNormalPosition);
        let mut edges = [0.0; 4];
        if !hidden && !maximized {
            let mut r = RECT::default();
            GetWindowRect(w, &mut r).ok()?;
            place = from(r);
            if r == old.rcMonitor {
                let all = from(new.rcMonitor);
                return (was != to).then_some(Landing { monitor: id_of(to), seen: all, place: all, maximized });
            }
            let mut q = RECT::default();
            if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_ok() {
                edges = [q.left - r.left, q.top - r.top, r.right - q.right, r.bottom - q.bottom].map(|e| e.max(0) as f32);
            }
        }
        let k = dpi(to) / dpi(was);
        let [l, t, r, b] = edges;
        let seen = land(((place.w - l - r) * k, (place.h - t - b) * k), (x as f32, y as f32), from(new.rcWork));
        let place = rect(seen.x - l * k, seen.y - t * k, seen.w + (l + r) * k, seen.h + (t + b) * k);
        Some(Landing { monitor: id_of(to), seen: if maximized { from(new.rcWork) } else { seen }, place, maximized })
    }
}
/// Move it there. `false` when Windows does not allow it, because the program
/// runs as administrator. A program that hangs moves when it is back.
pub fn move_to(h: isize, l: &Landing) -> bool {
    unsafe {
        let (w, r) = (hwnd(h), l.place);
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() {
            let p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                flags: WPF_ASYNCWINDOWPLACEMENT,
                showCmd: SW_SHOWNOACTIVATE.0 as u32,
                rcNormalPosition: RECT { left: r.x as i32, top: r.y as i32, right: r.right() as i32, bottom: r.bottom() as i32 },
                ..Default::default()
            };
            if SetWindowPlacement(w, &p).is_err() {
                return false;
            }
        }
        // On a screen with another scale it changes its size by itself, so it is told twice.
        for _ in 0..2 {
            if SetWindowPos(w, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS).is_err() {
                return false;
            }
        }
        if l.maximized {
            let _ = ShowWindowAsync(w, SW_MAXIMIZE);
        }
        true
    }
}
fn id_of(m: HMONITOR) -> isize {
    m.0 as isize
}
pub fn minimize(h: isize) {
    unsafe {
        // A program that runs as administrator does not take this from us, but it does take the command of its own menu.
        if !ShowWindowAsync(hwnd(h), SW_MINIMIZE).as_bool() {
            let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
        }
    }
}
/// Win+Up and Win+Down, for a window that has the buttons for it.
pub fn resize(h: isize, up: bool) {
    unsafe {
        let w = hwnd(h);
        let style = GetWindowLongW(w, GWL_STYLE) as u32;
        let (needs, to) = match (up, IsZoomed(w).as_bool()) {
            (true, _) => (WS_MAXIMIZEBOX, SW_MAXIMIZE),
            (false, true) => (WS_MAXIMIZEBOX, SW_RESTORE),
            (false, false) => (WS_MINIMIZEBOX, SW_MINIMIZE),
        };
        if style & needs.0 != 0 {
            let _ = ShowWindowAsync(w, to);
        }
    }
}
pub fn close(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
    }
}
pub fn hung(h: isize) -> bool {
    unsafe { IsHungAppWindow(hwnd(h)).as_bool() }
}
/// The process that draws the desktop.
pub fn is_shell(pid: u32) -> bool {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut p)) };
    pid == 0 || pid == p
}
/// End a program, but never the desktop.
pub fn end_task(pid: u32) -> bool {
    !is_shell(pid) && end(pid)
}
pub fn end(pid: u32) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) else { return false };
        let r = TerminateProcess(p, 1).is_ok();
        let _ = CloseHandle(p);
        r
    }
}
pub fn elevated(pid: u32) -> bool {
    use windows::Win32::Security::*;
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true };
        let mut t = HANDLE::default();
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        let ok = OpenProcessToken(p, TOKEN_QUERY, &mut t).is_ok() && GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as _), size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
        let _ = CloseHandle(t);
        let _ = CloseHandle(p);
        !ok || e.TokenIsElevated != 0
    }
}

fn is_fullscreen_window(class: &str, style: WINDOW_STYLE, zoomed: bool, r: RECT, q: RECT) -> bool {
    if matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd" | "XamlExplorerHostIslandWindow" | "IslandWindow" | "Windows.UI.Core.CoreWindow" | "ForegroundStaging" | "MultitaskingViewFrame") {
        return false;
    }
    // Programs that draw their own title bar clear `WS_CAPTION`, or resize to `rcWork` without
    // `WS_MAXIMIZE`, and while the taskbar is hidden `rcWork` is the whole screen.
    // Being maximised alone says nothing: a browser that was maximised still is while it plays a video in full
    // screen, but it has taken its frame off.
    let resizable = style.contains(WS_THICKFRAME);
    let maximised = zoomed || style.contains(WS_MAXIMIZE);
    if maximised && (resizable || style.contains(WS_CAPTION)) || resizable && !style.contains(WS_POPUP) {
        return false;
    }
    r.left <= q.left && r.top <= q.top && r.right >= q.right && r.bottom >= q.bottom
}

/// The monitor a window covers completely, taskbar area included.
pub fn fullscreen(h: isize) -> Option<isize> {
    unsafe {
        let w = hwnd(h);
        if h == 0 || !IsWindowVisible(w).as_bool() || cloaked(w) {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32);
        if overlay_style(ex) {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        let m = MonitorFromWindow(w, MONITOR_DEFAULTTONULL);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut i).as_bool() {
            return None;
        }
        let style = WINDOW_STYLE(GetWindowLongW(w, GWL_STYLE) as u32);
        is_fullscreen_window(&class(w), style, IsZoomed(w).as_bool(), r, i.rcMonitor).then_some(m.0 as isize)
    }
}
/// Does what is visible of a window reach into this part of a monitor (`left, top, right, bottom`)?
pub fn reaches(h: isize, monitor: isize, (l, t, r, b): (i32, i32, i32, i32)) -> bool {
    unsafe {
        let w = hwnd(h);
        // A maximised window hangs a little over the edges, into the next monitor.
        if IsZoomed(w).as_bool() && MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST).0 as isize != monitor {
            return false;
        }
        let mut q = RECT::default();
        // Without the invisible edges that are there to be grabbed.
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_err() && GetWindowRect(w, &mut q).is_err() {
            return false;
        }
        q.left < r && q.right > l && q.top < b && q.bottom > t
    }
}
fn is_shell_overlay(class: &str, exe: &str) -> bool {
    if matches!(class, "MultitaskingViewFrame" | "XamlExplorerHostIslandWindow" | "ForegroundStaging") {
        return true;
    }
    let name = file_stem(exe);
    name.eq_ignore_ascii_case("StartMenuExperienceHost")
        || name.eq_ignore_ascii_case("SearchHost")
        || name.eq_ignore_ascii_case("SearchApp")
        || name.eq_ignore_ascii_case("SearchUI")
        || name.eq_ignore_ascii_case("ShellExperienceHost")
}

/// Whether `h` belongs to a native Windows shell overlay (Start menu, Search, Task View, etc.).
pub fn shell_overlay(h: isize) -> bool {
    if h == 0 {
        return false;
    }
    unsafe {
        let w = hwnd(h);
        let mut p = 0;
        GetWindowThreadProcessId(w, Some(&mut p));
        if p == 0 || p == GetCurrentProcessId() {
            return false;
        }
        let c = class(w);
        if c == "ApplicationFrameWindow" {
            if let Ok(inner) = FindWindowExW(Some(w), None, w!("Windows.UI.Core.CoreWindow"), None) {
                GetWindowThreadProcessId(inner, Some(&mut p));
            }
        }
        let exe = process_path(p).unwrap_or_default();
        is_shell_overlay(&c, &exe)
    }
}

/// Windows itself says a full-screen game is running.
pub fn game_running() -> bool {
    unsafe { SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) }
}
/// Windows keeps a list of the games it has seen, for its Game Bar and Game Mode. It knows those that come from no shop
/// and those that fill the screen with an ordinary window. `exe` is a full path in small letters.
pub fn listed_game(exe: &str) -> bool {
    const LIST: &str = r"System\GameConfigStore\Children";
    /// A game started for the first time may join the list a moment later, so a no is asked about again.
    const AGAIN: Duration = Duration::from_secs(5);
    thread_local!(static LAST: RefCell<(String, bool, Option<Instant>)> = const { RefCell::new((String::new(), false, None)) });
    if exe.is_empty() {
        return false;
    }
    LAST.with_borrow_mut(|last| {
        if last.0 != exe || !last.1 && last.2.is_none_or(|t| t.elapsed() > AGAIN) {
            let yes = reg_keys(HKEY_CURRENT_USER, LIST).iter().any(|k| reg_text(HKEY_CURRENT_USER, &format!("{LIST}\\{k}"), "MatchedExeFullPath").is_some_and(|p| p.to_lowercase() == exe));
            *last = (exe.into(), yes, Some(Instant::now()));
        }
        last.1
    })
}

/// What Explorer puts its own surfaces in: the bubbles for volume and brightness, but also Alt+Tab and Task View.
const ISLAND: &str = "XamlExplorerHostIslandWindow";
/// Small enough for a bubble. The others cover the screen, or most of it.
fn bubble_size(r: RECT, screen: RECT) -> bool {
    let size = |r: RECT| (r.right - r.left, r.bottom - r.top);
    let ((w, h), (sw, sh)) = (size(r), size(screen));
    w > 0 && h > 0 && w * 3 < sw && h * 6 < sh
}
fn is_bubble(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() && bubble_size(r, m.rcMonitor)
    }
}
/// Hide it, if it is still what it was. Explorer shows it again by itself the next time, whether we are there or not.
pub fn hide_bubble(h: isize) {
    let h = hwnd(h);
    unsafe {
        if IsWindowVisible(h).as_bool() && class(h) == ISLAND && is_bubble(h) {
            // Not waiting: if Explorer hangs, the bar must not hang with it.
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Something appeared, disappeared, moved between desktops, was dropped somewhere or minimised.
    List,
    /// Press or release of an application's own minimise button.
    Caption(isize, bool),
    /// A new top-level window may still be waiting for activation or paint.
    Appeared(isize, Instant),
    ClosePress(isize),
    CloseRelease(isize),
    /// A native minimisation or restore. The window manager owns the window pixels.
    Visibility(isize, bool),
    /// A foreground window actually switched between restored and maximised.
    Zoom(ZoomChange),
    DragStart(isize),
    /// Explorer changed a directory or switched tabs.
    Directory,
    /// Another process took the foreground.
    Foreground,
    /// The window in front moved or changed size; only with `FOLLOW`.
    Moved,
    /// A taskbar window of Explorer was shown.
    Taskbar,
    /// A window like the one Windows shows the volume in; which one.
    Bubble(isize),
}

/// Only inspect captures near a title bar. The target application still owns
/// the entire gesture, including a drag off the button or a cancelled press.
pub static CLOSING: AtomicBool = AtomicBool::new(false);
pub static FOLDER_PINS: AtomicBool = AtomicBool::new(false);
pub static CAPTIONS: AtomicBool = AtomicBool::new(false);

fn in_button(r: RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaptionButton {
    Minimise,
    Close,
    Other,
}

fn title_button(info: &TITLEBARINFOEX, p: POINT) -> Option<CaptionButton> {
    // The screen rect is authoritative. WM_NCHITTEST can use different
    // coordinates for non-client controls on scaled monitors.
    const UNAVAILABLE: u32 = 0x1;
    const INVISIBLE: u32 = 0x8000;
    (2..=5).find(|&i| in_button(info.rgrect[i], p)).map(|i| match i {
        _ if info.rgstate[i] & (UNAVAILABLE | INVISIBLE) != 0 => CaptionButton::Other,
        2 => CaptionButton::Minimise,
        5 => CaptionButton::Close,
        _ => CaptionButton::Other,
    })
}

fn caption_press(w: HWND) -> CaptionButton {
    use CaptionButton::*;
    unsafe {
        let mut p = POINT::default();
        let mut r = RECT::default();
        if w.is_invalid() || GetCursorPos(&mut p).is_err() || GetWindowRect(w, &mut r).is_err() || !in_button(r, p) {
            return Other;
        }
        let dpi = GetDpiForWindow(w).max(96) as f32;
        let dx = (p.x - r.left).min(r.right - p.x) as f32 * 96.0 / dpi;
        let dy = (p.y - r.top) as f32 * 96.0 / dpi;
        if dy > 64.0 || dx > 260.0 || IsIconic(w).as_bool() {
            return Other;
        }
        if compact_frame(id(w)) {
            let rtl = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32).contains(WS_EX_LAYOUTRTL);
            return compact_button(r, p, dpi as u32, rtl);
        }
        // Bounded queries run on the WinEvent thread, never the rendering thread.
        let ask = |msg, param| {
            let mut result = 0;
            let flags = SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT;
            (SendMessageTimeoutW(w, msg, WPARAM(0), param, flags, 14, Some(&mut result)).0 != 0).then_some(result as u32)
        };
        let mut info = TITLEBARINFOEX { cbSize: size_of::<TITLEBARINFOEX>() as u32, ..Default::default() };
        if ask(WM_GETTITLEBARINFOEX, LPARAM(&mut info as *mut _ as isize)).is_some() {
            if let Some(hit) = title_button(&info, p) {
                return hit;
            }
        }
        // Some apps paint their own controls. Only consider a client hit in
        // the conventional slots, then wait for the real state change.
        let point = LPARAM(((p.x & 0xffff) | (p.y << 16)) as isize);
        match ask(WM_NCHITTEST, point) {
            Some(HTMINBUTTON) => Minimise,
            Some(HTCLOSE) => Close,
            Some(HTCLIENT) if dy <= 46.0 => {
                let rtl = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32).contains(WS_EX_LAYOUTRTL);
                let from_end = if rtl { p.x - r.left } else { r.right - p.x };
                match from_end as f32 * 96.0 / dpi {
                    0.0..=48.0 => Close,
                    92.0..=145.0 => Minimise,
                    _ => Other,
                }
            }
            _ => Other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomChange {
    pub screen: isize,
    pub window: isize,
    pub owner: u32,
    pub from: Rect,
    pub expanding: bool,
    pub started: Instant,
}

#[derive(Clone, Copy)]
struct Placement {
    window: isize,
    screen: isize,
    bounds: Rect,
    maximized: bool,
}

fn placement(w: HWND) -> Option<Placement> {
    unsafe {
        if !CAPTIONS.load(Relaxed) || w.is_invalid() || IsIconic(w).as_bool() || !IsWindowVisible(w).as_bool() {
            return None;
        }
        let style = WINDOW_STYLE(GetWindowLongW(w, GWL_STYLE) as u32);
        if !style.contains(WS_MAXIMIZEBOX) || !(style.contains(WS_CAPTION) || style.contains(WS_THICKFRAME)) {
            return None;
        }
        let mut bounds = RECT::default();
        DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut bounds as *mut _ as _, size_of::<RECT>() as u32).ok()?;
        let screen = id_of(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST));
        Some(Placement { window: id(w), screen, bounds: from(bounds), maximized: IsZoomed(w).as_bool() })
    }
}

/// IsZoomed can flip before DWM publishes the new frame, especially in
/// Explorer. Read it again shortly after the event, without waiting for paint.
pub fn zoom_target(change: ZoomChange) -> Option<Rect> {
    let h = hwnd(change.window);
    let p = placement(h)?;
    (p.screen == change.screen && p.maximized == change.expanding && pid(h) == change.owner).then_some(p.bounds)
}

fn zoom_changed(w: HWND, started: Instant) -> Option<ZoomChange> {
    // A drag out of a maximised window belongs to the pointer. Likewise a
    // minimise followed by a restore must never replay as a resize.
    if DRAGGING.get() == id(w) || id(w) != foreground() {
        return None;
    }
    let current = placement(w);
    let old = PLACEMENT.replace(current)?;
    let new = current?;
    if old.window != new.window || old.screen != new.screen || old.maximized == new.maximized {
        return None;
    }
    Some(ZoomChange { screen: new.screen, window: new.window, owner: pid(w), from: old.bounds, expanding: new.maximized, started })
}

/// Report `Change::Moved` as well.
pub static FOLLOW: AtomicBool = AtomicBool::new(false);
/// While a window is dragged it moves with every step of the mouse; this often is enough.
const MOVES: Duration = Duration::from_millis(50);

thread_local! {
    static POST: RefCell<Option<Post<Change>>> = const { RefCell::new(None) };
    static CAPTURE: Cell<Option<(isize, isize, CaptionButton)>> = const { Cell::new(None) };
    static PLACEMENT: Cell<Option<Placement>> = const { Cell::new(None) };
    static DRAGGING: Cell<isize> = const { Cell::new(0) };
    static FOLLOWED: Cell<Option<(isize, HWINEVENTHOOK)>> = const { Cell::new(None) };
    static MOVED: Cell<Option<Instant>> = const { Cell::new(None) };
    static SHOWN: Cell<Option<Instant>> = const { Cell::new(None) };
}

static WATCHER: AtomicU32 = AtomicU32::new(0);
const RECHECK: u32 = WM_APP + 1;

/// A foreground handoff can skip a WinEvent when a transient window
/// disappears. Reconcile from the shell's activation and list notifications.
pub fn reconcile_foreground() {
    let thread = WATCHER.load(Relaxed);
    if thread != 0 && (CAPTIONS.load(Relaxed) || FOLLOW.load(Relaxed)) {
        let _ = unsafe { PostThreadMessageW(thread, RECHECK, WPARAM(0), LPARAM(0)) };
    }
}

/// Watch for what the shell hook does not report. Runs on its own thread; costs nothing while nothing happens.
pub fn watch(post: Post<Change>) {
    unsafe extern "system" fn hook(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
        if obj != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
            return;
        }
        let what = match ev {
            EVENT_OBJECT_NAMECHANGE => {
                if !FOLDER_PINS.load(Relaxed) || !matches!(class(h).as_str(), "CabinetWClass" | "ExploreWClass" | "ShellTabWindowClass") {
                    return;
                }
                Change::Directory
            }
            EVENT_OBJECT_SHOW if FOLDER_PINS.load(Relaxed) && class(h) == "ShellTabWindowClass" => Change::Directory,
            EVENT_SYSTEM_CAPTURESTART => {
                if !CAPTIONS.load(Relaxed) && !CLOSING.load(Relaxed) {
                    return;
                }
                let root = unsafe { GetAncestor(h, GA_ROOT) };
                match caption_press(root) {
                    CaptionButton::Close if CLOSING.load(Relaxed) => {
                        CAPTURE.set(Some((id(h), id(root), CaptionButton::Close)));
                        Change::ClosePress(id(root))
                    }
                    CaptionButton::Minimise if CAPTIONS.load(Relaxed) && WINDOW_STYLE(unsafe { GetWindowLongW(root, GWL_STYLE) } as u32).contains(WS_MINIMIZEBOX) => {
                        CAPTURE.set(Some((id(h), id(root), CaptionButton::Minimise)));
                        Change::Caption(id(root), true)
                    }
                    _ => return,
                }
            }
            EVENT_SYSTEM_CAPTUREEND => {
                let Some((child, root, button)) = CAPTURE.get() else { return };
                if child != id(h) {
                    return;
                }
                CAPTURE.set(None);
                if button == CaptionButton::Close {
                    Change::CloseRelease(root)
                } else {
                    Change::Caption(root, false)
                }
            }
            EVENT_SYSTEM_FOREGROUND => {
                follow(h);
                Change::Foreground
            }
            // It may be on another screen now, which changes the list.
            EVENT_SYSTEM_MOVESIZESTART => {
                DRAGGING.set(id(h));
                Change::DragStart(id(h))
            }
            EVENT_SYSTEM_MOVESIZEEND => {
                DRAGGING.set(0);
                if id(h) == foreground() {
                    PLACEMENT.set(placement(h));
                }
                Change::List
            }
            EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND => {
                if ev == EVENT_SYSTEM_MINIMIZEEND && id(h) == foreground() {
                    PLACEMENT.set(placement(h));
                } else if PLACEMENT.get().is_some_and(|p| p.window == id(h)) {
                    PLACEMENT.set(None);
                }
                Change::Visibility(id(h), ev == EVENT_SYSTEM_MINIMIZESTART)
            }
            EVENT_OBJECT_LOCATIONCHANGE => {
                let now = Instant::now();
                if unsafe { GetAncestor(h, GA_ROOT) } != h {
                    return;
                }
                // Detect the state edge before throttling ordinary movement.
                if let Some(change) = zoom_changed(h, now) {
                    Change::Zoom(change)
                } else {
                    if !FOLLOW.load(Relaxed) || MOVED.get().is_some_and(|t| now - t < MOVES) {
                        return;
                    }
                    MOVED.set(Some(now));
                    Change::Moved
                }
            }
            EVENT_OBJECT_HIDE => {
                // Closing this window hides it to the tray without destroying
                // its HWND. Refresh ownership before it can be shown again.
                if !compact_frame(id(h)) {
                    return;
                }
                Change::List
            }
            EVENT_OBJECT_SHOW => {
                let name = class(h);
                if name == ISLAND && is_bubble(h) {
                    return tell(Change::Bubble(id(h)));
                }
                if !matches!(name.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                    let style = WINDOW_STYLE(unsafe { GetWindowLongW(h, GWL_STYLE) } as u32);
                    if !CAPTIONS.load(Relaxed) || style.contains(WS_CHILD) || !style.contains(WS_MINIMIZEBOX) {
                        return;
                    }
                    Change::Appeared(id(h), Instant::now())
                } else {
                    // Explorer may show it as often as we hide it. Whoever hears of it looks again a little later.
                    let now = Instant::now();
                    if SHOWN.get().is_some_and(|t| now - t < MOVES) {
                        return;
                    }
                    SHOWN.set(Some(now));
                    Change::Taskbar
                }
            }
            _ => Change::List,
        };
        tell(what);
    }
    fn tell(what: Change) {
        POST.with_borrow(|p| {
            if let Some(p) = p {
                p(what)
            }
        });
    }
    /// Places are reported for everything that moves, the pointer included, so listen to one thread only.
    fn follow(h: HWND) {
        unsafe {
            if let Some((_, old)) = FOLLOWED.take() {
                let _ = UnhookWinEvent(old);
            }
            PLACEMENT.set(placement(h));
            DRAGGING.set(0);
            if FOLLOW.load(Relaxed) || CAPTIONS.load(Relaxed) {
                let thread = GetWindowThreadProcessId(h, None);
                if thread != 0 {
                    let e = EVENT_OBJECT_LOCATIONCHANGE;
                    let listener = SetWinEventHook(e, e, None, Some(hook), 0, thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
                    if !listener.is_invalid() {
                        FOLLOWED.set(Some((id(h), listener)));
                    }
                }
            }
        }
    }
    crate::util::thread("windows", move || unsafe {
        POST.set(Some(post));
        for (a, b) in [
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            (EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_CAPTUREEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
        ] {
            SetWinEventHook(a, b, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        follow(GetForegroundWindow());
        WATCHER.store(GetCurrentThreadId(), Relaxed);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.hwnd.is_invalid() && m.message == RECHECK {
                let h = GetForegroundWindow();
                if !h.is_invalid() && FOLLOWED.get().is_none_or(|(w, _)| w != id(h)) {
                    follow(h);
                }
            } else {
                DispatchMessageW(&m);
            }
        }
        WATCHER.store(0, Relaxed);
    });
}

/// A readable name for a program without one: its file description, else the file name.
pub fn describe(exe: &str) -> String {
    use windows::Win32::Storage::FileSystem::*;
    let read = || unsafe {
        let p = HSTRING::from(exe);
        let n = GetFileVersionInfoSizeW(&p, None);
        if n == 0 {
            return None;
        }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(&p, None, n, b.as_mut_ptr() as _).ok()?;
        let (mut q, mut len) = (std::ptr::null_mut(), 0u32);
        if !VerQueryValueW(b.as_ptr() as _, w!(r"\VarFileInfo\Translation"), &mut q, &mut len).as_bool() || len < 4 {
            return None;
        }
        let t = std::slice::from_raw_parts(q as *const u16, 2);
        let key = HSTRING::from(format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", t[0], t[1]));
        if !VerQueryValueW(b.as_ptr() as _, &key, &mut q, &mut len).as_bool() || len < 2 {
            return None;
        }
        let s = text(std::slice::from_raw_parts(q as *const u16, len as usize));
        (!s.trim().is_empty()).then(|| s.trim().to_string())
    };
    read().unwrap_or_else(|| file_stem(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_shows_the_icon_it_was_given() {
        unsafe {
            let w = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("icon"), WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            assert!(icon(id(w)).is_none());
            let i = LoadIconW(None, IDI_WARNING).unwrap();
            SendMessageW(w, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(i.0 as isize)));
            assert!(icon(id(w)).is_some_and(|p| p.w > 0 && p.bgra.iter().any(|b| *b != 0)));
            DestroyWindow(w).unwrap();
            assert!(icon(id(w)).is_none(), "gone");
        }
    }

    #[test]
    fn compact_frame_uses_two_adjacent_client_buttons_at_physical_dpi() {
        use CaptionButton::*;
        for (dpi, slot) in [(96, 44), (120, 55), (144, 66), (192, 88)] {
            let r = RECT { left: -1600, top: 100, right: -225, bottom: 1050 };
            for rtl in [false, true] {
                let hit = |x, y| compact_button(r, POINT { x: if rtl { r.left + x } else { r.right - 1 - x }, y: r.top + y }, dpi, rtl);
                assert_eq!(hit(0, 0), Close);
                assert_eq!(hit(slot - 1, slot - 1), Close);
                assert_eq!(hit(slot, 1), Minimise);
                assert_eq!(hit(slot * 2 - 1, slot - 1), Minimise);
                assert_eq!(hit(slot * 2, 1), Other);
                assert_eq!(hit(slot, slot), Other);
                assert_eq!(hit(-1, 0), Other);
            }
        }
    }

    #[test]
    fn caption_hit_uses_physical_button_edges_even_on_a_negative_monitor() {
        use CaptionButton::*;
        let mut title = TITLEBARINFOEX::default();
        title.rgrect[2] = RECT { left: -197, top: 0, right: -137, bottom: 38 };
        title.rgrect[3] = RECT { left: -137, top: 0, right: -77, bottom: 38 };
        title.rgrect[5] = RECT { left: -77, top: 0, right: -17, bottom: 38 };
        for (x, y, hit) in [(-197, 0, Some(Minimise)), (-138, 37, Some(Minimise)), (-137, 0, Some(Other)), (-77, 10, Some(Close)), (-180, 38, None)] {
            assert_eq!(title_button(&title, POINT { x, y }), hit);
        }
        for disabled in [0x1, 0x8000] {
            title.rgstate[2] = disabled;
            assert_eq!(title_button(&title, POINT { x: -162, y: 18 }), Some(Other));
            title.rgstate[5] = disabled;
            assert_eq!(title_button(&title, POINT { x: -31, y: 18 }), Some(Other));
        }
    }
    #[test]
    fn a_program_windows_never_saw_as_a_game_is_not_listed() {
        assert!(!listed_game(""));
        assert!(!listed_game(r"c:\windows\explorer.exe"));
    }
    #[test]
    #[ignore = "needs a computer that has played something"]
    fn games_windows_has_seen_are_listed() {
        let list = r"System\GameConfigStore\Children";
        let all: Vec<_> = reg_keys(HKEY_CURRENT_USER, list).iter().filter_map(|k| reg_text(HKEY_CURRENT_USER, &format!("{list}\\{k}"), "MatchedExeFullPath")).collect();
        assert!(!all.is_empty());
        for p in all {
            assert!(listed_game(&p.to_lowercase()), "{p}");
        }
    }
    #[test]
    fn borderless_maximised_windows_are_not_full_screen() {
        let screen = RECT { left: 0, top: 0, right: 2560, bottom: 1600 };
        let over = RECT { left: -7, top: -7, right: 2567, bottom: 1607 };
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP, false, screen, screen));
        assert!(is_fullscreen_window("UnityWndClass", WINDOW_STYLE(0), false, screen, screen));
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_MAXIMIZE | WS_SYSMENU, true, screen, screen), "a video in a browser that was maximised");
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZE, true, over, screen));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP | WS_THICKFRAME | WS_MAXIMIZE, true, screen, screen));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_THICKFRAME, false, screen, screen));
        assert!(!is_fullscreen_window("IslandWindow", WS_POPUP, false, screen, screen));
        assert!(!is_fullscreen_window("Windows.UI.Core.CoreWindow", WS_POPUP, false, screen, screen));
    }
    #[test]
    fn a_bubble_is_small() {
        let screen = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        assert!(bubble_size(RECT { left: 2734, top: 960, right: 3026, bottom: 1037 }, screen));
        assert!(!bubble_size(screen, screen), "Task View");
        assert!(!bubble_size(RECT { left: 2200, top: 300, right: 3500, bottom: 700 }, screen), "Alt+Tab");
        assert!(!bubble_size(RECT::default(), screen));
    }
    #[test]
    fn click_through_and_overlay_styles() {
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST));
        assert!(!click_through(WS_EX_TRANSPARENT));
        assert!(!click_through(WS_EX_LAYERED));
        assert!(!click_through(WINDOW_EX_STYLE(0)));
        assert!(overlay_style(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(overlay_style(WS_EX_NOACTIVATE));
        assert!(!overlay_style(WS_EX_TOOLWINDOW));
        assert!(!overlay_style(WS_EX_TOPMOST));
    }
    #[test]
    fn shell_overlay_identifies_windows_start_and_excludes_desktop_and_apps() {
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe"));
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\SearchHost.exe"));
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\ShellExperienceHost_cw5n1h2txyewy\ShellExperienceHost.exe"));
        assert!(is_shell_overlay("MultitaskingViewFrame", r"C:\Windows\explorer.exe"));
        assert!(is_shell_overlay("XamlExplorerHostIslandWindow", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("Progman", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("WorkerW", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("CabinetWClass", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("Chrome_WidgetWin_1", r"C:\Program Files\Google\Chrome\Application\chrome.exe"));
        assert!(!is_shell_overlay("GLFW30", r"C:\Program Files\Java\bin\javaw.exe"));
    }
}
