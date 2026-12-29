//! Smooth Files: one persistent top-level window owned by the shell process.
use crate::files_view::{glass_surface, FilesView};
use crate::jobs::{self, Link};
use crate::state::State;
use smooth_compose::{Gfx, Layer};
use smooth_core::config::Glass;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_platform::util;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, ScreenToClient, UpdateWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

const CLASS: PCWSTR = w!("SmoothFiles");
const HEADER: f32 = 44.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Right,
}

/// Pointer events carry physical client pixels; `Key` carries a virtual-key code.
#[derive(Clone, Debug, PartialEq)]
pub enum FilesEvent {
    Active(bool),
    Close,
    Size(u32, u32),
    Dpi(u32),
    Appearance,
    Uia(crate::files_uia::UiaAct),
    Move(i32, i32),
    Press(PointerButton, i32, i32),
    DoubleClick(PointerButton, i32, i32),
    Release(PointerButton, i32, i32),
    Wheel(i32),
    Key(u16, bool),
    Char(char),
}

thread_local! {
    static QUEUE: RefCell<VecDeque<(isize, FilesEvent)>> = const { RefCell::new(VecDeque::new()) };
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static CLOSE_SENT: Cell<bool> = const { Cell::new(false) };
    static HIGH: Cell<u16> = const { Cell::new(0) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static MIN_SIZE: Cell<(i32, i32)> = const { Cell::new((640, 420)) };
}

/// Queue an accessibility action for the Files UI thread; never mutate state from a COM callback.
pub(crate) fn uia_act(win: isize, act: crate::files_uia::UiaAct) {
    QUEUE.with_borrow_mut(|q| q.push_back((win, FilesEvent::Uia(act))));
}

fn enqueue(q: &mut VecDeque<(isize, FilesEvent)>, id: isize, e: FilesEvent) {
    // Coalesce adjacent high-frequency events for the same window; never drop input edges.
    let replace = matches!(e, FilesEvent::Size(..) | FilesEvent::Dpi(_) | FilesEvent::Move(..) | FilesEvent::Appearance)
        && q.back().is_some_and(|(qh, qe)| {
            *qh == id
                && matches!(
                    (qe, &e),
                    (FilesEvent::Size(..), FilesEvent::Size(..))
                        | (FilesEvent::Dpi(_), FilesEvent::Dpi(_))
                        | (FilesEvent::Move(..), FilesEvent::Move(..))
                        | (FilesEvent::Appearance, FilesEvent::Appearance)
                )
        });
    if replace {
        q.pop_back();
    }
    q.push_back((id, e));
}

fn push(h: HWND, e: FilesEvent) {
    let id = h.0 as isize;
    QUEUE.with_borrow_mut(|q| enqueue(q, id, e));
}

pub fn next_event() -> Option<(isize, FilesEvent)> {
    QUEUE.with_borrow_mut(|q| q.pop_front())
}

pub fn register() -> Result<()> {
    if REGISTERED.get() {
        return Ok(());
    }
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: hi.into(),
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(Error::from_thread());
        }
    }
    REGISTERED.set(true);
    Ok(())
}

