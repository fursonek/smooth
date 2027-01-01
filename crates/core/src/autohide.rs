use std::time::{Duration, Instant};

/// Measure how long a revealed bar has been away from the pointer and unused.
#[derive(Default)]
pub struct Idle {
    since: Option<Instant>,
}

impl Idle {
    pub fn reset(&mut self) {
        self.since = None;
    }

    pub fn remaining(&mut self, now: Instant, delay: Duration) -> Duration {
        let since = *self.since.get_or_insert(now);
        delay.saturating_sub(now.saturating_duration_since(since))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_delay_keeps_immediate_hiding() {
        assert_eq!(Idle::default().remaining(Instant::now(), Duration::ZERO), Duration::ZERO);
    }

    #[test]
    fn returning_to_the_bar_restarts_the_delay() {
        let now = Instant::now();
        let delay = Duration::from_secs(2);
        let second = Duration::from_secs(1);
        let mut idle = Idle::default();
        assert_eq!(idle.remaining(now, delay), delay);
        assert_eq!(idle.remaining(now + second, delay), second);
        idle.reset();
        assert_eq!(idle.remaining(now + delay, delay), delay);
        assert_eq!(idle.remaining(now + 2 * delay, delay), Duration::ZERO);
    }
}
