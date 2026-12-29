//! Active download progress from Steam (event-driven via Windows directory notifications).
use crate::util::thread;
use crate::Post;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::System::Threading::{WaitForMultipleObjects, INFINITE};

#[derive(Clone, Debug, PartialEq)]
pub struct SteamDownload {
    pub appid: String,
    pub name: String,
    /// 0.0..=1.0
    pub progress: f32,
    pub detail: String,
    pub paused: bool,
    pub cover: Option<String>,
    pub exe: Option<String>,
}

/// Holds OS change-notification handles for every Steam `steamapps\` directory and `logs\`.
struct Watchers {
    handles: Vec<HANDLE>,
}

impl Watchers {
    fn open(root: &Path, libs: &[PathBuf]) -> Self {
        let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
        let mut handles = Vec::new();
        let mut dirs: Vec<PathBuf> = libs.iter().map(|lib| lib.join("steamapps")).collect();
        dirs.push(root.join("logs"));
        for dir in dirs.into_iter().take(64) {
            if !dir.is_dir() {
                continue;
            }
            let wide = HSTRING::from(dir.as_os_str());
            if let Ok(h) = unsafe { FindFirstChangeNotificationW(&wide, false, filter) } {
                if h != INVALID_HANDLE_VALUE {
                    handles.push(h);
                }
            }
        }
        Self { handles }
    }

    /// Block until any watched directory changes, or `timeout_ms` elapses.
    /// Returns `true` if a file change woke us up, `false` on timeout.
    fn wait(&self, timeout_ms: u32) -> bool {
        if self.handles.is_empty() {
            std::thread::sleep(Duration::from_millis(timeout_ms.min(10_000) as u64));
            return true;
        }
        let res = unsafe { WaitForMultipleObjects(&self.handles, false, timeout_ms) };
        let idx = res.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        if idx < self.handles.len() {
            let _ = unsafe { FindNextChangeNotification(self.handles[idx]) };
            // Coalesce burst writes from Steam into a single scan.
            std::thread::sleep(Duration::from_millis(120));
            return true;
        }
        res != WAIT_TIMEOUT
    }
}

impl Drop for Watchers {
    fn drop(&mut self) {
        for h in self.handles.drain(..) {
            let _ = unsafe { FindCloseChangeNotification(h) };
        }
    }
}

#[derive(Default)]
struct Tracker {
    appid: String,
    base_log_done: u64,
    base_acf_bytes: u64,
    last_acf_bytes: u64,
    total: u64,
    est_bytes: f64,
    last_tick: Option<Instant>,
}

impl Tracker {
    fn update(
        &mut self,
        appid: &str,
        log_done: Option<u64>,
        acf_bytes: u64,
        total: u64,
        rate_mbps: f64,
        now: Instant,
    ) -> u64 {
        let log_anchor = log_done.unwrap_or(0);
        let reset = self.appid != appid || self.total != total || log_anchor != self.base_log_done;
        if reset {
            self.appid = appid.to_string();
            self.total = total;
            self.base_log_done = log_anchor;
            self.base_acf_bytes = acf_bytes;
            self.last_acf_bytes = acf_bytes;
            let start = log_anchor.max(acf_bytes).min(total);
            self.est_bytes = start as f64;
            self.last_tick = Some(now);
            return start;
        }

        if acf_bytes != self.last_acf_bytes {
            self.last_acf_bytes = acf_bytes;
            let acf_delta = acf_bytes.saturating_sub(self.base_acf_bytes);
            let measured = self.base_log_done.saturating_add(acf_delta).max(acf_bytes).min(total);
            self.est_bytes = measured as f64;
            self.last_tick = Some(now);
            return measured;
        }

        let dt = self.last_tick.map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f64()).min(5.0);
        self.last_tick = Some(now);
        if rate_mbps > 0.0 && total > 0 {
            let bps = rate_mbps * 1_000_000.0 / 8.0;
            self.est_bytes = (self.est_bytes + bps * dt).min(total as f64);
        }
        self.est_bytes as u64
    }

    fn clear(&mut self) {
        self.appid.clear();
        self.base_log_done = 0;
        self.base_acf_bytes = 0;
        self.last_acf_bytes = 0;
        self.total = 0;
        self.est_bytes = 0.0;
        self.last_tick = None;
    }
}

