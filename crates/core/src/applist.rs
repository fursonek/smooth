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

/// The letters that signs without one of their own are read with, such as `W` for the Chinese 微. Which one it is depends
/// on the language.
pub type Initials = HashMap<char, char>;

/// Where the writing begins that needs `Initials`.
const EAST: u32 = 0x2E80;
/// The sign a name begins with, if it needs one of them.
pub fn eastern(name: &str) -> Option<char> {
    name.trim_start().chars().next().filter(|c| c.is_alphabetic() && *c as u32 >= EAST)
}
/// The letter of a sign, from the name Windows has for the group it belongs to: `あ`, or `拼音W` for Chinese in the order of
/// its sounds. In the order of its strokes, `13筆`, there is none.
pub fn initial(sign: char, group: &str) -> Option<char> {
    let last = group.chars().last().filter(|c| c.is_alphabetic())?;
    let chinese = matches!(sign as u32, 0x3400..=0x9FFF | 0xF900..=0xFAFF | 0x20000..);
    (group.chars().count() == 1 || chinese && last.is_ascii_uppercase()).then_some(last)
}
/// `#` in front for digits and signs, `…` at the end for writing without letters.
fn letter(name: &str, initials: &Initials) -> (u8, char) {
    if let Some(c) = eastern(name) {
        return initials.get(&c).map_or((3, '…'), |l| (if l.is_ascii() { 1 } else { 2 }, *l));
    }
    match name.trim_start().chars().next().map(fold) {
        Some(c) if c.is_alphabetic() => (1, c.to_uppercase().next().unwrap_or(c)),
        _ => (0, '#'),
    }
}
/// A name with its letter in front where that is not written, to put it in order by.
fn read(name: &str, initials: &Initials) -> String {
    let letter = eastern(name).and_then(|c| initials.get(&c));
    letter.into_iter().copied().chain(name.trim_start().chars()).collect()
}
fn key(name: &str, initials: &Initials) -> (u8, String) {
    (letter(name, initials).0, read(name, initials).chars().map(fold).collect())
}

/// Where a name goes in the grid, which has no folders.
pub fn order(name: &str, initials: &Initials) -> (u8, String) {
    (letter(name, initials).0, crate::search::plain(&read(name, initials)))
}

/// `apps` are names and folders. A folder with a single app would only be in the way of it.
pub fn rows(apps: &[(&str, &str)], open: &BTreeSet<String>, initials: &Initials) -> Vec<Row> {
    let key = |name: &str| key(name, initials);
    // Search and sorting ignore accents, but distinct Windows folder names do not.
    let folder_key = |name: &str| name.to_lowercase();
    let mut folders: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, (_, f)) in apps.iter().enumerate().filter(|a| !a.1 .1.is_empty()) {
        folders.entry(folder_key(f)).or_default().push(i);
    }
    folders.retain(|_, v| v.len() > 1);
    let alone = (0..apps.len()).filter(|&i| !folders.contains_key(&folder_key(apps[i].1))).map(|i| (apps[i].0, vec![i], false));
    let mut top: Vec<(&str, Vec<usize>, bool)> = alone.collect();
    top.extend(folders.into_values().map(|v| (apps[v[0]].1, v, true)));
    top.sort_by_cached_key(|(name, v, _)| (key(name), v[0]));
    let (mut out, mut last) = (vec![], None);
    for (name, mut v, folder) in top {
        let l = letter(name, initials).1;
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
pub fn letters<'a>(names: impl Iterator<Item = &'a str>, initials: &Initials) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = vec![];
    for (i, n) in names.enumerate() {
        let l = letter(n, initials).1;
        if !out.iter().any(|o| o.0 == l) {
            out.push((l, i));
        }
    }
    out
}

/// The shell can include the shortcut extension in the display name.
pub fn shortcut_name(name: &str) -> &str {
    name.rsplit_once('.').filter(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("lnk")).map_or(name, |(stem, _)| stem)
}

