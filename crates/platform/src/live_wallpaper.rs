//! Native hardware-accelerated live video wallpaper using Windows Media Foundation.
//!
//! ## Desktop integration & limitations
//! To draw behind desktop icons without replacing Explorer or breaking icon interaction,
//! this module isolates the standard Windows shell layering technique:
//! 1. Finds `Progman` and sends `0x052C` via `SendMessageTimeoutW` (1 s timeout) so Explorer
//!    prepares its background desktop layer.
//! 2. Handles both shell layouts:
//!    - Windows 11 24H2 / 25H2+: `SHELLDLL_DefView` and `WorkerW` are sibling children inside
//!      `Progman`. Parenting our host directly under `Progman` immediately behind
//!      `SHELLDLL_DefView` keeps it behind desktop icons and above the static wallpaper layer.
//!    - Classic Windows 10 / 11 22H2–23H2: top-level `WorkerW` sibling right after the
//!      top-level window containing `SHELLDLL_DefView`.
//! 3. Spawns only a single borderless child window (`WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS |
//!    WS_CLIPCHILDREN`) with `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`. On stop or exit, the Media
//!    Engine is shut down cleanly, only our child window is destroyed, and the desktop is
//!    refreshed; Explorer windows are never destroyed or mutated.
//!
//! Diagnostics are appended to `live_wallpaper.log` inside Smooth's data directory.
use crate::image::Pixels;
use crate::Post;
use smooth_core::wallpaper::{cover_source_rect, file_url, is_video_path, media_error_label};
use std::io::Write;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_LIVE_CMD: u32 = WM_APP + 17;
const WM_LIVE_EVENT: u32 = WM_APP + 18;
const WM_LIVE_RESIZE: u32 = WM_APP + 19;
const HOST_CLASS: PCWSTR = w!("SmoothLiveWallpaper");
const LOG_MAX_BYTES: u64 = 256 * 1024;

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

#[derive(Clone, Debug)]
enum InternalEvent {
    LoadedMetadata,
    CanPlay,
    FirstFrameReady,
    FormatChange,
    Playing,
    Pause,
    Ended,
    Error(u16, i32),
}

