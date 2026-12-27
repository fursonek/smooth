//! A dock transition follows one path in either direction. The coordinate is zero for
//! the open window and one at the icon. A second click resumes from the current point.
use crate::config::{CloseMotion, Edge, MotionSpeed, MotionStyle, WindowMotion};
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

fn timing(ms: u64, speed: MotionSpeed) -> Duration {
    Duration::from_millis(ms).mul_f32(match speed {
        MotionSpeed::Relaxed => 1.22,
        MotionSpeed::Normal => 1.0,
        MotionSpeed::Snappy => 0.78,
    })
}

/// The window keeps its aspect ratio. Cap displacement on wide displays,
/// and approach maximised edges from the inside even in springy mode.
#[derive(Clone, Copy, Debug)]
pub struct Arrival {
    pub bounds: Rect,
    pub time: Duration,
    edge: Edge,
    spring: bool,
    maximized: bool,
}

impl Arrival {
    pub fn new(bounds: Rect, maximized: bool, edge: Edge, speed: MotionSpeed, style: MotionStyle) -> Self {
        let spring = style == MotionStyle::Springy && !maximized;
        Self { bounds, time: timing(if spring { 318 } else { 254 }, speed), edge, spring, maximized }
    }

    /// Window bounds, corner radius and opacity. Reserve the last fifth
    /// for the shadow and live desktop to come back at exact pixel alignment.
    pub fn sample(self, t: f32, scale: f32) -> (Rect, f32, f32) {
        let r = self.bounds;
        let radius = if self.maximized { 0.0 } else { 8.0 * scale };
        let u = (t / 0.8).clamp(0.0, 1.0);
        if u >= 1.0 {
            return (r, radius, 1.0);
        }
        let rest = (1.0 - u).powi(2) * (1.0 - u * if self.spring { 2.35 } else { 1.0 });
        let amount = if self.maximized { 0.027_f32 } else { 0.061 };
        let k = 1.0 - rest * amount.min(72.0 * scale / r.w.max(r.h).max(1.0));
        let direction = if self.edge == Edge::Bottom { 1.0 } else { -1.0 };
        let lift = if self.maximized { 0.0 } else { direction * rest * (r.h * 0.042).min(16.0 * scale) };
        (r.center(r.w * k, r.h * k).offset(0.0, lift), radius + 4.0 * scale * rest.max(0.0), 0.84 + 0.16 * smooth(t / 0.34))
    }
}

impl Path {
    pub fn duration(self, speed: MotionSpeed) -> Duration {
        let millis = match self.effect {
            WindowMotion::System => return Duration::ZERO,
            WindowMotion::Scale => 205,
            WindowMotion::Sweep => 328,
            WindowMotion::Peel => 412,
            WindowMotion::Fade => 146,
        };
        timing(millis, speed)
    }