/// Start an event-driven background watcher for Steam downloads.
/// Uses 0% CPU and zero disk I/O while idle or paused (blocked on `WaitForMultipleObjects`),
/// wakes immediately when Steam touches any `appmanifest_*.acf` or `logs\content_log.txt`,
/// and ticks every 1s only while a download is actively running.
pub fn watch(post: Post<Vec<SteamDownload>>) {
    thread("steam-downloads", move || {
        let mut last: Vec<SteamDownload> = Vec::new();
        let mut tracker = Tracker::default();
        let mut root: Option<PathBuf> = None;
        let mut libs: Vec<PathBuf> = Vec::new();
        let mut watchers: Option<Watchers> = None;
        let mut covers: HashMap<String, Option<String>> = HashMap::new();

        loop {
            if root.is_none() {
                root = steam_root();
                if let Some(ref r) = root {
                    libs = steam_libraries(r);
                    watchers = Some(Watchers::open(r, &libs));
                } else {
                    std::thread::sleep(Duration::from_secs(15));
                    continue;
                }
            }

            let r = root.as_ref().unwrap();
            let now_list = if steam_running() {
                poll_steam(r, &libs, &mut tracker, &mut covers)
            } else {
                tracker.clear();
                Vec::new()
            };

            if now_list != last {
                last = now_list.clone();
                post(now_list);
            }

            // Active download: wake on any manifest/log change OR tick every 1s for smooth progress.
            // Idle or paused: sleep indefinitely (0% CPU, zero disk reads) until Steam writes a file.
            let any_active = last.iter().any(|d| !d.paused);
            let timeout_ms = if any_active { 1000 } else { INFINITE };
            let changed = watchers.as_ref().is_none_or(|w| w.wait(timeout_ms));
            if changed {
                let fresh_libs = steam_libraries(r);
                if fresh_libs.len() != libs.len() || fresh_libs.iter().zip(&libs).any(|(a, b)| !a.eq_ignore_ascii_case(b)) {
                    libs = fresh_libs;
                    watchers = Some(Watchers::open(r, &libs));
                }
            }
        }
    });
}

fn steam_running() -> bool {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..len]);
            if name.eq_ignore_ascii_case("steam.exe") {
                found = true;
                break;
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

fn steam_root() -> Option<PathBuf> {
    let mut buf = [0u16; 512];
    let mut bytes = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Valve\Steam"),
            w!("SteamPath"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as _),
            Some(&mut bytes),
        )
        .is_ok()
    };
    if ok && bytes >= 2 {
        let chars = (bytes as usize / 2).saturating_sub(1);
        let s = String::from_utf16_lossy(&buf[..chars]).replace('/', "\\");
        let p = PathBuf::from(s);
        if p.exists() {
            return Some(p);
        }
    }
    for fallback in [r"C:\Program Files (x86)\Steam", r"C:\Program Files\Steam"] {
        let p = PathBuf::from(fallback);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn steam_libraries(root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![root.to_path_buf()];
    let vdf = root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = std::fs::read_to_string(vdf) {
        for line in text.lines() {
            if let Some((k, v)) = parse_vdf_kv(line) {
                if k.eq_ignore_ascii_case("path") {
                    let clean = v.replace("\\\\", "\\");
                    let p = PathBuf::from(clean);
                    if p.exists() && !libs.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
                        libs.push(p);
                    }
                }
            }
        }
    }
    libs
}

/// Find a locally cached horizontal game cover in `Steam\appcache\librarycache\<appid>\`.
/// Supports both flat (`header.jpg`) and hashed-subfolder (`<hash>\library_header.jpg`) Steam layouts.
fn steam_cover_path(root: &Path, appid: &str) -> Option<String> {
    let base = root.join("appcache").join("librarycache");
    let app_dir = base.join(appid);
    let preferred = ["header.jpg", "library_header.jpg", "capsule_231x87.jpg", "library_600x900.jpg"];
    if app_dir.is_dir() {
        for name in preferred {
            let p = app_dir.join(name);
            if p.is_file() {
                return Some(p.to_string_lossy().into_owned());
            }
        }
        if let Ok(entries) = std::fs::read_dir(&app_dir) {
            let mut subdirs = Vec::new();
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    subdirs.push(p);
                }
            }
            for name in preferred {
                for sub in &subdirs {
                    let p = sub.join(name);
                    if p.is_file() {
                        return Some(p.to_string_lossy().into_owned());
                    }
                }
            }
        }
    }
    for suffix in ["_header.jpg", "_library_header.jpg", "_library_600x900.jpg"] {
        let p = base.join(format!("{appid}{suffix}"));
        if p.is_file() {
            return Some(p.to_string_lossy().into_owned());
        }
    }
    None
}

