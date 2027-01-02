//! Edge pressure required to reveal an auto-hidden bar.
use crate::config::Edge;
use std::time::{Duration, Instant};

/// Quiet period after which accumulated edge pressure expires.
pub const TIMEOUT: Duration = Duration::from_millis(450);
/// Fraction of sideways motion subtracted from outward push so sliding along an edge does not trigger reveal.
const LATERAL_DAMPING: f32 = 0.35;

/// Tracks outward mouse movement pushed against a hidden bar's screen edge.
#[derive(Clone, Debug, Default)]
pub struct Pressure {
    amount: f32,
    last: Option<Instant>,
}

impl Pressure {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn reset(&mut self) {
        self.amount = 0.0;
        self.last = None;
    }
    /// Current accumulated pressure at `now`, or `0.0` once it has timed out.
    pub fn amount(&self, now: Instant) -> f32 {
        match self.last {
            Some(at) if now.saturating_duration_since(at) <= TIMEOUT => self.amount,
            _ => 0.0,
        }
    }
    /// Record a relative pointer movement `(dx, dy)` while resting at `edge`.
    /// Returns `true` when accumulated outward pressure reaches `threshold`.
    pub fn push(&mut self, edge: Edge, dx: i32, dy: i32, threshold: f32, now: Instant) -> bool {
        let (outward, lateral) = match edge {
            Edge::Bottom => (dy as f32, dx.abs() as f32),
            Edge::Top => (-dy as f32, dx.abs() as f32),
            Edge::Left => (-dx as f32, dy.abs() as f32),
            Edge::Right => (dx as f32, dy.abs() as f32),
        };
        if self.last.is_some_and(|at| now.saturating_duration_since(at) > TIMEOUT) {
            self.reset();
        }
        if outward < 0.0 {
            // Pulling back inward bleeds off built-up pressure quickly without letting a 1-count sensor jitter erase a deliberate push.
            self.amount = (self.amount + outward * 2.0).max(0.0);
            if self.amount == 0.0 {
                self.last = None;
            }
            return false;
        }
        let effective = (outward - lateral * LATERAL_DAMPING).max(0.0);
        if effective == 0.0 {
            return false;
        }
        self.last = Some(now);
        self.amount += effective;
        if self.amount >= threshold.max(1.0) {
            self.reset();
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pushes_outward_on_every_edge() {
        let t = Instant::now();
        for (edge, dx, dy) in [(Edge::Bottom, 0, 40), (Edge::Top, 0, -40), (Edge::Left, -40, 0), (Edge::Right, 40, 0)] {
            let mut p = Pressure::new();
            assert!(!p.push(edge, dx, dy, 120.0, t), "{edge:?} step 1");
            assert!(!p.push(edge, dx, dy, 120.0, t + Duration::from_millis(20)), "{edge:?} step 2");
            assert!(p.push(edge, dx, dy, 120.0, t + Duration::from_millis(40)), "{edge:?} step 3");
            assert_eq!(p.amount(t + Duration::from_millis(40)), 0.0, "{edge:?} resets after trigger");
        }
    }

    #[test]
    fn sideways_travel_along_the_edge_does_not_trigger() {
        let t = Instant::now();
        let mut p = Pressure::new();
        for i in 0..50 {
            // Sliding along the bottom edge with small accidental downward drift.
            assert!(!p.push(Edge::Bottom, 20, 4, 120.0, t + Duration::from_millis(i * 10)));
        }
        assert_eq!(p.amount(t + Duration::from_millis(500)), 0.0);
    }

    #[test]
    fn diagonal_push_still_accumulates() {
        let t = Instant::now();
        let mut p = Pressure::new();
        // 30 outward - 10 * 0.35 = 26.5 per step -> 5 steps reach 132.5 >= 120.
        for i in 0..4 {
            assert!(!p.push(Edge::Bottom, 10, 30, 120.0, t + Duration::from_millis(i * 15)));
        }
        assert!(p.push(Edge::Bottom, 10, 30, 120.0, t + Duration::from_millis(60)));
    }

    #[test]
    fn stale_pressure_expires_after_timeout() {
        let t = Instant::now();
        let mut p = Pressure::new();
        assert!(!p.push(Edge::Bottom, 0, 90, 120.0, t));
        assert_eq!(p.amount(t + Duration::from_millis(100)), 90.0);
        let later = t + TIMEOUT + Duration::from_millis(1);
        assert_eq!(p.amount(later), 0.0);
        assert!(!p.push(Edge::Bottom, 0, 90, 120.0, later));
        assert_eq!(p.amount(later), 90.0);
    }

    #[test]
    fn pulling_inward_reduces_or_clears_pressure() {
        let t = Instant::now();
        let mut p = Pressure::new();
        assert!(!p.push(Edge::Top, 0, -80, 120.0, t));
        // A tiny 1-count jitter inward only subtracts 2, leaving 78.
        assert!(!p.push(Edge::Top, 0, 1, 120.0, t + Duration::from_millis(10)));
        assert_eq!(p.amount(t + Duration::from_millis(10)), 78.0);
        // Pulling firmly inward clears the rest.
        assert!(!p.push(Edge::Top, 0, 50, 120.0, t + Duration::from_millis(20)));
        assert_eq!(p.amount(t + Duration::from_millis(20)), 0.0);
    }

    #[test]
    fn pure_sideways_motion_does_not_keep_old_pressure_alive() {
        let t = Instant::now();
        let mut p = Pressure::new();
        assert!(!p.push(Edge::Bottom, 0, 80, 120.0, t));
        // Pure sideways moves at 300ms and 600ms do not refresh the timestamp.
        assert!(!p.push(Edge::Bottom, 25, 0, 120.0, t + Duration::from_millis(300)));
        assert!(!p.push(Edge::Bottom, 25, 0, 120.0, t + Duration::from_millis(600)));
        assert_eq!(p.amount(t + Duration::from_millis(600)), 0.0);
    }
}