    /// Map an interval of the source image onto the curved outline of the window.
    /// All bands evaluate a shared edge at the same height, including on a reversal.
    pub fn section(self, t: f32, top: f32, bottom: f32) -> Frame {
        let t = t.clamp(0.0, 1.0);
        let p = smooth(t);
        let r = self.window;
        let target_scale = (self.icon.w / r.w).min(self.icon.h / r.h).min(1.0);
        let dock = self.icon.center((r.w * target_scale).min(self.icon.w), (r.h * target_scale).min(self.icon.h));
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

        // Keep the original S curve. Only the part nearest the dock is
        // drawn ahead of it, so the shoulders stay wide as the lip narrows.
        let below = self.edge == Edge::Bottom;
        let wave = t * (1.0 - t);
        let lift = 0.82 * p * (1.0 - p) * (r.h - dock.h).min((dock.cy() - r.cy()).abs());
        let height = mix(r.h, dock.h, p) + lift;
        let (near, tip, dir) = if below { (r.bottom(), dock.bottom(), 1.0) } else { (r.y, dock.y, -1.0) };
        // Let the lip reach the dock without stretching through the bar.
        // A window already over the dock simply slides back to its icon.
        let gap = (tip - near) * dir;
        let arrival = mix(p, 1.0, smooth((t - 0.38) / 0.43));
        let reach = if gap > 0.0 { (gap * arrival + lift * 0.5).min(gap) } else { gap * p };
        let nose = near + dir * reach;
        let pull = smooth(t / 0.56);
        let neck = (0.86 * self.icon.h / height.max(1.0)).min(0.32) * pull;
        let line = |v: f32| {
            if t <= 0.0 {
                return [r.x, r.y + v * r.h, r.w];
            }
            if t >= 1.0 {
                return [dock.x, dock.y + v * dock.h, dock.w];
            }
            let u = if below { v } else { 1.0 - v };
            let bend = smooth(u);
            let squeeze = smooth(t + wave * (1.68 * bend - 0.70));
            let glide = smooth(t + wave * (1.15 * bend - 0.54));
            // Ease into a short, centred throat. Lead the two sides together
            // so a long diagonal doesn't leave a thin tip beside the icon.
            let draw = smooth((u - 0.50) / (0.50 - neck));
            let w = dock.w + (r.w - dock.w) * (1.0 - mix(squeeze, pull, draw));
            let x = dock.cx() + (r.cx() - dock.cx()) * (1.0 - mix(glide, pull, draw));
            let y = nose - dir * (1.0 - u) * height;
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
            WindowMotion::Sweep => (height as i32 / 38).clamp(10, 18),
            _ => 1,
        }
    }

    #[cfg(test)]
    fn frame(self, t: f32) -> Frame {
        self.section(t, 0.0, 1.0)
    }
}

/// All coordinates are local to the display. Wave reveals the desktop with a
/// moving clip. Only the CRT effect resizes the last frame of the window.
#[derive(Clone, Copy, Debug)]
pub struct Dismiss {
    pub bounds: Rect,
    pub effect: CloseMotion,
    pub time: Duration,
}

impl Dismiss {
    pub fn new(bounds: Rect, effect: CloseMotion, speed: MotionSpeed) -> Self {
        let ms = match effect {
            CloseMotion::Wave => 382,
            CloseMotion::Electronic => 366,
            CloseMotion::System => 0,
        };
        Self { bounds, effect, time: timing(ms, speed) }
    }

    /// Picture, picture opacity, centre line of the bloom, light intensity.
    pub fn sample(self, t: f32) -> (Rect, f32, Rect, f32) {
        let r = self.bounds;
        let t = t.clamp(0.0, 1.0);
        match self.effect {
            CloseMotion::Electronic => {
                // Let the sides draw in while the image compresses. The beam
                // inherits that width and starts contracting before the last
                // scan lines fade, with no pause at the crossover.
                let crush = smooth((t / 0.54).powf(1.08));
                let width = r.w * (1.0 - 0.038 * smooth(t / 0.58));
                let picture = r.center(width, 1.0 + (r.h - 1.0) * (1.0 - crush));
                let contract = smooth((t - 0.53) / 0.39);
                let line = r.center(3.0 + (width - 3.0) * (1.0 - contract), 0.0);
                let charge = smooth((t - 0.29) / 0.24);
                (picture, 1.0 - smooth((t - 0.415) / 0.135), line, charge * (1.0 - 0.24 * smooth((t - 0.57) / 0.25)) * smooth((1.0 - t) / 0.145))
            }
            CloseMotion::Wave => {
                let p = (t / 0.92).min(1.0);
                let height = r.h * (1.0 - p * p * (1.24 - 0.24 * p));
                let line = rect(r.x, r.y + height, r.w, 0.0);
                (rect(r.x, r.y, r.w, height), 1.0 - smooth((t - 0.79) / 0.13), line, smooth(t / 0.135) * smooth((1.0 - t) / 0.16))
            }
            CloseMotion::System => (r, 0.0, r, 0.0),
        }
    }
}

