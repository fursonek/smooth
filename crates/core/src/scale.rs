//! Showing a small window on the whole screen: where its picture goes, and what that means for the mouse.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Area {
    pub fn empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }
}

/// The largest picture with the same proportions, in the middle of the screen. `whole`: each of its dots becomes a square of
/// whole dots, as old games want it. `None` if it cannot get larger.
pub fn picture((w, h): (i32, i32), (to_w, to_h): (i32, i32), whole: bool) -> Option<Area> {
    if w <= 0 || h <= 0 || to_w <= 0 || to_h <= 0 {
        return None;
    }
    let (w, h, to_w, to_h) = (w as i64, h as i64, to_w as i64, to_h as i64);
    let (pw, ph) = if whole {
        let n = (to_w / w).min(to_h / h);
        (w * n, h * n)
    } else if w * to_h > h * to_w {
        (to_w, (h * to_w + w / 2) / w)
    } else {
        ((w * to_h + h / 2) / h, to_h)
    };
    (pw > w && ph > h).then_some(Area { x: ((to_w - pw) / 2) as i32, y: ((to_h - ph) / 2) as i32, w: pw as i32, h: ph as i32 })
}

/// Where a spot of the window is in the picture of it.
pub fn shown((x, y): (i32, i32), window: Area, picture: Area) -> (i32, i32) {
    let on = |v: i32, from: i32, len: i32, to: i32, size: i32| to + ((v - from) as f32 * size as f32 / len.max(1) as f32 + 0.5 * size as f32 / len.max(1) as f32) as i32;
    (on(x, window.x, window.w, picture.x, picture.w), on(y, window.y, window.h, picture.y, picture.h))
}

/// What the steps of Windows for the speed of the mouse do when it does not make quick movements longer.
const STEPS: [f32; 20] = [0.03125, 0.0625, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 2.75, 3.0, 3.25, 3.5];
/// A step of Windows (1 to 20) that makes up for the picture being larger than the window, as a movement in the window is
/// that much longer on the screen. `longer`: Windows makes quick movements longer, and its steps are even then.
pub fn slower(step: i32, times: f32, longer: bool) -> i32 {
    let step = step.clamp(1, 20);
    let speed = |n: i32| if longer { n as f32 / 10.0 } else { STEPS[n as usize - 1] };
    let want = speed(step) / times.max(1.0);
    (1..=step).min_by(|a, b| (speed(*a) - want).abs().total_cmp(&(speed(*b) - want).abs())).unwrap_or(step)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_picture_is_as_large_as_fits_and_in_the_middle() {
        let a = |x, y, w, h| Some(Area { x, y, w, h });
        assert_eq!(picture((1280, 720), (1920, 1200), false), a(0, 60, 1920, 1080));
        assert_eq!(picture((640, 480), (1920, 1080), false), a(240, 0, 1440, 1080));
        assert_eq!(picture((320, 240), (1920, 1080), true), a(320, 60, 1280, 960));
        // Nothing to win, or nothing there.
        assert_eq!(picture((1920, 1080), (1920, 1200), false), None);
        assert_eq!(picture((1000, 700), (1920, 1080), true), None);
        assert_eq!(picture((0, 10), (100, 100), false), None);
    }
    #[test]
    fn the_pointer_stays_within_the_picture() {
        let window = Area { x: 100, y: 50, w: 640, h: 360 };
        let p = picture((640, 360), (1920, 1200), false).unwrap();
        for at in [(100, 50), (739, 409), (400, 200)] {
            let (x, y) = shown(at, window, p);
            assert!((p.x..p.x + p.w).contains(&x) && (p.y..p.y + p.h).contains(&y), "{at:?}: {x} {y}");
        }
        assert_eq!(shown((100, 50), window, p), (1, 61));
    }
    #[test]
    fn the_mouse_gets_slower_by_as_much_as_the_picture_grows() {
        assert_eq!((slower(10, 2.0, false), slower(10, 2.0, true), slower(10, 1.0, true)), (6, 5, 10));
        assert_eq!((slower(1, 4.0, true), slower(0, 2.0, false), slower(99, 1.0, false)), (1, 1, 20));
    }
}
