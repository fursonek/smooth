//! The touchpad gestures of Windows that belong to Smooth. Windows recognises them itself and tells nobody, but it can
//! press a key for a gesture. So those that have a counterpart here are set to keys that the keyboard hook waits for.
use serde::{Deserialize, Serialize};

/// F21 to F24: hardly any keyboard has them, and Windows takes no key without a place on one.
pub const SEARCH: u16 = 0x84;
pub const NOTES: u16 = 0x85;
pub const BACK: u16 = 0x86;
pub const NEXT: u16 = 0x87;

/// How many values Windows keeps for one number of fingers.
const EACH: usize = 12;
pub const COUNT: usize = 2 * EACH;
/// The name of each value in the registry, and its number in the memory of Explorer. In this order the code below counts:
/// the tap, what it does if that is chosen freely, and its keys; the set of swipes, and what each does, with its keys.
/// Explorer has another order for four fingers than for three.
pub const VALUES: [(&str, u32); COUNT] = [
    ("ThreeFingerTapEnabled", 0x0F),
    ("CustomThreeFingerTap", 0x24),
    ("CustomThreeFingerTapKeyParams", 0x25),
    ("ThreeFingerSlideEnabled", 0x11),
    ("ThreeFingerLeft", 0x14),
    ("ThreeFingerLeftKeyParams", 0x15),
    ("ThreeFingerUp", 0x16),
    ("ThreeFingerUpKeyParams", 0x17),
    ("ThreeFingerRight", 0x18),
    ("ThreeFingerRightKeyParams", 0x19),
    ("ThreeFingerDown", 0x1A),
    ("ThreeFingerDownKeyParams", 0x1B),
    ("FourFingerTapEnabled", 0x10),
    ("CustomFourFingerTap", 0x26),
    ("CustomFourFingerTapKeyParams", 0x27),
    ("FourFingerSlideEnabled", 0x12),
    ("FourFingerLeft", 0x1C),
    ("FourFingerLeftKeyParams", 0x1D),
    ("FourFingerUp", 0x20),
    ("FourFingerUpKeyParams", 0x21),
    ("FourFingerRight", 0x1E),
    ("FourFingerRightKeyParams", 0x1F),
    ("FourFingerDown", 0x22),
    ("FourFingerDownKeyParams", 0x23),
];
/// `None`: not there, or not ours.
pub type Values = [Option<u32>; COUNT];

const TAP: usize = 0;
const SWIPES: usize = 3;
const DIRECTIONS: [usize; 4] = [4, 6, 8, 10];

/// Chosen freely: the values after this one say what. For a swipe also: a key.
const CUSTOM: u32 = 0xFFFF;
const TAP_SEARCH: u32 = 1;
const TAP_NOTES: u32 = 2;
const TAP_KEY: u32 = 7;
const SWITCH_APPS: u32 = 1;
const TASK_VIEW: u32 = 2;
const DESKTOP: u32 = 3;
const SWITCH_DESKTOPS: u32 = 4;

/// What Smooth answers. A gesture goes with the shortcut for the same thing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Want {
    pub search: bool,
    pub notes: bool,
    pub switch: bool,
}

/// What Windows has to be told, given what it goes by now. All `None` when no gesture is ours.
pub fn plan(now: &[u32; COUNT], want: Want) -> Values {
    let mut out = Values::default();
    for f in [0, EACH] {
        let key = match if now[f + TAP] == CUSTOM { now[f + TAP + 1] } else { now[f + TAP] } {
            TAP_SEARCH if want.search => Some(SEARCH),
            TAP_NOTES if want.notes => Some(NOTES),
            _ => None,
        };
        if let Some(k) = key {
            out[f + TAP] = Some(CUSTOM);
            out[f + TAP + 1] = Some(TAP_KEY);
            out[f + TAP + 2] = Some(press(k));
        }
        let does = match now[f + SWIPES] {
            1 => [SWITCH_APPS, TASK_VIEW, SWITCH_APPS, DESKTOP],
            2 => [SWITCH_DESKTOPS, TASK_VIEW, SWITCH_DESKTOPS, DESKTOP],
            CUSTOM => DIRECTIONS.map(|d| now[f + d]),
            _ => continue,
        };
        if want.switch && does.contains(&SWITCH_APPS) {
            out[f + SWIPES] = Some(CUSTOM);
            for (i, d) in DIRECTIONS.into_iter().enumerate() {
                let ours = does[i] == SWITCH_APPS;
                out[f + d] = Some(if ours { CUSTOM } else { does[i] });
                if ours {
                    out[f + d + 1] = Some(press(if i == 0 { BACK } else { NEXT }));
                }
            }
        }
    }
    out
}
/// The key is in the upper half, what is held with it in the lower.
fn press(key: u16) -> u32 {
    (key as u32) << 16
}

