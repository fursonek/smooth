//! The window of a game on the whole screen, without the game knowing. A second process takes its picture, makes that larger and
//! shows it above everything, but lets the mouse through: what is clicked is still the window itself. So the bar goes on
//! whatever happens there, and nothing of it is in memory otherwise.
use crate::util::{self, hwnd, id};
pub use smooth_core::scale::Area;
use smooth_core::scale::{picture, shown, slower};
use smooth_core::video::Grey;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_Z};
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What the program is started with to become the second process.
pub const ARG: &str = "--enlarge";
/// Its window, by which the bar knows to step aside.
pub const CLASS: PCWSTR = w!("SmoothEnlarged");
const DOTS: &str = "dots";
/// Whether the window is still in front, and where, when nothing else happens.
const LOOK: Duration = Duration::from_millis(100);
/// Somebody who has just clicked in the settings waits for the window to come to the front.
const PATIENCE: Duration = Duration::from_secs(3);

// ---- The picture ----

const SHADERS: &str = include_str!("scale.hlsl");

/// As the shaders want it.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Where {
    from: [f32; 2],
    size: [f32; 2],
    to: [f32; 2],
    to_size: [f32; 2],
    pointer: [f32; 4],
}

/// The compiler for them comes with Windows. Only this process loads it.
fn compile(entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    type Compile = unsafe extern "system" fn(*const u8, usize, PCSTR, *const u8, *const u8, PCSTR, PCSTR, u32, u32, *mut Option<ID3DBlob>, *mut Option<ID3DBlob>) -> HRESULT;
    unsafe {
        let m = LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let f = GetProcAddress(m, s!("D3DCompile")).ok_or_else(Error::from_thread)?;
        let f = std::mem::transmute::<unsafe extern "system" fn() -> isize, Compile>(f);
        let (mut code, mut said) = (None, None);
        let r = f(SHADERS.as_ptr(), SHADERS.len(), PCSTR::null(), std::ptr::null(), std::ptr::null(), entry, target, 0, 0, &mut code, &mut said);
        if r.is_err() {
            let why = said.map(|b| String::from_utf8_lossy(bytes(&b)).into_owned()).unwrap_or_default();
            return Err(Error::new(r, why));
        }
        code.ok_or_else(Error::empty)
    }
}
fn bytes(b: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }
}

