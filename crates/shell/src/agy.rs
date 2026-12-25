//! The CLI can time out while the local Codex snapshot is already available.
//! Keep the two refresh schedules independent. Do not turn a failed query into a zero.
use smooth_core::usage::Plan;

#[derive(Default)]
pub struct Poll {
    pub generation: u64,
    pub failures: u8,
    rows: Vec<Plan>,
}

impl Poll {
    pub fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.rows.clear();
        self.failures = 0;
    }

    pub fn combined(&self, others: Vec<Plan>) -> Vec<Plan> {
        self.rows.iter().cloned().chain(others).collect()
    }

    /// Return the delay in seconds. Only a valid read earns the normal five-minute interval.
    pub fn finish(&mut self, result: Option<Vec<Plan>>, accounts: &mut Vec<Plan>, now: i64) -> u64 {
        let delay = if let Some(rows) = result.filter(|rows| !rows.is_empty()) {
            self.rows = rows;
            self.failures = 0;
            self.rows.iter().flat_map(|p| &p.windows).map(|w| (w.resets_at - now + 2).clamp(15, 300) as u64).min().unwrap_or(300)
        } else {
            self.failures = self.failures.saturating_add(1);
            for p in &mut self.rows {
                p.windows.retain(|w| w.resets_at > now);
            }
            self.rows.retain(|p| !p.windows.is_empty() && now - p.seen < 1800);
            match self.failures {
                1 => 15,
                2 => 30,
                _ => 60,
            }
        };
        accounts.retain(|p| !p.id.starts_with("agy-"));
        accounts.splice(..0, self.rows.iter().cloned());
        delay
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::usage::Window;

    fn sample() -> Plan {
        let w = Window { label: String::new(), length: 18000, used: 57., resets_at: 1000 };
        Plan { id: "agy-Gemini".into(), windows: vec![w], seen: 100, ..Default::default() }
    }

    #[test]
    fn timeout_retries_and_recovers_without_losing_codex() {
        let mut poll = Poll::default();
        let codex = Plan { id: "magpie-Codex-A".into(), ..Default::default() };
        let mut all = vec![codex.clone()];
        assert_eq!(poll.finish(None, &mut all, 50), 15);
        assert_eq!(all.as_slice(), std::slice::from_ref(&codex));
        assert_eq!(poll.finish(Some(vec![]), &mut all, 65), 30);
        assert_eq!(poll.finish(Some(vec![sample()]), &mut all, 100), 300);
        assert_eq!(poll.failures, 0);
        assert_eq!(poll.combined(vec![codex.clone()]), all);
        assert_eq!(poll.finish(None, &mut all, 400), 15);
        assert_eq!(all, [sample(), codex.clone()]);
        poll.finish(None, &mut all, 1001);
        assert_eq!(all, [codex]);
        poll.reset();
        assert_eq!(poll.failures, 0);
        assert!(poll.combined(vec![]).is_empty());
    }
}
