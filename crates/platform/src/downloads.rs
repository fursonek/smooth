//! Tells when a download is complete, from what happens to the names in the folder for them.
use crate::Post;
use smooth_core::downloads::complete;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::UI::Shell::FOLDERID_Downloads;

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub path: String,
    pub bytes: u64,
}

/// An ongoing download shown live inside the main pill.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveDownload {
    pub source: String,
    pub name: String,
    pub done: u64,
    pub total: Option<u64>,
    pub path: String,
}

fn vdf_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix(&needle) {
            let rest = rest.trim_start();
            let rest = rest.strip_prefix('"')?;
            let end = rest.find('"')?;
            return Some(&rest[..end]);
        }
    }
    None
}

fn steam_libraries() -> Vec<PathBuf> {
    let mut libs = Vec::new();
    let root = crate::util::reg_text(windows::Win32::System::Registry::HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)\Steam"));
    let main_apps = root.join("steamapps");
    if main_apps.is_dir() {
        libs.push(main_apps.clone());
    }
    let vdf = main_apps.join("libraryfolders.vdf");
    if let Ok(text) = std::fs::read_to_string(vdf) {
        for line in text.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("\"path\"") {
                if let Some(rest) = rest.trim_start().strip_prefix('"') {
                    if let Some(end) = rest.find('"') {
                        let p = PathBuf::from(rest[..end].replace(r"\\", r"\")).join("steamapps");
                        if p.is_dir() && !libs.contains(&p) {
                            libs.push(p);
                        }
                    }
                }
            }
        }
    }
    libs
}

fn active_steam_all() -> Vec<ActiveDownload> {
    let mut out = Vec::new();
    for lib in steam_libraries() {
        let Ok(rd) = std::fs::read_dir(&lib) else { continue };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
            let flags: u64 = vdf_value(&text, "StateFlags").and_then(|v| v.parse().ok()).unwrap_or(0);
            let done: u64 = vdf_value(&text, "BytesDownloaded").and_then(|v| v.parse().ok()).unwrap_or(0);
            let total: u64 = vdf_value(&text, "BytesToDownload").and_then(|v| v.parse().ok()).unwrap_or(0);
            // Bit 1024 = StateUpdateDownloading; also catch active byte counters.
            if total > 0 && done < total && (flags & 1024 != 0 || done > 0) {
                let app_name = vdf_value(&text, "name").unwrap_or("Steam").to_string();
                out.push(ActiveDownload { source: "Steam".into(), name: app_name, done, total: Some(total), path: lib.to_string_lossy().into_owned() });
            }
        }
    }
    out
}

fn active_browser_all() -> Vec<ActiveDownload> {
    let Some(dir): Option<PathBuf> = crate::apps::known_dir(&FOLDERID_Downloads) else { return Vec::new() };
    let endings = [".crdownload", ".part", ".partial", ".opdownload", ".download", ".!ut", ".!qb"];
    let mut items: Vec<(std::time::SystemTime, ActiveDownload)> = Vec::new();
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    for entry in rd.flatten() {
        let fname = entry.file_name().to_string_lossy().into_owned();
        let lower = fname.to_lowercase();
        let Some(ext) = endings.iter().find(|e| lower.ends_with(*e)) else { continue };
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let mod_time = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        let clean = fname[..fname.len() - ext.len()].to_string();
        let name = if clean.trim().is_empty() { fname } else { clean };
        let d = ActiveDownload { source: "Browser".into(), name, done: meta.len(), total: None, path: dir.to_string_lossy().into_owned() };
        items.push((mod_time, d));
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.0));
    items.into_iter().map(|(_, d)| d).collect()
}

/// Checks Steam and the user's Downloads folder for all ongoing downloads.
pub fn active_all() -> Vec<ActiveDownload> {
    let mut all = active_steam_all();
    all.extend(active_browser_all());
    all
}

