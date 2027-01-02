//! Wallpaper sampling and the part of a shared picture that belongs to each screen.
pub mod engine;

/// Left, top, right and bottom in desktop coordinates. Screens can extend left of or above the main one.
type Bounds = [i32; 4];

#[derive(Clone, Copy)]
pub struct Span {
    desktop: Bounds,
    screen: Bounds,
}

impl Span {
    pub fn new(screen: Bounds, all: impl IntoIterator<Item = Bounds>) -> Option<Self> {
        let [mut left, mut top, mut right, mut bottom] = screen;
        if right <= left || bottom <= top {
            return None;
        }
        for [l, t, r, b] in all {
            if r > l && b > t {
                left = left.min(l);
                top = top.min(t);
                right = right.max(r);
                bottom = bottom.max(b);
            }
        }
        let desktop = [left, top, right, bottom];
        (desktop != screen).then_some(Self { desktop, screen })
    }

    /// Fill the desktop once. Return x, y, width and height in the original image.
    pub fn region(self, w: u32, h: u32) -> Option<(i32, i32, i32, i32)> {
        let (w, h) = (i32::try_from(w).ok()?, i32::try_from(h).ok()?);
        if w == 0 || h == 0 {
            return None;
        }
        let [left, top, right, bottom] = self.desktop;
        let (dw, dh) = (right as f64 - left as f64, bottom as f64 - top as f64);
        let scale = (w as f64 / dw).min(h as f64 / dh);
        // Round shared edges the same way on both screens, keeping at least one pixel.
        let axis = |lo: i32, hi: i32, start: i32, span: f64, size: i32| {
            let offset = (size as f64 - span * scale) / 2.0;
            let at = |p: i32| (offset + (p as f64 - start as f64) * scale).round() as i32;
            let a = at(lo).clamp(0, size - 1);
            (a, at(hi).clamp(a + 1, size) - a)
        };
        let [l, t, r, b] = self.screen;
        let (x, width) = axis(l, r, left, dw, w);
        let (y, height) = axis(t, b, top, dh, h);
        Some((x, y, width, height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_screen_can_be_lower_and_listed_last() {
        let main = [0, 0, 2560, 1440];
        let right = [2560, -164, 5120, 1436];
        let all = [right, [0; 4], main];
        let first = Span::new(main, all).unwrap();
        assert_eq!(first.region(5120, 1604), Some((0, 164, 2560, 1440)));
        assert_eq!(first.region(2560, 802), Some((0, 82, 1280, 720)));
        assert_eq!(Span::new(right, all).unwrap().region(5120, 1604), Some((2560, 0, 2560, 1600)));
    }

    #[test]
    fn one_fill_for_the_whole_desktop() {
        let main = [0, 0, 1920, 1080];
        let left = Span::new(main, [main, [-1280, 0, 0, 1024]]).unwrap();
        let above = Span::new(main, [main, [0, -1080, 1920, 0]]).unwrap();
        assert_eq!(left.region(3200, 1080), Some((1280, 0, 1920, 1080)));
        assert_eq!(above.region(1920, 2160), Some((0, 1080, 1920, 1080)));
        assert_eq!(above.region(3840, 2160), Some((960, 1080, 1920, 1080)));
        assert_eq!(left.region(1, 1), Some((0, 0, 1, 1)));
        assert_eq!(left.region(0, 1), None);
        assert!(Span::new(main, [main, main, [0; 4]]).is_none());
    }
}