/// Something that can be painted from.
struct Texture {
    size: (u32, u32),
    view: ID3D11ShaderResourceView,
    target: Option<ID3D11RenderTargetView>,
}
/// One for the mouse, and the dot of it that points.
type Pointer = (Texture, (i32, i32));
struct Brush {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    whole: ID3D11VertexShader,
    corner: ID3D11VertexShader,
    larger: ID3D11PixelShader,
    crisp: ID3D11PixelShader,
    dots: ID3D11PixelShader,
    arrow: ID3D11PixelShader,
    numbers: ID3D11Buffer,
    over: ID3D11BlendState,
    /// The larger picture before it gets crisper.
    between: Option<Texture>,
}
impl Brush {
    fn new(kind: D3D_DRIVER_TYPE) -> Result<Brush> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
            let (dev, ctx) = (dev.ok_or_else(Error::empty)?, ctx.ok_or_else(Error::empty)?);
            let vertex = |name| {
                let mut s = None;
                dev.CreateVertexShader(bytes(&compile(name, s!("vs_4_0"))?), None, Some(&mut s))?;
                s.ok_or_else(Error::empty)
            };
            let dot = |name| {
                let mut s = None;
                dev.CreatePixelShader(bytes(&compile(name, s!("ps_4_0"))?), None, Some(&mut s))?;
                s.ok_or_else(Error::empty)
            };
            let mut numbers = None;
            let d = D3D11_BUFFER_DESC { ByteWidth: size_of::<Where>() as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            dev.CreateBuffer(&d, None, Some(&mut numbers))?;
            let mut blend = D3D11_BLEND_DESC::default();
            blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut over = None;
            dev.CreateBlendState(&blend, Some(&mut over))?;
            Ok(Brush {
                whole: vertex(s!("whole"))?,
                corner: vertex(s!("corner"))?,
                larger: dot(s!("larger"))?,
                crisp: dot(s!("crisp"))?,
                dots: dot(s!("dots"))?,
                arrow: dot(s!("arrow"))?,
                numbers: numbers.ok_or_else(Error::empty)?,
                over: over.ok_or_else(Error::empty)?,
                between: None,
                dev,
                ctx,
            })
        }
    }
    /// From dots, or to paint on.
    fn texture(&self, (w, h): (u32, u32), dots: Option<&[u32]>) -> Result<(ID3D11Texture2D, Texture)> {
        let on = if dots.is_some() { 0 } else { D3D11_BIND_RENDER_TARGET.0 };
        let d = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | on) as u32,
            ..Default::default()
        };
        if dots.is_some_and(|d| d.len() < (w * h) as usize) {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            let data = dots.map(|d| D3D11_SUBRESOURCE_DATA { pSysMem: d.as_ptr() as _, SysMemPitch: w * 4, SysMemSlicePitch: 0 });
            let mut t = None;
            self.dev.CreateTexture2D(&d, data.as_ref().map(|d| d as *const _), Some(&mut t))?;
            let t: ID3D11Texture2D = t.ok_or_else(Error::empty)?;
            let target = if dots.is_none() { Some(self.target(&t)?) } else { None };
            let view = self.view(&t)?;
            Ok((t, Texture { size: (w, h), view, target }))
        }
    }
    fn view(&self, t: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
        let mut v = None;
        unsafe { self.dev.CreateShaderResourceView(t, None, Some(&mut v))? };
        v.ok_or_else(Error::empty)
    }
    fn target(&self, t: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
        let mut v = None;
        unsafe { self.dev.CreateRenderTargetView(t, None, Some(&mut v))? };
        v.ok_or_else(Error::empty)
    }
    fn stroke(&self, from: &ID3D11ShaderResourceView, to: &ID3D11RenderTargetView, area: Area, n: &Where, how: &ID3D11PixelShader) {
        unsafe {
            let c = &self.ctx;
            c.UpdateSubresource(&self.numbers, 0, None, n as *const _ as _, 0, 0);
            // What is painted on must not be read from any more.
            c.PSSetShaderResources(0, Some(&[None]));
            c.OMSetRenderTargets(Some(&[Some(to.clone())]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: area.x as f32, TopLeftY: area.y as f32, Width: area.w as f32, Height: area.h as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
            c.PSSetShaderResources(0, Some(&[Some(from.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.numbers.clone())]));
            c.VSSetConstantBuffers(0, Some(&[Some(self.numbers.clone())]));
            c.VSSetShaderResources(0, Some(&[Some(from.clone())]));
            c.PSSetShader(how, None);
            let pointer = *how == self.arrow;
            c.VSSetShader(if pointer { &self.corner } else { &self.whole }, None);
            c.IASetPrimitiveTopology(if pointer { D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP } else { D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST });
            c.OMSetBlendState(pointer.then_some(&self.over), None, u32::MAX);
            c.Draw(if pointer { 4 } else { 3 }, 0);
            // Nobody looks at the vertices of what comes next.
            c.VSSetShaderResources(0, Some(&[None]));
        }
    }
    /// A part of a picture, larger, with black around it.
    fn paint(&mut self, from: &ID3D11ShaderResourceView, part: Area, to: &ID3D11RenderTargetView, area: Area, dots: bool) -> Result<()> {
        let pair = |a: i32, b: i32| [a as f32, b as f32];
        let n = Where { from: pair(part.x, part.y), size: pair(part.w, part.h), to: pair(area.x, area.y), to_size: pair(area.w, area.h), ..Default::default() };
        unsafe { self.ctx.ClearRenderTargetView(to, &[0.0, 0.0, 0.0, 1.0]) };
        if dots {
            self.stroke(from, to, area, &n, &self.dots);
            return Ok(());
        }
        let size = (area.w as u32, area.h as u32);
        if self.between.as_ref().is_none_or(|b| b.size != size) {
            self.between = Some(self.texture(size, None)?.1);
        }
        let Some(Texture { view, target: Some(target), .. }) = &self.between else { return Ok(()) };
        self.stroke(from, target, Area { x: 0, y: 0, ..area }, &Where { to: [0.0; 2], ..n }, &self.larger);
        self.stroke(view, to, area, &n, &self.crisp);
        Ok(())
    }
    /// The pointer, with its upper left corner there. `all`: the size of what is painted on.
    fn point(&self, a: &Texture, (x, y): (i32, i32), to: &ID3D11RenderTargetView, all: (i32, i32)) {
        let on = |v: i32, of: i32| v as f32 / of as f32 * 2.0 - 1.0;
        let (w, h) = (a.size.0 as i32, a.size.1 as i32);
        let n = Where { pointer: [on(x, all.0), -on(y, all.1), on(x + w, all.0), -on(y + h, all.1)], ..Default::default() };
        self.stroke(&a.view, to, Area { x: 0, y: 0, w: all.0, h: all.1 }, &n, &self.arrow);
    }
}

// ---- The pointer ----

/// A picture of a pointer: its dots, already multiplied by how much they cover.
struct Arrow {
    size: (u32, u32),
    hot: (i32, i32),
    dots: Vec<u32>,
}
/// How a dot is that was painted on black and on white. Those that turn what is below into its opposite become grey, which can be
/// seen on both.
fn covers(black: u32, white: u32) -> u32 {
    let ch = |v: u32, n: u32| (v >> (8 * n) & 255) as i32;
    if (0..3).any(|n| ch(white, n) < ch(black, n)) {
        return 0xff808080;
    }
    let a = 255 - (0..3).map(|n| ch(white, n) - ch(black, n)).min().unwrap_or(0);
    (a as u32) << 24 | black & 0xffffff
}
fn arrow(c: HCURSOR) -> Option<Arrow> {
    unsafe {
        let mut i = ICONINFO::default();
        GetIconInfo(c.into(), &mut i).ok()?;
        let mut b = BITMAP::default();
        let colour = !i.hbmColor.is_invalid();
        let of = if colour { i.hbmColor } else { i.hbmMask };
        GetObjectW(of.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        let _ = (DeleteObject(i.hbmColor.into()), DeleteObject(i.hbmMask.into()));
        // Without colours two pictures are one above the other.
        let (w, h) = (b.bmWidth, if colour { b.bmHeight } else { b.bmHeight / 2 });
        if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
            return None;
        }
        let on = |ground: u32| {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let mut at = std::ptr::null_mut();
            let made = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut at, None, 0);
            let out = made.ok().filter(|_| !at.is_null()).map(|m| {
                let all = std::slice::from_raw_parts_mut(at as *mut u32, (w * h) as usize);
                all.fill(ground);
                let old = SelectObject(dc, m.into());
                let _ = DrawIconEx(dc, 0, 0, c.into(), w, h, 0, None, DI_NORMAL);
                let _ = GdiFlush();
                let out = all.to_vec();
                SelectObject(dc, old);
                let _ = DeleteObject(m.into());
                out
            });
            let _ = DeleteDC(dc);
            out
        };
        let (black, white) = (on(0)?, on(0xffffff)?);
        Some(Arrow { size: (w as u32, h as u32), hot: (i.xHotspot as i32, i.yHotspot as i32), dots: black.into_iter().zip(white).map(|(b, w)| covers(b, w)).collect() })
    }
}

