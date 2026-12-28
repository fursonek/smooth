//! Springs that can be interrupted at any moment without a jump, and the motion
//! tokens the shell is built from. No OS code.

mod drawn;
pub use drawn::AWAY;
use drawn::*;
pub use drawn::{Curve, Ease};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A mass-1 spring. `omega` is the undamped angular frequency in rad/s, `zeta` the damping ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub const fn new(omega: f32, zeta: f32) -> Self {
        Self { omega, zeta }
    }

    /// What Windows calls the period of a spring animation. Despite the name it is not the time of
    /// one oscillation but the inverse of the angular frequency (measured, not documented).
    pub fn period(&self) -> Duration {
        Duration::from_secs_f32(1.0 / self.omega)
    }

    /// Position and velocity `t` seconds after starting at `x0` with velocity `v0`.
    pub fn sample(&self, x0: f32, v0: f32, target: f32, t: f32) -> (f32, f32) {
        let (w, z, d) = (self.omega, self.zeta, x0 - target);
        if t <= 0.0 {
            return (x0, v0);
        }
        if (z - 1.0).abs() < 1e-3 {
            let c = v0 + w * d;
            let e = (-w * t).exp();
            return (target + (d + c * t) * e, (c - w * (d + c * t)) * e);
        }
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * t).exp();
            let b = (v0 + z * w * d) / wd;
            let (s, c) = (wd * t).sin_cos();
            let x = e * (d * c + b * s);
            let v = -z * w * x + e * wd * (b * c - d * s);
            return (target + x, v);
        }
        let q = w * (z * z - 1.0).sqrt();
        let (r1, r2) = (-z * w + q, -z * w - q);
        let c2 = (v0 - r1 * d) / (r2 - r1);
        let c1 = d - c2;
        let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
        (target + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    }

    /// Time until the envelope is within `eps` of the travelled distance.
    pub fn settle(&self, eps: f32) -> f32 {
        let decay = if self.zeta <= 1.0 { self.zeta * self.omega } else { self.omega * (self.zeta - (self.zeta * self.zeta - 1.0).sqrt()) };
        -eps.ln() / decay
    }

    pub fn overshoot(&self) -> f32 {
        if self.zeta >= 1.0 {
            0.0
        } else {
            (-self.zeta * std::f32::consts::PI / (1.0 - self.zeta * self.zeta).sqrt()).exp()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Springy,
    Calm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Speed {
    Relaxed,
    #[default]
    Normal,
    Snappy,
}

/// How a number gets to its target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Path {
    /// At once.
    #[default]
    Jump,
    Spring(Spring),
    /// The way it was drawn, `pace` times as fast. What goes past the end is `swing` of what was drawn.
    Drawn {
        curve: &'static Curve,
        pace: f32,
        swing: f32,
    },
}
impl From<Option<Spring>> for Path {
    fn from(s: Option<Spring>) -> Self {
        s.map_or(Path::Jump, Path::Spring)
    }
}
impl From<Path> for Pair {
    fn from(p: Path) -> Self {
        Pair { across: p, down: p, heave: None }
    }
}
impl Path {
    /// How long it takes from beginning to end.
    pub fn time(&self) -> Duration {
        match *self {
            Path::Jump => Duration::ZERO,
            Path::Spring(s) => Duration::from_secs_f32(s.settle(0.0005)),
            Path::Drawn { curve, pace, .. } => Duration::from_secs_f32(curve.time() / pace),
        }
    }
    /// The part of the way that is done, every `STEP`, for somebody who is in a hurry by `haste`.
    fn steps(&self, haste: f32) -> Vec<f32> {
        match *self {
            Path::Jump => vec![1.0],
            Path::Spring(s) => {
                let s = Spring::new(s.omega * haste, s.zeta);
                (0..=(s.settle(0.0005) / STEP).ceil() as usize).map(|i| s.sample(0.0, 0.0, 1.0, i as f32 * STEP).0).collect()
            }
            Path::Drawn { curve, pace, swing } => {
                let pace = pace * haste;
                let mut v: Vec<f32> = (0..=(curve.time() / pace / STEP).ceil() as usize).map(|i| curve.at(i as f32 * STEP * pace)).collect();
                if swing < 1.0 {
                    let near = v.iter().position(|x| *x >= 0.6).unwrap_or(0);
                    let there = v.iter().position(|x| *x >= 1.0).unwrap_or(0).max(near + 1);
                    for (i, x) in v.iter_mut().enumerate().skip(near) {
                        // Little by little, or the speed would jump where it crosses the end.
                        let k = ((i - near) as f32 / (there - near) as f32).min(1.0);
                        *x = 1.0 + (*x - 1.0) * (1.0 + (swing - 1.0) * k * k * (3.0 - 2.0 * k));
                    }
                }
                v
            }
        }
    }
}

/// The whole shape comes away from its edge and back, by `by` of the way its height goes for every 1 of the curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heave {
    pub curve: &'static Curve,
    pub pace: f32,
    pub by: f32,
}

