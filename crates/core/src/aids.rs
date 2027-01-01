//! The aids of Windows for seeing, hearing and typing: which of them there are, and which are on.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aid {
    Magnifier,
    ColourFilters,
    Narrator,
    LiveCaptions,
    StickyKeys,
    /// The one on the screen.
    Keyboard,
}
impl Aid {
    /// In the order they are listed.
    pub const ALL: [Aid; 6] = [Aid::Magnifier, Aid::ColourFilters, Aid::Narrator, Aid::LiveCaptions, Aid::StickyKeys, Aid::Keyboard];
    /// The program that runs while it is on. The others are settings.
    pub fn program(self) -> Option<&'static str> {
        match self {
            Aid::Magnifier => Some("Magnify.exe"),
            Aid::Narrator => Some("Narrator.exe"),
            Aid::LiveCaptions => Some("LiveCaptions.exe"),
            Aid::Keyboard => Some("osk.exe"),
            Aid::ColourFilters | Aid::StickyKeys => None,
        }
    }
}

/// What Windows says.
#[derive(Clone, Copy)]
pub struct Found<'a> {
    /// The names of all programs that run.
    pub running: &'a [String],
    pub sticky: Option<bool>,
    /// Whether colours are filtered, and whether the shortcut for that is allowed. Neither is written down before somebody
    /// has been to that page of the settings.
    pub filter: Option<u32>,
    pub filter_key: Option<u32>,
}

/// One of them on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Switch {
    pub aid: Aid,
    pub on: bool,
    /// Whether it can be switched from here, and not only in the settings of Windows.
    pub ours: bool,
    /// It was switched, and Windows has not followed yet.
    pub busy: bool,
    /// Windows did not follow.
    pub failed: bool,
}

/// `there` says whether a program comes with this Windows.
pub fn sort_out(f: &Found, there: impl Fn(&str) -> bool) -> Vec<Switch> {
    let one = |aid: Aid| {
        let on = match (aid, aid.program()) {
            (_, Some(p)) => there(p).then(|| f.running.iter().any(|r| r.eq_ignore_ascii_case(p)))?,
            (Aid::StickyKeys, _) => f.sticky?,
            _ => f.filter == Some(1),
        };
        // There is no other way to switch the filters at once.
        let ours = aid != Aid::ColourFilters || f.filter_key == Some(1);
        Some(Switch { aid, on, ours, busy: false, failed: false })
    };
    Aid::ALL.into_iter().filter_map(one).collect()
}

/// Those that are listed, and what became of the last click on each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Aids(pub Vec<Switch>);
impl Aids {
    pub fn found(&mut self, mut all: Vec<Switch>) {
        for s in &mut all {
            if let Some(old) = self.0.iter().find(|o| o.aid == s.aid && o.busy) {
                *s = old.clone();
            }
        }
        self.0 = all;
    }
    /// Shows it switched at once. `false` if there is nothing to be done now.
    pub fn ask(&mut self, aid: Aid, on: bool) -> bool {
        let Some(s) = self.0.iter_mut().find(|s| s.aid == aid && s.ours && !s.busy) else { return false };
        (s.on, s.busy, s.failed) = (on, true, false);
        true
    }
    /// How things stand after it was asked.
    pub fn answered(&mut self, aid: Aid, on: bool) {
        if let Some(s) = self.0.iter_mut().find(|s| s.aid == aid) {
            (s.on, s.busy, s.failed) = (on, false, s.on != on);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTHING: Found = Found { running: &[], sticky: Some(false), filter: Some(0), filter_key: Some(1) };
    fn all(_: &str) -> bool {
        true
    }

    #[test]
    fn one_that_is_a_program_is_on_while_it_runs() {
        let running = ["explorer.exe", "MAGNIFY.EXE", "osk.exe"].map(String::from);
        let on: Vec<Aid> = sort_out(&Found { running: &running, ..NOTHING }, all).iter().filter(|s| s.on).map(|s| s.aid).collect();
        assert_eq!(on, [Aid::Magnifier, Aid::Keyboard]);
    }
    #[test]
    fn only_those_that_this_windows_has() {
        // Windows 10 has no live captions.
        let some = sort_out(&NOTHING, |p| p != "LiveCaptions.exe");
        assert_eq!(some.len(), Aid::ALL.len() - 1);
        assert!(some.iter().all(|s| s.aid != Aid::LiveCaptions));
        assert!(sort_out(&Found { sticky: None, ..NOTHING }, all).iter().all(|s| s.aid != Aid::StickyKeys));
    }
    #[test]
    fn colour_filters_are_ours_to_switch_only_while_their_shortcut_is_allowed() {
        let filters = |filter, filter_key| sort_out(&Found { filter, filter_key, ..NOTHING }, all).into_iter().find(|s| s.aid == Aid::ColourFilters).map(|s| (s.on, s.ours)).unwrap();
        assert_eq!(filters(Some(1), Some(1)), (true, true));
        assert_eq!(filters(Some(1), Some(0)), (true, false));
        // Nobody has ever used them.
        assert_eq!(filters(None, None), (false, false));
    }
    #[test]
    fn one_that_was_asked_shows_its_answer() {
        let mut a = Aids::default();
        a.found(sort_out(&NOTHING, all));
        let get = |a: &Aids| a.0.iter().find(|s| s.aid == Aid::Narrator).map(|s| (s.on, s.busy, s.failed)).unwrap();
        assert!(a.ask(Aid::Narrator, true));
        assert_eq!(get(&a), (true, true, false));
        assert!(!a.ask(Aid::Narrator, false), "one thing after the other");
        // What was found out before the answer is older than the question.
        a.found(sort_out(&NOTHING, all));
        assert_eq!(get(&a), (true, true, false));
        a.answered(Aid::Narrator, false);
        assert_eq!(get(&a), (false, false, true));
        assert!(a.ask(Aid::Narrator, true));
        assert_eq!(get(&a), (true, true, false));
        a.answered(Aid::Narrator, true);
        assert_eq!(get(&a), (true, false, false));
    }
    #[test]
    fn one_that_is_not_there_or_not_ours_cannot_be_asked() {
        let mut a = Aids::default();
        assert!(!a.ask(Aid::Magnifier, true));
        a.found(sort_out(&Found { filter_key: None, ..NOTHING }, all));
        assert!(!a.ask(Aid::ColourFilters, true) && a.ask(Aid::Magnifier, true));
    }
}