#[derive(Default)]
struct LogApp {
    /// Whether this app is currently in Steam's active/Up Next queue (`Update Queued` or `Update Running`).
    /// `Some(false)` when removed from queue (`Update Paused` without `Update Queued`, or finished).
    in_queue: Option<bool>,
    /// Whether this queued app is currently paused/waiting (`true`) vs actively downloading (`false`).
    paused: Option<bool>,
    /// Exact network download `(done, total)` from `update started : download <done>/<total>`.
    dl: Option<(u64, u64)>,
    /// Smaller = more recently seen in `content_log.txt`.
    recency: usize,
}

#[derive(Default)]
struct SteamLog {
    rate_mbps: f64,
    apps: HashMap<String, LogApp>,
}

fn read_steam_log(root: &Path) -> SteamLog {
    let path = root.join("logs").join("content_log.txt");
    let Ok(mut f) = std::fs::File::open(path) else { return SteamLog::default() };
    let Ok(meta) = f.metadata() else { return SteamLog::default() };
    let len = meta.len();
    let start = len.saturating_sub(65_536);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return SteamLog::default();
    }
    let mut buf = Vec::with_capacity((len - start) as usize);
    if f.read_to_end(&mut buf).is_err() {
        return SteamLog::default();
    }
    parse_steam_log(&String::from_utf8_lossy(&buf))
}

