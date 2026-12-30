//! Folders on the bar: several pinned apps behind one icon. The pins stay a plain list, and a folder only says which of
//! them belong together, so nothing that asks for the pins has to know about it. It stands where the first of its apps is.
use crate::start::{Folder, Tile};
use crate::tasks::{put, Task};

const KEY: &str = "folder:";
/// The most room between the middle of an icon and the pointer that has another one to put into it.
const NEAR: f32 = 14.0;
/// So far beyond the middle the pointer goes before the icons change places. Until then it can rest on one.
const BEYOND: f32 = 8.0;
/// Once the two would become a folder, a small movement does not change that.
const HOLD: f32 = 19.0;

/// What stands for a folder where the others have the id of an app.
pub fn key(folder: u32) -> String {
    format!("{KEY}{folder}")
}
pub fn of_key(key: &str) -> Option<u32> {
    key.strip_prefix(KEY)?.parse().ok()
}
pub fn holding<'a>(folders: &'a [Folder], app: &str) -> Option<&'a Folder> {
    folders.iter().find(|f| f.apps.iter().any(|a| a == app))
}

/// The buttons of the bar with one for each folder, which has the windows of all its apps.
pub fn gather(tasks: Vec<Task>, folders: &[Folder]) -> Vec<Task> {
    let mut out: Vec<Task> = vec![];
    for t in tasks {
        let Some(f) = holding(folders, &t.id) else {
            out.push(t);
            continue;
        };
        let id = key(f.id);
        match out.iter_mut().find(|o| o.id == id) {
            Some(o) => o.windows.extend(t.windows),
            None => out.push(Task { id, windows: t.windows, pinned: true }),
        }
    }
    out
}

/// Move a button to the place of another. Both are apps or the keys of folders, and a folder takes all of its apps along.
pub fn shift(order: &mut Vec<String>, folders: &[Folder], from: &str, to: &str) -> bool {
    let name = |id: &String| holding(folders, id).map_or_else(|| id.clone(), |f| key(f.id));
    let mut rows: Vec<(String, Vec<String>)> = vec![];
    for id in order.iter() {
        let n = name(id);
        match rows.iter_mut().find(|r| r.0 == n) {
            Some(r) => r.1.push(id.clone()),
            None => rows.push((n, vec![id.clone()])),
        }
    }
    let at = |k: &str| rows.iter().position(|r| r.0 == k);
    let (Some(a), Some(b)) = (at(from), at(to)) else { return false };
    crate::layout::move_item(&mut rows, a, b);
    *order = rows.into_iter().flat_map(|r| r.1).collect();
    a != b
}

/// Where a held icon goes: to the place of number `Ok`, or into number `Err` if the pointer stays there. `centres` rise.
/// `held`: the one it is about to go into already.
pub fn aim(centres: &[f32], from: usize, x: f32, held: Option<usize>) -> Result<usize, usize> {
    if let Some(i) = held.filter(|i| centres.get(*i).is_some_and(|c| (x - c).abs() < HOLD)) {
        return Err(i);
    }
    // Seen from the place it has now.
    let way = if x < centres[from] { -1.0 } else { 1.0 };
    let over = centres.iter().position(|c| (-NEAR..=BEYOND).contains(&((x - c) * way)));
    match over.filter(|i| *i != from) {
        Some(i) => Err(i),
        None => Ok(crate::layout::drop_index(centres, from, x)),
    }
}

fn free_name(folders: &[Folder], base: &str) -> String {
    let taken = |n: &str| folders.iter().any(|f| f.name == n);
    let more = (2..).map(|n| format!("{base} ({n})"));
    std::iter::once(base.to_string()).chain(more).find(|n| !taken(n)).unwrap()
}

/// Put an app into a folder, or into a new one with another app, and next to them in the arrangement. Returns the folder.
pub fn group(folders: &mut Vec<Folder>, order: &mut Vec<String>, app: &str, onto: &Tile, name: &str) -> Option<u32> {
    let there = match onto {
        Tile::App(other) => holding(folders, other).map(|f| f.id),
        Tile::Folder(id) => Some(folders.iter().find(|f| f.id == *id)?.id),
    };
    if matches!(onto, Tile::App(o) if o == app) {
        return None;
    }
    if there.is_some() && holding(folders, app).map(|f| f.id) == there {
        return there;
    }
    folders.iter_mut().for_each(|f| f.apps.retain(|a| a != app));
    let id = there.unwrap_or_else(|| (1..).find(|id| folders.iter().all(|f| f.id != *id)).unwrap());
    if let (None, Tile::App(other)) = (there, onto) {
        let name = free_name(folders, name);
        folders.push(Folder { id, name, apps: vec![other.clone()] });
    }
    let f = folders.iter_mut().find(|f| f.id == id)?;
    for a in f.apps.iter().filter(|a| !order.contains(a)).cloned().collect::<Vec<_>>() {
        order.push(a);
    }
    let last = order.iter().rev().find(|o| f.apps.contains(o)).cloned();
    put(order, &[app.to_string()], last.as_deref());
    f.apps.push(app.into());
    Some(id)
}

