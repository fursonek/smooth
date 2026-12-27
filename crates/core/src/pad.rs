//! Launchpad: the apps somebody has chosen, in the order they were put in, some of them in folders.
//! An app is in it only once.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Item {
    App(String),
    Folder(Folder),
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    #[serde(default)]
    pub name: String,
    pub apps: Vec<String>,
}

/// What is on the pointer. A folder goes by its place.
#[derive(Clone, Debug, PartialEq)]
pub enum Held {
    App(String),
    Folder(usize),
}
/// Where it would go. Places are counted as they are before the move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drop {
    /// Before the item that is there now.
    Gap(usize),
    /// Together with this one: into the folder, or into a new one with this app.
    Into(usize),
    /// Into this folder, before the app that is there now.
    Inside(usize, usize),
}

pub fn has(v: &[Item], id: &str) -> bool {
    v.iter().any(|i| match i {
        Item::App(a) => a == id,
        Item::Folder(f) => f.apps.iter().any(|a| a == id),
    })
}
/// The folder an app is in.
pub fn folder_of(v: &[Item], id: &str) -> Option<usize> {
    v.iter().position(|i| matches!(i, Item::Folder(f) if f.apps.iter().any(|a| a == id)))
}
pub fn remove(v: &mut Vec<Item>, id: &str) {
    take(v, id, None);
}
/// Take an app away everywhere but in the item at `keep`. A folder goes with its last app.
fn take(v: &mut Vec<Item>, id: &str, keep: Option<usize>) {
    let mut at = 0;
    v.retain_mut(|i| {
        at += 1;
        if Some(at - 1) == keep {
            return true;
        }
        match i {
            Item::App(a) => a != id,
            Item::Folder(f) => {
                f.apps.retain(|a| a != id);
                !f.apps.is_empty()
            }
        }
    });
}
/// Put it in, or take it out if it is there.
pub fn toggle(v: &mut Vec<Item>, id: &str) {
    if has(v, id) {
        remove(v, id);
    } else {
        v.push(Item::App(id.into()));
    }
}
/// Put it into a folder, or take it out if it is in this one. Says where the folder is now, if it still is.
pub fn toggle_in(v: &mut Vec<Item>, at: usize, id: &str) -> Option<usize> {
    let Some(Item::Folder(f)) = v.get(at) else { return None };
    if f.apps.iter().any(|a| a == id) {
        let last = f.apps.len() == 1;
        remove(v, id);
        return (!last).then_some(at);
    }
    put(v, &Held::App(id.into()), Drop::Into(at));
    folder_of(v, id)
}
/// A folder of its own for an app, where the app was.
pub fn group(v: &mut [Item], id: &str) {
    if let Some(i) = v.iter_mut().find(|i| matches!(i, Item::App(a) if a == id)) {
        *i = Item::Folder(Folder { name: String::new(), apps: vec![id.into()] });
    }
}
/// The apps of a folder take its place.
pub fn ungroup(v: &mut Vec<Item>, at: usize) {
    if let Some(Item::Folder(f)) = v.get(at).cloned() {
        v.splice(at..=at, f.apps.into_iter().map(Item::App));
    }
}

pub fn put(v: &mut Vec<Item>, held: &Held, to: Drop) {
    match (held, to) {
        (Held::Folder(from), Drop::Gap(to)) if *from < v.len() => {
            let f = v.remove(*from);
            let to = if to > *from { to - 1 } else { to };
            v.insert(to.min(v.len()), f);
        }
        // There are no folders in folders.
        (Held::Folder(_), _) => {}
        (Held::App(id), Drop::Gap(to)) => {
            let to = to.min(v.len());
            v.insert(to, Item::App(id.clone()));
            take(v, id, Some(to));
        }
        (Held::App(id), Drop::Into(to)) => {
            match v.get_mut(to) {
                Some(Item::App(a)) if a == id => return,
                Some(i @ Item::App(_)) => {
                    let Item::App(a) = i.clone() else { return };
                    *i = Item::Folder(Folder { name: String::new(), apps: vec![a, id.clone()] });
                }
                Some(Item::Folder(f)) if !f.apps.contains(id) => f.apps.push(id.clone()),
                _ => return,
            }
            take(v, id, Some(to));
        }
        (Held::App(id), Drop::Inside(folder, to)) => {
            let Some(Item::Folder(f)) = v.get_mut(folder) else { return };
            let from = f.apps.iter().position(|a| a == id);
            f.apps.retain(|a| a != id);
            let to = if from.is_some_and(|x| x < to) { to - 1 } else { to };
            f.apps.insert(to.min(f.apps.len()), id.clone());
            take(v, id, Some(folder));
        }
    }
}

/// A file written by hand may name an app twice.
pub fn tidy(v: &mut Vec<Item>) {
    let mut seen = std::collections::HashSet::new();
    v.retain_mut(|i| match i {
        Item::App(a) => seen.insert(a.clone()),
        Item::Folder(f) => {
            f.apps.retain(|a| seen.insert(a.clone()));
            !f.apps.is_empty()
        }
    });
}