/// Checks Steam and the user's Downloads folder for an ongoing download.
pub fn active() -> Option<ActiveDownload> {
    active_all().into_iter().next()
}

static ACTIVE_WATCH: AtomicU32 = AtomicU32::new(0);
pub fn stop_active() {
    ACTIVE_WATCH.fetch_add(1, Relaxed);
}

/// Polls every 2 seconds for active Steam or browser downloads, posting only when the list changes.
pub fn watch_active(post: Post<Vec<ActiveDownload>>) {
    let me = ACTIVE_WATCH.fetch_add(1, Relaxed) + 1;
    crate::util::thread("active-downloads", move || {
        let mut last: Vec<ActiveDownload> = Vec::new();
        loop {
            if ACTIVE_WATCH.load(Relaxed) != me {
                break;
            }
            let now = active_all();
            if now != last {
                last = now.clone();
                post(now);
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
}

/// Names that changed: what happened, and to which.
fn changes(b: &[u8]) -> Vec<(FILE_ACTION, String)> {
    let word = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let (mut at, mut out) = (0, vec![]);
    while let (Some(next), Some(action), Some(len)) = (word(at), word(at + 4), word(at + 8)) {
        let Some(name) = b.get(at + 12..at + 12 + len as usize) else { break };
        out.push((FILE_ACTION(action), String::from_utf16_lossy(&name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())));
        if next == 0 {
            break;
        }
        at += next as usize;
    }
    out
}

/// Which watch is the present one. Those before it end with the next change they hear of.
static WATCH: AtomicU32 = AtomicU32::new(0);
pub fn stop() {
    WATCH.fetch_add(1, Relaxed);
}
/// Sleeps until a name in the folder changes.
pub fn watch(post: Post<Download>) {
    let me = WATCH.fetch_add(1, Relaxed) + 1;
    crate::util::thread("downloads", move || {
        let Some(dir): Option<PathBuf> = crate::apps::known_dir(&FOLDERID_Downloads) else { return };
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let Ok(folder) = (unsafe { CreateFileW(&HSTRING::from(dir.as_os_str()), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) }) else { return };
        // Windows wants it aligned like this.
        let mut buffer = vec![0u32; 4096];
        let mut from = String::new();
        loop {
            let mut n = 0;
            let r = unsafe { ReadDirectoryChangesW(folder, buffer.as_mut_ptr().cast(), size_of_val(&buffer[..]) as u32, false, FILE_NOTIFY_CHANGE_FILE_NAME, Some(&mut n), None, None) };
            if r.is_err() || WATCH.load(Relaxed) != me {
                break;
            }
            let bytes: Vec<u8> = buffer.iter().flat_map(|w| w.to_le_bytes()).take(n as usize).collect();
            for (action, name) in changes(&bytes) {
                match action {
                    FILE_ACTION_RENAMED_OLD_NAME => from = name,
                    FILE_ACTION_RENAMED_NEW_NAME if complete(&std::mem::take(&mut from), &name) => {
                        let path = dir.join(name);
                        if let Ok(m) = path.metadata() {
                            post(Download { path: path.to_string_lossy().into_owned(), bytes: m.len() });
                        }
                    }
                    _ => {}
                }
            }
        }
        unsafe {
            let _ = CloseHandle(folder);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_what_windows_writes_down() {
        let entry = |next: u32, action: u32, name: &str| {
            let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            [&next.to_le_bytes()[..], &action.to_le_bytes(), &(name.len() as u32).to_le_bytes(), &name].concat()
        };
        let two = [entry(16, 4, "ab"), entry(0, 5, "ż.pdf")].concat();
        assert_eq!(changes(&two), [(FILE_ACTION_RENAMED_OLD_NAME, "ab".into()), (FILE_ACTION_RENAMED_NEW_NAME, "ż.pdf".into())]);
        assert!(changes(&[]).is_empty() && changes(&two[..9]).is_empty());
        assert_eq!(changes(&two[..20]).len(), 1, "cut off in the middle");
    }
}
