//! What live glass has to look at, and how often. Only the part of the screen behind the glass is of interest,
//! only what is different there has to be drawn again, and a picture that stands still is looked at less often.
use crate::Rect;
use std::time::Duration;

/// Left, top, width and height in pixels.
pub type Area = (i32, i32, i32, i32);

/// Areas grow in steps of this, so that glass on the move does not ask for a new one with every frame.
const STEP: f32 = 8.0;

/// One area around all of these, with some room for what the edges bend into view. It never leaves the screen.
pub fn around(glass: impl IntoIterator<Item = Rect>, room: f32, screen: (i32, i32)) -> Option<Area> {
    let mut all: Option<[f32; 4]> = None;
    for r in glass.into_iter().filter(|r| r.w >= 1.0 && r.h >= 1.0) {
        let b = [r.x, r.y, r.right(), r.bottom()];
        all = Some(all.map_or(b, |a| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]));
    }
    let [l, t, r, b] = all?;
    let down = |v: f32, most: i32| (((v - room) / STEP).floor() * STEP).clamp(0.0, most as f32) as i32;
    let up = |v: f32, most: i32| (((v + room) / STEP).ceil() * STEP).clamp(0.0, most as f32) as i32;
    let (x, y) = (down(l, screen.0), down(t, screen.1));
    let (w, h) = (up(r, screen.0) - x, up(b, screen.1) - y);
    (w > 0 && h > 0).then_some((x, y, w, h))
}

/// The same for something that follows the pointer: always as large, with room on all sides, and in the same place
/// for a good while. Another place or size takes a moment to be seen.
pub fn roaming(r: Rect, screen: (i32, i32)) -> Area {
    const SIZE: (i32, i32) = (704, 512);
    const LEAP: f32 = 128.0;
    let (w, h) = (SIZE.0.min(screen.0), SIZE.1.min(screen.1));
    let at = |mid: f32, size: i32, most: i32| (((mid - size as f32 / 2.0) / LEAP).round() * LEAP).clamp(0.0, (most - size) as f32) as i32;
    (at(r.cx(), w, screen.0), at(r.cy(), h, screen.1), w, h)
}

/// The smallest area in which two pictures of the same size differ. Four bytes a pixel, `w` pixels a row.
pub fn changed(old: &[u8], new: &[u8], w: usize) -> Option<Area> {
    let row = w * 4;
    if row == 0 || old.len() != new.len() {
        return None;
    }
    let (mut top, mut bottom, mut left, mut right) = (None, 0, w, 0);
    for (y, (a, b)) in old.chunks_exact(row).zip(new.chunks_exact(row)).enumerate() {
        if a == b {
            continue;
        }
        top.get_or_insert(y);
        bottom = y + 1;
        // Only look for what would make the area wider.
        if a[..left * 4] != b[..left * 4] {
            left = (0..left).find(|x| a[x * 4..x * 4 + 4] != b[x * 4..x * 4 + 4]).unwrap_or(left);
        }
        if a[right * 4..] != b[right * 4..] {
            right = (right..w).rev().find(|x| a[x * 4..x * 4 + 4] != b[x * 4..x * 4 + 4]).map_or(right, |x| x + 1);
        }
    }
    top.map(|t| (left as i32, t as i32, (right - left) as i32, (bottom - t) as i32))
}

/// Those rows and columns of a picture `w` pixels wide.
pub fn cut(from: &[u8], w: usize, (x, y, aw, ah): Area) -> Vec<u8> {
    let (x, y, aw, ah) = (x as usize, y as usize, aw as usize, ah as usize);
    let mut out = Vec::with_capacity(aw * ah * 4);
    for r in y..y + ah {
        out.extend_from_slice(&from[(r * w + x) * 4..(r * w + x + aw) * 4]);
    }
    out
}

