//! A dock transition follows one path in either direction. The coordinate is zero for
//! the open window and one at the icon. A second click resumes from the current point.
use crate::config::{Edge, MotionSpeed, WindowMotion};
use crate::geom::Projection as Frame;
use crate::{rect, Rect};
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub struct Path {
    pub window: Rect,
    pub icon: Rect,
    pub edge: Edge,
    pub effect: WindowMotion,
}

fn smooth(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Path {
    pub fn duration(self, speed: MotionSpeed) -> Duration {
        let millis = match self.effect {
            WindowMotion::System => return Duration::ZERO,
            WindowMotion::Scale => 205.0,
            WindowMotion::Sweep => 328.0,
            WindowMotion::Peel => 412.0,
            WindowMotion::Fade => 146.0,
        };
        let scale = match speed {
            MotionSpeed::Relaxed => 1.22,
            MotionSpeed::Normal => 1.0,
            MotionSpeed::Snappy => 0.78,
        };
        Duration::from_secs_f32(millis * scale / 1000.0)
    }

    /// Map an interval of the source image onto the curved outline of the window.
    /// All bands evaluate a shared edge at the same height, including on a reversal.
    pub fn section(self, t: f32, top: f32, bottom: f32) -> Frame {
        let t = t.clamp(0.0, 1.0);
        let p = smooth(t);
        let r = self.window;
        let target_scale = (self.icon.w / r.w).min(self.icon.h / r.h).min(1.0);
        let dock = self.icon.center(r.w * target_scale, r.h * target_scale);
        let mix = |a: f32, b: f32, f: f32| a + (b - a) * f;
        let flat = |q: Rect, opacity| {
            let line = |u: f32| [q.x, q.y + u * q.h, q.w];
            Frame { top: line(top), bottom: line(bottom), opacity, light: 0.0 }
        };
        if self.effect == WindowMotion::System {
            return flat(r, 0.0);
        }
        if self.effect == WindowMotion::Fade {
            let k = 1.0 - 0.045 * p;
            let drift = (dock.cy() - r.cy()).clamp(-320.0, 320.0) * 0.045 * p;
            return flat(r.center(r.w * k, r.h * k).offset(0.0, drift), 1.0 - p);
        }
        if self.effect == WindowMotion::Scale {
            let opacity = 1.0 - smooth((t - 0.78) / 0.22);
            return flat(rect(mix(r.x, dock.x, p), mix(r.y, dock.y, p), mix(r.w, dock.w, p), mix(r.h, dock.h, p)), opacity);
        }

        if self.effect == WindowMotion::Peel {
            return self.peel(t, top, bottom, dock);
        }

        // First pull in the lip nearest the dock. The middle follows in an S curve
        // and the far edge trails behind. Interpolate Y separately so wide windows
        // can lean towards an icon without their scan lines ever crossing.
        let wave = t * (1.0 - t);
        let lift = 0.76 * p * (1.0 - p) * (r.h - dock.h).min((dock.cy() - r.cy()).abs());
        let line = |v: f32| {
            let u = if self.edge == Edge::Bottom { v } else { 1.0 - v };
            let bend = smooth(u);
            let squeeze = smooth(t + wave * (1.68 * bend - 0.70));
            let w = mix(r.w, dock.w, squeeze);
            let glide = smooth(t + wave * (1.15 * bend - 0.54));
            let x = mix(r.cx(), dock.cx(), glide);
            let y = mix(r.y + r.h * v, dock.y + dock.h * v, p) + (v - 0.5) * lift;
            [x - w * 0.5, y, w]
        };
        Frame { top: line(top), bottom: line(bottom), opacity: 1.0 - smooth((t - 0.84) / 0.16), light: 0.0 }
    }

    /// Peel a sheet towards the icon. The leading edge lands while the far edge
    /// is still flat. The crease travels across the sheet, then reverses on open.
    fn peel(self, t: f32, top: f32, bottom: f32, dock: Rect) -> Frame {
        let r = self.window;
        let below = self.edge == Edge::Bottom;
        let phase = |v: f32| {
            let distance = if below { 1.0 - v } else { v };
            ((t - 0.45 * distance) / 0.55).clamp(0.0, 1.0)
        };
        // Move any portion beyond the dock as a unit. Progressively pulling
        // those rows backwards instead would turn a maximised window inside out.
        let slip = if below { (dock.bottom() - r.bottom()).min(0.0) } else { (dock.y - r.y).max(0.0) };
        let mix = |a: f32, b: f32, f: f32| a + (b - a) * f;
        let crest = |a: f32, at: f32, span: f32| smooth(1.0 - (a - at).abs() / span);
        let line = |v| {
            let a = phase(v);
            let q = smooth(a);
            // A slight forward roll precedes the shrinking neck. The centre
            // follows a little later, bowing the paper towards the icon.
            let curl = crest(a, 0.20, 0.20);
            let width = mix(r.w, dock.w, smooth(q)) + r.w.min(1300.0) * 0.046 * curl;
            let x = mix(r.cx(), dock.cx(), q * (0.70 + 0.30 * q));
            let y = mix(r.y + v * r.h, dock.y + v * dock.h - slip, q) + slip * smooth(t);
            [x - width * 0.5, y, width]
        };
        // Specular crest and soft shade are attached to the bend, not the screen.
        let a = phase((top + bottom) * 0.5);
        let light = 0.125 * crest(a, 0.18, 0.18) - 0.155 * crest(a, 0.47, 0.27);
        Frame { top: line(top), bottom: line(bottom), opacity: 1.0 - smooth((t - 0.87) / 0.13), light }
    }

    pub fn bands(self, height: f32) -> i32 {
        match self.effect {
            WindowMotion::Peel => (height as i32 / 25).clamp(12, 28),
            WindowMotion::Sweep => (height as i32 / 38).clamp(3, 14),
            _ => 1,
        }
    }

    #[cfg(test)]
    fn frame(self, t: f32) -> Frame {
        self.section(t, 0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Travel {
    pub start: f32,
    pub minimise: bool,
    pub time: Duration,
    /// Windows already removed the real window. Show only a small, soft tail.
    tail: bool,
}

impl Travel {
    pub fn new(start: f32, minimise: bool, full: Duration) -> Self {
        let distance = if minimise { 1.0 - start } else { start };
        Self { start, minimise, time: full.mul_f32(distance), tail: false }
    }

    pub fn native_tail(full: Duration, effect: WindowMotion) -> Self {
        // The far edge of a peeling sheet stays put for longer than Sweep.
        // Avoid showing the whole window again after a native minimisation.
        let (start, fraction) = if effect == WindowMotion::Peel { (0.71, 0.48) } else { (0.56, 0.62) };
        Self { start, minimise: true, time: full.mul_f32(fraction), tail: true }
    }

    pub fn section(self, path: Path, t: f32, top: f32, bottom: f32) -> Frame {
        let mut frame = path.section(self.at(t), top, bottom);
        if self.tail {
            frame.opacity *= 0.86 * smooth(t / 0.29);
        }
        frame
    }

    pub fn at(self, fraction: f32) -> f32 {
        let end = if self.minimise { 1.0 } else { 0.0 };
        self.start + (end - self.start) * fraction.clamp(0.0, 1.0)
    }

    pub fn after(self, elapsed: Duration) -> f32 {
        self.at(if self.time.is_zero() { 1.0 } else { elapsed.as_secs_f32() / self.time.as_secs_f32() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(effect: WindowMotion, edge: Edge) -> Path {
        Path { window: rect(110.0, 80.0, 840.0, 510.0), icon: rect(1490.0, if edge == Edge::Bottom { 970.0 } else { 14.0 }, 30.0, 30.0), edge, effect }
    }

    #[test]
    fn continuous_single_picture_in_both_directions() {
        for effect in [WindowMotion::Sweep, WindowMotion::Scale, WindowMotion::Fade] {
            for edge in [Edge::Top, Edge::Bottom] {
                let path = path(effect, edge);
                let f = path.frame(0.0);
                assert_eq!(f.top, [110.0, 80.0, 840.0]);
                assert_eq!(f.bottom, [110.0, 590.0, 840.0]);
                assert_eq!(f.opacity, 1.0);
                let mut last = f;
                for i in 1..=200 {
                    let f = path.frame(i as f32 / 200.0);
                    assert!(f.opacity <= last.opacity && f.opacity >= 0.0);
                    assert!(f.top[1] < f.bottom[1]);
                    assert!(f.bottom[1] - f.top[1] <= last.bottom[1] - last.top[1] + 0.001);
                    for (a, b) in [(last.top, f.top), (last.bottom, f.bottom)] {
                        assert!(b[2] <= a[2] && b[2] > 0.0);
                    }
                    last = f;
                }
                assert_eq!(last.opacity, 0.0);
                if effect != WindowMotion::Fade {
                    assert_eq!(last.top[0], path.icon.x);
                    assert_eq!(last.bottom[2], path.icon.w);
                }
            }
        }
    }

    #[test]
    fn narrowing_follows_the_dock_and_never_folds_over() {
        for edge in [Edge::Top, Edge::Bottom] {
            let mut p = path(WindowMotion::Sweep, edge);
            let f = p.frame(0.5);
            assert_eq!(f.bottom[2] < f.top[2], edge == Edge::Bottom);
            p.window = rect(-90.0, -75.0, 2700.0, 1670.0);
            for i in 0..=100 {
                let f = p.frame(i as f32 / 100.0);
                assert!(f.top[1] < f.bottom[1]);
            }
        }
    }

    #[test]
    fn curved_bands_join_and_the_lip_reaches_the_dock_first() {
        for edge in [Edge::Top, Edge::Bottom] {
            let path = path(WindowMotion::Sweep, edge);
            for step in 0..=80 {
                let t = step as f32 / 80.0;
                let mut previous = path.frame(t).top;
                for i in 0..20 {
                    let f = path.section(t, i as f32 / 20.0, (i + 1) as f32 / 20.0);
                    assert_eq!(f.top, previous);
                    assert!(f.top[1] < f.bottom[1] && f.top[2] > 0.0 && f.bottom[2] > 0.0);
                    previous = f.bottom;
                }
                assert_eq!(previous, path.frame(t).bottom);
            }
            let f = path.frame(0.5);
            let (far, near) = if edge == Edge::Bottom { (f.top, f.bottom) } else { (f.bottom, f.top) };
            assert!(near[2] < far[2] * 0.35);
            let middle = path.section(0.5, 0.0, 0.25).bottom;
            assert!((middle[2] - (f.top[2] * 0.75 + f.bottom[2] * 0.25)).abs() > 15.0);
        }
    }

    #[test]
    fn peeling_keeps_one_edge_flat_as_the_other_rolls_and_reaches_the_icon() {
        for edge in [Edge::Top, Edge::Bottom] {
            let p = path(WindowMotion::Peel, edge);
            let ends = |f: Frame| if edge == Edge::Bottom { (f.top, f.bottom) } else { (f.bottom, f.top) };
            let (far, near) = ends(p.frame(0.0));
            let (flat, lip) = ends(p.frame(0.10));
            assert_eq!(flat, far);
            assert!(lip[2] > near[2]);
            let (wide, tip) = ends(p.frame(0.56));
            assert!(wide[2] > 0.95 * p.window.w);
            assert!((tip[2] - p.icon.w).abs() < 0.001);
            assert!((tip[0] - p.icon.x).abs() < 0.001);
            assert_eq!(p.frame(0.0).opacity, 1.0);
            assert_eq!(p.frame(1.0).opacity, 0.0);
            assert!(p.frame(0.32).light > 0.1);
            assert!(p.frame(0.48).light < -0.1);
        }
    }

    #[test]
    fn peeling_bands_join_without_flipping_and_retrace_the_same_lit_crease() {
        for edge in [Edge::Top, Edge::Bottom] {
            let mut p = path(WindowMotion::Peel, edge);
            for window in [p.window, rect(-120.0, -80.0, 2300.0, 1350.0), rect(180.0, 400.0, 155.0, 62.0)] {
                p.window = window;
                let n = p.bands(window.h);
                let full = p.duration(MotionSpeed::Normal);
                let close = Travel::new(0.0, true, full);
                for i in 0..=100 {
                    let t = i as f32 / 100.0;
                    let undo = Travel::new(close.at(t), false, full);
                    let mut prev = p.frame(t).top;
                    for j in 0..n {
                        let (a, b) = (j as f32 / n as f32, (j + 1) as f32 / n as f32);
                        let f = close.section(p, t, a, b);
                        assert_eq!(f.top, prev);
                        assert!(f.bottom[1] > f.top[1]);
                        assert!(f.top[2] > 0.0 && f.bottom[2] > 0.0);
                        assert_eq!(f, undo.section(p, 0.0, a, b));
                        assert!(f.matrix(window.w, window.h / n as f32).iter().all(|x| x.is_finite()));
                        if i == 0 || i == 100 {
                            assert_eq!(f.light, 0.0);
                        }
                        prev = f.bottom;
                    }
                }
            }
        }
    }

    #[test]
    fn native_tail_never_brings_back_a_full_size_window() {
        for effect in [WindowMotion::Sweep, WindowMotion::Peel, WindowMotion::Scale] {
            let p = path(effect, Edge::Bottom);
            let trip = Travel::native_tail(p.duration(MotionSpeed::Normal), effect);
            assert_eq!(trip.section(p, 0.0, 0.0, 1.0).opacity, 0.0);
            assert!(trip.section(p, 0.35, 0.0, 1.0).opacity > 0.8);
            for i in 0..=50 {
                let f = trip.section(p, i as f32 / 50.0, 0.0, 1.0);
                assert!(f.top[2] < p.window.w * 0.70);
                assert!(f.opacity <= 0.86);
            }
            assert_eq!(trip.section(p, 1.0, 0.0, 1.0).opacity, 0.0);
        }
    }

    #[test]
    fn reversing_keeps_the_exact_pose_and_only_plays_the_remaining_distance() {
        let full = Duration::from_millis(256);
        let mut trip = Travel::new(0.0, true, full);
        let path = path(WindowMotion::Sweep, Edge::Bottom);
        for ms in [94, 32, 110, 121] {
            let current = trip.after(Duration::from_millis(ms));
            trip = Travel::new(current, !trip.minimise, full);
            assert_eq!(path.frame(current), path.frame(trip.at(0.0)));
            assert!(trip.time < full);
        }
        assert_eq!(trip.after(full), 1.0);
        assert_eq!(Travel::new(0.0, false, full).after(Duration::ZERO), 0.0);
        assert!(path.duration(MotionSpeed::Snappy) < path.duration(MotionSpeed::Normal));
        assert!(path.duration(MotionSpeed::Normal) < path.duration(MotionSpeed::Relaxed));
    }
}
