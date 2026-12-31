//! How the picture of a window gets into its icon and back, or from one size to another. The picture is cut into
//! level strips, and each strip has a list of poses, evenly spread over the time the movement takes. A pose is a trapezium with a
//! level top and bottom: that is enough for a funnel, a lean and a wobble, and strips that share an edge never come apart.
//!
//! All of it is said for icons below or above. For a bar at the side everything is `turned` first, and the strips stand upright.
use crate::config::{Edge, Maximize, Minimize};
use crate::{rect, Rect};
use std::f32::consts::{PI, TAU};

/// Poses of a strip, the first and the last included. The compositor draws straight lines between them.
pub const POSES: usize = 29;

/// A level line across the picture, where it is on the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub y: f32,
    pub left: f32,
    pub right: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub top: Line,
    pub bottom: Line,
    /// 1 is solid, 0 is gone.
    pub fade: f32,
}
/// A strip of the picture, as shares of its height.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub from: f32,
    pub to: f32,
    pub poses: Vec<Pose>,
}

impl Line {
    fn across(r: Rect, v: f32) -> Line {
        Line { y: mix(r.y, r.bottom(), v), left: r.x, right: r.right() }
    }
    fn to(self, o: Line, k: f32) -> Line {
        Line { y: mix(self.y, o.y, k), left: mix(self.left, o.left, k), right: mix(self.right, o.right, k) }
    }
}
impl Pose {
    fn to(self, o: Pose, k: f32) -> Pose {
        Pose { top: self.top.to(o.top, k), bottom: self.bottom.to(o.bottom, k), fade: mix(self.fade, o.fade, k) }
    }
    /// The matrix that puts a strip of `w` by `h` pixels, with its corner at 0, into this pose, for points written as rows:
    /// `[_11, _21, _41, _22, _42, _24, _44]`. The others are those of a matrix that changes nothing.
    pub fn matrix(&self, w: f32, h: f32) -> [f32; 7] {
        let (a, b) = (self.top, self.bottom);
        let wide = |l: Line| (l.right - l.left).max(0.5);
        // The farther edge is the narrower one, and by as much farther as it is narrower.
        let k = wide(a) / wide(b);
        [wide(a) / w, (k * b.left - a.left) / h, a.left, (k * b.y - a.y) / h, a.y, (k - 1.0) / h, 1.0]
    }
}

/// The same with across and down changed for each other.
pub fn turned(r: Rect) -> Rect {
    rect(r.y, r.x, r.h, r.w)
}
/// A place at the bar of a screen, where the bar has gone over the edge: only a line is left of it.
pub fn over(edge: Edge, r: Rect, screen: Rect) -> Rect {
    match edge {
        Edge::Bottom => rect(r.x, screen.bottom() - 1.0, r.w, 1.0),
        Edge::Top => rect(r.x, screen.y, r.w, 1.0),
        Edge::Left => rect(screen.x, r.y, 1.0, r.h),
        Edge::Right => rect(screen.right() - 1.0, r.y, 1.0, r.h),
    }
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}
/// From 0 to 1 while `t` goes from `a` to `b`.
fn during(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}
/// Sets out gently and arrives gently.
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}
/// Leaves at once and takes its time to arrive.
fn arrive(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(4)
}
/// Swings past 1 and back, and is there at the end.
fn swing(t: f32) -> f32 {
    if t >= 1.0 {
        return 1.0;
    }
    1.0 - (-6.5 * t).exp() * (1.0 - t) * (TAU * 1.35 * t).cos()
}

/// `n` strips, each edge of which follows `line` of its share of the height.
fn strips(n: usize, line: impl Fn(f32, f32) -> Line, fade: impl Fn(f32) -> f32) -> Vec<Strip> {
    let share = |i: usize| i as f32 / n as f32;
    let pose = |i: usize, t: f32| Pose { top: line(share(i), t), bottom: line(share(i + 1), t), fade: fade(t) };
    (0..n).map(|i| Strip { from: share(i), to: share(i + 1), poses: times().map(|t| pose(i, t)).collect() }).collect()
}
fn times() -> impl Iterator<Item = f32> {
    (0..POSES).map(|i| i as f32 / (POSES - 1) as f32)
}

