//! The bubble Windows shows when the volume changes. Keys never get as far as Windows, but a gesture on the touchpad
//! or a button on a headset does, and then both the bubble and the pill would have something to say.
//!
//! Windows shows the same one for the brightness, whose keys no program can take, and for airplane mode.
use std::time::{Duration, Instant};

/// Windows uses the same window for the brightness and more. It is about the volume when that changed at the same time.
const TOGETHER: Duration = Duration::from_millis(400);
/// A gesture goes on for a while, and at its end, all the way up or down, nothing changes any more.
const GOES_ON: Duration = Duration::from_millis(1500);

/// something that has a bubble
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    Volume,
    Brightness,
    Airplane,
}

/// Which of the two comes first is up to chance, so both are remembered.
#[derive(Debug, Default)]
pub struct Bubble {
    changed: Option<(About, Instant)>,
    window: Option<Instant>,
    /// When the pill last took over.
    taken: Option<Instant>,
}
impl Bubble {
    /// something has changed, or its key was pressed (what the pill should speak about, if it is to do that and not Windows)
    pub fn changed(&mut self, what: About, now: Instant) -> Option<About> {
        self.changed = Some((what, now));
        self.take(now)
    }
    /// Windows has shown its window, which is about this (`None`: it could not be read)
    pub fn window(&mut self, what: Option<About>, now: Instant) -> Option<About> {
        self.window = Some(now);
        match what {
            None => self.take(now),
            // Whether it is on or off now comes with the change
            Some(About::Airplane) => None,
            Some(_) => {
                self.taken = Some(now);
                what
            }
        }
    }
    fn take(&mut self, now: Instant) -> Option<About> {
        let within = |t: Option<Instant>, d| t.is_some_and(|t| now.saturating_duration_since(t) <= d);
        let (what, at) = self.changed?;
        // Airplane mode never changes in passing, so it is worth a word with or without a window
        let known = what == About::Airplane || within(self.window, TOGETHER);
        let ours = within(Some(at), TOGETHER) && known || within(self.taken, GOES_ON);
        ours.then(|| {
            self.taken = Some(now);
            what
        })
    }
}

#[cfg(test)]
mod tests {
    use super::About::*;
    use super::*;
    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn whichever_comes_first() {
        let t = Instant::now();
        for what in [Volume, Brightness] {
            let mut b = Bubble::default();
            assert_eq!((b.changed(what, t), b.window(None, at(t, 40))), (None, Some(what)));
            let mut b = Bubble::default();
            assert_eq!((b.window(None, t), b.changed(what, at(t, 40))), (None, Some(what)));
        }
    }
    /// A program that sets the volume by itself has no bubble, and the brightness has no volume.
    #[test]
    fn one_without_the_other() {
        let t = Instant::now();
        let mut b = Bubble::default();
        assert_eq!((b.changed(Volume, t), b.changed(Volume, at(t, 100))), (None, None));
        assert_eq!((b.window(None, at(t, 2000)), b.window(None, at(t, 2100))), (None, None));
        // The light sensor and the charger
        assert_eq!((b.changed(Brightness, at(t, 4000)), b.changed(Brightness, at(t, 9000))), (None, None));
    }
    #[test]
    fn a_gesture_that_goes_on() {
        let t = Instant::now();
        let mut b = Bubble::default();
        b.window(None, t);
        // Windows shows its window once, and the volume changes many times.
        assert!((0..20).all(|i| b.changed(Volume, at(t, 20 + i * 300)) == Some(Volume)));
        // As loud as it gets: only the window comes back.
        assert_eq!(b.window(None, at(t, 6500)), Some(Volume));
        assert_eq!(b.window(None, at(t, 8500)), None, "that is something else");
    }
    #[test]
    fn a_window_that_can_be_read() {
        let t = Instant::now();
        let mut b = Bubble::default();
        // As dark as it gets, so nothing changes
        assert_eq!(b.window(Some(Brightness), t), Some(Brightness));
        assert_eq!(b.changed(Brightness, at(t, 900)), Some(Brightness), "faster than its window");
        assert_eq!(b.window(Some(Volume), at(t, 950)), Some(Volume));
        assert_eq!((b.window(Some(Airplane), at(t, 9000)), b.changed(Airplane, at(t, 9100))), (None, Some(Airplane)));
    }
    #[test]
    fn one_thing_after_the_other() {
        let t = Instant::now();
        let mut b = Bubble::default();
        b.window(None, t);
        assert_eq!(b.changed(Brightness, at(t, 30)), Some(Brightness));
        assert_eq!(b.changed(Volume, at(t, 1200)), Some(Volume));
        assert_eq!(b.window(None, at(t, 1300)), Some(Volume));
    }
    #[test]
    fn airplane_mode_needs_no_window() {
        let t = Instant::now();
        let mut b = Bubble::default();
        assert_eq!(b.changed(Airplane, t), Some(Airplane));
        assert_eq!(b.window(None, at(t, 900)), Some(Airplane), "the radios take a moment");
        let mut b = Bubble::default();
        assert_eq!((b.window(None, t), b.changed(Airplane, at(t, 700))), (None, Some(Airplane)));
        assert_eq!(b.window(None, at(t, 4000)), None);
    }
}
