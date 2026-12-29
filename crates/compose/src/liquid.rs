//! Screen-aligned wallpaper lens for Smooth. Visual inspiration: Liquid Glass Context Menu by neel0012-r.
//! Coordinates are physical monitor pixels. Composition handles clipping and motion.
use crate::{Bitmap, Shape};
use smooth_shapes::color::Palette;
use std::rc::Rc;

// Bilinear sampling with clamped borders, including surfaces sliding off the screen.
#[inline]
fn channel(b: &Bitmap, x: f32, y: f32, c: usize) -> f32 {
    let (x, y) = (x.clamp(0., (b.w - 1) as f32), y.clamp(0., (b.h - 1) as f32));
    let (i, j) = (x as u32, y as u32);
    let (u, v) = (x - i as f32, y - j as f32);
    let row = |r| {
        let start = (r * b.w + i) as usize * 4 + c;
        let left = b.bgra[start] as f32;
        let right = b.bgra[start + if i + 1 < b.w { 4 } else { 0 }] as f32;
        left + (right - left) * u
    };
    let a = row(j);
    a + (row((j + 1).min(b.h - 1)) - a) * v
}

// Signed distance and analytic outward normal of a rounded rectangle.
fn surface(x: f32, y: f32, w: f32, h: f32, r: f32) -> (f32, f32, f32) {
    let (a, b) = (x.abs() - w + r, y.abs() - h + r);
    if a > 0. && b > 0. {
        let d = (a * a + b * b).sqrt();
        (r - d, (a / d).copysign(x), (b / d).copysign(y))
    } else if a > b {
        (r - a, x.signum(), 0.)
    } else {
        (r - b, 0., y.signum())
    }
}

/// Refract a screen-aligned wallpaper, or a second lens over an already rendered panel.
pub fn refract(bg: &Bitmap, shape: Shape, scale: f32, pal: &Palette, hover: bool) -> Rc<Bitmap> {
    let rect = shape.rect;
    let (w, h) = (rect.w.round().max(1.) as u32, rect.h.round().max(1.) as u32);
    let (hw, hh) = (w as f32 * 0.5, h as f32 * 0.5);
    let radius = shape.radius.clamp(0., hw.min(hh));
    // Smoothstep gives the bevel zero slope at both ends. Cap its width on
    // short islands so the opposing edges leave a flat area behind the text.
    let width = (if hover { 6. } else { 13. } * scale).min(0.65 * hw.min(hh));
    let mut px = Vec::with_capacity(w as usize * h as usize * 4);
    let base = if pal.dark { 12. } else { 246. };
    for row in 0..h {
        for col in 0..w {
            let (depth, nx, ny) = surface(col as f32 + 0.5 - hw, row as f32 + 0.5 - hh, hw, hh, radius);
            let u = (1. - depth / width).clamp(0., 1.);
            let weight = u * u * (3. - 2. * u);
            let offset = width * weight * 0.88;
            let x = rect.x + col as f32 - nx * offset;
            let y = rect.y + row as f32 - ny * offset;
            let split = weight * scale * 0.75;
            let samples = [channel(bg, x - split * nx, y - split * ny, 0), channel(bg, x, y, 1), channel(bg, x + split * nx, y + split * ny, 2)];
            // Modulate tint by the brightness of the background, using a
            // single coefficient for all channels so coloured edges stay clean.
            let luma = (samples[0] + 5. * samples[1] + 2. * samples[2]) / 2040.;
            let contrast = if pal.dark { luma } else { 1. - luma };
            let tint = if hover { 0. } else { (pal.tint.0.a + 0.24 * contrast * contrast).min(0.85) };
            let facing = (0.5 - 0.3 * nx - 0.4 * ny).clamp(0., 1.);
            let highlight = pal.rim.0.a * facing * (1. - depth / (2. * scale)).clamp(0., 1.);
            let opacity = if hover { 0.18 + 0.48 * weight } else { 1. };
            for sample in samples {
                let colour = sample + (base - sample) * tint;
                px.push(((colour + (255. - colour) * highlight) * opacity).round() as u8);
            }
            px.push((255. * opacity).round() as u8);
        }
    }
    Bitmap::new(w, h, px)
}

/// Window rectangles clipped to one lens, in texture coordinates.
pub(crate) fn intersections(area: smooth_shapes::Rect, frames: &[smooth_shapes::Rect]) -> Vec<smooth_shapes::Rect> {
    let mut cuts = Vec::new();
    for frame in frames {
        let (x, y) = (area.x.max(frame.x), area.y.max(frame.y));
        let (w, h) = (area.right().min(frame.right()) - x, area.bottom().min(frame.bottom()) - y);
        if w <= 0. || h <= 0. {
            continue;
        }
        let cut = smooth_shapes::rect(x - area.x, y - area.y, w, h);
        if w == area.w && h == area.h {
            return vec![cut];
        }
        cuts.push(cut);
    }
    cuts
}

