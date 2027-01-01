//! Disclosure state belongs to this run of Settings, independently of saved preferences.
use super::Page;
use smooth_core::config::{Config, Hide, Island, Shows, Symbol};
use smooth_motion::{Animated, Motion};
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SettingsGroup {
    Screens,
    Reserve,
    IslandOptions(Island),
    Clock,
    Battery,
    Language,
    Music,
    Magnify,
    Files,
    Pinned,
    AllApps,
    Notifications,
    WinKey,
    AltTab,
    Clipboard,
}

impl SettingsGroup {
    pub fn on(page: Page) -> &'static [Self] {
        use SettingsGroup::*;
        match page {
            Page::Bar => &[Screens, Reserve],
            Page::Islands => &[IslandOptions(Island::Disk), IslandOptions(Island::Network), IslandOptions(Island::Gpu), IslandOptions(Island::Desktops), Clock, Battery, Language, Music],
            Page::Apps => &[Magnify],
            Page::Search => &[Files, Pinned, AllApps],
            Page::Alerts => &[Notifications],
            Page::Keys => &[WinKey, AltTab],
            Page::Privacy => &[Clipboard],
            _ => &[],
        }
    }

    pub fn enabled(self, c: &Config) -> bool {
        match self {
            Self::Screens => c.bar.all_screens,
            Self::Reserve => c.bar.hide == Hide::Never,
            Self::IslandOptions(i) => c.bar.zone(i).is_some(),
            Self::Clock => c.status.shows(Symbol::Clock),
            Self::Battery => c.status.shows(Symbol::Battery),
            Self::Language => c.status.keyboard != Shows::Never,
            Self::Music => c.pill.music,
            Self::Magnify => c.bar.magnify,
            Self::Files => c.search.files,
            Self::Pinned => c.search.pinned,
            Self::AllApps => c.search.all_apps,
            Self::Notifications => c.alerts.in_pill,
            Self::WinKey => c.general.win_key,
            Self::AltTab => c.general.alt_tab,
            Self::Clipboard => c.feeds.clipboard,
        }
    }
}

pub struct SettingsGroups {
    slides: HashMap<SettingsGroup, Animated>,
    // Measurement and painting, including separate strips of a scrolled page, share a sample.
    frame: Instant,
}

impl SettingsGroups {
    pub fn new() -> Self {
        Self { slides: HashMap::new(), frame: Instant::now() }
    }

    pub fn open(&self, group: SettingsGroup) -> bool {
        self.slides.get(&group).is_some_and(|s| s.target() == 1.0)
    }

    pub fn progress(&self, group: SettingsGroup) -> f32 {
        self.slides.get(&group).map_or(0.0, |s| s.value(self.frame).clamp(0.0, 1.0))
    }

    pub fn toggle(&mut self, group: SettingsGroup, now: Instant, motion: Motion) {
        let slide = self.slides.entry(group).or_insert_with(|| Animated::new(0.0));
        slide.go(now, 1.0 - slide.target(), motion.feedback());
        self.frame = now;
    }

    // Only an off-to-on change reveals the options. Other edits respect a manual fold.
    pub fn changed(&mut self, page: Page, was: &Config, cfg: &Config, now: Instant, motion: Motion) {
        for &group in SettingsGroup::on(page) {
            if !group.enabled(was) && group.enabled(cfg) && !self.open(group) {
                self.toggle(group, now, motion);
            }
        }
    }

    /// Close disabled groups even if changed elsewhere. Request frames only while moving.
    pub fn advance(&mut self, now: Instant, cfg: &Config, motion: Motion) -> bool {
        self.frame = now;
        let mut moving = false;
        self.slides.retain(|group, slide| {
            if slide.target() != 0.0 && !group.enabled(cfg) {
                slide.go(now, 0.0, motion.feedback());
            }
            if motion.reduced {
                slide.set(slide.target());
            }
            let active = !slide.settled(now);
            moving |= active;
            active || slide.target() != 0.0
        });
        moving
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn re_enabling_reverses_the_current_slide_and_other_edits_respect_a_manual_fold() {
        let mut groups = SettingsGroups::new();
        let mut off = Config::default();
        off.bar.magnify = false;
        let mut on = off.clone();
        on.bar.magnify = true;
        let group = SettingsGroup::Magnify;
        let motion = Motion::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        groups.changed(Page::Apps, &off, &on, start, motion);
        assert!(groups.open(group));
        assert_eq!(groups.progress(group), 0.0);
        assert!(groups.advance(at(65), &on, motion));
        let mid = groups.progress(group);
        assert!(mid > 0.0 && mid < 1.0);
        assert!(groups.advance(at(65), &off, motion));
        assert_eq!(groups.progress(group), mid);
        assert!(!groups.open(group));
        assert!(groups.advance(at(130), &off, motion));
        let closing = groups.progress(group);
        assert!(closing > 0.0 && closing < mid);
        groups.changed(Page::Apps, &off, &on, at(130), motion);
        assert_eq!(groups.progress(group), closing);
        assert!(!groups.advance(at(900), &on, motion));
        assert_eq!(groups.progress(group), 1.0);

        let still = Motion { reduced: true, ..motion };
        groups.toggle(group, at(900), still);
        let mut other = on.clone();
        other.bar.labels ^= true;
        groups.changed(Page::Apps, &on, &other, at(900), still);
        assert!(!groups.open(group));
        groups.changed(Page::Apps, &off, &on, at(900), still);
        assert_eq!(groups.progress(group), 1.0);
        assert!(!groups.advance(at(900), &off, still));
        assert!(groups.slides.is_empty());
    }
}
