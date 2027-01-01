//! What programs offer in the menu of their button on the taskbar: recent folders, sites, things to do.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Jump {
    pub label: String,
    /// Empty for a file that the program itself opens.
    pub exe: String,
    pub args: String,
    /// File or library that holds the icon, or empty to fall back to a glyph.
    pub icon: String,
    /// Icon index inside `icon` (negative for a resource id).
    pub icon_index: i32,
}
impl Jump {
    /// Cache key for this item's icon, or empty when none is known.
    pub fn icon_key(&self) -> String {
        if self.exe.is_empty() {
            return doc_icon_key(&self.icon);
        }
        let fallback = if self.exe != self.icon || self.icon_index != 0 { self.exe.as_str() } else { "" };
        icon_key(&self.icon, self.icon_index, fallback)
    }
}
/// A category in a jump list. `tasks` marks the untitled tasks group (`kind == 2`),
/// so an unresolvable custom category title is never mistaken for tasks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub tasks: bool,
    pub jumps: Vec<Jump>,
}

/// Prefix for jump-list icons in the picture cache.
pub const ICON_PREFIX: &str = "jump:";
const DOC_PREFIX: &str = "jump:doc:";

/// Decoded jump-list icon cache key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKey<'a> {
    /// A literal document path (from `IApplicationDocumentLists`): use its registered file-type icon.
    Document(&'a str),
    /// A shortcut icon (`path`, `index`) with an optional `fallback` target path.
    Shortcut { path: &'a str, index: i32, fallback: &'a str },
}

/// Encoded MSIX/UWP jump-list logo reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageIcon<'a> {
    /// `ms-appx:///...` — resolved from the package install / PRI.
    Appx { aumid: &'a str, rel: &'a str },
    /// `ms-appdata:///local|roaming|temp/...` — resolved from `%LOCALAPPDATA%\Packages\<family>\<state>\...`.
    AppData { aumid: &'a str, state: &'a str, rel: &'a str },
}

