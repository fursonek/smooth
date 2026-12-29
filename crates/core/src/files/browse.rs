//! Pure file-browser state: sorting, filtering, selection, history and request IDs.
use std::cmp::Ordering;
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Kind,
    Modified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub ascending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self { key: SortKey::Name, ascending: true }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub folder: bool,
    pub size: Option<u64>,
    pub modified: Option<i64>,
}

/// How UIA selection operations change an entry's selected state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionMode {
    Replace,
    Add,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activation {
    OpenFile(PathBuf),
    EnterFolder(PathBuf),
    None,
}

#[derive(Debug, Default)]
pub struct Tracker {
    active: Option<u64>,
}

impl Tracker {
    pub fn begin(&mut self) -> u64 {
        let id = NEXT_ID.fetch_add(1, AtomicOrdering::Relaxed);
        self.active = Some(id);
        id
    }
    pub fn accept(&mut self, id: u64) -> bool {
        if self.active == Some(id) {
            self.active = None;
            true
        } else {
            false
        }
    }
    pub fn cancel(&mut self) {
        self.active = None;
    }
    pub fn active(&self) -> Option<u64> {
        self.active
    }
}

/// Clamp the viewport and, when needed, move it just enough to keep the cursor visible.
pub fn scroll_window(total: usize, cursor: Option<usize>, top: usize, rows: usize) -> Range<usize> {
    if total == 0 || rows == 0 {
        return 0..0;
    }
    let max_top = total.saturating_sub(rows);
    let mut new_top = top.min(max_top);
    if let Some(cursor) = cursor.map(|c| c.min(total - 1)) {
        if cursor < new_top {
            new_top = cursor;
        } else if cursor >= new_top.saturating_add(rows) {
            new_top = cursor.saturating_add(1).saturating_sub(rows);
        }
    }
    new_top = new_top.min(max_top);
    new_top..new_top.saturating_add(rows).min(total)
}

#[derive(Debug)]
pub struct Browser {
    folder: PathBuf,
    entries: Vec<Entry>,
    lower_names: Vec<String>,
    lower_exts: Vec<Option<String>>,
    visible: Vec<usize>,
    history: Vec<PathBuf>,
    ahead: Vec<PathBuf>,
    query: String,
    query_lower: String,
    sort: Sort,
    cursor: Option<usize>,
    anchor: Option<usize>,
    selected: Vec<bool>,
    pending_reveal: Option<PathBuf>,
}

impl Browser {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            entries: Vec::new(),
            lower_names: Vec::new(),
            lower_exts: Vec::new(),
            visible: Vec::new(),
            history: Vec::new(),
            ahead: Vec::new(),
            query: String::new(),
            query_lower: String::new(),
            sort: Sort::default(),
            cursor: None,
            anchor: None,
            selected: Vec::new(),
            pending_reveal: None,
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn visible_indices(&self) -> &[usize] {
        &self.visible
    }
    pub fn query(&self) -> &str {
        &self.query
    }
    pub fn sort(&self) -> Sort {
        self.sort
    }
    pub fn cursor(&self) -> Option<&Path> {
        self.cursor.and_then(|i| self.entries.get(i)).map(|e| e.path.as_path())
    }
    pub fn is_selected(&self, index: usize) -> bool {
        self.selected.get(index).copied().unwrap_or(false)
    }
    pub fn selected_count(&self) -> usize {
        self.selected.iter().filter(|&&flag| flag).count()
    }
    pub fn selected(&self) -> Vec<PathBuf> {
        self.entries.iter().enumerate().filter(|(i, _)| self.selected.get(*i).copied().unwrap_or(false)).map(|(_, e)| e.path.clone()).collect()
    }

    fn refresh_derived(&mut self) {
        self.lower_names = self.entries.iter().map(|e| e.name.to_lowercase()).collect();
        self.lower_exts = self.entries.iter().map(|e| if e.folder { None } else { e.path.extension().map(|x| x.to_string_lossy().to_lowercase()) }).collect();
    }

