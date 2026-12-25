//! Real glass for the glass theme: the desktop behind the bar is captured with DXGI
//! Desktop Duplication, bent, frosted, lit and tinted by one pixel shader, and
//! presented in a transparent top-level window that sits just below the shell's own
//! windows. This is the same material architecture the Nex launcher uses: the
//! composite is not DWM Acrylic, so the backdrop is never handed to us pre-blurred.
//!
//! If no hardware device or no duplicator can be had (a remote session, a VM,
//! transparency off), `Lens::new` returns `None` and the shell keeps its
//! compositor material.

use crate::glass_ps::{GlassPs, InkTone, Look};
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::sync::OnceLock;
use windows::core::{w, Interface, IUnknown, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HMODULE, HWND, HINSTANCE, LPARAM, LRESULT, RECT as WINRECT, WPARAM};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::{HBRUSH, MonitorFromWindow, MONITOR_DEFAULTTONEAREST, HMONITOR};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Append one line to `glass.log` in the user's data folder, so a build without a
/// console still says why the glass material did or did not start.
pub fn log(msg: &str) {
    use std::io::Write;
    let dir = match std::env::var_os("SMOOTH_HOME") {
        Some(p) => std::path::PathBuf::from(p),
        None => std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Smooth"),
    };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("glass.log")) {
        let _ = writeln!(f, "{msg}");
    }
}

/// Device pixels per CSS pixel already include the shell's own size factor.
pub struct Lens {
    hwnd: HWND,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    ps: GlassPs,
    presenter: Presenter,
    capture: Option<Capture>,
    monitor: HMONITOR,
    buffer: (u32, u32),
    visible: Cell<bool>,
    /// Draw on the next frame even when the shapes did not change, e.g. after the window was hidden.
    dirty: Cell<bool>,
    /// One diagnostic line per run of the same failure or wait, not one per frame.
    noted: bool,
    last_key: Option<Vec<u64>>,
    scale: f32,
    /// Ink vote in flight: the surface ids and pane rects it belongs to, and how many votes.
    ink_ids: Vec<u64>,
    ink_shapes: Vec<(Rect, f32)>,
    ink_count: Option<usize>,
}

/// One pane in a lens frame: where it is, its corner radius, its opacity and its wash.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub rect: Rect,
    pub radius: f32,
    pub fade: f32,
    pub tint: [f32; 4],
}