/// What was there before us. It is written down before anything is changed, so that it can always be put back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub user: Values,
    pub ours: Values,
}
impl Saved {
    /// What the user wants, going by what is there now. Whatever is neither from us nor from before was chosen in the
    /// settings of Windows in the meantime, and stays.
    pub fn back(&self, now: &Values) -> Values {
        let mut out: Values = std::array::from_fn(|i| if self.ours[i].is_some() && now[i] == self.ours[i] { self.user[i] } else { now[i] });
        for f in [0, EACH] {
            for (set, parts) in [(f + TAP, f + TAP + 1..f + SWIPES), (f + SWIPES, f + SWIPES + 1..f + EACH)] {
                let chosen = parts.clone().any(|i| self.ours[i].is_some() && now[i] != self.ours[i] && now[i] != self.user[i]);
                if chosen && self.ours[set].is_some() && now[set] == self.ours[set] && self.user[set] != Some(CUSTOM) {
                    // One part of a ready-made set was changed. To Windows it already was a free choice, so only the part tells.
                    // The others go on doing what they did in that set.
                    out[set] = Some(CUSTOM);
                    for d in DIRECTIONS.map(|d| f + d).into_iter().filter(|d| parts.contains(d) && now[*d] == self.ours[*d]) {
                        out[d] = if self.ours[d] == Some(CUSTOM) { Some(SWITCH_APPS) } else { self.ours[d] };
                    }
                }
            }
        }
        out
    }
}

/// How far the fingers go from one window to the next, as a part of the width of the touchpad.
const STEP: f32 = 0.12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    /// To the next window; `true` goes backwards.
    Step(bool),
    Lift,
}