/// The window goes into its icon. Played backwards, it comes out of it.
pub fn minimize(e: Minimize, window: Rect, icon: Rect) -> Vec<Strip> {
    let up = icon.cy() < window.cy();
    // Out of sight just before the end, when it is hardly larger than the icon.
    let end = |t: f32| 1.0 - during(t, 0.86, 1.0);
    match e {
        Minimize::Off => vec![],
        Minimize::Genie => strips(44, |v, t| funnel(window, icon, up, v, t, 0.0), end),
        Minimize::Lamp => strips(56, |v, t| funnel(window, icon, up, v, t, 1.0), end),
        Minimize::Shrink => {
            let line = |v: f32, t: f32| Line::across(window, v).to(Line::across(icon, v), smooth(t));
            strips(1, line, |t| 1.0 - during(t, 0.55, 1.0))
        }
        Minimize::Cascade => {
            const N: usize = 14;
            let mut all = strips(N, |v, _| Line::across(window, v), |_| 1.0);
            for (i, s) in all.iter_mut().enumerate() {
                // What is closest to the icon goes first.
                let turn = i as f32 / (N - 1) as f32;
                let start = 0.5 * if up { turn } else { 1.0 - turn };
                for (p, t) in s.poses.iter_mut().zip(times()) {
                    let k = during(t, start, start + 0.5).powf(1.8);
                    let to = |v: f32| Line::across(icon, v);
                    p.top = p.top.to(to(s.from), k);
                    p.bottom = p.bottom.to(to(s.to), k);
                    p.fade = 1.0 - during(k, 0.7, 1.0);
                }
            }
            all
        }
        Minimize::Fall => {
            // It tips over backwards while it goes: the edge far from the icon leaves first, and is farther away.
            let line = |v: f32, t: f32| {
                let far = if up { v } else { 1.0 - v };
                let l = Line::across(window, v).to(Line::across(icon, v), smooth(t));
                let lean = 0.62 * (PI * during(t, 0.0, 0.92)).sin() * far;
                let (c, half) = ((l.left + l.right) / 2.0, (l.right - l.left) / 2.0 * (1.0 - lean));
                let near = Line::across(window, 1.0 - far.round()).to(Line::across(icon, 1.0 - far.round()), smooth(t)).y;
                Line { y: mix(l.y, near, lean * 0.9), left: c - half, right: c + half }
            };
            strips(1, line, |t| 1.0 - during(t, 0.7, 1.0))
        }
    }
}

/// A line of the window on its way through a funnel. First the edge at the icon stretches down to it and the sides bend, then
/// the rest slides after it, along those sides.
fn funnel(window: Rect, icon: Rect, up: bool, v: f32, t: f32, sway: f32) -> Line {
    // Worked out as if the icon were below; `v` counts from the edge that is farthest from it.
    let v = if up { 1.0 - v } else { v };
    let far = if up { window.bottom() } else { window.y };
    let way = (icon.cy() - far).abs().max(1.0);
    let bend = smooth(during(t, 0.0, 0.45));
    let slide = smooth(during(t, 0.18, 1.0)).powf(1.35) * way;
    let long = mix(window.h, way.max(window.h), bend);
    // A window in full size may reach beyond its icon; that part is drawn back first.
    let y = (slide + v * long).min(mix(window.h.max(way), way, bend));
    let u = (y / way).min(1.0);
    let k = bend * smooth(u);
    // The waves run towards the icon, and there are none at either end.
    let wave = sway * bend * window.w * 0.075 * (PI * u).sin() * (TAU * (1.4 * u - 1.6 * t)).sin();
    Line { y: if up { far - y } else { far + y }, left: mix(window.x, icon.x, k) + wave, right: mix(window.right(), icon.right(), k) + wave }
}