/// How a shape gets to its target: one path for what happens across, one for what happens up and down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pair {
    pub across: Path,
    pub down: Path,
    pub heave: Option<Heave>,
}
impl From<Option<Spring>> for Pair {
    fn from(s: Option<Spring>) -> Self {
        Path::from(s).into()
    }
}

/// Between two steps of a movement, in seconds.
pub const STEP: f32 = 1.0 / 240.0;
/// What moves fast needs this long to stop before it turns round.
const BRAKE: f32 = 0.08;
/// As fast as this, in pixels a second. What is slower stops sooner.
const FAST: f32 = 1000.0;

/// How long a movement that takes the place of another needs to get going, if it was drawn without that.
const SOFT: f32 = 0.06;

/// What becomes of the speed that something has when it gets a new target: it runs out softly, and the new
/// movement begins from rest meanwhile. So the drawn curves stay what they are, and nothing is yanked round.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Turning {
    /// How long the speed takes to run out.
    pub brake: f32,
    /// When the new movement sets out.
    pub wait: f32,
    /// How much quicker it is, because it only goes back a part of the way.
    pub haste: f32,
}

/// A number on its way: every step of it, exactly as the compositor plays it.
#[derive(Clone, Debug)]
pub struct Moving {
    steps: Rc<[f32]>,
    target: f32,
    start: Instant,
}