/// The window and its edge light run on one normalised clock. The native
/// path is also available when a separate scene cannot be composed.
#[derive(Clone, Copy, Debug)]
pub struct Zoom {
    from: Rect,
    to: Rect,
    pub expanding: bool,
    springy: bool,
    pub time: Duration,
}

impl Zoom {
    pub fn new(from: Rect, to: Rect, expanding: bool, speed: MotionSpeed, springy: bool) -> Option<Self> {
        let (small, large) = if expanding { (from, to) } else { (to, from) };
        // A normal window can hang a little off the work area. Ignore tiny
        // size changes and iconic coordinates, not ordinary overhangs.
        let visible_w = small.right().min(large.right()) - small.x.max(large.x);
        let visible_h = small.bottom().min(large.bottom()) - small.y.max(large.y);
        if visible_w < 160.0 || visible_h < 96.0 || visible_w < small.w * 0.7 || visible_h < small.h * 0.7 || (large.w - small.w).max(large.h - small.h) < 48.0 {
            return None;
        }
        let ms = match speed {
            MotionSpeed::Snappy => 480,
            MotionSpeed::Normal => 600,
            MotionSpeed::Relaxed => 735,
        };
        Some(Self { from, to, expanding, springy, time: Duration::from_millis(ms) })
    }

    pub fn work(self) -> Rect {
        if self.expanding {
            self.to
        } else {
            self.from
        }
    }

    /// A little anticipation, then spread across the desk before meeting
    /// the top and bottom. Reverse the order on return and settle softly.
    /// The body and the moving light share these exact four edges.
    pub fn unfold(self, fraction: f32, scale: f32) -> (Rect, f32) {
        let t = fraction.clamp(0.0, 1.0);
        let (a, b) = (self.from, self.to);
        if t >= 0.76 {
            return (b, if self.expanding { 0.0 } else { 8.0 * scale });
        }
        let u = ((t - 0.09) / 0.57).clamp(0.0, 1.0);
        let ease = |x: f32| {
            let z = x.clamp(0.0, 1.0);
            1.0 - (1.0 - z * z).powi(4)
        };
        let progress = ease(u);
        // Cap the difference in absolute pixels for very wide monitors.
        let stretch = (0.15 * progress * (1.0 - progress) * 4.0).min(155.0 * scale / (a.w - b.w).abs().max((a.h - b.h).abs()).max(1.0));
        let lead = if self.expanding { stretch } else { -stretch };
        let mix = |x: f32, y: f32, p: f32| x + (y - x) * p;
        let x = (progress + lead).clamp(0.0, 1.0);
        let y = (progress - lead).clamp(0.0, 1.0);
        let r = rect(mix(a.x, b.x, x), mix(a.y, b.y, y), mix(a.w, b.w, x), mix(a.h, b.h, y));
        let pulse = |at: f32, span: f32| smooth(1.0 - (t - at).abs() / span);
        let flex = if self.expanding { -0.036 * pulse(0.145, 0.095) } else { -0.044 * pulse(0.555, 0.105) + 0.011 * pulse(0.674, 0.085) };
        let flex = flex.clamp(-32.0 * scale / r.w.max(r.h), 32.0 * scale / r.w.max(r.h));
        let r = r.center(r.w * (1.0 + flex), r.h * (1.0 + flex));
        let rounded = if self.expanding { 1.0 - smooth((t - 0.36) / 0.27) } else { smooth((t - 0.08) / 0.24) };
        let radius = scale * (8.0 * rounded + 16.0 * pulse(0.30, 0.215));
        (r, radius)
    }

    pub fn light(self, fraction: f32, scale: f32, custom: bool) -> (Rect, f32, f32) {
        if !custom {
            return self.rim(fraction, scale);
        }
        let (r, radius) = self.unfold(fraction, scale);
        let open = if self.expanding { smooth((fraction - 0.32) / 0.24) } else { 1.0 - smooth(fraction / 0.24) };
        let edge = 1.25 * scale * open;
        let light = smooth((fraction - 0.078) / 0.18) * smooth((1.0 - fraction) / 0.34);
        (r.inset(edge, edge), radius, light)
    }