fn parse_steam_log(text: &str) -> SteamLog {
    let mut out = SteamLog::default();
    let mut got_rate = false;
    for (idx, line) in text.lines().rev().enumerate() {
        if !got_rate {
            if let Some(rest) = line.split("Current download rate:").nth(1) {
                let num = rest.trim().split_whitespace().next().unwrap_or("");
                if let Ok(v) = num.parse::<f64>() {
                    out.rate_mbps = v.max(0.0);
                    got_rate = true;
                }
            }
        }
        let Some(after_id) = line.split("AppID ").nth(1) else { continue };
        let Some(appid) = after_id.split_whitespace().next() else { continue };
        if !appid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let entry = out.apps.entry(appid.to_string()).or_insert_with(|| LogApp {
            in_queue: None,
            paused: None,
            dl: None,
            recency: idx,
        });
        if entry.in_queue.is_none() {
            if let Some(state) = line.split("state changed :").nth(1) {
                let queued = state.contains("Update Queued") || state.contains("Update Running");
                entry.in_queue = Some(queued);
                if entry.paused.is_none() {
                    if !queued || state.contains("(Suspended)") || !state.contains("Update Running") {
                        entry.paused = Some(true);
                    } else {
                        entry.paused = Some(false);
                    }
                }
            } else if line.contains("removed from schedule") {
                entry.in_queue = Some(false);
                if entry.paused.is_none() {
                    entry.paused = Some(true);
                }
            }
        }
        if entry.paused.is_none() {
            if line.contains("(Suspended)")
                || line.contains("result Suspended")
                || line.contains("update canceled")
                || line.contains("App update changed : None")
            {
                entry.paused = Some(true);
            } else if line.contains("update started")
                || line.contains("Update Running")
                || (line.contains("Running Update,") && !line.contains("Stopping,"))
            {
                entry.paused = Some(false);
            }
        }
        if entry.dl.is_none() {
            if let Some(rest) = line.split("update started : download ").nth(1) {
                if let Some(pair) = rest.split(',').next() {
                    if let Some((a, b)) = pair.trim().split_once('/') {
                        if let (Ok(done), Ok(total)) = (a.parse::<u64>(), b.parse::<u64>()) {
                            if total > 0 {
                                entry.dl = Some((done, total));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

trait PathEqIgnoreCase {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool;
}
impl PathEqIgnoreCase for PathBuf {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool {
        self.to_string_lossy().eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

fn parse_vdf_kv(line: &str) -> Option<(&str, &str)> {
    let mut parts = line.split('"');
    let _before = parts.next()?;
    let key = parts.next()?;
    let _between = parts.next()?;
    let val = parts.next()?;
    Some((key, val))
}

struct Candidate {
    appid: String,
    name: String,
    acf_done: u64,
    log_done: Option<u64>,
    bytes_total: u64,
    staging: bool,
    paused: bool,
    queued_only: bool,
    recency: usize,
    weight: u64,
}

fn read_manifest(path: &Path, appid: String, log: &SteamLog) -> Option<Candidate> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut name = String::new();
    let mut flags = 0u64;
    let mut bytes_dl = 0u64;
    let mut bytes_total = 0u64;
    let mut bytes_staged = 0u64;
    let mut bytes_to_stage = 0u64;
    for line in text.lines() {
        let Some((k, v)) = parse_vdf_kv(line) else { continue };
        match k {
            "name" => name = v.to_string(),
            "StateFlags" => flags = v.parse().unwrap_or(0),
            "BytesDownloaded" => bytes_dl = v.parse().unwrap_or(0),
            "BytesToDownload" => bytes_total = v.parse().unwrap_or(0),
            "BytesStaged" => bytes_staged = v.parse().unwrap_or(0),
            "BytesToStage" => bytes_to_stage = v.parse().unwrap_or(0),
            _ => {}
        }
    }
    if name.is_empty() {
        return None;
    }
    // Steam StateFlags:
    // 8 = UpdateQueued (in active/Up Next queue), 256 = UpdateRunning, 512 = UpdatePaused (removed/unscheduled),
    // 1024 = UpdateStarted, 2048 = Staging.
    let log_app = log.apps.get(&appid);
    let flag_queued = (flags & (8 | 256 | 2048)) != 0 && (flags & 512) == 0;
    let in_queue = match log_app.and_then(|a| a.in_queue) {
        Some(q) => q,
        None => flag_queued,
    };
    if !in_queue {
        return None;
    }

    let flag_running = (flags & (256 | 2048)) != 0;
    let paused = match log_app.and_then(|a| a.paused) {
        Some(p) => p,
        None => !flag_running,
    };
    let recency = log_app.map_or(usize::MAX, |a| a.recency);

    if let Some((log_done, log_total)) = log_app.and_then(|a| a.dl) {
        if log_total > 0 && log_done < log_total && (bytes_total == 0 || bytes_dl < bytes_total || log_total > bytes_total) {
            return Some(Candidate {
                appid,
                name,
                acf_done: bytes_dl,
                log_done: Some(log_done),
                bytes_total: log_total,
                staging: false,
                paused,
                queued_only: false,
                recency,
                weight: log_total,
            });
        }
    }
    if bytes_total > 0 && bytes_dl < bytes_total {
        Some(Candidate {
            appid,
            name,
            acf_done: bytes_dl,
            log_done: None,
            bytes_total,
            staging: false,
            paused,
            queued_only: false,
            recency,
            weight: bytes_total,
        })
    } else if bytes_to_stage > 0 && bytes_staged < bytes_to_stage {
        Some(Candidate {
            appid,
            name,
            acf_done: bytes_staged,
            log_done: None,
            bytes_total: bytes_to_stage,
            staging: true,
            paused,
            queued_only: false,
            recency,
            weight: bytes_to_stage,
        })
    } else {
        Some(Candidate {
            appid,
            name,
            acf_done: 0,
            log_done: None,
            bytes_total: 0,
            staging: false,
            paused: true,
            queued_only: true,
            recency,
            weight: 0,
        })
    }
}

fn poll_steam(
    root: &Path,
    libs: &[PathBuf],
    tracker: &mut Tracker,
    covers: &mut HashMap<String, Option<String>>,
) -> Vec<SteamDownload> {
    let exe_path = root.join("steam.exe");
    let exe = exe_path.exists().then(|| exe_path.to_string_lossy().into_owned());
    let log = read_steam_log(root);

    let mut cands = Vec::new();
    for lib in libs {
        let dir = lib.join("steamapps");
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let fname = fname.to_string_lossy();
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            let appid = fname
                .trim_start_matches("appmanifest_")
                .trim_end_matches(".acf")
                .to_string();
            if let Some(cand) = read_manifest(&entry.path(), appid, &log) {
                cands.push(cand);
            }
        }
    }

    if cands.is_empty() {
        tracker.clear();
        return Vec::new();
    }

    cands.sort_by(|a, b| {
        a.paused
            .cmp(&b.paused)
            .then_with(|| a.recency.cmp(&b.recency))
            .then_with(|| b.weight.cmp(&a.weight))
    });

    let now = Instant::now();
    let mut out = Vec::with_capacity(cands.len());
    for (idx, c) in cands.into_iter().enumerate() {
        let rate_mbps = if idx == 0 && !c.staging && !c.paused && c.bytes_total > 0 {
            log.rate_mbps
        } else {
            0.0
        };
        let shown_bytes = if c.bytes_total == 0 {
            0
        } else if idx == 0 {
            tracker.update(&c.appid, c.log_done, c.acf_done, c.bytes_total, rate_mbps, now)
        } else {
            c.log_done.unwrap_or(0).max(c.acf_done).min(c.bytes_total)
        };
        let progress = if c.bytes_total == 0 {
            0.0
        } else {
            (shown_bytes as f64 / c.bytes_total as f64).clamp(0.0, 1.0) as f32
        };
        let detail = if c.queued_only {
            "Queued".to_string()
        } else if c.paused {
            if idx > 0 {
                format!("Up next · {} / {}", fmt_bytes(shown_bytes), fmt_bytes(c.bytes_total))
            } else {
                format!("Paused · {} / {}", fmt_bytes(shown_bytes), fmt_bytes(c.bytes_total))
            }
        } else if c.staging {
            format!("Installing · {} / {}", fmt_bytes(shown_bytes), fmt_bytes(c.bytes_total))
        } else if rate_mbps > 0.0 {
            format!("{} / {} · {:.1} Mbps", fmt_bytes(shown_bytes), fmt_bytes(c.bytes_total), rate_mbps)
        } else {
            format!("{} / {}", fmt_bytes(shown_bytes), fmt_bytes(c.bytes_total))
        };
        let cover = covers
            .entry(c.appid.clone())
            .or_insert_with(|| steam_cover_path(root, &c.appid))
            .clone();
        out.push(SteamDownload {
            appid: c.appid,
            name: c.name,
            progress,
            detail,
            paused: c.paused,
            cover,
            exe: exe.clone(),
        });
    }
    out
}

fn fmt_bytes(b: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let f = b as f64;
    if f >= GB {
        format!("{:.1} GB", f / GB)
    } else if f >= MB {
        format!("{:.0} MB", f / MB)
    } else {
        format!("{:.0} KB", f / KB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_steam_log_queue_and_rate() {
        let sample = "\
[2026-12-28 19:20:35] AppID 2313700 update started : download 0/1468928112, store 0/0, stage 0/1713284935\n\
[2026-12-28 19:20:35] AppID 2313700 state changed : Update Required,Update Queued,Update Running,Update Started,\n\
[2026-12-28 19:20:40] AppID 2767030 state changed : Update Required,Fully Installed,Update Paused,Update Started,\n\
[2026-12-28 19:20:41] Current download rate: 25.500 Mbps\n";
        let log = parse_steam_log(sample);
        assert!((log.rate_mbps - 25.5).abs() < 0.01);
        let active = log.apps.get("2313700").unwrap();
        assert_eq!(active.in_queue, Some(true));
        assert_eq!(active.paused, Some(false));
        assert_eq!(active.dl, Some((0, 1_468_928_112)));
        let removed = log.apps.get("2767030").unwrap();
        assert_eq!(removed.in_queue, Some(false));
    }

    #[test]
    fn formats_binary_units_like_steam() {
        assert_eq!(fmt_bytes(2_251_572_096), "2.1 GB");
        assert_eq!(fmt_bytes(1_468_928_112), "1.4 GB");
        assert_eq!(fmt_bytes(273 * 1024 * 1024), "273 MB");
    }
}