/// What is done to the mouse meanwhile. All of it is taken back in the end.
struct Mouse {
    hide: Option<unsafe extern "system" fn(BOOL) -> BOOL>,
    hidden: bool,
    speed: i32,
    slow: i32,
}
/// Whoever started us looks after the speed of the mouse in case we crash.
pub fn mouse_speed() -> i32 {
    let mut v = 10i32;
    let _ = unsafe { SystemParametersInfoW(SPI_GETMOUSESPEED, 0, Some(&mut v as *mut _ as _), Default::default()) };
    v
}
/// Not written down anywhere: after signing in again it is as it was.
pub fn set_mouse_speed(v: i32) {
    if mouse_speed() != v {
        let _ = unsafe { SystemParametersInfoW(SPI_SETMOUSESPEED, 0, Some(v as isize as _), Default::default()) };
    }
}
impl Mouse {
    fn new() -> Mouse {
        // Hides the pointer everywhere, and Windows brings it back when this process ends, however that happens.
        let hide = unsafe {
            LoadLibraryExW(w!("magnification.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().and_then(|m| {
                let start = std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn() -> BOOL>(GetProcAddress(m, s!("MagInitialize"))?);
                start().as_bool().then_some(())?;
                Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(BOOL) -> BOOL>(GetProcAddress(m, s!("MagShowSystemCursor"))?))
            })
        };
        let speed = mouse_speed();
        Mouse { hide, hidden: false, speed, slow: speed }
    }
    fn fit(&mut self, times: f32) {
        let mut how = [0i32; 3];
        let _ = unsafe { SystemParametersInfoW(SPI_GETMOUSE, 0, Some(how.as_mut_ptr() as _), Default::default()) };
        self.slow = slower(self.speed, times, how[2] != 0);
    }
    /// Take it over while there is a pointer. Without one the game listens to the mouse itself.
    fn take(&mut self, pointer: bool) {
        if pointer != self.hidden {
            self.hidden = pointer;
            if let Some(f) = self.hide {
                let _ = unsafe { f((!pointer).into()) };
            }
            set_mouse_speed(if pointer { self.slow } else { self.speed });
        }
    }
}
impl Drop for Mouse {
    fn drop(&mut self) {
        self.take(false);
        let _ = unsafe { ClipCursor(None) };
    }
}