/// Whether `s` uses Windows indirect resource syntax (`@{pkg?ms-resource://...}` or `@dll,-id[;vN]`),
/// as opposed to ordinary text that happens to start with `@` (such as `@types/react`).
pub fn is_indirect(s: &str) -> bool {
    let Some(rest) = s.strip_prefix('@') else {
        return false;
    };
    if let Some(inner) = rest.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
        return inner.contains('?');
    }
    rest.rsplit_once(",-").is_some_and(|(module, tail)| {
        let id = tail.split_once(';').map_or(tail, |(id, _)| id);
        !module.is_empty() && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Cache key for a recent document's file-type icon.
pub fn doc_icon_key(path: &str) -> String {
    let path = path.trim();
    if path.is_empty() {
        String::new()
    } else {
        format!("{DOC_PREFIX}{path}")
    }
}

/// Encodes a shortcut icon location (`path`, `index`, and optional `fallback` target) as a cache key.
/// Returns empty when both `path` and `fallback` are empty.
pub fn icon_key(path: &str, index: i32, fallback: &str) -> String {
    let (path, fallback) = (path.trim(), fallback.trim());
    if path.is_empty() {
        return if fallback.is_empty() { String::new() } else { format!("{ICON_PREFIX}0:{fallback}") };
    }
    if fallback.is_empty() || (index == 0 && fallback == path) {
        format!("{ICON_PREFIX}{index}:{path}")
    } else {
        format!("{ICON_PREFIX}{index}:{path}\0{fallback}")
    }
}

/// Splits a jump-list icon cache key back into an `IconKey`.
pub fn parse_icon_key(key: &str) -> Option<IconKey<'_>> {
    if let Some(path) = key.strip_prefix(DOC_PREFIX) {
        let path = path.trim();
        return (!path.is_empty()).then_some(IconKey::Document(path));
    }
    let rest = key.strip_prefix(ICON_PREFIX)?;
    let (index, tail) = rest.split_once(':')?;
    let (path, fallback) = tail.split_once('\0').unwrap_or((tail, ""));
    let (path, fallback) = (path.trim(), fallback.trim());
    if path.is_empty() {
        return None;
    }
    Some(IconKey::Shortcut { path, index: index.parse().ok()?, fallback })
}

/// Whether `path` points directly to a picture file rather than an executable, library or document.
pub fn is_image_file(path: &str) -> bool {
    let ext = path.rsplit('.').next().filter(|_| path.contains('.')).unwrap_or_default();
    matches!(ext.to_ascii_lowercase().as_str(), "png" | "ico" | "jpg" | "jpeg" | "webp" | "bmp")
}

/// Encodes an MSIX/UWP jump-list logo (`ms-appx:///...` or `ms-appdata:///...`) with its owning
/// app id so the background loader can resolve it without touching the UI thread.
pub fn package_icon(aumid: &str, uri: &str) -> String {
    let aumid = aumid.trim();
    if aumid.is_empty() {
        return String::new();
    }
    if let Some(rel) = strip_scheme(uri, "ms-appx") {
        return if rel.is_empty() { String::new() } else { format!("appx:{aumid}|{rel}") };
    }
    if let Some(rest) = strip_scheme(uri, "ms-appdata") {
        let Some((bucket, rel)) = rest.split_once('/') else {
            return String::new();
        };
        let state = match bucket.to_ascii_lowercase().as_str() {
            "local" => "LocalState",
            "roaming" => "RoamingState",
            "temp" => "TempState",
            _ => return String::new(),
        };
        if safe_rel(rel).is_some() {
            return format!("appdata:{aumid}|{state}|{rel}");
        }
    }
    String::new()
}

/// Splits an encoded MSIX/UWP jump-list logo back into `PackageIcon`.
pub fn parse_package_icon(path: &str) -> Option<PackageIcon<'_>> {
    if let Some((aumid, rel)) = path.strip_prefix("appx:").and_then(|r| r.split_once('|')) {
        return (!aumid.is_empty() && !rel.is_empty()).then_some(PackageIcon::Appx { aumid, rel });
    }
    if let Some(rest) = path.strip_prefix("appdata:") {
        let (aumid, tail) = rest.split_once('|')?;
        let (state, rel) = tail.split_once('|')?;
        return (!aumid.is_empty() && !state.is_empty() && safe_rel(rel).is_some()).then_some(PackageIcon::AppData { aumid, state, rel });
    }
    None
}

/// Resolves a `PackageIcon::AppData` reference to a path under `local_app_data`, rejecting traversal.
pub fn appdata_path(local_app_data: &str, aumid: &str, state: &str, rel: &str) -> Option<String> {
    let base = local_app_data.trim().trim_end_matches(['\\', '/']);
    let family = aumid.split_once('!')?.0.trim();
    if base.is_empty() || family.is_empty() || family.contains(['\\', '/', ':']) || family == "." || family == ".." {
        return None;
    }
    let parts = safe_rel(rel)?;
    Some(format!(r"{base}\Packages\{family}\{state}\{}", parts.join("\\")))
}

fn strip_scheme<'a>(uri: &'a str, scheme: &str) -> Option<&'a str> {
    let u = uri.trim();
    for sep in [":///", "://"] {
        let n = scheme.len() + sep.len();
        if u.get(..scheme.len()).is_some_and(|p| p.eq_ignore_ascii_case(scheme)) && u.get(scheme.len()..n) == Some(sep) {
            return Some(u[n..].trim_start_matches('/'));
        }
    }
    None
}

fn safe_rel(rel: &str) -> Option<Vec<&str>> {
    let mut parts = vec![];
    for p in rel.split(['/', '\\']) {
        if p.is_empty() || p == "." || p == ".." || p.contains(':') {
            return None;
        }
        parts.push(p);
    }
    (!parts.is_empty()).then_some(parts)
}

/// Whether `path` is safe to open on a loader thread without risking network/removable-drive stalls.
/// Bare module names (e.g. `shell32.dll`) are allowed; UNC paths and non-fixed drive letters are rejected.
pub fn is_local_icon(path: &str, fixed_drives: &[char]) -> bool {
    let p = path.trim();
    if p.is_empty() || p.starts_with(r"\\") {
        return false;
    }
    if let [drive, b':', ..] = p.as_bytes() {
        return fixed_drives.contains(&(*drive as char).to_ascii_uppercase());
    }
    true
}

