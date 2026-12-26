//! One switch for all microphones. A call may listen to any of them, so it is only quiet when none is on.

/// `None` without a microphone.
pub fn muted(all: &[(String, bool)]) -> Option<bool> {
    (!all.is_empty()).then(|| all.iter().all(|m| m.1))
}

/// Remembers which ones it switched off: those that were off before stay off.
#[derive(Default)]
pub struct Mics {
    ours: Vec<String>,
}
impl Mics {
    /// The ones to switch, given all of them and whether each is muted.
    pub fn set(&mut self, all: &[(String, bool)], mute: bool) -> Vec<String> {
        let other = |m: &&(String, bool)| m.1 != mute;
        if mute {
            let list: Vec<String> = all.iter().filter(other).map(|m| m.0.clone()).collect();
            self.ours.extend(list.iter().cloned());
            return list;
        }
        let ours = std::mem::take(&mut self.ours);
        let off: Vec<String> = all.iter().filter(other).map(|m| m.0.clone()).collect();
        let mine: Vec<String> = off.iter().filter(|m| ours.contains(m)).cloned().collect();
        // Muted by somebody else: then all of them are meant.
        if mine.is_empty() {
            off
        } else {
            mine
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all(v: &[(&str, bool)]) -> Vec<(String, bool)> {
        v.iter().map(|(n, m)| (n.to_string(), *m)).collect()
    }
    #[test]
    fn quiet_only_when_none_is_on() {
        assert_eq!(muted(&[]), None);
        assert_eq!(muted(&all(&[("a", true), ("b", false)])), Some(false));
        assert_eq!(muted(&all(&[("a", true), ("b", true)])), Some(true));
    }
    #[test]
    fn what_was_off_before_stays_off() {
        let mut m = Mics::default();
        assert_eq!(m.set(&all(&[("a", false), ("b", true)]), true), ["a"]);
        // One that was plugged in since.
        assert_eq!(m.set(&all(&[("a", true), ("b", true), ("c", false)]), true), ["c"]);
        assert_eq!(m.set(&all(&[("a", true), ("b", true), ("c", true)]), false), ["a", "c"]);
        assert_eq!(m.set(&all(&[("a", true), ("b", true)]), false), ["a", "b"], "muted elsewhere");
    }
}
