//! Start keeps a single ordered list of pins. A folder takes the place of its first app.
use crate::config::Bar;
use crate::layout::move_item;
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Main,
    Folder(String),
    /// Choose or create a folder for this app.
    Move(String),
    Rename(String),
}

impl Page {
    pub fn editing(&self) -> bool {
        matches!(self, Page::Move(_) | Page::Rename(_))
    }
    pub fn back(&self) -> Self {
        match self {
            Page::Rename(name) => Page::Folder(name.clone()),
            _ => Page::Main,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tile<'a> {
    App(&'a str),
    Folder(&'a str),
}

/// Tile indices belong to the visible page, not the flat list of app ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Before(usize),
    After(usize),
    Into(usize),
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drag {
    pub from: usize,
    pub to: Option<Target>,
}

impl Drag {
    /// The middle of a tile groups apps. Inside a folder, or carrying a folder,
    /// the entire tile is for reordering.
    pub fn over(&self, tile: usize, across: f32, can_group: bool) -> Option<Target> {
        if self.from == tile {
            None
        } else if can_group && (0.25..=0.75).contains(&across) {
            Some(Target::Into(tile))
        } else if across < 0.5 {
            Some(Target::Before(tile))
        } else {
            Some(Target::After(tile))
        }
    }
}

impl Bar {
    fn folder(&self, id: &str) -> Option<&str> {
        self.start_folders.get(id).map(|s| s.trim()).filter(|s| !s.is_empty())
    }

    pub fn start_tiles<'a>(&'a self, pins: &'a [String], page: &Page) -> Vec<Tile<'a>> {
        let mut shown = HashSet::new();
        pins.iter()
            .filter_map(|id| match (page, self.folder(id)) {
                (Page::Main, None) => Some(Tile::App(id)),
                (Page::Folder(name) | Page::Rename(name), Some(f)) if name == f => Some(Tile::App(id)),
                (Page::Main | Page::Move(_), Some(f)) if shown.insert(f) => Some(Tile::Folder(f)),
                _ => None,
            })
            .collect()
    }

    /// The first change in Start makes its pins independent of the bar.
    pub fn move_start_pin(&mut self, pins: &[String], id: &str, folder: &str) {
        let folder = folder.trim();
        if folder.is_empty() {
            self.start_folders.remove(id);
        } else if pins.iter().any(|p| p == id) {
            self.start_pins.get_or_insert_with(|| pins.to_vec());
            self.start_folders.insert(id.into(), folder.into());
        }
    }

    pub fn rename_folder(&mut self, old: &str, new: &str) -> bool {
        let new = new.trim();
        if new.is_empty() || (old != new && self.start_folders.values().any(|s| s.trim() == new)) {
            return false;
        }
        let mut found = false;
        for name in self.start_folders.values_mut().filter(|s| s.trim() == old) {
            *name = new.into();
            found = true;
        }
        found
    }

    /// Commit only on release. Keep the members of a folder together even if the
    /// original pins were interleaved. A new folder opens with its name selected.
    pub fn drop_start_pin(&mut self, pins: &[String], page: &Page, drag: Drag) -> Option<String> {
        let target = drag.to?;
        let from = drag.from;
        let mut groups: Vec<Vec<String>> = Vec::new();
        let mut folders = std::collections::HashMap::new();
        for id in pins {
            let index = self.folder(id).map_or(groups.len(), |name| *folders.entry(name.to_owned()).or_insert(groups.len()));
            if index == groups.len() {
                groups.push(vec![]);
            }
            groups[index].push(id.clone());
        }
        let within = match page {
            Page::Main => None,
            Page::Folder(name) => Some(*folders.get(name)?),
            _ => return None,
        };
        let count = within.map_or(groups.len(), |i| groups[i].len());
        if from >= count {
            return None;
        }
        let mut created = None;
        match target {
            Target::Before(i) | Target::After(i) if i < count && from != i => {
                let to = i + usize::from(target == Target::After(i)) - usize::from(from < i);
                if from == to {
                    return None;
                }
                if let Some(folder) = within {
                    move_item(&mut groups[folder], from, to);
                } else {
                    move_item(&mut groups, from, to);
                }
            }
            Target::Into(i) if within.is_none() && i < count && i != from => {
                let id = &groups[from][0];
                if self.folder(id).is_some() {
                    return None;
                }
                let first = &groups[i][0];
                let name = match self.folder(first) {
                    Some(name) => name.to_owned(),
                    None => {
                        let base = crate::i18n::tr("Folder");
                        let mut name = base.to_owned();
                        let mut n = 2;
                        while folders.contains_key(&name) {
                            name = format!("{base} {n}");
                            n += 1;
                        }
                        self.start_folders.insert(first.clone(), name.clone());
                        created = Some(name.clone());
                        name
                    }
                };
                self.start_folders.insert(id.clone(), name);
                let moved = groups[from].pop()?;
                groups[i].push(moved);
            }
            Target::Out => {
                let folder = within?;
                let id = groups[folder].remove(from);
                self.start_folders.remove(&id);
                groups.insert(folder + 1, vec![id]);
            }
            _ => return None,
        }
        self.start_pins = Some(groups.into_iter().flatten().collect());
        created
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use Tile::*;

    #[test]
    fn dragging_moves_groups_and_the_apps_in_them() {
        use Target::*;
        let mut c = Config::default();
        let b = &mut c.bar;
        let pins = ["a", "b", "c", "d", "e"].map(String::from);
        let drag = |from, to| Drag { from, to: Some(to) };
        let name = b.drop_start_pin(&pins, &Page::Main, drag(0, Into(2))).unwrap();
        let drop = |b: &mut Bar, page, from, to| b.drop_start_pin(&b.start_pins.clone().unwrap(), &page, drag(from, to));
        let order = |b: &Bar| b.start_pins.clone().unwrap();
        assert_eq!(order(b), ["b", "c", "a", "d", "e"]);
        drop(b, Page::Main, 0, Into(1));
        assert_eq!(order(b), ["c", "a", "b", "d", "e"]);
        let other = drop(b, Page::Main, 2, Into(1)).unwrap();
        assert_ne!(name, other);
        assert!(!b.rename_folder(&name, " "));
        assert!(!b.rename_folder(&name, &other));
        assert!(b.rename_folder(&name, "  Żółć  "));
        let inside = Page::Folder("Żółć".into());
        drop(b, Page::Main, 0, After(1));
        assert_eq!(order(b), ["d", "e", "c", "a", "b"]);
        drop(b, inside.clone(), 2, Before(0));
        assert_eq!(order(b), ["d", "e", "b", "c", "a"]);
        drop(b, inside.clone(), 0, Out);
        assert_eq!(b.start_tiles(&order(b), &Page::Main), [Folder(&other), Folder("Żółć"), App("b")]);
        drop(b, Page::Main, 2, Before(0));
        assert_eq!(order(b), ["b", "d", "e", "c", "a"]);
        assert!(b.pins.is_none());
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(saved, c);
        assert_eq!(saved.bar.start_tiles(&order(&saved.bar), &inside), [App("c"), App("a")]);
    }

    #[test]
    fn dragging_out_the_last_pin_dissolves_the_folder_in_place() {
        let mut b = Bar::default();
        let pins = ["a", "b", "c"].map(String::from);
        b.move_start_pin(&pins, "b", "Work");
        b.drop_start_pin(&pins, &Page::Folder("Work".into()), Drag { from: 0, to: Some(Target::Out) });
        assert!(b.start_folders.is_empty());
        assert_eq!(b.start_pins.unwrap(), pins);
    }

    #[test]
    fn a_cancelled_drag_keeps_start_following_the_bar() {
        let mut b = Bar::default();
        let pins = ["a", "b"].map(String::from);
        let drag = Drag { from: 0, to: None };
        assert_eq!(drag.over(0, 0.5, true), None);
        assert_eq!(drag.over(1, 0.5, true), Some(Target::Into(1)));
        assert_eq!(drag.over(1, 0.2, true), Some(Target::Before(1)));
        assert_eq!(drag.over(1, 0.6, false), Some(Target::After(1)));
        for to in [None, Some(Target::Before(1)), Some(Target::After(2)), Some(Target::Out), Some(Target::Into(0))] {
            b.drop_start_pin(&pins, &Page::Main, Drag { to, ..drag });
        }
        assert_eq!(b, Bar::default());
    }

    #[test]
    fn unpinning_and_repinning_does_not_put_an_app_back_in_its_old_folder() {
        let mut c = Config::default();
        c.bar.move_start_pin(&["a".into()], "a", "Tools");
        c.bar.start_pins = Some(vec![]);
        c.repair();
        assert!(c.bar.start_folders.is_empty());
        assert_eq!(c.bar.start_tiles(&["a".into()], &Page::Main), [App("a")]);
    }

    #[test]
    fn folders_keep_the_order_of_the_pins_and_disappear_when_empty() {
        let mut c = Config::default();
        let pins = ["a", "b", "c", "d"].map(String::from);
        let b = &mut c.bar;
        b.move_start_pin(&pins, "gone", "Work");
        assert!(b.start_pins.is_none());
        b.move_start_pin(&pins, "c", " Work ");
        b.move_start_pin(&pins, "a", "Work");
        b.move_start_pin(&pins, "d", "Games");
        assert_eq!(b.start_pins.as_deref(), Some(pins.as_slice()));
        assert_eq!(b.start_tiles(&pins, &Page::Main), [Folder("Work"), App("b"), Folder("Games")]);
        assert_eq!(b.start_tiles(&pins, &Page::Folder("Work".into())), [App("a"), App("c")]);
        assert_eq!(b.start_tiles(&pins, &Page::Move("b".into())), [Folder("Work"), Folder("Games")]);
        b.move_start_pin(&pins, "a", "Games");
        b.move_start_pin(&pins, "c", "  ");
        assert_eq!(b.start_tiles(&pins, &Page::Main), [Folder("Games"), App("b"), App("c")]);
        assert_eq!(Config::parse(&toml::to_string(&c).unwrap()), c);
    }
}
