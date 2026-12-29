//! All apps in Start: under letters, in the folders the Start menu of Windows has them in, and which letters there are.
use crate::search::fold;
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Letter(char),
    Folder {
        name: String,
        count: usize,
        open: bool,
    },
    /// The place in the list that was given, and whether it is shown inside a folder.
    App {
        at: usize,
        inside: bool,
    },
}

/// `#` in front for digits and signs, `…` at the end for writing without letters of its own, such as Chinese.
fn letter(name: &str) -> (u8, char) {
    match name.trim_start().chars().next().map(fold) {
        Some(c) if c.is_alphabetic() && (c as u32) < 0x2E80 => (1, c.to_uppercase().next().unwrap_or(c)),
        Some(c) if c.is_alphabetic() => (2, '…'),
        _ => (0, '#'),
    }
}
fn key(name: &str) -> String {
    name.trim_start().chars().map(fold).collect()
}

/// One tile of the grid of all apps: an app on its own, or a folder of apps.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    App(usize),
    Folder {
        name: String,
        /// The places of its apps, in the order they are shown opened in the list.
        apps: Vec<usize>,
    },
}

/// The top level of `apps`: every app alone or in its folder, sorted by the name shown for it.
/// A folder with a single app would only be in the way of it, so such an app stands alone.
fn grouped<'a>(apps: &[(&'a str, &'a str)]) -> Vec<(&'a str, Vec<usize>, bool)> {
    let mut folders: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, (_, f)) in apps.iter().enumerate().filter(|a| !a.1 .1.is_empty()) {
        folders.entry(key(f)).or_default().push(i);
    }
    folders.retain(|_, v| v.len() > 1);
    let alone = (0..apps.len()).filter(|&i| !folders.contains_key(&key(apps[i].1))).map(|i| (apps[i].0, vec![i], false));
    let mut top: Vec<(&str, Vec<usize>, bool)> = alone.collect();
    top.extend(folders.into_values().map(|v| (apps[v[0]].1, v, true)));
    top.sort_by_cached_key(|(name, v, _)| (letter(name).0, key(name), v[0]));
    top
}

/// The tiles of the grid of all apps: `apps` are names and folders, grouped as in the list.
pub fn grid(apps: &[(&str, &str)]) -> Vec<Cell> {
    grouped(apps)
        .into_iter()
        .map(|(name, mut v, folder)| {
            if folder {
                v.sort_by_cached_key(|&i| (key(apps[i].0), i));
                Cell::Folder { name: name.into(), apps: v }
            } else {
                Cell::App(v[0])
            }
        })
        .collect()
}

/// `apps` are names and folders. A folder with a single app would only be in the way of it.
pub fn rows(apps: &[(&str, &str)], open: &BTreeSet<String>) -> Vec<Row> {
    let top = grouped(apps);
    let (mut out, mut last) = (vec![], None);
    for (name, mut v, folder) in top {
        let l = letter(name).1;
        if last != Some(l) {
            last = Some(l);
            out.push(Row::Letter(l));
        }
        if folder {
            let open = open.contains(name);
            out.push(Row::Folder { name: name.into(), count: v.len(), open });
            if !open {
                continue;
            }
            v.sort_by_cached_key(|&i| (key(apps[i].0), i));
        }
        out.extend(v.into_iter().map(|at| Row::App { at, inside: folder }));
    }
    out
}

/// The letters names begin with, each once and with the place of its first name.
pub fn letters<'a>(names: impl Iterator<Item = &'a str>) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = vec![];
    for (i, n) in names.enumerate() {
        let l = letter(n).1;
        if !out.iter().any(|o| o.0 == l) {
            out.push((l, i));
        }
    }
    out
}

