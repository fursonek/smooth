//! Which apps something has just come for. On a bar that has no room for all apps, those come first.
use crate::state::State;
use crate::ui::Badge;
use smooth_compose::Bitmap;
use smooth_core::tasks::Task;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// So long after the start, what programs say is what they have been saying all along.
const CATCH_UP: Duration = Duration::from_secs(15);

#[derive(Default)]
pub struct News {
    /// The newest first, with those of their notifications that brought them here.
    apps: Vec<(String, HashSet<u32>)>,
    /// What each app wore and whether it asked for attention, when last looked at.
    signs: HashMap<String, Sign>,
    /// When it began to be heard what programs say.
    since: Option<Instant>,
}
#[derive(Clone, Default)]
struct Sign {
    count: u32,
    picture: Option<Rc<Bitmap>>,
    alert: bool,
}
impl Sign {
    /// Does it say more than before? Fewer messages are no news.
    fn tops(&self, old: &Sign) -> bool {
        let other = match (&self.picture, &old.picture) {
            (Some(a), Some(b)) => a.bgra != b.bgra,
            (now, _) => now.is_some(),
        };
        other || self.count > old.count || self.alert && !old.alert
    }
}
impl News {
    pub fn apps(&self) -> impl Iterator<Item = &String> {
        self.apps.iter().map(|n| &n.0)
    }
    /// Programs are about to say everything again.
    pub fn start_over(&mut self) {
        self.since = None;
    }
    fn tell(&mut self, app: &str, note: Option<u32>) {
        let mut notes = self.apps.iter().position(|n| n.0 == app).map(|i| self.apps.remove(i).1).unwrap_or_default();
        notes.extend(note);
        self.apps.insert(0, (app.into(), notes));
    }
}

