//! Movements as they were drawn: key by key, with the numbers of the drawing. To change one, change these.

/// How a number gets from one key to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    /// The two handles of a curve: x1, y1, x2, y2.
    Cubic(f32, f32, f32, f32),
    /// Past the end and back again, dying down: amplitude and period.
    Elastic(f32, f32),
}
use Ease::*;

impl Ease {
    fn at(self, t: f32) -> f32 {
        match self {
            Cubic(x1, y1, x2, y2) => {
                let on = |a: f32, b: f32, s: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * a + 3.0 * (1.0 - s) * s * s * b + s * s * s;
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..20 {
                    let s = (lo + hi) / 2.0;
                    if on(x1, x2, s) < t {
                        lo = s
                    } else {
                        hi = s
                    }
                }
                on(y1, y2, (lo + hi) / 2.0)
            }
            Elastic(a, period) => {
                use std::f32::consts::TAU;
                let s = if a < 1.0 { period / 4.0 } else { period / TAU * (1.0 / a).asin() };
                let a = if t < s && a < 1.0 { a * t / s + 1.0 - t / s } else { a };
                a * (-10.0 * t).exp2() * ((t - s) * TAU / period).sin() + 1.0
            }
        }
    }
}

/// One number of a drawing, 60 frames a second: frame, value, and the way to the next key.
#[derive(Debug, PartialEq)]
pub struct Curve {
    /// What counts as 0 and as 1.
    unit: (f32, f32),
    keys: &'static [(f32, f32, Ease)],
    /// The last frame and the value there.
    end: (f32, f32),
}
impl Curve {
    /// How long it takes, in seconds.
    pub fn time(&self) -> f32 {
        self.end.0 / 60.0
    }
    /// How far it goes, in its own numbers.
    pub fn way(&self) -> f32 {
        (self.unit.1 - self.unit.0).abs()
    }
    /// 0 at the start and 1 at the end, and past that in between, after `t` seconds.
    pub fn at(&self, t: f32) -> f32 {
        let f = t * 60.0;
        let v = match self.keys.iter().rposition(|k| k.0 <= f) {
            _ if f >= self.end.0 => self.end.1,
            None => self.keys[0].1,
            Some(i) => {
                let (from, a, ease) = self.keys[i];
                let (to, b) = self.keys.get(i + 1).map_or(self.end, |k| (k.0, k.1));
                a + (b - a) * ease.at((f - from) / (to - from))
            }
        };
        (v - self.unit.0) / (self.unit.1 - self.unit.0)
    }
}

/// The island of the drawing is 62 high. What it is moved by is a part of that, away from its edge.
const PLACE: (f32, f32) = (458.0, 458.0 - 62.0);

pub static OPEN_ACROSS: Curve = Curve { unit: (340.0, 552.0), keys: &[(0.0, 340.0, Cubic(0.5887, 0.3996, 0.6189, 0.7924)), (6.0, 481.593, Elastic(1.25, 0.8))], end: (60.0, 552.0) };
pub static OPEN_DOWN: Curve = Curve { unit: (62.0, 424.5), keys: &[(0.0, 62.0, Cubic(0.5887, 0.3996, 0.3736, 0.8058)), (9.0, 390.0, Elastic(1.25, 0.8))], end: (60.0, 424.5) };
pub static OPEN_PLACE: Curve = Curve {
    unit: PLACE,
    keys: &[(0.0, 458.0, Cubic(0.7411, 0.0, 0.7434, 0.8728)), (15.0, 456.2058, Cubic(0.5925, -0.2254, 0.8528, 0.2516)), (29.0, 456.7807, Elastic(1.0, 0.78))],
    end: (80.0, 458.0),
};
pub static CLOSE_ACROSS: Curve = Curve { unit: (552.0, 340.0), keys: &[(0.0, 552.0, Cubic(0.8714, 0.0, 0.7708, 0.7596)), (6.0, 375.333, Elastic(1.37, 0.47))], end: (60.0, 340.0) };
pub static CLOSE_DOWN: Curve = Curve { unit: (424.5, 62.0), keys: &[(0.0, 424.5, Cubic(0.6187, 0.0, 0.6213, 0.8135)), (8.0, 122.417, Elastic(1.37, 0.81))], end: (60.0, 62.0) };
pub static CLOSE_PLACE: Curve = Curve {
    unit: PLACE,
    keys: &[(0.0, 458.0, Cubic(0.3787, 0.1442, 0.7375, 0.5365)), (8.0, 459.7352, Cubic(0.2126, 2.1767, 0.7276, 2.6768)), (22.0, 460.2238, Elastic(0.92, 0.74))],
    end: (80.0, 458.0),
};

/// The same without a spring: straight there, and slower and slower at the end. The island stays where it is.
const OUT: Ease = Cubic(0.0, 0.0, 0.0, 1.0);
pub static PLAIN_OPEN_ACROSS: Curve = Curve { unit: (340.0, 552.0), keys: &[(0.0, 340.0, Cubic(0.719, 0.3155, 0.4635, 0.8047)), (8.0, 525.0, OUT)], end: (35.0, 552.0) };
pub static PLAIN_OPEN_DOWN: Curve = Curve { unit: (62.0, 424.5), keys: &[(0.0, 62.0, Cubic(0.8139, 0.3069, 0.4891, 0.7575)), (11.0, 380.0, OUT)], end: (35.0, 424.5) };
pub static PLAIN_CLOSE_ACROSS: Curve = Curve { unit: (552.0, 340.0), keys: &[(0.0, 552.0, Cubic(0.6599, 0.0957, 0.4916, 0.7598)), (7.0, 375.333, OUT)], end: (35.0, 340.0) };
pub static PLAIN_CLOSE_DOWN: Curve = Curve { unit: (424.5, 62.0), keys: &[(0.0, 424.5, Cubic(0.70707, 0.084, 0.5017, 0.7324)), (10.0, 122.417, OUT)], end: (35.0, 62.0) };

/// One thing takes the place of another, side by side.
pub static SWITCH: Curve = Curve { unit: (359.5, 139.0), keys: &[(0.0, 359.5, Cubic(0.6446, 0.1768, 0.4948, 0.6728)), (12.0, 177.204, Cubic(0.0, 0.0, 0.2258, 1.0))], end: (30.0, 139.0) };

/// An island comes over the edge of the screen, and goes back. It is `AWAY` from its place then.
pub const AWAY: f32 = 76.5;
pub static REVEAL: Curve = Curve { unit: (534.5, 458.0), keys: &[(0.0, 534.5, Cubic(0.1589, 0.9654, 0.5698, 1.0576)), (15.0, 454.234, Elastic(1.0, 0.83))], end: (80.0, 458.0) };
pub static HIDE: Curve = Curve { unit: (458.0, 534.5), keys: &[(0.0, 458.0, Cubic(0.571, 0.0, 0.7405, 0.3246))], end: (12.0, 534.5) };
