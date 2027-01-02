//! Whether HyperGlass can be shown, and when to try again after it failed. No system calls, so it is tested anywhere.
use std::time::{Duration, Instant};

/// Pauses before HyperGlass is tried again. After the last one it stays off until the user chooses it anew.
const PAUSES: [Duration; 3] = [Duration::from_secs(5), Duration::from_secs(30), Duration::from_secs(120)];

#[derive(Default, Debug)]
pub struct Retry {
    failures: usize,
    until: Option<Instant>,
}

impl Retry {
    pub fn allows(&self, now: Instant) -> bool {
        self.failures == 0 || self.until.is_some_and(|t| now >= t)
    }
    /// Returns how long to wait before the next try; `None` if there is none.
    pub fn failed(&mut self, now: Instant) -> Option<Duration> {
        // Several windows fail for one cause, and count once.
        if !self.allows(now) {
            return None;
        }
        let pause = PAUSES.get(self.failures).copied();
        self.failures += 1;
        self.until = pause.map(|p| now + p);
        pause
    }
    /// Give up until `reset`: trying again would only cost the same.
    pub fn block(&mut self) {
        (self.failures, self.until) = (PAUSES.len() + 1, None);
    }
    pub fn reset(&mut self) {
        *self = Retry::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_longer_each_time_and_then_gives_up() {
        let (mut r, mut now) = (Retry::default(), Instant::now());
        for pause in PAUSES {
            assert!(r.allows(now));
            assert_eq!(r.failed(now), Some(pause));
            assert_eq!(r.failed(now), None, "a second window of the same failure");
            assert!(!r.allows(now));
            now += pause;
        }
        assert_eq!(r.failed(now), None);
        assert!(!r.allows(now + Duration::from_secs(3600)));
        r.reset();
        assert!(r.allows(now));
        r.block();
        assert!(!r.allows(now + Duration::from_secs(3600)));
    }
}