    fn rebuild_visible(&mut self) {
        let mut visible: Vec<usize> = (0..self.entries.len()).filter(|&i| self.query_lower.is_empty() || self.lower_names[i].contains(&self.query_lower)).collect();
        let (entries, lower_names, lower_exts, sort) = (&self.entries, &self.lower_names, &self.lower_exts, self.sort);
        visible.sort_unstable_by(|&a, &b| {
            let folders = match (entries[a].folder, entries[b].folder) {
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                _ => Ordering::Equal,
            };
            if folders != Ordering::Equal {
                return folders;
            }
            let asc = sort.ascending;
            let ea = &entries[a];
            let eb = &entries[b];
            let value_order = match sort.key {
                SortKey::Name => {
                    let o = lower_names[a].cmp(&lower_names[b]);
                    if asc {
                        o
                    } else {
                        o.reverse()
                    }
                }
                SortKey::Size => match (ea.size, eb.size) {
                    (Some(x), Some(y)) => {
                        if asc {
                            x.cmp(&y)
                        } else {
                            y.cmp(&x)
                        }
                    }
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                },
                SortKey::Kind => match (&lower_exts[a], &lower_exts[b]) {
                    (Some(x), Some(y)) => {
                        let o = x.cmp(y);
                        if asc {
                            o
                        } else {
                            o.reverse()
                        }
                    }
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                },
                SortKey::Modified => match (ea.modified, eb.modified) {
                    (Some(x), Some(y)) => {
                        if asc {
                            x.cmp(&y)
                        } else {
                            y.cmp(&x)
                        }
                    }
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                },
            };
            value_order.then_with(|| lower_names[a].cmp(&lower_names[b])).then_with(|| entries[a].name.cmp(&entries[b].name)).then_with(|| entries[a].path.cmp(&entries[b].path))
        });
        self.visible = visible;
    }

    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        let old_cursor_path = self.cursor.and_then(|i| self.entries.get(i)).map(|e| e.path.clone());
        let old_anchor_path = self.anchor.and_then(|i| self.entries.get(i)).map(|e| e.path.clone());
        let old_selected_paths: Vec<PathBuf> = self.entries.iter().enumerate().filter(|(i, _)| self.selected.get(*i).copied().unwrap_or(false)).map(|(_, e)| e.path.clone()).collect();
        let reveal_path = self.pending_reveal.clone();
        self.entries = entries;
        self.refresh_derived();