impl State {
    /// Find out which apps have something new to say, and which of them have been looked at or have nothing left.
    pub fn listen(&mut self, now: Instant) {
        if !self.cfg.bar.news_first {
            return self.news = News::default();
        }
        let new = now.duration_since(*self.news.since.get_or_insert(now)) < CATCH_UP;
        let front = self.owner.get(&self.active).cloned();
        let sign = |t: &Task| {
            let (count, picture) = match self.badge(t) {
                Some(Badge::Picture(p)) => (0, Some(p)),
                // "9+" is ten, and a dot is something.
                Some(Badge::Number(n)) => (n.strip_suffix('+').map_or_else(|| n.parse().unwrap_or(1), |n| n.parse().map_or(1, |n: u32| n + 1)), None),
                None => (0, None),
            };
            Sign { count, picture, alert: self.alert(t) }
        };
        let signs: HashMap<String, Sign> = self.tasks.iter().map(|t| (t.id.clone(), sign(t))).collect();
        // What an app wears from the start, such as the profile of a browser, is no news.
        let more = |t: &&Task| self.news.signs.get(&t.id).is_some_and(|old| signs[&t.id].tops(old));
        let quiet = |id: &String| new || Some(id) == front.as_ref() || self.cfg.alerts.muted.contains(id);
        let told: Vec<String> = self.tasks.iter().filter(more).map(|t| t.id.clone()).filter(|id| !quiet(id)).collect();
        told.iter().for_each(|id| self.news.tell(id, None));
        let there: HashSet<u32> = self.notes.iter().map(|n| n.id).collect();
        self.news.apps.retain_mut(|(id, notes)| {
            notes.retain(|n| there.contains(n));
            Some(&*id) != front.as_ref() && (!notes.is_empty() || signs.get(id).is_some_and(|s| s.count > 0 || s.picture.is_some() || s.alert))
        });
        self.news.signs = signs;
    }
    /// These notifications have just come.
    pub fn noted(&mut self, new: &[u32]) {
        if !self.cfg.bar.news_first {
            return;
        }
        let front = self.owner.get(&self.active);
        let fresh = self.notes.iter().filter(|n| new.contains(&n.id) && !n.aumid.is_empty() && !self.mutes(n));
        let more: Vec<_> = fresh.map(|n| (self.sender(n), n.id)).filter(|(app, _)| Some(app) != front).collect();
        // The newest is the first of the list and has to be told last.
        more.iter().rev().for_each(|(app, id)| self.news.tell(app, Some(*id)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_platform::notify::Note;

    fn state() -> State {
        let mut st = crate::ui::tests::state();
        st.cfg.bar.news_first = true;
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

    #[test]
    fn an_app_with_news_comes_first_until_it_is_looked_at() {
        let mut st = state();
        let start = Instant::now();
        let later = start + CATCH_UP;
        let row = |st: &mut State, room| {
            st.front = st.news.apps().cloned().collect();
            st.row(0, room).into_iter().map(|t| t.id).collect::<Vec<_>>()
        };
        // What it says at the start it has said before.
        st.numbers.insert("mail".into(), "2".into());
        st.listen(start);
        st.numbers.insert("mail".into(), "3".into());
        st.listen(start);
        assert_eq!(row(&mut st, 1), ["chat", "mail"]);
        st.numbers.insert("mail".into(), "4".into());
        st.listen(later);
        assert_eq!(row(&mut st, 1), ["mail", "chat"]);
        assert_eq!(row(&mut st, 2), ["chat", "mail"], "there is room for all");
        // The newest is the first.
        st.notes = vec![note(5, "chat")];
        st.noted(&[5]);
        st.listen(later);
        assert_eq!(row(&mut st, 1), ["chat", "mail"]);
        assert_eq!(st.front, ["chat", "mail"]);
        // Fewer are no news, and those that are gone have nothing to say.
        st.numbers.insert("mail".into(), "1".into());
        st.listen(later);
        assert_eq!(st.news.apps().collect::<Vec<_>>(), ["chat", "mail"]);
        st.notes.clear();
        st.noted(&[]);
        st.listen(later);
        assert_eq!(row(&mut st, 1), ["mail", "chat"]);
        // Somebody looks at it, and it goes back although some are unread.
        (st.active, st.numbers) = (2, [("mail".to_string(), "7".to_string())].into());
        st.listen(later);
        assert_eq!(row(&mut st, 1), ["chat", "mail"]);
        st.active = 0;
        st.listen(later);
        assert_eq!(st.news.apps().count(), 0);
        st.cfg.alerts.muted.push("mail".into());
        st.numbers.insert("mail".into(), "9".into());
        st.listen(later);
        assert_eq!(st.news.apps().count(), 0, "muted");
    }
    #[test]
    fn the_same_picture_again_is_no_news() {
        let mut st = state();
        let start = Instant::now();
        let red = || Bitmap::new(1, 1, vec![0, 0, 255, 255]);
        st.badges.insert(1, red());
        st.listen(start);
        st.badges.insert(1, red());
        st.listen(start + CATCH_UP);
        assert_eq!(st.news.apps().count(), 0);
        st.badges.insert(1, Bitmap::new(1, 1, vec![255, 0, 0, 255]));
        st.listen(start + CATCH_UP);
        assert_eq!(st.news.apps().collect::<Vec<_>>(), ["chat"]);
        // Explorer has its buttons back: they will all be told again.
        st.badges.clear();
        st.news.start_over();
        st.listen(start + CATCH_UP);
        st.badges.insert(1, red());
        st.listen(start + CATCH_UP);
        assert_eq!(st.news.apps().count(), 0);
        st.attention.insert(2);
        st.listen(start + CATCH_UP * 2);
        assert_eq!(st.news.apps().collect::<Vec<_>>(), ["mail"], "it blinks");
    }
    #[test]
    fn nothing_moves_unless_somebody_wants_it() {
        let mut st = state();
        st.cfg.bar.news_first = false;
        st.notes = vec![note(5, "mail")];
        st.noted(&[5]);
        st.listen(Instant::now());
        st.numbers.insert("mail".into(), "4".into());
        st.listen(Instant::now() + CATCH_UP);
        assert_eq!(st.news.apps().count(), 0);
    }
}