/// Windows names the file of a program after the CRC-64 of its id in capitals.
pub fn file_name(id: &str) -> String {
    let mut c = u64::MAX;
    for b in id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        c ^= b as u64;
        for _ in 0..8 {
            c = if c & 1 == 1 { c >> 1 ^ 0x92C6_4265_D321_39A4 } else { c >> 1 };
        }
    }
    format!("{c:x}.customDestinations-ms")
}

/// Does the program list anything recent itself? Many only have tasks and leave the files to Windows.
pub fn has_recent(groups: &[Group]) -> bool {
    groups.iter().any(|g| !g.tasks && g.jumps.iter().any(|j| !j.label.is_empty()))
}
/// Files as lines of a menu, by their names. Where two have the same one, the folder tells them apart.
pub fn documents(files: Vec<String>) -> Vec<Jump> {
    let names: Vec<_> = files.iter().map(|f| f.rsplit('\\').next().unwrap_or_default().to_string()).collect();
    let twice = |n: &str| names.iter().filter(|x| x.eq_ignore_ascii_case(n)).count() > 1;
    let label = |n: &str, f: &str| if twice(n) { format!("{n} — {}", f[..f.len() - n.len()].trim_end_matches('\\')) } else { n.to_string() };
    files.iter().zip(&names).map(|(f, n)| Jump { label: label(n, f), exe: String::new(), args: f.clone(), icon: f.clone(), icon_index: 0 }).collect()
}