// ---- The window ----

pub(crate) fn client(w: HWND) -> Option<Area> {
    unsafe {
        let (mut r, mut p) = (RECT::default(), POINT::default());
        GetClientRect(w, &mut r).ok()?;
        ClientToScreen(w, &mut p).ok().ok()?;
        Some(Area { x: p.x, y: p.y, w: r.right, h: r.bottom }).filter(|a| !a.empty())
    }
}
fn screen(w: HWND) -> Option<Area> {
    unsafe {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let r = GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut i).as_bool().then_some(i.rcMonitor)?;
        Some(Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
    }
}
/// Which part of its picture is the window without its title and edges.
fn inner(w: HWND, client: Area, taken: (i32, i32)) -> Option<Area> {
    let mut f = RECT::default();
    unsafe { DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut f as *mut _ as _, size_of::<RECT>() as u32).ok()? };
    part(client, Area { x: f.left, y: f.top, w: f.right - f.left, h: f.bottom - f.top }, taken)
}
/// The picture of a program that leaves the scale to Windows is smaller than what is seen of it.
fn part(client: Area, frame: Area, (w, h): (i32, i32)) -> Option<Area> {
    if frame.empty() {
        return None;
    }
    let (kx, ky) = (w as f32 / frame.w as f32, h as f32 / frame.h as f32);
    let on = |v: i32, k: f32| (v as f32 * k).round() as i32;
    let (x, y) = (on(client.x - frame.x, kx).max(0), on(client.y - frame.y, ky).max(0));
    Some(Area { x, y, w: on(client.w, kx).min(w - x), h: on(client.h, ky).min(h - y) }).filter(|a| !a.empty())
}

extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        // The mouse has to reach what is below.
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

/// Why it does not go, for people.
const LARGE: &str = "The window already fills the screen";
const WHOLE: &str = "There is no room to show every dot twice as large. Choose \u{201c}Sharp\u{201d} instead";
const BEHIND: &str = "The window did not come to the front";

/// The second process. Ends with the window, when something else comes to the front, and when its input is closed.
pub fn serve(args: &[String]) -> std::result::Result<(), String> {
    let h: isize = args.first().and_then(|a| a.parse().ok()).ok_or("No window")?;
    let dots = args.iter().any(|a| a == DOTS);
    let stop = unsafe { CreateEventW(None, true, false, None) }.map_err(|e| e.message())?;
    let at = id(HWND(stop.0));
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut vec![]);
        let _ = unsafe { SetEvent(HANDLE(at as _)) };
    });
    let since = Instant::now();
    while unsafe { GetForegroundWindow() } != hwnd(h) {
        if since.elapsed() > PATIENCE || unsafe { WaitForSingleObject(stop, 30) } == WAIT_OBJECT_0 {
            return Err(BEHIND.into());
        }
    }
    let (c, s) = client(hwnd(h)).zip(screen(hwnd(h))).ok_or(BEHIND)?;
    if picture((c.w, c.h), (s.w, s.h), dots).is_none() {
        let fits = picture((c.w, c.h), (s.w, s.h), false).is_some();
        return Err(if fits { WHOLE } else { LARGE }.into());
    }
    show(hwnd(h), dots, stop).map_err(|e| e.message())
}