/// Every app in it, wherever it is.
pub fn each(v: &mut [Item], mut f: impl FnMut(&mut String)) {
    for i in v {
        match i {
            Item::App(a) => f(a),
            Item::Folder(x) => x.apps.iter_mut().for_each(&mut f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `a (b c) d`
    fn pad(s: &str) -> Vec<Item> {
        let mut v = vec![];
        let mut open: Option<Vec<String>> = None;
        for w in s.replace('(', "( ").replace(')', " )").split_whitespace() {
            match (w, &mut open) {
                ("(", _) => open = Some(vec![]),
                (")", o) => v.push(Item::Folder(Folder { name: String::new(), apps: o.take().unwrap() })),
                (w, Some(o)) => o.push(w.into()),
                (w, None) => v.push(Item::App(w.into())),
            }
        }
        v
    }
    fn show(v: &[Item]) -> String {
        let one = |i: &Item| match i {
            Item::App(a) => a.clone(),
            Item::Folder(f) => format!("({})", f.apps.join(" ")),
        };
        v.iter().map(one).collect::<Vec<_>>().join(" ")
    }
    fn after(s: &str, held: Held, to: Drop) -> String {
        let mut v = pad(s);
        put(&mut v, &held, to);
        show(&v)
    }
    fn app(s: &str) -> Held {
        Held::App(s.into())
    }
    #[test]
    fn apps_move() {
        assert_eq!(after("a b c", app("a"), Drop::Gap(3)), "b c a");
        assert_eq!(after("a b c", app("c"), Drop::Gap(0)), "c a b");
        assert_eq!(after("a b c", app("b"), Drop::Gap(1)), "a b c");
        assert_eq!(after("a b c", app("b"), Drop::Gap(2)), "a b c");
        assert_eq!(after("a b c", app("b"), Drop::Gap(99)), "a c b");
        assert_eq!(after("(a b) c", Held::Folder(0), Drop::Gap(2)), "c (a b)");
        assert_eq!(after("c (a b)", Held::Folder(1), Drop::Gap(0)), "(a b) c");
        assert_eq!(after("(a) (b)", Held::Folder(0), Drop::Into(1)), "(a) (b)");
        assert_eq!(after("a", Held::Folder(7), Drop::Gap(0)), "a");
    }
    #[test]
    fn apps_go_in_and_out_of_folders() {
        assert_eq!(after("a b c", app("a"), Drop::Into(2)), "b (c a)");
        assert_eq!(after("a b c", app("c"), Drop::Into(0)), "(a c) b");
        assert_eq!(after("a b", app("a"), Drop::Into(0)), "a b");
        assert_eq!(after("(a b) c", app("c"), Drop::Into(0)), "(a b c)");
        assert_eq!(after("(a b) c", app("a"), Drop::Into(0)), "(a b) c");
        assert_eq!(after("(a b) c", app("a"), Drop::Gap(2)), "(b) c a");
        assert_eq!(after("(a) c", app("a"), Drop::Gap(2)), "c a", "an empty folder goes");
        assert_eq!(after("(a) c", app("a"), Drop::Into(1)), "(c a)");
        assert_eq!(after("(a b c)", app("a"), Drop::Inside(0, 3)), "(b c a)");
        assert_eq!(after("(a b c)", app("c"), Drop::Inside(0, 0)), "(c a b)");
        assert_eq!(after("x (a)", app("x"), Drop::Inside(1, 0)), "(x a)");
        assert_eq!(after("x a", app("x"), Drop::Inside(1, 0)), "x a");
    }
    #[test]
    fn apps_are_chosen_for_a_folder() {
        let mut v = pad("a (x) b (c d)");
        assert_eq!((toggle_in(&mut v, 3, "a"), show(&v).as_str()), (Some(2), "(x) b (c d a)"), "it was before the folder");
        assert_eq!((toggle_in(&mut v, 2, "x"), show(&v).as_str()), (Some(1), "b (c d a x)"));
        assert_eq!((toggle_in(&mut v, 1, "new"), show(&v).as_str()), (Some(1), "b (c d a x new)"));
        assert_eq!((toggle_in(&mut v, 1, "c"), show(&v).as_str()), (Some(1), "b (d a x new)"));
        assert_eq!(toggle_in(&mut v, 0, "c"), None);
        let mut v = pad("(a) b");
        assert_eq!((toggle_in(&mut v, 0, "a"), show(&v).as_str()), (None, "b"));
    }
    #[test]
    fn the_rest() {
        let mut v = pad("a (b c)");
        toggle(&mut v, "b");
        toggle(&mut v, "d");
        assert_eq!(show(&v), "a (c) d");
        assert!(has(&v, "c") && !has(&v, "b"));
        assert_eq!((folder_of(&v, "c"), folder_of(&v, "a")), (Some(1), None));
        group(&mut v, "a");
        ungroup(&mut v, 1);
        assert_eq!(show(&v), "(a) c d");
        ungroup(&mut v, 1);
        assert_eq!(show(&v), "(a) c d");
        let mut v = pad("a (a b) b ()");
        tidy(&mut v);
        assert_eq!(show(&v), "a (b)");
    }
}