impl Moving {
    pub fn new(value: f32) -> Self {
        Self { steps: Rc::new([value]), target: value, start: Instant::now() }
    }
    pub fn target(&self) -> f32 {
        self.target
    }
    fn step(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.start).as_secs_f32() / STEP
    }
    /// Place and speed.
    pub fn at(&self, now: Instant) -> (f32, f32) {
        let (f, v) = (self.step(now), &self.steps);
        let i = f as usize;
        if i + 1 >= v.len() {
            return (self.target, 0.0);
        }
        (v[i] + (v[i + 1] - v[i]) * (f - i as f32), (v[i + 1] - v[i]) / STEP)
    }
    pub fn value(&self, now: Instant) -> f32 {
        self.at(now).0
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.step(now) as usize + 1 >= self.steps.len()
    }
    /// How long until it is within `eps` of its target and stays there.
    pub fn left(&self, now: Instant, eps: f32) -> Duration {
        let last = self.steps.iter().rposition(|x| (x - self.target).abs() > eps).map_or(0.0, |i| (i + 1) as f32);
        Duration::from_secs_f32((last - self.step(now)).max(0.0) * STEP)
    }
    /// The same movement, `by` further on.
    pub fn shifted(&self, by: f32) -> Self {
        Self { steps: self.steps.iter().map(|x| x + by).collect(), target: self.target + by, ..*self }
    }
    /// How it turns from what it does now to a new target. `most`: how far it may still run on past its old one.
    pub fn turning(&self, now: Instant, target: f32, most: f32) -> Turning {
        let ((x, v), way) = (self.at(now), target - self.value(now));
        if self.settled(now) || v == 0.0 {
            return Turning { haste: 1.0, ..Default::default() };
        }
        let back = v * way < 0.0;
        // It runs on by a third of what it would go in that time.
        let room = if back { ((self.target - x) * v.signum()).max(0.0) + most } else { way.abs() };
        let brake = (BRAKE * (0.4 + 0.6 * (v.abs() / FAST).min(1.0))).min(3.0 * room / v.abs());
        let haste = if back { ((target - self.target).abs() / way.abs().max(1.0)).powf(0.225).clamp(1.0, 1.4) } else { 1.0 };
        Turning { brake, wait: if back { brake / 2.0 } else { 0.0 }, haste }
    }
    /// Head for `target`, keeping place and speed. `aside`: what the place goes through on top of that.
    pub fn go(&mut self, now: Instant, target: f32, path: Path, turn: Turning, aside: Option<(Heave, f32)>) {
        let (x, v) = self.at(now);
        let gone = |t: f32| v * turn.brake / 3.0 * (1.0 - (1.0 - t / turn.brake.max(1e-6)).clamp(0.0, 1.0).powi(3));
        let from = x + v * turn.brake / 3.0;
        let mut way = path.steps(turn.haste);
        if path == Path::Jump || (from == target && v == 0.0) {
            way = vec![1.0];
        }
        // A drawn one may set out at full speed. That is a jolt for what has moved until now.
        if turn.brake > 0.0 && way.len() > 1 && way[1] > 0.004 {
            let soft = SOFT / STEP;
            let at = |i: f32| if i < soft { i * i / (2.0 * soft) } else { i - soft / 2.0 };
            way = (0..way.len() + (soft / 2.0) as usize + 1)
                .map(|i| {
                    let f = at(i as f32);
                    let (k, last) = (f as usize, way.len() - 1);
                    way[k.min(last)] + (way[(k + 1).min(last)] - way[k.min(last)]) * f.fract()
                })
                .collect();
        }
        let wait = (turn.wait / STEP).round() as usize;
        let aside = aside.filter(|_| path != Path::Jump);
        let long = aside.map_or(0, |(h, _)| (h.curve.time() / (h.pace * turn.haste) / STEP).ceil() as usize + 1);
        let n = wait + way.len().max(long).max((turn.brake / STEP).ceil() as usize + 1);
        let steps: Vec<f32> = (0..if way.len() == 1 && long == 0 { 1 } else { n })
            .map(|i| {
                let done = if way.len() == 1 { 1.0 } else { i.checked_sub(wait).map_or(0.0, |i| way[i.min(way.len() - 1)]) };
                let off = aside.map_or(0.0, |(h, by)| i.checked_sub(wait).map_or(0.0, |i| h.curve.at(i as f32 * STEP * h.pace * turn.haste) * h.by * by));
                from + (target - from) * done + off + if way.len() == 1 { 0.0 } else { x + gone(i as f32 * STEP) - from }
            })
            .collect();
        *self = Self { steps: steps.into(), target, start: now };
    }
    /// The points of it that a line has to go through to be nowhere further off than `eps`, from now on:
    /// seconds and value.
    pub fn points(&self, eps: f32) -> Vec<(f32, f32)> {
        let v = &self.steps;
        let (mut out, mut i) = (vec![(0.0, v[0])], 0);
        while i + 1 < v.len() {
            let fits = |j: usize| (i + 1..j).all(|k| (v[i] + (v[j] - v[i]) * (k - i) as f32 / (j - i) as f32 - v[k]).abs() <= eps);
            let mut j = i + 1;
            while j + 1 < v.len() && j - i < 40 && fits(j + 1) {
                j += 1;
            }
            out.push((j as f32 * STEP, v[j]));
            i = j;
        }
        out
    }
}

/// The shorter way is a little quicker, but a longer one never slower than drawn: that feels heavy.
fn pace(drawn: f32, way: f32) -> f32 {
    (drawn / way.abs().max(1.0)).powf(0.225).clamp(1.0, 1.18)
}

/// Every duration and spring in the shell comes from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Motion {
    pub style: Style,
    pub speed: Speed,
    /// Windows' "Animation effects" is off: everything arrives at once.
    pub reduced: bool,
}