impl Lens {
    /// Make the glass surface for one monitor. `show` is the shell's content window:
    /// the glass window is placed directly below it in z-order so text sits on top.
    pub fn new(show: isize, x: i32, y: i32, w: i32, h: i32, monitor: isize) -> Option<Lens> {
        let hmon = HMONITOR(monitor as *mut core::ffi::c_void);
        let Some((device, context, level)) = gpu_for_monitor(hmon) else {
            log(&format!("lens: no D3D11 device for monitor {monitor} ({w}x{h} at {x},{y})"));
            return None;
        };
        let ps = match GlassPs::new(&device, &context) {
            Ok(p) => p,
            Err(e) => {
                log(&format!("lens: shader pipeline failed: {e}"));
                return None;
            }
        };
        let (bw, bh) = (w as u32, h as u32);
        let presenter = match Presenter::create(&device, x, y, w, h, show) {
            Ok(p) => p,
            Err(e) => {
                log(&format!("lens: presenter failed: {e}"));
                return None;
            }
        };
        let capture = match Capture::start(&device, hmon) {
            Ok(c) => Some(c),
            Err(e) => {
                log(&format!("lens: desktop capture failed: {e}"));
                None
            }
        };
        log(&format!("lens: created for monitor {monitor}, {w}x{h} at {x},{y}, feature level {level:?}, capture={}", capture.is_some()));
        let hwnd = presenter.hwnd;
        Some(Lens {
            hwnd,
            device,
            context,
            ps,
            presenter,
            capture,
            monitor: hmon,
            buffer: (bw, bh),
            visible: Cell::new(false),
            dirty: Cell::new(true),
            noted: false,
            last_key: None,
            scale: 1.0,
            ink_ids: Vec::new(),
            ink_shapes: Vec::new(),
            ink_count: None,
        })
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Hide the glass window without dropping its frame.
    pub fn hide(&mut self) {
        if self.visible.replace(false) {
            cloak(self.hwnd, true);
        }
    }

    /// Draw again even if no shape, tint or desktop pixel changed.
    pub fn repaint(&self) {
        self.dirty.set(true);
    }

    /// Draw one frame: `panes` are panes in device pixels of the monitor, each with a
    /// corner radius, opacity and glass wash. `scale` is device pixels per CSS pixel
    /// (the shader works in CSS units for its optics). Returns whether a frame was
    /// presented.
    pub fn render(&mut self, panes: &[Pane], scale: f32) -> bool {
        if panes.is_empty() {
            self.hide();
            return false;
        }
        if self.capture.is_none() {
            self.capture = match Capture::start(&self.device, self.monitor) {
                Ok(c) => Some(c),
                Err(e) => {
                    if !self.noted {
                        log(&format!("lens: desktop capture retry failed: {e}"));
                        self.noted = true;
                    }
                    self.hide();
                    return false;
                }
            };
        }
        let fresh = match self.capture.as_mut().map(|c| c.grab(&self.context)) {
            Some(Ok(fresh)) => fresh,
            Some(Err(e)) => {
                // A mode change, UAC or another duplicator: drop it and reacquire.
                log(&format!("lens: capture lost, reacquiring: {e}"));
                self.noted = true;
                self.capture = None;
                self.last_key = None;
                return false;
            }
            None => return false,
        };
        // A freshly created mirror is all zeroes. Painting it before the first real
        // desktop frame shows a black pane, and on a static desktop it can stay black
        // until something on the screen happens to change. Wait for a frame instead.
        if !self.capture.as_ref().is_some_and(|c| c.ready) {
            if !self.noted {
                log("lens: waiting for the first desktop frame before showing glass");
                self.noted = true;
            }
            return false;
        }
        // A dirty key: any shape moved, any tint or scale changed.
        let mut key: Vec<u64> = Vec::with_capacity(panes.len() * 10 + 1);
        for pane in panes {
            let r = &pane.rect;
            key.extend([r.x.to_bits() as u64, r.y.to_bits() as u64, r.w.to_bits() as u64, r.h.to_bits() as u64, pane.radius.to_bits() as u64, pane.fade.to_bits() as u64]);
            for v in pane.tint {
                key.push(v.to_bits() as u64);
            }
        }
        key.push(scale.to_bits() as u64);
        let changed = self.last_key.as_deref() != Some(&key[..]) || !self.visible.get() || self.dirty.get();
        self.scale = scale;
        if !fresh && !changed {
            return false;
        }
        let Some(capture) = self.capture.as_ref() else { return false };
        if let Err(e) = self.ps.prepare(&capture.mirror, (capture.frame_w, capture.frame_h)) {
            if !self.noted {
                log(&format!("lens: prepare failed: {e}"));
                self.noted = true;
            }
            self.dirty.set(true);
            return false;
        }
        let Ok(backbuffer) = self.presenter.backbuffer() else {
            if !self.noted {
                log("lens: backbuffer view failed");
                self.noted = true;
            }
            self.dirty.set(true);
            return false;
        };
        self.ps.clear(&backbuffer);
        for pane in panes {
            let css_min = pane.rect.w.min(pane.rect.h) / scale;
            let mut look = if css_min < 90.0 { Look::bar(pane.tint) } else { Look::liquid(pane.tint) };
            look.fade = pane.fade.clamp(0.0, 1.0);
            let _ = self.ps.draw_shape(&backbuffer, self.buffer, (pane.rect.x, pane.rect.y, pane.rect.w, pane.rect.h), pane.radius, scale, &look);
        }
        self.ps.unbind();
        drop(backbuffer);
        if let Err(e) = self.presenter.present() {
            if !self.noted {
                log(&format!("lens: present failed: {e}"));
                self.noted = true;
            }
            // Keep the frame dirty so a lost presentation is tried again.
            self.last_key = None;
            self.dirty.set(true);
            false
        } else {
            self.noted = false;
            if !self.visible.replace(true) {
                log(&format!("lens: first glass frame presented ({} shapes, buffer {}x{})", panes.len(), self.buffer.0, self.buffer.1));
                cloak(self.hwnd, false);
            }
            self.last_key = Some(key);
            self.dirty.set(false);
            true
        }
    }

    /// If an ink vote is waiting to be read.
    pub fn ink_pending(&self) -> bool {
        self.ink_count.is_some()
    }

    /// Start classifying the ink for each pane. `ids` identify the surfaces so a
    /// result is only applied to the panes it was drawn for.
    pub fn queue_ink_probe(&mut self, ids: &[u64], shapes: &[(Rect, f32)], held: &[Option<InkTone>], scale: f32) -> Result<(), String> {
        if shapes.is_empty() || shapes.len() != ids.len() {
            return Ok(());
        }
        self.ps.probe_inks(shapes, scale, held)?;
        self.ink_ids.clear();
        self.ink_ids.extend_from_slice(ids);
        self.ink_shapes.clear();
        self.ink_shapes.extend_from_slice(shapes);
        self.ink_count = Some(shapes.len());
        Ok(())
    }

    /// Read the vote started by `queue_ink_probe`. `None` means the GPU has not
    /// finished, or the panes changed since the vote was queued.
    pub fn poll_ink_probe(&mut self, ids: &[u64], shapes: &[(Rect, f32)]) -> Result<Option<Vec<InkTone>>, String> {
        let Some(count) = self.ink_count else { return Ok(None) };
        if self.ink_ids.as_slice() != ids || self.ink_shapes.as_slice() != shapes {
            self.ink_count = None;
            self.ink_ids.clear();
            self.ink_shapes.clear();
            return Ok(None);
        }
        match self.ps.read_inks(count)? {
            Some(tones) => {
                self.ink_count = None;
                self.ink_ids.clear();
                self.ink_shapes.clear();
                Ok(Some(tones))
            }
            None => Ok(None),
        }
    }
}

impl Drop for Lens {
    fn drop(&mut self) {
        self.hide();
        cloak(self.hwnd, true);
        let _ = self.device;
        let _ = self.context;
    }
}

/// The composition swapchain for the glass window.
struct Presenter {
    hwnd: HWND,
    device: ID3D11Device,
    swapchain: IDXGISwapChain1,
    dcomp: IDCompositionDevice,
    target: IDCompositionTarget,
    visual: IDCompositionVisual,
    attached: Cell<bool>,
}

impl Presenter {
    fn create(device: &ID3D11Device, x: i32, y: i32, w: i32, h: i32, below: isize) -> Result<Presenter, String> {
        let hwnd = glass_window(x, y, w, h).map_err(|e| format!("glass window failed: {e:?}"))?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNA);
            // Directly below the shell's content window, so the text sits on the glass.
            // Place it after showing: showing a topmost window would lift it above the shell.
            let _ = SetWindowPos(hwnd, Some(HWND(below as *mut core::ffi::c_void)), x, y, w, h, SWP_NOACTIVATE);
            // Never feed our own glass into the backdrop it mirrors: desktop duplication
            // would see the previous frame through the pane and darken every frame.
            if let Err(e) = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) {
                log(&format!("lens: glass window capture exclusion failed: {e:?}"));
            }
        }
        cloak(hwnd, true);
        let factory: IDXGIFactory2 = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }.map_err(|e| format!("CreateDXGIFactory2 failed: {e:?}"))?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w as u32,
            Height: h as u32,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };
        let swapchain: IDXGISwapChain1 = unsafe { factory.CreateSwapChainForComposition(device, &desc, None) }.map_err(|e| format!("composition swapchain failed: {e:?}"))?;
        let dxgi_device: IDXGIDevice = device.cast().map_err(|e| format!("QI IDXGIDevice failed: {e:?}"))?;
        let dcomp: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device) }.map_err(|e| format!("DCompositionCreateDevice failed: {e:?}"))?;
        let target: IDCompositionTarget = unsafe { dcomp.CreateTargetForHwnd(hwnd, true) }.map_err(|e| format!("composition target failed: {e:?}"))?;
        let visual: IDCompositionVisual = unsafe { dcomp.CreateVisual() }.map_err(|e| format!("composition visual failed: {e:?}"))?;
        Ok(Presenter { hwnd, device: device.clone(), swapchain, dcomp, target, visual, attached: Cell::new(false) })
    }

    fn backbuffer(&self) -> Result<ID3D11RenderTargetView, String> {
        unsafe {
            let tex: ID3D11Texture2D = self.swapchain.GetBuffer(0).map_err(|e| format!("backbuffer failed: {e:?}"))?;
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            self.device.CreateRenderTargetView(&tex, None, Some(&mut rtv)).map_err(|e| format!("backbuffer view failed: {e:?}"))?;
            rtv.ok_or_else(|| "backbuffer view came back empty".to_string())
        }
    }

    fn attach(&self) -> Result<(), String> {
        if self.attached.replace(true) {
            return Ok(());
        }
        unsafe {
            self.visual.SetContent(&self.swapchain).map_err(|e| format!("composition content failed: {e:?}"))?;
            self.target.SetRoot(&self.visual).map_err(|e| format!("composition root failed: {e:?}"))?;
            self.dcomp.Commit().map_err(|e| format!("composition commit failed: {e:?}"))?;
        }
        Ok(())
    }

    fn present(&self) -> Result<(), String> {
        self.attach()?;
        unsafe { self.swapchain.Present(0, DXGI_PRESENT(0)) }.ok().map_err(|e| format!("Present failed: {e:?}"))
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        if !self.attached.replace(false) {
            return;
        }
        unsafe {
            let _ = self.visual.SetContent(None::<&IUnknown>);
            let _ = self.target.SetRoot(None::<&IDCompositionVisual>);
            let _ = self.dcomp.Commit();
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// The desktop capture for one monitor: one duplicator and the texture the last
/// frame is copied into.
struct Capture {
    duplication: IDXGIOutputDuplication,
    frame_w: u32,
    frame_h: u32,
    mirror: ID3D11Texture2D,
    /// The mirror holds a real desktop frame, not its freshly created zeroes.
    ready: bool,
}

impl Capture {
    fn start(device: &ID3D11Device, monitor: HMONITOR) -> Result<Capture, String> {
        let factory: IDXGIFactory = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }.map_err(|e| format!("capture factory failed: {e:?}"))?;
        let mut duplication: Option<IDXGIOutputDuplication> = None;
        let mut ai = 0u32;
        'adapters: loop {
            let adapter: IDXGIAdapter = match unsafe { factory.EnumAdapters(ai) } {
                Ok(a) => a,
                Err(_) => break,
            };
            ai += 1;
            let mut oi = 0u32;
            loop {
                let output: IDXGIOutput = match unsafe { adapter.EnumOutputs(oi) } {
                    Ok(o) => o,
                    Err(_) => break,
                };
                oi += 1;
                let matches = unsafe { output.GetDesc().map(|d| d.Monitor == monitor).unwrap_or(false) };
                if !matches {
                    continue;
                }
                let output1: IDXGIOutput1 = match output.cast() {
                    Ok(o) => o,
                    Err(_) => continue,
                };
                if let Ok(dup) = unsafe { output1.DuplicateOutput(device) } {
                    duplication = Some(dup);
                    break 'adapters;
                }
            }
        }
        let duplication = duplication.ok_or_else(|| "no output on this monitor could be duplicated".to_string())?;
        let mode = unsafe { duplication.GetDesc() };
        let (fw, fh) = (mode.ModeDesc.Width, mode.ModeDesc.Height);
        if fw == 0 || fh == 0 {
            return Err("duplication mode is empty".into());
        }
        let mut mirror: Option<ID3D11Texture2D> = None;
        unsafe {
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: fw,
                    Height: fh,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                },
                None,
                Some(&mut mirror as *mut _),
            )
        }
        .map_err(|e| format!("mirror texture failed: {e:?}"))?;
        Ok(Capture { duplication, frame_w: fw, frame_h: fh, mirror: mirror.ok_or("mirror came back empty")?, ready: false })
    }

    /// Copy a fresh frame into the mirror. `Ok(false)` means the desktop did not change.
    fn grab(&mut self, context: &ID3D11DeviceContext) -> Result<bool, String> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        match unsafe { self.duplication.AcquireNextFrame(0, &mut info, &mut resource) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
            Err(e) => return Err(format!("AcquireNextFrame failed: {e:?}")),
        }
        let frame: ID3D11Texture2D = resource.and_then(|r| r.cast().ok()).ok_or("frame resource was not a texture")?;
        unsafe {
            context.CopyResource(&self.mirror, &frame);
            let _ = self.duplication.ReleaseFrame();
        }
        self.ready = true;
        Ok(true)
    }
}

