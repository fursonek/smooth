//! The target reacts to every input immediately. Only the pictures follow the spring.
use smooth_motion::{Animated, Motion};
use std::time::Instant;

pub struct Wheel {
    animation: Animated,
    position: f32,
}

impl Default for Wheel {
    fn default() -> Self {
        Self { animation: Animated::new(0.0), position: 0.0 }
    }
}

impl Wheel {
    pub fn snap(&mut self, index: usize) {
        self.position = index as f32;
        self.animation.set(self.position);
    }

    pub fn index(&self, n: usize) -> usize {
        (self.animation.target() as isize).rem_euclid(n.max(1) as isize) as usize
    }

    /// Shortest step to a card, including when the last card sits left of the first.
    pub fn distance(&self, index: usize, n: usize) -> isize {
        let step = index as isize - self.index(n) as isize;
        if step.unsigned_abs() > n / 2 || (n == 4 && step == 2) {
            step - step.signum() * n as isize
        } else {
            step
        }
    }

    pub fn turn(&mut self, by: isize, n: usize, motion: Motion, now: Instant) {
        if n < 2 || by == 0 {
            return;
        }
        // A pair slides back and forth. Wrapping two items would teleport the other one.
        let target = if n == 2 { (self.index(n) as isize + by).rem_euclid(2) as f32 } else { self.animation.target() + by as f32 };
        self.animation.go(now, target, motion.carousel());
        self.position = self.animation.value(now);
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        self.position = self.animation.value(now);
        !self.animation.settled(now)
    }

    /// Up to five visible previews, farthest first.
    pub fn visible(&self, n: usize) -> Vec<(usize, f32)> {
        if n <= 2 {
            let mut cards: Vec<_> = (0..n).map(|i| (i, i as f32 - self.position)).collect();
            if self.position < 0.5 {
                cards.reverse();
            }
            return cards;
        }
        let mut cards = Vec::with_capacity(6);
        let base = self.position.floor() as isize;
        for k in base - 2..=base + 3 {
            let off = k as f32 - self.position;
            // Small rings must also go through the vanishing point at ±2.5.
            // With four cards the extra one rests on the left. Keeping that side
            // fixed prevents it from jumping across when the spring reverses.
            let off = match n {
                3 if off.abs() > 1.0 => off.signum() * (1.0 + (off.abs() - 1.0) * 3.0),
                4 if off > 1.0 => 1.0 + (off - 1.0) * 3.0,
                _ => off,
            };
            if off.abs() >= 2.5 {
                continue;
            }
            cards.push((k.rem_euclid(n as isize) as usize, off));
        }
        cards.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()).then(a.1.total_cmp(&b.1)));
        cards
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn rapid_reversal_keeps_the_position_and_settles() {
        let mut w = Wheel::default();
        let now = Instant::now();
        w.turn(-1, 7, Motion::default(), now);
        assert_eq!(w.index(7), 6);
        assert_eq!(w.distance(0, 7), 1);
        let mid = now + Duration::from_millis(42);
        assert!(w.advance(mid));
        let before = w.position;
        assert!((-1.0..0.0).contains(&before));
        w.turn(2, 7, Motion::default(), mid);
        assert_eq!(w.position, before);
        assert_eq!(w.index(7), 1);
        assert!(!w.advance(mid + Duration::from_secs(1)));
        assert_eq!(w.position, 1.0);
    }

    #[test]
    fn reduced_motion_and_pairs_are_immediate_and_unambiguous() {
        let mut w = Wheel::default();
        let now = Instant::now();
        let motion = Motion { reduced: true, ..Default::default() };
        assert!(w.visible(0).is_empty());
        w.turn(-1, 2, motion, now);
        assert!(!w.advance(now));
        assert_eq!(w.visible(2), [(0, -1.0), (1, 0.0)]);
        w.turn(-1, 2, motion, now);
        assert_eq!(w.visible(2), [(1, 1.0), (0, 0.0)]);
    }

    #[test]
    fn small_rings_leave_at_the_edge_instead_of_jumping_across() {
        let mut w = Wheel::default();
        for n in 3..=5 {
            for i in 0..n {
                w.snap(i);
                for (other, offset) in w.visible(n) {
                    assert_eq!(w.distance(other, n) as f32, offset);
                }
                w.position += 0.49;
                let before = w.visible(n);
                w.position += 0.02;
                for (index, after) in w.visible(n) {
                    let prev = before.iter().find(|(j, _)| *j == index).unwrap().1;
                    assert!((after - prev).abs() < 0.07 || (prev.abs() > 2.45 && after.abs() > 2.45));
                }
            }
        }
    }

    #[test]
    fn previews_are_unique_including_at_wrap_boundaries() {
        let mut w = Wheel::default();
        for n in 1..=30 {
            for step in -40..=40 {
                if n <= 2 && !(0..=(n as i32 - 1) * 10).contains(&step) {
                    continue;
                }
                w.position = step as f32 / 10.0;
                let cards = w.visible(n);
                let mut ids: Vec<_> = cards.iter().map(|c| c.0).collect();
                ids.sort();
                ids.dedup();
                assert_eq!(ids.len(), cards.len(), "{n} at {step}");
                if step % 10 == 0 {
                    assert_eq!(ids.len(), n.min(5));
                    assert_eq!(cards.last().unwrap().1, 0.0);
                }
            }
        }
    }
}