impl Motion {
    fn k(&self) -> f32 {
        match self.speed {
            Speed::Relaxed => 0.72,
            Speed::Normal => 1.0,
            Speed::Snappy => 1.4,
        }
    }
    fn spring(&self, omega: f32, zeta: f32) -> Option<Spring> {
        if self.reduced {
            return None;
        }
        let zeta = if self.style == Style::Calm { 1.0 } else { zeta };
        Some(Spring::new(omega * self.k(), zeta))
    }
    fn time(&self, ms: f32) -> Duration {
        if self.reduced {
            Duration::ZERO
        } else {
            Duration::from_secs_f32(ms / 1000.0 / self.k())
        }
    }
    /// The pill growing into a panel, an island opening.
    pub fn panel(&self) -> Option<Spring> {
        self.spring(15.0, 0.78)
    }
    /// An island opening. Each side goes its way as it was drawn, in units of the interface: all take about
    /// the same time, and none swings far past its end, so a large panel does not wobble.
    pub fn open(&self, across: f32, down: f32) -> Pair {
        let (w, h) = if self.style == Style::Calm { (&PLAIN_OPEN_ACROSS, &PLAIN_OPEN_DOWN) } else { (&OPEN_ACROSS, &OPEN_DOWN) };
        Pair { across: self.drawn(w, across, 14.5), down: self.drawn(h, down, 14.5), heave: self.heave(&OPEN_PLACE, h, down) }
    }
    /// An island closing: the way each side has to go, and how large it is in the end. It drops below its
    /// size and comes back, but never by so much that a flat island would vanish.
    pub fn close(&self, across: (f32, f32), down: (f32, f32)) -> Pair {
        let (w, h) = if self.style == Style::Calm { (&PLAIN_CLOSE_ACROSS, &PLAIN_CLOSE_DOWN) } else { (&CLOSE_ACROSS, &CLOSE_DOWN) };
        let side = |c, (way, end): (f32, f32)| self.drawn(c, way, (0.235 * end).min(17.0));
        Pair { across: side(w, across), down: side(h, down), heave: self.heave(&CLOSE_PLACE, h, down.0) }
    }
    /// `most` is how far it may go past its end.
    fn drawn(&self, curve: &'static Curve, way: f32, most: f32) -> Path {
        let pace = pace(curve.way(), way);
        if self.reduced {
            return Path::Jump;
        }
        let past = (0..60).map(|i| curve.at(i as f32 / 60.0)).fold(0.0, f32::max) - 1.0;
        Path::Drawn { curve, pace: pace * self.k(), swing: (most / (past * way.abs()).max(0.01)).min(1.0) }
    }
    /// An island moves by the same part of its own height, 46, as the drawn one, however large its panel is.
    fn heave(&self, curve: &'static Curve, with: &Curve, way: f32) -> Option<Heave> {
        (!self.reduced && self.style != Style::Calm).then(|| Heave { curve, pace: pace(with.way(), way) * self.k(), by: 46.0 / way.abs().max(1.0) })
    }
    /// Shrinking back never overshoots: a bounce on the way out reads as a glitch.
    pub fn retreat(&self) -> Option<Spring> {
        self.spring(19.0, 1.0)
    }
    /// Selection rings, dragged things finding their place, icon magnification.
    pub fn follow(&self) -> Option<Spring> {
        self.spring(22.0, 0.82)
    }
    /// What is in an island makes way for what is in its panel, and comes back.
    pub fn slide(&self) -> Option<Spring> {
        self.spring(22.0, 0.85)
    }
    /// One panel, or one page of it, takes the place of the one beside it. All that moves then moves like this.
    pub fn switch(&self) -> Path {
        self.plain(&SWITCH)
    }
    pub fn content_in(&self) -> Duration {
        self.time(150.0)
    }
    pub fn content_out(&self) -> Duration {
        self.time(80.0)
    }
    pub fn popover(&self) -> Duration {
        self.time(140.0)
    }
    /// An island coming over the edge of the screen.
    pub fn reveal(&self) -> Path {
        self.plain(&REVEAL)
    }
    /// Going back over it.
    pub fn hide(&self) -> Path {
        self.plain(&HIDE)
    }
    /// Exactly as it was drawn, however far it goes.
    fn plain(&self, curve: &'static Curve) -> Path {
        if self.reduced {
            return Path::Jump;
        }
        Path::Drawn { curve, pace: self.k(), swing: 1.0 }
    }
    /// When the wave that starts at the pointer gets `far` away from it.
    pub fn wave(&self, far: f32) -> Duration {
        self.time((far / 8.0).clamp(0.0, 120.0))
    }
    /// Something small that was let go, or has just appeared.
    pub fn bounce(&self) -> Option<Spring> {
        self.spring(25.0, 0.42)
    }
    /// What hangs on the pointer swings back.
    pub fn swing(&self) -> Option<Spring> {
        self.spring(13.0, 0.5)
    }
    /// One hop of an icon, from the ground to the ground.
    pub fn hop(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(520.0)
        }
    }
    /// Light spreading from a click.
    pub fn bloom(&self) -> Duration {
        self.time(420.0)
    }
    /// A picture on its way across the screen; not at all for those who like it calm.
    pub fn flight(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(560.0)
        }
    }
    /// Hover and press feedback drawn by the app itself.
    pub fn feedback(&self) -> Option<Spring> {
        self.spring(32.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrives_and_overshoots_as_configured() {
        let s = Spring::new(15.0, 0.7);
        let peak = (0..2000).map(|i| s.sample(0.0, 0.0, 1.0, i as f32 / 1000.0).0).fold(0.0, f32::max);
        assert!((peak - 1.0 - s.overshoot()).abs() < 1e-3);
        assert!((s.sample(0.0, 0.0, 1.0, 3.0).0 - 1.0).abs() < 1e-4);
    }

    /// Send it off the way the shell does.
    fn send(a: &mut Moving, now: Instant, to: f32, on: Option<Spring>) {
        let turn = a.turning(now, to, 12.0);
        a.go(now, to, on.into(), turn, None);
    }
    #[test]
    fn it_is_there_when_it_says_so() {
        let t0 = Instant::now();
        for z in [0.5, 0.78, 1.0, 1.6] {
            let mut a = Moving::new(0.0);
            assert_eq!(a.left(t0, 1.0), Duration::ZERO);
            send(&mut a, t0, 300.0, Some(Spring::new(21.0, z)));
            let there = a.left(t0, 1.0);
            assert!((a.value(t0 + there - Duration::from_millis(5)) - 300.0).abs() > 1.0, "{z}: not sooner");
            for ms in (0..1000).step_by(5) {
                assert!((a.value(t0 + there + Duration::from_millis(ms)) - 300.0).abs() <= 1.01, "{z}: and it stays");
            }
        }
    }
    #[test]
    fn velocity_is_the_derivative() {
        for z in [0.5, 0.8, 1.0, 1.6] {
            let s = Spring::new(12.0, z);
            let h = 1e-3;
            for t in [0.05f32, 0.2, 0.5] {
                let d = (s.sample(3.0, -4.0, 8.0, t + h).0 - s.sample(3.0, -4.0, 8.0, t - h).0) / (2.0 * h);
                assert!((d - s.sample(3.0, -4.0, 8.0, t).1).abs() < 0.05, "zeta {z} t {t}");
            }
        }
    }

    #[test]
    fn interrupting_does_not_jump() {
        let t0 = Instant::now();
        let mut a = Moving::new(0.0);
        send(&mut a, t0, 100.0, Some(Spring::new(15.0, 0.75)));
        let mid = t0 + Duration::from_millis(90);
        let (x, v) = a.at(mid);
        send(&mut a, mid, 20.0, Some(Spring::new(19.0, 1.0)));
        let (x2, v2) = a.at(mid);
        assert!((x - x2).abs() < 1e-3 && (v - v2).abs() < v * 0.1 && v > 0.0);
    }

    /// Every millisecond of a number that goes from `from` to `to`.
    fn run(from: f32, to: f32, p: Path) -> Vec<f32> {
        let mut m = Moving::new(from);
        let t0 = m.start;
        m.go(t0, to, p, m.turning(t0, to, 0.0), None);
        (0..1500).map(|i| m.value(t0 + Duration::from_millis(i))).collect()
    }
    fn most(v: &[f32]) -> f32 {
        v.iter().copied().fold(f32::MIN, f32::max)
    }
    fn least(v: &[f32]) -> f32 {
        v.iter().copied().fold(f32::MAX, f32::min)
    }

    /// The drawing, read off every 67 ms.
    #[test]
    fn it_moves_like_the_drawing() {
        let m = Motion::default();
        let calm = Motion { style: Style::Calm, ..m };
        let both = |m: Motion| (m.open(212.0, 362.5), m.close((-212.0, 340.0), (-362.5, 62.0)));
        let ((o, c), (po, pc)) = (both(m), both(calm));
        let drawn = [
            (340.0, 552.0, o.across, [437.9, 511.5, 549.8, 564.3, 565.1, 560.7]),
            (62.0, 424.5, o.down, [226.6, 376.8, 411.6, 427.0, 431.2, 430.0]),
            (552.0, 340.0, c.across, [501.0, 351.9, 326.1, 326.6, 336.2, 342.3]),
            (424.5, 62.0, c.down, [338.9, 122.4, 72.7, 51.6, 48.2, 52.2]),
            (359.5, 139.0, m.switch(), [329.6, 241.6, 177.2, 157.3, 147.2, 141.7]),
            (534.5, 458.0, m.reveal(), [474.5, 457.3, 453.2, 454.6, 456.2, 457.3]),
            (458.0, 534.5, m.hide(), [461.9, 481.6, 534.5, 534.5, 534.5, 534.5]),
            (340.0, 552.0, po.across, [417.4, 525.0, 539.7, 545.0, 548.2, 550.1]),
            (62.0, 424.5, po.down, [124.2, 303.8, 392.3, 408.4, 416.0, 420.5]),
            (552.0, 340.0, pc.across, [468.0, 366.4, 354.3, 348.3, 344.6, 342.2]),
            (424.5, 62.0, pc.down, [373.7, 171.8, 98.4, 81.4, 72.4, 66.9]),
        ];
        for (from, to, path, want) in drawn {
            let v = run(from, to, path);
            let mut x = Moving::new(from);
            x.go(x.start, to, path, x.turning(x.start, to, 0.0), None);
            for (i, w) in want.iter().enumerate() {
                let is = x.value(x.start + Duration::from_secs_f32((i + 1) as f32 / 15.0));
                assert!((is - w).abs() < 0.15, "{from} to {to}, step {i}: {is}, not {w}");
            }
            assert!((v[1499] - to).abs() < 0.01);
        }
        // Drawn: 1.8 away from the edge and about 3 towards it, for an island that is 62 high. Here it is 46.
        for high in [362.5, 500.0, 800.0] {
            let go = |p: Pair| {
                let mut x = Moving::new(0.0);
                x.go(x.start, 0.0, p.down, x.turning(x.start, 0.0, 0.0), p.heave.map(|h| (h, high)));
                let v: Vec<f32> = (0..1500).map(|i| x.value(x.start + Duration::from_millis(i))).collect();
                assert!(v[0].abs() < 0.01 && v[1499].abs() < 0.01);
                (least(&v), most(&v))
            };
            let (up, back) = (go(m.open(212.0, high)).1, go(m.close((-212.0, 340.0), (-high, 46.0))).0);
            assert!((up - 1.794 * 46.0 / 62.0).abs() < 0.1 && (-3.2 * 46.0 / 62.0..-2.2 * 46.0 / 62.0).contains(&back), "{high}: {up} {back}");
        }
    }
    /// Large panels do not wobble, and flat islands do not vanish.
    #[test]
    fn no_way_is_too_long() {
        let m = Motion::default();
        for way in [1.0, 40.0, 212.0, 600.0, 1500.0] {
            let p = m.open(way, way);
            for p in [p.across, p.down] {
                assert!(most(&run(0.0, way, p)) - way < 20.0, "{way}: {}", most(&run(0.0, way, p)));
            }
            let end = 46.0;
            let p = m.close((-way, end), (-way, end));
            for p in [p.across, p.down] {
                let v = run(end + way, end, p);
                assert!(least(&v) > if way < 1000.0 { 32.0 } else { 20.0 } && most(&v) < end + way * 1.03, "{way}: {} {}", least(&v), most(&v));
            }
        }
    }
    /// A large panel is nearly there as soon as the drawn one is.
    #[test]
    fn large_is_not_heavy() {
        let m = Motion::default();
        let there = |way: f32, p: Path| run(0.0, way, p).iter().position(|x| x / way >= 0.9).unwrap() as f32;
        let drawn = (m.open(212.0, 362.0), m.close((-212.0, 340.0), (-362.0, 62.0)));
        for way in [450.0, 650.0, 900.0] {
            let (o, c) = (m.open(way, way), m.close((-way, 200.0), (-way, 46.0)));
            for (p, q) in [(o.across, drawn.0.across), (o.down, drawn.0.down), (c.down, drawn.1.down)] {
                let of = if q == drawn.0.across { 212.0 } else { 362.0 };
                let (is, was) = (there(way, p), there(of, q));
                assert!((-40.0..15.0).contains(&(is - was)), "{way}: {is} ms, drawn {was}");
            }
        }
    }
    /// Closing sets out gently and picks up speed evenly, however large the panel is.
    #[test]
    fn closing_picks_up_speed() {
        let m = Motion::default();
        for (wide, high) in [(212.0, 362.0), (300.0, 500.0), (440.0, 650.0), (600.0, 800.0)] {
            let p = m.close((-wide, 200.0), (-high, 46.0));
            for (way, p) in [(wide, p.across), (high, p.down)] {
                let v = run(0.0, 1.0, p);
                let speed: Vec<f32> = (0..36).map(|i| v[(i + 1) * 8] - v[i * 8]).collect();
                let top = (0..36).max_by(|a, b| speed[*a].total_cmp(&speed[*b])).unwrap();
                assert!((8..=12).contains(&top), "{way}: fastest at {} ms", top * 8);
                assert!(speed[0] < 0.006 && speed[1] < 0.012 && v[33] < 0.05, "{way}: {speed:?}");
                assert!(speed[..=top].windows(2).all(|s| s[1] > s[0] - 0.003), "{way}: {speed:?}");
                assert!(speed[top..].windows(2).all(|s| s[1] < s[0] + 0.003), "{way}: {speed:?}");
            }
        }
    }
    #[test]
    fn calm_does_not_swing() {
        let calm = Motion { style: Style::Calm, ..Default::default() };
        let (o, c) = (calm.open(212.0, 362.0), calm.close((-212.0, 340.0), (-362.0, 62.0)));
        assert!(o.heave.is_none() && c.heave.is_none());
        assert!(most(&run(62.0, 424.0, o.down)) <= 424.01 && least(&run(424.0, 62.0, c.down)) >= 61.99);
        let none = Motion { reduced: true, ..Default::default() };
        assert_eq!(none.open(212.0, 362.0), Pair::default());
        assert_eq!(none.close((-212.0, 340.0), (-362.0, 62.0)), Pair::default());
    }
    /// Closed and opened again at any moment: no jump in place or speed, and no wild swings.
    #[test]
    fn opening_can_be_interrupted() {
        for (m, (island, panel)) in [Style::Springy, Style::Calm].iter().flat_map(|s| [(46.0, 424.0), (46.0, 900.0), (200.0, 560.0)].map(|x| (Motion { style: *s, ..Default::default() }, x))) {
            for every in [30, 50, 80, 120, 200, 300] {
                let mut h = Moving::new(island);
                let mut now = h.start;
                for turn in 0..9 {
                    let (x, v) = h.at(now);
                    let to = if turn % 2 == 0 { panel } else { island };
                    let path = if turn % 2 == 0 { m.open(0.0, to - x).down } else { m.close((0.0, 1.0), (to - x, to)).down };
                    let how = h.turning(now, to, 8.0);
                    h.go(now, to, path, how, None);
                    let (x2, v2) = h.at(now);
                    // The first step already brakes a little, and sets out a little.
                    assert!((x - x2).abs() < 1e-2 && (turn == 0 || (v - v2).abs() < v.abs() * 0.2 + 200.0), "{x} {x2} {v} {v2} {how:?}");
                    for _ in 0..every {
                        now += Duration::from_millis(1);
                        let x = h.value(now);
                        assert!(x > island * 0.4 && x < panel * 1.12, "{island} to {panel} every {every}: {x}");
                    }
                }
                now += Duration::from_secs(2);
                assert!(h.settled(now) && (h.value(now) - panel).abs() < 0.01);
            }
        }
    }
    /// It runs on a little, stops, and only then goes back. The speed changes evenly all the while.
    #[test]
    fn turning_round_is_soft() {
        for (m, after) in [Style::Springy, Style::Calm].iter().flat_map(|s| [40, 70, 100, 130].map(|a| (Motion { style: *s, ..Default::default() }, a))) {
            let mut h = Moving::new(46.0);
            let t0 = h.start;
            h.go(t0, 500.0, m.open(0.0, 454.0).down, h.turning(t0, 500.0, 0.0), None);
            let t1 = t0 + Duration::from_millis(after);
            let (x, v) = h.at(t1);
            let how = h.turning(t1, 46.0, 8.0);
            h.go(t1, 46.0, m.close((0.0, 1.0), (46.0 - x, 46.0)).down, how, None);
            let w: Vec<f32> = (0..200).map(|i| h.value(t1 + Duration::from_millis(i * 4))).collect();
            let top = (0..200).max_by(|a, b| w[*a].total_cmp(&w[*b])).unwrap() * 4;
            assert!((25..=75).contains(&top), "{after}: turns after {top} ms");
            assert!(w[0] <= most(&w) && most(&w) < 520.0, "{after}: {}", most(&w));
            // Against a stop at once. The drawn way back picks up speed too, however slow it was before.
            assert!(w.windows(3).all(|s| ((s[2] - s[1]) - (s[1] - s[0])).abs() < v.abs().max(2000.0) * 0.004 * 0.3), "{after}");
        }
    }
    #[test]
    fn a_few_lines_are_enough() {
        let mut h = Moving::new(62.0);
        h.go(h.start, 424.5, Motion::default().open(0.0, 362.5).down, h.turning(h.start, 424.5, 0.0), None);
        let p = h.points(0.1);
        assert!(p.len() < 80, "{}", p.len());
        for w in p.windows(2) {
            let at = (w[0].0 + w[1].0) / 2.0;
            assert!((h.value(h.start + Duration::from_secs_f32(at)) - (w[0].1 + w[1].1) / 2.0).abs() < 0.25);
        }
    }
    #[test]
    fn a_strip_does_not_come_apart() {
        let (m, t0) = (Motion::default(), Instant::now());
        for path in [m.panel().into(), m.switch()] {
            let mut a = Moving::new(0.0);
            let mut b = a.shifted(300.0);
            let mut now = t0;
            for to in [-300.0, 0.0, -300.0, 0.0] {
                {
                    let how = a.turning(now, to, 12.0);
                    a.go(now, to, path, how, None)
                };
                {
                    let how = b.turning(now, to + 300.0, 12.0);
                    b.go(now, to + 300.0, path, how, None)
                };
                for _ in 0..70 {
                    now += Duration::from_millis(1);
                    assert!((b.value(now) - a.value(now) - 300.0).abs() < 0.2);
                }
            }
        }
    }
    #[test]
    fn reduced_motion_is_instant() {
        let m = Motion { reduced: true, ..Default::default() };
        assert!(m.panel().is_none() && m.content_in().is_zero());
        let mut a = Moving::new(0.0);
        send(&mut a, Instant::now(), 5.0, m.panel());
        assert_eq!(a.value(Instant::now()), 5.0);
    }

    #[test]
    fn the_wave_starts_at_the_pointer() {
        let m = Motion::default();
        assert!(m.wave(0.0).is_zero() && m.wave(-5.0).is_zero());
        assert!(m.wave(100.0) < m.wave(300.0) && m.wave(1e6) <= Duration::from_millis(121));
    }

    #[test]
    fn calm_never_overshoots() {
        let m = Motion { style: Style::Calm, ..Default::default() };
        assert_eq!(m.panel().unwrap().overshoot(), 0.0);
        assert!(m.hop().is_zero());
    }
}