/// Is all of `b` in `a`?
pub fn holds(a: Area, b: Area) -> bool {
    a.0 <= b.0 && a.1 <= b.1 && a.0 + a.2 >= b.0 + b.2 && a.1 + a.3 >= b.1 + b.3
}
pub fn touch(a: Area, b: Area) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// How long to wait before the next look.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    still: u32,
    busy: u32,
    moving: Duration,
    resting: Duration,
}
impl Pace {
    /// So many looks without a change, and the picture counts as standing still.
    const PATIENCE: u32 = 30;
    /// So many changes, never more than `GAP` looks apart, and something is really on the move. A blinking cursor is not.
    const BUSY: u32 = 3;
    const GAP: u32 = 8;
    pub fn new(moving: Duration, resting: Duration) -> Pace {
        Pace { still: 0, busy: 0, moving, resting }
    }
    /// Something is about to change, so look as often as if it had.
    pub fn wake(&mut self) {
        self.still = 0;
    }
    /// Nothing to wait for means: look again at the next frame of the monitor.
    pub fn next(&mut self, changed: bool) -> Duration {
        self.still = if changed { 0 } else { self.still.saturating_add(1) };
        if changed {
            self.busy = self.busy.saturating_add(1);
        } else if self.still >= Self::GAP {
            self.busy = 0;
        }
        if self.busy >= Self::BUSY {
            Duration::ZERO
        } else if self.still < Self::PATIENCE {
            self.moving
        } else {
            self.resting
        }
    }
}

