//! The history and the site icons that browsers keep on this computer. Nothing is written there, and nothing is fetched.
use crate::sqlite::Db;
use smooth_core::sites::{find, Browser, BROWSERS};
use std::path::PathBuf;

/// The files with this name in all profiles of a browser.
fn files(b: &Browser, name: &str) -> Vec<PathBuf> {
    let Some(all) = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(b.folder)) else { return vec![] };
    std::fs::read_dir(all).into_iter().flatten().flatten().map(|e| e.path().join(name)).filter(|f| f.is_file()).collect()
}

/// The website of the page with this title, if the browser remembers it. It writes a visit down some ten seconds late, and one in a
/// private window never.
pub fn site(b: &Browser, page: &str) -> Option<String> {
    let sql = c"SELECT url, title, last_visit_time FROM urls WHERE title <> '' ORDER BY last_visit_time DESC LIMIT ?1";
    let mut all: Vec<_> = files(b, "History").iter().filter_map(|f| Db::open_busy(f)?.rows(sql, 10_000)).flatten().collect();
    // Of several profiles the one used last.
    all.sort_by_key(|r| std::cmp::Reverse(r[2].parse::<i64>().unwrap_or(0)));
    find(page, all.iter().map(|r| (r[0].as_str(), r[1].as_str())))
}

/// The icon of a website, as a picture file: the one most of its pages have, as big as there is.
pub fn icon(host: &str) -> Option<Vec<u8>> {
    // '0' follows '/', so this is everything below the address, and found by its index.
    let sql = c"SELECT b.image_data FROM favicon_bitmaps b JOIN (SELECT icon_id, COUNT(*) AS n FROM icon_mapping
        WHERE page_url >= ?1 || '/' AND page_url < ?1 || '0' GROUP BY icon_id) m ON m.icon_id = b.icon_id
        WHERE LENGTH(b.image_data) > 0 ORDER BY m.n DESC, b.width DESC LIMIT 1";
    let files: Vec<_> = BROWSERS.iter().flat_map(|b| files(b, "Favicons")).collect();
    let dbs: Vec<_> = files.iter().filter_map(|f| Db::open_busy(f)).collect();
    ["https://", "https://www.", "http://", "http://www."].iter().find_map(|start| dbs.iter().find_map(|db| db.bytes(sql, &format!("{start}{host}"))))
}
