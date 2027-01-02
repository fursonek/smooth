//! What waits in an app whose program tells Smooth nothing itself: the words Explorer has for it, or else its notifications
//! since it was last looked at.
use crate::state::State;
use crate::ui::Badge;
use smooth_core::tasks::Task;
use std::collections::{HashMap, HashSet};

/// All that is known about it.
#[derive(Default)]
pub struct Heard {
    /// Windows is set not to show any.
    pub off: bool,
    /// Windows that have had a picture on their button. That program will tell when there is something.
    pictures: HashSet<isize>,
    /// Apps from the Store that have told a number, in small letters.
    numbers: HashSet<String>,
    /// What the buttons of Explorer say: their names, and the words.
    words: Vec<(String, String)>,
    /// App → its notifications since it was last looked at.
    missed: HashMap<String, HashSet<u32>>,
}
impl Heard {
    pub fn pictures(&mut self, windows: impl Iterator<Item = isize>) {
        self.pictures.extend(windows);
    }
    pub fn numbers<'a>(&mut self, apps: impl Iterator<Item = &'a String>) {
        self.numbers.extend(apps.cloned());
    }
    pub fn words(&mut self, words: Vec<(String, String)>) {
        self.words = words;
    }
    pub fn forget_windows(&mut self, there: impl Fn(isize) -> bool) {
        self.pictures.retain(|h| there(*h));
    }
    /// The taskbar is Explorer's again.
    pub fn no_buttons(&mut self) {
        self.pictures.clear();
        self.words.clear();
    }
    pub fn no_notes(&mut self) {
        self.missed.clear();
    }
    pub fn seen(&mut self, app: &str) {
        self.missed.remove(app);
    }
}

fn count(n: u32) -> Option<Badge> {
    (n > 0).then(|| Badge::Number(if n > 99 { "99+".into() } else { n.to_string() }))
}
/// What a program means by the words that go with its picture. The outer `None`: no telling, as with the name of a browser's
/// profile; the inner one: nothing waits.
fn meaning(app: &str, words: &str) -> Option<Option<Badge>> {
    let words = words.to_lowercase();
    let digits: String = words.chars().take_while(char::is_ascii_digit).collect();
    if let Ok(n) = digits.parse::<u32>() {
        // Discord says one less than it shows, and its last picture is for all above nine.
        if app.to_lowercase().contains("discord") && words.ends_with(" notifications") {
            return Some(if n < 9 { count(n + 1) } else { Some(Badge::Number("9+".into())) });
        }
        return Some(count(n));
    }
    if words.starts_with("no ") {
        return Some(None);
    }
    (words.contains("unread") || words.contains("new message") || words.contains("notification")).then_some(Some(Badge::Number(String::new())))
}

