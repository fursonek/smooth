//! Windows Search, optionally supplemented by a local file name index.
mod fast;
pub use fast::Fast;
pub use smooth_core::file_index::Hit;
use windows::core::*;
use windows::Storage::Search::*;
use windows::Storage::*;

/// Files and folders under the user's profile whose name contains every word of `query`.
pub fn search(query: &str, max: usize) -> Result<Vec<Hit>> {
    search_while(query, max, || true)
}
pub fn search_while(query: &str, max: usize, current: impl Fn() -> bool) -> Result<Vec<Hit>> {
    let Some((home, names)) = home().zip(names(query)) else { return Ok(vec![]) };
    find(&home, &names, query, max, &current)
}
/// The same everywhere else, for those who let Windows index more than their own folders. A disk it does not index has
/// nothing to say, and says so at once.
pub fn elsewhere(query: &str, max: usize) -> Vec<Hit> {
    elsewhere_while(query, max, || true)
}
pub fn elsewhere_while(query: &str, max: usize, current: impl Fn() -> bool) -> Vec<Hit> {
    let Some((home, names)) = home().zip(names(query)) else { return vec![] };
    let filter = format!("{names} AND NOT System.ItemPathDisplay:~<\"{home}\\\"");
    let mut out = vec![];
    for disk in crate::stats::fixed() {
        if out.len() >= max || !current() {
            break;
        }
        out.extend(find(&format!("{disk}:\\"), &filter, query, max - out.len(), &current).unwrap_or_default());
    }
    out
}

/// What programs keep for themselves, and shortcuts to apps, which are found as apps.
const OF_NO_USE: [&str; 2] = [r"\AppData\", r"\Start Menu\"];

fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty())
}
/// The question to the index: every word somewhere in the name.
fn names(query: &str) -> Option<String> {
    let words: Vec<String> = query.split_whitespace().map(|w| w.replace(['"', '*', '(', ')', ':'], "")).filter(|w| !w.is_empty()).collect();
    (!words.is_empty()).then(|| words.iter().map(|w| format!("System.FileName:~=\"{w}\"")).collect::<Vec<_>>().join(" AND "))
}
fn find(dir: &str, filter: &str, query: &str, max: usize, current: &impl Fn() -> bool) -> Result<Vec<Hit>> {
    let o = QueryOptions::new()?;
    o.SetFolderDepth(FolderDepth::Deep)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    o.SetUserSearchFilter(&HSTRING::from(filter))?;
    let sort = o.SortOrder()?;
    sort.Clear()?;
    sort.Append(&SortEntry { PropertyName: h!("System.DateModified").clone(), AscendingOrder: false })?;
    let dir = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.join()?;
    let results = dir.CreateItemQueryWithOptions(&o)?;
    let ext = smooth_core::file_index::extension(query).map(str::to_lowercase);
    let mut hits = Vec::new();
    let mut offset = 0;
    // Windows counts every row, including excluded paths. Only count usable matches toward a page.
    while hits.len() < max && current() {
        let count = (max - hits.len()).clamp(32, 128) as u32;
        let items = results.GetItemsAsync(offset, count)?.join()?;
        let read = items.Size()?;
        hits.extend(
            items
                .into_iter()
                .filter_map(|i| Some(Hit { name: i.Name().ok()?.to_string(), path: i.Path().ok()?.to_string(), folder: i.IsOfType(StorageItemTypes::Folder).unwrap_or(false) }))
                .filter(|h| !h.path.is_empty() && !OF_NO_USE.iter().any(|p| h.path.contains(p)))
                .filter(|h| ext.as_ref().is_none_or(|e| h.name.to_lowercase().ends_with(e)))
                .take(max - hits.len()),
        );
        if read < count {
            break;
        }
        offset += read;
    }
    Ok(hits)
}
