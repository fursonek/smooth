#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn center_point(&self) -> (f32, f32) {
        (self.cx(), self.cy())
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, (self.w - 2.0 * dx).max(0.0), (self.h - 2.0 * dy).max(0.0))
    }
    pub fn offset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn scale(&self, k: f32) -> Rect {
        rect(self.x * k, self.y * k, self.w * k, self.h * k)
    }
    /// Take a strip off one side; `self` keeps the rest.
    pub fn cut_top(&mut self, h: f32) -> Rect {
        let h = h.min(self.h);
        let r = rect(self.x, self.y, self.w, h);
        self.y += h;
        self.h -= h;
        r
    }
    pub fn cut_bottom(&mut self, h: f32) -> Rect {
        let h = h.min(self.h);
        self.h -= h;
        rect(self.x, self.y + self.h, self.w, h)
    }
    pub fn cut_left(&mut self, w: f32) -> Rect {
        let w = w.min(self.w);
        let r = rect(self.x, self.y, w, self.h);
        self.x += w;
        self.w -= w;
        r
    }
    pub fn cut_right(&mut self, w: f32) -> Rect {
        let w = w.min(self.w);
        self.w -= w;
        rect(self.x + self.w, self.y, w, self.h)
    }
    /// `n` equal columns with `gap` between them.
    pub fn columns(&self, n: usize, gap: f32) -> Vec<Rect> {
        let w = (self.w - gap * (n as f32 - 1.0)) / n as f32;
        (0..n).map(|i| rect(self.x + i as f32 * (w + gap), self.y, w, self.h)).collect()
    }
    pub fn center(&self, w: f32, h: f32) -> Rect {
        rect(self.cx() - w / 2.0, self.cy() - h / 2.0, w, h)
    }
}

/// Project the two horizontal edges of one picture. A single perspective transform keeps
/// the text continuous, even when the edge nearest the dock narrows ahead of the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection {
    pub top: [f32; 3],
    pub bottom: [f32; 3],
    pub opacity: f32,
    /// Signed reflected light across a moving fold. Zero leaves pixels intact.
    pub light: f32,
}

impl Projection {
    /// Non-trivial coefficients of a row-vector projective matrix, followed by opacity.
    /// After dividing by W, both ends of each scan line land on their respective edges.
    pub fn matrix(self, width: f32, height: f32) -> [f32; 8] {
        let [x, y, w] = self.top;
        let [u, v, b] = self.bottom;
        let span = w.max(b);
        let (a, z) = (span / w, span / b);
        [span / width, (u * z - x * a) / height, (v * z - y * a) / height, (z - a) / height, x * a, y * a, a, self.opacity]
    }
}

#[cfg(test)]
mod projection_tests {
    use super::*;

    #[test]
    fn maps_all_four_corners_even_when_the_dock_is_above() {
        for (a, b) in [(230.0, 70.0), (70.0, 230.0), (150.0, 150.0)] {
            let f = Projection { top: [48.0, 17.0, a], bottom: [540.0, 222.0, b], opacity: 0.5, light: 0.0 };
            let [xx, yx, yy, yw, tx, ty, tw, _] = f.matrix(768.0, 400.0);
            for (y, [left, top, width]) in [(0.0, f.top), (400.0, f.bottom)] {
                let w = tw + y * yw;
                assert!(w > 0.0);
                assert!(((ty + y * yy) / w - top).abs() < 0.001);
                for (x, dest) in [(0.0, left), (768.0, left + width)] {
                    assert!(((tx + y * yx + x * xx) / w - dest).abs() < 0.001);
                }
            }
        }
    }
}