fn dpi(h: HWND) -> u32 {
    unsafe { GetDpiForWindow(h).max(96) }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let x = (l.0 & 0xffff) as i16 as i32;
        let y = ((l.0 >> 16) & 0xffff) as i16 as i32;
        match m {
            WM_ERASEBKGND => LRESULT(1),
            WM_GETOBJECT => {
                if let Some(r) = crate::files_uia::answer(h, w, l) {
                    r
                } else {
                    DefWindowProcW(h, m, w, l)
                }
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(h, &mut ps);
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            WM_CLOSE => {
                if !CLOSE_SENT.replace(true) {
                    push(h, FilesEvent::Close);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                crate::files_uia::forget(util::id(h));
                if !CLOSE_SENT.replace(true) {
                    push(h, FilesEvent::Close);
                }
                LRESULT(0)
            }
            WM_ACTIVATE => {
                push(h, FilesEvent::Active(w.0 & 0xffff != WA_INACTIVE as usize));
                DefWindowProcW(h, m, w, l)
            }
            WM_SIZE => {
                push(h, FilesEvent::Size((l.0 & 0xffff) as u32, ((l.0 >> 16) & 0xffff) as u32));
                LRESULT(0)
            }
            WM_MOVE => LRESULT(0),
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
                // Queue, never mutate state or rebuild visuals from inside the window procedure.
                push(h, FilesEvent::Appearance);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let nd = ((w.0 >> 16) & 0xffff) as u32;
                let sc = nd.max(96) as f32 / 96.0;
                SCALE.set(sc);
                let r = &*(l.0 as *const RECT);
                let mon = MonitorFromRect(r, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                if GetMonitorInfoW(mon, &mut mi).as_bool() {
                    MIN_SIZE.set(min_track_size(mi.rcWork.right - mi.rcWork.left, mi.rcWork.bottom - mi.rcWork.top, sc, (640.0, 420.0)));
                }
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                push(h, FilesEvent::Dpi(nd));
                LRESULT(0)
            }
            WM_GETMINMAXINFO => {
                let mmi = &mut *(l.0 as *mut MINMAXINFO);
                let (mw, mh) = MIN_SIZE.get();
                mmi.ptMinTrackSize = POINT { x: mw, y: mh };
                LRESULT(0)
            }
            WM_NCLBUTTONDOWN => {
                // The window uses a custom-drawn caption, so perform caption button actions here.
                let hit = w.0;
                if hit == HTCLOSE as usize {
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                    LRESULT(0)
                } else if hit == HTMAXBUTTON as usize {
                    let cmd = if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE };
                    let _ = ShowWindow(h, cmd);
                    LRESULT(0)
                } else if hit == HTMINBUTTON as usize {
                    let _ = ShowWindow(h, SW_MINIMIZE);
                    LRESULT(0)
                } else {
                    DefWindowProcW(h, m, w, l)
                }
            }
            WM_NCHITTEST => {
                let r = DefWindowProcW(h, m, w, l);
                if r.0 == HTCLIENT as isize {
                    let mut pt = POINT { x, y };
                    let _ = ScreenToClient(h, &mut pt);
                    let mut rc = RECT::default();
                    let _ = GetClientRect(h, &mut rc);
                    let s = SCALE.get();
                    if let Some(hit) = caption_hit(rc.right as f32 / s, rc.bottom as f32 / s, pt.x as f32 / s, pt.y as f32 / s) {
                        return LRESULT(match hit {
                            CaptionHit::Close => HTCLOSE,
                            CaptionHit::Maximize => HTMAXBUTTON,
                            CaptionHit::Minimize => HTMINBUTTON,
                            CaptionHit::Caption => HTCAPTION,
                        } as isize);
                    }
                }
                r
            }
            WM_MOUSEMOVE => {
                push(h, FilesEvent::Move(x, y));
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                push(h, FilesEvent::Press(PointerButton::Left, x, y));
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                push(h, FilesEvent::DoubleClick(PointerButton::Left, x, y));
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                push(h, FilesEvent::Release(PointerButton::Left, x, y));
                LRESULT(0)
            }
            WM_RBUTTONDOWN => {
                push(h, FilesEvent::Press(PointerButton::Right, x, y));
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                push(h, FilesEvent::Release(PointerButton::Right, x, y));
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                push(h, FilesEvent::Wheel((w.0 >> 16) as i16 as i32));
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                push(h, FilesEvent::Key(w.0 as u16, false));
                DefWindowProcW(h, m, w, l)
            }
            WM_KEYUP | WM_SYSKEYUP => {
                push(h, FilesEvent::Key(w.0 as u16, true));
                DefWindowProcW(h, m, w, l)
            }
            WM_CHAR => {
                let u = w.0 as u16;
                if (0xD800..0xDC00).contains(&u) {
                    HIGH.set(u);
                } else {
                    let pair = [HIGH.take(), u];
                    let s = if (0xDC00..0xE000).contains(&u) { &pair[..] } else { &pair[1..] };
                    if let Some(Ok(c)) = char::decode_utf16(s.iter().copied()).next() {
                        push(h, FilesEvent::Char(c));
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// Hit-test result for the custom-drawn caption, in logical DIPs.
trait BackdropOps {
    fn set_visible(&mut self, on: bool) -> bool;
    fn set_host_backdrop(&mut self, on: bool) -> bool;
}

struct WindowBackdrop<'a> {
    hwnd: isize,
    backdrop: &'a SpriteVisual,
}

impl BackdropOps for WindowBackdrop<'_> {
    fn set_visible(&mut self, on: bool) -> bool {
        self.backdrop.SetIsVisible(on).is_ok()
    }

    fn set_host_backdrop(&mut self, on: bool) -> bool {
        let value = BOOL(on as i32);
        unsafe { DwmSetWindowAttribute(util::hwnd(self.hwnd), DWMWA_USE_HOSTBACKDROPBRUSH, &value as *const _ as _, 4).is_ok() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BackdropResult {
    active: bool,
    repaint: bool,
}

/// Apply visibility + DWM host-backdrop state with rollback; any failure fails closed to an opaque surface.
fn resync_backdrop(want: bool, ops: &mut impl BackdropOps) -> BackdropResult {
    if !want {
        let _ = ops.set_visible(false);
        let _ = ops.set_host_backdrop(false);
        return BackdropResult { active: false, repaint: true };
    }
    let shown = ops.set_visible(true);
    let attr = ops.set_host_backdrop(true);
    if !(shown && attr) {
        let _ = ops.set_visible(false);
        let _ = ops.set_host_backdrop(false);
        return BackdropResult { active: false, repaint: true };
    }
    BackdropResult { active: true, repaint: true }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptionHit {
    Close,
    Maximize,
    Minimize,
    Caption,
}

/// Caption control geometry shared by painting and hit-testing.
pub(crate) fn caption_hit(w: f32, h: f32, x: f32, y: f32) -> Option<CaptionHit> {
    let header = HEADER.min(h);
    if w <= 0.0 || h <= 0.0 || x < 0.0 || y < 0.0 || x >= w || y >= header {
        return None;
    }
    let bw = 46.0;
    let from_right = w - x;
    if x >= w - 3.0 * bw {
        Some(if from_right <= bw {
            CaptionHit::Close
        } else if from_right <= 2.0 * bw {
            CaptionHit::Maximize
        } else {
            CaptionHit::Minimize
        })
    } else {
        Some(CaptionHit::Caption)
    }
}

/// Minimum tracking size in physical pixels, never larger than the work area.
pub(crate) fn min_track_size(work_w: i32, work_h: i32, scale: f32, min: (f32, f32)) -> (i32, i32) {
    let w = (min.0 * scale).round().min(work_w.max(0) as f32);
    let h = (min.1 * scale).round().min(work_h.max(0) as f32);
    (w as i32, h as i32)
}

/// Preferred logical size × scale, centered in the work area with a 24-DIP margin;
/// falls back to the full work area when it is smaller than the minimum.
pub(crate) fn place_in_work_area(work: (i32, i32, i32, i32), scale: f32, preferred: (f32, f32), min: (f32, f32)) -> (i32, i32, i32, i32) {
    let (wx, wy, ww, wh) = work;
    let margin = (24.0 * scale).round() as i32;
    let max_w = (ww - 2 * margin).max(0);
    let max_h = (wh - 2 * margin).max(0);
    let min_w = (min.0 * scale).round() as i32;
    let min_h = (min.1 * scale).round() as i32;
    if max_w < min_w || max_h < min_h {
        return (wx, wy, ww.max(0), wh.max(0));
    }
    let w = ((preferred.0 * scale).round() as i32).clamp(min_w, max_w);
    let h = ((preferred.1 * scale).round() as i32).clamp(min_h, max_h);
    let x = wx + (ww - w) / 2;
    let y = wy + (wh - h) / 2;
    (x, y, w, h)
}

fn close_closable<T: windows::core::Interface>(value: &T) {
    if let Ok(closable) = value.cast::<windows::Foundation::IClosable>() {
        let _ = closable.Close();
    }
}

pub struct FilesWindow {
    hwnd: isize,
    _target: Option<DesktopWindowTarget>,
    _root: Option<ContainerVisual>,
    backdrop: Option<SpriteVisual>,
    glass: bool,
    high_contrast: bool,
    layer: Option<Layer>,
    view: FilesView,
    link: Link,
    active: Option<(u64, Arc<AtomicBool>)>,
    pending: Option<(PathBuf, Option<PathBuf>)>,
    watch: Option<(u64, PathBuf, Sender<()>)>,
    next_watch: u64,
}

/// Pure productivity policy for live host-backdrop glass: uncertain OS query or High Contrast is opaque.
fn appearance_glass(transparency: bool, live_configured: bool, win11: bool, high_contrast: bool) -> bool {
    transparency && live_configured && win11 && !high_contrast
}

impl FilesWindow {
    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    pub fn focus(&self) {
        if self.hwnd != 0 {
            util::foreground(util::hwnd(self.hwnd));
            unsafe {
                let _ = SetFocus(Some(util::hwnd(self.hwnd)));
            }
        }
    }

    pub fn scale(&self) -> f32 {
        if self.hwnd == 0 {
            1.0
        } else {
            dpi(util::hwnd(self.hwnd)) as f32 / 96.0
        }
    }

    pub fn logical_size(&self) -> (f32, f32) {
        if self.hwnd == 0 {
            return (0.0, 0.0);
        }
        let hwnd = util::hwnd(self.hwnd);
        let mut r = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut r) }.is_err() {
            return (0.0, 0.0);
        }
        let scale = dpi(hwnd) as f32 / 96.0;
        (r.right as f32 / scale, r.bottom as f32 / scale)
    }

    pub(crate) fn view_mut(&mut self) -> &mut FilesView {
        &mut self.view
    }

    /// Re-evaluate OS appearance without replacing the window or changing folder/history/focus/selection/scroll.
    pub fn resync_appearance(&mut self, st: &State) -> Result<()> {
        if self.hwnd == 0 {
            return Ok(());
        }
        let hc = util::high_contrast();
        self.high_contrast = hc;
        let want = appearance_glass(st.look.transparency, st.cfg.look.glass == Glass::Live, util::win11(), hc);
        let result = if let Some(backdrop) = &self.backdrop {
            let mut ops = WindowBackdrop { hwnd: self.hwnd, backdrop };
            resync_backdrop(want, &mut ops)
        } else {
            BackdropResult { active: false, repaint: true }
        };
        self.glass = result.active;
        self.repaint(st)
    }

    fn title(&self) -> String {
        format!("{} — {}", tr("Files"), self.view.folder().display())
    }

    fn sync_title(&self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = SetWindowTextW(util::hwnd(self.hwnd), &HSTRING::from(self.title()));
            }
        }
    }

    /// Open or reuse the persistent window and show a folder. Repeated navigation cancels the active listing and
    /// keeps only the latest pending request.
    pub fn show(&mut self, folder: PathBuf, select: Option<PathBuf>) {
        if self.hwnd == 0 {
            return;
        }
        unsafe {
            if IsIconic(util::hwnd(self.hwnd)).as_bool() {
                let _ = ShowWindow(util::hwnd(self.hwnd), SW_RESTORE);
            }
        }
        self.focus();
        push(util::hwnd(self.hwnd), FilesEvent::Active(true));
        self.request(folder, select);
    }

    fn request(&mut self, folder: PathBuf, select: Option<PathBuf>) {
        if self.active.is_some() {
            if let Some((_, cancel)) = &self.active {
                cancel.store(true, Ordering::Relaxed);
            }
            self.pending = Some((folder, select));
            return;
        }
        self.start(folder, select);
    }

    fn ensure_watch(&mut self, folder: &PathBuf) {
        if self.watch.as_ref().is_some_and(|(_, wf, _)| wf == folder) {
            return;
        }
        self.watch = None;
        self.next_watch = self.next_watch.wrapping_add(1).max(1);
        let token = self.next_watch;
        let (stop, rx) = channel::<()>();
        jobs::files_watch(&self.link, self.view.session(), folder.clone(), token, rx);
        self.watch = Some((token, folder.clone(), stop));
    }

    fn start(&mut self, folder: PathBuf, select: Option<PathBuf>) {
        self.ensure_watch(&folder);
        let id = self.view.show(folder.clone(), select);
        let cancel = Arc::new(AtomicBool::new(false));
        jobs::files_list(&self.link, self.view.session(), id, folder, cancel.clone());
        self.active = Some((id, cancel));
        self.sync_title();
    }

    pub fn refresh(&mut self) {
        let folder = self.view.folder().to_path_buf();
        self.request(folder, None);
    }

    /// A listing worker finished (success, cancellation or error). Returns true when the message belonged to this
    /// window session and the caller should repaint.
    pub fn on_listing(&mut self, window: u64, id: u64, folder: PathBuf, result: std::result::Result<Vec<smooth_platform::folder::Row>, smooth_platform::folder::ListError>, h: f32) -> bool {
        if !self.view.accepts(window) {
            return false;
        }
        let current = self.active.as_ref().is_some_and(|(active_id, _)| *active_id == id);
        if !current {
            return false;
        }
        if self.pending.is_some() {
            // A newer navigation already superseded this listing. Drop its result without touching the view.
            self.active = None;
        } else if self.view.active_request_folder().is_some_and(|f| f == folder) {
            let _ = self.view.apply_listing(id, folder, result);
            self.active = None;
        } else {
            // Same id but a protocol-wrong folder: neither mutate the view nor consume the active slot.
            return false;
        }
        if self.active.is_none() {
            if let Some((pending_folder, pending_select)) = self.pending.take() {
                self.start(pending_folder, pending_select);
            }
        }
        self.view.clamp_scroll(h);
        self.sync_title();
        true
    }

    /// A directory notification arrived. Only current session/folder/token events schedule a refresh; bursts
    /// coalesce into at most one pending refresh, never overwriting a pending navigation.
    pub fn on_watch(&mut self, window: u64, folder: PathBuf, watch: u64, _h: f32) -> bool {
        if !self.view.accepts(window) {
            return false;
        }
        if !self.watch.as_ref().is_some_and(|(token, wf, _)| *token == watch && *wf == folder) {
            return false;
        }
        if self.active.is_some() {
            if self.pending.is_none() {
                self.pending = Some((folder, None));
            }
        } else {
            self.start(folder, None);
        }
        true
    }

    pub fn on_places(&mut self, window: u64, places: Vec<smooth_platform::folder::Place>) -> bool {
        if !self.view.accepts(window) {
            return false;
        }
        self.view.set_places(places);
        true
    }

    pub fn raise_uia_event(&self, path: &std::path::Path, invoke: bool) {
        if self.hwnd != 0 {
            crate::files_uia::raise_event(self.hwnd, path, invoke);
        }
    }

    pub fn close(&mut self) {
        if let Some((_, cancel)) = self.active.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.pending = None;
        self.watch = None;
        self.view = FilesView::new(PathBuf::new());
        let h = self.hwnd;
        self.hwnd = 0;
        if let Some(backdrop) = self.backdrop.take() {
            close_closable(&backdrop);
        }
        self.layer = None;
        if let Some(root) = self._root.take() {
            close_closable(&root);
        }
        if let Some(target) = self._target.take() {
            close_closable(&target);
        }
        if h != 0 {
            crate::files_uia::forget(h);
            CLOSE_SENT.set(true);
            unsafe {
                let _ = DestroyWindow(util::hwnd(h));
            }
        }
    }

    pub(crate) fn repaint(&mut self, st: &State) -> Result<()> {
        let (Some(h), Some(layer)) = ((self.hwnd != 0).then_some(self.hwnd), self.layer.as_ref()) else {
            return Ok(());
        };
        let hwnd = util::hwnd(h);
        let mut r = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut r) }.is_err() {
            return Err(Error::from_thread());
        }
        if r.right <= 0 || r.bottom <= 0 {
            return Ok(());
        }
        let scale = dpi(hwnd) as f32 / 96.0;
        let (w, hgt) = (r.right as f32 / scale, r.bottom as f32 / scale);
        if let Some(backdrop) = &self.backdrop {
            backdrop.SetSize(Vector2 { X: r.right as f32, Y: r.bottom as f32 })?;
            backdrop.SetOffset(Vector3 { X: 0.0, Y: 0.0, Z: 0.0 })?;
        }
        let hc = self.high_contrast;
        self.view.set_high_contrast(hc);
        let pal = if hc { crate::files_view::high_contrast_palette() } else { st.pal };
        let base = glass_surface(&pal, self.glass);
        let view = &self.view;
        layer.paint(w, hgt, scale, |p| {
            p.fill(rect(0.0, 0.0, w, hgt), 0.0, base);
            view.paint(p, w, hgt, &pal);
        })?;
        crate::files_uia::publish(h, &self.view, w, hgt, scale);
        Ok(())
    }
}

impl Drop for FilesWindow {
    fn drop(&mut self) {
        self.close();
    }
}

pub fn open(folder: PathBuf, select: Option<PathBuf>, gfx: Rc<Gfx>, st: &State, link: Link) -> Result<FilesWindow> {
    register()?;
    unsafe {
        let mut p = POINT::default();
        let (cx, cy) = util::cursor();
        p.x = cx;
        p.y = cy;
        let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return Err(E_FAIL.into());
        }
        let mut dx = 96u32;
        let mut dy = 96u32;
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let scale = dx.max(96) as f32 / 96.0;
        let work = (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right - mi.rcWork.left, mi.rcWork.bottom - mi.rcWork.top);
        let (x, y, w, h) = place_in_work_area(work, scale, (1000.0, 680.0), (640.0, 420.0));
        SCALE.set(scale);
        MIN_SIZE.set(min_track_size(work.2, work.3, scale, (640.0, 420.0)));
        CLOSE_SENT.set(false);
        HIGH.set(0);
        QUEUE.with_borrow_mut(|q| q.clear());
        let title = HSTRING::from(format!("{} — {}", tr("Files"), folder.display()));
        let hi = GetModuleHandleW(None)?;
        let can_glass = util::win11();
        let high_contrast = util::high_contrast();
        let live = appearance_glass(st.look.transparency, st.cfg.look.glass == Glass::Live, can_glass, high_contrast);
        // Win11 windows keep a capable (hidden) backdrop so opaque -> live and HC off need no recreate.
        let ex = if can_glass { WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP } else { WS_EX_APPWINDOW };
        let hwnd = CreateWindowExW(ex, CLASS, &title, WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU, x, y, w, h, None, None, Some(hi.into()), None)?;
        let hwnd_isize = hwnd.0 as isize;
        let build = (|| -> Result<(DesktopWindowTarget, ContainerVisual, Layer, Option<SpriteVisual>)> {
            let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)?;
            let root = gfx.compositor.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            let mut backdrop = None;
            if can_glass {
                let made = (|| -> Result<SpriteVisual> {
                    let on = BOOL(live as i32);
                    DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4)?;
                    let visual = gfx.compositor.CreateSpriteVisual()?;
                    let brush = gfx.compositor.CreateHostBackdropBrush()?;
                    visual.SetBrush(&brush)?;
                    visual.SetIsVisible(live)?;
                    root.Children()?.InsertAtBottom(&visual)?;
                    Ok(visual)
                })();
                if let Ok(visual) = made {
                    backdrop = Some(visual);
                }
            }
            let layer = gfx.layer()?;
            root.Children()?.InsertAtTop(&layer.visual)?;
            Ok((target, root, layer, backdrop))
        })();
        match build {
            Ok((target, root, layer, backdrop)) => {
                let glass = backdrop.is_some() && live;
                let view = FilesView::new(folder.clone());
                let session = view.session();
                let mut win = FilesWindow {
                    hwnd: hwnd_isize,
                    _target: Some(target),
                    _root: Some(root),
                    backdrop,
                    glass,
                    high_contrast,
                    layer: Some(layer),
                    view,
                    link,
                    active: None,
                    pending: None,
                    watch: None,
                    next_watch: 0,
                };
                jobs::files_places(&win.link, session);
                let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
                let _ = UpdateWindow(hwnd);
                win.focus();
                win.request(folder, select);
                if let Err(e) = win.repaint(st) {
                    win.close();
                    return Err(e);
                }
                Ok(win)
            }
            Err(e) => {
                CLOSE_SENT.set(true);
                let _ = DestroyWindow(hwnd);
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeOps {
        visible: bool,
        host: bool,
        fail_visible: bool,
        fail_host: bool,
        calls: Vec<(&'static str, bool)>,
    }
    impl BackdropOps for FakeOps {
        fn set_visible(&mut self, on: bool) -> bool {
            self.calls.push(("visible", on));
            if self.fail_visible {
                return false;
            }
            self.visible = on;
            true
        }
        fn set_host_backdrop(&mut self, on: bool) -> bool {
            self.calls.push(("host", on));
            if self.fail_host {
                return false;
            }
            self.host = on;
            true
        }
    }

    #[test]
    fn backdrop_transition_opaque_to_live_glass() {
        let mut ops = FakeOps::default();
        let r = resync_backdrop(appearance_glass(true, true, true, false), &mut ops);
        assert!(r.active && r.repaint);
        assert!(ops.visible && ops.host);
        assert_eq!(ops.calls, vec![("visible", true), ("host", true)]);
    }

    #[test]
    fn backdrop_transition_live_to_high_contrast_hides_and_opaque() {
        let mut ops = FakeOps { visible: true, host: true, ..Default::default() };
        let want = appearance_glass(true, true, true, true);
        assert!(!want);
        let r = resync_backdrop(want, &mut ops);
        assert!(!r.active && r.repaint);
        assert!(!ops.visible && !ops.host);
        assert_eq!(ops.calls, vec![("visible", false), ("host", false)]);
    }

    #[test]
    fn backdrop_transition_high_contrast_to_live_glass_restores() {
        let mut ops = FakeOps::default();
        let r = resync_backdrop(appearance_glass(true, true, true, false), &mut ops);
        assert!(r.active && r.repaint);
        assert!(ops.visible && ops.host);
    }

    #[test]
    fn backdrop_fault_injection_disables_live_and_rolls_back() {
        let mut ops = FakeOps { fail_host: true, ..Default::default() };
        let r = resync_backdrop(true, &mut ops);
        assert!(!r.active && r.repaint);
        assert!(!ops.visible && !ops.host);
        assert_eq!(ops.calls, vec![("visible", true), ("host", true), ("visible", false), ("host", false)]);
    }

    #[test]
    fn backdrop_visibility_fault_also_rolls_back() {
        let mut ops = FakeOps { fail_visible: true, ..Default::default() };
        let r = resync_backdrop(true, &mut ops);
        assert!(!r.active && r.repaint);
        assert!(!ops.visible && !ops.host);
    }

    #[test]
    fn appearance_policy_falls_back_in_high_contrast_and_redraws_never() {
        assert!(appearance_glass(true, true, true, false));
        assert!(!appearance_glass(true, true, true, true));
        assert!(!appearance_glass(false, true, true, false));
        assert!(!appearance_glass(true, false, true, false));
        assert!(!appearance_glass(true, true, false, false));
    }

    #[test]
    fn place_in_work_area_centers_clamps_and_handles_dpi() {
        assert_eq!(place_in_work_area((0, 0, 1920, 1040), 1.0, (1000.0, 680.0), (640.0, 420.0)), (460, 180, 1000, 680));
        assert_eq!(place_in_work_area((0, 0, 1920, 1040), 1.5, (1000.0, 680.0), (640.0, 420.0)), (210, 36, 1500, 968));
        assert_eq!(place_in_work_area((0, 0, 800, 500), 1.0, (1000.0, 680.0), (640.0, 420.0)), (24, 24, 752, 452));
        assert_eq!(place_in_work_area((0, 0, 300, 200), 1.0, (1000.0, 680.0), (640.0, 420.0)), (0, 0, 300, 200));
    }

    #[test]
    fn place_in_work_area_handles_negative_origin_and_tiny_work() {
        assert_eq!(place_in_work_area((-1920, 100, 1920, 1040), 1.0, (1000.0, 680.0), (640.0, 420.0)), (-1460, 280, 1000, 680));
        assert_eq!(place_in_work_area((-1920, 100, 300, 200), 1.5, (1000.0, 680.0), (640.0, 420.0)), (-1920, 100, 300, 200));
    }

    #[test]
    fn caption_hit_matches_painted_button_boundaries() {
        use CaptionHit::*;
        let (w, h) = (1000.0, 600.0);
        assert_eq!(caption_hit(w, h, 985.0, 10.0), Some(Close));
        assert_eq!(caption_hit(w, h, 954.0, 10.0), Some(Close));
        assert_eq!(caption_hit(w, h, 953.9, 10.0), Some(Maximize));
        assert_eq!(caption_hit(w, h, 908.0, 10.0), Some(Maximize));
        assert_eq!(caption_hit(w, h, 907.9, 10.0), Some(Minimize));
        assert_eq!(caption_hit(w, h, 862.0, 10.0), Some(Minimize));
        assert_eq!(caption_hit(w, h, 861.9, 10.0), Some(Caption));
        assert_eq!(caption_hit(w, h, 10.0, 10.0), Some(Caption));
        assert_eq!(caption_hit(w, h, 10.0, 44.0), None);
        assert_eq!(caption_hit(w, h, 10.0, -1.0), None);
        assert_eq!(caption_hit(w, h, 1000.0, 10.0), None);
    }

    #[test]
    fn min_track_size_scales_and_clamps_to_work_area() {
        assert_eq!(min_track_size(1920, 1040, 1.0, (640.0, 420.0)), (640, 420));
        assert_eq!(min_track_size(1920, 1040, 1.5, (640.0, 420.0)), (960, 630));
        assert_eq!(min_track_size(500, 300, 1.5, (640.0, 420.0)), (500, 300));
        assert_eq!(min_track_size(0, 0, 2.0, (640.0, 420.0)), (0, 0));
    }

    #[test]
    fn enqueue_coalesces_geometry_but_keeps_input_edges_in_order() {
        let mut q = VecDeque::new();
        enqueue(&mut q, 1, FilesEvent::Size(10, 10));
        enqueue(&mut q, 1, FilesEvent::Size(20, 20));
        assert_eq!(q.len(), 1);
        assert_eq!(q.front().unwrap().1, FilesEvent::Size(20, 20));
        enqueue(&mut q, 1, FilesEvent::Move(1, 2));
        enqueue(&mut q, 1, FilesEvent::Move(3, 4));
        enqueue(&mut q, 1, FilesEvent::Press(PointerButton::Left, 5, 6));
        enqueue(&mut q, 1, FilesEvent::Release(PointerButton::Left, 5, 6));
        enqueue(&mut q, 1, FilesEvent::Key(0x41, false));
        enqueue(&mut q, 2, FilesEvent::Size(1, 1));
        enqueue(&mut q, 2, FilesEvent::Size(2, 2));
        let kinds: Vec<_> = q.iter().map(|(_, e)| e.clone()).collect();
        assert_eq!(
            kinds,
            vec![
                FilesEvent::Size(20, 20),
                FilesEvent::Move(3, 4),
                FilesEvent::Press(PointerButton::Left, 5, 6),
                FilesEvent::Release(PointerButton::Left, 5, 6),
                FilesEvent::Key(0x41, false),
                FilesEvent::Size(2, 2),
            ]
        );
        enqueue(&mut q, 3, FilesEvent::Dpi(144));
        enqueue(&mut q, 3, FilesEvent::Dpi(192));
        assert_eq!(q.back().unwrap(), &(3, FilesEvent::Dpi(192)));
    }
}