    /// Start quietly during the native resize. The two bright crests keep
    /// moving after the edges settle. Speed only changes that second phase.
    /// Returns the stroke's centre line, corner radius and light intensity.
    pub fn rim(self, fraction: f32, scale: f32) -> (Rect, f32, f32) {
        let t = fraction.clamp(0.0, 1.0);
        let ms = t * self.time.as_millis() as f32;
        let u = ((ms - 92.0) / 232.0).clamp(0.0, 1.0);
        let p = 1.0 - (1.0 - u).powi(4);
        let mix = |a: f32, b: f32| a + (b - a) * p;
        let (a, b) = (self.from, self.to);
        let r = rect(mix(a.x, b.x), mix(a.y, b.y), mix(a.w, b.w), mix(a.h, b.h));
        let open = if self.expanding { p } else { 1.0 - p };
        let inset = 1.25 * scale * open;
        let radius = scale * (8.0 - 6.0 * open);
        let energy = smooth((ms - 108.0) / 149.0) * smooth((1.0 - t) / 0.40);
        let intensity = if self.springy { 1.0 } else { 0.72 };
        (r.inset(inset, inset), radius, energy * intensity)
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
        let (start, fraction) = if effect == WindowMotion::Peel {
            (0.71, 0.48)
        } else if effect == WindowMotion::Sweep {
            (0.59, 0.60)
        } else {
            (0.56, 0.62)
        };
        Self { start, minimise: true, time: full.mul_f32(fraction), tail: true }
    }

    pub fn section(self, path: Path, t: f32, top: f32, bottom: f32) -> Frame {
        let mut frame = path.section(self.at(t), top, bottom);
        if self.tail {
            frame.opacity *= 0.86 * smooth(t / 0.29);
        }
        frame
    }

    /// Height of the bright point in source space, and rim strength. The
    /// enclosing picture already supplies the overall fade (including tails).
    pub fn rim(self, edge: Edge, t: f32) -> (f32, f32) {
        let p = self.at(t);
        let row = 1.42 * p - 0.2;
        (if edge == Edge::Bottom { row } else { 1.0 - row }, smooth(p / 0.12) * smooth((1.0 - p) / 0.15))
    }

