//! How a window travels to its app cell on the bar, and back out of it.
//!
//! Only numbers live here: where the moving picture is at a given moment of the flight. The shell paints
//! and moves the real visual, and re-reads the target every tick, so a bar that is rearranged in the
//! middle of a flight leads it to the icon's new place instead of the old one.
use crate::{rect, Rect};

/// The whole flight, in milliseconds at the normal speed.
pub const FLIGHT_MS: f32 = 220.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// Into the app's icon on the bar: the picture shrinks and fades as it arrives.
    ToIcon,
    /// Out of the icon to the window's place: the picture grows and fades in at the start.
    FromIcon,
}

/// Where the flight begins and where it goes, in pixels of the desktop. `to` is re-read every tick:
/// the caller hands in the icon as it stands at that moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub from: Rect,
    pub to: Rect,
    pub dir: Dir,
}

impl Flight {
    /// The picture at progress `t`, 0 at the start and 1 at the end: its rectangle and its opacity.
    /// The centre travels on a straight line between the two centres; the size follows the same
    /// progress, so nothing passes through the middle of the screen unless that is where it ends.
    pub fn at(&self, t: f32) -> (Rect, f32) {
        let t = t.clamp(0.0, 1.0);
        // Leaving speeds up into the icon; coming back starts fast and settles. Both feel shorter
        // than a symmetric curve of the same length because the motion is quick where it is seen.
        let p = match self.dir {
            Dir::ToIcon => t * t,
            Dir::FromIcon => 1.0 - (1.0 - t).powi(3),
        };
        let (a, b) = (self.from, self.to);
        // A slight arc towards the top of the screen, never more than a small fraction of the way.
        let (dx, dy) = (b.cx() - a.cx(), b.cy() - a.cy());
        let len = dx.hypot(dy).max(1.0);
        let bow = (len * 0.03).min(24.0) * (1.0 - (2.0 * t - 1.0).powi(2));
        let (mut nx, mut ny) = (-dy / len, dx / len);
        if ny > 0.0 || ny == 0.0 && nx > 0.0 {
            nx = -nx;
            ny = -ny;
        }
        let cx = a.cx() + dx * p + nx * bow;
        let cy = a.cy() + dy * p + ny * bow;
        let w = a.w + (b.w - a.w) * p;
        let h = a.h + (b.h - a.h) * p;
        let opacity = match self.dir {
            // Fades only on the last short stretch, when it is already small.
            Dir::ToIcon => {
                let fade = 0.86;
                if t < fade {
                    1.0
                } else {
                    1.0 - (t - fade) / (1.0 - fade)
                }
            }
            // Solid from the first frame: no ghostly fade-in.
            Dir::FromIcon => 1.0,
        };
        (rect(cx - w / 2.0, cy - h / 2.0, w.max(1.0), h.max(1.0)), opacity.clamp(0.0, 1.0))
    }

    /// Where the target sits now, in the same units as `from`: the icon's centre must not be replaced
    /// by the middle of the screen when the icon is gone. The caller checks that an icon exists.
    pub fn retarget(&mut self, to: Rect) {
        self.to = to;
    }

    /// Preserve the displayed centre when a cell changes position. The correction decays
    /// with the remaining distance, leaving the endpoint and the original deadline intact.
    pub fn redirect(&mut self, to: Rect, t: f32) {
        let before = self.at(t).0;
        self.retarget(to);
        let remaining = 1.0 - t * t;
        if self.dir == Dir::ToIcon && remaining > 0.05 {
            let after = self.at(t).0;
            self.from = self.from.offset((before.cx() - after.cx()) / remaining, (before.cy() - after.cy()) / remaining);
        }
    }

    pub fn done(&self, elapsed_ms: f32) -> bool {
        elapsed_ms >= FLIGHT_MS
    }

