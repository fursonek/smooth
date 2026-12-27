//! Draw in source pixels, inside the thumbnail's own clip and perspective.
//! The two textures, opacity and travelling highlight are shared by every row.
use super::{animation, Tree, SAMPLES};
use crate::{Gfx, Painter};
use smooth_shapes::{color::rgb, Rect};
use windows::core::*;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_numerics::Matrix3x2;

pub(super) struct Rim {
    border: IDCompositionSurface,
    spot: IDCompositionSurface,
    fade: IDCompositionEffectGroup,
    slide: IDCompositionTranslateTransform,
    radius: f32,
    width: f32,
    height: f32,
}

impl Rim {
    pub fn new(t: &Tree, gfx: &Gfx, crop: Rect, radius: f32, scale: f32) -> Result<Self> {
        unsafe {
            let factory = t.dev.CreateSurfaceFactory(&gfx.drawing_device())?;
            let paint = |w: f32, h: f32, draw: &dyn Fn(&Painter)| -> Result<IDCompositionSurface> {
                let surface = factory.CreateSurface(w as u32, h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
                let mut pt = POINT::default();
                let dc: ID2D1DeviceContext = surface.BeginDraw(None, &mut pt)?;
                dc.SetDpi(96.0, 96.0);
                dc.Clear(None);
                let base = Matrix3x2 { M11: 1.0, M22: 1.0, M31: pt.x as f32, M32: pt.y as f32, ..Default::default() };
                draw(&Painter::new(&dc, gfx, base, 1.0, (w, h)));
                drop(dc);
                surface.EndDraw()?;
                Ok(surface)
            };
            let border = paint(crop.w, crop.h, &|p| {
                for (width, tint, alpha) in [(12.0, 0x586cff, 0.08), (6.0, 0x447dff, 0.19), (3.0, 0x7963ff, 0.89), (1.25, 0x73dfff, 0.88)] {
                    p.stroke(p.area(), radius, width * scale, rgb(tint).alpha(alpha));
                }
            })?;
            let r = (42.0 * scale).ceil();
            let spot = paint(2.0 * r, 2.0 * r, &|p| {
                for i in (1..=24).rev() {
                    let k = i as f32 / 24.0;
                    p.circle(r, r, r * k, rgb(0x526bff).mix(rgb(0x4defff), 1.0 - k).alpha(0.085 * (1.0 - k)));
                }
                p.circle(r, r, 4.0 * scale, rgb(0xdfffff).alpha(0.94));
            })?;
            let fade = t.dev.CreateEffectGroup()?;
            fade.SetOpacity2(0.0)?;
            Ok(Self { border, spot, fade, slide: t.dev.CreateTranslateTransform()?, radius: r, width: crop.w, height: crop.h })
        }
    }

    pub fn attach(&self, t: &Tree, band: &IDCompositionVisual2, content: &IDCompositionVisual2, start: f32) -> Result<()> {
        unsafe {
            let layer = t.dev.CreateVisual()?;
            layer.SetOffsetY2(-start)?;
            layer.SetContent(&self.border)?;
            layer.SetEffect(&self.fade)?;
            for x in [0.0, self.width] {
                let v = t.dev.CreateVisual()?;
                v.SetContent(&self.spot)?;
                v.SetOffsetX2(x - self.radius)?;
                v.SetOffsetY2(-self.radius)?;
                v.SetTransform(&self.slide)?;
                layer.AddVisual(&v, true, None)?;
            }
            // Explicit sibling: a null reference would tuck the light behind
            // opaque thumbnails, leaving only the transparent corners lit.
            band.AddVisual(&layer, true, content)
        }
    }

    pub fn play(&self, t: &Tree, seconds: f64, track: [(f32, f32); SAMPLES]) -> Result<()> {
        let y = animation(t, seconds, track.map(|(row, _)| row * self.height))?;
        let alpha = animation(t, seconds, track.map(|(_, gain)| gain))?;
        unsafe {
            self.slide.SetOffsetY(&y)?;
            self.fade.SetOpacity(&alpha)
        }
    }
}
