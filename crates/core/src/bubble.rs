//! The bubble Windows shows when the volume changes. Keys never get as far as Windows, but a gesture on the touchpad
//! or a button on a headset does, and then both the bubble and the pill would have something to say.
use std::time::{Duration, Instant};

/// Windows uses the same window for the brightness and more. It is about the volume when that changed at the same time.
const TOGETHER: Duration = Duration::from_millis(400);
/// A gesture goes on for a while, and at its end, all the way up or down, nothing changes any more.
const GOES_ON: Duration = Duration::from_millis(1500);

/// Which of the two comes first is up to chance, so both are remembered.
#[derive(Debug, Default)]
pub struct Bubble {
    volume: Option<Instant>,
    window: Option<Instant>,
    /// When the pill last took over.
    taken: Option<Instant>,
}
impl Bubble {
    /// The volume has changed. `true` when the pill should say so, and not Windows.
    pub fn volume(&mut self, now: Instant) -> bool {
        self.volume = Some(now);
        self.take(now)
    }
    /// Windows has shown its window. `true` when that is about the volume.
    pub fn window(&mut self, now: Instant) -> bool {
        self.window = Some(now);
        self.take(now)
    }
    fn take(&mut self, now: Instant) -> bool {
        let within = |t: Option<Instant>, d| t.is_some_and(|t| now.saturating_duration_since(t) <= d);
        let ours = within(self.volume, TOGETHER) && within(self.window, TOGETHER) || within(self.taken, GOES_ON);
        if ours {
            self.taken = Some(now);
        }
        ours
    }
}

/// What to do with the little window that has just opened, which nobody can see yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Veiled {
    /// It is about the brightness, and the pill says so already.
    Close,
    /// The same, but the brightness stayed as it was: a key at one of the two ends. The pill has yet to say it.
    CloseAndSay,
    /// Something else, such as flight mode.
    Show,
}
/// `told`: how long ago the brightness has changed. `level` is in percent, `size` that of the window at 100 % scaling.
pub fn veiled(told: Option<Duration>, level: u8, size: (f32, f32)) -> Veiled {
    // Of the size that it has with a slider and nothing else.
    let slider = (160.0..=220.0).contains(&size.0) && (55.0..=67.0).contains(&size.1);
    if told.is_some_and(|t| t < TOGETHER) {
        Veiled::Close
    } else if slider && matches!(level, 0 | 100) {
        Veiled::CloseAndSay
    } else {
        Veiled::Show
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_brightness_stays_unseen() {
        let (slider, other) = ((192.0, 61.0), (260.0, 61.0));
        let ago = |ms| Some(Duration::from_millis(ms));
        assert_eq!(veiled(ago(20), 50, slider), Veiled::Close);
        assert_eq!(veiled(ago(20), 100, slider), Veiled::Close, "said already");
        for end in [0, 100] {
            assert_eq!(veiled(ago(5000), end, slider), Veiled::CloseAndSay);
            assert_eq!(veiled(None, end, other), Veiled::Show, "flight mode in full light");
        }
        assert_eq!(veiled(ago(5000), 50, slider), Veiled::Show);
        assert_eq!(veiled(None, 50, other), Veiled::Show);
    }
    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn whichever_comes_first() {
        let t = Instant::now();
        let mut b = Bubble::default();
        assert!(!b.volume(t) && b.window(at(t, 40)));
        let mut b = Bubble::default();
        assert!(!b.window(t) && b.volume(at(t, 40)));
    }
    /// A program that sets the volume by itself has no bubble, and the brightness has no volume.
    #[test]
    fn one_without_the_other() {
        let t = Instant::now();
        let mut b = Bubble::default();
        assert!(!b.volume(t) && !b.volume(at(t, 100)));
        assert!(!b.window(at(t, 2000)) && !b.window(at(t, 2100)));
    }
    #[test]
    fn a_gesture_that_goes_on() {
        let t = Instant::now();
        let mut b = Bubble::default();
        b.window(t);
        // Windows shows its window once, and the volume changes many times.
        assert!((0..20).all(|i| b.volume(at(t, 20 + i * 300))));
        // As loud as it gets: only the window comes back.
        assert!(b.window(at(t, 6500)));
        assert!(!b.window(at(t, 8500)), "that is something else");
    }
}
