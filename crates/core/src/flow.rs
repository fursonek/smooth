//! How fast bytes go through a network adapter that only counts them.

/// What an adapter has counted so far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Count {
    /// Which adapter it is. Each has counted since it was started, so two of them cannot be compared.
    pub adapter: u32,
    pub down: u64,
    pub up: u64,
}

#[derive(Default)]
pub struct Flow {
    last: Option<Count>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub down: f64,
    pub up: f64,
    pub down_bytes: u64,
    pub up_bytes: u64,
}
impl Flow {
    /// Byte deltas and their rates since the last look. `None` when there is no network.
    pub fn sample(&mut self, now: Option<Count>, secs: f64) -> Sample {
        let last = std::mem::replace(&mut self.last, now);
        let (Some(a), Some(b)) = (last, now) else { return Sample::default() };
        if a.adapter != b.adapter {
            return Sample::default();
        }
        let secs = secs.max(0.001);
        // An adapter that was started again counts from the beginning.
        let (down_bytes, up_bytes) = (b.down.saturating_sub(a.down), b.up.saturating_sub(a.up));
        Sample { down: down_bytes as f64 / secs, up: up_bytes as f64 / secs, down_bytes, up_bytes }
    }

    /// Bytes per second down and up, `secs` after the last time it was asked.
    pub fn speed(&mut self, now: Option<Count>, secs: f64) -> (f64, f64) {
        let sample = self.sample(now, secs);
        (sample.down, sample.up)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn count(adapter: u32, down: u64, up: u64) -> Option<Count> {
        Some(Count { adapter, down, up })
    }
    #[test]
    fn bytes_between_two_looks() {
        let mut f = Flow::default();
        assert_eq!(f.speed(count(1, 5_000_000, 700), 2.0), (0.0, 0.0), "nothing to compare with yet");
        assert_eq!(f.speed(count(1, 5_003_000, 900), 2.0), (1500.0, 100.0));
        assert_eq!(f.speed(count(1, 10, 10), 2.0), (0.0, 0.0), "started again");
    }
    #[test]
    fn samples_bytes_for_history_as_well_as_speed() {
        let mut f = Flow::default();
        assert_eq!(f.sample(count(1, 500, 60), 2.0), Sample::default());
        assert_eq!(f.sample(count(1, 1500, 160), 2.0), Sample { down: 500.0, up: 50.0, down_bytes: 1000, up_bytes: 100 });
        assert_eq!(f.sample(count(2, 9000, 500), 2.0), Sample::default(), "a different adapter starts a new baseline");
        assert_eq!(f.sample(count(2, 100, 25), 2.0), Sample::default(), "a reset counter does not become negative traffic");
    }
    #[test]
    fn no_spike_after_the_network_was_away_or_another_took_over() {
        let mut f = Flow::default();
        f.speed(count(1, 5_000_000_000, 700), 1.0);
        assert_eq!(f.speed(None, 1.0), (0.0, 0.0));
        assert_eq!(f.speed(count(1, 5_000_001_000, 700), 1.0), (0.0, 0.0), "back again");
        assert_eq!(f.speed(count(1, 5_000_002_000, 700), 1.0), (1000.0, 0.0));
        assert_eq!(f.speed(count(2, 9_000_000_000, 700), 1.0), (0.0, 0.0), "from the cable to Wi-Fi");
        assert_eq!(f.speed(count(2, 9_000_000_500, 700), 1.0), (500.0, 0.0));
    }
}
