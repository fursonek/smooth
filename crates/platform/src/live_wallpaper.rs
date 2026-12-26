//! Native hardware-accelerated live video wallpaper using Windows Media Foundation.
//!
//! ## Desktop integration & limitations
//! To draw behind desktop icons without replacing Explorer or breaking icon interaction,
//! this module isolates the standard Windows shell layering technique:
//! 1. Finds `Progman` and sends `0x052C` via `SendMessageTimeoutW` (1 s timeout) so Explorer
//!    creates its background `WorkerW` host layer.
//! 2. Handles both shell layouts:
//!    - Classic Windows 10 / 11 22H2–23H2: sibling `WorkerW` right behind the `WorkerW`
//!      containing `SHELLDLL_DefView`.
//!    - Windows 11 24H2 / 25H2+: child `WorkerW` inside `Progman` behind `SHELLDLL_DefView`
//!      (falling back to parenting directly under `Progman` and placing behind `SHELLDLL_DefView`).
//! 3. Spawns only a single borderless child window (`WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN`)
//!    with `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`. On stop or exit, only our child window is
//!    destroyed and the desktop is refreshed; Explorer windows are never destroyed or mutated.
//!
//! Note: `0x052C` and `WorkerW` ordering are undocumented Explorer behaviors that may change
//! in future Windows builds; failures fall back cleanly without breaking the desktop.
use crate::image::Pixels;
use crate::Post;
use smooth_core::wallpaper::{file_url, is_video_path};
use std::sync::mpsc::{channel, Sender};
use std::thread::JoinHandle;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_LIVE_CMD: u32 = WM_APP + 17;
const HOST_CLASS: PCWSTR = w!("SmoothLiveWallpaper");

#[derive(Clone, Debug)]
pub enum Cmd {
    Load { path: String, muted: bool, paused: bool },
    SetPaused(bool),
    SetMuted(bool),
    Resize,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Ready,
    Playing,
    Paused,
    Error(String),
    Stopped,
}

/// Handle to the live wallpaper playback thread. Dropping it stops playback cleanly.
pub struct Controller {
    tx: Sender<Cmd>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Controller {
    pub fn start(post: Post<Event>) -> Controller {
        let (tx, rx) = channel::<Cmd>();
        let (tid_tx, tid_rx) = channel::<u32>();
        let thread = std::thread::Builder::new().name("live-wallpaper".into()).spawn(move || run_worker(rx, tid_tx, post)).ok();
        let thread_id = tid_rx.recv().unwrap_or(0);
        Controller { tx, thread_id, thread }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_LIVE_CMD, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn stop(&mut self) {
        self.send(Cmd::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Extract a preview frame from a local video file via Media Foundation `IMFSourceReader`.
/// Used both for in-panel preview thumbnails and wallpaper-adaptive accent extraction.
pub fn extract_frame(path: &str, max_dim: u32) -> Option<Pixels> {
    if !is_video_path(path) || !std::path::Path::new(path).is_file() {
        return None;
    }
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let init_com = hr.is_ok();
        let mf_ok = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).is_ok();
        let out = if mf_ok { read_first_frame(path, max_dim) } else { None };
        if mf_ok {
            let _ = MFShutdown();
        }
        if init_com {
            CoUninitialize();
        }
        out
    }
}

unsafe fn read_first_frame(path: &str, max_dim: u32) -> Option<Pixels> {
    let mut attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attrs, 1).ok()?;
    let attrs = attrs?;
    let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
    let url = HSTRING::from(path);
    let reader = MFCreateSourceReaderFromURL(&url, &attrs).ok()?;
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let target = MFCreateMediaType().ok()?;
    target.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
    target.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).ok()?;
    reader.SetCurrentMediaType(stream, None, &target).ok()?;

    let current = reader.GetCurrentMediaType(stream).ok()?;
    let packed = current.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
    let (src_w, src_h) = ((packed >> 32) as u32, packed as u32);
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|v| v as i32).unwrap_or((src_w * 4) as i32);

