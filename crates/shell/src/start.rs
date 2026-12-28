//! The Start menu of Windows, when it opens although the key is ours. The keyboard hook hears nothing while a program that
//! runs as administrator is in front, and some games see to it that nobody else hears their keys. But Windows tells
//! everybody which window comes to the front, its own Start too. So ours takes its place then.
use crate::app::{App, Tick};
use crate::state::What;
use crate::win;
use smooth_platform::{taskbar, wins};
use std::time::{Duration, Instant};

/// Ours and theirs opened so close to each other that it was one press of the key.
const TOGETHER: Duration = Duration::from_millis(800);
/// Ours closed because theirs came, not for another reason some time ago.
const JUST_NOW: Duration = Duration::from_millis(500);
/// Theirs comes to the front before it can be seen, and may not leave at the first try.
const TRIES: u32 = 10;

/// A panel that has lost the keyboard to somebody else.
#[derive(Clone, Copy)]
struct Lost {
    at: Instant,
    /// How long it had been open.
    after: Duration,
    before: isize,
}
#[derive(Default)]
pub struct Theirs {
    /// The last window in front that was neither ours nor a part of Windows.
    front: isize,
    opened: Option<Instant>,
    lost: Option<Lost>,
    /// When our Start closed last. If theirs appears within 500ms after ours closed, close both.
    closed: Option<Instant>,
    tries: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Turn {
    /// Show ours instead.
    Open,
    /// Ours was open already, so the key was meant to close it.
    Close,
}
/// `open`: how long a panel of ours had been open when theirs came.
fn turn(open: Option<Duration>) -> Turn {
    if open.is_some_and(|t| t >= TOGETHER) {
        Turn::Close
    } else {
        Turn::Open
    }
}

impl App {
    /// A panel has opened.
    pub fn panel_opened(&mut self) {
        self.theirs.opened = Some(Instant::now());
    }
    /// A panel is about to close because another window came to the front.
    pub fn panel_lost(&mut self) {
        let now = Instant::now();
        self.theirs.lost = Some(Lost { at: now, after: self.theirs.opened.map_or(Duration::ZERO, |t| now - t), before: self.before });
        self.theirs.closed = Some(now);
    }
    /// A panel has closed.
    pub fn panel_closed(&mut self) {
        self.theirs.closed = Some(Instant::now());
    }
    /// Another window came to the front.
    pub fn front_changed(&mut self) {
        self.theirs.tries = 0;
        self.replace_start();
    }
    /// If it is the Start menu of Windows, put ours in its place.
    pub fn replace_start(&mut self) {
        let h = wins::foreground();
        if h == 0 || self.screens.iter().any(|s| s.input == h) {
            return;
        }
        if !wins::start_host(h) {
            if !wins::shell_overlay(h) && !wins::is_taskbar(h) {
                self.theirs.front = h;
            }
            return;
        }
        if self.run.trial || self.run.hands_off || !self.st.cfg.general.win_key || self.theirs.tries >= TRIES {
            return;
        }
        self.theirs.tries += 1;
        if !wins::start_open(h) {
            // Either it is on its way, or it only holds the keyboard because nobody else wants it.
            return self.later(Tick::Start, 30);
        }
        // Explorer brings its taskbar along, even over a game.
        taskbar::cover();
        self.after(Tick::Cover, 300);

        let now = Instant::now();
        let lost = self.theirs.lost.take().filter(|l| now - l.at < JUST_NOW);
        let still = (self.panel().is_some() && !self.soft).then(|| (self.theirs.opened.map_or(Duration::ZERO, |t| now - t), self.before));
        let ours = still.or(lost.map(|l| (l.after, l.before)));
        // Theirs must not be what the keyboard goes back to, or it would open again.
        let back = [ours.map_or(0, |o| o.1), self.theirs.front].into_iter().find(|w| *w != 0 && wins::exists(*w) && !wins::start_host(*w));

        // If theirs opened right after ours was closed (e.g. Win pressed to close ours), close both.
        if let Some(closed) = self.theirs.closed {
            if now.saturating_duration_since(closed) < JUST_NOW && self.panel().is_none() {
                taskbar::close_windows_start();
                taskbar::cover();
                if let Some(w) = back {
                    wins::activate(w);
                }
                return;
            }
        }

        match turn(ours.map(|o| o.0)) {
            Turn::Close => {
                self.theirs.closed = Some(Instant::now());
                self.close(false);
                taskbar::close_windows_start();
                taskbar::cover();
                // It closes as soon as another window is in front.
                match (back, self.screen(self.here()).map(|s| s.input)) {
                    (Some(w), _) => wins::activate(w),
                    (None, Some(w)) => win::focus(w),
                    _ => {}
                }
            }
            Turn::Open => {
                taskbar::close_windows_start();
                taskbar::cover();
                if self.panel() != Some(&What::Start) {
                    self.open(What::Start, Some(self.here()), None);
                } else if let Some(w) = self.shown.panel.as_ref().and_then(|p| self.screen(p.monitor)).map(|s| s.input) {
                    win::focus(w);
                }
                self.before = back.unwrap_or(0);
                self.later(Tick::Start, 120);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_opens_ours_and_closes_it_again() {
        assert_eq!(turn(None), Turn::Open);
        // Both came from one press: ours stays.
        assert_eq!(turn(Some(Duration::from_millis(60))), Turn::Open);
        assert_eq!(turn(Some(Duration::from_secs(3))), Turn::Close);
    }
}