fn show(game: HWND, dots: bool, stop: HANDLE) -> Result<()> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        let mut brush = Brush::new(D3D_DRIVER_TYPE_HARDWARE)?;
        // Taking the picture.
        let dxgi: IDXGIDevice = brush.dev.cast()?;
        let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
        let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(game)?;
        let mut size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        // Not every Windows knows these: no yellow frame, and more than sixty pictures a second.
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetMinUpdateInterval(Duration::from_millis(1).into());
        let fresh = CreateEventW(None, false, false, None)?;
        let wake = id(HWND(fresh.0));
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| SetEvent(HANDLE(wake as _))))?;

        // Showing it.
        let hi = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(procedure), hInstance: hi.into(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassExW(&class);
        let mut all = screen(game).ok_or_else(Error::empty)?;
        let ex = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let window = CreateWindowExW(ex, CLASS, w!("Uni Launcher"), WS_POPUP, all.x, all.y, all.w, all.h, None, None, Some(hi.into()), None)?;
        SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA)?;
        let chain: IDXGISwapChain2 = {
            let d = DXGI_SWAP_CHAIN_DESC1 {
                Width: all.w as u32,
                Height: all.h as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
                ..Default::default()
            };
            let f: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let c = f.CreateSwapChainForHwnd(&brush.dev, window, &d, None, None)?;
            let _ = f.MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER);
            c.cast()?
        };
        chain.SetMaximumFrameLatency(1)?;
        let ready = chain.GetFrameLatencyWaitableObject();
        let mut target = Some(brush.target(&chain.GetBuffer(0)?)?);
        // Every movement of the mouse wakes us, also while the game itself stands still.
        let mouse_moves = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
        let _ = RegisterRawInputDevices(&[mouse_moves], size_of::<RAWINPUTDEVICE>() as u32);

        let mut mouse = Mouse::new();
        let mut pointer: Option<(HCURSOR, Option<Pointer>)> = None;
        let mut last: Option<(ID3D11ShaderResourceView, Direct3D11CaptureFrame)> = None;
        let (mut place, mut at, mut looked) = (None, None, None::<Instant>);
        let mut seen = false;
        session.StartCapture()?;
        loop {
            let r = MsgWaitForMultipleObjectsEx(Some(&[stop, fresh]), LOOK.as_millis() as u32, QS_ALLINPUT, Default::default());
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            if r == WAIT_OBJECT_0 || !IsWindow(Some(game)).as_bool() {
                break;
            }
            let mut new = false;
            if looked.is_none_or(|t| t.elapsed() >= LOOK) {
                looked = Some(Instant::now());
                if GetForegroundWindow() != game || IsIconic(game).as_bool() {
                    break;
                }
                let (Some(c), Some(s)) = (client(game), screen(game)) else { break };
                // It may choose another size itself, until there is nothing left to do.
                let Some(p) = picture((c.w, c.h), (s.w, s.h), dots) else { break };
                if s != all {
                    all = s;
                    // Nothing may hold on to the old size.
                    drop(target.take());
                    brush.ctx.ClearState();
                    chain.ResizeBuffers(0, s.w as u32, s.h as u32, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT)?;
                    target = Some(brush.target(&chain.GetBuffer(0)?)?);
                    SetWindowPos(window, None, s.x, s.y, s.w, s.h, SWP_NOACTIVATE | SWP_NOZORDER)?;
                }
                if place != Some((c, p)) {
                    place = Some((c, p));
                    mouse.fit(p.w as f32 / c.w as f32);
                    new = true;
                }
            }
            let Some((c, p)) = place else { continue };
            // Only the newest picture counts.
            let mut frame = None;
            while let Ok(f) = pool.TryGetNextFrame() {
                frame = Some(f);
            }
            if let Some(f) = frame {
                let now = f.ContentSize()?;
                let t: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
                last = Some((brush.view(&t)?, f));
                new = true;
                if (now.Width, now.Height) != (size.Width, size.Height) && now.Width > 0 && now.Height > 0 {
                    size = SizeInt32 { ..now };
                    // The next one has all of it.
                    last = None;
                    pool.Recreate(&device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
                    continue;
                }
            }
            let mut i = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
            let there = GetCursorInfo(&mut i).is_ok() && i.flags.0 & CURSOR_SHOWING.0 != 0 && !i.hCursor.is_invalid();
            let spot = there.then(|| (i.hCursor, shown((i.ptScreenPos.x, i.ptScreenPos.y), c, p)));
            if seen {
                mouse.take(there);
            }
            if there && seen {
                keep_in(c);
            }
            if spot.as_ref().map(|s| (s.0 .0, s.1)) != at {
                at = spot.as_ref().map(|s| (s.0 .0, s.1));
                new = true;
            }
            let (Some((view, _)), Some(to), true) = (&last, &target, new) else { continue };
            let Some(part) = inner(game, c, (size.Width, size.Height)) else { continue };
            WaitForSingleObject(ready, 100);
            brush.paint(view, part, to, p, dots)?;
            if let Some((c, (x, y))) = spot {
                if pointer.as_ref().is_none_or(|p| p.0 != c) {
                    let a = arrow(c).and_then(|a| Some((brush.texture(a.size, Some(&a.dots)).ok()?.1, a.hot)));
                    pointer = Some((c, a));
                }
                if let Some((_, Some((t, hot)))) = &pointer {
                    brush.point(t, (x - hot.0, y - hot.1), to, (all.w, all.h));
                }
            }
            chain.Present(1, Default::default()).ok()?;
            if !std::mem::replace(&mut seen, true) {
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        drop(mouse);
        let _ = ShowWindow(window, SW_HIDE);
        let _ = (session.Close(), pool.Close());
        Ok(())
    }
}
/// Look at a part of a window now and then, in shades of grey and with every dot standing for eight by eight. `area` is where that
/// part is on the screen. With `green` it also looks for that colour, in all dots. Goes on for as long as `next` wants more.
pub(crate) fn glimpse(w: HWND, area: Area, every: Duration, green: bool, mut next: impl FnMut(Grey) -> bool) -> Result<()> {
    const STEP: usize = 8;
    unsafe {
        let (mut dev, mut ctx) = (None, None);
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
        let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev.ok_or_else(Error::empty)?, ctx.ok_or_else(Error::empty)?);
        let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dev.cast::<IDXGIDevice>()?)?.cast()?;
        let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(w)?;
        let size = item.Size()?;
        let part = inner(w, area, (size.Width, size.Height)).ok_or_else(Error::empty)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        let _ = session.SetIsBorderRequired(false);
        let d = D3D11_TEXTURE2D_DESC {
            Width: part.w as u32,
            Height: part.h as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut copy = None;
        dev.CreateTexture2D(&d, None, Some(&mut copy))?;
        let copy = copy.ok_or_else(Error::empty)?;
        session.StartCapture()?;
        let mut more = true;
        let mut silent = 0;
        while more && IsWindow(Some(w)).as_bool() {
            std::thread::sleep(every);
            let mut frame = None;
            while let Ok(f) = pool.TryGetNextFrame() {
                frame = Some(f);
            }
            let Some(f) = frame else {
                // It stands still, or is not drawn at all.
                silent += 1;
                if silent > 20 {
                    break;
                }
                continue;
            };
            let t: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
            let cut = D3D11_BOX { left: part.x as u32, top: part.y as u32, front: 0, right: (part.x + part.w) as u32, bottom: (part.y + part.h) as u32, back: 1 };
            ctx.CopySubresourceRegion(&copy, 0, 0, 0, 0, &t, 0, Some(&cut));
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let (gw, gh) = (part.w as usize / STEP, part.h as usize / STEP);
            let dot = |x: usize, y: usize| {
                let p = (m.pData as *const u8).add((y * STEP + STEP / 2) * m.RowPitch as usize + (x * STEP + STEP / 2) * 4);
                ((*p as u32 + *p.add(1) as u32 * 2 + *p.add(2) as u32) / 4) as u8
            };
            let g = Grey { w: gw, h: gh, dots: (0..gh).flat_map(|y| (0..gw).map(move |x| (x, y))).map(|(x, y)| dot(x, y)).collect(), green: vec![] };
            let has_green = |x: usize, y: usize| {
                (0..STEP).any(|j| {
                    let row = std::slice::from_raw_parts((m.pData as *const u8).add((y * STEP + j) * m.RowPitch as usize + x * STEP * 4), STEP * 4);
                    row.chunks(4).any(|p| p[1] > 110 && p[1] as i32 > p[2] as i32 + 50 && p[1] as i32 > p[0] as i32 + 35)
                })
            };
            let g = Grey { green: if green { (0..gh).flat_map(|y| (0..gw).map(move |x| (x, y))).map(|(x, y)| has_green(x, y)).collect() } else { vec![] }, ..g };
            ctx.Unmap(&copy, 0);
            more = next(g);
        }
        let _ = (session.Close(), pool.Close());
        Ok(())
    }
}
/// The pointer must not leave the window, which is smaller than what is seen. A game that holds it in less than that has its way.
fn keep_in(c: Area) {
    let all = RECT { left: c.x, top: c.y, right: c.x + c.w, bottom: c.y + c.h };
    let mut now = RECT::default();
    unsafe {
        let within = GetClipCursor(&mut now).is_ok() && now.left >= all.left && now.top >= all.top && now.right <= all.right && now.bottom <= all.bottom;
        if !within {
            let _ = ClipCursor(Some(&all));
        }
    }
}

