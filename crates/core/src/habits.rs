//! What was chosen for what was typed, so that the same letters bring the same thing next time.
use crate::search::fold;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Pick {
    typed: String,
    what: String,
    times: u32,
    /// Unix seconds.
    last: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Habits {
    #[serde(default)]
    picks: Vec<Pick>,
}

/// More than anyone types in earnest; the ones not used for the longest go first.
const MOST: usize = 400;

/// Typed the same way whatever the capitals, accents and spaces.
fn plain(typed: &str) -> String {
    typed.split_whitespace().map(|w| w.chars().map(fold).collect::<String>()).collect::<Vec<_>>().join(" ")
}

impl Habits {
    /// `what` was chosen after `typed`.
    pub fn learn(&mut self, typed: &str, what: &str, now: i64) {
        let typed = plain(typed);
        if typed.is_empty() || what.is_empty() {
            return;
        }
        // A change of mind should not have to be repeated as often as the old habit was.
        for p in self.picks.iter_mut().filter(|p| p.typed == typed && p.what != what) {
            p.times = (p.times / 2).min(2);
        }
        self.picks.retain(|p| p.times > 0);
        match self.picks.iter_mut().find(|p| p.typed == typed && p.what == what) {
            Some(p) => (p.times, p.last) = (p.times.saturating_add(1), now),
            None => self.picks.push(Pick { typed, what: what.into(), times: 1, last: now }),
        }
        if self.picks.len() > MOST {
            self.picks.sort_by_key(|p| std::cmp::Reverse(p.last));
            self.picks.truncate(MOST);
        }
    }

    /// How much higher `what` belongs in the results for `typed`. Once is enough to win among names that match
    /// equally well; three times put it above a name that matches better. Half of it while the word is still
    /// being typed, or was typed further than before.
    pub fn lift(&self, typed: &str, what: &str) -> i32 {
        let typed = plain(typed);
        if typed.is_empty() {
            return 0;
        }
        // What was once chosen for exactly these letters says more than what was chosen for others.
        let exact = self.picks.iter().any(|p| p.typed == typed);
        let of = |p: &Pick| {
            let full = 120 + 90 * (p.times.clamp(1, 3) as i32 - 1);
            if p.typed == typed {
                full
            } else if !exact && (p.typed.starts_with(&typed) || typed.starts_with(&p.typed)) {
                full / 2
            } else {
                0
            }
        };
        self.picks.iter().filter(|p| p.what == what).map(of).max().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_was_chosen_comes_first_next_time() {
        let mut h = Habits::default();
        assert_eq!(h.lift("google", "chrome"), 0);
        h.learn("Google", "chrome", 1);
        assert_eq!((h.lift("google", "chrome"), h.lift("google", "drive")), (120, 0));
        // Fewer letters or more of them: probably the same wish, but less surely.
        assert_eq!((h.lift("goo", "chrome"), h.lift("google c", "chrome"), h.lift("gimp", "chrome")), (60, 60, 0));
        h.learn(" GOOGLE ", "chrome", 2);
        h.learn("google", "chrome", 3);
        h.learn("google", "chrome", 4);
        assert_eq!(h.lift("google", "chrome"), 300);
    }
    #[test]
    fn a_change_of_mind_wins_soon() {
        let mut h = Habits::default();
        (0..9).for_each(|t| h.learn("co", "code", t));
        h.learn("co", "comet", 10);
        assert!(h.lift("co", "code") > h.lift("co", "comet"));
        h.learn("co", "comet", 11);
        h.learn("co", "comet", 12);
        assert!(h.lift("co", "comet") > h.lift("co", "code"));
        // What was typed otherwise keeps its own answer.
        h.learn("cod", "code", 13);
        assert!(h.lift("cod", "code") > h.lift("cod", "comet"));
    }
    #[test]
    fn it_does_not_grow_without_end() {
        let mut h = Habits::default();
        (0..MOST as i64 + 50).for_each(|t| h.learn(&format!("q{t}"), "x", t));
        assert_eq!(h.picks.len(), MOST);
        assert_eq!((h.lift("q0", "x"), h.lift(&format!("q{}", MOST + 49), "x")), (0, 120));
        h.learn("", "x", 0);
        h.learn("  ", "x", 0);
        assert_eq!(h.picks.len(), MOST);
        // A file from before, or one written by hand.
        assert_eq!(serde_json::from_str::<Habits>("{}").unwrap(), Habits::default());
    }
}