// A large panel should have the same tint as a small island. Keep specular
// highlights on the outline instead of stretching them across the interior.
fn window_tint(pal: &Palette) -> [(f32, smooth_shapes::color::Color); 2] {
    let a = if pal.dark { pal.tint.0.a * 1.75 + 0.04 } else { pal.tint.0.a + 0.38 };
    [(0., pal.solid.alpha(a)), (1., pal.tint.1.alpha((a + 0.055).min(0.97)))]
}

/// The opaque part is refracted wallpaper. Clear only the application frames,
/// then tint the transparent parts once, even when two windows overlap.
pub(crate) fn paint_windows(p: &mut crate::Painter, wall: &Bitmap, cuts: &[smooth_shapes::Rect], radius: f32, pal: &Palette) {
    let area = p.area();
    if cuts != [area] {
        p.image_fit(wall, area, 1.);
    }
    let stops = window_tint(pal);
    let (top, bottom) = pal.rim;
    let rim = [(0.0, top.alpha(top.a * 0.65)), (0.32, bottom.alpha(bottom.a * 0.55)), (0.72, bottom.alpha(bottom.a * 0.22)), (1.0, top.alpha(top.a * 0.35))];
    for &cut in cuts {
        p.clip(cut);
        p.clear_clip();
        p.fill_gradient(area, 0., &stops, false);
        p.glass_edge(area, radius, &rim);
        p.unclip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::{color::rgb, rect};

    #[test]
    fn window_tint_has_no_bright_band_and_tracks_the_slider() {
        for dark in [true, false] {
            let mut last = 0.;
            for strength in [0.3, 0.62, 0.95] {
                let mut p = Palette::new(dark, rgb(0xff943b), strength);
                p.apply_liquid(strength);
                let [(start, top), (end, bottom)] = window_tint(&p);
                assert_eq!((start, end), (0., 1.));
                assert!(last < top.a && top.a <= bottom.a && bottom.a < 1.);
                assert!((top.luminance() - bottom.luminance()).abs() < 0.15);
                last = top.a;
            }
        }
    }

    #[test]
    fn moving_windows_only_reveal_their_part_of_the_lens() {
        let area = rect(50., 100., 120., 40.);
        let first = rect(-30., 80., 140., 60.);
        let second = rect(140., 120., 55., 60.);
        assert_eq!(intersections(area, &[first, second]), [rect(0., 0., 60., 40.), rect(90., 20., 30., 20.)]);
        assert!(intersections(area, &[rect(170., 100., 20., 40.)]).is_empty());
        assert_eq!(intersections(area, &[first, rect(0., 0., 300., 200.)]), [rect(0., 0., 120., 40.)]);
        assert!(intersections(area, &[]).is_empty());
    }

    #[test]
    fn edges_refract_inwards_and_the_centre_stays_aligned() {
        let p = Palette::new(true, rgb(0xff8000), 0.3);
        let mut pixels = [0, 0, 0, 255].repeat(80 * 40);
        for y in 0..40 {
            for x in 10..20 {
                pixels[(y * 80 + x) * 4 + 1] = 255;
            }
        }
        let bg = Bitmap::new(80, 40, pixels);
        let shape = Shape { rect: rect(0., 0., 80., 40.), radius: 15. };
        let b = refract(&bg, shape, 1., &p, false);
        let green = |x: usize| b.bgra[(20 * 80 + x) * 4 + 1];
        assert!(green(0) > 130 && green(40) < 20);
        assert!(green(14) > 100 && green(30) < 20);
        assert!(b.bgra.chunks_exact(4).all(|p| p[3] == 255));
    }

    #[test]
    fn hover_clamps_offscreen_samples_and_premultiplies_alpha() {
        let bg = Bitmap::new(1, 1, vec![255; 4]);
        let p = Palette::new(false, rgb(0xff8000), 0.4);
        let b = refract(&bg, Shape { rect: rect(-9., -4., 12., 6.), radius: 20. }, 1.5, &p, true);
        assert!(b.bgra.chunks_exact(4).all(|p| p[3] < 255 && p[..3].iter().all(|v| *v <= p[3])));
    }

    #[test]
    fn rounded_corner_normals_follow_the_arc() {
        let (_, x, y) = surface(-19., -19., 20., 20., 8.);
        assert!((x + std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001 && x == y);
        assert_eq!(surface(0., -19., 20., 20., 8.), (1., 0., -1.));
    }
}