/// A D3D11 hardware device on the adapter that owns the monitor: on hybrid-GPU
/// laptops the display output is on the iGPU and a default dGPU device cannot
/// duplicate it.
fn gpu_for_monitor(monitor: HMONITOR) -> Option<(ID3D11Device, ID3D11DeviceContext, D3D_FEATURE_LEVEL)> {
    let adapter = adapter_for_monitor(monitor);
    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    let mut level = D3D_FEATURE_LEVEL_11_0;
    let made = unsafe {
        match &adapter {
            Some(a) => D3D11CreateDevice(
                Some(a),
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device as *mut _),
                Some(&mut level as *mut _),
                Some(&mut context as *mut _),
            ),
            None => D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device as *mut _),
                Some(&mut level as *mut _),
                Some(&mut context as *mut _),
            ),
        }
    };
    made.ok()?;
    Some((device?, context?, level))
}

fn adapter_for_monitor(monitor: HMONITOR) -> Option<IDXGIAdapter> {
    let factory: IDXGIFactory = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).ok()? };
    let mut ai = 0u32;
    loop {
        let adapter: IDXGIAdapter = unsafe { factory.EnumAdapters(ai).ok()? };
        ai += 1;
        let mut oi = 0u32;
        loop {
            let output: IDXGIOutput = match unsafe { adapter.EnumOutputs(oi) } {
                Ok(o) => o,
                Err(_) => break,
            };
            oi += 1;
            let matches = unsafe { output.GetDesc().map(|d| d.Monitor == monitor).unwrap_or(false) };
            if matches {
                return Some(adapter);
            }
        }
    }
}

