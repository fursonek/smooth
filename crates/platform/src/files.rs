//! Finding files through the index Windows already keeps. Nothing is indexed here.
use crate::util;
use smooth_core::date::{minutes, Date, DAY};
use smooth_core::query::{self, Query};
use windows::core::*;
use windows::Storage::Search::*;
use windows::Storage::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub folder: bool,
}

/// Files and folders under the user's profile whose name contains every word of `query`, and that pass its filters.
pub fn search(query: &str, max: usize) -> Result<Vec<Hit>> {
    let Some((home, names)) = home().zip(names(query)) else { return Ok(vec![]) };
    find(&home, &names, max)
}
/// The same everywhere else, for those who let Windows index more than their own folders. A disk it does not index has
/// nothing to say, and says so at once.
pub fn elsewhere(query: &str, max: usize) -> Vec<Hit> {
    let Some((home, names)) = home().zip(names(query)) else { return vec![] };
    let filter = format!("{names} AND NOT System.ItemPathDisplay:~<\"{home}\\\"");
    let mut out = vec![];
    for disk in crate::stats::fixed() {
        if out.len() < max {
            out.extend(find(&format!("{disk}:\\"), &filter, max - out.len()).unwrap_or_default());
        }
    }
    out
}

/// What programs keep for themselves, and shortcuts to apps, which are found as apps.
const OF_NO_USE: [&str; 2] = [r"\AppData\", r"\Start Menu\"];

pub(crate) fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty())
}
fn names(query: &str) -> Option<String> {
    asked(&query::parse(query, Date::of(util::local_now())), &util::to_utc)
}
/// The question to the index: every word somewhere in the name, and all the filters. A backslash would take the quote after it along.
fn asked(q: &Query, to_utc: &dyn Fn(i64) -> i64) -> Option<String> {
    let words = q.words.split_whitespace().map(|w| w.replace(['"', '*', '(', ')', ':', '\\'], "")).filter(|w| !w.is_empty());
    let mut all: Vec<String> = words.map(|w| format!("System.FileName:~=\"{w}\"")).collect();
    if !q.exts.is_empty() {
        all.push(format!("({})", q.exts.iter().map(|e| format!("System.FileExtension:=\".{e}\"")).collect::<Vec<_>>().join(" OR ")));
    }
    all.extend(q.size.0.map(|n| format!("System.Size:>={n}")));
    all.extend(q.size.1.map(|n| format!("System.Size:<={n}")));
    // A full moment in UTC, because the index takes `2026-12-01` without a complaint and answers with files of other days.
    let moment = |local: i64| {
        let t = to_utc(local);
        format!("{}T{:02}:{:02}:00Z", Date::of(t).key(), minutes(t) / 60, minutes(t) % 60)
    };
    all.extend(q.changed.0.map(|d| format!("System.DateModified:>={}", moment(d.at(0)))));
    all.extend(q.changed.1.map(|d| format!("System.DateModified:<{}", moment(d.at(0) + DAY))));
    (!all.is_empty()).then(|| all.join(" AND "))
}
fn find(dir: &str, filter: &str, max: usize) -> Result<Vec<Hit>> {
    let o = QueryOptions::new()?;
    o.SetFolderDepth(FolderDepth::Deep)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    o.SetUserSearchFilter(&HSTRING::from(filter))?;
    let sort = o.SortOrder()?;
    sort.Clear()?;
    sort.Append(&SortEntry { PropertyName: h!("System.DateModified").clone(), AscendingOrder: false })?;
    let dir = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.join()?;
    let items = dir.CreateItemQueryWithOptions(&o)?.GetItemsAsync(0, max as u32)?.join()?;
    Ok(items
        .into_iter()
        .filter_map(|i| Some(Hit { name: i.Name().ok()?.to_string(), path: i.Path().ok()?.to_string(), folder: i.IsOfType(StorageItemTypes::Folder).unwrap_or(false) }))
        .filter(|h| !h.path.is_empty() && !OF_NO_USE.iter().any(|p| h.path.contains(p)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Two hours ahead of UTC until the clocks change on 25 October 2026, then one.
    fn ask(text: &str) -> Option<String> {
        asked(&query::parse(text, Date::new(2026, 12, 24)), &|t| t - if t < Date::new(2026, 10, 25).at(180) { 7200 } else { 3600 })
    }
    #[test]
    fn words_and_filters_become_one_question() {
        for (text, want) in [
            ("annual report", r#"System.FileName:~="annual" AND System.FileName:~="report""#),
            ("ext:pdf", r#"(System.FileExtension:=".pdf")"#),
            ("cat ext:JPG,png", r#"System.FileName:~="cat" AND (System.FileExtension:=".jpg" OR System.FileExtension:=".png")"#),
            ("size:>10mb", "System.Size:>=10485761"),
            ("size:1kb..2kb", "System.Size:>=1024 AND System.Size:<=2048"),
            ("report ext:", r#"System.FileName:~="report""#),
        ] {
            assert_eq!(ask(text).as_deref(), Some(want), "{text}");
        }
        for nothing in ["", "  ", "ext:", "size:abc dm:foo", "\"\" ()", r"\"] {
            assert_eq!(ask(nothing), None, "{nothing}");
        }
    }
    #[test]
    fn a_day_begins_and_ends_by_the_clock_on_the_wall() {
        for (text, want) in [
            ("dm:today", "System.DateModified:>=2026-12-23T23:00:00Z AND System.DateModified:<2026-12-24T23:00:00Z"),
            ("dm:2026-10-25", "System.DateModified:>=2026-10-24T22:00:00Z AND System.DateModified:<2026-10-25T23:00:00Z"),
            ("dm:>2026-12-01", "System.DateModified:>=2026-12-01T23:00:00Z"),
            ("dm:<2026-08", "System.DateModified:<2026-07-31T22:00:00Z"),
        ] {
            assert_eq!(ask(text).as_deref(), Some(want), "{text}");
        }
    }
    #[test]
    fn nothing_typed_gets_out_of_its_quotes() {
        assert_eq!(ask(r#"a"b" OR *"#).as_deref(), Some(r#"System.FileName:~="ab" AND System.FileName:~="OR""#));
        assert_eq!(ask(r"C:\x\ ext:pdf").as_deref(), Some(r#"System.FileName:~="Cx" AND (System.FileExtension:=".pdf")"#));
        assert_eq!(ask(r#"ext:pdf"OR,p) size:>1"b dm:2026-12-01") a"#).as_deref(), Some(r#"System.FileName:~="a""#));
    }
    #[test]
    fn local_time_goes_to_utc_and_back() {
        for day in 0..366 {
            let noon = Date::new(2026, 1, 1).add(day).at(720);
            assert_eq!(util::to_local(util::to_utc(noon)), noon);
        }
    }
}
