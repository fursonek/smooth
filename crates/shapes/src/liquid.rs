//! What pieces of glass look like while they flow together or come apart.
//!
//! A disc rolls along the outside of all of them, and what it cannot reach is filled. Where they lie on each other nothing
//! swells, and between two that are close to each other there is a neck. It gets thinner the further apart they are, and
//! breaks. Everything lies side by side along `x`; for an upright bar `x` and `y` are swapped before and after.
use crate::{rect, Rect};

/// How close two points of an outline are.
const STEP: f32 = 2.0;
/// Into how many the disc is divided, from one side to the other.
const DISC: i32 = 32;

type Line = Vec<(f32, f32)>;

/// How far a shape with round corners, and `grow` more all around it, reaches from its middle at `x`.
fn reach(r: Rect, radius: f32, grow: f32, x: f32) -> Option<f32> {
    let (w, h) = (r.w / 2.0, r.h / 2.0);
    let radius = radius.min(w).min(h).max(0.0);
    let past = (x - r.cx()).abs() - (w - radius);
    let round = radius + grow;
    if past <= 0.0 {
        return Some(h + grow);
    }
    // The last point of a circle is a matter of rounding.
    (past <= round + 1e-3).then(|| h - radius + (round * round - past * past).max(0.0).sqrt())
}