fn cloak(hwnd: HWND, on: bool) {
    let value = i32::from(on);
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &value as *const i32 as *const core::ffi::c_void, std::mem::size_of::<i32>() as u32);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

fn glass_window(x: i32, y: i32, w: i32, h: i32) -> windows::core::Result<HWND> {
    let class = w!("SmoothLens");
    static ONCE: OnceLock<()> = OnceLock::new();
    let inst: HINSTANCE = unsafe { GetModuleHandleW(None) }?.into();
    ONCE.get_or_init(|| {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: HICON::default(),
            hCursor: HCURSOR::default(),
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: class,
        };
        unsafe {
            RegisterClassW(&wc);
        }
    });
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
            class,
            w!("SmoothGlass"),
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(inst),
            None,
        )?;
        // Same click-through recipe as the shell's show window: layered + transparent.
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        Ok(hwnd)
    }
}

/// Apply the capture-exclusion affinity to another window of ours (the shell's content
/// window and its invisible twin), so the glass mirror never sees our own text.
/// `on = false` restores normal capture behaviour when the glass is off.
pub fn exclude_from_capture(hwnd: isize, on: bool) {
    unsafe {
        let h = HWND(hwnd as *mut core::ffi::c_void);
        let _ = SetWindowDisplayAffinity(h, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
    }
}

/// Distance of a window's monitor, used only by callers that want it.
pub fn monitor_of(hwnd: isize) -> isize {
    unsafe { MonitorFromWindow(HWND(hwnd as *mut core::ffi::c_void), MONITOR_DEFAULTTONEAREST).0 as isize }
}

/// Unused import guard: keeps the rect helper reachable for callers building shapes.
#[allow(dead_code)]
pub fn pane(x: f32, y: f32, w: f32, h: f32) -> Rect {
    rect(x, y, w, h)
}

#[allow(dead_code)]
fn _keep(_: &WINRECT, _: LPARAM) {}