    /// How far along, 0..1, after `elapsed_ms`.
    pub fn progress(elapsed_ms: f32) -> f32 {
        if FLIGHT_MS <= 0.0 {
            1.0
        } else {
            (elapsed_ms / FLIGHT_MS).clamp(0.0, 1.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon() -> Rect {
        rect(900.0, 1020.0, 26.0, 26.0)
    }
    fn window() -> Rect {
        rect(300.0, 120.0, 800.0, 520.0)
    }

    #[test]
    fn a_flight_starts_at_the_window_and_ends_in_the_icon() {
        let f = Flight { from: window(), to: icon(), dir: Dir::ToIcon };
        let (start, a0) = f.at(0.0);
        assert_eq!((start.center_point(), a0), (window().center_point(), 1.0));
        let (end, a1) = f.at(1.0);
        assert!((end.cx() - icon().cx()).abs() < 0.001 && (end.cy() - icon().cy()).abs() < 0.001, "{end:?}");
        assert!((end.w - icon().w).abs() < 0.001 && (end.h - icon().h).abs() < 0.001);
        assert!(a1 < 1e-6, "gone by the time it is in the icon: {a1}");
        assert!(f.done(FLIGHT_MS));
        assert!(!f.done(FLIGHT_MS - 1.0));
    }

    #[test]
    fn a_restore_grows_out_of_the_icon_into_the_windows_place() {
        let f = Flight { from: icon(), to: window(), dir: Dir::FromIcon };
        let (start, a0) = f.at(0.0);
        assert!((start.cx() - icon().cx()).abs() < 0.001 && a0 == 1.0, "{start:?} {a0}");
        let (end, a1) = f.at(1.0);
        assert_eq!((end.center_point(), a1), (window().center_point(), 1.0));
        // It only grows on the way out, and never turns transparent on the way.
        let mut last = 0.0;
        for k in 0..=20 {
            let (r, o) = f.at(k as f32 / 20.0);
            assert!(r.w >= last - 0.001, "it only grows on the way out: {k}: {}", r.w);
            last = r.w;
            assert_eq!(o, 1.0);
        }
    }

    /// It never flies through the centre of the screen as an anchor: on the way the picture is always
    /// between the window and the icon, and inside their bounding box (plus the small arc).
    #[test]
    fn the_way_stays_between_the_window_and_the_icon() {
        let (a, b) = (window(), icon());
        let f = Flight { from: a, to: b, dir: Dir::ToIcon };
        let (x0, x1) = (a.x.min(b.x) - 60.0, a.right().max(b.right()) + 60.0);
        let (y0, y1) = (a.y.min(b.y), a.bottom().max(b.bottom()) + 60.0);
        // A window over the middle is fine; what matters is that it gets smaller the whole way.
        let mut last = f32::INFINITY;
        for k in 0..=20 {
            let (r, o) = f.at(k as f32 / 20.0);
            assert!(r.x >= x0 && r.x <= x1 && r.y >= y0 && r.y <= y1, "{k}: {r:?}");
            assert!(r.w <= last + 0.001, "it only shrinks on the way in: {k}: {}", r.w);
            last = r.w;
            assert!((0.0..=1.0).contains(&o));
        }
    }

    #[test]
    fn a_new_icon_moves_the_target_without_a_jump_at_the_far_end() {
        let mut f = Flight { from: window(), to: icon(), dir: Dir::ToIcon };
        let moved = rect(1200.0, 1020.0, 26.0, 26.0);
        f.retarget(moved);
        let (end, _) = f.at(1.0);
        assert_eq!((end.cx(), end.cy()), (moved.cx(), moved.cy()), "it goes to where the icon is now");
    }

    #[test]
    fn moving_cell_preserves_position_and_deadline() {
        let mut f = Flight { from: window(), to: icon(), dir: Dir::ToIcon };
        let before = f.at(0.7).0;
        let target = icon().offset(90.0, 0.0);
        f.redirect(target, 0.7);
        let after = f.at(0.7).0;
        assert!((before.cx() - after.cx()).hypot(before.cy() - after.cy()) < 4.0);
        assert!((f.at(1.0).0.cx() - target.cx()).abs() < 0.01);
    }

    #[test]
    fn the_progress_runs_once_and_stays_in_range() {
        assert_eq!(Flight::progress(-50.0), 0.0);
        assert_eq!(Flight::progress(0.0), 0.0);
        assert_eq!(Flight::progress(FLIGHT_MS), 1.0);
        assert_eq!(Flight::progress(FLIGHT_MS * 3.0), 1.0);
    }
}