impl State {
    /// Keep count of the notifications of apps that say nothing themselves.
    pub fn count_notes(&mut self, new: &[u32]) {
        let there: HashSet<u32> = self.notes.iter().map(|n| n.id).collect();
        self.heard.missed.retain(|_, ids| {
            ids.retain(|i| there.contains(i));
            !ids.is_empty()
        });
        let front = self.owner.get(&self.active);
        let fresh = self.notes.iter().filter(|n| new.contains(&n.id) && !n.aumid.is_empty() && !self.mutes(n));
        let more: Vec<_> = fresh.map(|n| (self.sender(n), n.id)).filter(|(app, _)| Some(app) != front).collect();
        for (app, id) in more {
            self.heard.missed.entry(app).or_default().insert(id);
        }
    }
    /// What waits in an app that does not wear a badge of its own now. One that has had one before has nothing to say.
    pub fn waiting(&self, t: &Task) -> Option<Badge> {
        let windows = || self.wins.iter().filter(|w| t.windows.contains(&w.hwnd));
        let told = |id: &str| self.heard.numbers.contains(&id.to_lowercase());
        if t.windows.iter().any(|w| self.heard.pictures.contains(w)) || told(&t.id) || windows().any(|w| told(&w.aumid)) {
            return None;
        }
        let name = self.app_name(&t.id);
        // "Discord - 1 running window", in the language of Windows.
        let its = |button: &str| !name.is_empty() && button.strip_prefix(&name).is_some_and(|r| r.is_empty() || r.starts_with(" - "));
        if let Some(b) = self.heard.words.iter().filter(|w| !t.windows.is_empty() && its(&w.0)).find_map(|w| meaning(&t.id, &w.1)) {
            return b;
        }
        if !self.cfg.bar.counts || self.heard.off {
            return None;
        }
        count(self.heard.missed.get(&t.id).map_or(0, |m| m.len() as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Bitmap;
    use smooth_platform::notify::Note;

    fn state() -> State {
        let mut st = crate::ui::tests::state();
        for (hwnd, id) in [(1, "chat"), (2, "mail"), (3, "mail")] {
            st.wins.push(smooth_platform::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: false, monitor: 0 });
            st.owner.insert(hwnd, id.into());
        }
        st.tasks = vec![Task { id: "chat".into(), windows: vec![1], pinned: false }, Task { id: "mail".into(), windows: vec![2, 3], pinned: false }];
        st
    }
    fn note(id: u32, app: &str) -> Note {
        Note { id, app: String::new(), aumid: app.into(), title: "Hello".into(), body: String::new(), at: 0, face: None, click: None, source: None, tray: None, asks: false }
    }
    fn digits(b: Option<Badge>) -> Option<String> {
        b.map(|b| match b {
            Badge::Number(n) => n,
            Badge::Picture(_) => "picture".into(),
        })
    }
    fn says(st: &State, app: &str) -> Option<String> {
        digits(st.badge(st.tasks.iter().find(|t| t.id == app).unwrap()))
    }
    fn some(s: &str) -> Option<String> {
        Some(s.into())
    }

    #[test]
    fn notifications_count_until_the_app_is_looked_at() {
        let mut st = state();
        st.active = 1;
        st.notes = vec![note(5, "mail"), note(6, "mail"), note(7, "chat"), note(8, "mail")];
        // The last one was there before, and somebody is looking at the chat.
        st.count_notes(&[5, 6, 7]);
        assert_eq!((says(&st, "mail"), says(&st, "chat")), (some("2"), None));
        st.cfg.bar.badges = false;
        assert_eq!(says(&st, "mail"), None, "switched off");
        st.cfg.bar.badges = true;
        st.cfg.bar.counts = false;
        assert_eq!(says(&st, "mail"), None, "only what programs say themselves");
        st.cfg.bar.counts = true;
        st.heard.off = true;
        assert_eq!(says(&st, "mail"), None, "switched off in Windows");
        st.heard.off = false;
        // One was dismissed.
        st.notes.remove(0);
        st.count_notes(&[]);
        assert_eq!(says(&st, "mail"), some("1"));
        st.heard.seen("mail");
        assert_eq!(says(&st, "mail"), None);
        st.cfg.alerts.muted.push("mail".into());
        st.count_notes(&[6]);
        assert_eq!(says(&st, "mail"), None);
    }
    #[test]
    fn programs_that_only_explorer_hears() {
        let said = |app: &str, w: &str| meaning(app, w).map(|m| digits(m).unwrap_or("nothing".into()));
        let discord = |w: &str| said("com.squirrel.Discord.Discord", w);
        assert_eq!(discord("No Notifications"), some("nothing"));
        assert_eq!(discord("Unread messages"), some(""), "a dot");
        assert_eq!(discord("0 notifications"), some("1"));
        assert_eq!(discord("8 notifications"), some("9"));
        assert_eq!(discord("9 notifications"), some("9+"));
        assert_eq!(said("mail", "3 unread messages"), some("3"));
        assert_eq!(said("mail", "250 new"), some("99+"));
        assert_eq!(said("browser", "Person 1"), None);

        let mut st = state();
        st.names.insert("chat".into(), "Chat".into());
        st.names.insert("mail".into(), "Mail".into());
        let button = |name: &str, words: &str| (format!("{name} - 1 running window"), words.to_string());
        st.heard.words(vec![button("Chat", "4 unread"), button("Mailbox", "7 unread")]);
        assert_eq!((says(&st, "chat"), says(&st, "mail")), (some("4"), None));
        // It says that all is read, so its notifications do not count either.
        st.notes = vec![note(5, "chat")];
        st.count_notes(&[5]);
        st.heard.words(vec![button("Chat", "No notifications")]);
        assert_eq!(says(&st, "chat"), None);
    }
    #[test]
    fn the_word_of_the_program_comes_first() {
        let mut st = state();
        st.notes = vec![note(5, "chat"), note(6, "mail")];
        st.count_notes(&[5, 6]);
        assert_eq!(says(&st, "chat"), some("1"));
        st.badges.insert(1, Bitmap::new(1, 1, vec![0, 0, 255, 255]));
        st.heard.pictures([1].into_iter());
        assert_eq!(says(&st, "chat"), some("picture"));
        // All read, maybe on the phone.
        st.badges.clear();
        assert_eq!(says(&st, "chat"), None);
        st.numbers.insert("mail".into(), "12".into());
        st.heard.numbers(["mail".to_string()].iter());
        assert_eq!(says(&st, "mail"), some("12"));
        st.numbers.clear();
        assert_eq!(says(&st, "mail"), None);
        st.heard.forget_windows(|_| false);
        assert_eq!(says(&st, "chat"), some("1"));
    }
}
