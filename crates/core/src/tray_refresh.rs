//! Tray icons that may have changed while Explorer was in front, where we could not hear of it.
use std::collections::HashSet;

/// Explorer has to stay behind for about fifteen seconds: `tick` is called at once, and then every two seconds.
const CALM: u8 = 8;

/// Asked for its icon again, a program may take it away for a moment, and Explorer can come to the front every few seconds. So
/// that waits until it has stayed behind for a while, and leaves out who has sent a new picture since: that one is up to date.
#[derive(Default)]
pub struct Missed {
    wait: u8,
    heard: HashSet<isize>,
}
impl Missed {
    /// Explorer was in front until now.
    pub fn again(&mut self) {
        self.wait = CALM;
        self.heard.clear();
    }
    /// This window has sent a new picture for its icon.
    pub fn heard(&mut self, window: isize) {
        if self.wait > 0 {
            self.heard.insert(window);
        }
    }
    /// Which of the windows with an icon to ask now.
    pub fn tick(&mut self, windows: impl IntoIterator<Item = isize>) -> Vec<isize> {
        if self.wait == 0 {
            return vec![];
        }
        self.wait -= 1;
        if self.wait > 0 {
            return vec![];
        }
        let mut done = std::mem::take(&mut self.heard);
        windows.into_iter().filter(|w| done.insert(*w)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_silent_icons_are_asked_and_only_once_explorer_stays_behind() {
        const ICONS: [isize; 4] = [1, 2, 2, 3];
        let mut m = Missed::default();
        let ticks = |m: &mut Missed, n: u8| (0..n).flat_map(|_| m.tick(ICONS)).collect::<Vec<_>>();
        assert!(ticks(&mut m, 100).is_empty(), "nothing was missed");
        // It comes to the front again and again, as it does while the desktop is in use.
        for _ in 0..20 {
            m.again();
            m.heard(3);
            assert!(ticks(&mut m, CALM - 1).is_empty());
        }
        m.again();
        m.heard(1);
        assert_eq!(ticks(&mut m, CALM), [2, 3], "1 is up to date, and what 3 sent before may be old");
        assert!(ticks(&mut m, 100).is_empty(), "once is enough");
    }
}
