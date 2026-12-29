//! Everything the file manager decides without asking Windows: paths, breadcrumbs,
//! sorting, filtering, naming new files and folders, and tab history.
use crate::search::plain;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Where a tab of the file manager is looking.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Location {
    #[default]
    Home,
    Gallery,
    ThisPc,
    Network,
    Linux,
    RecycleBin,
    Path(String),
}

impl Location {
    pub fn as_path(&self) -> Option<&str> {
        match self {
            Location::Path(p) => Some(p.as_str()),
            _ => None,
        }
    }
    pub fn is_same(&self, other: &Location) -> bool {
        match (self, other) {
            (Location::Path(a), Location::Path(b)) => norm_path(a).eq_ignore_ascii_case(&norm_path(b)),
            _ => self == other,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HomeTab {
    #[default]
    Favourites,
    Recent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileView {
    #[default]
    Details,
    Grid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    #[default]
    Name,
    Modified,
    Type,
    Size,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FilterKind {
    #[default]
    All,
    Folders,
    Documents,
    Images,
    Audio,
    Video,
}
impl FilterKind {
    pub const ALL: [FilterKind; 6] = [FilterKind::All, FilterKind::Folders, FilterKind::Documents, FilterKind::Images, FilterKind::Audio, FilterKind::Video];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Remote,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub letter: String,
    pub label: String,
    pub path: String,
    pub used: u64,
    pub total: u64,
    pub kind: DriveKind,
}

impl Drive {
    pub fn title(&self) -> String {
        let name = if self.label.is_empty() { "Local Disk" } else { self.label.as_str() };
        format!("{name} ({}:)", self.letter)
    }
    pub fn free(&self) -> u64 {
        self.total.saturating_sub(self.used)
    }
    pub fn ratio(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.used as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub parent: String,
    pub dir: bool,
    pub size: u64,
    /// Local seconds since 1970-01-01 (matching `crate::date`).
    pub modified: i64,
    pub ext: String,
    pub hidden: bool,
    pub system: bool,
}

impl Entry {
    pub fn category(&self) -> FilterKind {
        if self.dir {
            FilterKind::Folders
        } else {
            classify_ext(&self.ext)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipOp {
    Copy,
    Cut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileClipboard {
    pub op: ClipOp,
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breadcrumb {
    pub label: String,
    pub location: Location,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabState {
    pub location: Location,
    pub back: Vec<Location>,
    pub forward: Vec<Location>,
    pub selected: Vec<String>,
    pub anchor: Option<String>,
    pub home_tab: HomeTab,
}

impl TabState {
    pub fn new(location: Location) -> Self {
        Self { location, ..Default::default() }
    }
    pub fn go(&mut self, to: Location) -> bool {
        if self.location.is_same(&to) {
            return false;
        }
        let prev = std::mem::replace(&mut self.location, to);
        self.back.push(prev);
        if self.back.len() > 64 {
            self.back.remove(0);
        }
        self.forward.clear();
        self.selected.clear();
        self.anchor = None;
        true
    }
    pub fn go_back(&mut self) -> bool {
        let Some(prev) = self.back.pop() else { return false };
        let cur = std::mem::replace(&mut self.location, prev);
        self.forward.push(cur);
        self.selected.clear();
        self.anchor = None;
        true
    }
    pub fn go_forward(&mut self) -> bool {
        let Some(next) = self.forward.pop() else { return false };
        let cur = std::mem::replace(&mut self.location, next);
        self.back.push(cur);
        self.selected.clear();
        self.anchor = None;
        true
    }
    pub fn go_up(&mut self) -> bool {
        let Some(up) = parent_of(&self.location) else { return false };
        self.go(up)
    }
}

/// Normalise slashes and strip trailing backslashes (except on drive roots like `C:\`).
pub fn norm_path(p: &str) -> String {
    let s = p.trim().replace('/', "\\");
    let trimmed = s.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        format!("{trimmed}\\")
    } else if trimmed.is_empty() && s.starts_with("\\\\") {
        "\\\\".into()
    } else if trimmed.is_empty() {
        s
    } else {
        trimmed.into()
    }
}

/// Expand `%VAR%` environment variables inside a path typed into the address bar.
fn expand_env(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(j) = after.find('%') {
            let name = &after[..j];
            if !name.is_empty() {
                if let Ok(val) = std::env::var(name) {
                    out.push_str(&val);
                    rest = &after[j + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(name);
            out.push('%');
            rest = &after[j + 1..];
        } else {
            out.push('%');
            rest = after;
            break;
        }
    }
    out.push_str(rest);
    out
}

/// Decode percent-encoded UTF-8 bytes in a `file:///` URL from Windows Explorer.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                b'A'..=b'F' => Some(b - b'A' + 10),
                _ => None,
            };
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parse a Windows Explorer (`IShellWindows`) `LocationURL` + `LocationName` into a Smooth `Location`.
/// Returns `None` for non-folder shell views like Control Panel so Smooth never intercepts them.
pub fn location_from_explorer_url(url: &str, name: &str) -> Option<Location> {
    let u = url.trim();
    if let Some(rest) = u.strip_prefix("file:///").or_else(|| u.strip_prefix("FILE:///")) {
        let path = norm_path(&percent_decode(rest));
        return (!path.is_empty()).then_some(Location::Path(path));
    }
    if let Some(rest) = u.strip_prefix("file://").or_else(|| u.strip_prefix("FILE://")) {
        let decoded = percent_decode(rest).replace('/', "\\");
        let path = norm_path(&format!("\\\\{}", decoded.trim_start_matches('\\')));
        return (!path.is_empty()).then_some(Location::Path(path));
    }
    let up = u.to_ascii_uppercase();
    if up.contains("26EE0668-A00A-44D7-9371-BEB064C98683") || up.contains("21EC2020-3AEA-1069-A2DD-08002B30309D") {
        // Control Panel — leave native.
        return None;
    }
    if up.contains("645FF040-5081-101B-9F08-00AA002F954E") {
        return Some(Location::RecycleBin);
    }
    if up.contains("20D04FE0-3AEA-1069-A2D8-08002B30309D") {
        return Some(Location::ThisPc);
    }
    if up.contains("F874310E-B6B7-47DC-BC84-B9E6B38F5903") {
        return Some(Location::Home);
    }
    if up.contains("F02C1A0D-BE21-4350-88B0-7367FC96EF3C") {
        return Some(Location::Network);
    }
    if u.is_empty() {
        let n = name.trim();
        let low = n.to_ascii_lowercase();
        return match low.as_str() {
            "home" | "file explorer" | "quick access" => Some(Location::Home),
            "this pc" | "my computer" => Some(Location::ThisPc),
            "recycle bin" => Some(Location::RecycleBin),
            "gallery" => Some(Location::Gallery),
            "network" => Some(Location::Network),
            "linux" => Some(Location::Linux),
            _ => None,
        };
    }
    None
}

/// Parse text typed into the address bar into a `Location`.
pub fn parse_location(input: &str) -> Location {
    let trimmed = input.trim().trim_matches('"').trim();
    let expanded = expand_env(trimmed);
    let s = expanded.trim();
    let low = s.to_ascii_lowercase();
    match low.as_str() {
        "" | "home" => Location::Home,
        "gallery" => Location::Gallery,
        "this pc" | "computer" | "my computer" => Location::ThisPc,
        "network" => Location::Network,
        "linux" | "wsl" | r"\\wsl.localhost" | r"\\wsl$" => Location::Linux,
        "recycle bin" | "trash" | "shell:recyclebinfolder" => Location::RecycleBin,
        _ => Location::Path(norm_path(s)),
    }
}

/// Parent location for the Up button.
pub fn parent_of(loc: &Location) -> Option<Location> {
    match loc {
        Location::Home => None,
        Location::Gallery | Location::ThisPc | Location::Network | Location::Linux | Location::RecycleBin => Some(Location::Home),
        Location::Path(p) => {
            let n = norm_path(p);
            // Drive root `C:\` -> This PC.
            if n.len() == 3 && n.as_bytes()[1] == b':' && n.as_bytes()[2] == b'\\' {
                return Some(Location::ThisPc);
            }
            // WSL share root `\\wsl.localhost\Ubuntu` -> Linux.
            if let Some(rest) = n.strip_prefix(r"\\wsl.localhost\").or_else(|| n.strip_prefix(r"\\wsl$\")) {
                if !rest.contains('\\') {
                    return Some(Location::Linux);
                }
            }
            // Network share `\\server\share` -> Network.
            if let Some(rest) = n.strip_prefix(r"\\") {
                if rest.matches('\\').count() <= 1 {
                    return Some(Location::Network);
                }
            }
            let pos = n.rfind('\\')?;
            let head = &n[..pos];
            if head.len() == 2 && head.as_bytes()[1] == b':' {
                Some(Location::Path(format!("{head}\\")))
            } else if head.is_empty() || head == r"\" {
                Some(Location::ThisPc)
            } else {
                Some(Location::Path(head.into()))
            }
        }
    }
}

/// Short display title for a tab or header.
pub fn tab_title(loc: &Location, drives: &[Drive]) -> String {
    match loc {
        Location::Home => "Home".into(),
        Location::Gallery => "Gallery".into(),
        Location::ThisPc => "This PC".into(),
        Location::Network => "Network".into(),
        Location::Linux => "Linux".into(),
        Location::RecycleBin => "Recycle Bin".into(),
        Location::Path(p) => {
            let n = norm_path(p);
            if n.len() == 3 && n.as_bytes()[1] == b':' {
                let letter = n[..1].to_ascii_uppercase();
                if let Some(d) = drives.iter().find(|d| d.letter.eq_ignore_ascii_case(&letter)) {
                    return d.title();
                }
                return format!("Local Disk ({letter}:)");
            }
            n.rsplit('\\').next().filter(|s| !s.is_empty()).unwrap_or(&n).into()
        }
    }
}

/// Clickable segments for the address bar.
pub fn breadcrumbs(loc: &Location, drives: &[Drive]) -> Vec<Breadcrumb> {
    match loc {
        Location::Home => vec![Breadcrumb { label: "Home".into(), location: Location::Home }],
        Location::Gallery => vec![Breadcrumb { label: "Gallery".into(), location: Location::Gallery }],
        Location::ThisPc => vec![Breadcrumb { label: "This PC".into(), location: Location::ThisPc }],
        Location::Network => vec![Breadcrumb { label: "Network".into(), location: Location::Network }],
        Location::Linux => vec![Breadcrumb { label: "Linux".into(), location: Location::Linux }],
        Location::RecycleBin => vec![Breadcrumb { label: "Recycle Bin".into(), location: Location::RecycleBin }],
        Location::Path(p) => {
            let n = norm_path(p);
            let mut out = vec![];
            if n.len() >= 2 && n.as_bytes()[1] == b':' {
                out.push(Breadcrumb { label: "This PC".into(), location: Location::ThisPc });
                let root = format!("{}\\", &n[..2]);
                let letter = n[..1].to_ascii_uppercase();
                let label = drives.iter().find(|d| d.letter.eq_ignore_ascii_case(&letter)).map(Drive::title).unwrap_or_else(|| format!("Local Disk ({letter}:)"));
                out.push(Breadcrumb { label, location: Location::Path(root.clone()) });
                let mut cur = root;
                for part in n[2..].split('\\').filter(|s| !s.is_empty()) {
                    if !cur.ends_with('\\') {
                        cur.push('\\');
                    }
                    cur.push_str(part);
                    out.push(Breadcrumb { label: part.into(), location: Location::Path(cur.clone()) });
                }
                out
            } else if let Some(rest) = n.strip_prefix(r"\\wsl.localhost\").or_else(|| n.strip_prefix(r"\\wsl$\")) {
                out.push(Breadcrumb { label: "Linux".into(), location: Location::Linux });
                let prefix = if n.starts_with(r"\\wsl$\") { r"\\wsl$" } else { r"\\wsl.localhost" };
                let mut cur = prefix.to_string();
                for part in rest.split('\\').filter(|s| !s.is_empty()) {
                    cur.push('\\');
                    cur.push_str(part);
                    out.push(Breadcrumb { label: part.into(), location: Location::Path(cur.clone()) });
                }
                out
            } else if let Some(rest) = n.strip_prefix(r"\\") {
                out.push(Breadcrumb { label: "Network".into(), location: Location::Network });
                let mut cur = String::from(r"\");
                for part in rest.split('\\').filter(|s| !s.is_empty()) {
                    cur.push('\\');
                    cur.push_str(part);
                    out.push(Breadcrumb { label: part.into(), location: Location::Path(cur.clone()) });
                }
                out
            } else {
                vec![Breadcrumb { label: n.clone(), location: Location::Path(n) }]
            }
        }
    }
}

/// Classify a file extension (without leading dot) into a filter category.
pub fn classify_ext(ext: &str) -> FilterKind {
    match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "svg" | "tif" | "tiff" | "avif" | "heic" | "heif" | "jxl" | "psd" => FilterKind::Images,
        "txt" | "md" | "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "csv" | "rtf" | "odt" | "ods" | "odp" | "json" | "toml" | "yaml" | "yml" | "xml" | "html" | "htm" | "css" | "js"
        | "ts" | "tsx" | "jsx" | "rs" | "py" | "go" | "c" | "cpp" | "h" | "hpp" | "java" | "cs" | "sql" | "sh" | "ps1" | "bat" | "log" | "ini" | "cfg" | "env" => FilterKind::Documents,
        "mp3" | "wav" | "flac" | "ogg" | "opus" | "m4a" | "aac" | "wma" => FilterKind::Audio,
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "wmv" | "m4v" | "flv" => FilterKind::Video,
        _ => FilterKind::All,
    }
}

/// Natural case-insensitive comparison (`file2` before `file10`).
pub fn cmp_natural(a: &str, b: &str) -> Ordering {
    let (mut ia, mut ib) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ia.peek(), ib.peek()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(&c) = ia.peek().filter(|c| c.is_ascii_digit()) {
                    na.push(c);
                    ia.next();
                }
                let mut nb = String::new();
                while let Some(&c) = ib.peek().filter(|c| c.is_ascii_digit()) {
                    nb.push(c);
                    ib.next();
                }
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)).then_with(|| na.len().cmp(&nb.len()));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(&ca), Some(&cb)) => {
                ia.next();
                ib.next();
                let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// Filter and sort entries, always keeping folders ahead of files.
pub fn filter_and_sort(entries: &[Entry], query: &str, filter: FilterKind, show_hidden: bool, sort: SortBy, ascending: bool) -> Vec<usize> {
    let q = plain(query.trim());
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut idx: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            if !show_hidden && (e.hidden || e.system) {
                return false;
            }
            if filter != FilterKind::All && e.category() != filter {
                return false;
            }
            if !words.is_empty() {
                let hay = plain(&e.name);
                if !words.iter().all(|w| hay.contains(w)) {
                    return false;
                }
            }
            true
        })
        .map(|(i, _)| i)
        .collect();

    idx.sort_by(|&a, &b| {
        let (ea, eb) = (&entries[a], &entries[b]);
        // Folders always come before files.
        let group = eb.dir.cmp(&ea.dir);
        if group != Ordering::Equal {
            return group;
        }
        let ord = match sort {
            SortBy::Name => cmp_natural(&ea.name, &eb.name),
            SortBy::Modified => ea.modified.cmp(&eb.modified).then_with(|| cmp_natural(&ea.name, &eb.name)),
            SortBy::Type => ea.ext.to_ascii_lowercase().cmp(&eb.ext.to_ascii_lowercase()).then_with(|| cmp_natural(&ea.name, &eb.name)),
            SortBy::Size => ea.size.cmp(&eb.size).then_with(|| cmp_natural(&ea.name, &eb.name)),
        };
        if ascending {
            ord
        } else {
            ord.reverse()
        }
    });
    idx
}

/// Pick a non-colliding filename (`New folder`, `New folder (2)`, `New Text Document.txt`).
pub fn unique_name(base: &str, ext: &str, existing: &[String]) -> String {
    let taken = |cand: &str| existing.iter().any(|e| e.eq_ignore_ascii_case(cand));
    let fmt = |n: u32| match (n, ext.is_empty()) {
        (1, true) => base.to_string(),
        (1, false) => format!("{base}.{ext}"),
        (n, true) => format!("{base} ({n})"),
        (n, false) => format!("{base} ({n}).{ext}"),
    };
    for n in 1..=10_000 {
        let cand = fmt(n);
        if !taken(&cand) {
            return cand;
        }
    }
    fmt(10_001)
}

/// Whether `name` is a valid single Windows file or folder name.
pub fn validate_name(name: &str) -> bool {
    let s = name.trim();
    if s.is_empty() || s == "." || s == ".." || s.ends_with('.') || s.ends_with(' ') {
        return false;
    }
    if s.chars().any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 0x20) {
        return false;
    }
    let stem = s.split('.').next().unwrap_or(s).to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9" | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

/// Only literal, absolute Windows item paths may reach a destructive shell operation.
pub fn is_safe_delete_path(path: &str) -> bool {
    let p = path.replace('/', "\\");
    let p = p.trim_end_matches('\\');
    let parts: Vec<_> = p.split('\\').collect();
    let drive = parts.first().is_some_and(|c| c.len() == 2 && c.as_bytes()[0].is_ascii_alphabetic() && c.as_bytes()[1] == b':');
    let start = if drive {
        if !path.as_bytes().get(2).is_some_and(|c| matches!(*c, b'\\' | b'/')) {
            return false;
        }
        1
    } else if p.starts_with(r"\\") {
        // UNC names must name an item below the server/share, never the share itself.
        if parts.len() < 5 || parts[2] == "?" || parts[2] == "." {
            return false;
        }
        2
    } else {
        return false;
    };
    parts.len() > start && parts[start..].iter().all(|c| !c.is_empty() && *c == c.trim() && validate_name(c))
}

/// A physical Recycle Bin payload is exactly one $R item inside a drive's SID folder.
pub fn is_recycle_payload(path: &str) -> bool {
    if !is_safe_delete_path(path) {
        return false;
    }
    let p = path.replace('/', "\\");
    let parts: Vec<_> = p.split('\\').collect();
    if parts.len() != 4 || parts[0].len() != 2 || !parts[1].eq_ignore_ascii_case("$Recycle.Bin") {
        return false;
    }
    let sid = parts[2];
    let suffix = parts[3].strip_prefix("$R");
    sid.starts_with("S-1-") && sid[4..].split('-').all(|x| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit())) && suffix.is_some_and(|x| !x.is_empty())
}

/// Whether an extension is an archive Smooth can extract natively via Windows `tar.exe`.
pub fn is_archive(ext: &str) -> bool {
    matches!(ext.to_ascii_lowercase().as_str(), "zip" | "tar" | "tgz" | "gz")
}

/// Whether an extension is a plain-text / source file suitable for inline Quick Look preview.
pub fn is_text_previewable(ext: &str, name: &str) -> bool {
    if matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt"
            | "md"
            | "markdown"
            | "rs"
            | "js"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "jsx"
            | "py"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "xml"
            | "html"
            | "htm"
            | "css"
            | "scss"
            | "sql"
            | "sh"
            | "ps1"
            | "bat"
            | "cmd"
            | "env"
            | "log"
            | "ini"
            | "cfg"
            | "conf"
            | "csv"
            | "c"
            | "cpp"
            | "h"
            | "hpp"
            | "java"
            | "go"
            | "cs"
            | "rb"
            | "php"
            | "lua"
            | "glsl"
            | "wgsl"
            | "lock"
            | "gitignore"
            | "gitattributes"
            | "dockerfile"
            | "local"
            | "example"
    ) {
        return true;
    }
    let low = name.to_ascii_lowercase();
    matches!(low.as_str(), "readme" | "license" | "makefile" | "dockerfile" | ".gitignore" | ".env" | ".browserslistrc")
}

/// Number of characters to select when renaming (`stem` for files, whole name for folders/dotfiles).
pub fn rename_stem_len(name: &str, dir: bool) -> usize {
    if dir {
        return name.chars().count();
    }
    match name.rfind('.') {
        Some(pos) if pos > 0 => name[..pos].chars().count(),
        _ => name.chars().count(),
    }
}

/// Pick a non-colliding copy name (`report - Copy.pdf`, `report - Copy (2).pdf`).
pub fn duplicate_name(name: &str, dir: bool, existing: &[String]) -> String {
    if !dir {
        if let Some(pos) = name.rfind('.').filter(|&p| p > 0) {
            let base = format!("{} - Copy", &name[..pos]);
            let ext = &name[pos + 1..];
            return unique_name(&base, ext, existing);
        }
    }
    unique_name(&format!("{name} - Copy"), "", existing)
}

/// Contiguous selection range between `anchor` and `target` in display order (case-insensitive).
pub fn select_range(ordered: &[String], anchor: &str, target: &str) -> Vec<String> {
    let a = ordered.iter().position(|p| p.eq_ignore_ascii_case(anchor));
    let b = ordered.iter().position(|p| p.eq_ignore_ascii_case(target));
    match (a, b) {
        (Some(i), Some(j)) => {
            let (lo, hi) = if i <= j { (i, j) } else { (j, i) };
            ordered[lo..=hi].to_vec()
        }
        _ => vec![target.to_string()],
    }
}

/// Parse a Windows `$I*` Recycle Bin metadata header into `(original_size, deleted_unix_utc, original_path)`.
pub fn parse_recycle_header(bytes: &[u8]) -> Option<(u64, i64, String)> {
    if bytes.len() < 28 {
        return None;
    }
    let version = u64::from_le_bytes(bytes[0..8].try_into().ok()?);
    let size = u64::from_le_bytes(bytes[8..16].try_into().ok()?);
    let filetime = i64::from_le_bytes(bytes[16..24].try_into().ok()?);
    let unix_utc = (filetime / 10_000_000).saturating_sub(11_644_473_600);
    let raw = match version {
        2 => {
            let chars = u32::from_le_bytes(bytes[24..28].try_into().ok()?) as usize;
            let end = 28usize.checked_add(chars.checked_mul(2)?)?;
            if chars == 0 || end > bytes.len() {
                return None;
            }
            &bytes[28..end]
        }
        1 if bytes.len() >= 544 => &bytes[24..544],
        _ => return None,
    };
    let u16s: Vec<u16> = raw.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).take_while(|&w| w != 0).collect();
    let path = String::from_utf16(&u16s).ok()?;
    is_safe_delete_path(&path).then_some((size, unix_utc, norm_path(&path)))
}

/// Compact parent location text shown beneath Quick Access / Home items (e.g. `Desktop\ccsas\web-dashboard`).
pub fn short_place(path: &str, home_dir: &str) -> String {
    let n = norm_path(path);
    let h = norm_path(home_dir);
    if !h.is_empty() {
        let low_n = n.to_ascii_lowercase();
        let low_h = h.to_ascii_lowercase();
        if let Some(rest) = low_n.strip_prefix(&low_h) {
            if let Some(after) = rest.strip_prefix('\\') {
                let start = n.len() - after.len();
                return n[start..].to_string();
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(letter: &str, label: &str) -> Drive {
        Drive { letter: letter.into(), label: label.into(), path: format!("{letter}:\\"), used: 50, total: 100, kind: DriveKind::Fixed }
    }
    fn entry(name: &str, dir: bool, size: u64, modified: i64, hidden: bool) -> Entry {
        let ext = if dir { String::new() } else { name.rsplit('.').next().filter(|_| name.contains('.')).unwrap_or("").into() };
        Entry { name: name.into(), path: format!("C:\\test\\{name}"), parent: "C:\\test".into(), dir, size, modified, ext, hidden, system: false }
    }

    #[test]
    fn breadcrumbs_and_parents_cover_drives_and_wsl() {
        let d = [drive("C", "Local Disk")];
        let b = breadcrumbs(&Location::Path(r"C:\Users\sample-user\Desktop\".into()), &d);
        let labels: Vec<&str> = b.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, ["This PC", "Local Disk (C:)", "Users", "sample-user", "Desktop"]);
        assert_eq!(parent_of(&Location::Path(r"C:\Users\sample-user".into())), Some(Location::Path(r"C:\Users".into())));
        assert_eq!(parent_of(&Location::Path(r"C:\Users".into())), Some(Location::Path(r"C:\".into())));
        assert_eq!(parent_of(&Location::Path(r"C:\".into())), Some(Location::ThisPc));
        assert_eq!(parent_of(&Location::ThisPc), Some(Location::Home));
        assert_eq!(parent_of(&Location::Home), None);

        let wsl = breadcrumbs(&Location::Path(r"\\wsl.localhost\Ubuntu\home\me".into()), &d);
        let wlabels: Vec<&str> = wsl.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(wlabels, ["Linux", "Ubuntu", "home", "me"]);
        assert_eq!(parent_of(&Location::Path(r"\\wsl.localhost\Ubuntu".into())), Some(Location::Linux));
    }

    #[test]
    fn natural_sorting_and_filtering_keep_folders_first() {
        let list = vec![
            entry("file10.txt", false, 100, 10, false),
            entry("file2.txt", false, 200, 30, false),
            entry(".env", false, 10, 20, true),
            entry("src", true, 0, 5, false),
            entry("pic.png", false, 500, 40, false),
        ];
        let names = |idx: Vec<usize>| idx.into_iter().map(|i| list[i].name.as_str()).collect::<Vec<_>>();
        assert_eq!(names(filter_and_sort(&list, "", FilterKind::All, false, SortBy::Name, true)), ["src", "file2.txt", "file10.txt", "pic.png"]);
        assert_eq!(names(filter_and_sort(&list, "", FilterKind::All, true, SortBy::Name, true)), ["src", ".env", "file2.txt", "file10.txt", "pic.png"]);
        assert_eq!(names(filter_and_sort(&list, "", FilterKind::Images, false, SortBy::Name, true)), ["pic.png"]);
        assert_eq!(names(filter_and_sort(&list, "file", FilterKind::All, false, SortBy::Size, false)), ["file2.txt", "file10.txt"]);
    }

    #[test]
    fn unique_names_and_validation() {
        let existing = vec!["New folder".into(), "new folder (2)".into(), "note.txt".into()];
        assert_eq!(unique_name("New folder", "", &existing), "New folder (3)");
        assert_eq!(unique_name("note", "txt", &existing), "note (2).txt");
        assert!(validate_name("report_2026.pdf"));
        for bad in ["", " ", ".", "..", "a/b", "a:b", "CON", "nul.txt", "trail."] {
            assert!(!validate_name(bad), "{bad}");
        }
    }

    #[test]
    fn tab_history_navigates_cleanly() {
        let mut t = TabState::new(Location::Home);
        assert!(!t.go(Location::Home));
        assert!(t.go(Location::ThisPc));
        assert!(t.go(Location::Path(r"C:\".into())));
        assert!(t.go_back());
        assert_eq!(t.location, Location::ThisPc);
        assert!(t.go_forward());
        assert_eq!(t.location, Location::Path(r"C:\".into()));
        assert!(t.go_up());
        assert_eq!(t.location, Location::ThisPc);
    }

    #[test]
    fn selection_range_rename_stem_and_recycle_header() {
        let items = vec!["a".into(), "b".into(), "c".into(), "d".into()];
        assert_eq!(select_range(&items, "b", "d"), ["b", "c", "d"]);
        assert_eq!(select_range(&items, "d", "b"), ["b", "c", "d"]);
        assert_eq!(rename_stem_len("report.pdf", false), 6);
        assert_eq!(rename_stem_len(".env", false), 4);
        assert_eq!(rename_stem_len("v1.0", true), 4);
        assert_eq!(duplicate_name("a.txt", false, &["a.txt".into(), "a - Copy.txt".into()]), "a - Copy (2).txt");
        assert!(is_archive("zip") && !is_archive("txt"));
        assert!(is_text_previewable("rs", "main.rs") && is_text_previewable("", ".gitignore"));

        // Synthetic Windows 10/11 v2 `$I` header.
        let mut h = Vec::new();
        h.extend_from_slice(&2u64.to_le_bytes());
        h.extend_from_slice(&4096u64.to_le_bytes());
        let ft = (1_700_000_000i64 + 11_644_473_600) * 10_000_000;
        h.extend_from_slice(&ft.to_le_bytes());
        let p: Vec<u16> = r"C:\Users\me\note.txt".encode_utf16().chain(Some(0)).collect();
        h.extend_from_slice(&(p.len() as u32).to_le_bytes());
        for w in p {
            h.extend_from_slice(&w.to_le_bytes());
        }
        assert_eq!(parse_recycle_header(&h), Some((4096, 1_700_000_000, r"C:\Users\me\note.txt".into())));
        assert_eq!(parse_recycle_header(&h[..h.len() - 2]), None);
    }

    #[test]
    fn destructive_paths_and_bin_payloads_are_literal_items() {
        for good in [r"C:\Users\me\note.txt", r"\\server\share\file.txt"] {
            assert!(is_safe_delete_path(good), "{good}");
        }
        for bad in [r"C:\", r"C:relative", r"C:\test\..\file", r"C:\a\*", r"C:\a.txt:stream", r"\\server\share", r"\\?\C:\file", r"\\.\C:\file", "C:\\a\0b", r"C:\a\trailing."] {
            assert!(!is_safe_delete_path(bad), "{bad}");
        }
        assert!(is_recycle_payload(r"C:\$Recycle.Bin\S-1-5-21-123\$Rabc.txt"));
        for bad in [r"C:\Users\me\$Rabc.txt", r"C:\$Recycle.Bin\S-1-5-21-123\$R", r"C:\$Recycle.Bin\S-1-5-21-123\$Rabc\child", r"C:\$Recycle.Bin\unknown\$Rabc"] {
            assert!(!is_recycle_payload(bad), "{bad}");
        }
    }

    #[test]
    fn explorer_urls_decode_into_locations() {
        assert_eq!(
            location_from_explorer_url("file:///C:/Users/sample-user/Desktop/nimji%20extension", "nimji extension"),
            Some(Location::Path(r"C:\Users\sample-user\Desktop\nimji extension".into()))
        );
        assert_eq!(location_from_explorer_url("file://wsl.localhost/Ubuntu/home", "home"), Some(Location::Path(r"\\wsl.localhost\Ubuntu\home".into())));
        assert_eq!(location_from_explorer_url("", "Recycle Bin"), Some(Location::RecycleBin));
        assert_eq!(location_from_explorer_url("", "This PC"), Some(Location::ThisPc));
        assert_eq!(location_from_explorer_url("", "Control Panel"), None);
    }
}