    // Grab the first non-empty decoded frame (skip potential initial empty samples).
    for _ in 0..8 {
        let mut flags = 0u32;
        let mut sample: Option<IMFSample> = None;
        reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample)).ok()?;
        let Some(sample) = sample else { continue };
        let buf = sample.ConvertToContiguousBuffer().ok()?;
        let mut data: *mut u8 = std::ptr::null_mut();
        let mut cur_len = 0u32;
        buf.Lock(&mut data, None, Some(&mut cur_len)).ok()?;
        let row_bytes = (src_w * 4) as usize;
        let abs_stride = stride.unsigned_abs() as usize;
        let required = abs_stride.max(row_bytes).saturating_mul(src_h as usize);
        let pixels = if !data.is_null() && (cur_len as usize) >= required {
            let src = std::slice::from_raw_parts(data, cur_len as usize);
            let mut bgra = vec![0u8; row_bytes * src_h as usize];
            for y in 0..src_h as usize {
                let sy = if stride < 0 { src_h as usize - 1 - y } else { y };
                let s_off = sy * abs_stride.max(row_bytes);
                let d_off = y * row_bytes;
                bgra[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
                // Ensure opaque alpha for Direct2D painting.
                for px in bgra[d_off..d_off + row_bytes].as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
            }
            Some(Pixels { w: src_w, h: src_h, bgra })
        } else {
            None
        };
        let _ = buf.Unlock();
        if let Some(p) = pixels {
            if max_dim > 0 && p.w.max(p.h) > max_dim {
                let k = max_dim as f32 / p.w.max(p.h) as f32;
                let (tw, th) = ((p.w as f32 * k).round().max(1.0) as u32, (p.h as f32 * k).round().max(1.0) as u32);
                return Some(p.shrink(tw, th));
            }
            return Some(p);
        }
    }
    None
}

#[implement(IMFMediaEngineNotify)]
struct EngineNotify {
    post: Post<Event>,
}

impl IMFMediaEngineNotify_Impl for EngineNotify_Impl {
    fn EventNotify(&self, event: u32, _param1: usize, _param2: u32) -> Result<()> {
        match MF_MEDIA_ENGINE_EVENT(event as i32) {
            MF_MEDIA_ENGINE_EVENT_CANPLAY | MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY => (self.post)(Event::Ready),
            MF_MEDIA_ENGINE_EVENT_ERROR => (self.post)(Event::Error("Could not play this video file".into())),
            _ => {}
        }
        Ok(())
    }
}

struct DesktopLayer {
    parent: HWND,
    behind: Option<HWND>,
}

/// Find the safe desktop parent window behind icons, supporting both classic
/// `WorkerW` sibling layout and Windows 11 24H2+ `Progman` child layering.
fn find_desktop_layer() -> Option<DesktopLayer> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        let mut res = 0usize;
        let _ = SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(0x1), SMTO_NORMAL, 1000, Some(&mut res));

        struct Search {
            defview_parent: HWND,
            sibling_worker: HWND,
            progman_worker: HWND,
            defview_in_progman: HWND,
        }
        unsafe extern "system" fn enum_top(h: HWND, l: LPARAM) -> BOOL {
            unsafe {
                let s = &mut *(l.0 as *mut Search);
                if let Ok(dv) = FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None) {
                    if !dv.is_invalid() {
                        s.defview_parent = h;
                        if let Ok(next_w) = FindWindowExW(None, Some(h), w!("WorkerW"), None) {
                            if !next_w.is_invalid() {
                                s.sibling_worker = next_w;
                            }
                        }
                    }
                }
                true.into()
            }
        }
        let mut search = Search { defview_parent: HWND::default(), sibling_worker: HWND::default(), progman_worker: HWND::default(), defview_in_progman: HWND::default() };
        let _ = EnumWindows(Some(enum_top), LPARAM(&mut search as *mut _ as isize));

        // Classic Windows 10 / 11 22H2–23H2: sibling WorkerW immediately after DefView's parent.
        if !search.sibling_worker.is_invalid() {
            return Some(DesktopLayer { parent: search.sibling_worker, behind: None });
        }

        // Windows 11 24H2 / 25H2+: child WorkerW or SHELLDLL_DefView directly inside Progman.
        if let Ok(dv) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None) {
            search.defview_in_progman = dv;
        }
        if let Ok(child_w) = FindWindowExW(Some(progman), None, w!("WorkerW"), None) {
            search.progman_worker = child_w;
        }
        if !search.progman_worker.is_invalid() {
            return Some(DesktopLayer { parent: search.progman_worker, behind: None });
        }
        if !search.defview_in_progman.is_invalid() {
            return Some(DesktopLayer { parent: progman, behind: Some(search.defview_in_progman) });
        }
        Some(DesktopLayer { parent: progman, behind: None })
    }
}

