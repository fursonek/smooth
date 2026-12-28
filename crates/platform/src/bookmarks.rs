//! The bookmarks browsers keep on this computer. Nothing is written there, and no browser notices.
use crate::sqlite::Db;
use smooth_core::bookmarks::{chromium, unique, Bookmark, MAX};
use std::ffi::CStr;
use std::path::{Path, PathBuf};

const CHROMIUM: [&str; 3] = [r"Google\Chrome\User Data", r"Microsoft\Edge\User Data", r"BraveSoftware\Brave-Browser\User Data"];
/// At some hundred bytes each, even 20 000 of them are a fraction of this.
const TOO_BIG: u64 = 32 << 20;

/// A tag is a second entry for the same page, without a title, so those come last.
const FIREFOX: &CStr = c"
SELECT b.title, p.url FROM moz_bookmarks b JOIN moz_places p ON p.id = b.fk
WHERE b.type = 1 AND p.url LIKE 'http%' ORDER BY b.title IS NULL, b.id LIMIT ?1";

/// Of every browser and every profile, each address once.
pub fn read() -> Vec<Bookmark> {
    let dir = |name| std::env::var_os(name).map(PathBuf::from);
    from(dir("LOCALAPPDATA").as_deref(), dir("APPDATA").as_deref())
}
fn from(local: Option<&Path>, roaming: Option<&Path>) -> Vec<Bookmark> {
    let mut all = vec![];
    for profile in local.iter().flat_map(|l| CHROMIUM.map(|b| l.join(b))).flat_map(folders) {
        // Chrome has a second file for those that belong to an account.
        for name in ["Bookmarks", "AccountBookmarks"] {
            let file = profile.join(name);
            if file.metadata().is_ok_and(|m| m.is_file() && m.len() <= TOO_BIG) {
                all.extend(std::fs::read_to_string(file).map(|t| chromium(&t)).unwrap_or_default());
            }
        }
    }
    for profile in roaming.map(|r| r.join(r"Mozilla\Firefox\Profiles")).into_iter().flat_map(folders) {
        all.extend(firefox(&profile.join("places.sqlite")).unwrap_or_default());
    }
    unique(all)
}
fn folders(dir: PathBuf) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir())
}
/// Firefox locks this file for as long as it runs. Reading it the usual way while Firefox is closed could be in its way
/// when it starts, and leaves two files in the profile. The newest bookmarks may be missing until Firefox tidies up.
fn firefox(file: &Path) -> Option<Vec<Bookmark>> {
    let rows = Db::open_as_is(file)?.rows(FIREFOX, MAX as i64)?;
    Some(rows.iter().filter_map(|r| Bookmark::new(&r[0], &r[1])).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn titles(v: &[Bookmark]) -> Vec<&str> {
        v.iter().map(|b| b.title.as_str()).collect()
    }
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("smooth-bookmarks {name} %41#ż-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }
    #[test]
    fn every_profile_of_every_browser_is_read() {
        let dir = folder("profiles");
        let put = |path: &str, text: String| {
            let p = dir.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        let page = |n: &str| format!(r#"{{"roots":{{"other":{{"children":[{{"name":"{n}","url":"https://{n}.example/"}},{{"name":"twice","url":"https://twice.example/"}}]}}}}}}"#);
        put(r"Google\Chrome\User Data\Default\Bookmarks", page("a"));
        put(r"Google\Chrome\User Data\Profile 1\AccountBookmarks", page("b"));
        put(r"Google\Chrome\User Data\Crashpad\settings.dat", page("no"));
        put(r"Google\Chrome\User Data\Bookmarks", page("no"));
        put(r"Microsoft\Edge\User Data\Default\Bookmarks", "{".into());
        put(r"Microsoft\Edge\User Data\Profile 2\Bookmarks", page("c") + &" ".repeat(TOO_BIG as usize));
        put(r"BraveSoftware\Brave-Browser\User Data\Default\Bookmarks", page("d"));
        put(r"Mozilla\Firefox\Profiles\x.default\places.sqlite", "not a database".into());
        assert_eq!(titles(&from(Some(&dir), Some(&dir))), ["a", "twice", "b", "d"]);
        assert!(from(None, None).is_empty() && from(Some(&dir.join("none")), Some(&dir.join("none"))).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn firefox_is_read_while_it_keeps_its_database_locked() {
        let dir = folder("firefox");
        let profile = dir.join(r"Mozilla\Firefox\Profiles\x.default-release");
        std::fs::create_dir_all(&profile).unwrap();
        let file = profile.join("places.sqlite");
        let there = || std::fs::read_dir(&profile).unwrap().count();
        let running = Db::made(
            &file,
            &[
                c"PRAGMA locking_mode = EXCLUSIVE",
                c"PRAGMA journal_mode = WAL",
                c"CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR)",
                c"CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, position INTEGER, title LONGVARCHAR)",
                c"INSERT INTO moz_places VALUES (1, 'https://a.example/', 'x'), (2, 'javascript:x', ''), (3, 'https://seen.example/', 'only visited'), (4, 'https://b.example/', '')",
                // A tag, a page, one that runs something, a folder, one without a title.
                c"INSERT INTO moz_bookmarks VALUES (1, 1, 1, 4, 0, NULL), (2, 1, 1, 3, 0, 'Zażółć'), (3, 1, 2, 3, 1, 'no'), (4, 2, NULL, 3, 2, 'Folder'), (5, 1, 4, 3, 3, NULL)",
                c"PRAGMA wal_checkpoint(TRUNCATE)",
                c"INSERT INTO moz_bookmarks VALUES (6, 1, 3, 3, 4, 'new')",
            ],
        );
        let before = there();
        assert!(Db::open(&file).and_then(|db| db.rows(FIREFOX, 9)).is_none(), "it is locked");
        assert_eq!(titles(&from(None, Some(&dir))), ["Zażółć", "https://b.example/"]);
        assert!(running.rows(c"INSERT INTO moz_bookmarks VALUES (7, 1, 3, 3, 5, 'newer')", 0).is_some(), "the one that has it is not disturbed");
        assert_eq!(there(), before);
        drop(running);
        assert_eq!(titles(&from(None, Some(&dir))), ["Zażółć", "new", "https://b.example/"]);
        assert_eq!(there(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