/// Whether changes come faster than one magnifier can follow with ease. A spinner, a counter, or a film with
/// 30 pictures a second are not that fast; a window that is dragged is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rush {
    /// When the last changes were, the oldest at `at`.
    times: [Option<Duration>; Rush::MANY],
    at: usize,
}
impl Rush {
    const MANY: usize = 8;
    const WITHIN: Duration = Duration::from_millis(200);
    pub fn changed(&mut self, now: Duration) {
        self.times[self.at] = Some(now);
        self.at = (self.at + 1) % Self::MANY;
    }
    pub fn fast(&self, now: Duration) -> bool {
        self.times[self.at].is_some_and(|t| now.saturating_sub(t) <= Self::WITHIN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect;

    #[test]
    fn only_fast_things_are_a_rush() {
        let ever = |fps: u32| {
            let mut r = Rush::default();
            (0..fps * 5).any(|n| {
                let now = Duration::from_secs(1) * n / fps;
                r.changed(now);
                r.fast(now)
            })
        };
        assert!(!ever(2) && !ever(10) && !ever(24) && !ever(30));
        assert!(ever(47) && ever(60) && ever(144));
        let mut r = Rush::default();
        (0..60).for_each(|n| r.changed(Duration::from_millis(16) * n));
        assert!(r.fast(Duration::from_millis(960)));
        assert!(!r.fast(Duration::from_millis(1300)), "it is over when nothing changes any more");
    }

    #[test]
    fn an_area_holds_all_glass_and_stays_on_the_screen() {
        let s = (1920, 1080);
        let a = around([rect(100.0, 1030.0, 200.0, 40.0), rect(1500.0, 1030.0, 300.0, 40.0)], 40.0, s).unwrap();
        assert!(a.0 <= 60 && a.1 <= 990 && a.0 + a.2 >= 1840 && a.1 + a.3 == 1080, "{a:?}");
        assert!(a.3 < 200, "a bar does not need the whole screen: {a:?}");
        assert_eq!(around([], 40.0, s), None);
        assert_eq!(around([rect(5.0, 5.0, 0.0, 0.0)], 40.0, s), None);
        assert_eq!(around([rect(-50.0, -50.0, 4000.0, 4000.0)], 40.0, s), Some((0, 0, 1920, 1080)));
        assert_eq!(around([rect(3000.0, 10.0, 50.0, 50.0)], 40.0, s), None, "beside the screen");
    }

    #[test]
    fn what_follows_the_pointer_has_room() {
        let s = (1920, 1080);
        let mut places = std::collections::HashSet::new();
        for x in 0..1800 {
            let r = rect(x as f32, x as f32 * 0.55, 110.0, 30.0);
            let a = roaming(r, s);
            assert_eq!((a.2, a.3), (704, 512));
            assert!(holds(a, (x, (x as f32 * 0.55) as i32, 110, 30)) && holds((0, 0, 1920, 1080), a), "{r:?} {a:?}");
            places.insert(a);
        }
        assert!(places.len() < 20, "{}", places.len());
        assert_eq!(roaming(rect(10.0, 10.0, 50.0, 20.0), (640, 480)), (0, 0, 640, 480));
    }

    #[test]
    fn small_moves_keep_the_area() {
        let a = |x| around([rect(x, 500.0, 300.0, 300.0)], 40.0, (1920, 1080));
        assert_eq!(a(501.0), a(503.0));
    }

    #[test]
    fn finds_what_changed_and_nothing_else() {
        let (w, h) = (10, 8);
        let old = vec![7u8; w * h * 4];
        assert_eq!(changed(&old, &old, w), None);
        let mut new = old.clone();
        for (x, y) in [(3, 2), (7, 5), (4, 4)] {
            new[(y * w + x) * 4 + 1] = 9;
        }
        let a = changed(&old, &new, w).unwrap();
        assert_eq!(a, (3, 2, 5, 4));
        let piece = cut(&new, w, a);
        let mut made = old.clone();
        for r in 0..a.3 as usize {
            let at = ((a.1 as usize + r) * w + a.0 as usize) * 4;
            let n = a.2 as usize * 4;
            made[at..at + n].copy_from_slice(&piece[r * n..(r + 1) * n]);
        }
        assert_eq!(made, new);
        for corner in [0, w - 1, (h - 1) * w, h * w - 1] {
            let mut new = old.clone();
            new[corner * 4] = 0;
            assert_eq!(changed(&old, &new, w), Some(((corner % w) as i32, (corner / w) as i32, 1, 1)));
        }
    }

    #[test]
    fn an_area_holds_itself_and_what_is_smaller() {
        assert!(holds((10, 10, 50, 50), (10, 10, 50, 50)) && holds((10, 10, 50, 50), (20, 20, 40, 40)));
        assert!(!holds((10, 10, 50, 50), (20, 20, 41, 40)) && !holds((10, 10, 50, 50), (9, 20, 5, 5)));
    }

    #[test]
    fn areas_that_only_share_an_edge_do_not_touch() {
        assert!(touch((0, 0, 10, 10), (9, 9, 5, 5)));
        assert!(!touch((0, 0, 10, 10), (10, 0, 5, 5)));
    }

    #[test]
    fn rests_when_nothing_happens_and_wakes_at_once() {
        let (fast, slow) = (Duration::from_millis(16), Duration::from_millis(100));
        let mut p = Pace::new(fast, slow);
        assert_eq!(p.next(true), fast);
        for _ in 0..Pace::PATIENCE - 1 {
            assert_eq!(p.next(false), fast);
        }
        assert_eq!(p.next(false), slow);
        assert_eq!(p.next(true), fast);
    }

    #[test]
    fn follows_the_monitor_only_while_something_is_on_the_move() {
        let (fast, slow) = (Duration::from_millis(16), Duration::from_millis(40));
        let mut p = Pace::new(fast, slow);
        assert!((0..40).map(|_| p.next(false)).last() == Some(slow));
        p.wake();
        assert_eq!(p.next(false), fast, "told that something comes");
        let mut p = Pace::new(fast, slow);
        assert_eq!([p.next(true), p.next(true), p.next(true)], [fast, fast, Duration::ZERO]);
        assert_eq!(p.next(false), Duration::ZERO, "a frame without news is no reason to stop");
        for _ in 0..Pace::GAP {
            p.next(false);
        }
        assert_eq!(p.next(false), fast);
        for _ in 0..10 {
            assert_eq!(p.next(true), fast, "a cursor that blinks");
            for _ in 0..Pace::GAP {
                p.next(false);
            }
        }
    }
}
