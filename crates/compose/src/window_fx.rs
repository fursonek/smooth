//! Window closing effects. Geometry is sampled once, then
//! driven entirely by the compositor, even if the source process has exited.
use crate::glass::{span, ui_color};
use crate::{Gfx, Layer};
use smooth_shapes::color::rgb;
use smooth_shapes::Rect;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

fn xy(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

pub fn close_scene(gfx: &Gfx, picture: &Layer, wave: bool, scale: f32, time: Duration, sample: impl Fn(f32) -> (Rect, f32, Rect, f32)) -> Result<ContainerVisual> {
    let c = &gfx.compositor;
    let root = c.CreateContainerVisual()?;
    let linear = c.CreateLinearEasingFunction()?;
    let full = sample(0.0).0;
    let animate = |v: &SpriteVisual, clip: bool, track: &dyn Fn(f32) -> (Rect, f32)| -> Result<()> {
        let pos = c.CreateVector3KeyFrameAnimation()?;
        let size = c.CreateVector2KeyFrameAnimation()?;
        let alpha = c.CreateScalarKeyFrameAnimation()?;
        let inset = c.CreateScalarKeyFrameAnimation()?;
        for i in 0..=50 {
            let t = i as f32 / 50.0;
            let (r, k) = track(t);
            if clip {
                inset.InsertKeyFrameWithEasingFunction(t, full.h - r.h, &linear)?;
            } else {
                pos.InsertKeyFrameWithEasingFunction(t, Vector3 { X: r.x, Y: r.y, Z: 0.0 }, &linear)?;
                size.InsertKeyFrameWithEasingFunction(t, xy(r.w, r.h), &linear)?;
            }
            alpha.InsertKeyFrameWithEasingFunction(t, k, &linear)?;
        }
        if clip {
            let mask = c.CreateInsetClip()?;
            inset.SetDuration(span(time))?;
            mask.StartAnimation(h!("BottomInset"), &inset)?;
            v.SetClip(&mask)?;
            v.SetOffset(Vector3 { X: full.x, Y: full.y, Z: 0.0 })?;
        } else {
            pos.SetDuration(span(time))?;
            size.SetDuration(span(time))?;
            v.StartAnimation(h!("Offset"), &pos)?;
            v.StartAnimation(h!("Size"), &size)?;
        }
        alpha.SetDuration(span(time))?;
        v.StartAnimation(h!("Opacity"), &alpha)?;
        Ok(())
    };
    // The picture is already on screen. Animate that visual in place.
    animate(&picture.visual, wave, &|t| {
        let (r, k, _, _) = sample(t);
        (r, k)
    })?;
    // A broad blue afterglow, a tight cyan falloff and the white phosphor
    // core. Leave more light behind the moving wave than in front of it.
    for (height, strength) in [(60.0, 0.32), (16.0, 0.74), (2.6, 1.0)] {
        let band = c.CreateSpriteVisual()?;
        let brush = c.CreateLinearGradientBrush()?;
        let core = height < 3.0;
        let center = if wave && !core { 0.34 } else { 0.5 };
        let stops = if core {
            brush.SetEndPoint(xy(1.0, 0.0))?;
            [(0.0, 0x9d7bff, 0.84), (0.12, 0x61eeff, 1.0), (0.5, 0xffffff, 1.0), (0.88, 0x94faff, 1.0), (1.0, 0x9874ff, 0.84)]
        } else {
            brush.SetEndPoint(xy(0.0, 1.0))?;
            [(0.0, 0x6455ff, 0.0), (center * 0.7, 0x3a8aff, 0.45), (center, 0x89faff, 1.0), (center + 0.16, 0x3e94ff, 0.56), (1.0, 0x7951ff, 0.0)]
        };
        brush.SetStartPoint(xy(0.0, 0.0))?;
        for (at, tint, k) in stops {
            brush.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(rgb(tint).alpha(k * strength)))?)?;
        }
        band.SetBrush(&brush)?;
        animate(&band, false, &|t| {
            let (_, _, r, k) = sample(t);
            // Keep the hot line thin. Bloom follows the energy of the
            // sweep or the remaining picture width as the tube cools.
            let spread = if wave { 0.56 + 0.60 * t * t } else { 0.27 + 0.73 * (r.w / full.w.max(1.0)).sqrt() };
            let h = height * scale * if core { 0.68 + 0.32 * k } else { spread };
            let extra = if core || wave { 0.0 } else { h * 0.32 };
            let intensity = if core { k } else { k * k };
            (r.center(r.w + extra, h).offset(0.0, h * (0.5 - center)), intensity)
        })?;
        root.Children()?.InsertAtTop(&band)?;
    }
    Ok(root)
}