/// Follows a swipe after Windows has recognised it.
#[derive(Debug, Default)]
pub struct Swipe {
    /// Contacts still to come. Some touchpads report all fingers at once, others one by one.
    missing: u32,
    down: u32,
    sum: f32,
    /// How many there were last, and the middle between them.
    last: (u32, f32),
    moved: f32,
}
impl Swipe {
    /// One report: how many contacts it begins with, 0 when it goes on with the last one, and for each whether it touches and
    /// how far to the right it is, from 0 to 1.
    pub fn report(&mut self, count: u32, contacts: impl IntoIterator<Item = (bool, f32)>) -> Option<Move> {
        if count > 0 {
            (self.missing, self.down, self.sum) = (count, 0, 0.0);
        }
        if self.missing == 0 {
            // Came in halfway.
            return None;
        }
        for (touches, x) in contacts.into_iter().take(self.missing as usize) {
            self.missing -= 1;
            if touches {
                self.down += 1;
                self.sum += x;
            }
        }
        if self.missing > 0 {
            return None;
        }
        if self.down == 0 {
            return Some(Move::Lift);
        }
        let x = self.sum / self.down as f32;
        // With a thumb more or a finger less the middle is somewhere else, and nobody has moved.
        let (fingers, before) = std::mem::replace(&mut self.last, (self.down, x));
        if fingers == self.down && fingers >= 3 {
            self.moved += x - before;
        }
        (self.moved.abs() >= STEP).then(|| {
            let back = self.moved < 0.0;
            self.moved -= STEP.copysign(self.moved);
            Move::Step(back)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: Want = Want { search: true, notes: true, switch: true };
    /// What Explorer goes by when nothing was ever chosen.
    const FRESH: [u32; COUNT] = [1, 1, 0, 1, 1, 0, 2, 0, 1, 0, 3, 0, 2, 2, 0, 2, 4, 0, 2, 0, 4, 0, 3, 0];
    fn with(changes: &[(usize, u32)]) -> [u32; COUNT] {
        let mut v = FRESH;
        changes.iter().for_each(|(i, x)| v[*i] = *x);
        v
    }
    /// The registry after we have written to it.
    fn written(user: &Values, ours: &Values) -> Values {
        std::array::from_fn(|i| ours[i].or(user[i]))
    }

    #[test]
    fn the_gestures_windows_comes_with() {
        let p = plan(&FRESH, ALL);
        assert_eq!(p[..3], [Some(CUSTOM), Some(TAP_KEY), Some(0x84_0000)]);
        assert_eq!(p[3..12], [Some(CUSTOM), Some(CUSTOM), Some(0x86_0000), Some(TASK_VIEW), None, Some(CUSTOM), Some(0x87_0000), Some(DESKTOP), None]);
        assert_eq!(p[12..15], [Some(CUSTOM), Some(TAP_KEY), Some(0x85_0000)]);
        assert_eq!(p[15..], [None; 9], "desktops stay with Windows");
    }
    #[test]
    fn what_is_not_ours_stays() {
        assert_eq!(plan(&FRESH, Want::default()), Values::default());
        // Play and pause, the middle button, sound, nothing.
        assert_eq!(plan(&with(&[(0, 3), (3, 3), (12, 4), (15, 0)]), ALL), Values::default());
        let p = plan(&FRESH, Want { notes: true, ..Want::default() });
        assert_eq!((p[0], p[3], p[12]), (None, None, Some(CUSTOM)));
    }
    #[test]
    fn free_choices() {
        // Up switches apps, left presses a key of the user's.
        let p = plan(&with(&[(0, CUSTOM), (1, TAP_NOTES), (3, CUSTOM), (4, CUSTOM), (5, 0x41_0001), (6, 1), (8, 12)]), ALL);
        assert_eq!(p[2], Some(0x85_0000));
        assert_eq!(p[4..10], [Some(CUSTOM), None, Some(CUSTOM), Some(0x87_0000), Some(12), None]);
        assert_eq!(plan(&with(&[(0, CUSTOM), (1, TAP_KEY), (3, CUSTOM), (4, 4), (8, 4), (12, 0)]), ALL), Values::default());
    }
    #[test]
    fn everything_comes_back() {
        let mut user = Values::default();
        (user[0], user[7]) = (Some(2), Some(0x9_0010));
        let s = Saved { user, ours: plan(&with(&[(0, 2)]), ALL) };
        assert_eq!(s.back(&written(&user, &s.ours)), user);
        assert_eq!(s.back(&user), user);
        // Ended in the middle of writing.
        for n in 0..COUNT {
            let half = std::array::from_fn(|i| if i < n { s.ours[i].or(user[i]) } else { user[i] });
            assert_eq!(s.back(&half), user, "after {n}");
        }
    }
    #[test]
    fn what_was_chosen_in_the_meantime_stays() {
        let user = Values::default();
        let s = Saved { user, ours: plan(&FRESH, ALL) };
        let mut now = written(&user, &s.ours);
        (now[0], now[3]) = (Some(3), Some(2));
        let mut want = user;
        (want[0], want[3]) = (Some(3), Some(2));
        assert_eq!(s.back(&now), want);
        // Only one direction, and only what the tap does.
        let mut now = written(&user, &s.ours);
        (now[10], now[13]) = (Some(13), Some(4));
        let back = s.back(&now);
        assert_eq!(back[3..12], [Some(CUSTOM), Some(SWITCH_APPS), None, Some(TASK_VIEW), None, Some(SWITCH_APPS), None, Some(13), None]);
        assert_eq!(back[12..15], [Some(CUSTOM), Some(4), None]);
        assert_eq!(back[..3], [None; 3]);
    }

    fn all(s: &mut Swipe, x: f32) -> Option<Move> {
        s.report(3, [(true, x - 0.1), (true, x), (true, x + 0.1), (true, 0.9)])
    }
    #[test]
    fn a_swipe_goes_from_window_to_window() {
        let mut s = Swipe::default();
        assert_eq!(all(&mut s, 0.4), None);
        assert_eq!(all(&mut s, 0.5), None);
        assert_eq!(all(&mut s, 0.53), Some(Move::Step(false)));
        assert_eq!(all(&mut s, 0.53), None);
        assert_eq!(all(&mut s, 0.39), Some(Move::Step(true)));
        // The fingers leave one after the other.
        assert_eq!(s.report(3, [(true, 0.3), (true, 0.4), (false, 0.5)]), None);
        assert_eq!(s.report(1, [(true, 0.1)]), None);
        assert_eq!(s.report(1, [(false, 0.1)]), Some(Move::Lift));
    }
    /// The middle of the fingers on a real touchpad, where a thumb came down for a while.
    #[test]
    fn a_thumb_that_comes_and_goes() {
        let mut s = Swipe::default();
        let recorded = [(3, 0.452), (4, 0.581), (4, 0.487), (4, 0.466), (4, 0.481), (3, 0.319), (3, 0.377), (3, 0.436), (3, 0.506), (3, 0.539), (3, 0.477), (3, 0.405), (4, 0.527), (4, 0.473)];
        let steps: Vec<_> = recorded.into_iter().filter_map(|(n, x)| s.report(n, vec![(true, x); n as usize])).collect();
        assert_eq!(steps, [Move::Step(false), Move::Step(true)]);
    }
    #[test]
    fn fingers_that_are_reported_one_by_one() {
        let mut s = Swipe::default();
        assert_eq!(s.report(0, [(true, 0.9)]), None, "came in halfway");
        let mut frame = |x: f32, touches: bool| {
            assert_eq!(s.report(3, [(touches, x - 0.1)]), None);
            assert_eq!(s.report(0, [(touches, x)]), None);
            s.report(0, [(touches, x + 0.1)])
        };
        assert_eq!(frame(0.6, true), None);
        assert_eq!(frame(0.45, true), Some(Move::Step(true)));
        assert_eq!(frame(0.45, false), Some(Move::Lift));
    }
}
