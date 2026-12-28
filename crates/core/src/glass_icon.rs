//! Give a Windows icon a glass tile without changing its original pixels.
//! Both images use premultiplied BGRA, as do the shell's image loader and compositor.

/// Render one small square in memory. No badge is better than an empty tile.
pub fn tile(src: &[u8], width: u32, height: u32, size: u32) -> Option<Vec<u8>> {
    let (w, h, n) = (width as usize, height as usize, size as usize);
    if !(16..=256).contains(&n) || w == 0 || h == 0 || w.checked_mul(h)?.checked_mul(4)? != src.len() {
        return None;
    }
    let pixels = src.as_chunks::<4>().0;
    // Ignore transparent padding and faint drop shadows. Saturated pixels carry more of the logo's hue.
    let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
    let mut color = [0.0f32; 3];
    let (mut weight, mut area) = (0.0, 0.0);
    for (i, &[blue, green, red, alpha]) in pixels.iter().enumerate() {
        if alpha < 64 {
            continue;
        }
        let (x, y) = (i % w, i / w);
        (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
        let chroma = blue.max(green).max(red) - blue.min(green).min(red);
        let k = 32.0 + chroma as f32;
        for (sum, value) in color.iter_mut().zip([blue, green, red]) {
            *sum += k * value as f32;
        }
        weight += k * alpha as f32 / 255.0;
        area += alpha as f32 / 255.0;
    }
    if weight == 0.0 {
        return None;
    }
    let tint = color.map(|c| (c / weight).min(255.0));
    let dark = 0.072 * tint[0] + 0.715 * tint[1] + 0.213 * tint[2] < 118.0;
    let (sw, sh) = ((r - l) as f32, (b - t) as f32);
    // An already square, opaque badge fills the glass. Free-standing logos get breathing room.
    let full = area > 0.86 * sw * sh && sw.min(sh) >= 0.92 * sw.max(sh);
    let radius = 0.43 * n as f32;
    let scale = sw.max(sh) / (radius * if full { 2.05 } else { 1.49 });
    let sample = |x: f32, y: f32| {
        let x = x * scale + (l + r) as f32 * 0.5 - 0.5;
        let y = y * scale + (t + b) as f32 * 0.5 - 0.5;
        let (ix, iy) = (x.floor() as isize, y.floor() as isize);
        let mut p = [0.0; 4];
        for dy in 0..=1 {
            for dx in 0..=1 {
                let (u, v) = (ix + dx, iy + dy);
                if (u as usize) < w && (v as usize) < h {
                    let f = (1.0 - (x - u as f32).abs()) * (1.0 - (y - v as f32).abs()).max(0.0);
                    for (c, k) in p.iter_mut().zip(pixels[v as usize * w + u as usize]) {
                        *c += f * k as f32;
                    }
                }
            }
        }
        p
    };

    let mut dst = vec![0; n * n * 4];
    for (i, out) in dst.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (i % n) as f32 + 0.5 - n as f32 / 2.0;
        let y = (i / n) as f32 + 0.5 - n as f32 / 2.0;
        let (u, v) = (x / radius, y / radius);
        // Approximate signed distance close to the edge of a continuous-corner square.
        let edge = (1.0 - u.abs().powi(5) - v.abs().powi(5)) * radius / 5.0;
        let alpha = (edge + 0.5).clamp(0.0, 1.0);
        if alpha == 0.0 {
            continue;
        }
        let logo = sample(x, y);
        let shade = (0.5 + 0.45 * v + 0.07 * u).clamp(0.0, 1.0);
        let rim = (1.0 - edge / (radius * 0.042)).clamp(0.0, 1.0);
        let glint = (0.14 * (-v).max(0.0).powi(2) + 0.09 * v.max(0.0).powi(4) + rim * (0.61 - 0.39 * shade)).min(1.0);
        for c in 0..3 {
            let base = if dark { [255.0, 248.0, 242.0][c] + shade * (0.32 * tint[c] - 77.0) } else { [56.0, 39.0, 35.0][c] + 0.45 * tint[c] - shade * (23.0 + 0.22 * tint[c]) };
            let value = logo[c] + base * (1.0 - logo[3] / 255.0);
            out[c] = ((value + (255.0 - value) * glint).clamp(0.0, 255.0) * alpha).round() as u8;
        }
        out[3] = (255.0 * alpha).round() as u8;
    }
    Some(dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_or_inconsistent_images() {
        assert!(tile(&[0; 16], 2, 2, 64).is_none());
        assert!(tile(&[255; 4], u32::MAX, u32::MAX, 64).is_none());
        assert!(tile(&[255; 4], 1, 1, u32::MAX).is_none());
    }

    #[test]
    fn preserves_premultiplication_and_clips_square_badges() {
        let image = tile(&[30, 50, 210, 255].repeat(16 * 16), 16, 16, 96).unwrap();
        let pixels = image.as_chunks::<4>().0;
        assert_eq!(pixels[0], [0; 4]);
        assert_eq!(pixels[48 * 96 + 48], [30, 50, 210, 255]);
        assert!(pixels.iter().any(|p| (1..255).contains(&p[3])));
        assert!(pixels.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])));
    }

    #[test]
    fn trims_padding_and_centres_a_wide_logo_without_stretching() {
        let mut src = vec![0; 20 * 20 * 4];
        for y in 2..6 {
            for x in 1..17 {
                src[(y * 20 + x) * 4 + 3] = 255;
            }
        }
        let pic = tile(&src, 20, 20, 64).unwrap();
        let p = pic.as_chunks::<4>().0;
        assert!(p[32 * 64 + 16][0] < 5);
        assert!(p[17 * 64 + 32][0] > 160);
        assert!(p[47 * 64 + 32][0] > 160);
        assert_eq!(p[32 * 64 + 32], [0, 0, 0, 255]);
    }
}
