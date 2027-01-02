//! The part of an app's menu that comes from its jump list: what was closed or opened last, and what else it can do.
use crate::app::App;
use crate::state::*;
use smooth_core::i18n::tr;
use smooth_platform::jump::{self, Group, Name};
use smooth_platform::util;
use std::path::Path;

/// The list of the app whose menu was opened last.
#[derive(Clone, Debug, Default)]
pub struct Jump {
    /// Counts the menus, so that pictures which come late do not end up in the wrong one.
    pub turn: u64,
    pub of: String,
    /// Opens the files in the list. Empty: whatever usually opens them.
    pub exe: String,
    pub groups: Vec<Group>,
}
impl Jump {
    /// Is there a list for this app?
    pub fn is_for(&self, id: &str) -> bool {
        self.of == id && !self.groups.is_empty()
    }
}
/// A menu that waits for its list.
pub struct Waiting {
    menu: Menu,
    monitor: isize,
    x: f32,
    y: f32,
}

const KEY: &str = "jump:";
pub fn picture(turn: u64, group: usize, item: usize) -> String {
    format!("{KEY}{turn}:{group}:{item}")
}
pub fn heading(n: &Name) -> &str {
    match n {
        Name::Pinned => tr("Pinned"),
        Name::Recent => tr("Recent"),
        Name::Frequent => tr("Frequent"),
        Name::Tasks => tr("Tasks"),
        Name::Own(n) => n,
    }
}

/// How many of each group to show in so much room. The longest gives way first.
pub fn fit(groups: &[Group], room: f32, head: f32, row: f32) -> Vec<usize> {
    let mut n: Vec<usize> = groups.iter().map(|g| g.items.len()).collect();
    let height = |n: &[usize]| n.iter().filter(|n| **n > 0).map(|n| head + *n as f32 * row).sum::<f32>();
    while height(&n) > room {
        match n.iter_mut().max_by_key(|n| **n) {
            Some(n) if *n > 0 => *n -= 1,
            _ => break,
        }
    }
    n
}

impl State {
    /// The names Windows may know an app by, and the program that opens its files.
    fn known_as(&self, id: &str) -> (Vec<String>, String) {
        let windows = || self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id));
        let target = self.app(id).map(|a| a.target.clone()).unwrap_or_default();
        let shortcut = self.shortcuts.iter().find(|s| s.file == id).map(|s| s.id.clone());
        // Its windows know best: every profile of a browser has a list of its own.
        let mut names: Vec<String> = windows().map(|w| w.aumid.clone()).chain(shortcut).filter(|n| !n.is_empty()).collect();
        let exe = windows().map(|w| w.exe.clone()).chain([target.clone()]).find(|e| !e.is_empty()).unwrap_or_default();
        names.extend(jump::names(id, &target));
        names.extend(jump::names("", &exe));
        let mut seen = std::collections::HashSet::new();
        names.retain(|n| seen.insert(n.to_lowercase()));
        // Launchers that update the program do not open files, and what Store apps consist of cannot be started like this.
        let opens = !id.contains('!') && !exe.to_lowercase().ends_with("\\update.exe");
        (names, if opens { exe } else { String::new() })
    }
}

impl App {
    /// Read the list first, so that the menu does not grow under the pointer. `false`: there is nothing to wait for.
    pub fn wait_for_jump(&mut self, m: &Menu, monitor: isize, x: f32, y: f32) -> bool {
        let (Menu::App(id) | Menu::One(id, _) | Menu::StartApp(id)) = m else { return false };
        if !self.st.cfg.bar.jumps || id.starts_with("steam:") {
            return false;
        }
        let (names, exe) = self.st.known_as(id);
        let turn = self.st.jump_list.turn + 1;
        self.st.jump_list = Jump { turn, of: id.clone(), exe, groups: vec![] };
        self.st.icons.borrow_mut().retain(|k, _| !k.starts_with(KEY));
        self.waiting_jump = Some(Waiting { menu: m.clone(), monitor, x, y });
        crate::jobs::jump(&self.link, turn, names);
        true
    }
    pub fn list_came(&mut self, turn: u64, groups: Vec<Group>) {
        if turn != self.st.jump_list.turn {
            return;
        }
        let Some(w) = self.waiting_jump.take() else { return };
        {
            // The pictures are on their way; nobody else has to look for them.
            let mut icons = self.st.icons.borrow_mut();
            for (g, group) in groups.iter().enumerate() {
                for i in 0..group.items.len() {
                    icons.entry(picture(turn, g, i)).or_insert(None);
                }
            }
        }
        self.st.jump_list.groups = groups;
        self.open_menu(What::Menu(w.menu), w.monitor, w.x, w.y);
    }
    pub fn listed(&mut self, group: usize, item: usize, at: crate::acts::At) {
        let Some(i) = self.st.jump_list.groups.get(group).and_then(|g| g.items.get(item)).cloned() else { return };
        if i.path.contains(":\\") && Path::new(&i.path).is_dir() {
            return self.act(Act::Url(i.path), at);
        }
        self.expect();
        self.close(false);
        let exe = self.st.jump_list.exe.clone();
        util::thread("jump", move || {
            jump::open(&i, &exe);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_platform::jump::Item;
    #[test]
    fn the_longest_group_gives_way() {
        let group = |n: usize| Group { name: Name::Recent, items: (0..n).map(|i| Item::new(&i.to_string(), "")).collect() };
        let all = [group(5), group(3), group(2)];
        assert_eq!(fit(&all, 1000.0, 20.0, 30.0), [5, 3, 2]);
        assert_eq!(fit(&all, 280.0, 20.0, 30.0), [3, 2, 2]);
        assert_eq!(fit(&all, 0.0, 20.0, 30.0), [0, 0, 0]);
        assert!(fit(&[], 0.0, 20.0, 30.0).is_empty());
    }
    #[test]
    fn an_app_is_known_by_its_windows_first() {
        let look = util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps.push(smooth_platform::apps::App { id: "Browser".into(), target: r"D:\Browser\browser.exe".into(), ..Default::default() });
        assert_eq!(st.known_as("Browser"), (vec!["Browser".to_string(), r"D:\Browser\browser.exe".into()], r"D:\Browser\browser.exe".into()));
        st.wins.push(smooth_platform::wins::Win { hwnd: 5, title: "x".into(), aumid: "Browser.Work".into(), exe: r"D:\Browser\browser.exe".into(), pid: 1, minimized: false, monitor: 0 });
        st.owner.insert(5, "Browser".into());
        assert_eq!(st.known_as("Browser").0[..2], ["Browser.Work", "Browser"]);
        assert_eq!(st.known_as("Some_123!App"), (vec!["Some_123!App".to_string()], String::new()));
    }
}
