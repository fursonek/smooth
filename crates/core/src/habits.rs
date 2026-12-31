//! Time-decayed frecency with soft prefix matching for search results.
use crate::search::plain;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Pick {
    typed: String,
    what: String,
    #[serde(default)]
    times: u32,
    /// Decayed frequency weight as of `last`.
    #[serde(default)]
    weight: f64,
    /// Unix seconds.
    last: i64,
}

impl Pick {
    /// Current decayed weight at `now`, migrating legacy entries that only stored `times`.
    fn decayed(&self, now: i64) -> f64 {
        let base = if self.weight > 0.0 { self.weight } else { self.times as f64 };
        let dt = now.saturating_sub(self.last).max(0) as f64;
        base * 0.5_f64.powf(dt / HALF_LIFE_SECS)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habits {
    picks: Vec<Pick>,
}

/// More than anyone types in earnest; the weakest decayed entries go first.
const MOST: usize = 400;
/// Nobody types more to find an app, and nothing that can be found has a longer name of its own.
const LONGEST: usize = 260;
/// 14-day half-life balances recent habits against steady preferences.
const HALF_LIFE_SECS: f64 = 14.0 * 86_400.0;
/// Gentle competitive dampening on rivals for the exact same query so one misclick does not wipe a habit.
const RIVAL_DECAY: f64 = 0.75;
/// Drop entries whose decayed weight has effectively vanished.
const PRUNE_WEIGHT: f64 = 0.05;
/// Saturation ceiling and half-saturation point calibrated against `search::score` tiers (80..1040).
const MAX_LIFT: f64 = 360.0;
const HALF_SATURATION: f64 = 1.6;
const PRIOR_WEIGHT: f64 = 0.20;

/// Typed the same way whatever the capitals, accents and spaces.
fn same(typed: &str) -> String {
    typed.split_whitespace().map(plain).collect::<Vec<_>>().join(" ")
}

/// Query generalization kernel: exact match, prefix of a remembered query, or continuation beyond one.
fn kernel(q: &str, p: &str) -> f64 {
    if q == p {
        return 1.0;
    }
    let (q_len, p_len) = (q.chars().count() as f64, p.chars().count() as f64);
    if p.starts_with(q) {
        0.85 * (q_len / p_len)
    } else if q.starts_with(p) {
        // A shorter, less specific query should still help when nothing exact exists, without overriding an exact choice.
        0.30 * (p_len / q_len).powi(2)
    } else {
        0.0
    }
}

impl Habits {
    /// `what` was chosen after `typed` at `now` (Unix seconds).
    pub fn learn(&mut self, typed: &str, what: &str, now: i64) {
        let typed = same(typed);
        if typed.is_empty() || what.is_empty() || typed.len().max(what.len()) > LONGEST {
            return;
        }
        // Dampen rivals for the exact same query gradually rather than resetting them on one misclick.
        for p in self.picks.iter_mut().filter(|p| p.typed == typed && p.what != what) {
            p.weight = p.decayed(now) * RIVAL_DECAY;
            p.last = now;
        }
        self.picks.retain(|p| p.decayed(now) >= PRUNE_WEIGHT);
        match self.picks.iter_mut().find(|p| p.typed == typed && p.what == what) {
            Some(p) => {
                p.weight = p.decayed(now) + 1.0;
                p.times = p.times.saturating_add(1);
                p.last = now;
            }
            None => self.picks.push(Pick { typed, what: what.into(), times: 1, weight: 1.0, last: now }),
        }
        if self.picks.len() > MOST {
            self.picks.sort_by(|a, b| b.decayed(now).total_cmp(&a.decayed(now)).then_with(|| b.last.cmp(&a.last)));
            self.picks.truncate(MOST);
        }
    }

    /// Bounded frecency lifts for `typed` at `now` (Unix seconds), combining query-specific affinity and global item prior.
    pub fn lifts(&self, typed: &str, now: i64) -> HashMap<&str, i32> {
        let typed = same(typed);
        if typed.is_empty() {
            return HashMap::new();
        }
        // Per target item: (best query-conditional affinity, total decayed global usage).
        let mut items: HashMap<&str, (f64, f64)> = HashMap::new();
        for p in &self.picks {
            let w = p.decayed(now);
            if w < PRUNE_WEIGHT {
                continue;
            }
            let entry = items.entry(p.what.as_str()).or_insert((0.0, 0.0));
            entry.1 += w;
            let k = kernel(&typed, &p.typed);
            if k > 0.0 {
                entry.0 = entry.0.max(w * k);
            }
        }
        items
            .into_iter()
            .filter_map(|(what, (affinity, global))| {
                if affinity <= 0.0 {
                    return None;
                }
                let evidence = affinity + PRIOR_WEIGHT * (1.0 + global).ln();
                let lift = (MAX_LIFT * (evidence / (evidence + HALF_SATURATION))).round() as i32;
                (lift > 0).then_some((what, lift))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DAY: i64 = 86_400;

    fn lift(h: &Habits, typed: &str, what: &str, now: i64) -> i32 {
        h.lifts(typed, now).get(what).copied().unwrap_or(0)
    }

    #[test]
    fn what_was_chosen_comes_first_next_time() {
        let mut h = Habits::default();
        assert_eq!(lift(&h, "google", "chrome", 10), 0);
        h.learn("Google", "chrome", 10);
        assert_eq!(lift(&h, "google", "drive", 10), 0);
        let exact = lift(&h, "google", "chrome", 10);
        let prefix = lift(&h, "goo", "chrome", 10);
        let extended = lift(&h, "google c", "chrome", 10);
        assert!(exact > prefix && prefix > 0);
        assert!(extended > 0 && lift(&h, "gimp", "chrome", 10) == 0);
        (11..14).for_each(|t| h.learn(" GOOGLE ", "chrome", t));
        assert!(lift(&h, "google", "chrome", 14) > exact);
    }

    #[test]
    fn prefix_boost_survives_a_stray_exact_click() {
        let mut h = Habits::default();
        (1..=3).for_each(|t| h.learn("tele", "telegram", t));
        // A single accidental click on "tel" should not zero out strong "tele" -> "telegram" evidence.
        h.learn("tel", "telnet", 4);
        assert!(lift(&h, "tel", "telegram", 5) > lift(&h, "tel", "telnet", 5));
    }

    #[test]
    fn a_change_of_mind_wins_soon() {
        let mut h = Habits::default();
        (0..9).for_each(|t| h.learn("co", "code", t));
        // One accidental click does not immediately erase an established habit.
        h.learn("co", "comet", 10);
        assert!(lift(&h, "co", "code", 10) > lift(&h, "co", "comet", 10));
        // Repeating the new choice overtakes the dampened rival within a few picks.
        (11..=13).for_each(|t| h.learn("co", "comet", t));
        assert!(lift(&h, "co", "comet", 14) > lift(&h, "co", "code", 14));
        // Other queries keep their own learned preference.
        h.learn("cod", "code", 14);
        assert!(lift(&h, "cod", "code", 14) > lift(&h, "cod", "comet", 14));
    }

    #[test]
    fn time_decay_favors_recent_habits() {
        let mut h = Habits::default();
        (0..4).for_each(|t| h.learn("te", "teams", t));
        // Four weeks (two half-lives) later, "teams" has decayed to ~1.0; two picks of "telegram" overtake it.
        let later = 28 * DAY;
        h.learn("te", "telegram", later);
        h.learn("te", "telegram", later + 1);
        assert!(lift(&h, "te", "telegram", later + 2) > lift(&h, "te", "teams", later + 2));
        // After ~70 days a single-click habit decays below PRUNE_WEIGHT and is pruned on the next learn.
        h.learn("old", "legacy", 0);
        h.learn("new", "fresh", 70 * DAY);
        assert_eq!(lift(&h, "old", "legacy", 70 * DAY), 0);
    }

    #[test]
    fn lift_is_bounded_and_backwards_compatible() {
        let mut h = Habits::default();
        for t in 0..500 {
            h.learn("tel", "telegram", t);
        }
        let max_b = lift(&h, "tel", "telegram", 500);
        assert!(max_b > 340 && max_b <= MAX_LIFT as i32);

        // Legacy JSON without `weight` field deserializes and migrates cleanly.
        let legacy = r#"{"picks":[{"typed":"tele","what":"telegram","times":3,"last":1000}]}"#;
        let parsed: Habits = serde_json::from_str(legacy).unwrap();
        assert!(lift(&parsed, "tel", "telegram", 1000) > 150);
    }

    #[test]
    fn it_does_not_grow_without_end() {
        let mut h = Habits::default();
        (0..MOST as i64 + 50).for_each(|t| h.learn(&format!("q{t}"), "x", t * 10));
        assert_eq!(lift(&h, "q0", "x", 5000), 0);
        assert!(lift(&h, &format!("q{}", MOST + 49), "x", 5000) > 0);
        for typed in ["", "  ", &"q".repeat(LONGEST + 1)] {
            h.learn(typed, "x", 9999);
        }
        assert_eq!(h.picks.len(), MOST);
        assert!(h.picks.iter().all(|p| p.last < 9999));
    }
}
