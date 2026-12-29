//! Places, folder enumeration, native Explorer fallback and change watching for Smooth Files.
use crate::util::take;
use crate::Post;
use std::collections::HashSet;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, ERROR_NO_MORE_FILES, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, ReadDirectoryChangesW, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FIND_FIRST_EX_LARGE_FETCH, OPEN_EXISTING, WIN32_FIND_DATAW,
};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, INFINITE};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Profile, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Known {
    Home,
    Desktop,
    Downloads,
    Documents,
    Pictures,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlaceKind {
    Known(Known),
    Drive(char),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub kind: PlaceKind,
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub path: PathBuf,
    pub folder: bool,
    pub size: Option<u64>,
    pub modified: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListError {
    Cancelled,
    Unreadable(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Changed,
    Overflow,
}

pub fn notify_kind(bytes: usize) -> Change {
    if bytes == 0 {
        Change::Overflow
    } else {
        Change::Changed
    }
}

fn wide_z(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

fn filetime_unix(ft: windows::Win32::Foundation::FILETIME) -> Option<i64> {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    (ticks > 0).then(|| (ticks / 10_000_000) as i64 - 11_644_473_600)
}

struct FindGuard(HANDLE);
impl Drop for FindGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = FindClose(self.0);
        }
    }
}

fn row_from(dir: &Path, data: &WIN32_FIND_DATAW) -> Option<Row> {
    let len = data.cFileName.iter().position(|c| *c == 0).unwrap_or(data.cFileName.len());
    let name = String::from_utf16_lossy(&data.cFileName[..len]);
    if name == "." || name == ".." {
        return None;
    }
    let folder = (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
    let size = (!folder).then_some(((data.nFileSizeHigh as u64) << 32) | data.nFileSizeLow as u64);
    Some(Row { name, path: dir.join(OsString::from_wide(&data.cFileName[..len])), folder, size, modified: filetime_unix(data.ftLastWriteTime) })
}

/// Enumerate one folder with the wide Win32 API. Paths stay raw `PathBuf`s; only the display name is converted
/// lossily. Cancellation is checked before opening and every 256 entries.
pub fn list(dir: &Path, cancel: &AtomicBool) -> Result<Vec<Row>, ListError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(ListError::Cancelled);
    }
    let pattern = dir.join("*");
    let pattern_wide = wide_z(&pattern);
    let mut data = WIN32_FIND_DATAW::default();
    let handle = unsafe { FindFirstFileExW(PCWSTR(pattern_wide.as_ptr()), FindExInfoBasic, &mut data as *mut _ as _, FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH) }
        .map_err(|e| ListError::Unreadable(e.to_string()))?;
    let _guard = FindGuard(handle);

    let mut rows = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(ListError::Cancelled);
        }
        if let Some(row) = row_from(dir, &data) {
            rows.push(row);
        }
        if let Err(e) = unsafe { FindNextFileW(handle, &mut data) } {
            return if e.code() == ERROR_NO_MORE_FILES.to_hresult() { Ok(rows) } else { Err(ListError::Unreadable(e.to_string())) };
        }
    }
}

fn known_dir(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(take).filter(|p| !p.is_empty()).map(PathBuf::from) }
}

/// Existing known folders first, in fixed order, then fixed drive roots. No duplicates, no missing paths.
pub fn places() -> Vec<Place> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let known = [
        (Known::Home, &FOLDERID_Profile),
        (Known::Desktop, &FOLDERID_Desktop),
        (Known::Downloads, &FOLDERID_Downloads),
        (Known::Documents, &FOLDERID_Documents),
        (Known::Pictures, &FOLDERID_Pictures),
    ];
    for (kind, id) in known {
        if let Some(path) = known_dir(id) {
            if path.is_dir() && seen.insert(path.clone()) {
                out.push(Place { kind: PlaceKind::Known(kind), path });
            }
        }
    }
    for letter in crate::stats::fixed() {
        let path = PathBuf::from(format!("{letter}:\\"));
        if path.is_dir() && seen.insert(path.clone()) {
            out.push(Place { kind: PlaceKind::Drive(letter), path });
        }
    }
    out
}

