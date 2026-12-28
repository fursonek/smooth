//! What is opened from search, and how often, so that it comes sooner the next time.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// After this many seconds without use, what was counted is worth half.
const HALF: f64 = 14.0 * 86400.0;
/// What a habit is worth at most. The kinds of matches in `search::score` lie further apart, so it decides between
/// similar ones, and a poor match never passes a good one.
pub const MOST: i32 = 60;
/// How many uses, all of them just now, are worth half of that.
const SOME: f64 = 3.0;
/// More than anybody gets to by using something, so that a number from a damaged file fades like the others.
const HEAVY: f64 = 100.0;
/// How many things are remembered.
const ROOM: usize = 300;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habits {
    /// What was opened → how much that weighed when it was last used, and when that was, in seconds.
    opened: BTreeMap<String, (f64, i64)>,
}

/// What is left of a weight. A clock that was set back makes no difference to speak of, and a date far in the future is
/// as wrong as one far in the past.
fn left((weight, at): (f64, i64), now: i64) -> f64 {
    let weight = if weight > 0.0 { weight.min(HEAVY) } else { 0.0 };
    weight * 0.5f64.powf(now.abs_diff(at) as f64 / HALF)
}

impl Habits {
    pub fn is_empty(&self) -> bool {
        self.opened.is_empty()
    }
    pub fn clear(&mut self) {
        self.opened.clear();
    }
    pub fn used(&mut self, key: &str, now: i64) {
        let before = self.opened.remove(key).map_or(0.0, |u| left(u, now));
        if self.opened.len() >= ROOM {
            // The weakest go before the new one comes in, or it could be the weakest itself and never get anywhere.
            let mut all: Vec<_> = self.opened.iter().map(|(k, u)| (left(*u, now), k.clone())).collect();
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, k) in &all[ROOM - 1..] {
                self.opened.remove(k);
            }
        }
        self.opened.insert(key.into(), (before + 1.0, now));
    }
    /// What to add to the score of a match. The first uses count most.
    pub fn boost(&self, key: &str, now: i64) -> i32 {
        let w = self.opened.get(key).map_or(0.0, |u| left(*u, now));
        (MOST as f64 * w / (w + SOME)).round() as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_798_000_000;
    const DAY: i64 = 86400;
    fn after(uses: usize) -> Habits {
        let mut h = Habits::default();
        (0..uses).for_each(|_| h.used("a", NOW));
        h
    }
    fn with(weight: f64, at: i64) -> Habits {
        Habits { opened: [("a".to_string(), (weight, at))].into() }
    }

    #[test]
    fn a_habit_fades_when_it_is_not_kept() {
        let h = after(3);
        assert_eq!((h.boost("a", NOW), h.boost("b", NOW)), (30, 0));
        assert_eq!(h.boost("a", NOW + 14 * DAY), 20);
        assert_eq!(h.boost("a", NOW + 365 * DAY), 0);
        let mut h = after(1);
        h.used("a", NOW + 14 * DAY);
        assert_eq!(h, with(1.5, NOW + 14 * DAY));
    }
    #[test]
    fn the_first_uses_count_most_and_there_is_a_limit() {
        let b: Vec<i32> = (0..10).map(|n| after(n).boost("a", NOW)).collect();
        assert_eq!(b[..4], [0, 15, 24, 30]);
        assert!(b.windows(3).all(|w| w[0] < w[1] && w[1] < w[2] && w[2] - w[1] <= w[1] - w[0]), "{b:?}");
        assert!((50..=MOST).contains(&after(5000).boost("a", NOW)));
    }
    #[test]
    fn often_once_gives_way_to_now_and_then_lately() {
        let mut h = after(4);
        [40, 42, 44].iter().for_each(|d| h.used("b", NOW + d * DAY));
        assert!(h.boost("b", NOW + 45 * DAY) > h.boost("a", NOW + 45 * DAY));
    }
    #[test]
    fn a_clock_set_back_does_no_harm() {
        let mut h = after(3);
        assert_eq!(h.boost("a", NOW - 3600), 30);
        h.used("a", NOW - 3600);
        assert_eq!(h.boost("a", NOW - 3600), 34);
        // Written while the clock was years ahead: worth nothing, instead of staying first for years.
        assert_eq!(with(20.0, NOW + 4000 * DAY).boost("a", NOW), 0);
    }
    #[test]
    fn damaged_numbers_do_no_harm() {
        for w in [f64::NAN, f64::NEG_INFINITY, -1.0, -1e300, 0.0, f64::INFINITY, 1e300, f64::MIN_POSITIVE] {
            for at in [NOW, 0, i64::MIN, i64::MAX] {
                for now in [NOW, i64::MIN, i64::MAX] {
                    let mut h = with(w, at);
                    assert!((0..=MOST).contains(&h.boost("a", now)), "{w} {at} {now}");
                    h.used("a", now);
                    assert!((15..=MOST).contains(&h.boost("a", now)), "{w} {at} {now}");
                    assert!(h.opened["a"].0.is_finite());
                }
            }
        }
        // It fades like everything else.
        assert_eq!(with(1e300, NOW).boost("a", NOW + 365 * DAY), 0);
    }
    #[test]
    fn the_weakest_make_room() {
        let mut h = Habits::default();
        for n in 0..ROOM + 50 {
            h.used(&n.to_string(), NOW + n as i64);
            h.used("kept", NOW + n as i64);
        }
        assert_eq!(h.opened.len(), ROOM);
        assert!(h.boost("kept", NOW) > 50 && h.boost("50", NOW) == 0 && h.boost("51", NOW) > 0);
        // Even when everything else is used more.
        let mut h = Habits { opened: (0..ROOM + 5).map(|n| (n.to_string(), (9.0, NOW))).collect() };
        h.used("new", NOW);
        assert_eq!((h.opened.len(), h.boost("new", NOW)), (ROOM, 15));
    }
    #[test]
    fn it_is_kept_and_can_be_forgotten() {
        let mut h = after(2);
        h.used(r"C:\Łódź\a.txt", NOW + DAY);
        let text = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<Habits>(&text).unwrap(), h);
        assert_eq!(serde_json::from_str::<Habits>("{}").unwrap(), Habits::default());
        h.clear();
        assert!(h.is_empty() && h.boost("a", NOW) == 0);
    }
}