/// Append a timestamped line to `live_wallpaper.log` inside Smooth's data dir.
pub fn log(msg: &str) {
    let ts = crate::util::local_now();
    let line = format!("[{ts}] {msg}\n");
    if std::env::var_os("SMOOTH_LIVE_LOG").is_some() {
        eprint!("{line}");
    }
    let dir = crate::util::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("live_wallpaper.log");
    let truncate = path.metadata().is_ok_and(|m| m.len() > LOG_MAX_BYTES);
    let opened = std::fs::OpenOptions::new().create(true).write(true).append(!truncate).truncate(truncate).open(path);
    if let Ok(mut f) = opened {
        let _ = f.write_all(line.as_bytes());
    }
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
        log(&format!("controller started (thread_id={thread_id})"));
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
        log(&format!("extract_frame: missing or unsupported path: {path}"));
        return None;
    }
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let init_com = hr.is_ok();
        if hr.is_err() {
            log(&format!("extract_frame: CoInitializeEx(MTA) returned 0x{:08X}", hr.0 as u32));
        }
        let mf_res = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
        if let Err(ref e) = mf_res {
            log(&format!("extract_frame: MFStartup failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
        }
        let out = if mf_res.is_ok() { read_first_frame(path, max_dim) } else { None };
        if mf_res.is_ok() {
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
    if let Err(e) = MFCreateAttributes(&mut attrs, 1) {
        log(&format!("extract_frame: MFCreateAttributes failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
        return None;
    }
    let attrs = attrs?;
    let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
    let url = HSTRING::from(path);
    let reader = match MFCreateSourceReaderFromURL(&url, &attrs) {
        Ok(r) => r,
        Err(e) => {
            log(&format!("extract_frame: MFCreateSourceReaderFromURL({path}) failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
            return None;
        }
    };
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let target = MFCreateMediaType().ok()?;
    target.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
    target.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).ok()?;
    if let Err(e) = reader.SetCurrentMediaType(stream, None, &target) {
        log(&format!("extract_frame: SetCurrentMediaType(RGB32) failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
        return None;
    }

    let current = reader.GetCurrentMediaType(stream).ok()?;
    let packed = current.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
    let (src_w, src_h) = ((packed >> 32) as u32, packed as u32);
    if src_w == 0 || src_h == 0 {
        log(&format!("extract_frame: invalid dimensions {src_w}x{src_h}"));
        return None;
    }
    let stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|v| v as i32).unwrap_or((src_w * 4) as i32);

    // Grab the first non-empty decoded frame (skip potential initial empty samples).
    for _ in 0..8 {
        let mut flags = 0u32;
        let mut sample: Option<IMFSample> = None;
        if let Err(e) = reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample)) {
            log(&format!("extract_frame: ReadSample failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
            return None;
        }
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
            log(&format!("extract_frame: decoded {src_w}x{src_h} preview from {path}"));
            if max_dim > 0 && p.w.max(p.h) > max_dim {
                let k = max_dim as f32 / p.w.max(p.h) as f32;
                let (tw, th) = ((p.w as f32 * k).round().max(1.0) as u32, (p.h as f32 * k).round().max(1.0) as u32);
                return Some(p.shrink(tw, th));
            }
            return Some(p);
        }
    }
    log(&format!("extract_frame: no video frame yielded from {path}"));
    None
}

type EventQueue = Arc<Mutex<Vec<InternalEvent>>>;

fn push_internal(queue: &EventQueue, thread_id: u32, ev: InternalEvent) {
    if let Ok(mut q) = queue.lock() {
        q.push(ev);
    }
    if thread_id != 0 {
        unsafe {
            let _ = PostThreadMessageW(thread_id, WM_LIVE_EVENT, WPARAM(0), LPARAM(0));
        }
    }
}

#[implement(IMFMediaEngineNotify)]
struct EngineNotify {
    queue: EventQueue,
    thread_id: u32,
}

impl IMFMediaEngineNotify_Impl for EngineNotify_Impl {
    fn EventNotify(&self, event: u32, param1: usize, param2: u32) -> Result<()> {
        let ev = MF_MEDIA_ENGINE_EVENT(event as i32);
        let mapped = match ev {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA => Some(InternalEvent::LoadedMetadata),
            MF_MEDIA_ENGINE_EVENT_CANPLAY => Some(InternalEvent::CanPlay),
            MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY => Some(InternalEvent::FirstFrameReady),
            MF_MEDIA_ENGINE_EVENT_FORMATCHANGE => Some(InternalEvent::FormatChange),
            MF_MEDIA_ENGINE_EVENT_PLAYING => Some(InternalEvent::Playing),
            MF_MEDIA_ENGINE_EVENT_PAUSE => Some(InternalEvent::Pause),
            MF_MEDIA_ENGINE_EVENT_ENDED => Some(InternalEvent::Ended),
            MF_MEDIA_ENGINE_EVENT_ERROR => Some(InternalEvent::Error(param1 as u16, param2 as i32)),
            MF_MEDIA_ENGINE_EVENT_LOADSTART | MF_MEDIA_ENGINE_EVENT_WAITING | MF_MEDIA_ENGINE_EVENT_STALLED | MF_MEDIA_ENGINE_EVENT_ABORT | MF_MEDIA_ENGINE_EVENT_SEEKED => {
                log(&format!("mf event: {ev:?} param1={param1} param2=0x{param2:08X}"));
                None
            }
            _ => None,
        };
        if let Some(m) = mapped {
            push_internal(&self.queue, self.thread_id, m);
        }
        Ok(())
    }
}

struct DesktopLayer {
    parent: HWND,
    behind: Option<HWND>,
    mode: &'static str,
}

fn win_class(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn win_rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    r
}

/// Find the safe desktop parent window behind icons, supporting both classic
/// `WorkerW` sibling layout and Windows 11 24H2/25H2+ `Progman` child layering.
fn find_desktop_layer() -> Option<DesktopLayer> {
    unsafe {
        let progman = match FindWindowW(w!("Progman"), None) {
            Ok(h) if !h.is_invalid() => h,
            Ok(_) => {
                log("find_desktop_layer: Progman handle invalid");
                return None;
            }
            Err(e) => {
                log(&format!("find_desktop_layer: FindWindowW(Progman) failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
                return None;
            }
        };
        let mut res = 0usize;
        let sent = SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(0x1), SMTO_NORMAL, 1000, Some(&mut res));
        let pr = win_rect(progman);
        log(&format!("Progman=0x{:X} rect=({},{},{},{}) 0x052C sent={} res={res}", progman.0 as usize, pr.left, pr.top, pr.right, pr.bottom, sent.0));

        struct Search {
            defview_parent: HWND,
            sibling_worker: HWND,
        }
        unsafe extern "system" fn enum_top(h: HWND, l: LPARAM) -> BOOL {
            unsafe {
                let s = &mut *(l.0 as *mut Search);
                let cls = win_class(h);
                if cls == "Progman" || cls == "WorkerW" {
                    let r = win_rect(h);
                    let vis = IsWindowVisible(h).as_bool();
                    let dv = FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).unwrap_or_default();
                    log(&format!("  top {cls}=0x{:X} vis={vis} rect=({},{},{},{}) defview=0x{:X}", h.0 as usize, r.left, r.top, r.right, r.bottom, dv.0 as usize));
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
        let mut search = Search { defview_parent: HWND::default(), sibling_worker: HWND::default() };
        let _ = EnumWindows(Some(enum_top), LPARAM(&mut search as *mut _ as isize));

        // Inspect Progman children (Windows 11 24H2 / 25H2 / 26300 layered desktop).
        let defview_in_progman = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None).unwrap_or_default();
        let child_worker = FindWindowExW(Some(progman), None, w!("WorkerW"), None).unwrap_or_default();
        log(&format!(
            "  progman children: defview=0x{:X} child_worker=0x{:X} | classic defview_parent=0x{:X} sibling_worker=0x{:X}",
            defview_in_progman.0 as usize, child_worker.0 as usize, search.defview_parent.0 as usize, search.sibling_worker.0 as usize
        ));

        // Windows 11 24H2+: SHELLDLL_DefView sits directly inside Progman above the static WorkerW.
        // Parenting directly under Progman right behind SHELLDLL_DefView places video behind icons
        // and cleanly above the static wallpaper layer.
        if !defview_in_progman.is_invalid() && !child_worker.is_invalid() {
            log("find_desktop_layer: selected Win11-24H2+ Progman child behind SHELLDLL_DefView");
            return Some(DesktopLayer { parent: progman, behind: Some(defview_in_progman), mode: "progman-behind-defview" });
        }

        // Classic Windows 10 / 11 22H2–23H2: top-level sibling WorkerW right after DefView's parent.
        if !search.sibling_worker.is_invalid() && IsWindowVisible(search.sibling_worker).as_bool() {
            log(&format!("find_desktop_layer: selected classic sibling WorkerW=0x{:X}", search.sibling_worker.0 as usize));
            return Some(DesktopLayer { parent: search.sibling_worker, behind: None, mode: "classic-sibling-workerw" });
        }

        if !defview_in_progman.is_invalid() {
            log("find_desktop_layer: selected Progman behind SHELLDLL_DefView (no child WorkerW)");
            return Some(DesktopLayer { parent: progman, behind: Some(defview_in_progman), mode: "progman-behind-defview-only" });
        }

        if !child_worker.is_invalid() {
            log(&format!("find_desktop_layer: selected Progman child WorkerW=0x{:X}", child_worker.0 as usize));
            return Some(DesktopLayer { parent: child_worker, behind: None, mode: "progman-child-workerw" });
        }

        log("find_desktop_layer: fallback to Progman");
        Some(DesktopLayer { parent: progman, behind: None, mode: "progman-fallback" })
    }
}

fn virtual_bounds() -> (i32, i32, i32, i32) {
    unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1), GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1)) }
}

unsafe extern "system" fn host_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(h, &mut ps);
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                let tid = GetWindowLongPtrW(h, GWLP_USERDATA) as u32;
                if tid != 0 {
                    let _ = PostThreadMessageW(tid, WM_LIVE_RESIZE, WPARAM(0), LPARAM(0));
                }
                DefWindowProcW(h, m, w, l)
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

fn create_host_window(layer: &DesktopLayer, worker_tid: u32) -> Option<HWND> {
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
        let h = match CreateWindowExW(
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
        ) {
            Ok(h) => h,
            Err(e) => {
                log(&format!("create_host_window failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
                return None;
            }
        };
        SetWindowLongPtrW(h, GWLP_USERDATA, worker_tid as isize);
        let z = layer.behind.unwrap_or(HWND_BOTTOM);
        let _ = SetWindowPos(h, Some(z), origin.x, origin.y, vw, vh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = UpdateWindow(h);
        let wr = win_rect(h);
        log(&format!(
            "host window created: hwnd=0x{:X} parent=0x{:X} ({}) z_after=0x{:X} rect=({},{},{},{}) client_origin=({},{}) size={}x{}",
            h.0 as usize, layer.parent.0 as usize, layer.mode, z.0 as usize, wr.left, wr.top, wr.right, wr.bottom, origin.x, origin.y, vw, vh
        ));
        Some(h)
    }
}

fn create_media_engine(host: HWND, queue: EventQueue, thread_id: u32) -> Result<(IMFMediaEngine, Option<ID3D11Device>, bool)> {
    unsafe {
        let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER).inspect_err(|e| {
            log(&format!("CoCreateInstance(IMFMediaEngineClassFactory) failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
        })?;

        let notify: IMFMediaEngineNotify = EngineNotify { queue, thread_id }.into();

        // Attempt 1: Hardware-accelerated D3D11 decoding with multithread protection.
        if let Some((engine, d3d)) = try_create_hw(&factory, host, &notify) {
            log("IMFMediaEngine created with D3D11 hardware acceleration");
            return Ok((engine, Some(d3d), true));
        }

        // Attempt 2: Software fallback without DXGI device manager.
        log("falling back to software IMFMediaEngine");
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 4)?;
        let attrs = attrs.ok_or_else(|| Error::from_hresult(E_FAIL))?;
        attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
        attrs.SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, host.0 as u64)?;
        attrs.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
        let engine = factory.CreateInstance(0, &attrs).inspect_err(|e| {
            log(&format!("software IMFMediaEngine CreateInstance failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
        })?;
        let _ = engine.SetLoop(true);
        log("IMFMediaEngine created in software mode");
        Ok((engine, None, false))
    }
}

unsafe fn try_create_hw(factory: &IMFMediaEngineClassFactory, host: HWND, notify: &IMFMediaEngineNotify) -> Option<(IMFMediaEngine, ID3D11Device)> {
    let mut d3d_dev: Option<ID3D11Device> = None;
    let d3d_flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    if let Err(e) = D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), d3d_flags, None, D3D11_SDK_VERSION, Some(&mut d3d_dev), None, None) {
        log(&format!("D3D11CreateDevice failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
        return None;
    }
    let dev = d3d_dev?;
    // Media Foundation requires multithread protection on the shared D3D11 device.
    if let Ok(mt) = dev.cast::<ID3D11Multithread>() {
        let _ = mt.SetMultithreadProtected(true);
    } else {
        log("warning: ID3D11Multithread unavailable on D3D11 device");
    }

    let mut reset_token = 0u32;
    let mut mgr: Option<IMFDXGIDeviceManager> = None;
    if let Err(e) = MFCreateDXGIDeviceManager(&mut reset_token, &mut mgr) {
        log(&format!("MFCreateDXGIDeviceManager failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
        return None;
    }
    let mgr = mgr?;
    if let Err(e) = mgr.ResetDevice(&dev, reset_token) {
        log(&format!("IMFDXGIDeviceManager::ResetDevice failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
        return None;
    }

    let mut attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attrs, 4).ok()?;
    let attrs = attrs?;
    attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, notify).ok()?;
    attrs.SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, host.0 as u64).ok()?;
    attrs.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32).ok()?;
    attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &mgr).ok()?;

    match factory.CreateInstance(0, &attrs) {
        Ok(engine) => {
            let _ = engine.SetLoop(true);
            Some((engine, dev))
        }
        Err(e) => {
            log(&format!("HW IMFMediaEngine CreateInstance failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
            None
        }
    }
}

struct Session {
    layer: DesktopLayer,
    host: HWND,
    engine: IMFMediaEngine,
    _d3d: Option<ID3D11Device>,
    hw_accel: bool,
    want_play: bool,
    ready: bool,
    first_frame_logged: bool,
}

impl Session {
    fn open(queue: EventQueue, thread_id: u32) -> Result<Self> {
        let layer = find_desktop_layer().ok_or_else(|| Error::from_hresult(E_FAIL))?;
        let host = create_host_window(&layer, thread_id).ok_or_else(|| Error::from_hresult(E_FAIL))?;
        match create_media_engine(host, queue, thread_id) {
            Ok((engine, d3d, hw_accel)) => Ok(Self { layer, host, engine, _d3d: d3d, hw_accel, want_play: false, ready: false, first_frame_logged: false }),
            Err(e) => {
                unsafe {
                    let _ = DestroyWindow(host);
                }
                Err(e)
            }
        }
    }

    fn update_video_stream(&self) {
        let mut cr = RECT::default();
        unsafe {
            let _ = GetClientRect(self.host, &mut cr);
        }
        let dst_w = (cr.right - cr.left).max(1);
        let dst_h = (cr.bottom - cr.top).max(1);
        let dst = RECT { left: 0, top: 0, right: dst_w, bottom: dst_h };
        let (mut src_w, mut src_h) = (0u32, 0u32);
        let has_size = unsafe { self.engine.GetNativeVideoSize(Some(&mut src_w), Some(&mut src_h)).is_ok() && src_w > 0 && src_h > 0 };
        let src_norm = if has_size {
            let (left, top, right, bottom) = cover_source_rect(src_w, src_h, dst_w, dst_h);
            Some(MFVideoNormalizedRect { left, top, right, bottom })
        } else {
            None
        };
        let black = MFARGB { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbAlpha: 255 };
        unsafe {
            if let Ok(ex) = self.engine.cast::<IMFMediaEngineEx>() {
                match ex.UpdateVideoStream(src_norm.as_ref().map(|r| r as *const _), Some(&dst), Some(&black)) {
                    Ok(()) => {
                        if has_size {
                            log(&format!("UpdateVideoStream: src={src_w}x{src_h} dst={dst_w}x{dst_h} crop={src_norm:?}"));
                        }
                    }
                    Err(e) => log(&format!("UpdateVideoStream failed: {} (0x{:08X})", e.message(), e.code().0 as u32)),
                }
            } else {
                log("warning: IMFMediaEngineEx cast failed");
            }
        }
    }

    fn resize(&self) {
        let (vx, vy, vw, vh) = virtual_bounds();
        unsafe {
            let mut origin = POINT { x: vx, y: vy };
            let _ = ScreenToClient(self.layer.parent, &mut origin);
            let z = self.layer.behind.unwrap_or(HWND_BOTTOM);
            let _ = SetWindowPos(self.host, Some(z), origin.x, origin.y, vw, vh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        self.update_video_stream();
    }

    fn load(&mut self, path: &str, muted: bool, paused: bool) -> Result<()> {
        let url_str = file_url(path);
        log(&format!("load: path={path} url={url_str} muted={muted} paused={paused} hw={}", self.hw_accel));
        let url = BSTR::from(url_str);
        self.want_play = !paused;
        self.ready = false;
        self.first_frame_logged = false;
        unsafe {
            let _ = self.engine.SetMuted(muted);
            let _ = self.engine.SetLoop(true);
            let _ = self.engine.SetAutoPlay(!paused);
            self.engine.SetSource(&url).inspect_err(|e| {
                log(&format!("SetSource failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
            })?;
            self.engine.Load().inspect_err(|e| {
                log(&format!("Load failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
            })?;
            self.resize();
            if paused {
                let _ = self.engine.Pause();
            }
        }
        Ok(())
    }

    fn set_paused(&mut self, paused: bool) {
        self.want_play = !paused;
        unsafe {
            if paused {
                let _ = self.engine.Pause();
            } else if self.ready {
                if let Err(e) = self.engine.Play() {
                    log(&format!("Play failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
                }
            }
        }
    }

    fn handle_event(&mut self, ev: InternalEvent, post: &Post<Event>) {
        match ev {
            InternalEvent::LoadedMetadata => {
                let (mut w, mut h) = (0u32, 0u32);
                unsafe {
                    let _ = self.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h));
                    let dur = self.engine.GetDuration();
                    log(&format!("LoadedMetadata: {w}x{h} duration={dur:.2}s ready_state={}", self.engine.GetReadyState()));
                }
                self.update_video_stream();
            }
            InternalEvent::CanPlay => {
                self.ready = true;
                self.update_video_stream();
                if self.want_play {
                    unsafe {
                        match self.engine.Play() {
                            Ok(()) => log("CanPlay -> Play() succeeded"),
                            Err(e) => log(&format!("CanPlay -> Play() failed: {} (0x{:08X})", e.message(), e.code().0 as u32)),
                        }
                    }
                } else {
                    unsafe {
                        let _ = self.engine.Pause();
                    }
                }
                post(Event::Ready);
            }
            InternalEvent::FirstFrameReady => {
                self.ready = true;
                self.update_video_stream();
                if !self.first_frame_logged {
                    self.first_frame_logged = true;
                    log("FirstFrameReady: first decoded video frame presented");
                }
                post(if self.want_play { Event::Playing } else { Event::Paused });
            }
            InternalEvent::FormatChange => {
                log("FormatChange -> UpdateVideoStream");
                self.update_video_stream();
            }
            InternalEvent::Playing => {
                let t = unsafe { self.engine.GetCurrentTime() };
                log(&format!("Playing (t={t:.2}s)"));
                post(Event::Playing);
            }
            InternalEvent::Pause => {
                let t = unsafe { self.engine.GetCurrentTime() };
                log(&format!("Paused (t={t:.2}s)"));
                post(Event::Paused);
            }
            InternalEvent::Ended => {
                log("Ended -> restarting loop");
                if self.want_play {
                    unsafe {
                        let _ = self.engine.SetCurrentTime(0.0);
                        let _ = self.engine.Play();
                    }
                }
            }
            InternalEvent::Error(code, hr) => {
                let ext = unsafe { self.engine.GetError().ok().and_then(|e| e.GetExtendedErrorCode().err().map(|x| x.code().0)).unwrap_or(hr) };
                let label = media_error_label(code);
                log(&format!("MediaEngine ERROR: code={code} ({label}) hr=0x{:08X} ext=0x{:08X}", hr as u32, ext as u32));
                post(Event::Error(format!("Could not play this video file ({label})")));
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        log("session stopping: shutting down IMFMediaEngine and destroying host window");
        unsafe {
            let _ = self.engine.Pause();
            let _ = self.engine.Shutdown();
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
        let com_res = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let com_ok = com_res.is_ok();
        let mf_res = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
        let mf_ok = mf_res.is_ok();
        log(&format!("worker init: tid={tid} com=0x{:08X} mf={}", com_res.0 as u32, mf_ok));
        if let Err(ref e) = mf_res {
            log(&format!("worker MFStartup failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
        }
        let queue: EventQueue = Arc::new(Mutex::new(Vec::new()));
        let mut session: Option<Session> = None;
        let mut quit = false;

        let handle_cmd = |cmd: Cmd, session: &mut Option<Session>, quit: &mut bool| match cmd {
            Cmd::Load { path, muted, paused } => {
                if !is_video_path(&path) || !std::path::Path::new(&path).is_file() {
                    log(&format!("Cmd::Load rejected (missing/unsupported): {path}"));
                    post(Event::Error("Live wallpaper file is missing".into()));
                    return;
                }
                if !mf_ok {
                    post(Event::Error("Could not play this video file".into()));
                    return;
                }
                if session.is_none() {
                    match Session::open(queue.clone(), tid) {
                        Ok(s) => *session = Some(s),
                        Err(e) => {
                            log(&format!("Session::open failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
                            post(Event::Error("Could not play this video file".into()));
                            return;
                        }
                    }
                }
                match session.as_mut() {
                    Some(s) => match s.load(&path, muted, paused) {
                        Ok(()) => post(if paused { Event::Paused } else { Event::Playing }),
                        Err(e) => {
                            log(&format!("Session::load failed: {} (0x{:08X})", e.message(), e.code().0 as u32));
                            post(Event::Error("Could not play this video file".into()));
                        }
                    },
                    None => post(Event::Error("Could not play this video file".into())),
                }
            }
            Cmd::SetPaused(paused) => {
                if let Some(s) = session.as_mut() {
                    s.set_paused(paused);
                    post(if paused { Event::Paused } else { Event::Playing });
                }
            }
            Cmd::SetMuted(muted) => {
                if let Some(s) = session.as_ref() {
                    let _ = s.engine.SetMuted(muted);
                    log(&format!("SetMuted({muted})"));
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
            match msg.message {
                WM_LIVE_CMD => {
                    while let Ok(cmd) = rx.try_recv() {
                        handle_cmd(cmd, &mut session, &mut quit);
                        if quit {
                            break;
                        }
                    }
                }
                WM_LIVE_EVENT => {
                    let events: Vec<InternalEvent> = queue.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
                    for ev in events {
                        if let Some(s) = session.as_mut() {
                            s.handle_event(ev, &post);
                        }
                    }
                }
                WM_LIVE_RESIZE => {
                    if let Some(s) = session.as_ref() {
                        s.resize();
                    }
                }
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        drop(session);
        if mf_ok {
            let _ = MFShutdown();
        }
        if com_ok {
            CoUninitialize();
        }
        log("worker exited cleanly");
    }
}

/// Diagnostic probe: tests Media Foundation decoding + `IMFMediaEngine` playback on a
/// temporary popup window for `run_ms` milliseconds, returning `(hw_accel, first_frame, time_sec, error)`.
pub fn probe_video(path: &str, run_ms: u64) -> (bool, bool, f64, Option<String>) {
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let mf_ok = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).is_ok();
        if !mf_ok {
            if com_ok {
                CoUninitialize();
            }
            return (false, false, 0.0, Some("MFStartup failed".into()));
        }
        let hi = GetModuleHandleW(None).unwrap();
        let wc = WNDCLASSW { style: CS_HREDRAW | CS_VREDRAW, lpfnWndProc: Some(host_proc), hInstance: hi.into(), lpszClassName: w!("SmoothLiveProbe"), ..Default::default() };
        let _ = RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("SmoothLiveProbe"), w!(""), WS_POPUP, -3200, -3200, 640, 360, None, None, Some(hi.into()), None).unwrap();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        let tid = windows::Win32::System::Threading::GetCurrentThreadId();
        let queue: EventQueue = Arc::new(Mutex::new(Vec::new()));
        let mut hw = false;
        let mut first_frame = false;
        let mut err_out = None;
        let mut time_sec = 0.0;

        if let Ok((engine, _d3d, is_hw)) = create_media_engine(hwnd, queue.clone(), tid) {
            hw = is_hw;
            let url = BSTR::from(file_url(path));
            let _ = engine.SetMuted(true);
            let _ = engine.SetLoop(true);
            let _ = engine.SetAutoPlay(true);
            if let Err(e) = engine.SetSource(&url).and_then(|_| engine.Load()) {
                err_out = Some(format!("{} (0x{:08X})", e.message(), e.code().0 as u32));
            } else {
                let start = std::time::Instant::now();
                let mut msg = MSG::default();
                while start.elapsed().as_millis() < run_ms as u128 {
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let events: Vec<InternalEvent> = queue.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
                    for ev in events {
                        match ev {
                            InternalEvent::LoadedMetadata | InternalEvent::FormatChange => {
                                let (mut sw, mut sh) = (0u32, 0u32);
                                let _ = engine.GetNativeVideoSize(Some(&mut sw), Some(&mut sh));
                                let dst = RECT { left: 0, top: 0, right: 640, bottom: 360 };
                                let (l, t, r, b) = cover_source_rect(sw, sh, 640, 360);
                                let src = MFVideoNormalizedRect { left: l, top: t, right: r, bottom: b };
                                if let Ok(ex) = engine.cast::<IMFMediaEngineEx>() {
                                    let _ = ex.UpdateVideoStream(Some(&src), Some(&dst), None);
                                }
                            }
                            InternalEvent::CanPlay => {
                                let _ = engine.Play();
                            }
                            InternalEvent::FirstFrameReady => {
                                first_frame = true;
                            }
                            InternalEvent::Error(code, hr) => {
                                err_out = Some(format!("code={code} ({}) hr=0x{:08X}", media_error_label(code), hr as u32));
                            }
                            _ => {}
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(16));
                }
                time_sec = engine.GetCurrentTime();
            }
            let _ = engine.Pause();
            let _ = engine.Shutdown();
        } else {
            err_out = Some("create_media_engine failed".into());
        }
        let _ = DestroyWindow(hwnd);
        let _ = MFShutdown();
        if com_ok {
            CoUninitialize();
        }
        (hw, first_frame, time_sec, err_out)
    }
}
