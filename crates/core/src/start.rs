//! Start keeps a single ordered list of pins. A folder takes the place of its first app.
use crate::config::Bar;
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Main,
    Folder(String),
    /// Choose or create a folder for this app.
    Move(String),
}

#[derive(Debug, PartialEq)]
pub enum Tile<'a> {
    App(&'a str),
    Folder(&'a str),
}

impl Bar {
    pub fn start_tiles<'a>(&'a self, pins: &'a [String], page: &Page) -> Vec<Tile<'a>> {
        let mut shown = HashSet::new();
        pins.iter()
            .filter_map(|id| {
                let folder = self.start_folders.get(id).map(|s| s.trim()).filter(|s| !s.is_empty());
                match (page, folder) {
                    (Page::Main, None) => Some(Tile::App(id)),
                    (Page::Folder(name), Some(f)) if name == f => Some(Tile::App(id)),
                    (Page::Main | Page::Move(_), Some(f)) if shown.insert(f) => Some(Tile::Folder(f)),
                    _ => None,
                }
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use Tile::*;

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
