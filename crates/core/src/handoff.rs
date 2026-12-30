//! Headphones have come: which of the outputs is worth offering, and what to call it.

/// What matters about an output here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Output<'a> {
    pub id: &'a str,
    pub bluetooth: bool,
    /// The same for all outputs of one device; zero if unknown.
    pub group: u128,
    /// For calls. Some headphones have one of these besides the one for music.
    pub headset: bool,
}
impl Output<'_> {
    fn kin(&self, o: &Output) -> bool {
        self.id == o.id || self.group != 0 && self.group == o.group
    }
}

/// The output to offer, now that `before` has become `after`. `offered`: the one that is being offered already.
pub fn arrived<'a>(before: &[Output], after: &[Output<'a>], offered: Option<&str>) -> Option<&'a str> {
    let fresh = || after.iter().filter(|o| o.bluetooth && !before.iter().any(|b| b.id == o.id));
    // A call wakes up the second output of headphones that are here already. That is nothing new.
    let new = || fresh().filter(|o| !before.iter().any(|b| b.kin(o)));
    // The output for calls can be the first to come, but music belongs on the other.
    let better = || {
        let now = after.iter().find(|o| Some(o.id) == offered && o.headset)?;
        fresh().find(|o| !o.headset && o.kin(now))
    };
    new().find(|o| !o.headset).or_else(better).or_else(|| new().next()).map(|o| o.id)
}

/// `Headphones (WH-1000XM4 Stereo)` → `WH-1000XM4`.
pub fn short(name: &str) -> &str {
    let inner = name.split_once(" (").and_then(|(_, r)| r.strip_suffix(')')).unwrap_or(name);
    [" Stereo", " Hands-Free AG Audio", " Hands-Free"].iter().find_map(|s| inner.strip_suffix(s)).filter(|s| !s.is_empty()).unwrap_or(inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn out(id: &str, group: u128, headset: bool) -> Output<'_> {
        Output { id, bluetooth: true, group, headset }
    }
    const DESK: Output = Output { id: "desk", bluetooth: false, group: 1, headset: false };
    const MUSIC: Output = out("music", 7, false);
    const CALLS: Output = out("calls", 7, true);

    #[test]
    fn only_bluetooth_is_offered() {
        assert_eq!(arrived(&[DESK], &[DESK, MUSIC], None), Some("music"));
        assert_eq!(arrived(&[MUSIC], &[MUSIC, DESK], None), None);
        assert_eq!(arrived(&[DESK, MUSIC], &[DESK], None), None);
        assert_eq!(arrived(&[DESK], &[DESK, out("x", 0, true)], None), Some("x"));
    }
    #[test]
    fn music_goes_before_calls() {
        assert_eq!(arrived(&[DESK], &[DESK, CALLS, MUSIC], None), Some("music"));
        assert_eq!(arrived(&[DESK, CALLS], &[DESK, CALLS, MUSIC], Some("calls")), Some("music"));
        // Long after they came, or the other way round, there is nothing to say.
        assert_eq!(arrived(&[DESK, CALLS], &[DESK, CALLS, MUSIC], None), None);
        assert_eq!(arrived(&[DESK, MUSIC], &[DESK, CALLS, MUSIC], Some("music")), None);
    }
    #[test]
    fn a_second_pair() {
        assert_eq!(arrived(&[DESK, MUSIC], &[DESK, MUSIC, out("other", 8, false)], Some("music")), Some("other"));
    }
    #[test]
    fn names() {
        assert_eq!(short("Headphones (WH-1000XM4 Stereo)"), "WH-1000XM4");
        assert_eq!(short("Headset (Buds (2nd) Hands-Free AG Audio)"), "Buds (2nd)");
        assert_eq!(short("Speakers"), "Speakers");
    }
}