struct Shared {
    stop_handle: Mutex<Option<usize>>,
    dir_handle: Mutex<Option<usize>>,
    stop_requested: AtomicBool,
    stopped: AtomicBool,
}

impl Shared {
    fn signal(&self) {
        self.stop_requested.store(true, Ordering::Release);
        // Cancel the outstanding overlapped read first, then wake the worker event as a fallback.
        if let Ok(dir) = self.dir_handle.lock() {
            if let Some(raw) = *dir {
                unsafe {
                    let _ = CancelIoEx(HANDLE(raw as _), None);
                }
            }
        }
        if let Ok(state) = self.stop_handle.lock() {
            if let Some(raw) = *state {
                unsafe {
                    let _ = SetEvent(HANDLE(raw as _));
                }
            }
        }
    }
}

pub struct Watch {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl Watch {
    pub fn stop(&mut self) {
        self.shared.signal();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
    pub fn stopped(&self) -> bool {
        self.shared.stopped.load(Ordering::Acquire)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.shared.signal();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

const BUFFER_BYTES: usize = 16 * 1024;

fn worker_loop(dir_raw: usize, dir_path: PathBuf, shared: &Arc<Shared>, post: &Post<()>, ready: mpsc::SyncSender<bool>) {
    let dir = Owned(HANDLE(dir_raw as _));
    if let Ok(mut state) = shared.dir_handle.lock() {
        *state = Some(dir_raw);
    }
    let io = match unsafe { CreateEventW(None, true, false, None) } {
        Ok(h) => Owned(h),
        Err(_) => {
            let _ = ready.send(false);
            return;
        }
    };
    let stop = match unsafe { CreateEventW(None, true, false, None) } {
        Ok(h) => Owned(h),
        Err(_) => {
            let _ = ready.send(false);
            return;
        }
    };
    if let Ok(mut state) = shared.stop_handle.lock() {
        *state = Some(stop.0 .0 as usize);
        if shared.stop_requested.load(Ordering::Acquire) {
            unsafe {
                let _ = SetEvent(stop.0);
            }
        }
    }

    // The worker owns the change buffer, OVERLAPPED and all handles until it leaves this block.
    let mut buffer = vec![0u64; BUFFER_BYTES / std::mem::size_of::<u64>()];
    let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
    let mut armed = false;

    loop {
        if shared.stop_requested.load(Ordering::Acquire) {
            if !armed {
                let _ = ready.send(false);
            }
            break;
        }
        unsafe {
            let _ = ResetEvent(io.0);
        }
        let mut ov = OVERLAPPED { hEvent: io.0, ..Default::default() };
        let call = unsafe { ReadDirectoryChangesW(dir.0, buffer.as_mut_ptr() as *mut _, (buffer.len() * std::mem::size_of::<u64>()) as u32, false, filter, None, Some(&mut ov), None) };
        let pending = matches!(&call, Err(e) if e.code() == ERROR_IO_PENDING.to_hresult());
        if call.is_err() && !pending {
            if !armed {
                let _ = ready.send(false);
            } else if !shared.stop_requested.load(Ordering::Acquire) {
                post(());
            }
            break;
        }
        if !armed {
            armed = true;
            let _ = ready.send(true);
        }
        // The overlapped read is outstanding: always wait for completion or stop before touching the
        // buffer/OVERLAPPED/runtime state. Stop is first so simultaneous signals prefer cancellation.
        let wait = unsafe { WaitForMultipleObjects(&[stop.0, io.0], false, INFINITE) };
        let index = wait.0.wrapping_sub(WAIT_OBJECT_0.0);
        if index == 0 {
            unsafe {
                let _ = CancelIoEx(dir.0, Some(&ov));
                let mut ignored = 0u32;
                let _ = GetOverlappedResult(dir.0, &ov, &mut ignored, true);
            }
            break;
        }
        if index != 1 {
            unsafe {
                let _ = CancelIoEx(dir.0, Some(&ov));
                let mut ignored = 0u32;
                let _ = GetOverlappedResult(dir.0, &ov, &mut ignored, true);
            }
            if !shared.stop_requested.load(Ordering::Acquire) {
                post(());
            }
            break;
        }
        let mut bytes = 0u32;
        match unsafe { GetOverlappedResult(dir.0, &ov, &mut bytes, false) } {
            Ok(()) => {
                if shared.stop_requested.load(Ordering::Acquire) {
                    break;
                }
                // The callback has no payload: an ordinary notification and a buffer overflow both mean
                // "refresh everything". If the watched root disappeared, report it once and end.
                let _ = notify_kind(bytes as usize);
                post(());
                if !dir_path.is_dir() {
                    break;
                }
            }
            Err(_) => {
                if shared.stop_requested.load(Ordering::Acquire) {
                    break;
                }
                post(());
                break;
            }
        }
    }

    if let Ok(mut state) = shared.stop_handle.lock() {
        *state = None;
    }
    if let Ok(mut state) = shared.dir_handle.lock() {
        *state = None;
    }
    // Owned handles and buffer drop here, before `stopped` becomes true.
}

/// Watch one folder without polling. The worker owns the overlapped read and handles; `stop` only signals the stop
/// event and returns immediately. The callback is posted once per wait cycle. `watch` waits only for the worker's
/// first read to be armed (bounded) so an immediate change is never lost.
pub fn watch(dir: &Path, post: Post<()>) -> Option<Watch> {
    let wide = wide_z(dir);
    let dir_handle = unsafe {
        CreateFileW(PCWSTR(wide.as_ptr()), FILE_LIST_DIRECTORY.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, None)
    }
    .ok()?;
    let dir_raw = dir_handle.0 as usize;
    let shared = Arc::new(Shared { stop_handle: Mutex::new(None), dir_handle: Mutex::new(None), stop_requested: AtomicBool::new(false), stopped: AtomicBool::new(false) });
    let (ready_tx, ready_rx) = mpsc::sync_channel::<bool>(1);
    let worker_shared = shared.clone();
    let worker_path = dir.to_path_buf();
    let spawned = std::thread::Builder::new().name("files-watch".into()).stack_size(256 * 1024).spawn(move || {
        worker_loop(dir_raw, worker_path, &worker_shared, &post, ready_tx);
        worker_shared.stopped.store(true, Ordering::Release);
    });
    let worker = match spawned {
        Ok(w) => w,
        Err(_) => {
            unsafe {
                let _ = CloseHandle(dir_handle);
            }
            return None;
        }
    };
    match ready_rx.recv_timeout(std::time::Duration::from_secs(2)) {
        Ok(true) => Some(Watch { shared, worker: Some(worker) }),
        _ => {
            shared.signal();
            let _ = worker.join();
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::explorer_select_argument;
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
    use std::sync::{mpsc, Arc};
    use std::time::{Duration, Instant};

    fn temp(tag: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Relaxed);
        std::env::temp_dir().join(format!("smooth-files-{tag}-{}-{n}", std::process::id()))
    }

    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn list_preserves_unicode_paths_and_never_touches_cancelled_work() {
        let dir = temp("list");
        let _cleanup = Cleanup(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("নোট.txt"), b"abc").unwrap();
        std::fs::create_dir(dir.join("dir one")).unwrap();
        let rows = list(&dir, &AtomicBool::new(false)).unwrap();
        assert!(rows.iter().all(|r| r.name != "." && r.name != ".."));
        let note = rows.iter().find(|r| r.path == dir.join("নোট.txt")).unwrap();
        assert_eq!(note.name, "নোট.txt");
        assert!(!note.folder);
        assert_eq!(note.size, Some(3));
        assert!(note.modified.is_some());
        let sub = rows.iter().find(|r| r.path == dir.join("dir one")).unwrap();
        assert!(sub.folder);
        assert_eq!(sub.size, None);
        assert!(rows.len() == 2, "only the two entries: {rows:?}");
        assert!(matches!(list(&dir, &AtomicBool::new(true)), Err(ListError::Cancelled)));
        let missing = dir.join("missing");
        assert!(matches!(list(&missing, &AtomicBool::new(true)), Err(ListError::Cancelled)));
        assert!(matches!(list(&missing, &AtomicBool::new(false)), Err(ListError::Unreadable(_))));
        let empty = temp("empty");
        let _empty_cleanup = Cleanup(empty.clone());
        std::fs::create_dir_all(&empty).unwrap();
        assert!(list(&empty, &AtomicBool::new(false)).unwrap().is_empty());
    }

    #[test]
    fn places_has_no_duplicates_and_only_existing_paths() {
        let all = places();
        let mut seen = HashSet::new();
        for place in &all {
            assert!(place.path.is_dir(), "missing place: {:?}", place.path);
            assert!(seen.insert(place.path.clone()), "duplicate place: {:?}", place.path);
        }
        let order = [Known::Home, Known::Desktop, Known::Downloads, Known::Documents, Known::Pictures];
        let mut last = 0usize;
        let mut last_known = None;
        for known in order {
            if let Some(index) = all.iter().position(|p| p.kind == PlaceKind::Known(known)) {
                assert!(index >= last, "known places out of order at {known:?}");
                last = index;
                last_known = Some(index);
            }
        }
        if let Some(first_drive) = all.iter().position(|p| matches!(p.kind, PlaceKind::Drive(_))) {
            if let Some(k) = last_known {
                assert!(k < first_drive, "known places must precede drives");
            }
        }
    }

    #[test]
    fn watch_posts_a_change_then_stops_cleanly() {
        let dir = temp("watch");
        let _cleanup = Cleanup(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = mpsc::channel();
        let mut w = watch(
            &dir,
            Arc::new(move |_| {
                let _ = tx.send(());
            }),
        )
        .unwrap();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let started = Instant::now();
        w.stop();
        assert!(started.elapsed() < Duration::from_millis(250));
        let wait = Instant::now();
        while !w.stopped() && wait.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(w.stopped());
    }

    #[test]
    fn deleted_watched_folder_posts_once_and_ends() {
        let dir = temp("delete");
        let _cleanup = Cleanup(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = mpsc::channel();
        let w = watch(
            &dir,
            Arc::new(move |_| {
                let _ = tx.send(());
            }),
        )
        .unwrap();
        // `watch` returns only after its first read is armed, so deleting the empty root immediately is safe.
        // Removing an extra seed file would itself be a legitimate change notification and is a separate event.
        std::fs::remove_dir_all(&dir).unwrap();
        let wait = Instant::now();
        while !w.stopped() && wait.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(w.stopped(), "watcher did not stop after folder deletion");
        let mut posts = 0usize;
        while rx.try_recv().is_ok() {
            posts += 1;
        }
        assert_eq!(posts, 1, "deletion/error must post exactly once");
    }

    #[test]
    fn watch_start_stop_repeats_cleanly() {
        let dir = temp("cycles");
        let _cleanup = Cleanup(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        for cycle in 0..20 {
            let mut w = watch(&dir, Arc::new(|_| {})).unwrap();
            let started = Instant::now();
            w.stop();
            assert!(started.elapsed() < Duration::from_millis(250), "stop blocked on cycle {cycle}");
            let wait = Instant::now();
            while !w.stopped() && wait.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(w.stopped(), "watcher did not stop on cycle {cycle}");
        }
        assert!(watch(&dir.join("missing"), Arc::new(|_| {})).is_none());
    }

    #[test]
    fn notify_overflow_and_wide_explorer_arguments() {
        assert!(matches!(notify_kind(0), Change::Overflow));
        assert!(matches!(notify_kind(12), Change::Changed));
        let p = Path::new(r"C:\Users\rohan\প্রকল্প & notes, ১");
        let got = explorer_select_argument(Some(p));
        let want: Vec<u16> = r#"/select,"C:\Users\rohan\প্রকল্প & notes, ১""#.encode_utf16().collect();
        assert_eq!(got, want);
        assert!(explorer_select_argument(None).is_empty());
    }
}
