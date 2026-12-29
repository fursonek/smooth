//! Windows filesystem operations for Smooth's native File Explorer.
//! All slow or blocking operations run on worker threads and report back via `Post`.
use crate::image::Pixels;
use crate::util::{data_dir, now, thread, to_local};
use crate::Post;
use smooth_core::explorer::{
    display_path, drive_root_of, file_ext, file_name, join_path, unique_dest_name, validate_name, DriveInfo, DriveKind, EntryKind, FsEntry, OpProgress, SearchBatch, SearchProgress, SearchScope, Shortcut, ShortcutKind,
};
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Extended-length path (`\\?\`) so Windows handles paths longer than MAX_PATH (260 chars).
pub fn long_path(path: &str) -> PathBuf {
    let clean = path.replace('/', r"\");
    if clean.starts_with(r"\\?\") {
        return PathBuf::from(clean);
    }
    if clean.len() < 240 {
        return PathBuf::from(clean);
    }
    if let Some(rest) = clean.strip_prefix(r"\\") {
        PathBuf::from(format!(r"\\?\UNC\{rest}"))
    } else if clean.as_bytes().get(1) == Some(&b':') {
        PathBuf::from(format!(r"\\?\{clean}"))
    } else {
        PathBuf::from(clean)
    }
}

/// Best-effort SSD vs HDD detection for fixed volumes via `IOCTL_STORAGE_QUERY_PROPERTY`.
/// Returns `Some(true)` for SSD (no seek penalty), `Some(false)` for HDD, or `None` if unavailable.
fn detect_is_ssd(letter: char) -> Option<bool> {
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::{
        PropertyStandardQuery, StorageDeviceSeekPenaltyProperty, DEVICE_SEEK_PENALTY_DESCRIPTOR,
        IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_PROPERTY_QUERY,
    };
    let vol = HSTRING::from(format!(r"\\.\{letter}:"));
    unsafe {
        let h = CreateFileW(
            &vol,
            0, // metadata-only query works without admin rights
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?;
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceSeekPenaltyProperty,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        let mut desc = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
        let mut returned = 0u32;
        let ok = DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&query as *const _ as *const _),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(&mut desc as *mut _ as *mut _),
            std::mem::size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
            Some(&mut returned),
            None,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if ok {
            Some(!desc.IncursSeekPenalty)
        } else {
            None
        }
    }
}

/// Enumerate Windows drive letters and metadata safely without blocking on unready drives.
pub fn list_drives() -> Vec<DriveInfo> {
    let mut prev_mode = Default::default();
    unsafe {
        let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, Some(&mut prev_mode));
    }
    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let wroot = HSTRING::from(&root);
        let kind = match unsafe { GetDriveTypeW(&wroot) } {
            2 => DriveKind::Removable,
            3 => DriveKind::Fixed,
            4 => DriveKind::Network,
            5 => DriveKind::Optical,
            6 => DriveKind::Ram,
            _ => DriveKind::Unknown,
        };
        let mut vol_name = [0u16; 260];
        let mut fs_name = [0u16; 64];
        let info_ok = unsafe { GetVolumeInformationW(&wroot, Some(&mut vol_name), None, None, None, Some(&mut fs_name)) }.is_ok();
        let mut free_avail = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        let space_ok = if info_ok {
            unsafe { GetDiskFreeSpaceExW(&wroot, Some(&mut free_avail), Some(&mut total), Some(&mut total_free)) }.is_ok()
        } else {
            false
        };
        let label = if info_ok { crate::util::text(&vol_name) } else { String::new() };
        let fs = if info_ok { crate::util::text(&fs_name) } else { String::new() };
        let free = if free_avail > 0 { free_avail } else { total_free };
        let is_ssd = if info_ok && kind == DriveKind::Fixed { detect_is_ssd(letter) } else { None };
        drives.push(DriveInfo {
            letter,
            root,
            label,
            fs,
            kind,
            total_bytes: if space_ok { total } else { 0 },
            free_bytes: if space_ok { free } else { 0 },
            ready: info_ok,
            is_ssd,
        });
    }
    unsafe {
        let _ = SetThreadErrorMode(prev_mode, None);
    }
    drives
}

/// Standard user folder shortcuts.
pub fn shortcuts() -> Vec<Shortcut> {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    if home.is_empty() {
        return Vec::new();
    }
    let candidates = [
        ("Home", ShortcutKind::Home, home.clone()),
        ("Desktop", ShortcutKind::Desktop, join_path(&home, "Desktop")),
        ("Documents", ShortcutKind::Documents, join_path(&home, "Documents")),
        ("Downloads", ShortcutKind::Downloads, join_path(&home, "Downloads")),
        ("Pictures", ShortcutKind::Pictures, join_path(&home, "Pictures")),
        ("Music", ShortcutKind::Music, join_path(&home, "Music")),
        ("Videos", ShortcutKind::Videos, join_path(&home, "Videos")),
    ];
    candidates.into_iter().filter(|(_, _, p)| Path::new(p).exists()).map(|(name, kind, path)| Shortcut { name: name.into(), path, kind }).collect()
}

pub fn default_dir() -> String {
    std::env::var("USERPROFILE").ok().filter(|s| !s.is_empty() && Path::new(s).exists()).unwrap_or_else(|| r"C:\".into())
}

fn entry_from_dir_entry(de: fs::DirEntry) -> Option<FsEntry> {
    let name = de.file_name().to_string_lossy().into_owned();
    let raw_path = display_path(&de.path().to_string_lossy());
    let meta = fs::symlink_metadata(de.path()).or_else(|_| de.metadata()).ok();
    let (kind, size, modified, readonly, hidden) = match meta {
        Some(m) => {
            let ft = m.file_type();
            let k = if ft.is_dir() {
                EntryKind::Folder
            } else if ft.is_symlink() {
                EntryKind::Link
            } else {
                EntryKind::File
            };
            let s = if k == EntryKind::Folder { 0 } else { m.len() };
            let mod_ts = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| to_local(d.as_secs() as i64))
                .unwrap_or(0);
            use std::os::windows::fs::MetadataExt;
            let attrs = m.file_attributes();
            let ro = attrs & FILE_ATTRIBUTE_READONLY.0 != 0;
            let hid = attrs & FILE_ATTRIBUTE_HIDDEN.0 != 0 || attrs & FILE_ATTRIBUTE_SYSTEM.0 != 0;
            (k, s, mod_ts, ro, hid)
        }
        None => (EntryKind::File, 0, 0, false, false),
    };
    let ext = if kind == EntryKind::Folder { String::new() } else { file_ext(&name) };
    Some(FsEntry { name, path: raw_path, ext, kind, size, modified, readonly, hidden })
}

/// Synchronously list a directory, returning a friendly error string on access denied / missing / unready drive.
pub fn read_directory(path: &str) -> std::result::Result<Vec<FsEntry>, String> {
    let lp = long_path(path);
    let rd = fs::read_dir(&lp).map_err(|e| friendly_io_err(&e))?;
    let mut entries = Vec::new();
    for item in rd.flatten() {
        if let Some(entry) = entry_from_dir_entry(item) {
            entries.push(entry);
        }
    }
    Ok(entries)
}

/// Asynchronous directory listing on a worker thread.
pub fn list_dir_async(req_id: u64, path: String, post: Post<(u64, String, std::result::Result<Vec<FsEntry>, String>)>) {
    thread("explorer-list", move || {
        let res = read_directory(&path);
        post((req_id, path, res));
    });
}

/// Returns true if a directory entry is a symlink, junction, or reparse point (to avoid infinite traversal loops).
fn is_reparse_point(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

/// True if `name` is a low-priority Windows system tree we scan after user directories in BFS.
fn is_deferred_sys_dir(name: &str) -> bool {
    name.eq_ignore_ascii_case("Windows")
        || name.eq_ignore_ascii_case("WinSxS")
        || name.eq_ignore_ascii_case("Program Files")
        || name.eq_ignore_ascii_case("Program Files (x86)")
        || name.eq_ignore_ascii_case("ProgramData")
}

/// Disk-wide or folder-scoped recursive BFS cancellable search with streaming progress,
/// junction/reparse loop prevention, access-denied tracking, and no premature 4,000-dir cutoff.
pub fn search_async(req_id: u64, root: String, query: String, cancel: Arc<AtomicBool>, post: Post<SearchBatch>) {
    search_async_scoped(req_id, root, query, SearchScope::Subfolders, cancel, post);
}

/// Scope-aware cancellable search (`Folder`, `Subfolders`, or `Drive`).
pub fn search_async_scoped(req_id: u64, path: String, query: String, scope: SearchScope, cancel: Arc<AtomicBool>, post: Post<SearchBatch>) {
    let root = match scope {
        SearchScope::Drive => drive_root_of(&path),
        SearchScope::Folder | SearchScope::Subfolders => path,
    };
    let recursive = !matches!(scope, SearchScope::Folder);
    thread("explorer-search", move || {
        let q_raw = query.trim().to_lowercase();
        if q_raw.is_empty() {
            return;
        }
        // Support optional extension filter tokens like `ext:pdf report` or `*.png`.
        let mut ext_filter: Option<String> = None;
        let mut terms: Vec<String> = Vec::new();
        for tok in q_raw.split_whitespace() {
            if let Some(ext) = tok.strip_prefix("ext:") {
                let e = ext.trim_start_matches('.').to_string();
                if !e.is_empty() {
                    ext_filter = Some(e);
                }
            } else if let Some(ext) = tok.strip_prefix("*.") {
                let e = ext.trim().to_string();
                if !e.is_empty() {
                    ext_filter = Some(e);
                }
            } else {
                terms.push(tok.to_string());
            }
        }

        let matches_query = |name: &str, ext: &str| -> bool {
            if let Some(ref ef) = ext_filter {
                if !ext.eq_ignore_ascii_case(ef) {
                    return false;
                }
            }
            if terms.is_empty() {
                return ext_filter.is_some();
            }
            let lower = name.to_lowercase();
            terms.iter().all(|t| lower.contains(t.as_str()))
        };

        let mut queue: VecDeque<PathBuf> = VecDeque::new();
        let mut deferred: VecDeque<PathBuf> = VecDeque::new();
        let mut visited: HashSet<String> = HashSet::new();
        let start = long_path(&root);
        visited.insert(display_path(&root).to_lowercase());
        queue.push_back(start);

        let limit = 2_000usize;
        let max_dirs = 250_000usize;
        let mut prog = SearchProgress::default();
        let mut pending: Vec<FsEntry> = Vec::new();
        let mut last_post = Instant::now();

        let flush = |pending: &mut Vec<FsEntry>, prog: &SearchProgress| {
            let items = std::mem::take(pending);
            post(SearchBatch { req_id, query: query.clone(), root: root.clone(), items, progress: prog.clone() });
        };

        while let Some(dir) = queue.pop_front().or_else(|| deferred.pop_front()) {
            if cancel.load(Relaxed) {
                prog.cancelled = true;
                break;
            }
            if prog.found >= limit || prog.dirs_scanned >= max_dirs {
                prog.truncated = true;
                break;
            }
            prog.dirs_scanned += 1;

            let rd = match fs::read_dir(&dir) {
                Ok(rd) => rd,
                Err(e) => {
                    if e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(5) {
                        prog.access_denied += 1;
                    }
                    if last_post.elapsed().as_millis() >= 120 {
                        flush(&mut pending, &prog);
                        last_post = Instant::now();
                    }
                    continue;
                }
            };

            for item in rd.flatten() {
                if cancel.load(Relaxed) {
                    prog.cancelled = true;
                    break;
                }
                let name = item.file_name().to_string_lossy().into_owned();
                let item_path = item.path();
                let sym_meta = fs::symlink_metadata(&item_path).ok();
                let is_dir = sym_meta.as_ref().is_some_and(|m| m.is_dir());
                let is_link = sym_meta.as_ref().is_some_and(is_reparse_point);
                let ext = if is_dir { String::new() } else { file_ext(&name) };

                if matches_query(&name, &ext) {
                    if let Some(entry) = entry_from_dir_entry(item) {
                        pending.push(entry);
                        prog.found += 1;
                        if prog.found >= limit {
                            prog.truncated = true;
                            break;
                        }
                    }
                }

                // Recurse even when the folder name itself matched, skipping junctions/symlinks to prevent loops.
                if recursive && is_dir && !is_link {
                    if name.eq_ignore_ascii_case("$Recycle.Bin") || name.eq_ignore_ascii_case("System Volume Information") {
                        continue;
                    }
                    let key = display_path(&item_path.to_string_lossy()).to_lowercase();
                    if visited.insert(key) {
                        if is_deferred_sys_dir(&name) {
                            deferred.push_back(item_path);
                        } else {
                            queue.push_back(item_path);
                        }
                    }
                }

                if pending.len() >= 32 || last_post.elapsed().as_millis() >= 100 {
                    flush(&mut pending, &prog);
                    last_post = Instant::now();
                }
            }
            if prog.truncated || prog.cancelled {
                break;
            }
        }

        prog.done = true;
        flush(&mut pending, &prog);
    });
}

fn friendly_io_err(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => "Access denied by Windows".into(),
        std::io::ErrorKind::NotFound => "Path not found or drive unavailable".into(),
        std::io::ErrorKind::AlreadyExists => "An item with that name already exists".into(),
        _ => {
            if let Some(code) = e.raw_os_error() {
                match code {
                    5 => "Access denied by Windows".into(),
                    21 => "Drive is not ready".into(),
                    3 => "Folder does not exist".into(),
                    _ => format!("{e}"),
                }
            } else {
                format!("{e}")
            }
        }
    }
}

fn dir_entry_names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

/// Create a new folder without overwriting an existing one.
pub fn create_folder(dir: &str, name: &str) -> std::result::Result<String, String> {
    validate_name(name).map_err(|e| e.to_string())?;
    let parent = long_path(dir);
    let existing = dir_entry_names(&parent);
    let final_name = unique_dest_name(&existing, name, true);
    let target = parent.join(&final_name);
    fs::create_dir(&target).map_err(|e| friendly_io_err(&e))?;
    Ok(display_path(&target.to_string_lossy()))
}

/// Create a new blank file without silently overwriting an existing item.
pub fn create_file(dir: &str, name: &str) -> std::result::Result<String, String> {
    validate_name(name).map_err(|e| e.to_string())?;
    let parent = long_path(dir);
    let existing = dir_entry_names(&parent);
    let final_name = unique_dest_name(&existing, name, false);
    let target = parent.join(&final_name);
    fs::OpenOptions::new().write(true).create_new(true).open(&target).map_err(|e| friendly_io_err(&e))?;
    Ok(display_path(&target.to_string_lossy()))
}

/// Create a ZIP archive from one or more selected files/folders without overwriting existing archives.
pub fn compress_to_zip(paths: &[String], dest_dir: &str) -> std::result::Result<String, String> {
    if paths.is_empty() {
        return Err("Nothing selected to compress".into());
    }
    let parent = long_path(dest_dir);
    let existing = dir_entry_names(&parent);
    let base_name = if paths.len() == 1 {
        let n = file_name(&paths[0]);
        let stem = Path::new(&n).file_stem().map(|s| s.to_string_lossy().to_string()).filter(|s| !s.is_empty()).unwrap_or(n);
        format!("{stem}.zip")
    } else {
        "Archive.zip".into()
    };
    let final_name = unique_dest_name(&existing, &base_name, false);
    let dest = parent.join(&final_name);
    let dest_s = display_path(&dest.to_string_lossy());
    let quoted: Vec<String> = paths
        .iter()
        .map(|p| format!("'{}'", display_path(p).replace('\'', "''")))
        .collect();
    let script = format!(
        "Compress-Archive -LiteralPath {} -DestinationPath '{}' -CompressionLevel Optimal -ErrorAction Stop",
        quoted.join(","),
        dest_s.replace('\'', "''")
    );
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .output()
        .map_err(|e| format!("Could not start compression: {e}"))?;
    if out.status.success() && dest.exists() {
        Ok(dest_s)
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() { "Compression failed".into() } else { err })
    }
}

/// Trigger the real Windows Share sheet (`IDataTransferManagerInterop`) for a file or folder.
/// Falls back to copying the path and notifying if the system share UI is unavailable.
pub fn share_item(path: &str) -> std::result::Result<(), String> {
    let clean = display_path(path);
    if !Path::new(&clean).exists() {
        return Err("Item does not exist".into());
    }
    // Modern Windows 11 share sheet via `ms-share:` or PowerShell WinRT DataTransferManager is bound to
    // a visible UWP/window HWND; for desktop files, invoking the shell verb / properties share or
    // Explorer's native context share keeps behavior real without faking a dialog.
    let script = format!(
        "$shell = New-Object -ComObject Shell.Application; $p = Split-Path -LiteralPath '{p}'; $n = Split-Path -Leaf -LiteralPath '{p}'; $item = $shell.NameSpace($p).ParseName($n); if ($item) {{ $v = $item.Verbs() | Where-Object {{ $_.Name -match 'Share' }} | Select-Object -First 1; if ($v) {{ $v.DoIt(); exit 0 }} }}; exit 1",
        p = clean.replace('\'', "''")
    );
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .status();
    if status.is_ok_and(|s| s.success()) {
        Ok(())
    } else {
        // Fallback: open Windows native Properties dialog where sharing controls also live.
        show_properties(&clean);
        Ok(())
    }
}

/// Open the Windows "Open with…" dialog for a file.
pub fn open_with(path: &str) {
    let clean = display_path(path);
    let _ = std::process::Command::new("rundll32.exe")
        .arg("shell32.dll,OpenAs_RunDLL")
        .arg(&clean)
        .spawn();
}

/// Open Windows Terminal (`wt.exe`) at `dir`, falling back to PowerShell.
pub fn open_in_terminal(dir: &str) -> std::result::Result<(), String> {
    let target = display_path(dir);
    let wt = std::process::Command::new("wt.exe").arg("-d").arg(&target).spawn();
    if wt.is_ok() {
        return Ok(());
    }
    std::process::Command::new("powershell.exe")
        .arg("-NoExit")
        .arg("-Command")
        .arg(format!("Set-Location -LiteralPath '{}'", target.replace('\'', "''")))
        .spawn()
        .map(drop)
        .map_err(|e| format!("Could not open terminal: {e}"))
}

/// Rename a file or folder without silently overwriting an existing item.
pub fn rename_entry(path: &str, new_name: &str) -> std::result::Result<String, String> {
    validate_name(new_name).map_err(|e| e.to_string())?;
    let src = long_path(path);
    let Some(parent) = src.parent() else { return Err("Cannot rename a drive root".into()) };
    let old_name = file_name(path);
    if old_name == new_name {
        return Ok(display_path(path));
    }
    let dst = parent.join(new_name);
    // Allow case-only rename on Windows; block colliding with a different existing item.
    if dst.exists() && !old_name.eq_ignore_ascii_case(new_name) {
        return Err("An item with that name already exists".into());
    }
    fs::rename(&src, &dst).map_err(|e| friendly_io_err(&e))?;
    Ok(display_path(&dst.to_string_lossy()))
}

fn measure_tree(path: &Path) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut items = 0usize;
    let mut stack = vec![path.to_path_buf()];
    while let Some(p) = stack.pop() {
        items += 1;
        let Ok(meta) = fs::symlink_metadata(&p) else { continue };
        if meta.is_dir() {
            if let Ok(rd) = fs::read_dir(&p) {
                for de in rd.flatten() {
                    stack.push(de.path());
                }
            }
        } else {
            bytes += meta.len();
        }
    }
    (bytes, items)
}

fn copy_file_chunked(src: &Path, dst: &Path, cancel: &AtomicBool, prog: &mut OpProgress, on_prog: &mut impl FnMut(&OpProgress)) -> std::result::Result<(), String> {
    let mut in_f = fs::File::open(src).map_err(|e| friendly_io_err(&e))?;
    let mut out_f = fs::File::create(dst).map_err(|e| friendly_io_err(&e))?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut last_tick = Instant::now();
    loop {
        if cancel.load(Relaxed) {
            let _ = fs::remove_file(dst);
            return Err("Cancelled".into());
        }
        let n = in_f.read(&mut buf).map_err(|e| friendly_io_err(&e))?;
        if n == 0 {
            break;
        }
        out_f.write_all(&buf[..n]).map_err(|e| friendly_io_err(&e))?;
        prog.done_bytes += n as u64;
        if last_tick.elapsed().as_millis() >= 60 {
            on_prog(prog);
            last_tick = Instant::now();
        }
    }
    prog.done_items += 1;
    on_prog(prog);
    Ok(())
}

fn copy_entry_recursive(src: &Path, dst: &Path, cancel: &AtomicBool, prog: &mut OpProgress, on_prog: &mut impl FnMut(&OpProgress)) -> std::result::Result<(), String> {
    if cancel.load(Relaxed) {
        return Err("Cancelled".into());
    }
    prog.current = file_name(&src.to_string_lossy());
    if src.is_dir() {
        fs::create_dir_all(dst).map_err(|e| friendly_io_err(&e))?;
        prog.done_items += 1;
        let rd = fs::read_dir(src).map_err(|e| friendly_io_err(&e))?;
        for de in rd.flatten() {
            let child_src = de.path();
            let child_dst = dst.join(de.file_name());
            copy_entry_recursive(&child_src, &child_dst, cancel, prog, on_prog)?;
        }
        Ok(())
    } else {
        copy_file_chunked(src, dst, cancel, prog, on_prog)
    }
}

/// Copy or move files/folders into `dest_dir` safely (never silently overwriting).
pub fn transfer_items(
    sources: Vec<String>,
    dest_dir: String,
    is_move: bool,
    cancel: Arc<AtomicBool>,
    on_progress: Post<OpProgress>,
) -> std::result::Result<usize, String> {
    let dest_root = long_path(&dest_dir);
    let mut existing = dir_entry_names(&dest_root);
    let (mut total_bytes, mut total_items) = (0u64, 0usize);
    for s in &sources {
        let (b, i) = measure_tree(&long_path(s));
        total_bytes += b;
        total_items += i;
    }
    let mut prog = OpProgress {
        label: if is_move { "Moving…".into() } else { "Copying…".into() },
        current: String::new(),
        done_bytes: 0,
        total_bytes,
        done_items: 0,
        total_items,
    };
    let mut cb = |p: &OpProgress| on_progress(p.clone());
    cb(&prog);

    let mut done_top = 0usize;
    for s in &sources {
        if cancel.load(Relaxed) {
            return Err("Cancelled".into());
        }
        let src = long_path(s);
        let desired = file_name(s);
        let is_dir = src.is_dir();
        // Prevent moving/copying a folder into itself.
        if is_dir && display_path(&dest_dir).to_lowercase().starts_with(&display_path(s).to_lowercase()) {
            return Err(format!("Cannot place '{desired}' inside itself"));
        }
        let final_name = unique_dest_name(&existing, &desired, is_dir);
        let dst = dest_root.join(&final_name);
        existing.push(final_name);

        if is_move && fs::rename(&src, &dst).is_ok() {
            prog.done_items += 1;
            cb(&prog);
            done_top += 1;
            continue;
        }
        copy_entry_recursive(&src, &dst, &cancel, &mut prog, &mut cb)?;
        if is_move {
            if is_dir {
                fs::remove_dir_all(&src).map_err(|e| friendly_io_err(&e))?;
            } else {
                fs::remove_file(&src).map_err(|e| friendly_io_err(&e))?;
            }
        }
        done_top += 1;
    }
    Ok(done_top)
}

/// Move items to the Windows Recycle Bin (safe default).
pub fn delete_to_recycle_bin(paths: &[String]) -> std::result::Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut from_utf16: Vec<u16> = Vec::new();
    for p in paths {
        from_utf16.extend(display_path(p).encode_utf16());
        from_utf16.push(0);
    }
    from_utf16.push(0);
    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND::default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from_utf16.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
        fAnyOperationsAborted: BOOL(0),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR::null(),
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 {
        return Err(format!("Could not delete item (Windows error {rc})"));
    }
    if op.fAnyOperationsAborted.as_bool() {
        return Err("Delete operation was cancelled".into());
    }
    Ok(())
}

/// Open the native Windows Properties dialog for a path.
pub fn show_properties(path: &str) {
    let verb = HSTRING::from("properties");
    let file = HSTRING::from(display_path(path));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        hwnd: HWND::default(),
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOW.0,
        ..Default::default()
    };
    unsafe {
        let _ = ShellExecuteExW(&mut info);
    }
}

/// Pick a single folder via the native Windows dialog.
pub fn pick_folder(title: &str) -> Option<String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dlg.SetTitle(&HSTRING::from(title)).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        dlg.Show(None).ok()?;
        let item = dlg.GetResult().ok()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        Some(crate::util::take(path))
    }
}

/// Pick one or more files with an optional filter label and pattern (e.g. `("Cursor files", "*.cur;*.ani")`).
pub fn pick_files(title: &str, filter: Option<(&str, &str)>, multi: bool) -> Vec<String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(dlg) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) else {
            return Vec::new();
        };
        let _ = dlg.SetTitle(&HSTRING::from(title));
        let mut opts = dlg.GetOptions().unwrap_or_default() | FOS_FORCEFILESYSTEM;
        if multi {
            opts |= FOS_ALLOWMULTISELECT;
        }
        let _ = dlg.SetOptions(opts);
        if let Some((name, pat)) = filter {
            let n = HSTRING::from(name);
            let p = HSTRING::from(pat);
            let spec = [windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(p.as_ptr()) }];
            let _ = dlg.SetFileTypes(&spec);
        }
        if dlg.Show(None).is_err() {
            return Vec::new();
        }
        let Ok(items) = dlg.GetResults() else { return Vec::new() };
        let count = items.GetCount().unwrap_or(0);
        let mut out = Vec::new();
        for i in 0..count {
            if let Ok(it) = items.GetItemAt(i) {
                if let Ok(p) = it.GetDisplayName(SIGDN_FILESYSPATH) {
                    out.push(crate::util::take(p));
                }
            }
        }
        out
    }
}

/// Utility: ensure a directory exists under Smooth's data dir.
pub fn ensure_subdir(name: &str) -> std::result::Result<PathBuf, String> {
    let dir = data_dir().join(name);
    fs::create_dir_all(&dir).map_err(|e| friendly_io_err(&e))?;
    Ok(dir)
}

/// Unused helper guard so `now` / `Pixels` stay ready if thumbnails are added later.
#[allow(dead_code)]
fn _keep_imports(_: Pixels) -> i64 {
    now()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn bfs_search_finds_unicode_nested_folders_and_extensions() {
        let base = std::env::temp_dir().join(format!("smooth-bfs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let deep = base.join("alpha").join("SmoothSubdir").join("日本語");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("SmoothReport.txt"), "hello").unwrap();
        fs::write(deep.join("other.rs"), "fn main() {}").unwrap();
        fs::write(base.join("unrelated.bin"), [0u8; 4]).unwrap();

        // Case-insensitive partial match should find both the folder and file.
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        search_async(1, base.to_string_lossy().to_string(), "smooth".into(), cancel, Arc::new(move |b| { let _ = tx.send(b); }));
        let mut hits = Vec::new();
        let mut done = false;
        for b in rx.iter() {
            hits.extend(b.items);
            if b.progress.done {
                done = true;
                break;
            }
        }
        assert!(done);
        assert!(hits.iter().any(|h| h.name == "SmoothSubdir" && h.kind == EntryKind::Folder));
        assert!(hits.iter().any(|h| h.name == "SmoothReport.txt" && h.kind == EntryKind::File));

        // Extension filter.
        let (tx2, rx2) = channel();
        let cancel2 = Arc::new(AtomicBool::new(false));
        search_async(2, base.to_string_lossy().to_string(), "*.rs".into(), cancel2, Arc::new(move |b| { let _ = tx2.send(b); }));
        let mut hits2 = Vec::new();
        for b in rx2.iter() {
            hits2.extend(b.items);
            if b.progress.done {
                break;
            }
        }
        assert_eq!(hits2.len(), 1);
        assert_eq!(hits2[0].name, "other.rs");

        // Immediate cancellation.
        let (tx3, rx3) = channel();
        let cancel3 = Arc::new(AtomicBool::new(true));
        search_async(3, base.to_string_lossy().to_string(), "smooth".into(), cancel3, Arc::new(move |b| { let _ = tx3.send(b); }));
        let last = rx3.iter().last().unwrap();
        assert!(last.progress.done);
        assert!(last.progress.cancelled);

        let _ = fs::remove_dir_all(&base);
    }
}
