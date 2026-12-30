//! Image types, the monitor crop and the shape of the wallpaper reveal.
use std::path::Path;

pub const EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp", "webp", "gif", "tif", "tiff", "jxl"];

pub fn is_image_path(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Centre crop in source pixels for Windows' Fill layout.
pub fn crop(w: u32, h: u32, width: u32, height: u32) -> Option<(i32, i32, i32, i32)> {
    if w == 0 || h == 0 || width == 0 || height == 0 || w > i32::MAX as u32 || h > i32::MAX as u32 {
        return None;
    }
    let scale = (w as f64 / width as f64).min(h as f64 / height as f64);
    let cw = ((width as f64 * scale).round() as u32).clamp(1, w);
    let ch = ((height as f64 * scale).round() as u32).clamp(1, h);
    Some((((w - cw) / 2) as i32, ((h - ch) / 2) as i32, cw as i32, ch as i32))
}

/// From the top midpoint to both bottom corners, plus an antialiasing margin.
pub fn curtain_radius(width: f32, height: f32) -> f32 {
    (0.5 * width).hypot(height) + 2.0
}

/// Integrate a U-shaped speed curve. The edge travels at 1.9 times the
/// average speed near the corners and 0.55 times at the centre.
pub fn curtain_cubic(distance: f32, seconds: f32) -> (f32, f32, f32) {
    let k = 1.0 / seconds;
    (1.9 * distance * k, -2.7 * distance * k * k, 1.8 * distance * k * k * k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_crops_the_long_axis_and_rejects_empty_images() {
        assert_eq!(crop(3840, 1080, 1920, 1080), Some((960, 0, 1920, 1080)));
        assert_eq!(crop(1920, 1920, 1920, 1080), Some((0, 420, 1920, 1080)));
        assert_eq!(crop(1, 10, 1, 2000), Some((0, 0, 1, 10)));
        assert_eq!(crop(0, 100, 1920, 1080), None);
    }

    #[test]
    fn curtain_covers_each_display_with_a_slow_middle_and_no_reversal() {
        for (w, h) in [(1920.0, 1080.0), (1080.0, 1920.0), (5120.0, 1440.0)] {
            let r = curtain_radius(w, h);
            let radius = |t: f32| {
                let (a, b, c) = curtain_cubic(r, 0.64);
                let s = t * 0.64;
                s * (a + s * (b + s * c))
            };
            assert_eq!(radius(0.0), 0.0);
            assert!((radius(0.5) - r * 0.5).abs() < 0.001);
            assert!(radius(1.0) > (w * 0.5).hypot(h));
            let step = |i: i32| radius((i + 1) as f32 / 100.0) - radius(i as f32 / 100.0);
            assert!((0..100).all(|i| step(i) > 0.0));
            assert!(step(0) > 3.0 * step(50) && step(99) > 3.0 * step(50));
        }
    }
}
