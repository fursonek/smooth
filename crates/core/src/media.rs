//! Selection uses session identity. Two tabs may belong to the same application.
use crate::config::MediaDisplay;
use std::time::{Duration, Instant};

pub fn select(playing: &[bool], current: Option<usize>, picked: Option<usize>) -> Option<usize> {
    let current = current.filter(|&i| i < playing.len());
    picked.filter(|&i| i < playing.len()).or_else(|| current.filter(|&i| playing[i])).or_else(|| playing.iter().position(|&on| on)).or(current).or_else(|| (!playing.is_empty()).then_some(0))
}

#[derive(Default, Debug)]
pub struct Visibility {
    pub until: Option<Instant>,
    pub hidden: bool,
}
impl Visibility {
    pub fn update(&mut self, same: bool, was_playing: bool, playing: bool, now: Instant) {
        if !same {
            *self = Self::default();
        } else if playing {
            self.until = None;
        } else if was_playing {
            self.until = Some(now + Duration::from_secs(10));
        }
    }
    pub fn show(&self, mode: MediaDisplay, playing: bool, now: Instant) -> bool {
        !self.hidden
            && match mode {
                MediaDisplay::Never => false,
                MediaDisplay::Playing => playing,
                MediaDisplay::Brief => playing || self.until.is_some_and(|t| t > now),
                MediaDisplay::Always => true,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefer_live_playback_and_drop_missing_choices() {
        assert_eq!(select(&[], Some(0), Some(1)), None);
        assert_eq!(select(&[false, true], Some(0), None), Some(1));
        assert_eq!(select(&[true, true], Some(1), None), Some(1));
        assert_eq!(select(&[true, false], Some(0), Some(1)), Some(1));
        assert_eq!(select(&[true], None, Some(1)), Some(0));
    }
    #[test]
    fn closing_a_tab_does_not_revive_a_paused_video() {
        let mut v = Visibility::default();
        let now = Instant::now();
        v.update(false, true, false, now);
        assert!(!v.show(MediaDisplay::Brief, false, now));
        assert!(v.show(MediaDisplay::Always, false, now));
        assert!(!v.show(MediaDisplay::Never, true, now));
    }
    #[test]
    fn pause_deadline_does_not_slide_on_metadata_events() {
        let mut v = Visibility::default();
        let now = Instant::now();
        v.update(true, true, false, now);
        assert!(!v.show(MediaDisplay::Playing, false, now));
        v.update(true, false, false, now + Duration::from_secs(8));
        assert!(v.show(MediaDisplay::Brief, false, now + Duration::from_secs(9)));
        assert!(!v.show(MediaDisplay::Brief, false, now + Duration::from_secs(10)));
        v.hidden = true;
        v.update(true, false, true, now);
        assert!(!v.show(MediaDisplay::Brief, true, now));
        v.update(false, true, true, now);
        assert!(v.show(MediaDisplay::Brief, true, now));
    }
}
