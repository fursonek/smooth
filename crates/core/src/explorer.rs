//! Pure filesystem explorer logic: drives, entries, breadcrumbs, history, sorting,
//! filtering, filename validation, and conflict-safe naming. No OS calls live here.
use crate::date::{minutes, Date};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    Optical,
    Ram,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveInfo {
    pub letter: char,
    pub root: String,
    pub label: String,
    pub fs: String,
    pub kind: DriveKind,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub ready: bool,
    /// `Some(true)` = SSD (no seek penalty), `Some(false)` = HDD, `None` = unknown/non-fixed.
    pub is_ssd: Option<bool>,
}

impl DriveInfo {
    pub fn display_name(&self) -> String {
        if self.label.is_empty() {
            match self.kind {
                DriveKind::Fixed => format!("Local Disk ({}:)", self.letter),
                DriveKind::Removable => format!("Removable ({}:)", self.letter),
                DriveKind::Network => format!("Network ({}:)", self.letter),
                DriveKind::Optical => format!("Optical ({}:)", self.letter),
                DriveKind::Ram => format!("RAM Disk ({}:)", self.letter),
                DriveKind::Unknown => format!("Drive ({}:)", self.letter),
            }
        } else {
            format!("{} ({}:)", self.label, self.letter)
        }
    }
    pub fn media_label(&self) -> &'static str {
        match (self.kind, self.is_ssd) {
            (DriveKind::Fixed, Some(true)) => "SSD",
            (DriveKind::Fixed, Some(false)) => "HDD",
            (DriveKind::Fixed, None) => "Fixed",
            (DriveKind::Removable, _) => "Removable",
            (DriveKind::Network, _) => "Network",
            (DriveKind::Optical, _) => "Optical",
            (DriveKind::Ram, _) => "RAM",
            (DriveKind::Unknown, _) => "Drive",
        }
    }
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.free_bytes)
    }
    pub fn used_fraction(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            (self.used_bytes() as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
        }
    }
    pub fn used_percent(&self) -> u32 {
        (self.used_fraction() * 100.0).round() as u32
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub name: String,
    pub path: String,
    pub kind: ShortcutKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutKind {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Folder,
    File,
    Link,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    pub ext: String,
    pub kind: EntryKind,
    pub size: u64,
    /// Local seconds since 1970-01-01 (0 if unknown).
    pub modified: i64,
    pub readonly: bool,
    pub hidden: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    #[default]
    Name,
    Modified,
    Type,
    Size,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortOrder {
    #[default]
    Asc,
    Desc,
}

impl SortOrder {
    pub fn flip(self) -> Self {
        match self {
            SortOrder::Asc => SortOrder::Desc,
            SortOrder::Desc => SortOrder::Asc,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    ExtraLarge,
    Large,
    Medium,
    Small,
    #[default]
    List,
    Details,
    Tiles,
    Content,
    /// Alias preserved for compatibility; renders like Medium icon grid.
    Grid,
}

impl ViewMode {
    pub fn label(self) -> &'static str {
        match self {
            ViewMode::ExtraLarge => "Extra large icons",
            ViewMode::Large => "Large icons",
            ViewMode::Medium | ViewMode::Grid => "Medium icons",
            ViewMode::Small => "Small icons",
            ViewMode::List => "List",
            ViewMode::Details => "Details",
            ViewMode::Tiles => "Tiles",
            ViewMode::Content => "Content",
        }
    }
    pub fn is_grid(self) -> bool {
        matches!(self, ViewMode::ExtraLarge | ViewMode::Large | ViewMode::Medium | ViewMode::Small | ViewMode::Grid)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FilesPopup {
    New,
    Sort,
    View,
    More,
    Context { path: String, x: f32, y: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardOp {
    Copy,
    Cut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileClipboard {
    pub op: ClipboardOp,
    pub paths: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchScope {
    /// Only entries directly inside the current folder.
    Folder,
    /// Current folder and all subfolders recursively.
    #[default]
    Subfolders,
    /// Entire selected drive recursively.
    Drive,
}

impl SearchScope {
    pub fn label(self) -> &'static str {
        match self {
            SearchScope::Folder => "Folder",
            SearchScope::Subfolders => "Subfolders",
            SearchScope::Drive => "Drive",
        }
    }
    pub fn next(self) -> Self {
        match self {
            SearchScope::Folder => SearchScope::Subfolders,
            SearchScope::Subfolders => SearchScope::Drive,
            SearchScope::Drive => SearchScope::Folder,
        }
    }
}

/// Resolve the drive root (`C:\`) for a Windows path when `SearchScope::Drive` is selected.
pub fn drive_root_of(path: &str) -> String {
    let clean = display_path(path);
    let bytes = clean.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        format!("{}:\\", (bytes[0] as char).to_ascii_uppercase())
    } else {
        clean
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExplorerTab {
    pub path: String,
    pub history: History,
}

impl ExplorerTab {
    pub fn new(path: String) -> Self {
        let history = History::new(path.clone());
        Self { path, history }
    }
    pub fn title(&self) -> String {
        let name = file_name(&self.path);
        if name.is_empty() {
            if self.path.is_empty() { "New Tab".into() } else { self.path.clone() }
        } else {
            name
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchProgress {
    pub dirs_scanned: usize,
    pub access_denied: usize,
    pub found: usize,
    pub done: bool,
    pub truncated: bool,
    pub cancelled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchBatch {
    pub req_id: u64,
    pub query: String,
    pub root: String,
    pub items: Vec<FsEntry>,
    pub progress: SearchProgress,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpProgress {
    pub label: String,
    pub current: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub done_items: usize,
    pub total_items: usize,
}

impl OpProgress {
    pub fn fraction(&self) -> f32 {
        if self.total_bytes > 0 {
            (self.done_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
        } else if self.total_items > 0 {
            (self.done_items as f64 / self.total_items as f64).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct History {
    back: Vec<String>,
    forward: Vec<String>,
    current: String,
}

impl History {
    pub fn new(initial: String) -> Self {
        Self { back: Vec::new(), forward: Vec::new(), current: initial }
    }
    pub fn current(&self) -> &str {
        &self.current
    }
    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }
    pub fn push(&mut self, path: String) {
        if path.eq_ignore_ascii_case(&self.current) {
            return;
        }
        if !self.current.is_empty() {
            self.back.push(std::mem::replace(&mut self.current, path));
            if self.back.len() > 128 {
                self.back.remove(0);
            }
        } else {
            self.current = path;
        }
        self.forward.clear();
    }
    pub fn go_back(&mut self) -> Option<String> {
        let prev = self.back.pop()?;
        let cur = std::mem::replace(&mut self.current, prev.clone());
        self.forward.push(cur);
        Some(prev)
    }
    pub fn go_forward(&mut self) -> Option<String> {
        let next = self.forward.pop()?;
        let cur = std::mem::replace(&mut self.current, next.clone());
        self.back.push(cur);
        Some(next)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breadcrumb {
    pub label: String,
    pub path: String,
}

/// Strip extended-length Windows prefix (`\\?\` or `\\?\UNC\`) for display.
pub fn display_path(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        path.to_string()
    }
}

/// Build clickable breadcrumb segments for a Windows path (drive, UNC, Unicode safe).
pub fn breadcrumbs(path: &str) -> Vec<Breadcrumb> {
    let clean = display_path(path);
    let trimmed = clean.trim().replace('/', r"\");
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(rest) = trimmed.strip_prefix(r"\\") {
        let parts: Vec<&str> = rest.split('\\').filter(|s| !s.is_empty()).collect();
        if parts.len() >= 2 {
            let mut acc = format!(r"\\{}\{}", parts[0], parts[1]);
            out.push(Breadcrumb { label: acc.clone(), path: acc.clone() });
            for part in &parts[2..] {
                acc.push('\\');
                acc.push_str(part);
                out.push(Breadcrumb { label: (*part).to_string(), path: acc.clone() });
            }
            return out;
        }
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive = format!("{}:\\", (bytes[0] as char).to_ascii_uppercase());
        let label = format!("{}:", (bytes[0] as char).to_ascii_uppercase());
        out.push(Breadcrumb { label, path: drive.clone() });
        let rest = trimmed[2..].trim_start_matches('\\');
        let mut acc = drive;
        for part in rest.split('\\').filter(|s| !s.is_empty()) {
            if !acc.ends_with('\\') {
                acc.push('\\');
            }
            acc.push_str(part);
            out.push(Breadcrumb { label: part.to_string(), path: acc.clone() });
        }
        return out;
    }
    out.push(Breadcrumb { label: trimmed.clone(), path: trimmed });
    out
}

pub fn parent_path(path: &str) -> Option<String> {
    let clean = display_path(path).replace('/', r"\");
    let trimmed = clean.trim_end_matches('\\');
    if trimmed.len() <= 2 && trimmed.ends_with(':') {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix(r"\\") {
        let parts: Vec<&str> = rest.split('\\').filter(|s| !s.is_empty()).collect();
        if parts.len() <= 2 {
            return None;
        }
    }
    let idx = trimmed.rfind('\\')?;
    let parent = &trimmed[..idx];
    if parent.len() == 2 && parent.ends_with(':') {
        Some(format!("{parent}\\"))
    } else if parent.is_empty() {
        None
    } else {
        Some(parent.to_string())
    }
}

pub fn join_path(dir: &str, name: &str) -> String {
    let d = display_path(dir).replace('/', r"\");
    if d.ends_with('\\') {
        format!("{d}{name}")
    } else {
        format!("{d}\\{name}")
    }
}

pub fn file_name(path: &str) -> String {
    let clean = display_path(path);
    let trimmed = clean.trim_end_matches(['\\', '/']);
    trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed).to_string()
}

pub fn file_ext(name: &str) -> String {
    let Some((_, ext)) = name.rsplit_once('.') else { return String::new() };
    if name.starts_with('.') && !name[1..].contains('.') {
        String::new()
    } else {
        ext.to_ascii_lowercase()
    }
}

pub fn file_category(ext: &str, kind: EntryKind) -> &'static str {
    if kind == EntryKind::Folder {
        return "Folder";
    }
    match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "avif" | "tif" | "tiff" => "Image",
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" => "Video",
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wma" | "opus" => "Audio",
        "pdf" => "PDF",
        "doc" | "docx" | "odt" | "rtf" => "Document",
        "xls" | "xlsx" | "csv" | "ods" => "Spreadsheet",
        "ppt" | "pptx" | "odp" => "Presentation",
        "txt" | "md" | "log" | "nfo" => "Text",
        "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "go" | "c" | "cpp" | "h" | "hpp" | "cs" | "java" | "kt" | "toml" | "json" | "yaml" | "yml" | "xml" | "html" | "css" | "sql" | "sh" | "ps1" | "bat" => "Code",
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" => "Archive",
        "exe" | "msi" | "appx" | "msix" => "Application",
        "dll" | "sys" | "so" | "lib" => "System",
        "cur" | "ani" => "Cursor",
        "ttf" | "otf" | "woff" | "woff2" => "Font",
        "lnk" | "url" => "Shortcut",
        "" => "File",
        _ => "File",
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if val >= 100.0 {
        format!("{val:.0} {}", UNITS[idx])
    } else if val >= 10.0 {
        format!("{val:.1} {}", UNITS[idx])
    } else {
        format!("{val:.2} {}", UNITS[idx])
    }
}

pub fn format_modified(secs: i64) -> String {
    if secs <= 0 {
        return "—".into();
    }
    let d = Date::of(secs);
    let m = minutes(secs);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", d.y, d.m, d.d, m / 60, m % 60)
}

/// Natural ASCII/Unicode-friendly case-insensitive comparison (`file2` < `file10`).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ac), Some(bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut an = String::new();
                while let Some(c) = ai.peek().copied().filter(|c| c.is_ascii_digit()) {
                    an.push(c);
                    ai.next();
                }
                let mut bn = String::new();
                while let Some(c) = bi.peek().copied().filter(|c| c.is_ascii_digit()) {
                    bn.push(c);
                    bi.next();
                }
                let at = an.trim_start_matches('0');
                let bt = bn.trim_start_matches('0');
                match at.len().cmp(&bt.len()).then_with(|| at.cmp(bt)).then_with(|| an.len().cmp(&bn.len())) {
                    Ordering::Equal => continue,
                    ord => return ord,
                }
            }
            (Some(ac), Some(bc)) => {
                ai.next();
                bi.next();
                let ord = ac.to_lowercase().cmp(bc.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// Returns indices of entries matching filter and hidden flag, sorted with folders first.
pub fn visible_indices(entries: &[FsEntry], key: SortKey, order: SortOrder, show_hidden: bool, query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut idxs: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            if !show_hidden && e.hidden {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            e.name.to_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect();

    idxs.sort_by(|&ai, &bi| {
        let (a, b) = (&entries[ai], &entries[bi]);
        // Keep folders grouped ahead of files regardless of sort direction.
        let folder_cmp = (b.kind == EntryKind::Folder).cmp(&(a.kind == EntryKind::Folder));
        if folder_cmp != Ordering::Equal {
            return folder_cmp;
        }
        let ord = match key {
            SortKey::Name => natural_cmp(&a.name, &b.name),
            SortKey::Modified => a.modified.cmp(&b.modified).then_with(|| natural_cmp(&a.name, &b.name)),
            SortKey::Type => {
                let ta = if a.kind == EntryKind::Folder { "" } else { &a.ext };
                let tb = if b.kind == EntryKind::Folder { "" } else { &b.ext };
                ta.cmp(tb).then_with(|| natural_cmp(&a.name, &b.name))
            }
            SortKey::Size => a.size.cmp(&b.size).then_with(|| natural_cmp(&a.name, &b.name)),
        };
        match order {
            SortOrder::Asc => ord,
            SortOrder::Desc => ord.reverse(),
        }
    });
    idxs
}

/// Validates a single file or folder name for Windows.
pub fn validate_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("Name cannot be empty");
    }
    if name == "." || name == ".." {
        return Err("Invalid name");
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err("Name cannot end with a space or dot");
    }
    if name.chars().any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 32) {
        return Err("Name contains invalid characters");
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9" | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    );
    if reserved {
        return Err("That name is reserved by Windows");
    }
    Ok(())
}

/// Returns a conflict-free name in `existing_names` (case-insensitive) so files are never silently overwritten.
pub fn unique_dest_name(existing_names: &[String], desired: &str, is_dir: bool) -> String {
    let exists = |cand: &str| existing_names.iter().any(|n| n.eq_ignore_ascii_case(cand));
    if !exists(desired) {
        return desired.to_string();
    }
    let (stem, ext) = if is_dir {
        (desired, "")
    } else if let Some((s, e)) = desired.rsplit_once('.') {
        if s.is_empty() { (desired, "") } else { (s, e) }
    } else {
        (desired, "")
    };
    for n in 2..10_000 {
        let cand = if ext.is_empty() {
            format!("{stem} ({n})")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        if !exists(&cand) {
            return cand;
        }
    }
    format!("{desired}.copy")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breadcrumbs_handles_windows_unc_and_unicode() {
        let b = breadcrumbs(r"C:\Users\Józef\Dokumenty");
        assert_eq!(b.len(), 4);
        assert_eq!(b[0].label, "C:");
        assert_eq!(b[0].path, r"C:\");
        assert_eq!(b[2].label, "Józef");
        assert_eq!(b[3].path, r"C:\Users\Józef\Dokumenty");

        let unc = breadcrumbs(r"\\server\share\dir");
        assert_eq!(unc.len(), 2);
        assert_eq!(unc[0].path, r"\\server\share");
        assert_eq!(unc[1].label, "dir");
        assert_eq!(unc[1].path, r"\\server\share\dir");
    }

    #[test]
    fn parent_path_handles_roots() {
        assert_eq!(parent_path(r"C:\"), None);
        assert_eq!(parent_path(r"C:\Users"), Some(r"C:\".into()));
        assert_eq!(parent_path(r"C:\Users\Alex\"), Some(r"C:\Users".into()));
        assert_eq!(parent_path(r"\\server\share"), None);
        assert_eq!(parent_path(r"\\server\share\sub"), Some(r"\\server\share".into()));
    }

    #[test]
    fn sorting_keeps_folders_first_and_natural_order() {
        let entries = vec![
            FsEntry { name: "file10.txt".into(), path: String::new(), ext: "txt".into(), kind: EntryKind::File, size: 10, modified: 100, readonly: false, hidden: false },
            FsEntry { name: "Zeta".into(), path: String::new(), ext: String::new(), kind: EntryKind::Folder, size: 0, modified: 50, readonly: false, hidden: false },
            FsEntry { name: "file2.txt".into(), path: String::new(), ext: "txt".into(), kind: EntryKind::File, size: 20, modified: 200, readonly: false, hidden: false },
            FsEntry { name: ".hidden".into(), path: String::new(), ext: String::new(), kind: EntryKind::File, size: 1, modified: 10, readonly: false, hidden: true },
        ];
        let v = visible_indices(&entries, SortKey::Name, SortOrder::Asc, false, "");
        assert_eq!(v, vec![1, 2, 0]);
        let v_size = visible_indices(&entries, SortKey::Size, SortOrder::Desc, false, "");
        assert_eq!(v_size, vec![1, 2, 0]);
    }

    #[test]
    fn unique_name_and_validation() {
        let existing = vec!["report.pdf".into(), "report (2).pdf".into(), "New folder".into()];
        assert_eq!(unique_dest_name(&existing, "report.pdf", false), "report (3).pdf");
        assert_eq!(unique_dest_name(&existing, "REPORT.PDF", false), "REPORT (3).PDF");
        assert_eq!(unique_dest_name(&existing, "New folder", true), "New folder (2)");
        assert_eq!(unique_dest_name(&existing, "notes.md", false), "notes.md");

        assert!(validate_name("valid file (1).txt").is_ok());
        assert!(validate_name("zażółć.png").is_ok());
        assert!(validate_name("").is_err());
        assert!(validate_name("bad:name").is_err());
        assert!(validate_name("CON.txt").is_err());
        assert!(validate_name("trailing.").is_err());
    }
}