fn virtual_bounds() -> (i32, i32, i32, i32) {
    unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1), GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1)) }
}

unsafe extern "system" fn host_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_ERASEBKGND {
            return LRESULT(1);
        }
        DefWindowProcW(h, m, w, l)
    }
}

fn create_host_window(layer: &DesktopLayer) -> Option<HWND> {
    unsafe {
        let hi = GetModuleHandleW(None).ok()?;
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(host_proc),
            hInstance: hi.into(),
            lpszClassName: HOST_CLASS,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let (vx, vy, vw, vh) = virtual_bounds();
        let mut origin = POINT { x: vx, y: vy };
        let _ = ScreenToClient(layer.parent, &mut origin);
        let h = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            HOST_CLASS,
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            origin.x,
            origin.y,
            vw,
            vh,
            Some(layer.parent),
            None,
            Some(hi.into()),
            None,
        )
        .ok()?;
        if let Some(after) = layer.behind {
            let _ = SetWindowPos(h, Some(after), origin.x, origin.y, vw, vh, SWP_NOACTIVATE);
        } else {
            let _ = SetWindowPos(h, Some(HWND_BOTTOM), origin.x, origin.y, vw, vh, SWP_NOACTIVATE);
        }
        Some(h)
    }
}

fn create_media_engine(host: HWND, post: Post<Event>) -> Result<(IMFMediaEngine, Option<ID3D11Device>)> {
    unsafe {
        let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 4)?;
        let attrs = attrs.ok_or_else(|| Error::from_hresult(E_FAIL))?;
        let notify: IMFMediaEngineNotify = EngineNotify { post }.into();
        attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
        attrs.SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, host.0 as u64)?;

        // Prefer D3D11 hardware-accelerated decoding; fall back gracefully to software.
        let mut device_keep = None;
        let mut d3d_dev: Option<ID3D11Device> = None;
        let mut flags = MF_MEDIA_ENGINE_WAITFORSTABLE_STATE.0 as u32;
        if D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d3d_dev),
            None,
            None,
        )
        .is_ok()
        {
            if let Some(dev) = d3d_dev {
                let mut reset_token = 0u32;
                let mut mgr: Option<IMFDXGIDeviceManager> = None;
                if MFCreateDXGIDeviceManager(&mut reset_token, &mut mgr).is_ok() {
                    if let Some(mgr) = mgr {
                        if mgr.ResetDevice(&dev, reset_token).is_ok() {
                            let _ = attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &mgr);
                            flags |= MF_MEDIA_ENGINE_REAL_TIME_MODE.0 as u32;
                            device_keep = Some(dev);
                        }
                    }
                }
            }
        }
        let engine = factory.CreateInstance(flags, &attrs)?;
        let _ = engine.SetLoop(true);
        Ok((engine, device_keep))
    }
}

struct Session {
    layer: DesktopLayer,
    host: HWND,
    engine: IMFMediaEngine,
    _d3d: Option<ID3D11Device>,
}

