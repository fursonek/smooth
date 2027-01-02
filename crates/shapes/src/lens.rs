//! A piece of liquid glass over a picture: the middle shows what is behind it, and towards the
//! edge the glass curves, so the picture bends there and its colours part a little.

/// A picture in premultiplied BGRA.
pub struct Picture<'a> {
    pub w: u32,
    pub h: u32,
    pub bgra: &'a [u8],
}

impl Picture<'_> {
    fn at(&self, x: f32, y: f32, channel: usize) -> f32 {
        let (x, y) = (x.clamp(0.0, self.w as f32 - 1.0), y.clamp(0.0, self.h as f32 - 1.0));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w as usize - 1), (y0 + 1).min(self.h as usize - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let p = |x: usize, y: usize| self.bgra[(y * self.w as usize + x) * 4 + channel] as f32;
        let top = p(x0, y0) + (p(x1, y0) - p(x0, y0)) * fx;
        let bottom = p(x0, y1) + (p(x1, y1) - p(x0, y1)) * fx;
        top + (bottom - top) * fy
    }
}

/// `screen`: the size the picture is stretched to. `at`: left, top, width, height of the glass on
/// it. `radius`: of its corners. The result is `width`×`height` pixels of BGRA.
pub fn bend(picture: &Picture, screen: (f32, f32), at: (f32, f32, f32, f32), radius: f32) -> (u32, u32, Vec<u8>) {
    let (left, top, w, h) = at;
    let (pw, ph) = (w.round().max(1.0) as u32, h.round().max(1.0) as u32);
    let mut out = vec![255u8; pw as usize * ph as usize * 4];
    if picture.w == 0 || picture.h == 0 || picture.bgra.len() < picture.w as usize * picture.h as usize * 4 {
        return (pw, ph, out);
    }
    let (kx, ky) = (picture.w as f32 / screen.0.max(1.0), picture.h as f32 / screen.1.max(1.0));
    let (hw, hh) = (w / 2.0, h / 2.0);
    let r = radius.clamp(0.0, hw.min(hh));
    // How wide the curved edge is, and how far it reaches past itself.
    let bevel = (hw.min(hh) * 0.7).clamp(1.0, 34.0);
    let reach = bevel * 1.5;
    for j in 0..ph {
        for i in 0..pw {
            let (x, y) = (i as f32 + 0.5 - hw, j as f32 + 0.5 - hh);
            let (qx, qy) = (x.abs() - (hw - r), y.abs() - (hh - r));
            // Distance to the edge (negative inside) and the direction out.
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let (nx, ny) = if qx > 0.0 || qy > 0.0 {
                let (a, b) = (qx.max(0.0), qy.max(0.0));
                let n = a.hypot(b).max(1e-6);
                (a / n * x.signum(), b / n * y.signum())
            } else if qx > qy {
                (x.signum(), 0.0)
            } else {
                (0.0, y.signum())
            };
            let edge = (1.0 + d / bevel).clamp(0.0, 1.0);
            let push = reach * edge * edge;
            let n = (j * pw + i) as usize * 4;
            // Blue bends most, red least.
            for (channel, part) in [(0, 1.14), (1, 1.0), (2, 0.88)] {
                let sx = (left + i as f32 + 0.5 - nx * push * part) * kx - 0.5;
                let sy = (top + j as f32 + 0.5 - ny * push * part) * ky - 0.5;
                out[n + channel] = picture.at(sx, sy, channel).round() as u8;
            }
        }
    }
    (pw, ph, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture that gets lighter from left to right.
    fn ramp() -> Vec<u8> {
        (0..100u32 * 100).flat_map(|n| [(n % 100 * 2) as u8, (n % 100 * 2) as u8, (n % 100 * 2) as u8, 255]).collect()
    }

    #[test]
    fn the_middle_is_as_it_is_and_the_edge_bends_inwards() {
        let bgra = ramp();
        let (w, h, out) = bend(&Picture { w: 100, h: 100, bgra: &bgra }, (100.0, 100.0), (10.0, 20.0, 80.0, 60.0), 10.0);
        assert_eq!((w, h), (80, 60));
        let grey = |x: usize, y: usize| out[(y * 80 + x) * 4 + 1] as i32;
        assert_eq!(grey(40, 30), 100);
        // At the left edge it shows what lies further in.
        assert!(grey(0, 30) > 20);
        assert!(grey(79, 30) < 178);
    }

    #[test]
    fn no_picture_is_no_panic() {
        let (w, h, out) = bend(&Picture { w: 0, h: 0, bgra: &[] }, (100.0, 100.0), (0.0, 0.0, 4.0, 4.0), 2.0);
        assert_eq!((w, h, out.len()), (4, 4, 64));
    }
}
