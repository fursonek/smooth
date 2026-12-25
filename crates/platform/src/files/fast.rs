//! Optional in-memory index. Disk work never holds the lock used by a search.
use crate::util::thread;
use crate::Post;
use notify::event::ModifyKind;
use notify::{EventKind, RecursiveMode, Watcher};
use smooth_core::file_index::{Directory, Index};
use std::collections::{HashSet, VecDeque};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, RwLock};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

pub struct Fast {
    pub index: Arc<RwLock<Index>>,
    stop: Arc<AtomicBool>,
    wake: Sender<()>,
}
impl Drop for Fast {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        let _ = self.wake.send(());
    }
}

fn roots() -> Vec<PathBuf> {
    let disks: Vec<_> = crate::stats::fixed().into_iter().map(|d| PathBuf::from(format!("{d}:\\"))).collect();
    // Start with this user's files, even if they live on a different drive.
    let home = super::home().map(PathBuf::from).filter(|p| disks.iter().any(|d| p.starts_with(d)));
    home.into_iter().chain(disks).collect()
}

fn skip(name: &str, drive: bool) -> bool {
    ["AppData", "Start Menu", ".git", "node_modules", "$Recycle.Bin", "System Volume Information"].iter().any(|n| name.eq_ignore_ascii_case(n))
        || drive && ["Windows", "Users", "Program Files", "Program Files (x86)", "ProgramData"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

fn ordinary(meta: &std::fs::Metadata) -> bool {
    meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_REPARSE_POINT).0 == 0
}

fn read(dir: &Path, stop: &AtomicBool) -> Directory {
    let mut listing = Directory::default();
    let drive = dir.parent().is_none();
    // A folder may have become a junction since its parent was read.
    if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && (drive || ordinary(&m))) {
        return listing;
    }
    let Ok(items) = std::fs::read_dir(dir) else { return listing };
    for item in items.flatten() {
        if stop.load(Relaxed) {
            break;
        }
        let Ok(meta) = item.metadata() else { continue };
        let Ok(name) = item.file_name().into_string() else { continue };
        if ordinary(&meta) && !(meta.is_dir() && skip(&name, drive)) {
            listing.add(&name, meta.is_dir());
        }
    }
    listing
}

#[derive(Default)]
struct Changes {
    dirs: HashSet<PathBuf>,
    rescan: bool,
}

impl Fast {
    pub fn new(ready: Post<()>) -> Self {
        Self::start(roots, ready)
    }

    fn start(places: impl FnOnce() -> Vec<PathBuf> + Send + 'static, ready: Post<()>) -> Self {
        let (wake, rx) = channel();
        let fast = Fast { index: Default::default(), stop: Default::default(), wake };
        let (index, stop, wake) = (fast.index.clone(), fast.stop.clone(), fast.wake.clone());
        thread("file-index", move || {
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
            let roots = places();
            let pending = Arc::new(std::sync::Mutex::new(Changes::default()));
            let changed = pending.clone();
            // Coalesce bursts such as extracting a zip into one listing per changed directory.
            let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let Ok(e) = event else { return };
                let rescan = e.need_rescan();
                if !rescan && !matches!(e.kind, EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))) {
                    return;
                }
                let mut p = changed.lock().unwrap();
                let sleeping = p.dirs.is_empty() && !p.rescan;
                p.rescan |= rescan;
                for path in e.paths {
                    if let Some(dir) = path.parent() {
                        if !dir.iter().filter_map(|s| s.to_str()).any(|s| skip(s, false)) {
                            p.dirs.insert(dir.into());
                        }
                    }
                }
                if sleeping && (p.rescan || !p.dirs.is_empty()) {
                    let _ = wake.send(());
                }
            });
            // Watch before listing so a change during the walk is caught too.
            let Ok(mut watcher) = watcher else { return };
            let mut watched = Vec::<PathBuf>::new();
            for root in roots.into_iter().rev() {
                if watched.iter().any(|d| root.starts_with(d)) || watcher.watch(&root, RecursiveMode::Recursive).is_ok() {
                    watched.push(root);
                }
            }
            watched.reverse();
            if watched.is_empty() {
                return;
            }
            let mut queue = VecDeque::from(watched.clone());
            let mut building = true;
            loop {
                while let Some(dir) = queue.pop_front() {
                    if stop.load(Relaxed) {
                        return;
                    }
                    let entries = read(&dir, &stop);
                    let children = index.write().unwrap().replace(dir, entries);
                    queue.extend(children);
                }
                if building {
                    ready(());
                    building = false;
                }
                if rx.recv().is_err() || stop.load(Relaxed) {
                    return;
                }
                // Let a rename or a burst of writes finish before reading the directory.
                std::thread::sleep(std::time::Duration::from_millis(60));
                let changes = std::mem::take(&mut *pending.lock().unwrap());
                if changes.rescan {
                    *index.write().unwrap() = Index::default();
                    queue.extend(watched.iter().cloned());
                    building = true;
                } else {
                    // Ignore events in excluded trees. Relist parents before children.
                    let mut dirs: Vec<_> = changes.dirs.into_iter().collect();
                    dirs.sort();
                    for dir in dirs {
                        if stop.load(Relaxed) {
                            return;
                        }
                        if index.read().unwrap().contains(&dir) {
                            let entries = read(&dir, &stop);
                            queue.extend(index.write().unwrap().replace(dir, entries));
                        }
                    }
                }
            }
        });
        fast
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, Instant};

    #[test]
    fn names_follow_creates_renames_and_deletes() {
        let root = std::env::temp_dir().join(format!("smooth-names-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("node_modules")).unwrap();
        fs::write(root.join("node_modules/ignored.txt"), []).unwrap();
        fs::write(root.join("first.txt"), []).unwrap();
        let (tx, rx) = channel();
        let path = root.clone();
        let fast = Fast::start(move || vec![path], Arc::new(move |_| tx.send(()).unwrap()));
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let wait = |expected: &[&str]| {
            let start = Instant::now();
            loop {
                let hits = fast.index.read().unwrap().search("*.txt", 10, || true);
                let mut names: Vec<_> = hits.iter().map(|h| h.name.as_str()).collect();
                names.sort();
                if names == expected {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(5), "wanted {expected:?}, saw {names:?}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        wait(&["first.txt"]);
        fs::rename(root.join("first.txt"), root.join("renamed.txt")).unwrap();
        wait(&["renamed.txt"]);
        fs::create_dir(root.join("folder")).unwrap();
        fs::write(root.join("folder/added.txt"), []).unwrap();
        wait(&["added.txt", "renamed.txt"]);
        fs::remove_dir_all(root.join("folder")).unwrap();
        wait(&["renamed.txt"]);
        drop(fast);
        let _ = fs::remove_dir_all(root);
    }
}
