//! Extend the palette of a maximised window into the reserved strip.
//! Two small textures crossfade without changing the work area.
use crate::{glass::fade, Gfx, Layer};
use smooth_motion::ease_out_expo;
use smooth_shapes::Rect;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub struct Band {
    pub visual: ContainerVisual,
    current: Layer,
    previous: Layer,
    target: Vec<u8>,
    from: Vec<u8>,
    transition: Option<(Instant, Duration)>,
    bounds: Rect,
}

/// The attached edge keeps the original panel boundaries. Farther away,
/// soften horizontal changes gradually, leaving flat fills exactly flat.
/// This happens only for a changed palette, without a live blur effect.
fn diffuse(row: &[u8], height: i32, top: bool) -> Vec<u8> {
    let stride = row.len();
    let steps = (height / 9).clamp(4, 12) as usize;
    let mut image = vec![0; stride * (steps + 1)];
    let offset = |step| if top { steps - step } else { step };
    image[offset(0) * stride..][..stride].copy_from_slice(row);
    for step in 1..=steps {
        let from = offset(step - 1) * stride;
        let to = offset(step) * stride;
        for x in (0..stride).step_by(4) {
            let l = from + x.saturating_sub(4);
            let r = from + (x + 4).min(stride - 4);
            for c in 0..3 {
                let sum = image[l + c] as u16 + 2 * image[from + x + c] as u16 + image[r + c] as u16;
                image[to + x + c] = ((sum + 2) / 4) as u8;
            }
            image[to + x + 3] = 255;
        }
    }
    image
}

fn texture(row: &[u8], depth: i32, reverse: bool, upright: bool) -> (u32, u32, Vec<u8>) {
    let wide = diffuse(row, depth, reverse);
    let (w, h) = (row.len() / 4, wide.len() / row.len());
    if !upright {
        return (w as u32, h as u32, wide);
    }
    let mut tall = vec![0; wide.len()];
    for (i, p) in wide.as_chunks::<4>().0.iter().enumerate() {
        let j = (i % w * h + i / w) * 4;
        tall[j..j + 4].copy_from_slice(p);
    }
    (h as u32, w as u32, tall)
}

/// Interrupt a crossfade at its displayed colour, even during fast switches.
fn blend(from: &[u8], to: &[u8], fraction: f32) -> Vec<u8> {
    if fraction >= 1.0 || from.len() != to.len() {
        return to.to_vec();
    }
    let t = ease_out_expo(fraction);
    from.iter().zip(to).map(|(&a, &b)| (a as f32 + (b as f32 - a as f32) * t).round() as u8).collect()
}

impl Band {
    pub fn new(gfx: &Rc<Gfx>) -> Result<Self> {
        let visual = gfx.compositor.CreateContainerVisual()?;
        let current = gfx.layer()?;
        let previous = gfx.layer()?;
        visual.Children()?.InsertAtTop(&current.visual)?;
        visual.Children()?.InsertAtTop(&previous.visual)?;
        previous.visual.SetOpacity(0.0)?;
        visual.SetOpacity(0.0)?;
        Ok(Self { visual, current, previous, from: vec![], target: vec![], transition: None, bounds: Rect::default() })
    }

    pub fn visible(&self) -> bool {
        !self.target.is_empty()
    }

    pub fn hide(&mut self, time: Duration) -> Result<()> {
        if !self.visible() {
            return Ok(());
        }
        self.target.clear();
        self.from.clear();
        self.transition = None;
        fade(&self.visual, None, 0.0, time, Duration::ZERO)
    }

    pub fn update(&mut self, bounds: Rect, upright: bool, colours: Vec<u8>, time: Duration) -> Result<()> {
        if colours.is_empty() || !colours.len().is_multiple_of(4) {
            return Ok(());
        }
        if self.target == colours && self.bounds == bounds && !self.current.stale() {
            return Ok(());
        }
        let first = self.target.is_empty();
        let now = Instant::now();
        let size = Vector2 { X: bounds.w, Y: bounds.h };
        let paint = |l: &Layer, pixels: &[u8]| -> Result<()> {
            let (depth, origin) = if upright { (bounds.w, bounds.x) } else { (bounds.h, bounds.y) };
            let (w, h, image) = texture(pixels, depth as i32, origin == 0.0, upright);
            l.paint(w as f32, h as f32, 1.0, |p| p.raw(w, h, &image))?;
            l.stretch()?;
            l.visual.SetSize(size)
        };
        self.visual.SetSize(size)?;
        self.visual.SetOffset(Vector3 { X: bounds.x, Y: bounds.y, Z: 0.0 })?;
        // Keep the new row opaque below the fading old one, so the wallpaper
        // never shows through halfway between windows.
        if !first && !time.is_zero() {
            let fraction = self.transition.map_or(1.0, |(start, duration)| now.saturating_duration_since(start).as_secs_f32() / duration.as_secs_f32());
            self.from = blend(&self.from, &self.target, fraction);
            paint(&self.previous, &self.from)?;
            let c = self.visual.Compositor()?;
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, 1.0)?;
            let ease: CompositionEasingFunction = match CompositionEasingFunction::CreateExponentialEasingFunction(&c, CompositionEasingFunctionMode::Out, smooth_motion::EXPO) {
                Ok(e) => e.cast()?,
                Err(_) => c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })?.cast()?,
            };
            a.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease)?;
            a.SetDuration(crate::glass::span(time))?;
            self.previous.visual.StartAnimation(h!("Opacity"), &a)?;
            self.transition = Some((now, time));
        } else {
            self.transition = None;
            fade(&self.previous.visual, None, 0.0, Duration::ZERO, Duration::ZERO)?;
        }
        paint(&self.current, &colours)?;
        if first {
            fade(&self.visual, None, 1.0, time, Duration::ZERO)?;
        }
        self.target = colours;
        self.bounds = bounds;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupting_a_fade_keeps_the_colour_and_alpha() {
        let a = [0, 10, 30, 255];
        let b = [255, 20, 0, 255];
        let mid = blend(&a, &b, 0.12);
        assert!(mid[0] > 120 && mid[0] < 210);
        assert_eq!(mid[3], 255);
        assert_eq!(blend(&mid, &a, 0.0), mid);
        assert_eq!(blend(&mid, &a, 1.0), a);
        assert_eq!(blend(&[], &b, 0.0), b);
    }

    #[test]
    fn attached_side_preserves_the_palette_while_the_far_side_is_softened() {
        let row = [15, 20, 33, 255, 255, 221, 170, 255];
        for reverse in [false, true] {
            let (w, h, wide) = texture(&row, 48, reverse, false);
            let (width, height, tall) = texture(&row, 48, reverse, true);
            assert_eq!((w, h), (height, width));
            let offset = if reverse { wide.len() - row.len() } else { 0 };
            assert_eq!(wide[offset..offset + row.len()], row);
            assert_ne!(wide[..row.len()], wide[wide.len() - row.len()..]);
            for (i, p) in wide.as_chunks::<4>().0.iter().enumerate() {
                let j = (i % 2 * h as usize + i / 2) * 4;
                assert_eq!(p, &tall[j..j + 4]);
            }
        }
        assert!(diffuse(&[65, 20, 35, 255], 120, false).as_chunks::<4>().0.iter().all(|p| *p == [65, 20, 35, 255]));
    }
}