    /// Trigger just before the dock light peaks, in path coordinates so a
    /// reversal or a partial native tail doesn't play a second, late impact.
    pub fn impact(self, effect: WindowMotion) -> Option<Duration> {
        if !self.minimise || matches!(effect, WindowMotion::System | WindowMotion::Fade) || self.time.is_zero() {
            return None;
        }
        let hit = if effect == WindowMotion::Scale { 0.9 } else { 0.82 };
        (self.start < hit).then(|| self.time.mul_f32((hit - self.start) / (1.0 - self.start)))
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

    #[test]
    fn light_follows_the_same_row_on_the_return_trip() {
        let full = Duration::from_millis(328);
        let down = Travel::new(0.0, true, full);
        for t in [0.0, 0.03, 0.33, 0.5, 0.77, 0.96, 1.0] {
            let (row, gain) = down.rim(Edge::Bottom, t);
            assert_eq!(down.rim(Edge::Top, t), (1.0 - row, gain));
            let back = Travel::new(down.at(t), false, full);
            assert_eq!(back.rim(Edge::Bottom, 0.0), (row, gain));
            assert_eq!(back.rim(Edge::Bottom, 1.0).1, 0.0);
        }
        assert_eq!(down.rim(Edge::Bottom, 1.0).1, 0.0);
    }

    #[test]
    fn only_inbound_trips_that_cross_the_landing_trigger_a_ripple() {
        let full = Duration::from_millis(328);
        for effect in [WindowMotion::Sweep, WindowMotion::Peel, WindowMotion::Scale] {
            for trip in [Travel::new(0.0, true, full), Travel::new(0.42, true, full), Travel::native_tail(full, effect)] {
                let when = trip.impact(effect).unwrap();
                assert!(when > Duration::ZERO && when < trip.time);
                assert!((trip.after(when) - if effect == WindowMotion::Scale { 0.90 } else { 0.82 }).abs() < 0.0001);
            }
            assert!(Travel::new(0.97, true, full).impact(effect).is_none());
            assert!(Travel::new(1.0, false, full).impact(effect).is_none());
        }
        assert!(Travel::new(0.0, true, full).impact(WindowMotion::Fade).is_none());
        assert!(Travel::new(0.0, true, full).impact(WindowMotion::System).is_none());
    }

    #[test]
    fn zoom_settles_on_the_actual_window_and_extinguishes() {
        let normal = rect(131.0, 203.0, 920.0, 673.0);
        let work = rect(0.0, 52.0, 2560.0, 1305.0);
        for (a, b, expanding) in [(normal, work, true), (work, normal, false)] {
            for speed in [MotionSpeed::Snappy, MotionSpeed::Normal, MotionSpeed::Relaxed] {
                let z = Zoom::new(a, b, expanding, speed, true).unwrap();
                for dpi in [1.0, 1.25, 2.0] {
                    let (end, radius, light) = z.rim(1.0, dpi);
                    assert_eq!(light, 0.0);
                    assert_eq!(end, if expanding { work.inset(1.25 * dpi, 1.25 * dpi) } else { normal });
                    assert_eq!(radius, if expanding { 2.0 * dpi } else { 8.0 * dpi });
                    assert_eq!(z.rim(0.0, dpi).2, 0.0);
                    assert!(z.rim(0.55, dpi).2 > 0.95);
                    let mut last = z.rim(0.0, dpi).0;
                    for i in 1..=200 {
                        let (r, _, opacity) = z.rim(i as f32 / 200.0, dpi);
                        assert!((0.0..=1.0).contains(&opacity));
                        assert!(if expanding { r.w >= last.w } else { r.w <= last.w });
                        assert!(r.x >= work.x && r.y >= work.y && r.right() <= work.right() && r.bottom() <= work.bottom());
                        last = r;
                    }
                }
            }
        }
    }

    #[test]
    fn zoom_speed_changes_light_tail_without_desynchronising_the_landing() {
        let work = rect(0.0, 0.0, 1920.0, 1030.0);
        let normal = rect(-100.0, 110.0, 760.0, 430.0);
        for speed in [MotionSpeed::Snappy, MotionSpeed::Normal, MotionSpeed::Relaxed] {
            let z = Zoom::new(work, normal, false, speed, false).unwrap();
            let (r, _, light) = z.rim(0.33 / z.time.as_secs_f32(), 1.25);
            assert_eq!(r, normal);
            assert!(light > 0.5);
        }
    }

    #[test]
    fn unfold_changes_the_two_axes_in_opposite_order() {
        let normal = rect(420.0, 147.0, 1060.0, 760.0);
        let work = rect(0.0, 48.0, 1920.0, 1032.0);
        for (a, b, expanding) in [(normal, work, true), (work, normal, false)] {
            let z = Zoom::new(a, b, expanding, MotionSpeed::Normal, true).unwrap();
            assert_eq!(z.work(), work);
            assert_eq!(z.unfold(0.0, 1.25).0, a);
            let middle = z.unfold(0.31, 1.25).0;
            let width = (middle.w - a.w) / (b.w - a.w);
            let height = (middle.h - a.h) / (b.h - a.h);
            assert!(if expanding { width > height + 0.15 } else { height > width + 0.15 });
            if !expanding {
                assert!(z.unfold(0.555, 1.25).0.w < normal.w);
                assert!(z.unfold(0.674, 1.25).0.w > normal.w);
            }
        }
    }

    #[test]
    fn unfolding_and_light_share_edges_and_land_before_release() {
        for work in [rect(0.0, 0.0, 2560.0, 1367.0), rect(0.0, 90.0, 3840.0, 2070.0)] {
            for normal in [rect(140.0, 219.0, 664.0, 412.0), work.inset(45.0, 16.0)] {
                for (a, b, expanding) in [(normal, work, true), (work, normal, false)] {
                    let z = Zoom::new(a, b, expanding, MotionSpeed::Normal, true).unwrap();
                    for scale in [1.0, 1.25, 2.0] {
                        for i in 0..=240 {
                            let t = i as f32 / 240.0;
                            let (r, c) = z.unfold(t, scale);
                            let (rim, radius, light) = z.light(t, scale, true);
                            assert!((0.0..=1.0).contains(&light));
                            assert_eq!(radius, c);
                            assert!(r.w > 2.0 * c && r.h > 2.0 * c);
                            assert!((rim.x - r.x).abs() <= 1.25 * scale + 0.001 && (rim.bottom() - r.bottom()).abs() <= 1.25 * scale + 0.001);
                            if t >= 0.76 {
                                assert_eq!(r, b);
                            }
                            assert_eq!(z.light(t, scale, false), z.rim(t, scale));
                        }
                        assert_eq!(z.light(1.0, scale, true).2, 0.0);
                    }
                }
            }
        }
    }

    #[test]
    fn zoom_skips_cross_screen_windows_and_layout_changes() {
        let work = rect(0.0, 0.0, 1920.0, 1030.0);
        for r in [work.inset(5.0, 5.0), rect(-500.0, 110.0, 760.0, 430.0), rect(-32000.0, -32000.0, 160.0, 100.0)] {
            assert!(Zoom::new(r, work, true, MotionSpeed::Normal, true).is_none());
            assert!(Zoom::new(work, r, false, MotionSpeed::Normal, true).is_none());
        }
    }

    fn path(effect: WindowMotion, edge: Edge) -> Path {
        Path { window: rect(110.0, 80.0, 840.0, 510.0), icon: rect(1490.0, if edge == Edge::Bottom { 970.0 } else { 14.0 }, 30.0, 30.0), edge, effect }
    }

    #[test]
    fn new_windows_lift_from_the_bar_and_land_pixel_aligned() {
        for bounds in [rect(170.0, 160.0, 680.0, 420.0), rect(0.0, 0.0, 3840.0, 2080.0)] {
            for maximized in [false, true] {
                for style in [MotionStyle::Calm, MotionStyle::Springy] {
                    let above = Arrival::new(bounds, maximized, Edge::Top, MotionSpeed::Normal, style);
                    let below = Arrival::new(bounds, maximized, Edge::Bottom, MotionSpeed::Normal, style);
                    let mut last = 0.0;
                    for step in 0..=100 {
                        let t = step as f32 / 100.0;
                        let (r, radius, alpha) = below.sample(t, 1.25);
                        let (a, _, _) = above.sample(t, 1.25);
                        assert!((r.w / bounds.w - r.h / bounds.h).abs() < 0.0001);
                        assert!((a.cy() + r.cy() - 2.0 * bounds.cy()).abs() < 0.001);
                        assert!(alpha >= last && alpha <= 1.0 && radius >= 0.0);
                        assert!(r.w <= bounds.w * 1.006);
                        if maximized || style == MotionStyle::Calm {
                            assert!(r.w <= bounds.w);
                        }
                        if t >= 0.8 {
                            assert_eq!((r, alpha), (bounds, 1.0));
                        }
                        last = alpha;
                    }
                    if !maximized {
                        assert!(below.sample(0.0, 1.25).0.cy() > bounds.cy());
                    }
                }
            }
        }
    }

    #[test]
    fn close_effects_keep_their_own_geometry_and_expire() {
        let r = rect(40.0, 10.0, 1024.0, 768.0);
        let wave = Dismiss::new(r, CloseMotion::Wave, MotionSpeed::Normal);
        let tv = Dismiss::new(r, CloseMotion::Electronic, MotionSpeed::Normal);
        let mut last = r.h;
        let mut speed = 0.0;
        for i in 1..=92 {
            let t = i as f32 / 100.0;
            let (visible, _, beam, _) = wave.sample(t);
            assert_eq!((visible.x, visible.y, visible.w, visible.bottom()), (r.x, r.y, r.w, beam.y));
            assert!(last - visible.h > speed);
            speed = last - visible.h;
            last = visible.h;
            let (crt, _, line, _) = tv.sample(t);
            assert_eq!(line.y, r.cy());
            assert!((crt.cy() - r.cy()).abs() < 0.001);
        }
        assert_eq!(last, 0.0);
        assert!(tv.sample(0.55).2.w > 0.95 * r.w && tv.sample(0.55).1 == 0.0);
        assert!(tv.sample(0.92).2.w <= 3.01 && tv.sample(0.92).3 > 0.0);
        for effect in [tv, wave] {
            assert_eq!(effect.sample(0.0).0, r);
            assert_eq!((effect.sample(1.0).1, effect.sample(1.0).3), (0.0, 0.0));
        }
    }

    #[test]
    fn sweep_lip_aligns_with_the_icon_before_the_shoulders() {
        for edge in [Edge::Top, Edge::Bottom] {
            let mut p = path(WindowMotion::Sweep, edge);
            for x in [4.0, 515.0, 1490.0, 2450.0] {
                p.icon.x = x;
                for i in 56..=100 {
                    let f = p.frame(i as f32 / 100.0);
                    let [left, y, w] = if edge == Edge::Bottom { f.bottom } else { f.top };
                    assert!((left + w * 0.5 - p.icon.cx()).abs() < 0.01);
                    if edge == Edge::Bottom {
                        assert!(y <= p.icon.bottom());
                    } else {
                        assert!(y >= p.icon.y);
                    }
                    if i == 100 {
                        assert!(y >= p.icon.y && y <= p.icon.bottom());
                    }
                    assert!(w <= p.icon.w + 0.01);
                }
            }
        }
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
    fn sweep_preserves_the_original_shoulders_and_pulls_in_the_near_edge() {
        for edge in [Edge::Bottom, Edge::Top] {
            let p = path(WindowMotion::Sweep, edge);
            assert_eq!(p.duration(MotionSpeed::Normal).as_millis(), 328);
            for step in 1..100 {
                let t = step as f32 / 100.0;
                let wave = t * (1.0 - t);
                for u in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let v = if edge == Edge::Bottom { u } else { 1.0 - u };
                    let frame = p.section(t, v, v);
                    let [x, _, w] = frame.top;
                    let original = p.window.w + (p.icon.w - p.window.w) * smooth(t + wave * (1.68 * smooth(u) - 0.70));
                    if u <= 0.5 {
                        let center = p.window.cx() + (p.icon.cx() - p.window.cx()) * smooth(t + wave * (1.15 * smooth(u) - 0.54));
                        assert!((x + w * 0.5 - center).abs() < 0.001 && (w - original).abs() < 0.001);
                    } else if (0.32..=0.52).contains(&t) {
                        assert!(w < original);
                    }
                    assert_eq!(frame.light, 0.0);
                }
            }
        }
    }

    #[test]
    fn sweep_neck_stays_over_the_icon_on_long_diagonals() {
        for edge in [Edge::Bottom, Edge::Top] {
            let mut p = path(WindowMotion::Sweep, edge);
            p.window = rect(177.0, 160.0, 666.0, 413.0);
            for x in [4.0, 2099.0] {
                p.icon = rect(x, if edge == Edge::Bottom { 1384.0 } else { 24.0 }, 32.0, 32.0);
                for tick in 56..=90 {
                    let t = tick as f32 / 100.0;
                    let f = p.frame(t);
                    let inset = (0.8 * p.icon.h / (f.bottom[1] - f.top[1])).min(0.3);
                    let v = if edge == Edge::Bottom { 1.0 - inset } else { inset };
                    let [left, _, w] = p.section(t, v, v).top;
                    assert!((left + 0.5 * w - p.icon.cx()).abs() < 0.01 && w <= p.icon.w + 0.01);
                }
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
