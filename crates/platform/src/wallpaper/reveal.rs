//! Two short-lived pictures on Explorer's wallpaper layer. The outgoing
//! picture covers Windows' crossfade while the compositor reveals the new one.
use crate::util::Monitor;
use smooth_core::wallpaper::{curtain_cubic, curtain_radius};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Only use an existing desktop layer. If Explorer has a different arrangement,
/// let Windows do the change without an animation.
fn layer() -> Option<(HWND, HWND)> {
    unsafe {
        let desktop = FindWindowW(w!("Progman"), None).ok()?;
        if let Ok(icons) = FindWindowExW(Some(desktop), None, w!("SHELLDLL_DefView"), None) {
            if FindWindowExW(Some(desktop), None, w!("WorkerW"), None).is_ok() {
                return Some((desktop, icons));
            }
        }
        // Older shells keep the wallpaper in the next top-level WorkerW.
        let mut previous = None;
        while let Ok(worker) = FindWindowExW(None, previous, w!("WorkerW"), None) {
            if FindWindowExW(Some(worker), None, w!("SHELLDLL_DefView"), None).is_ok() {
                let background = FindWindowExW(None, Some(worker), w!("WorkerW"), None).ok()?;
                if IsWindowVisible(background).as_bool() {
                    return Some((background, HWND_BOTTOM));
                }
            }
            previous = Some(worker);
        }
        None
    }
}

struct Host(HWND);

unsafe extern "system" fn window_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, msg, w, l) }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

pub(super) struct Reveal {
    // Destroy the window while both surfaces are still attached.
    host: Host,
    old: IDCompositionVisual,
    new: IDCompositionVisual,
    device: IDCompositionDevice,
    _target: IDCompositionTarget,
}

impl Reveal {
    pub(super) fn prepare(previous: &str, path: &str, screen: &Monitor) -> Result<Self> {
        let (parent, behind) = layer().ok_or(Error::from(E_FAIL))?;
        let (w, h) = (screen.w as u32, screen.h as u32);
        unsafe {
            let mut device = None;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None)?;
            let device = device.ok_or(Error::from(E_FAIL))?;
            let dxgi: IDXGIDevice = device.cast()?;
            let dc: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: 0,
            };
            let picture = |file: &str| -> Result<IDCompositionVisual> {
                let pixels = crate::image::desktop(file, w, h)?;
                let swapchain: IDXGISwapChain1 = factory.CreateSwapChainForComposition(&device, &desc, None)?;
                let back: ID3D11Texture2D = swapchain.GetBuffer(0)?;
                device.GetImmediateContext()?.UpdateSubresource(&back, 0, None, pixels.bgra.as_ptr().cast(), w * 4, 0);
                swapchain.Present(0, DXGI_PRESENT(0)).ok()?;
                let visual = dc.CreateVisual()?;
                visual.SetContent(&swapchain)?;
                Ok(visual)
            };
            let old = picture(previous)?;
            let new = picture(path)?;
            let instance = GetModuleHandleW(None)?;
            let class = w!("SmoothWallpaperReveal");
            let wc = WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: instance.into(), lpszClassName: class, ..Default::default() };
            let _ = RegisterClassW(&wc);
            let mut point = POINT { x: screen.x, y: screen.y };
            ScreenToClient(parent, &mut point).ok()?;
            let host = Host(CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT,
                class,
                None,
                WS_CHILD | WS_CLIPSIBLINGS,
                point.x,
                point.y,
                screen.w,
                screen.h,
                Some(parent),
                None,
                Some(instance.into()),
                None,
            )?);
            let target = dc.CreateTargetForHwnd(host.0, true)?;
            target.SetRoot(&old)?;
            dc.Commit()?;
            dc.WaitForCommitCompletion()?;
            SetWindowPos(host.0, Some(behind), point.x, point.y, screen.w, screen.h, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            DwmFlush()?;
            Ok(Self { host, old, new, device: dc, _target: target })
        }
    }

    /// Windows already owns the new picture. The old visual stays opaque
    /// until the expanding clip covers it, even if Explorer is slow to paint.
    pub(super) fn play(&self, screen: &Monitor, duration: Duration) -> Result<()> {
        unsafe {
            self.animate(&self.new, screen.w as f32, screen.h as f32, duration.as_secs_f32())?;
            self.old.AddVisual(&self.new, true, None)?;
            self.device.Commit()?;
            self.device.WaitForCommitCompletion()?;
            self.wait(duration.max(Duration::from_millis(1000)));
            // Keep the last frame intact until the desktop underneath is presented.
            DwmFlush()?;
            let _ = ShowWindow(self.host.0, SW_HIDE);
            Ok(())
        }
    }

    /// This worker owns a child of Explorer. Keep processing its messages
    /// while the compositor animates the clip and Windows updates underneath.
    fn wait(&self, duration: Duration) {
        let until = Instant::now() + duration;
        unsafe {
            while let Some(left) = until.checked_duration_since(Instant::now()) {
                if MsgWaitForMultipleObjectsEx(None, left.as_millis() as u32 + 1, QS_ALLINPUT, MWMO_INPUTAVAILABLE) != WAIT_OBJECT_0 {
                    break;
                }
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = DispatchMessageW(&msg);
                }
            }
        }
    }

    /// Expand a semicircle down from the top centre. Both images stay still
    /// and opaque. Only the compositor moves the edge.
    fn animate(&self, v: &IDCompositionVisual, w: f32, h: f32, seconds: f32) -> Result<()> {
        unsafe {
            let sweep = |from: f32, to: f32| -> Result<IDCompositionAnimation> {
                let a = self.device.CreateAnimation()?;
                let (linear, quadratic, cubic) = curtain_cubic(to - from, seconds);
                a.AddCubic(0.0, from, linear, quadratic, cubic)?;
                a.End(seconds as f64, to)?;
                Ok(a)
            };
            let cx = 0.5 * w;
            let r = curtain_radius(w, h);
            let clip = self.device.CreateRectangleClip()?;
            // Both lower corners meet on the centreline. Use pixels on both
            // axes so a wide monitor doesn't stretch the circle into an oval.
            clip.SetTop2(-r)?;
            clip.SetLeft(&sweep(cx, cx - r)?)?;
            clip.SetRight(&sweep(cx, cx + r)?)?;
            clip.SetBottom(&sweep(0.0, r)?)?;
            clip.SetBottomLeftRadiusX(&sweep(0.0, r)?)?;
            clip.SetBottomLeftRadiusY(&sweep(0.0, r)?)?;
            clip.SetBottomRightRadiusX(&sweep(0.0, r)?)?;
            clip.SetBottomRightRadiusY(&sweep(0.0, r)?)?;
            v.SetClip(&clip)
        }
    }
}
