//! Shell-side adapter for the pure core folder-routing policy.
//!
//! Only paths that are real filesystem items are routable. Dedicated Smooth Files
//! entry points bypass this module; every caller keeps its own original fallback.
use smooth_core::config::Config;
use smooth_core::files::{route, Destination, FolderRequest, FolderSource, Routing};
use std::path::{Path, PathBuf};

pub fn destination(cfg: &Config, full_mode: bool, source: FolderSource, folder: PathBuf, select: Option<PathBuf>, supported: bool) -> Destination {
    route(
        Routing { setting: cfg.files.replace_explorer_while_running, full_mode, configured_manager: cfg.tools.configured_file_manager().is_some() },
        FolderRequest { source, folder, select, supported },
    )
}

/// A path that can be routed without touching the filesystem. Shell namespace and URL
/// targets are never filesystem items, so reject them before any worker is spawned.
pub fn filesystem_target(target: &str) -> Option<PathBuf> {
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed.starts_with("shell:") || trimmed.starts_with("::{") || trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return None;
    }
    Some(PathBuf::from(trimmed))
}

/// Pure parent/selection candidate for reveal; no `exists()`/`is_dir()` on the caller thread.
pub fn reveal_candidate(target: &str) -> Option<(PathBuf, PathBuf)> {
    let path = filesystem_target(target)?;
    let parent = path.parent()?.to_path_buf();
    Some((parent, path))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    Folder(PathBuf),
    File(PathBuf),
}

/// Run `check` off-thread and wait at most `timeout`. Timeouts and failures return None,
/// so callers fail open to the original shell action.
pub fn bounded_probe<T: Send + 'static>(target: String, timeout: std::time::Duration, check: impl FnOnce(&Path) -> Option<T> + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    smooth_platform::util::thread("route-probe", move || {
        let _ = tx.send(check(Path::new(&target)));
    });
    rx.recv_timeout(timeout).unwrap_or_default()
}

/// Classify a filesystem path on a worker thread with a short bounded wait.
pub fn probe_path(target: &str, timeout: std::time::Duration) -> Option<Probe> {
    let path = filesystem_target(target)?;
    bounded_probe(target.trim().to_string(), timeout, move |p| {
        let meta = std::fs::metadata(p).ok()?;
        if meta.is_dir() {
            Some(Probe::Folder(path.clone()))
        } else if meta.is_file() {
            Some(Probe::File(path.clone()))
        } else {
            None
        }
    })
}

/// A real folder or file that can be shown in Smooth Files: parent folder plus the
/// item to select. This helper is bounded and not for the UI thread's default path;
/// `Act::Reveal` checks routing policy first and only probes when Smooth Files will open.
#[cfg(test)]
pub fn reveal_request(target: &str) -> Option<(PathBuf, Option<PathBuf>)> {
    let (parent, path) = reveal_candidate(target)?;
    let probed = probe_path(target, PROBE_TIMEOUT)?;
    match probed {
        Probe::Folder(_) | Probe::File(_) => Some((parent, Some(path))),
    }
}

pub const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(150);

#[cfg(test)]
mod tests {
    use super::*;

    fn config(setting: bool, manager: &str) -> Config {
        Config::parse(&format!("[tools]\nfile_manager = {manager:?}\n[files]\nreplace_explorer_while_running = {setting}\n"))
    }

    #[test]
    fn routing_keeps_its_opt_in_and_manager_precedence() {
        let home = PathBuf::from(r"C:\Users\rohan");
        let request = |cfg: &Config, full| destination(cfg, full, FolderSource::WinE, home.clone(), None, true);
        assert_eq!(request(&config(false, ""), true), Destination::Original);
        assert_eq!(request(&config(true, ""), false), Destination::Original);
        assert_eq!(request(&config(true, "Files.exe"), true), Destination::Original);
        assert_eq!(request(&config(true, "explorer.exe"), true), Destination::Original);
        assert_eq!(request(&config(true, ""), true), Destination::Smooth { folder: home, select: None });
    }

    #[test]
    fn reveal_request_returns_parent_and_selection_only_for_real_paths() {
        let root = std::env::temp_dir().join(format!("smooth-routing-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("নোট.txt");
        std::fs::write(&file, "x").unwrap();
        let (folder, select) = reveal_request(&file.to_string_lossy()).expect("real file is revealable");
        assert_eq!(folder, root);
        assert_eq!(select.as_deref(), Some(file.as_path()));
        let (folder, select) = reveal_request(&root.to_string_lossy()).expect("real folder is revealable");
        assert_eq!(folder, root.parent().unwrap());
        assert_eq!(select.as_deref(), Some(root.as_path()));
        assert_eq!(reveal_request(r"shell:RecycleBinFolder"), None);
        assert_eq!(reveal_request(&root.join("missing.txt").to_string_lossy()), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn unsupported_and_reveal_selection_follow_core_policy() {
        let cfg = config(true, "");
        let folder = PathBuf::from(r"C:\folder");
        assert_eq!(destination(&cfg, true, FolderSource::SearchFolder, folder.clone(), None, false), Destination::Original);
        let select = Some(PathBuf::from(r"C:\folder\item.txt"));
        let got = destination(&cfg, true, FolderSource::Reveal, folder.clone(), select.clone(), true);
        assert_eq!(got, Destination::Smooth { folder: folder.clone(), select: select.clone() });
        let got = destination(&cfg, true, FolderSource::SearchFolder, folder.clone(), select, true);
        assert_eq!(got, Destination::Smooth { folder, select: None });
    }

    #[test]
    fn filesystem_target_rejects_virtual_and_url_paths_without_io() {
        for bad in ["", "shell:RecycleBinFolder", "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "http://example.com", "https://example.com"] {
            assert_eq!(filesystem_target(bad), None, "must reject {bad}");
        }
        assert_eq!(filesystem_target(r"C:\Users\rohan"), Some(PathBuf::from(r"C:\Users\rohan")));
        assert!(reveal_candidate("shell:RecycleBinFolder").is_none());
    }

    #[test]
    fn bounded_probe_times_out_and_returns_none() {
        let start = std::time::Instant::now();
        let got: Option<()> = bounded_probe("slow".to_string(), std::time::Duration::from_millis(60), |_| {
            std::thread::sleep(std::time::Duration::from_millis(400));
            Some(())
        });
        assert_eq!(got, None);
        assert!(start.elapsed() < std::time::Duration::from_millis(350), "probe must not block past its deadline");
    }

    #[test]
    fn probe_path_classifies_real_files_folders_and_missing_paths() {
        let root = std::env::temp_dir().join(format!("smooth-probe-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("নোট.txt");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(probe_path(&root.to_string_lossy(), PROBE_TIMEOUT), Some(Probe::Folder(root.clone())));
        assert_eq!(probe_path(&file.to_string_lossy(), PROBE_TIMEOUT), Some(Probe::File(file.clone())));
        assert_eq!(probe_path(&root.join("missing.txt").to_string_lossy(), PROBE_TIMEOUT), None);
        assert_eq!(probe_path(r"shell:RecycleBinFolder", PROBE_TIMEOUT), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
