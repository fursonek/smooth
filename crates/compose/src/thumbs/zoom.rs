//! A single, click-through DirectComposition scene. The desktop visual must
//! exclude the changing window, otherwise its native resize shows through.
use super::*;
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowRect};

type CreateDesktop = unsafe extern "system" fn(HWND, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;
type UpdateDesktop = unsafe extern "system" fn(isize, *const HWND, u32, *const HWND, u32, *mut RECT, *mut SIZE, u32) -> HRESULT;

pub(super) struct Registration(isize);

impl Drop for Registration {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(self.0);
            }
        }
    }
}

/// The three registrations and the visuals are released together on
/// cancellation. No style, position or opacity on the source HWND is changed.
pub struct ZoomScene {
    tree: Tree,
    win: HWND,
    source: HWND,
    _wall: Registration,
    _desktop: Registration,
    app: Registration,
}

pub(super) fn attach_desktop(t: &Tree, host: &IDCompositionVisual2, win: HWND, source: HWND, area: (i32, i32)) -> Result<(Registration, Registration)> {
    unsafe {
        // The Windows 11 multi-window visual has an extra flags argument.
        // Treat missing exports or an unexpected virtual desktop as unsupported.
        let dll = GetModuleHandleW(w!("dwmapi.dll"))?;
        let create = GetProcAddress(dll, PCSTR(163 as _)).ok_or_else(|| Error::from(E_FAIL))?;
        let update = GetProcAddress(dll, PCSTR(164 as _)).ok_or_else(|| Error::from(E_FAIL))?;
        let create: CreateDesktop = std::mem::transmute(create);
        let update: UpdateDesktop = std::mem::transmute(update);
        let shell = GetShellWindow();
        let mut screen = RECT::default();
        GetWindowRect(shell, &mut screen)?;

        if (screen.left, screen.top, screen.right, screen.bottom) != (0, 0, area.0, area.1) {
            return Err(E_INVALIDARG.into());
        }
        let (wall, id) = shared_picture(t, win, shell, screen, false).ok_or_else(|| Error::from(E_FAIL))?;
        let wallpaper = Registration(id);
        // With a null reference, FALSE inserts at the front of all siblings.
        host.AddVisual(&wall.cast::<IDCompositionVisual2>()?, false, None)?;
        let mut raw = std::ptr::null_mut();
        let mut desktop = Registration(0);
        let status = create(win, t.dev.as_raw(), &mut raw, &mut desktop.0);
        let background = (!raw.is_null()).then(|| IUnknown::from_raw(raw));

        status.ok()?;
        let background = background.ok_or_else(|| Error::from(E_FAIL))?;
        let mut bounds = screen;
        let mut size = SIZE { cx: area.0, cy: area.1 };
        let omit = [source, win];
        update(desktop.0, std::ptr::null(), 0, omit.as_ptr(), omit.len() as u32, &mut bounds, &mut size, 1).ok()?;

        if bounds != screen || (size.cx, size.cy) != area {
            return Err(E_INVALIDARG.into());
        }
        host.AddVisual(&background.cast::<IDCompositionVisual2>()?, false, None)?;
        Ok((wallpaper, desktop))
    }
}

impl ZoomScene {
    pub fn prepare(win: isize, source: isize, area: (i32, i32)) -> Result<Self> {
        let win = HWND(win as _);
        let source = HWND(source as _);
        unsafe {
            let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
            let target = dev.CreateTargetForHwnd(win, true)?;
            let host = dev.CreateVisual()?;
            target.SetRoot(&host)?;
            let t = Tree { dev, host, _target: target };
            let (wall, desktop) = attach_desktop(&t, &t.host, win, source, area)?;
            Ok(Self { tree: t, win, source, _wall: wall, _desktop: desktop, app: Registration(0) })
        }
    }

    pub fn play(&mut self, crop: Rect, work: Rect, time: Duration, sample: impl Fn(f32) -> (Rect, f32)) -> Result<()> {
        self.project(crop, work, time, None, |t| {
            let (r, radius) = sample(t);
            (r, radius, 1.0)
        })
    }

    /// Live pixels throughout the entrance. Only replace the small portion
    /// of the desktop occupied by this window and its shadow.
    pub fn arrive(&mut self, crop: Rect, gfx: &Gfx, scale: f32, bottom: bool, time: Duration, sample: impl Fn(f32) -> (Rect, f32, f32)) -> Result<()> {
        let work = sample(1.0).0.inset(-32.0 * scale, -32.0 * scale);
        self.project(crop, work, time, Some((gfx, scale, bottom)), sample)
    }