/// The window changes from one size to another: to all of the screen, or back.
pub fn maximize(e: Maximize, from: Rect, to: Rect) -> Vec<Strip> {
    // Nothing leaves the part of the desktop that belongs to the two, or it would show on the next screen.
    let (l, r) = (from.x.min(to.x), from.right().max(to.right()));
    let (a, b) = (from.y.min(to.y), from.bottom().max(to.bottom()));
    let keep = |x: Line| Line { y: x.y.clamp(a, b), left: x.left.clamp(l, r), right: x.right.clamp(l, r) };
    let go = |v: f32, x: f32, y: f32| {
        let (p, q) = (Line::across(from, v), Line::across(to, v));
        Line { y: p.to(q, y).y, ..p.to(q, x) }
    };
    match e {
        Maximize::Off => vec![],
        Maximize::Zoom => strips(1, |v, t| go(v, arrive(t), arrive(t)), |_| 1.0),
        Maximize::Jelly => {
            // The corners lag behind the middle of each side, and everything wobbles until it fits.
            let line = |v: f32, t: f32| {
                let corner = (2.0 * v - 1.0).powi(2);
                keep(go(v, swing(during(t, 0.1 * corner, 0.9 + 0.1 * corner)), swing(during(t, 0.04, 1.0))))
            };
            strips(28, line, |_| 1.0)
        }
        Maximize::Unfold => strips(1, |v, t| go(v, arrive(during(t, 0.0, 0.62)), arrive(during(t, 0.3, 1.0))), |_| 1.0),
        Maximize::Swing => {
            // It comes up at the bottom first, as if it hung from its upper edge.
            let line = |v: f32, t: f32| {
                let l = go(v, arrive(t), arrive(t));
                let lean = 0.2 * (PI * t.sqrt()).sin() * (1.0 - v);
                let half = (l.right - l.left) / 2.0;
                Line { y: mix(l.y, go(1.0, arrive(t), arrive(t)).y, lean * 0.5), left: l.left + half * lean, right: l.right - half * lean }
            };
            strips(1, line, |_| 1.0)
        }
    }
}