        let mut flags = vec![false; self.entries.len()];
        if !old_selected_paths.is_empty() {
            let selected_paths: HashSet<&Path> = old_selected_paths.iter().map(PathBuf::as_path).collect();
            for (i, entry) in self.entries.iter().enumerate() {
                flags[i] = selected_paths.contains(entry.path.as_path());
            }
        }
        self.cursor = old_cursor_path.as_deref().and_then(|path| self.entries.iter().position(|e| e.path == path));
        self.anchor = old_anchor_path.as_deref().and_then(|path| self.entries.iter().position(|e| e.path == path));
        if let Some(reveal) = reveal_path {
            if self.query_lower.is_empty() {
                if let Some(index) = self.entries.iter().position(|e| e.path == reveal) {
                    flags.fill(false);
                    flags[index] = true;
                    self.cursor = Some(index);
                    self.anchor = Some(index);
                    self.pending_reveal = None;
                }
            }
        }
        self.selected = flags;
        self.rebuild_visible();
    }

    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_string();
        self.query_lower = query.trim().to_lowercase();
        self.pending_reveal = None;
        self.selected.fill(false);
        self.cursor = None;
        self.anchor = None;
        self.rebuild_visible();
    }

    pub fn set_sort(&mut self, sort: Sort) {
        self.sort = sort;
        self.rebuild_visible();
    }

    pub fn toggle_sort(&mut self, key: SortKey) {
        if self.sort.key == key {
            self.sort.ascending = !self.sort.ascending;
        } else {
            self.sort = Sort { key, ascending: true };
        }
        self.rebuild_visible();
    }

    fn select_only(&mut self, index: usize) {
        self.selected.fill(false);
        if let Some(flag) = self.selected.get_mut(index) {
            *flag = true;
        }
        self.cursor = Some(index);
    }

    /// UIA selection operations work on a visible entry by path, never by stale row number.
    pub fn select_path(&mut self, path: &std::path::Path, mode: SelectionMode) -> bool {
        let Some(index) = self.entries.iter().position(|e| e.path.as_path() == path) else { return false };
        if !self.visible.contains(&index) {
            return false;
        }
        self.pending_reveal = None;
        match mode {
            SelectionMode::Replace => self.select_only(index),
            SelectionMode::Add => {
                if let Some(flag) = self.selected.get_mut(index) {
                    *flag = true;
                }
                self.cursor = Some(index);
            }
            SelectionMode::Remove => {
                if let Some(flag) = self.selected.get_mut(index) {
                    *flag = false;
                }
                self.cursor = Some(index);
            }
        }
        self.anchor = Some(index);
        true
    }

    /// Focus an entry without changing its selection (UIA SetFocus).
    pub fn focus_path(&mut self, path: &std::path::Path) -> bool {
        let Some(index) = self.entries.iter().position(|e| e.path.as_path() == path) else { return false };
        if !self.visible.contains(&index) {
            return false;
        }
        self.pending_reveal = None;
        self.cursor = Some(index);
        self.anchor = Some(index);
        true
    }

    pub fn click(&mut self, position: usize, ctrl: bool, shift: bool) {
        let Some(&index) = self.visible.get(position) else {
            return;
        };
        self.pending_reveal = None;
        if ctrl {
            if let Some(flag) = self.selected.get_mut(index) {
                *flag = !*flag;
            }
            self.cursor = Some(index);
            self.anchor = Some(index);
            return;
        }
        if shift {
            if let Some(anchor) = self.anchor {
                if let Some(anchor_pos) = self.visible.iter().position(|&i| i == anchor) {
                    let start = anchor_pos.min(position);
                    let end = anchor_pos.max(position);
                    self.selected.fill(false);
                    for &i in &self.visible[start..=end] {
                        self.selected[i] = true;
                    }
                    self.cursor = Some(index);
                    return;
                }
            }
        }
        self.select_only(index);
        self.anchor = Some(index);
    }

    /// Cursor position among the visible rows, if any.
    pub fn cursor_position(&self) -> Option<usize> {
        let cursor = self.cursor?;
        self.visible.iter().position(|&i| i == cursor)
    }

    fn cursor_to(&mut self, position: usize, extend: bool) {
        let Some(&index) = self.visible.get(position) else {
            return;
        };
        self.pending_reveal = None;
        if extend {
            let anchor = self.anchor.or(self.cursor).unwrap_or(index);
            if let Some(anchor_pos) = self.visible.iter().position(|&i| i == anchor) {
                let (start, end) = (anchor_pos.min(position), anchor_pos.max(position));
                self.selected.fill(false);
                for &i in &self.visible[start..=end] {
                    self.selected[i] = true;
                }
                self.cursor = Some(index);
                return;
            }
        }
        self.select_only(index);
        self.anchor = Some(index);
    }

    /// Move the cursor by visible rows; `extend` keeps the anchor so Shift+arrows select a range.
    pub fn move_cursor(&mut self, delta: i32, extend: bool) {
        if self.visible.is_empty() {
            return;
        }
        let current = self.cursor_position();
        let last = self.visible.len() - 1;
        let next = match current {
            None => {
                if delta < 0 {
                    last
                } else {
                    0
                }
            }
            Some(position) => {
                if delta >= 0 {
                    position.saturating_add(delta as usize).min(last)
                } else {
                    position.saturating_sub(delta.unsigned_abs() as usize)
                }
            }
        };
        self.cursor_to(next, extend);
    }

    /// Home/End: jump to the first or last visible row, extending a selection when asked.
    pub fn jump_cursor(&mut self, end: bool, extend: bool) {
        if self.visible.is_empty() {
            return;
        }
        self.cursor_to(if end { self.visible.len() - 1 } else { 0 }, extend);
    }

    pub fn select_all(&mut self) {
        if self.visible.is_empty() {
            return;
        }
        self.selected.fill(false);
        for &index in &self.visible {
            if let Some(flag) = self.selected.get_mut(index) {
                *flag = true;
            }
        }
        let first = self.visible[0];
        self.cursor = Some(first);
        self.anchor = Some(first);
        self.pending_reveal = None;
    }

    pub fn clear_selection(&mut self) {
        self.selected.fill(false);
        self.cursor = None;
        self.anchor = None;
        self.pending_reveal = None;
    }

    pub fn activate(&mut self, position: usize) -> Activation {
        let Some(&index) = self.visible.get(position) else {
            return Activation::None;
        };
        let e = &self.entries[index];
        if e.folder {
            Activation::EnterFolder(e.path.clone())
        } else {
            Activation::OpenFile(e.path.clone())
        }
    }

    pub fn reveal(&mut self, path: PathBuf) {
        if !self.query_lower.is_empty() {
            self.query.clear();
            self.query_lower.clear();
            self.rebuild_visible();
        }
        if let Some(index) = self.entries.iter().position(|e| e.path == path) {
            self.select_only(index);
            self.anchor = Some(index);
            self.pending_reveal = None;
        } else {
            self.pending_reveal = Some(path);
        }
    }

    fn clear_rows(&mut self) {
        self.entries.clear();
        self.lower_names.clear();
        self.lower_exts.clear();
        self.visible.clear();
        self.selected.clear();
        self.cursor = None;
        self.anchor = None;
        self.query.clear();
        self.query_lower.clear();
        self.pending_reveal = None;
    }

    pub fn navigate(&mut self, folder: PathBuf) {
        if folder == self.folder {
            return;
        }
        self.history.push(self.folder.clone());
        self.folder = folder;
        self.ahead.clear();
        self.clear_rows();
    }

    pub fn can_back(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn can_forward(&self) -> bool {
        !self.ahead.is_empty()
    }

    pub fn can_up(&self) -> bool {
        self.folder.parent().is_some()
    }

    pub fn back(&mut self) -> Option<PathBuf> {
        let prev = self.history.pop()?;
        let current = std::mem::replace(&mut self.folder, prev.clone());
        self.ahead.push(current);
        self.clear_rows();
        Some(prev)
    }

    pub fn forward(&mut self) -> Option<PathBuf> {
        let next = self.ahead.pop()?;
        let current = std::mem::replace(&mut self.folder, next.clone());
        self.history.push(current);
        self.clear_rows();
        Some(next)
    }

    pub fn up(&mut self) -> Option<PathBuf> {
        let parent = self.folder.parent()?.to_path_buf();
        self.navigate(parent.clone());
        Some(parent)
    }

    pub fn crumbs(&self) -> Vec<(String, PathBuf)> {
        let mut parts: Vec<PathBuf> = self.folder.ancestors().map(Path::to_path_buf).collect();
        parts.reverse();
        parts
            .into_iter()
            .map(|p| {
                let label = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned());
                (label, p)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn file(name: &str, size: Option<u64>, modified: Option<i64>) -> Entry {
        Entry { name: name.into(), path: PathBuf::from(format!(r"C:\d\{name}")), folder: false, size, modified }
    }
    #[test]
    fn folders_stay_first_and_name_sort_is_case_insensitive() {
        let mut b = Browser::new(PathBuf::from(r"C:\d"));
        b.set_entries(vec![
            Entry { name: "zeta".into(), path: r"C:\d\zeta".into(), folder: true, size: None, modified: None },
            Entry { name: "Alpha".into(), path: r"C:\d\Alpha".into(), folder: true, size: None, modified: None },
            Entry { name: "b.txt".into(), path: r"C:\d\b.txt".into(), folder: false, size: Some(2), modified: None },
        ]);
        b.set_sort(Sort { key: SortKey::Name, ascending: true });
        assert_eq!(b.visible_indices(), &[1, 0, 2]);
        b.set_sort(Sort { key: SortKey::Name, ascending: false });
        assert_eq!(b.visible_indices(), &[0, 1, 2]);
        b.toggle_sort(SortKey::Name);
        assert_eq!(b.visible_indices(), &[1, 0, 2]);
        assert_eq!(b.sort(), Sort { key: SortKey::Name, ascending: true });
    }

    #[test]
    fn selection_click_shift_ctrl_filter_and_refresh() {
        let mut b = Browser::new(PathBuf::from(r"C:\d"));
        b.set_entries(vec![file("a", Some(1), None), file("b", Some(1), None), file("c", Some(1), None)]);
        b.click(0, false, false);
        b.click(2, false, true);
        assert_eq!(b.selected(), vec![PathBuf::from(r"C:\d\a"), PathBuf::from(r"C:\d\b"), PathBuf::from(r"C:\d\c")]);
        b.click(1, true, false);
        assert_eq!(b.selected(), vec![PathBuf::from(r"C:\d\a"), PathBuf::from(r"C:\d\c")]);
        b.click(1, true, false);
        assert_eq!(b.selected(), vec![PathBuf::from(r"C:\d\a"), PathBuf::from(r"C:\d\b"), PathBuf::from(r"C:\d\c")]);
        b.click(99, false, false);
        assert_eq!(b.selected(), vec![PathBuf::from(r"C:\d\a"), PathBuf::from(r"C:\d\b"), PathBuf::from(r"C:\d\c")]);
        assert_eq!(b.activate(99), Activation::None);
        b.set_query("B");
        assert_eq!(b.visible_indices(), &[1]);
        assert!(b.selected().is_empty());
        assert_eq!(b.cursor(), None);
        b.set_query("");
        b.set_entries(vec![file("a", Some(1), None), file("b", Some(1), None)]);
        b.click(1, false, false);
        b.set_entries(vec![file("b", Some(1), None), file("a", Some(1), None)]);
        assert_eq!(b.selected(), vec![PathBuf::from(r"C:\d\b")]);
        assert_eq!(b.cursor(), Some(Path::new(r"C:\d\b")));
    }

    #[test]
    fn navigation_clears_rows_and_history_reveals_exact_unicode_paths() {
        let mut b = Browser::new(PathBuf::from(r"C:\Users\rohan"));
        assert_eq!(b.crumbs(), vec![("C:\\".into(), PathBuf::from(r"C:\")), ("Users".into(), PathBuf::from(r"C:\Users")), ("rohan".into(), PathBuf::from(r"C:\Users\rohan"))]);
        b.set_entries(vec![file("old", None, None)]);
        let unicode = PathBuf::from(r"\\server\share\প্রকল্প");
        b.navigate(unicode.clone());
        assert!(b.entries().is_empty());
        assert!(b.visible_indices().is_empty());
        assert_eq!(b.back(), Some(PathBuf::from(r"C:\Users\rohan")));
        assert!(b.entries().is_empty());
        assert_eq!(b.forward(), Some(unicode.clone()));
        let target = PathBuf::from(r"\\server\share\প্রকল্প\নোট.txt");
        b.reveal(target.clone());
        b.set_entries(vec![Entry { name: "নোট.txt".into(), path: target.clone(), folder: false, size: None, modified: None }]);
        assert_eq!(b.cursor(), Some(target.as_path()));
        assert_eq!(b.selected(), vec![target.clone()]);
        b.navigate(PathBuf::from(r"\\server\share"));
        assert!(b.entries().is_empty());
        assert!(b.visible_indices().is_empty());
        b.back();
        assert_eq!(b.up(), Some(PathBuf::from(r"\\server\share")));
        let mut root = Browser::new(PathBuf::from(r"C:\"));
        assert_eq!(root.up(), None);
        let mut unc = Browser::new(PathBuf::from(r"\\server\share"));
        assert_eq!(unc.up(), None);
    }

    #[test]
    fn reveal_waits_until_path_appears() {
        let mut b = Browser::new(PathBuf::from(r"C:\d"));
        b.reveal(PathBuf::from(r"C:\d\later.txt"));
        b.set_entries(vec![file("other.txt", None, None)]);
        assert!(b.selected().is_empty());
        b.set_entries(vec![file("other.txt", None, None), file("later.txt", None, None)]);
        assert_eq!(b.selected(), vec![PathBuf::from(r"C:\d\later.txt")]);
        // Reveal was consumed; a later refresh must not re-reveal a different selection.
        b.click(1, false, false);
        assert_eq!(b.selected(), vec![PathBuf::from(r"C:\d\other.txt")]);
        b.set_entries(vec![file("other.txt", None, None), file("later.txt", None, None)]);
        assert_eq!(b.selected(), vec![PathBuf::from(r"C:\d\other.txt")]);
    }

    #[test]
    fn sort_keys_metadata_missing_last_and_activation() {
        let mut b = Browser::new(PathBuf::from(r"C:\d"));
        b.set_entries(vec![
            Entry { name: "dir".into(), path: r"C:\d\dir".into(), folder: true, size: None, modified: None },
            Entry { name: "x.txt".into(), path: r"C:\d\x.txt".into(), folder: false, size: None, modified: None },
            Entry { name: "big.txt".into(), path: r"C:\d\big.txt".into(), folder: false, size: Some(10), modified: Some(5) },
            Entry { name: "small.md".into(), path: r"C:\d\small.md".into(), folder: false, size: Some(2), modified: Some(9) },
        ]);
        b.set_sort(Sort { key: SortKey::Size, ascending: true });
        assert_eq!(b.visible_indices(), &[0, 3, 2, 1]);
        b.set_sort(Sort { key: SortKey::Size, ascending: false });
        assert_eq!(b.visible_indices(), &[0, 2, 3, 1]);
        b.set_sort(Sort { key: SortKey::Kind, ascending: true });
        assert_eq!(b.visible_indices(), &[0, 3, 2, 1]);
        b.set_sort(Sort { key: SortKey::Modified, ascending: true });
        assert_eq!(b.visible_indices(), &[0, 2, 3, 1]);
        b.set_sort(Sort { key: SortKey::Modified, ascending: false });
        assert_eq!(b.visible_indices(), &[0, 3, 2, 1]);
        let dir_pos = b.visible_indices().iter().position(|&i| i == 0).unwrap();
        assert_eq!(b.activate(dir_pos), Activation::EnterFolder(PathBuf::from(r"C:\d\dir")));
        let file_pos = b.visible_indices().iter().position(|&i| i == 3).unwrap();
        assert_eq!(b.activate(file_pos), Activation::OpenFile(PathBuf::from(r"C:\d\small.md")));
    }

    #[test]
    fn tracker_ids_are_process_wide_unique_and_single_use() {
        let mut a = Tracker::default();
        let mut b = Tracker::default();
        let first = a.begin();
        let second = b.begin();
        assert_ne!(first, second);
        assert!(!b.accept(first));
        assert!(a.accept(first));
        assert!(!a.accept(first));
        let third = a.begin();
        assert!(!a.accept(first));
        let fourth = a.begin();
        assert!(!a.accept(third));
        assert!(a.accept(fourth));
        a.cancel();
        assert_eq!(a.active(), None);
        assert!(!a.accept(fourth));
    }

    #[test]
    fn scroll_window_clamps_and_keeps_cursor_visible() {
        assert_eq!(scroll_window(100, Some(0), 50, 10), 0..10);
        assert_eq!(scroll_window(100, Some(20), 0, 10), 11..21);
        assert_eq!(scroll_window(100, Some(55), 50, 10), 50..60);
        assert_eq!(scroll_window(100, Some(99), 95, 10), 90..100);
        assert_eq!(scroll_window(5, None, 99, 10), 0..5);
        assert_eq!(scroll_window(0, None, 0, 10), 0..0);
        assert_eq!(scroll_window(0, None, 0, 0), 0..0);
        assert_eq!(scroll_window(100, None, 0, 0), 0..0);
    }

    #[test]
    fn scroll_window_survives_extreme_indices() {
        assert_eq!(scroll_window(100, Some(999), 0, 10), 90..100);
        assert_eq!(scroll_window(10, Some(usize::MAX), 0, usize::MAX), 0..10);
    }

    #[test]
    fn reveal_clears_hidden_query_and_user_click_cancels_pending() {
        let mut b = Browser::new(PathBuf::from(r"C:\d"));
        b.set_entries(vec![file("a.txt", None, None), file("b.txt", None, None)]);
        b.set_query("a");
        b.reveal(PathBuf::from(r"C:\d\b.txt"));
        assert_eq!(b.query(), "");
        assert_eq!(b.visible_indices(), &[0, 1]);
        assert_eq!(b.cursor(), Some(Path::new(r"C:\d\b.txt")));
        assert_eq!(b.selected_count(), 1);
        // Pending reveal is cancelled by later user interaction.
        let mut c = Browser::new(PathBuf::from(r"C:\d"));
        c.set_entries(vec![file("a.txt", None, None)]);
        c.reveal(PathBuf::from(r"C:\d\later.txt"));
        c.click(0, false, false);
        c.set_entries(vec![file("a.txt", None, None), file("later.txt", None, None)]);
        assert_eq!(c.selected(), vec![PathBuf::from(r"C:\d\a.txt")]);
        assert_eq!(c.selected_count(), 1);
        // Same-folder navigation is not a history event.
        c.navigate(PathBuf::from(r"C:\d"));
        assert!(!c.entries().is_empty());
    }

    #[test]
    fn keyboard_moves_extend_selects_all_and_clears() {
        let mut b = Browser::new(PathBuf::from(r"C:\d"));
        b.set_entries(vec![file("a", Some(1), None), file("b", Some(1), None), file("c", Some(1), None)]);
        b.move_cursor(1, false);
        assert_eq!(b.cursor(), Some(Path::new(r"C:\d\a")));
        b.move_cursor(1, true);
        assert_eq!(b.cursor(), Some(Path::new(r"C:\d\b")));
        assert_eq!(b.selected_count(), 2);
        b.move_cursor(5, true);
        assert_eq!(b.cursor(), Some(Path::new(r"C:\d\c")));
        assert_eq!(b.selected_count(), 3);
        b.jump_cursor(false, false);
        assert_eq!(b.cursor(), Some(Path::new(r"C:\d\a")));
        assert_eq!(b.selected_count(), 1);
        b.select_all();
        assert_eq!(b.selected_count(), 3);
        b.clear_selection();
        assert_eq!(b.selected_count(), 0);
        assert_eq!(b.cursor(), None);
        assert_eq!(b.cursor_position(), None);
    }

    #[test]
    fn reveal_before_load_clears_active_filter() {
        let mut b = Browser::new(PathBuf::from(r"C:\d"));
        b.set_entries(vec![file("a.txt", None, None)]);
        b.set_query("a");
        b.reveal(PathBuf::from(r"C:\d\later.txt"));
        assert_eq!(b.query(), "");
        b.set_entries(vec![file("a.txt", None, None), file("later.txt", None, None)]);
        assert_eq!(b.selected(), vec![PathBuf::from(r"C:\d\later.txt")]);
    }
}