    fn project(&mut self, crop: Rect, work: Rect, time: Duration, arrival: Option<(&Gfx, f32, bool)>, sample: impl Fn(f32) -> (Rect, f32, f32)) -> Result<()> {
        if self.app.0 != 0 || crop.w < 1.0 || crop.h < 1.0 || time.is_zero() {
            return Err(E_INVALIDARG.into());
        }
        let t = &self.tree;
        unsafe {
            t.host.SetClip2(&windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F { left: work.x, top: work.y, right: work.right(), bottom: work.bottom() })?;
            let rc = RECT { left: crop.x as i32, top: crop.y as i32, right: crop.right() as i32, bottom: crop.bottom() as i32 };
            let (picture, id) = shared_picture(t, self.win, self.source, rc, false).ok_or_else(|| Error::from(E_FAIL))?;

            self.app = Registration(id);
            let page = t.dev.CreateVisual()?;
            page.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            page.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
            let picture = picture.cast::<IDCompositionVisual2>()?;
            page.AddVisual(&picture, false, None)?;
            let frames: [(Rect, f32, f32); SAMPLES] = std::array::from_fn(|i| sample(i as f32 / (SAMPLES - 1) as f32));
            let seconds = time.as_secs_f64();
            let track = |f: &dyn Fn(Rect, f32) -> f32| animation(t, seconds, frames.map(|(bounds, r, _)| f(bounds, r)));
            if let Some((gfx, scale, bottom)) = arrival {
                page.cast::<IDCompositionVisual3>()?.SetOpacity(&animation(t, seconds, frames.map(|f| f.2))?)?;
                // One low-intensity sweep, anchored to the same transform as
                // the window. Failure to paint a highlight is non-fatal.
                if let Ok(rim) = Rim::new(t, gfx, crop, frames[SAMPLES - 1].1, scale) {
                    let track = std::array::from_fn(|i| {
                        let u = i as f32 / (SAMPLES - 1) as f32;
                        let row = 1.13 - 1.48 * u;
                        (if bottom { row } else { 1.0 - row }, 0.32 * (std::f32::consts::PI * (u / 0.8).min(1.0)).sin().max(0.0))
                    });
                    let _ = rim.attach(t, &page, &picture, 0.0).and_then(|_| rim.play(t, seconds, track));
                }
            }
            let k = t.dev.CreateScaleTransform()?;
            k.SetScaleX(&track(&|r, _| r.w / crop.w)?)?;
            k.SetScaleY(&track(&|r, _| r.h / crop.h)?)?;
            page.SetTransform(&k)?;
            page.SetOffsetX(&track(&|r, _| r.x)?)?;
            page.SetOffsetY(&track(&|r, _| r.y)?)?;
            let clip = rounded_edges(t, (crop.w, crop.h), 0.0, 0.0)?;
            let rx = track(&|r, c| c * crop.w / r.w)?;
            let ry = track(&|r, c| c * crop.h / r.h)?;
            clip.SetTopLeftRadiusX(&rx)?;
            clip.SetTopRightRadiusX(&rx)?;
            clip.SetBottomLeftRadiusX(&rx)?;
            clip.SetBottomRightRadiusX(&rx)?;
            clip.SetTopLeftRadiusY(&ry)?;
            clip.SetTopRightRadiusY(&ry)?;
            clip.SetBottomLeftRadiusY(&ry)?;
            clip.SetBottomRightRadiusY(&ry)?;
            page.SetClip(&clip)?;
            t.host.AddVisual(&page, false, None)?;
            // Even a busy shell must leave a fully interactive desktop. Release
            // the view only after the app is at exact pixel alignment.
            let out = t.dev.CreateAnimation()?;
            out.AddCubic(0.0, 1.0, 0.0, 0.0, 0.0)?;
            if arrival.is_some() {
                // Hand off only at 1:1. This preserves text and fades the
                // desktop back to the native shadow without a hard cut.
                let k = 1.0 / (seconds as f32 * 0.2);
                out.AddCubic(seconds * 0.8, 1.0, 0.0, -3.0 * k * k, 2.0 * k * k * k)?;
                out.End(seconds, 0.0)?;
            } else {
                out.End(seconds * 0.79, 0.0)?;
            }
            t.host.cast::<IDCompositionVisual3>()?.SetOpacity(&out)?;

            t.dev.Commit()?;

            Ok(())
        }
    }
}