/// The other way round.
pub fn backwards(mut all: Vec<Strip>) -> Vec<Strip> {
    all.iter_mut().for_each(|s| s.poses.reverse());
    all
}
/// Only what comes after this share of the time, for a movement that takes over from another halfway.
pub fn after(mut all: Vec<Strip>, share: f32) -> Vec<Strip> {
    let share = share.clamp(0.0, 1.0);
    if share > 0.0 {
        for s in &mut all {
            s.poses = times().map(|t| at(&s.poses, mix(share, 1.0, t))).collect();
        }
    }
    all
}
/// The pose at a share of the time.
pub fn at(poses: &[Pose], t: f32) -> Pose {
    let x = t.clamp(0.0, 1.0) * (poses.len() - 1) as f32;
    let i = (x as usize).min(poses.len() - 2);
    poses[i].to(poses[i + 1], x - i as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect = rect(300.0, 120.0, 1000.0, 640.0);
    const FULL: Rect = rect(0.0, 0.0, 1920.0, 1020.0);
    /// Below the window, above it, and inside of what a window in full size covers.
    const ICONS: [Rect; 3] = [rect(900.0, 1036.0, 26.0, 26.0), rect(200.0, 14.0, 26.0, 26.0), rect(950.0, 990.0, 26.0, 26.0)];

    fn near(a: Line, b: Line) -> bool {
        (a.y - b.y).abs() < 0.01 && (a.left - b.left).abs() < 0.01 && (a.right - b.right).abs() < 0.01
    }
    fn every() -> Vec<(String, Rect, Vec<Strip>)> {
        let mut v = vec![];
        for window in [WINDOW, FULL] {
            for e in Minimize::ALL {
                v.extend(ICONS.iter().map(|i| (format!("{e:?} to {i:?}"), window, minimize(*e, window, *i))));
            }
        }
        for e in Maximize::ALL {
            v.push((format!("{e:?} up"), WINDOW, maximize(*e, WINDOW, FULL)));
            v.push((format!("{e:?} down"), FULL, maximize(*e, FULL, WINDOW)));
        }
        v
    }

    #[test]
    fn it_starts_as_the_window() {
        for (name, window, all) in every() {
            for s in &all {
                let p = s.poses[0];
                assert!(near(p.top, Line::across(window, s.from)) && near(p.bottom, Line::across(window, s.to)), "{name}: {p:?}");
                assert_eq!(p.fade, 1.0, "{name}");
            }
        }
    }
    #[test]
    fn it_ends_where_it_should() {
        for icon in ICONS {
            for e in Minimize::ALL {
                for s in minimize(*e, WINDOW, icon) {
                    let p = s.poses.last().unwrap();
                    assert_eq!(p.fade, 0.0, "{e:?}");
                    for l in [p.top, p.bottom] {
                        assert!(l.y >= icon.y - 0.01 && l.y <= icon.bottom() + 0.01 && l.left >= icon.x - 0.1 && l.right <= icon.right() + 0.1, "{e:?}: {l:?}");
                    }
                }
            }
        }
        for (from, to) in [(WINDOW, FULL), (FULL, WINDOW)] {
            for e in Maximize::ALL {
                for s in maximize(*e, from, to) {
                    let p = s.poses.last().unwrap();
                    assert!(near(p.top, Line::across(to, s.from)) && near(p.bottom, Line::across(to, s.to)) && p.fade == 1.0, "{e:?}: {p:?}");
                }
            }
        }
    }
    #[test]
    fn strips_hang_together_and_cover_the_picture() {
        for (name, _, all) in every().into_iter().filter(|x| !x.2.is_empty()) {
            assert_eq!((all[0].from, all.last().unwrap().to), (0.0, 1.0), "{name}");
            for two in all.windows(2) {
                assert_eq!(two[0].to, two[1].from, "{name}");
                // These come apart on purpose.
                if !name.starts_with("Cascade") {
                    assert!(two[0].poses.iter().zip(&two[1].poses).all(|(a, b)| near(a.bottom, b.top)), "{name}");
                }
            }
        }
    }
    #[test]
    fn nothing_is_ever_turned_inside_out() {
        for (name, _, all) in every() {
            for s in &all {
                assert_eq!(s.poses.len(), POSES);
                for p in &s.poses {
                    assert!(p.bottom.y >= p.top.y - 0.01, "{name}: {p:?}");
                    assert!(p.top.right > p.top.left && p.bottom.right > p.bottom.left, "{name}: {p:?}");
                    assert!((0.0..=1.0).contains(&p.fade), "{name}");
                }
            }
        }
    }
    #[test]
    fn a_change_of_size_stays_on_its_screen() {
        for (name, _, all) in every().into_iter().filter(|x| x.0.ends_with("up") || x.0.ends_with("down")) {
            for l in all.iter().flat_map(|s| &s.poses).flat_map(|p| [p.top, p.bottom]) {
                assert!(l.left >= -0.01 && l.right <= FULL.w + 0.01 && l.y >= -0.01 && l.y <= FULL.h + 0.01, "{name}: {l:?}");
            }
        }
    }
    #[test]
    fn the_matrix_puts_all_four_corners_in_place() {
        let (w, h) = (1014.0, 23.0);
        for (name, _, all) in every() {
            for p in all.iter().flat_map(|s| &s.poses) {
                let [m11, m21, m41, m22, m42, m24, m44] = p.matrix(w, h);
                for (x, y, l) in [(0.0, 0.0, p.top), (w, 0.0, p.top), (0.0, h, p.bottom), (w, h, p.bottom)] {
                    let q = y * m24 + m44;
                    assert!(q > 0.0, "{name}: behind the eye");
                    let got = ((x * m11 + y * m21 + m41) / q, (y * m22 + m42) / q);
                    let want = (if x == 0.0 { l.left } else { l.right }, l.y);
                    assert!((got.0 - want.0).abs() < 0.2 && (got.1 - want.1).abs() < 0.2, "{name}: {got:?} for {want:?}");
                }
            }
        }
    }
    #[test]
    fn a_bar_that_is_away_leaves_a_line_at_its_edge() {
        let (screen, icon) = (rect(1920.0, 100.0, 1920.0, 1080.0), rect(2000.0, 500.0, 26.0, 26.0));
        assert_eq!(over(Edge::Bottom, icon, screen), rect(2000.0, 1179.0, 26.0, 1.0));
        assert_eq!(over(Edge::Top, icon, screen), rect(2000.0, 100.0, 26.0, 1.0));
        assert_eq!(over(Edge::Left, icon, screen), rect(1920.0, 500.0, 1.0, 26.0));
        assert_eq!(over(Edge::Right, icon, screen), rect(3839.0, 500.0, 1.0, 26.0));
        assert_eq!(turned(turned(icon)), icon);
    }
    #[test]
    fn turning_back_halfway_does_not_jump() {
        let away = minimize(Minimize::Genie, WINDOW, ICONS[0]);
        let back = after(backwards(away.clone()), 1.0 - 0.3);
        for (a, b) in away.iter().zip(&back) {
            let (p, q) = (at(&a.poses, 0.3), b.poses[0]);
            assert!((p.top.y - q.top.y).abs() < 0.1 && (p.top.left - q.top.left).abs() < 0.1 && (p.bottom.right - q.bottom.right).abs() < 0.1);
            assert!(near(b.poses[POSES - 1].top, a.poses[0].top));
        }
        assert_eq!(after(away.clone(), 0.0), away);
    }
}