// ---- The first process ----

/// The window is shown larger for as long as this is kept.
pub struct Enlarged {
    pub window: isize,
    child: Arc<Mutex<Child>>,
}
impl Drop for Enlarged {
    fn drop(&mut self) {
        // It hears that its input is closed.
        drop(self.child.lock().unwrap_or_else(|e| e.into_inner()).stdin.take());
    }
}
/// Show a window on its whole screen. `ended` hears the window, and what went wrong if anything did.
pub fn start(window: isize, dots: bool, ended: impl FnOnce(isize, Option<String>) + Send + 'static) -> std::result::Result<Enlarged, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let speed = mouse_speed();
    let mut c = Command::new(exe);
    c.args([ARG, &window.to_string()]).args(dots.then_some(DOTS)).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    let said = child.stderr.take();
    let child = Arc::new(Mutex::new(child));
    let kept = child.clone();
    util::thread("enlarged", move || {
        let mut text = String::new();
        // That ends when the process does.
        let _ = said.map(|mut s| s.read_to_string(&mut text));
        let bad = kept.lock().unwrap_or_else(|e| e.into_inner()).wait().is_ok_and(|s| !s.success());
        // It could not take back what it did to the mouse.
        if bad {
            set_mouse_speed(speed);
            let _ = unsafe { ClipCursor(None) };
        }
        ended(window, bad.then(|| text.lines().next().unwrap_or_default().to_string()));
    });
    Ok(Enlarged { window, child })
}