/// Which folder an app is in, and where that folder is, from the shortcuts in the Start menu:
/// their names, and their folders with their places if they are in one.
/// A name that is found in more than one folder belongs to none of them, and a place that is
/// found in more than one folder is not trusted either; the folder of two places is still known.
pub fn homes(shortcuts: Vec<(String, Option<(String, String)>)>) -> (HashMap<String, String>, HashMap<String, String>) {
    let kept = |out: &mut HashMap<String, Option<String>>, name: &str, place: &Option<String>| {
        out.entry(name.to_lowercase()).and_modify(|f| *f = f.take().filter(|f| Some(f) == place.as_ref())).or_insert_with(|| place.clone());
    };
    let (mut folders, mut places) = (HashMap::new(), HashMap::new());
    for (name, folder) in shortcuts {
        let (folder, place) = match folder {
            Some((name, at)) => (Some(name), Some(at)),
            None => (None, None),
        };
        kept(&mut folders, &name, &folder);
        kept(&mut places, &name, &place);
    }
    let known = |out: HashMap<String, Option<String>>| out.into_iter().filter_map(|(name, place)| Some((name, place?))).collect();
    (known(folders), known(places))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(apps: &[(&str, &str)], open: &[&str]) -> Vec<String> {
        let open = open.iter().map(|s| s.to_string()).collect();
        let line = |r| match r {
            Row::Letter(c) => format!("[{c}]"),
            Row::Folder { name, count, open } => format!("{}{name} {count}", if open { "v " } else { "> " }),
            Row::App { at, inside } => format!("{}{}", if inside { "  " } else { "" }, apps[at].0),
        };
        rows(apps, &open).into_iter().map(line).collect()
    }

    #[test]
    fn letters_and_folders() {
        let apps = [("Word", ""), ("ÁNYK", ""), ("Android Studio", "Android Studio"), ("Debuggable Package Manager", "Visual Studio"), ("7-Zip", "7-Zip"), ("Blend", "Visual Studio")];
        let closed = ["[#]", "7-Zip", "[A]", "Android Studio", "ÁNYK", "[V]", "> Visual Studio 2", "[W]", "Word"];
        assert_eq!(show(&apps, &[]), closed);
        assert_eq!(show(&apps, &["Visual Studio"])[6..9], ["v Visual Studio 2", "  Blend", "  Debuggable Package Manager"]);
        assert!(show(&[], &[]).is_empty());
    }
    #[test]
    fn grid_groups_what_the_list_groups() {
        let apps = [("Word", ""), ("ÁNYK", ""), ("Android Studio", "Android Studio"), ("Debuggable Package Manager", "Visual Studio"), ("7-Zip", "7-Zip"), ("Blend", "visual studio")];
        assert_eq!(grid(&apps), [Cell::App(4), Cell::App(2), Cell::App(1), Cell::Folder { name: "Visual Studio".into(), apps: vec![5, 3] }, Cell::App(0),]);
        assert!(grid(&[]).is_empty());
        assert_eq!(grid(&[("b", ""), ("a", "")]), [Cell::App(1), Cell::App(0)], "without folders the names decide");
    }
    #[test]
    fn other_writing() {
        assert_eq!(show(&[("微信", ""), ("Яндекс", ""), ("Zoom", ""), ("메모장", "")], &[]), ["[Z]", "Zoom", "[Я]", "Яндекс", "[…]", "微信", "메모장"]);
    }
    #[test]
    fn every_app_is_there_once() {
        let apps = [("a", "X"), ("b", "x"), ("c", "Y"), ("a", ""), ("", ""), ("a", "X")];
        let open = ["X".to_string()].into();
        let mut at: Vec<usize> = rows(&apps, &open).iter().filter_map(|r| if let Row::App { at, .. } = r { Some(*at) } else { None }).collect();
        at.sort();
        assert_eq!(at, [0, 1, 2, 3, 4, 5]);
    }
    #[test]
    fn a_letter_leads_to_its_first_app() {
        assert_eq!(letters(["7-Zip", "9x", "Ägypten", "Audio", "Édith", "Яндекс", "微信", "메모장"].into_iter()), [('#', 0), ('A', 2), ('E', 4), ('Я', 5), ('…', 6)]);
    }
    #[test]
    fn homes_of_apps() {
        let s = |n: &str, f: Option<(&str, &str)>| (n.to_string(), f.map(|(name, at)| (name.to_string(), at.to_string())));
        let (h, p) = homes(vec![
            s("Excel", None),
            s("Blend", Some(("VS", r"C:\VS"))),
            s("blend", Some(("VS", r"C:\VS"))),
            s("Help", Some(("VS", r"C:\VS"))),
            s("Help", Some(("Git", r"C:\Git"))),
            s("Help", Some(("Git", r"C:\Git"))),
            s("Excel", Some(("Office", r"C:\Office"))),
            s("Twin", Some(("VS", r"C:\VS"))),
            s("Twin", Some(("VS", r"D:\VS"))),
        ]);
        assert_eq!(h, [("blend".to_string(), "VS".to_string()), ("twin".to_string(), "VS".to_string())].into());
        assert_eq!(p, [("blend".to_string(), r"C:\VS".to_string())].into(), "one folder under two places has no trusted place");
    }
}
