//! The bubble Windows shows when the volume or brightness changes. Volume keys never get as far as Windows,
//! but a gesture on the touchpad, a button on a headset, and brightness keys do, and then both the bubble
//! and the pill would have something to say.
use std::time::{Duration, Instant};

/// Windows uses the same window for volume, brightness, and more.
const TOGETHER: Duration = Duration::from_millis(400);
/// A gesture or key-repeat goes on for a while, and at its end (0% or 100%) nothing changes any more.
const GOES_ON: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Volume,
    Brightness,
}

#[derive(Debug, Default)]
struct Slot {
    changed: Option<Instant>,
    taken: Option<Instant>,
}

/// Whether the change or the window comes first is up to chance, so both are remembered.
#[derive(Debug, Default)]
pub struct Bubble {
    volume: Slot,
    brightness: Slot,
    window: Option<Instant>,
}

impl Bubble {
    fn slot(&mut self, what: Level) -> &mut Slot {
        match what {
            Level::Volume => &mut self.volume,
            Level::Brightness => &mut self.brightness,
        }
    }
    fn clear_other_taken(&mut self, what: Level) {
        match what {
            Level::Volume => self.brightness.taken = None,
            Level::Brightness => self.volume.taken = None,
        }
    }

    /// A level has changed. Returns `Some(what)` when the pill should say so, and not Windows.
    pub fn changed(&mut self, what: Level, now: Instant) -> Option<Level> {
        self.slot(what).changed = Some(now);
        let within = |t: Option<Instant>, d| t.is_some_and(|t| now.saturating_duration_since(t) <= d);
        let from_window = within(self.window, TOGETHER);
        let from_taken = within(self.slot(what).taken, GOES_ON);
        if from_window || from_taken {
            self.slot(what).changed = None;
            self.slot(what).taken = Some(now);
            self.clear_other_taken(what);
            if from_window {
                self.window = None;
            }
            Some(what)
        } else {
            None
        }
    }

    /// Windows has shown its window. Returns which level it is about, if known.
    pub fn window(&mut self, now: Instant) -> Option<Level> {
        self.window = Some(now);
        let within = |t: Option<Instant>, d| t.is_some_and(|t| now.saturating_duration_since(t) <= d);
        let vol = self.volume.changed.filter(|t| within(Some(*t), TOGETHER));
        let bri = self.brightness.changed.filter(|t| within(Some(*t), TOGETHER));
        let matched = match (vol, bri) {
            (Some(v), Some(b)) => Some(if b > v { Level::Brightness } else { Level::Volume }),
            (Some(_), None) => Some(Level::Volume),
            (None, Some(_)) => Some(Level::Brightness),
            (None, None) => {
                if within(self.volume.taken, GOES_ON) {
                    Some(Level::Volume)
                } else if within(self.brightness.taken, GOES_ON) {
                    Some(Level::Brightness)
                } else {
                    None
                }
            }
        }?;
        self.slot(matched).changed = None;
        self.slot(matched).taken = Some(now);
        self.clear_other_taken(matched);
        self.window = None;
        Some(matched)
    }
}

#[cfg(test)]
mod tests {
    use super::Level::*;
    use super::*;
    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn whichever_comes_first() {
        let t = Instant::now();
        for what in [Volume, Brightness] {
            let mut b = Bubble::default();
            assert_eq!((b.changed(what, t), b.window(at(t, 40))), (None, Some(what)));
            let mut b = Bubble::default();
            assert_eq!((b.window(t), b.changed(what, at(t, 40))), (None, Some(what)));
        }
    }

    /// A program that sets the volume by itself, or automatic brightness, has no bubble.
    #[test]
    fn one_without_the_other() {
        let t = Instant::now();
        for what in [Volume, Brightness] {
            let mut b = Bubble::default();
            assert_eq!((b.changed(what, t), b.changed(what, at(t, 100))), (None, None));
            assert_eq!((b.window(at(t, 2000)), b.window(at(t, 2100))), (None, None));
        }
    }

    #[test]
    fn expired_events_do_not_match() {
        let t = Instant::now();
        for what in [Volume, Brightness] {
            let mut b = Bubble::default();
            assert_eq!(b.changed(what, t), None);
            assert_eq!(b.window(at(t, 401)), None);

            let mut b = Bubble::default();
            assert_eq!(b.window(t), None);
            assert_eq!(b.changed(what, at(t, 401)), None);
        }
    }

    #[test]
    fn a_gesture_or_key_repeat_at_ends_goes_on() {
        let t = Instant::now();
        for what in [Volume, Brightness] {
            let mut b = Bubble::default();
            b.window(t);
            assert!((0..20).all(|i| b.changed(what, at(t, 20 + i * 300)) == Some(what)));
            // At 0% or 100%, level stops changing and only the window comes back.
            assert_eq!(b.window(at(t, 6500)), Some(what));
            assert_eq!(b.window(at(t, 8500)), None, "expired after GOES_ON");
        }
    }

    #[test]
    fn overlapping_events_consume_window_and_pick_latest() {
        let t = Instant::now();
        // One window matched by Volume is consumed and cannot also match an automatic Brightness change.
        let mut b = Bubble::default();
        assert_eq!(b.changed(Volume, t), None);
        assert_eq!(b.window(at(t, 20)), Some(Volume));
        assert_eq!(b.changed(Brightness, at(t, 60)), None);

        // When both changes arrive before window, the more recent one wins deterministically.
        let mut b = Bubble::default();
        assert_eq!(b.changed(Volume, t), None);
        assert_eq!(b.changed(Brightness, at(t, 20)), None);
        assert_eq!(b.window(at(t, 40)), Some(Brightness));

        // Equal timestamps tie-break to Volume.
        let mut b = Bubble::default();
        assert_eq!(b.changed(Volume, t), None);
        assert_eq!(b.changed(Brightness, t), None);
        assert_eq!(b.window(at(t, 40)), Some(Volume));

        // GOES_ON is isolated per level: active Volume takeover does not authorize uncorrelated Brightness.
        let mut b = Bubble::default();
        b.window(t);
        assert_eq!(b.changed(Volume, at(t, 20)), Some(Volume));
        assert_eq!(b.changed(Brightness, at(t, 500)), None);

        // A second distinct bubble switches active level to Brightness and clears Volume's taken state.
        assert_eq!(b.changed(Brightness, at(t, 600)), None);
        assert_eq!(b.window(at(t, 620)), Some(Brightness));
        assert_eq!(b.window(at(t, 900)), Some(Brightness));
    }

    #[test]
    fn unmatched_window_stays_armed_for_together_only() {
        let t = Instant::now();
        for what in [Volume, Brightness] {
            // Within 400 ms, an unmatched window arms `self.window` for the `window`-before-`changed` path,
            // so an unrelated change arriving within 400 ms will match it.
            let mut b = Bubble::default();
            assert_eq!(b.window(t), None);
            assert_eq!(b.changed(what, at(t, 100)), Some(what));

            // Outside 400 ms, the stale window has expired and does not match.
            let mut b = Bubble::default();
            assert_eq!(b.window(t), None);
            assert_eq!(b.changed(what, at(t, 401)), None);
        }
    }
}