/// Win+Shift+Z, for as long as this is kept. Windows listens for it, so it works in a game too.
pub struct Shortcut(u32);
impl Drop for Shortcut {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}
/// `None` if another program has it.
pub fn shortcut(pressed: impl Fn() + Send + 'static) -> Option<Shortcut> {
    let (ready, wait) = std::sync::mpsc::sync_channel(0);
    util::thread("shortcut", move || unsafe {
        let mut m = MSG::default();
        // Nothing can be posted to a thread before it has looked once.
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        let ok = RegisterHotKey(None, 1, MOD_WIN | MOD_SHIFT | MOD_NOREPEAT, VK_Z.0 as u32).is_ok();
        let _ = ready.send(ok.then(|| GetCurrentThreadId()));
        while ok && GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == WM_HOTKEY {
                pressed();
            }
        }
        let _ = UnregisterHotKey(None, 1);
    });
    wait.recv_timeout(Duration::from_secs(1)).ok().flatten().map(Shortcut)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Paint with the processor, and look at every dot.
    fn paint(size: (u32, u32), dots: &[u32], part: Area, all: (i32, i32), area: Area, whole: bool, pointer: Option<(&Arrow, (i32, i32))>) -> Vec<u32> {
        let mut b = Brush::new(D3D_DRIVER_TYPE_WARP).unwrap();
        let from = b.texture(size, Some(dots)).unwrap().1;
        let (t, to) = b.texture((all.0 as u32, all.1 as u32), None).unwrap();
        let target = to.target.unwrap();
        b.paint(&from.view, part, &target, area, whole).unwrap();
        if let Some((a, at)) = pointer {
            b.point(&b.texture(a.size, Some(&a.dots)).unwrap().1, at, &target, all);
        }
        unsafe {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            t.GetDesc(&mut d);
            (d.Usage, d.BindFlags, d.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
            let mut copy = None;
            b.dev.CreateTexture2D(&d, None, Some(&mut copy)).unwrap();
            let copy = copy.unwrap();
            b.ctx.CopyResource(&copy, &t);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            b.ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
            let row = |y: i32| std::slice::from_raw_parts((m.pData as *const u8).add(y as usize * m.RowPitch as usize) as *const u32, all.0 as usize);
            let out = (0..all.1).flat_map(row).copied().collect();
            b.ctx.Unmap(&copy, 0);
            out
        }
    }
    const RED: u32 = 0xffff0000;
    const BLUE: u32 = 0xff0000ff;
    const BLACK: u32 = 0xff000000;

    #[test]
    fn dots_become_squares_and_the_title_is_left_out() {
        // Green is the title of the window, which is not wanted.
        const TITLE: u32 = 0xff00ff00;
        let from = [TITLE, TITLE, RED, BLUE, BLUE, RED];
        let all = paint((2, 3), &from, Area { x: 0, y: 1, w: 2, h: 2 }, (8, 6), Area { x: 1, y: 0, w: 6, h: 6 }, true, None);
        for (n, c) in all.iter().enumerate() {
            let (x, y) = (n as i32 % 8, n as i32 / 8);
            let want = if x == 0 || x == 7 {
                BLACK
            } else if ((x - 1) / 3 + y / 3) % 2 == 0 {
                RED
            } else {
                BLUE
            };
            assert_eq!(*c, want, "{x} {y}");
        }
    }
    #[test]
    fn a_plain_picture_stays_as_it_is_and_an_edge_gets_no_halo() {
        let grey = vec![0xff406080; 64];
        let (part, area) = (Area { x: 0, y: 0, w: 8, h: 8 }, Area { x: 0, y: 0, w: 20, h: 20 });
        assert!(paint((8, 8), &grey, part, (20, 20), area, false, None).iter().all(|c| *c == 0xff406080));
        let edge: Vec<u32> = (0..64).map(|n| if n % 8 < 4 { 0xff404040 } else { 0xffc0c0c0 }).collect();
        let out = paint((8, 8), &edge, part, (20, 20), area, false, None);
        let row: Vec<u32> = out[200..220].iter().map(|c| c & 255).collect();
        assert!(row.iter().all(|v| (0x40..=0xc0).contains(v)) && row.is_sorted(), "{row:x?}");
        // Sharp: hardly anything between the two sides.
        assert!(row.iter().filter(|v| (0x50..0xb0).contains(*v)).count() <= 2, "{row:x?}");
    }
    #[test]
    fn a_slanted_line_has_no_stairs() {
        let from: Vec<u32> = (0..1024).map(|n| if n % 32 > n / 32 { 0xffffffff } else { BLACK }).collect();
        let (part, area) = (Area { x: 0, y: 0, w: 32, h: 32 }, Area { x: 0, y: 0, w: 128, h: 128 });
        // How far the edge in each row is from where a straight one would be.
        let worst = |whole| {
            let out = paint((32, 32), &from, part, (128, 128), area, whole, None);
            let edge = |y: usize| out[y * 128..][..128].iter().map(|c| 1.0 - (c & 255) as f32 / 255.0).sum::<f32>() - y as f32;
            let all: Vec<f32> = (32..96).map(edge).collect();
            all.iter().copied().fold(f32::MIN, f32::max) - all.iter().copied().fold(f32::MAX, f32::min)
        };
        let (smooth, stairs) = (worst(false), worst(true));
        assert!(smooth < stairs / 3.0, "{smooth} {stairs}");
    }
    #[test]
    fn the_pointer_is_painted_over_it() {
        let a = Arrow { size: (2, 1), hot: (0, 0), dots: vec![0xff00ff00, 0] };
        let out = paint((2, 2), &[RED; 4], Area { x: 0, y: 0, w: 2, h: 2 }, (6, 6), Area { x: 0, y: 0, w: 6, h: 6 }, true, Some((&a, (3, 2))));
        let green: Vec<usize> = (0..36).filter(|n| out[*n] != RED).collect();
        assert_eq!((green, out[15]), (vec![15], 0xff00ff00));
    }
    #[test]
    fn a_pointer_covers_what_it_covers() {
        assert_eq!((covers(0, 0xffffff), covers(0xffffff, 0xffffff), covers(0, 0), covers(0xffffff, 0)), (0, 0xffffffff, BLACK, 0xff808080));
        let a = arrow(unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap()).unwrap();
        assert!(a.dots.len() == (a.size.0 * a.size.1) as usize);
        assert!(a.dots.contains(&0) && a.dots.iter().any(|d| d >> 24 == 255));
    }
    #[test]
    fn a_window_the_system_enlarges_is_cut_by_its_own_dots() {
        let (client, frame) = (Area { x: 110, y: 140, w: 1000, h: 500 }, Area { x: 100, y: 100, w: 1020, h: 550 });
        assert_eq!(part(client, frame, (1020, 550)), Some(Area { x: 10, y: 40, w: 1000, h: 500 }));
        assert_eq!(part(client, frame, (510, 275)), Some(Area { x: 5, y: 20, w: 500, h: 250 }));
        assert_eq!(part(client, Area::default(), (1, 1)), None);
    }
}