/// What fits in a menu: the program's own order, no more than `most` in all, without `known`, which the menu has already.
/// Its tasks are few, so they come before a long list of files takes all the room.
pub fn fit(groups: &[Group], most: usize, known: &[&str]) -> Vec<Group> {
    let mut left = most;
    let mut take = |g: &Group| {
        let fresh = g.jumps.iter().filter(|j| !j.label.is_empty() && !(g.tasks && known.iter().any(|k| k.to_lowercase() == j.label.to_lowercase())));
        let jumps: Vec<_> = fresh.take(left).cloned().collect();
        left -= jumps.len();
        Group { title: g.title.clone(), tasks: g.tasks, jumps }
    };
    let tasks: Vec<_> = groups.iter().map(|g| g.tasks.then(|| take(g))).collect();
    let mut out: Vec<Group> = groups.iter().zip(tasks).map(|(g, t)| t.unwrap_or_else(|| take(g))).collect();
    out.retain(|g| !g.jumps.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_are_named_like_windows_does() {
        assert_eq!(file_name("Microsoft.VisualStudioCode"), "1ced32d74a95c7bc.customDestinations-ms");
        assert_eq!(file_name("chrome"), "5d696d521de238c3.customDestinations-ms");
    }
    #[test]
    fn a_menu_takes_what_fits() {
        let g = |title: &str, tasks: bool, labels: &[&str]| Group { title: title.into(), tasks, jumps: labels.iter().map(|l| Jump { label: l.to_string(), ..Default::default() }).collect() };
        let all = [g("", true, &["New Window", "Agents"]), g("Recent", false, &["a", "", "New window", "b", "c"]), g("More", false, &["d"])];
        assert_eq!(fit(&all, 4, &["New window"]), [g("", true, &["Agents"]), g("Recent", false, &["a", "New window", "b"])]);
        assert_eq!(fit(&all, 0, &[]), []);
        assert_eq!(fit(&[all[1].clone(), all[0].clone()], 3, &[]), [g("Recent", false, &["a"]), all[0].clone()]);
        assert!(has_recent(&all) && !has_recent(&[all[0].clone(), g("Recent", false, &[""])]));
        // An untitled non-task group (e.g. an unresolvable indirect title) is not treated as tasks.
        let broken = g("", false, &["New window", "Item"]);
        assert!(has_recent(std::slice::from_ref(&broken)));
        assert_eq!(fit(std::slice::from_ref(&broken), 4, &["New window"]), [broken]);
    }
    #[test]
    fn files_with_the_same_name_say_where_they_are() {
        let files = [r"D:\My work\画板.slnx", r"C:\One\Demo.sln", r"C:\Two\DEMO.sln"].map(String::from);
        let all = documents(files.to_vec());
        assert_eq!(all.iter().map(|j| j.label.as_str()).collect::<Vec<_>>(), ["画板.slnx", r"Demo.sln — C:\One", r"DEMO.sln — C:\Two"]);
        assert!(all.iter().zip(&files).all(|(j, f)| j.exe.is_empty() && j.args == *f && j.icon == *f && j.icon_index == 0));
        assert_eq!(parse_icon_key(&all[0].icon_key()), Some(IconKey::Document(r"D:\My work\画板.slnx")));
    }
    #[test]
    fn icon_keys_and_paths() {
        let k = icon_key(r"C:\Windows\System32\shell32.dll", -21770, r"C:\Windows\explorer.exe");
        assert_eq!(parse_icon_key(&k), Some(IconKey::Shortcut { path: r"C:\Windows\System32\shell32.dll", index: -21770, fallback: r"C:\Windows\explorer.exe" }));
        assert_eq!(parse_icon_key(&icon_key(r"C:\Projects\foo,1\icon.png", 0, "")), Some(IconKey::Shortcut { path: r"C:\Projects\foo,1\icon.png", index: 0, fallback: "" }));
        assert_eq!(parse_icon_key(&icon_key(r"C:\app.exe", 0, r"C:\app.exe")), Some(IconKey::Shortcut { path: r"C:\app.exe", index: 0, fallback: "" }));
        assert!(icon_key("", 0, "").is_empty() && parse_icon_key("jump:0:").is_none() && parse_icon_key("jump:doc:").is_none());

        assert!(is_local_icon("shell32.dll", &['C']) && is_local_icon(r"c:\Windows\explorer.exe", &['C']));
        assert!(!is_local_icon(r"\\server\share\icon.ico", &['C']) && !is_local_icon(r"Z:\net\icon.ico", &['C']));
    }
    #[test]
    fn indirect_strings_and_package_uris() {
        assert!(is_indirect("@{Microsoft.YourPhone_1.0_x64__8wekyb3d8bbwe?ms-resource://Microsoft.YourPhone/Resources/Title}"));
        assert!(is_indirect(r"@%SystemRoot%\system32\shell32.dll,-8964") && is_indirect(r"@%SystemRoot%\system32\shell32.dll,-8964;v2"));
        assert!(!is_indirect("@types/react") && !is_indirect("@{not-a-resource}") && !is_indirect("@shell32.dll,-abc"));

        let appx = package_icon("Microsoft.YourPhone_8wekyb3d8bbwe!App", "ms-appx:///Assets/PhoneNotifications.png");
        assert_eq!(parse_package_icon(&appx), Some(PackageIcon::Appx { aumid: "Microsoft.YourPhone_8wekyb3d8bbwe!App", rel: "Assets/PhoneNotifications.png" }));
        // Non-ASCII right after `ms-appx://` must not panic on UTF-8 slicing.
        assert_eq!(parse_package_icon(&package_icon("App!Id", "ms-appx://ä/logo.png")), Some(PackageIcon::Appx { aumid: "App!Id", rel: "ä/logo.png" }));

        let data = package_icon("Microsoft.YourPhone_8wekyb3d8bbwe!App", "ms-appdata:///local/ContactPictures/c1.png");
        assert_eq!(parse_package_icon(&data), Some(PackageIcon::AppData { aumid: "Microsoft.YourPhone_8wekyb3d8bbwe!App", state: "LocalState", rel: "ContactPictures/c1.png" }));
        assert_eq!(
            appdata_path(r"C:\Local", "Microsoft.YourPhone_8wekyb3d8bbwe!App", "LocalState", "ContactPictures/c1.png"),
            Some(r"C:\Local\Packages\Microsoft.YourPhone_8wekyb3d8bbwe\LocalState\ContactPictures\c1.png".into())
        );
        assert!(package_icon("App!Id", "ms-appdata:///local/../secret.png").is_empty());
    }
}
