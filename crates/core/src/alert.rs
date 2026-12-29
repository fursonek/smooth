//! Hysteresis state machine for meters that only appear during sustained high usage.

/// Thresholds and dwell durations for a sustained-threshold alert.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    /// Fraction above which the alert timer starts.
    pub high: f32,
    /// Fraction below which the recovery timer starts.
    pub low: f32,
    /// How long (ms) a reading must stay above `high` before showing.
    pub show_after: u64,
    /// How long (ms) a reading must stay below `low` before hiding.
    pub hide_after: u64,
}

impl Rule {
    /// Default memory rule: show after 10 s above 85%, hide after 30 s below 75%.
    pub const MEMORY: Self = Self { high: 0.85, low: 0.75, show_after: 10_000, hide_after: 30_000 };
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Alert {
    active: bool,
    since: Option<u64>,
}

impl Alert {
    pub const fn new() -> Self {
        Self { active: false, since: None }
    }
    pub fn visible(&self) -> bool {
        self.active
    }
    /// Advance at monotonic time `now` (ms). Missing readings (`None` or non-finite) neither start nor clear an alert.
    /// `hold` postpones dismissal while hovered or while the meter's panel is open. Returns whether visibility changed.
    pub fn update(&mut self, now: u64, sample: Option<f32>, hold: bool, rule: Rule) -> bool {
        let Some(v) = sample.filter(|v| v.is_finite()) else {
            self.since = None;
            return false;
        };
        if !self.active {
            if v > rule.high {
                let start = *self.since.get_or_insert(now);
                if now.saturating_sub(start) >= rule.show_after {
                    self.active = true;
                    self.since = None;
                    return true;
                }
            } else {
                self.since = None;
            }
            return false;
        }
        if hold || v >= rule.low {
            self.since = None;
            return false;
        }
        let start = *self.since.get_or_insert(now);
        if now.saturating_sub(start) >= rule.hide_after {
            self.active = false;
            self.since = None;
            return true;
        }
        false
    }
    pub fn reset(&mut self) {
        self.active = false;
        self.since = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: Rule = Rule::MEMORY;

    #[test]
    fn brief_spike_does_not_show() {
        let mut a = Alert::new();
        assert!(!a.update(0, Some(0.92), false, RULE));
        assert!(!a.update(2_000, Some(0.92), false, RULE));
        assert!(!a.update(9_999, Some(0.92), false, RULE));
        assert!(!a.update(10_000, Some(0.85), false, RULE));
        assert!(!a.visible());
    }

    #[test]
    fn sustained_high_shows_and_hysteresis_holds() {
        let mut a = Alert::new();
        assert!(!a.update(1_000, Some(0.86), false, RULE));
        assert!(!a.update(10_999, Some(0.90), false, RULE));
        assert!(a.update(11_000, Some(0.90), false, RULE));
        assert!(a.visible());

        // Oscillating inside the hysteresis band (75%..=85%) never dismisses.
        assert!(!a.update(20_000, Some(0.80), false, RULE));
        assert!(!a.update(60_000, Some(0.75), false, RULE));
        assert!(!a.update(90_000, Some(0.84), false, RULE));
        assert!(a.visible());

        // Dipping below 75% for less than 30 s does not dismiss, and bouncing back resets recovery.
        assert!(!a.update(100_000, Some(0.70), false, RULE));
        assert!(!a.update(129_999, Some(0.70), false, RULE));
        assert!(!a.update(130_000, Some(0.78), false, RULE));
        assert!(a.visible());

        // Sustained 30 s below 75% hides once.
        assert!(!a.update(140_000, Some(0.74), false, RULE));
        assert!(!a.update(169_999, Some(0.70), false, RULE));
        assert!(a.update(170_000, Some(0.70), false, RULE));
        assert!(!a.visible());
    }

    #[test]
    fn missing_samples_never_clear_or_trigger() {
        let mut a = Alert::new();
        assert!(!a.update(0, Some(0.90), false, RULE));
        assert!(!a.update(5_000, None, false, RULE));
        // Timer reset while readings stopped, so 10 s after start does not fire.
        assert!(!a.update(10_000, Some(0.90), false, RULE));
        assert!(!a.visible());
        assert!(a.update(20_000, Some(0.90), false, RULE));
        assert!(a.visible());

        // While active, missing and non-finite readings never dismiss even after long gaps.
        assert!(!a.update(21_000, Some(0.50), false, RULE));
        assert!(!a.update(50_000, None, false, RULE));
        assert!(!a.update(120_000, Some(f32::NAN), false, RULE));
        assert!(!a.update(200_000, Some(0.50), false, RULE));
        assert!(a.visible());
        // Fresh sustained recovery still works once readings resume.
        assert!(a.update(230_000, Some(0.50), false, RULE));
        assert!(!a.visible());
    }

    #[test]
    fn hold_postpones_dismissal() {
        let mut a = Alert::new();
        assert!(!a.update(0, Some(0.95), false, RULE));
        assert!(a.update(10_000, Some(0.95), false, RULE));

        assert!(!a.update(20_000, Some(0.40), false, RULE));
        // Hovering clears the recovery timer.
        assert!(!a.update(45_000, Some(0.40), true, RULE));
        assert!(!a.update(70_000, Some(0.40), false, RULE));
        assert!(a.visible());
        assert!(!a.update(99_999, Some(0.40), false, RULE));
        assert!(a.update(100_000, Some(0.40), false, RULE));
        assert!(!a.visible());
    }

    #[test]
    fn reset_clears_active_state() {
        let mut a = Alert::new();
        a.update(0, Some(0.95), false, RULE);
        a.update(10_000, Some(0.95), false, RULE);
        assert!(a.visible());
        a.reset();
        assert!(!a.visible());
    }
}