/// The outlines of all these shapes together, each from the left over the top and back along the bottom. `round`: the
/// radius of the disc.
pub fn outline(shapes: &[(Rect, f32)], round: f32) -> Vec<Line> {
    // One side of it at `x`, measured upwards if `up`.
    let side = |x: f32, grow: f32, up: bool| {
        let at = |(r, radius): &(Rect, f32)| reach(*r, *radius, grow, x).map(|v| if up { v - r.cy() } else { v + r.cy() });
        shapes.iter().filter_map(at).fold(f32::NEG_INFINITY, f32::max)
    };
    let edge = |x: f32, up: bool| {
        let plain = side(x, 0.0, up);
        if round <= 0.0 {
            return plain;
        }
        // Where the disc touches from outside, its middle is on the outline of what is larger by its radius.
        let rolled = (0..=DISC).map(|i| {
            let a = (i as f32 / DISC as f32 - 0.5) * std::f32::consts::PI;
            side(x + round * a.sin(), round, up) - round * a.cos()
        });
        plain.max(rolled.fold(f32::INFINITY, f32::min))
    };
    let mut xs: Vec<f32> = vec![];
    for (r, radius) in shapes {
        let radius = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
        for i in 0..=12 {
            let x = r.w / 2.0 - radius + radius * (i as f32 / 12.0 * std::f32::consts::FRAC_PI_2).sin();
            xs.extend([r.cx() - x, r.cx() + x]);
        }
        // Right beside an upright side.
        xs.extend([r.x - 0.01, r.right() + 0.01]);
    }
    let (from, to) = xs.iter().fold((f32::MAX, f32::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
    xs.extend((1..((to - from) / STEP).max(1.0) as i32).map(|i| from + i as f32 * STEP));
    xs.sort_by(f32::total_cmp);

    let mut out = vec![];
    let (mut top, mut bottom): (Line, Line) = (vec![], vec![]);
    let mut close = |top: &mut Line, bottom: &mut Line| {
        if top.len() > 1 {
            out.push(top.drain(..).chain(bottom.drain(..).rev()).collect());
        }
        top.clear();
        bottom.clear();
    };
    for x in xs {
        let (t, b) = (-edge(x, true), edge(x, false));
        if t.is_finite() && b.is_finite() && b >= t - 1e-3 {
            top.push((x, t));
            bottom.push((x, b));
        } else {
            close(&mut top, &mut bottom);
        }
    }
    close(&mut top, &mut bottom);
    out
}

/// The disc with which a shape of this height ends in a drop that reaches `len` beyond it. Two that are twice as far apart
/// are about to come off each other with the same one.
pub fn drop_round(height: f32, radius: f32, len: f32) -> f32 {
    let radius = radius.min(height / 2.0);
    let flat = height / 2.0 - radius;
    (flat * flat + 2.0 * radius * len + len * len) / height.max(1.0)
}

/// How far a drop still reaches out of a shape `t` seconds after it came off, when it was `len` then. Below zero it has gone
/// back too far, and pushes the end in a little. `None`: it is at rest.
pub fn recoil(len: f32, t: f32) -> Option<f32> {
    (t < 0.42).then(|| len * (-t / 0.075).exp() * (t * std::f32::consts::TAU / 0.3).cos())
}

/// A shape on its own whose end at the right, or the left, has just come off something.
pub fn dropping(r: Rect, radius: f32, right: bool, len: f32) -> (Vec<(Rect, f32)>, f32) {
    if len <= 0.0 {
        let r = rect(if right { r.x } else { r.x - len }, r.y, (r.w + len).max(0.0), r.h);
        return (vec![(r, radius)], 0.0);
    }
    let tip = rect(if right { r.right() + len } else { r.x - len }, r.cy(), 0.0, 0.0);
    (vec![(r, radius), (tip, 0.0)], drop_round(r.h, radius, len))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(o: &[(f32, f32)]) -> Rect {
        let f = |g: fn(&(f32, f32)) -> f32| o.iter().map(g).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        let ((l, r), (t, b)) = (f(|p| p.0), f(|p| p.1));
        rect(l, t, r - l, b - t)
    }
    fn near(a: Rect, b: Rect) -> bool {
        [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h].iter().all(|d| d.abs() < 0.1)
    }
    /// How thick it is around `x`.
    fn waist(o: &[(f32, f32)], x: f32) -> f32 {
        let i = (0..o.len() / 2).min_by(|a, b| (o[*a].0 - x).abs().total_cmp(&(o[*b].0 - x).abs())).unwrap();
        o[o.len() - 1 - i].1 - o[i].1
    }

    #[test]
    fn one_alone_stays_what_it_is() {
        for radius in [0.0, 8.0, 19.0] {
            let r = rect(10.0, 5.0, 120.0, 38.0);
            let o = outline(&[(r, radius)], 21.0);
            assert!(o.len() == 1 && near(span(&o[0]), r), "{radius}: {:?}", span(&o[0]));
            // Every point is where the corners of a rounded rectangle are.
            for (x, y) in &o[0] {
                let (dx, dy) = (((x - r.cx()).abs() - 60.0 + radius).max(0.0), ((y - r.cy()).abs() - 19.0 + radius).max(0.0));
                assert!(dx.hypot(dy) <= radius + 0.1, "{radius}: {x} {y}");
            }
        }
    }
    #[test]
    fn nothing_swells_where_they_lie_on_each_other() {
        let (a, b) = (rect(0.0, 0.0, 200.0, 38.0), rect(150.0, 0.0, 120.0, 38.0));
        let o = outline(&[(a, 19.0), (b, 19.0)], 21.0);
        assert!(o.len() == 1 && near(span(&o[0]), rect(0.0, 0.0, 270.0, 38.0)));
        assert!((waist(&o[0], 160.0) - 38.0).abs() < 0.1);
        // Without the disc there is a notch where one of them ends.
        let two = outline(&[(a, 19.0), (rect(195.0, 0.0, 100.0, 38.0), 19.0)], 0.0);
        assert!(waist(&two[0], 197.5) < 25.0);
        // One that is higher keeps its height.
        let high = outline(&[(a, 19.0), (rect(60.0, -4.0, 90.0, 46.0), 23.0)], 21.0);
        assert!(near(span(&high[0]), rect(0.0, -4.0, 200.0, 46.0)));
    }
    #[test]
    fn the_neck_gets_thinner_and_breaks() {
        for radius in [6.0, 19.0] {
            let round = drop_round(38.0, radius, 15.0);
            let at = |gap: f32| outline(&[(rect(0.0, 0.0, 100.0, 38.0), radius), (rect(100.0 + gap, 0.0, 60.0, 38.0), radius)], round);
            let thick: Vec<f32> = [1.0, 8.0, 15.0, 22.0, 28.0].map(|g| if at(g).len() == 1 { waist(&at(g)[0], 100.0 + g / 2.0) } else { -1.0 }).into();
            assert!(thick.windows(2).all(|w| w[0] > w[1] + 1.0) && thick[4] > 0.5 && thick[0] > 26.0, "{radius}: {thick:?}");
            assert_eq!((at(29.0).len(), at(32.0).len()), (1, 2), "{radius}");
        }
    }
    #[test]
    fn a_drop_begins_where_the_neck_ended_and_goes_back() {
        let r = rect(0.0, 0.0, 100.0, 38.0);
        let neck = outline(&[(r, 19.0), (rect(130.0, 0.0, 60.0, 38.0), 19.0)], drop_round(38.0, 19.0, 15.0));
        let (shapes, round) = dropping(r, 19.0, true, recoil(15.0, 0.0).unwrap());
        let drop = outline(&shapes, round);
        assert_eq!(drop.len(), 1);
        let both = (waist(&neck[0], 107.0), waist(&drop[0], 107.0));
        assert!((both.0 - both.1).abs() < 1.7, "{both:?}");
        assert!((span(&drop[0]).right() - 115.0).abs() < 1.0);
        // In between it swings past its place once, and ends there.
        let way: Vec<f32> = (0..42).map(|i| recoil(15.0, i as f32 / 100.0).unwrap()).collect();
        assert!(way.iter().any(|l| *l < -0.5) && way.iter().all(|l| *l > -4.0) && way[41].abs() < 0.1 && recoil(15.0, 0.5).is_none());
        for l in way {
            let (s, round) = dropping(r, 19.0, false, l);
            let o = outline(&s, round);
            assert!(o.len() == 1 && (span(&o[0]).x + l).abs() < 0.6, "{l}: {:?}", span(&o[0]));
        }
        assert!(outline(&[], 5.0).is_empty());
    }
}