/// Which folder an app is in, from the shortcuts in the Start menu: their names, and their folders if they are in one.
/// A name that is found in more than one place belongs to none of them.
pub fn homes(shortcuts: Vec<(String, Option<String>)>) -> HashMap<String, String> {
    let mut out: HashMap<String, Option<String>> = HashMap::new();
    for (name, folder) in shortcuts {
        out.entry(name.to_lowercase()).and_modify(|f| *f = f.take().filter(|f| Some(f) == folder.as_ref())).or_insert(folder);
    }
    out.into_iter().filter_map(|(name, folder)| Some((name, folder?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_shortcut_suffix_is_hidden() {
        for (name, shown) in [("foobar2000.lnk", "foobar2000"), ("程式.2.LNK", "程式.2"), ("A.lnk.bak", "A.lnk.bak"), (".lnk", ".lnk"), ("Notepad", "Notepad")] {
            assert_eq!(shortcut_name(name), shown);
        }
    }

    fn show(apps: &[(&str, &str)], open: &[&str]) -> Vec<String> {
        show_with(apps, open, &[])
    }
    fn show_with(apps: &[(&str, &str)], open: &[&str], initials: &[(char, char)]) -> Vec<String> {
        let open = open.iter().map(|s| s.to_string()).collect();
        let line = |r| match r {
            Row::Letter(c) => format!("[{c}]"),
            Row::Folder { name, count, open } => format!("{}{name} {count}", if open { "v " } else { "> " }),
            Row::App { at, inside } => format!("{}{}", if inside { "  " } else { "" }, apps[at].0),
        };
        rows(apps, &open, &initials.iter().copied().collect()).into_iter().map(line).collect()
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
    fn folder_identity_preserves_accents() {
        let apps = [("One", "Cafe"), ("Two", "CAFE"), ("Three", "Café"), ("Four", "CAFÉ")];
        assert_eq!(show(&apps, &[]), ["[C]", "> Cafe 2", "> Café 2"]);
        assert_eq!(show(&apps, &["Café"]), ["[C]", "> Cafe 2", "v Café 2", "  Four", "  Three"]);
        assert_eq!(show(&[("One", "Cafe"), ("Two", "Café")], &[]), ["[O]", "One", "[T]", "Two"]);
    }
    #[test]
    fn other_writing() {
        assert_eq!(show(&[("微信", ""), ("Яндекс", ""), ("Zoom", ""), ("메모장", "")], &[]), ["[Z]", "Zoom", "[Я]", "Яндекс", "[…]", "微信", "메모장"]);
    }
    #[test]
    fn writing_without_letters_is_under_the_one_it_is_read_with() {
        let apps = [("Word", ""), ("微信", ""), ("Xbox", ""), ("百度网盘", "百度"), ("百度", "百度"), ("Beta", ""), ("메모장", ""), ("グラフ", ""), ("東京", ""), ("7-Zip", "")];
        let initials = [('微', 'W'), ('百', 'B'), ('메', 'ㅁ'), ('グ', 'く')];
        let list = ["[#]", "7-Zip", "[B]", "Beta", "> 百度 2", "[W]", "Word", "微信", "[X]", "Xbox", "[く]", "グラフ", "[ㅁ]", "메모장", "[…]", "東京"];
        assert_eq!(show_with(&apps, &[], &initials), list);
        assert_eq!(show(&[("…more", ""), ("Zoom", "")], &[]), ["[#]", "…more", "[Z]", "Zoom"]);
        let initials = initials.into();
        let mut names = apps.map(|a| a.0);
        names.sort_by_cached_key(|n| order(n, &initials));
        assert_eq!(letters(names.into_iter(), &initials), [('#', 0), ('B', 1), ('W', 4), ('X', 6), ('く', 7), ('ㅁ', 8), ('…', 9)]);
        // Both signs are without a letter here, and one of them comes before ㅁ and one after it.
        let mut names = ["東京", "메모장", "ひらがな", "【A】", "Word"];
        names.sort_by_cached_key(|n| order(n, &initials));
        assert_eq!(letters(names.into_iter(), &initials), [('#', 0), ('W', 1), ('ㅁ', 2), ('…', 3)]);
    }
    #[test]
    fn a_group_of_windows_has_a_letter_or_none() {
        assert_eq!([('微', "拼音W"), ('ア', "あ"), ('메', "ㅁ"), ('Ａ', "A")].map(|(c, g)| initial(c, g)), [Some('W'), Some('あ'), Some('ㅁ'), Some('A')]);
        assert_eq!([('微', "13筆"), ('東', "漢字"), ('微', "漢字/汉字"), ('메', "拼音W"), ('微', "&"), ('微', "")].map(|(c, g)| initial(c, g)), [None; 6]);
        assert_eq!(["微信", " グラフ", "Word", "7-Zip", "Яндекс", "《书》", ""].map(eastern), [Some('微'), Some('グ'), None, None, None, None, None]);
    }
    #[test]
    fn every_app_is_there_once() {
        let apps = [("a", "X"), ("b", "x"), ("c", "Y"), ("a", ""), ("", ""), ("a", "X")];
        let open = ["X".to_string()].into();
        let mut at: Vec<usize> = rows(&apps, &open, &Initials::new()).iter().filter_map(|r| if let Row::App { at, .. } = r { Some(*at) } else { None }).collect();
        at.sort();
        assert_eq!(at, [0, 1, 2, 3, 4, 5]);
    }
    #[test]
    fn a_letter_leads_to_its_first_app() {
        assert_eq!(letters(["7-Zip", "9x", "Ägypten", "Audio", "Édith", "Яндекс", "微信", "메모장"].into_iter(), &Initials::new()), [('#', 0), ('A', 2), ('E', 4), ('Я', 5), ('…', 6)]);
    }
    #[test]
    fn homes_of_apps() {
        let s = |n: &str, f: Option<&str>| (n.to_string(), f.map(str::to_string));
        let h = homes(vec![s("Excel", None), s("Blend", Some("VS")), s("blend", Some("VS")), s("Help", Some("VS")), s("Help", Some("Git")), s("Help", Some("Git")), s("Excel", Some("Office"))]);
        assert_eq!(h, [("blend".to_string(), "VS".to_string())].into());
    }
}