impl Session {
    fn open(post: Post<Event>) -> Option<Self> {
        let layer = find_desktop_layer()?;
        let host = create_host_window(&layer)?;
        match create_media_engine(host, post) {
            Ok((engine, d3d)) => Some(Self { layer, host, engine, _d3d: d3d }),
            Err(_) => {
                unsafe {
                    let _ = DestroyWindow(host);
                }
                None
            }
        }
    }

    fn resize(&self) {
        let (vx, vy, vw, vh) = virtual_bounds();
        unsafe {
            let mut origin = POINT { x: vx, y: vy };
            let _ = ScreenToClient(self.layer.parent, &mut origin);
            let z = self.layer.behind.unwrap_or(HWND_BOTTOM);
            let _ = SetWindowPos(self.host, Some(z), origin.x, origin.y, vw, vh, SWP_NOACTIVATE);
            let dst = RECT { left: 0, top: 0, right: vw, bottom: vh };
            if let Ok(ex) = self.engine.cast::<IMFMediaEngineEx>() {
                let _ = ex.UpdateVideoStream(None, Some(&dst), None);
            }
        }
    }

    fn load(&self, path: &str, muted: bool, paused: bool) -> bool {
        let url = BSTR::from(file_url(path));
        unsafe {
            let _ = self.engine.SetMuted(muted);
            let _ = self.engine.SetLoop(true);
            if self.engine.SetSource(&url).is_err() {
                return false;
            }
            self.resize();
            if paused {
                let _ = self.engine.Pause();
            } else if self.engine.Play().is_err() {
                return false;
            }
            true
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Pause();
            let _ = DestroyWindow(self.host);
            let _ = InvalidateRect(Some(self.layer.parent), None, true);
        }
    }
}

fn run_worker(rx: std::sync::mpsc::Receiver<Cmd>, tid_tx: Sender<u32>, post: Post<Event>) {
    unsafe {
        // Force creation of the thread message queue before advertising our thread ID.
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
        let tid = windows::Win32::System::Threading::GetCurrentThreadId();
        let _ = tid_tx.send(tid);
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let mf_ok = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).is_ok();
        let mut session: Option<Session> = None;
        let mut quit = false;

        let handle_cmd = |cmd: Cmd, session: &mut Option<Session>, quit: &mut bool| match cmd {
            Cmd::Load { path, muted, paused } => {
                if !is_video_path(&path) || !std::path::Path::new(&path).is_file() {
                    post(Event::Error("Live wallpaper file is missing".into()));
                    return;
                }
                if !mf_ok {
                    post(Event::Error("Could not play this video file".into()));
                    return;
                }
                if session.is_none() {
                    *session = Session::open(post.clone());
                }
                match session.as_ref() {
                    Some(s) if s.load(&path, muted, paused) => post(if paused { Event::Paused } else { Event::Playing }),
                    _ => post(Event::Error("Could not play this video file".into())),
                }
            }
            Cmd::SetPaused(paused) => {
                if let Some(s) = session.as_ref() {
                    let _ = if paused { s.engine.Pause() } else { s.engine.Play() };
                    post(if paused { Event::Paused } else { Event::Playing });
                }
            }
            Cmd::SetMuted(muted) => {
                if let Some(s) = session.as_ref() {
                    let _ = s.engine.SetMuted(muted);
                }
            }
            Cmd::Resize => {
                if let Some(s) = session.as_ref() {
                    s.resize();
                }
            }
            Cmd::Stop => {
                *session = None;
                post(Event::Stopped);
                *quit = true;
            }
        };

        let mut msg = MSG::default();
        while !quit && GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_LIVE_CMD {
                while let Ok(cmd) = rx.try_recv() {
                    handle_cmd(cmd, &mut session, &mut quit);
                    if quit {
                        break;
                    }
                }
            } else {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        drop(session);
        if mf_ok {
            let _ = MFShutdown();
        }
        if com_ok {
            CoUninitialize();
        }
    }
}