/// Take an app out of its folder. It stands right behind it then.
pub fn take_out(folders: &mut [Folder], order: &mut Vec<String>, app: &str) {
    let Some(f) = folders.iter_mut().find(|f| f.apps.iter().any(|a| a == app)) else { return };
    f.apps.retain(|a| a != app);
    let last = order.iter().rev().find(|o| f.apps.contains(o)).cloned();
    if order.iter().any(|o| o == app) && last.is_some() {
        put(order, &[app.to_string()], last.as_deref());
    }
}

/// Only pinned apps are in folders, each in one, and a folder with a single app is only in the way.
pub fn repair(folders: &mut Vec<Folder>, pins: &[String]) {
    let (mut apps, mut ids) = (std::collections::HashSet::new(), std::collections::HashSet::new());
    folders.retain_mut(|f| {
        f.apps.retain(|a| pins.contains(a) && !apps.contains(a));
        let mut own = std::collections::HashSet::new();
        f.apps.retain(|a| own.insert(a.clone()));
        if f.apps.len() < 2 {
            return false;
        }
        apps.extend(own);
        if !ids.insert(f.id) {
            f.id = (1..).find(|id| ids.insert(*id)).unwrap();
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }
    fn folder(id: u32, apps: &str) -> Folder {
        Folder { id, name: "Work".into(), apps: all(apps) }
    }
    fn app(s: &str) -> Tile {
        Tile::App(s.into())
    }

    #[test]
    fn a_folder_stands_where_its_first_app_is_and_has_all_their_windows() {
        let t = |id: &str, w: &[isize]| Task { id: id.into(), windows: w.to_vec(), pinned: true };
        let now = gather(vec![t("a", &[]), t("b", &[1]), t("c", &[2]), t("d", &[3, 4])], &[folder(7, "d b")]);
        assert_eq!(now, [t("a", &[]), t("folder:7", &[1, 3, 4]), t("c", &[2])]);
        assert_eq!((of_key("folder:7"), of_key("a")), (Some(7), None));
    }
    #[test]
    fn a_folder_moves_with_all_its_apps() {
        let f = [folder(1, "b c")];
        let mut o = all("a b c d");
        assert!(shift(&mut o, &f, "folder:1", "d"));
        assert_eq!(o, all("a d b c"));
        assert!(shift(&mut o, &f, "a", "folder:1"));
        assert_eq!(o, all("d b c a"), "nothing lands between them");
        assert!(!shift(&mut o, &f, "a", "gone"));
        // Without folders it is an ordinary move.
        assert!(shift(&mut o, &[], "d", "c"));
        assert_eq!(o, all("b c d a"));
    }
    #[test]
    fn an_icon_can_rest_on_another_and_still_pass_it() {
        let c = [0.0, 42.0, 84.0];
        assert_eq!(aim(&c, 0, 5.0, None), Ok(0));
        assert_eq!(aim(&c, 0, 30.0, None), Err(1));
        assert_eq!(aim(&c, 0, 52.0, None), Ok(1), "past it, they change places");
        assert_eq!(aim(&c, 0, 52.0, Some(1)), Err(1), "but not once they belong together");
        assert_eq!(aim(&c, 0, 62.0, Some(1)), Ok(1));
        assert_eq!(aim(&c, 2, 50.0, None), Err(1));
        assert_eq!(aim(&c, 2, 32.0, None), Ok(1));
        assert_eq!(aim(&c, 1, 42.0, None), Ok(1), "it does not rest on itself");
    }
    #[test]
    fn apps_go_in_and_out() {
        let (mut f, mut o) = (vec![], all("a b c d"));
        assert_eq!(group(&mut f, &mut o, "d", &app("a"), "New"), Some(1));
        assert_eq!((f[0].apps.clone(), o.clone()), (all("a d"), all("a d b c")));
        assert_eq!(group(&mut f, &mut o, "c", &Tile::Folder(1), "New"), Some(1));
        assert_eq!((f[0].apps.clone(), o.clone()), (all("a d c"), all("a d c b")));
        assert_eq!(group(&mut f, &mut o, "c", &Tile::Folder(1), "New"), Some(1), "already there");
        assert_eq!(f[0].apps, all("a d c"));
        assert_eq!(group(&mut f, &mut o, "b", &app("b"), "New"), None);
        assert_eq!(group(&mut f, &mut o, "b", &Tile::Folder(9), "New"), None);
        // One that was only used lately has no place yet.
        assert_eq!(group(&mut f, &mut o, "e", &app("b"), "New"), Some(2));
        assert_eq!((f[1].name.as_str(), o.clone()), ("New (2)", all("a d c b e")));
        take_out(&mut f, &mut o, "a");
        assert_eq!((f[0].apps.clone(), o), (all("d c"), all("d c a b e")));
    }
    #[test]
    fn folders_hold_pins_and_never_just_one() {
        let mut f = vec![folder(1, "a b x"), folder(1, "b c d d"), folder(3, "e x")];
        repair(&mut f, &all("a b c d e"));
        assert_eq!(f, [folder(1, "a b"), folder(2, "c d")]);
        repair(&mut f, &all("a c d"));
        assert_eq!(f, [folder(2, "c d")]);
    }
}
