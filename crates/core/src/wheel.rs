//! The wheel where one turn is one step and not a distance.
use std::time::{Duration, Instant};

/// What Windows reports for one notch of an ordinary wheel.
const NOTCH: i32 = 120;
/// After this long without a word the fingers have left the touchpad.
const REST: Duration = Duration::from_millis(150);

/// Keep incomplete volume steps separate so a swipe cannot cancel part of the next mouse notch.
#[derive(Default)]
pub struct Volume {
    mouse: i32,
    touchpad: i32,
}

impl Volume {
    pub fn turn(&mut self, delta: i32, touchpad: bool, reverse_touchpad: bool) -> i32 {
        let rest = if touchpad { &mut self.touchpad } else { &mut self.mouse };
        *rest += delta;
        let steps = *rest / (NOTCH / 2);
        *rest %= NOTCH / 2;
        if touchpad && reverse_touchpad {
            -steps
        } else {
            steps
        }
    }
}

#[derive(Default)]
pub struct Steps {
    /// Parts of a notch not used yet.
    turned: i32,
    /// The way of the step this swipe has made already.
    done: i32,
    at: Option<Instant>,
}

impl Steps {
    /// How many steps up, or down if less than 0. Every notch of a wheel is one. What comes in smaller parts (`fine`), as from a
    /// touchpad, goes on after the fingers have left it, so a whole swipe is only one.
    pub fn turn(&mut self, delta: i32, fine: bool, now: Instant) -> i32 {
        let rested = self.at.replace(now).is_none_or(|t| now.saturating_duration_since(t) >= REST);
        if !fine {
            (self.turned, self.done) = (0, 0);
            return delta / NOTCH;
        }
        if rested || self.done == -delta.signum() {
            self.done = 0;
        }
        if rested || self.turned.signum() == -delta.signum() {
            self.turned = 0;
        }
        if self.done != 0 {
            return 0;
        }
        self.turned += delta;
        if self.turned.abs() < NOTCH {
            return 0;
        }
        self.turned = 0;
        self.done = delta.signum();
        self.done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverse_only_touchpad_volume() {
        let mut v = Volume::default();
        for d in [120, -120] {
            assert_eq!(v.turn(d, true, false), d / 60);
            assert_eq!(v.turn(d, true, true), -d / 60);
            assert_eq!(v.turn(d, false, true), d / 60);
        }
    }
    #[test]
    fn fine_mouse_and_touchpad_keep_their_own_volume_steps() {
        let mut v = Volume::default();
        assert_eq!(v.turn(40, true, true), 0);
        assert_eq!(v.turn(120, false, true), 2);
        assert_eq!(v.turn(20, false, true), 0);
        assert_eq!(v.turn(20, true, true), -1);
        assert_eq!(v.turn(40, false, true), 1);
    }
    #[test]
    fn every_notch_is_a_step() {
        let (mut w, t) = (Steps::default(), Instant::now());
        assert_eq!([-120, -120, 120, 240].map(|d| w.turn(d, false, t)), [-1, -1, 1, 2]);
    }
    #[test]
    fn a_swipe_is_one_step_however_long() {
        let (mut w, t) = (Steps::default(), Instant::now());
        let at = |i: u64| t + Duration::from_millis(i * 10);
        assert_eq!((0..60).map(|i| w.turn(-30, true, at(i))).sum::<i32>(), -1);
        // The other way counts at once, the same way after a rest.
        assert_eq!((60..70).map(|i| w.turn(30, true, at(i))).sum::<i32>(), 1);
        assert_eq!((90..100).map(|i| w.turn(30, true, at(i))).sum::<i32>(), 1);
        // Several parts that arrive as one are no more than the swipe they belong to.
        assert_eq!(w.turn(360, true, at(100)), 0);
    }
    #[test]
    fn a_touch_is_not_a_step_yet() {
        let (mut w, t) = (Steps::default(), Instant::now());
        for i in 0..20 {
            assert_eq!(w.turn(40, true, t + REST * i), 0);
        }
    }
}
