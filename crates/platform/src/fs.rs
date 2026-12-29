//! Reading folders, drives and WSL distributions, and carrying out file operations through Windows.
use crate::image::Pixels;
use crate::util::{self, reg_keys, reg_text, to_local};
use crate::Post;
use smooth_core::files::{classify_ext, duplicate_name, is_recycle_payload, is_safe_delete_path, norm_path, parse_recycle_header, unique_name, validate_name, Drive, DriveKind, Entry, FilterKind};
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::UNIX_EPOCH;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_READ};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, CREATE_NO_WINDOW, INFINITE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, FindWindowExW, FindWindowW, PostMessageW, SW_SHOWNORMAL, WM_COMMAND, WM_KEYDOWN};

/// Ensures STA COM is initialised on background worker threads before calling Windows Shell APIs.
struct ComGuard(bool);
impl ComGuard {
    fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() })
    }
}
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

const ATTR_READONLY: u32 = 0x1;
const ATTR_HIDDEN: u32 = 0x2;
const ATTR_SYSTEM: u32 = 0x4;
const ATTR_DIR: u32 = 0x10;

/// Resolve a Windows known folder path via `SHGetKnownFolderPath`.
fn known(id: &windows::core::GUID) -> Option<String> {
    unsafe {
        let p: PWSTR = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), Some(HANDLE::default())).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.filter(|s| !s.is_empty())
    }
}

pub fn desktop_dir() -> Option<String> {
    known(&FOLDERID_Desktop)
}

pub fn public_desktop_dir() -> Option<String> {
    known(&FOLDERID_PublicDesktop)
}

/// Whether `path` (or its immediate parent) lives on the user or public Windows Desktop.
pub fn is_on_desktop(path: &str) -> bool {
    let norm = norm_path(path);
    let parent = Path::new(&norm).parent().map(|p| norm_path(&p.to_string_lossy()));
    [desktop_dir(), public_desktop_dir()].into_iter().flatten().map(|d| norm_path(&d)).any(|d| norm.eq_ignore_ascii_case(&d) || parent.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&d)))
}

/// Resolved target of a right-clicked icon on the Windows Desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DesktopTarget {
    RecycleBin,
    ThisPc,
    Item { path: String, is_dir: bool },
}

/// Resolve a desktop icon's display name (from `IAccessible`). An ambiguous display
/// name is not a verified target: two files with hidden extensions, or public and
/// private desktop items with the same name, must pass through to Windows.
pub fn resolve_desktop_item(name: &str) -> Option<DesktopTarget> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." || trimmed.contains(['\\', '/', ':']) {
        return None;
    }
    let special = if trimmed.eq_ignore_ascii_case("Recycle Bin") {
        Some(DesktopTarget::RecycleBin)
    } else if trimmed.eq_ignore_ascii_case("This PC") || trimmed.eq_ignore_ascii_case("Computer") {
        Some(DesktopTarget::ThisPc)
    } else {
        None
    };
    let mut candidates = Vec::<DesktopTarget>::new();
    // Both desktops contribute to the merged Explorer view. If either cannot
    // be inspected, don't guess whether its result would conflict.
    let dirs = [desktop_dir()?, public_desktop_dir()?];
    for dir in &dirs {
        for entry in std::fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let p = entry.path();
            let Some(file_name) = p.file_name().and_then(|s| s.to_str()) else { continue };
            if !file_name.eq_ignore_ascii_case(trimmed) && !p.file_stem().and_then(|s| s.to_str()).is_some_and(|stem| stem.eq_ignore_ascii_case(trimmed)) {
                continue;
            }
            let is_dir = entry.file_type().ok()?.is_dir();
            let target = DesktopTarget::Item { path: norm_path(&p.to_string_lossy()), is_dir };
            if !candidates.contains(&target) {
                candidates.push(target);
            }
            if candidates.len() > 1 {
                return None;
            }
        }
    }
    match (special, candidates.pop()) {
        (Some(_), Some(_)) => None, // shell namespace name collides with a real file
        (Some(target), None) | (None, Some(target)) => Some(target),
        (None, None) => None,
    }
}

pub fn home_dir() -> String {
    std::env::var("USERPROFILE").unwrap_or_default()
}

/// Standard user folders for the sidebar and Home Quick Access: `(key, display_name, path)`.
pub fn known_folders() -> Vec<(String, String, String)> {
    let list = [
        ("desktop", "Desktop", &FOLDERID_Desktop),
        ("downloads", "Downloads", &FOLDERID_Downloads),
        ("documents", "Documents", &FOLDERID_Documents),
        ("pictures", "Pictures", &FOLDERID_Pictures),
        ("music", "Music", &FOLDERID_Music),
        ("videos", "Videos", &FOLDERID_Videos),
    ];
    list.into_iter().filter_map(|(k, name, id)| Some((k.into(), name.into(), norm_path(&known(id)?)))).collect()
}

/// Logical drives with volume labels and capacity.
pub fn drives() -> Vec<Drive> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = vec![];
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = ((b'A' + i as u8) as char).to_string();
        let root = format!("{letter}:\\");
        let wide: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
        let kind = match unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) } {
            3 => DriveKind::Fixed,
            2 => DriveKind::Removable,
            4 => DriveKind::Remote,
            5 => DriveKind::Other,
            _ => continue,
        };
        let mut label = [0u16; 261];
        let mut total = 0u64;
        let mut free = 0u64;
        unsafe {
            let _ = GetVolumeInformationW(PCWSTR(wide.as_ptr()), Some(&mut label), None, None, None, None);
            let _ = GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), None, Some(&mut total), Some(&mut free));
        }
        let n = label.iter().position(|c| *c == 0).unwrap_or(label.len());
        let name = String::from_utf16_lossy(&label[..n]);
        out.push(Drive { letter, label: name, path: root, used: total.saturating_sub(free), total, kind });
    }
    out
}

/// Installed WSL distributions read from the registry without booting WSL.
pub fn wsl_distros() -> Vec<(String, String)> {
    let root = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let mut out = vec![];
    for sub in reg_keys(HKEY_CURRENT_USER, root) {
        if let Some(name) = reg_text(HKEY_CURRENT_USER, &format!("{root}\\{sub}"), "DistributionName").filter(|s| !s.is_empty()) {
            out.push((name.clone(), format!(r"\\wsl.localhost\{name}")));
        }
    }
    out.sort_by_cached_key(|a| a.0.to_ascii_lowercase());
    out
}

fn entry_from_meta(path: &Path, name: String, meta: &std::fs::Metadata) -> Entry {
    let attrs = meta.file_attributes();
    let dir = attrs & ATTR_DIR != 0 || meta.is_dir();
    let ext = if dir { String::new() } else { path.extension().and_then(|s| s.to_str()).unwrap_or("").to_string() };
    let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| to_local(d.as_secs() as i64)).unwrap_or(0);
    let parent = path.parent().map(|p| norm_path(&p.to_string_lossy())).unwrap_or_default();
    Entry {
        name,
        path: norm_path(&path.to_string_lossy()),
        parent,
        dir,
        size: if dir { 0 } else { meta.file_size() },
        modified,
        ext,
        hidden: attrs & ATTR_HIDDEN != 0,
        system: attrs & ATTR_SYSTEM != 0,
    }
}

/// List a directory's immediate children.
pub fn list_dir(path: &str) -> std::result::Result<Vec<Entry>, String> {
    let dir = Path::new(path);
    let rd = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if let Ok(meta) = item.metadata() {
            out.push(entry_from_meta(&item.path(), name, &meta));
        }
    }
    Ok(out)
}

/// Recent files resolved from Windows' Recent folder shortcuts (plus Desktop files as fallback).
pub fn list_recent(max: usize) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (_name, target) in crate::apps::recent(max * 2) {
        let p = Path::new(&target);
        let key = target.to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if let Ok(meta) = std::fs::metadata(p) {
            let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or(&target).to_string();
            out.push(entry_from_meta(p, fname, &meta));
            if out.len() >= max {
                break;
            }
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.modified));
    out
}

/// Pictures from the user's Pictures, Desktop, and Downloads folders, newest first.
pub fn list_gallery(max: usize) -> Vec<Entry> {
    let mut out = Vec::new();
    let roots = [known(&FOLDERID_Pictures), known(&FOLDERID_Desktop), known(&FOLDERID_Downloads)];
    for root in roots.into_iter().flatten() {
        let mut stack = vec![(PathBuf::from(root), 0u8)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for item in rd.flatten() {
                let Ok(meta) = item.metadata() else { continue };
                let p = item.path();
                if meta.is_dir() {
                    if depth < 2 && (meta.file_attributes() & (ATTR_HIDDEN | ATTR_SYSTEM)) == 0 {
                        stack.push((p, depth + 1));
                    }
                    continue;
                }
                let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
                if classify_ext(ext) == FilterKind::Images {
                    let name = item.file_name().to_string_lossy().into_owned();
                    out.push(entry_from_meta(&p, name, &meta));
                }
            }
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.modified));
    out.truncate(max);
    out
}

fn existing_names(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir).ok().into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

pub fn create_folder(dir: &str, base: &str) -> std::result::Result<String, String> {
    let root = Path::new(dir);
    let name = unique_name(base, "", &existing_names(root));
    let target = root.join(name);
    std::fs::create_dir(&target).map_err(|e| e.to_string())?;
    Ok(norm_path(&target.to_string_lossy()))
}

pub fn create_file(dir: &str, base: &str, ext: &str) -> std::result::Result<String, String> {
    let root = Path::new(dir);
    let name = unique_name(base, ext, &existing_names(root));
    let target = root.join(name);
    std::fs::OpenOptions::new().create_new(true).write(true).open(&target).map_err(|e| e.to_string())?;
    Ok(norm_path(&target.to_string_lossy()))
}

pub fn rename_entry(path: &str, new_name: &str) -> std::result::Result<String, String> {
    if !validate_name(new_name) {
        return Err("Invalid file name".into());
    }
    let from = Path::new(path);
    let Some(parent) = from.parent() else { return Err("Cannot rename root".into()) };
    let to = parent.join(new_name.trim());
    // Never silently clobber an existing file/folder (still allow case-only renames on NTFS).
    if to.exists() && !from.to_string_lossy().eq_ignore_ascii_case(&to.to_string_lossy()) {
        return Err("A file or folder with that name already exists".into());
    }
    std::fs::rename(from, &to).map_err(|e| e.to_string())?;
    Ok(norm_path(&to.to_string_lossy()))
}

fn double_nul(paths: &[String]) -> Vec<u16> {
    let mut out = Vec::new();
    for p in paths {
        out.extend(p.encode_utf16());
        out.push(0);
    }
    out.push(0);
    out
}

/// Move files to the Windows Recycle Bin (or delete permanently when `permanent` is true).
pub fn delete_entries(paths: &[String], permanent: bool) -> std::result::Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    // Preflight the entire selection before issuing even one deletion. A network/removable
    // destination cannot be promised recoverable; require the separate permanent action.
    for path in paths {
        if !is_safe_delete_path(path) || std::fs::symlink_metadata(path).is_err() {
            return Err("Invalid or missing deletion target".into());
        }
        if !permanent {
            if path.split(['\\', '/']).nth(1).is_some_and(|p| p.eq_ignore_ascii_case("$Recycle.Bin")) {
                return Err("Use the Recycle Bin restore or confirmed permanent delete action".into());
            }
            let p = Path::new(path);
            let root = p.ancestors().last().ok_or_else(|| "Invalid deletion target".to_string())?;
            let wide: Vec<u16> = root.to_string_lossy().encode_utf16().chain(Some(0)).collect();
            if unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) } != 3 {
                return Err("This location may not support the Recycle Bin. Use the explicitly confirmed permanent delete instead.".into());
            }
        }
    }
    let _com = ComGuard::new();
    let from = double_nul(paths);
    // Windows must retain its native warning if a local file cannot be recycled (oversize,
    // disabled/full bin, policy, etc). Never use NOCONFIRMATION, SILENT or NOERRORUI here.
    let flags = if permanent { 0 } else { (FOF_ALLOWUNDO | FOF_WANTNUKEWARNING).0 as u16 };
    let mut op = SHFILEOPSTRUCTW { hwnd: HWND::default(), wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), pTo: PCWSTR::null(), fFlags: flags, ..Default::default() };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc == 0 && !op.fAnyOperationsAborted.as_bool() {
        Ok(())
    } else {
        Err(if op.fAnyOperationsAborted.as_bool() { "Deletion cancelled or incomplete".into() } else { format!("Operation failed ({rc})") })
    }
}

/// Copy or move files/folders into `dest_dir` via Windows Shell (`SHFileOperationW`).
pub fn paste_entries(paths: &[String], dest_dir: &str, cut: bool) -> std::result::Result<(), String> {
    let dest_norm = norm_path(dest_dir);
    let filtered: Vec<String> = if cut {
        // Moving an item into the folder it already lives in is a clean no-op like Windows Explorer.
        paths.iter().filter(|p| Path::new(p).parent().map(|d| norm_path(&d.to_string_lossy())).is_none_or(|parent| !parent.eq_ignore_ascii_case(&dest_norm))).cloned().collect()
    } else {
        paths.to_vec()
    };
    if filtered.is_empty() {
        return Ok(());
    }
    let _com = ComGuard::new();
    let from = double_nul(&filtered);
    let to = double_nul(&[dest_norm]);
    let flags = (FOF_ALLOWUNDO | FOF_RENAMEONCOLLISION | FOF_NOCONFIRMATION | FOF_NOCONFIRMMKDIR | FOF_SILENT | FOF_NOERRORUI).0 as u16;
    let mut op = SHFILEOPSTRUCTW { hwnd: HWND::default(), wFunc: if cut { FO_MOVE } else { FO_COPY }, pFrom: PCWSTR(from.as_ptr()), pTo: PCWSTR(to.as_ptr()), fFlags: flags, ..Default::default() };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc == 0 && !op.fAnyOperationsAborted.as_bool() {
        Ok(())
    } else {
        Err(format!("Operation failed ({rc})"))
    }
}

/// Open the native Windows Properties dialog for a file or folder.
pub fn properties(path: &str) {
    let _com = ComGuard::new();
    let verb: Vec<u16> = "properties\0".encode_utf16().collect();
    let file: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        let _ = ShellExecuteExW(&mut info);
    }
}

/// Open Windows Terminal (or Command Prompt as fallback) in `dir`.
pub fn open_terminal(dir: &str) {
    let target = if dir.is_empty() { home_dir() } else { dir.to_string() };
    if Command::new("wt.exe").args(["-d", &target]).creation_flags(CREATE_NO_WINDOW.0).spawn().is_ok() {
        return;
    }
    open_cmd(&target);
}

/// Open Command Prompt (`cmd.exe`) in `dir`.
pub fn open_cmd(dir: &str) {
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    let target = if dir.is_empty() { home_dir() } else { dir.to_string() };
    let mut c = Command::new(util::system("cmd.exe"));
    c.current_dir(&target).creation_flags(CREATE_NEW_CONSOLE);
    let _ = c.spawn();
}

/// Refresh the Windows desktop icons (`FolderView`) and Recycle Bin icon.
pub fn refresh_desktop() {
    let _com = ComGuard::new();
    unsafe {
        if let Some(d) = desktop_dir() {
            let wide: Vec<u16> = d.encode_utf16().chain(Some(0)).collect();
            SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW, Some(wide.as_ptr() as _), None);
        }
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        if let Some(def) = desktop_def_view() {
            // FCIDM_SHVIEW_REFRESH (0x7103) refreshes Explorer's desktop view even when unfocused.
            let _ = PostMessageW(Some(def), WM_COMMAND, windows::Win32::Foundation::WPARAM(0x7103), windows::Win32::Foundation::LPARAM(0));
        }
        if let Some(view) = desktop_list_view() {
            let _ = PostMessageW(Some(view), WM_KEYDOWN, windows::Win32::Foundation::WPARAM(0x74), windows::Win32::Foundation::LPARAM(0));
        }
    }
}

/// Extract a real Windows shell icon for a file, folder, or extension (e.g. `".rs"` with `by_ext = true`) without leaking `IShellItemImageFactory`.
pub fn file_icon(target: &str, by_ext: bool, _px: i32) -> Option<Pixels> {
    let wide: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    let mut info = SHFILEINFOW::default();
    let mut flags = SHGFI_ICON | SHGFI_LARGEICON;
    let attrs = if by_ext {
        flags |= SHGFI_USEFILEATTRIBUTES;
        FILE_ATTRIBUTE_NORMAL
    } else {
        FILE_FLAGS_AND_ATTRIBUTES(0)
    };
    let ok = unsafe { SHGetFileInfoW(PCWSTR(wide.as_ptr()), attrs, Some(&mut info), size_of::<SHFILEINFOW>() as u32, flags) };
    if ok == 0 || info.hIcon.0.is_null() {
        return None;
    }
    let pic = crate::image::from_hicon(info.hIcon);
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    pic
}

/// Open Windows' native "Open with…" chooser dialog for a file.
pub fn open_with(path: &str) {
    let _ = Command::new(util::system("rundll32.exe")).arg("shell32.dll,OpenAs_RunDLL").arg(path).spawn();
}

/// Duplicate a file or folder right beside the original (`name - Copy.ext`).
pub fn duplicate_entry(path: &str) -> std::result::Result<String, String> {
    let _com = ComGuard::new();
    let src = Path::new(path);
    let Some(parent) = src.parent() else { return Err("Cannot duplicate root".into()) };
    let name = src.file_name().and_then(|s| s.to_str()).ok_or_else(|| "Invalid path".to_string())?;
    let dest_name = duplicate_name(name, src.is_dir(), &existing_names(parent));
    let dest = parent.join(dest_name);
    let from = double_nul(&[path.to_string()]);
    let to = double_nul(&[dest.to_string_lossy().into_owned()]);
    let flags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOCONFIRMMKDIR | FOF_SILENT | FOF_NOERRORUI).0 as u16;
    let mut op = SHFILEOPSTRUCTW { hwnd: HWND::default(), wFunc: FO_COPY, pFrom: PCWSTR(from.as_ptr()), pTo: PCWSTR(to.as_ptr()), fFlags: flags, ..Default::default() };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc == 0 && !op.fAnyOperationsAborted.as_bool() {
        Ok(norm_path(&dest.to_string_lossy()))
    } else {
        Err(format!("Duplicate failed ({rc})"))
    }
}

/// Compress selected files/folders into a `.zip` archive in `dest_dir` via inbox Windows `tar.exe`.
pub fn compress_zip(paths: &[String], dest_dir: &str) -> std::result::Result<String, String> {
    if paths.is_empty() {
        return Err("Nothing to compress".into());
    }
    let dir = Path::new(dest_dir);
    let base = if paths.len() == 1 { Path::new(&paths[0]).file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or("Archive") } else { "Archive" };
    let zip_name = unique_name(base, "zip", &existing_names(dir));
    let zip_path = dir.join(&zip_name);
    // Reserve the output atomically and stream ZIP bytes into the exclusively created file.
    let archive_file = std::fs::OpenOptions::new().write(true).create_new(true).open(&zip_path).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(util::system("tar.exe"));
    cmd.current_dir(dir).arg("--format").arg("zip").arg("-cf").arg("-").stdout(archive_file).creation_flags(CREATE_NO_WINDOW.0);
    for p in paths {
        let item = Path::new(p);
        if let (Some(parent), Some(rel)) = (item.parent(), item.file_name()) {
            cmd.arg("-C").arg(parent).arg(Path::new(".").join(rel));
        }
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(norm_path(&zip_path.to_string_lossy()))
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Extract a `.zip` / `.tar` archive into `dest_dir` (or a new subfolder named after the archive).
pub fn extract_archive(archive: &str, dest_dir: &str, into_folder: bool) -> std::result::Result<String, String> {
    let arch = Path::new(archive);
    let target = if into_folder {
        let stem = arch.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or("Extracted");
        let folder = unique_name(stem, "", &existing_names(Path::new(dest_dir)));
        let p = Path::new(dest_dir).join(folder);
        std::fs::create_dir(&p).map_err(|e| e.to_string())?;
        p
    } else {
        PathBuf::from(dest_dir)
    };
    let out = Command::new(util::system("tar.exe")).arg("-k").arg("-xf").arg(archive).arg("-C").arg(&target).creation_flags(CREATE_NO_WINDOW.0).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(norm_path(&target.to_string_lossy()))
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Read up to `max_bytes` of a plain-text file for Quick Look / Details preview (rejects binary files).
pub fn read_text_preview(path: &str, max_bytes: usize) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(max_bytes.min(4096));
    f.by_ref().take(max_bytes as u64).read_to_end(&mut buf).ok()?;
    if buf.contains(&0) {
        return None;
    }
    let s = String::from_utf8_lossy(&buf).replace("\r\n", "\n");
    Some(s.lines().take(22).collect::<Vec<_>>().join("\n"))
}

/// Quick shallow child count `(folders, files)` of a directory for the Details inspector.
pub fn folder_stats(path: &str) -> Option<(usize, usize)> {
    let rd = std::fs::read_dir(path).ok()?;
    let (mut dirs, mut files) = (0usize, 0usize);
    for item in rd.flatten().take(5000) {
        if item.file_type().is_ok_and(|t| t.is_dir()) {
            dirs += 1;
        } else {
            files += 1;
        }
    }
    Some((dirs, files))
}

/// Stat a list of pinned paths into `Entry` records for Home Favourites.
pub fn stat_paths(paths: &[String]) -> Vec<Entry> {
    let mut out = Vec::new();
    for p in paths {
        let path = Path::new(p);
        if let Ok(meta) = std::fs::metadata(path) {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or(p).to_string();
            out.push(entry_from_meta(path, name, &meta));
        }
    }
    out
}

/// Total item count currently in the Windows Recycle Bin across all drives.
pub fn recycle_bin_count() -> u64 {
    let _com = ComGuard::new();
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    let ok = unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.is_ok();
    if ok {
        info.i64NumItems.max(0) as u64
    } else {
        0
    }
}

/// Empty the Windows Recycle Bin with native confirmation and errors.
pub fn empty_recycle_bin() -> std::result::Result<(), String> {
    let _com = ComGuard::new();
    let flags = 0;
    let res = unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), flags) };
    // E_UNEXPECTED is returned by Windows when the Recycle Bin is already empty.
    match res {
        Ok(()) => Ok(()),
        Err(e) if e.code().0 as u32 == 0x8000_FFFF => Ok(()),
        Err(e) => Err(e.message()),
    }
}

/// List items currently in the user's Recycle Bin by reading `$I*` metadata headers across fixed drives.
/// Each `Entry` has `path = "<$R payload path>"`, `parent = "<original parent dir>"`, `name = "<original name>"`.
pub fn list_recycle_bin() -> Vec<Entry> {
    let mut out = Vec::new();
    for d in drives().into_iter().filter(|d| d.kind == DriveKind::Fixed) {
        let bin = PathBuf::from(&d.path).join("$Recycle.Bin");
        let Ok(sids) = std::fs::read_dir(&bin) else { continue };
        for sid in sids.flatten() {
            let Ok(items) = std::fs::read_dir(sid.path()) else { continue };
            for item in items.flatten() {
                let fname = item.file_name().to_string_lossy().into_owned();
                let Some(suffix) = fname.strip_prefix("$I") else { continue };
                let payload = sid.path().join(format!("$R{suffix}"));
                if !payload.exists() {
                    continue;
                }
                if !is_recycle_payload(&payload.to_string_lossy()) {
                    continue;
                }
                let Ok(file) = std::fs::File::open(item.path()) else { continue };
                let mut bytes = Vec::new();
                if file.take(65537).read_to_end(&mut bytes).is_err() || bytes.len() > 65536 {
                    continue;
                }
                let Some((size, deleted_utc, orig_path)) = parse_recycle_header(&bytes) else { continue };
                let op = Path::new(&orig_path);
                let name = op.file_name().and_then(|s| s.to_str()).unwrap_or(&orig_path).to_string();
                let parent = op.parent().map(|p| norm_path(&p.to_string_lossy())).unwrap_or_default();
                let dir = payload.is_dir();
                let ext = if dir { String::new() } else { op.extension().and_then(|s| s.to_str()).unwrap_or("").to_string() };
                out.push(Entry { name, path: norm_path(&payload.to_string_lossy()), parent, dir, size, modified: to_local(deleted_utc), ext, hidden: false, system: false });
            }
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.modified));
    out
}

/// Check the physical Recycle Bin path and its metadata before operating on it.
fn checked_recycle_item(payload_path: &str) -> std::result::Result<(PathBuf, PathBuf, String), String> {
    if !is_recycle_payload(payload_path) {
        return Err("Invalid Recycle Bin item".into());
    }
    let payload = PathBuf::from(payload_path);
    let fname = payload.file_name().and_then(|s| s.to_str()).ok_or("Invalid Recycle Bin name")?;
    let suffix = fname.strip_prefix("$R").ok_or("Invalid Recycle Bin payload")?;
    let info = payload.with_file_name(format!("$I{suffix}"));
    // A directory junction or link must never turn an apparently safe path into an unrelated target.
    for p in payload.ancestors().chain(std::iter::once(info.as_path())) {
        let meta = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("Recycle Bin path contains a reparse point".into());
        }
    }
    let mut file = std::fs::File::open(&info).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.by_ref().take(65537).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > 65536 {
        return Err("Invalid Recycle Bin metadata".into());
    }
    let (_, _, original) = parse_recycle_header(&bytes).ok_or("Invalid Recycle Bin metadata")?;
    // Only a local drive item from the same volume is a valid original path.
    if original.as_bytes().get(1) != Some(&b':')
        || !original[..2].eq_ignore_ascii_case(&payload_path[..2])
        || original.split(['\\', '/']).nth(1).is_some_and(|p| p.eq_ignore_ascii_case("$Recycle.Bin"))
    {
        return Err("Invalid original Recycle Bin location".into());
    }
    Ok((payload, info, original))
}

/// Restore a single item only to its original metadata destination, without clobbering existing files.
pub fn restore_recycle_item(payload_path: &str, orig_dir: &str, orig_name: &str) -> std::result::Result<String, String> {
    let (payload, info_file, original) = checked_recycle_item(payload_path)?;
    if !validate_name(orig_name)
        || !is_safe_delete_path(&Path::new(orig_dir).join(orig_name).to_string_lossy())
        || !norm_path(&Path::new(orig_dir).join(orig_name).to_string_lossy()).eq_ignore_ascii_case(&original)
    {
        return Err("Recycle Bin metadata no longer matches the selected item".into());
    }
    let dest_dir = Path::new(&original).parent().ok_or("Invalid original folder")?;
    // Refuse missing folders or reparse points instead of creating an unchecked destination tree.
    for ancestor in dest_dir.ancestors() {
        let meta = std::fs::symlink_metadata(ancestor).map_err(|_| "Original folder is unavailable")?;
        if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
            return Err("Original folder is unavailable or contains a reparse point".into());
        }
    }
    let mut dest = PathBuf::from(&original);
    if std::fs::symlink_metadata(&dest).is_ok() {
        let alt = duplicate_name(orig_name, payload.is_dir(), &existing_names(dest_dir));
        dest = dest_dir.join(alt);
    }
    // MoveFileW never replaces an existing target, including a concurrent collision.
    let from: Vec<u16> = payload.to_string_lossy().encode_utf16().chain(Some(0)).collect();
    let to: Vec<u16> = dest.to_string_lossy().encode_utf16().chain(Some(0)).collect();
    unsafe { MoveFileW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr())) }.map_err(|e| e.message())?;
    if let Err(e) = std::fs::remove_file(info_file) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(format!("Item restored, but metadata cleanup failed: {e}"));
        }
    }
    Ok(norm_path(&dest.to_string_lossy()))
}

/// Permanently remove only a validated Recycle Bin item and its metadata.
pub fn purge_recycle_item(payload_path: &str) -> std::result::Result<(), String> {
    let (payload, info, _) = checked_recycle_item(payload_path)?;
    delete_entries(&[payload_path.to_string()], true)?;
    if std::fs::symlink_metadata(&payload).is_ok() {
        return Err("Recycle Bin item was not deleted".into());
    }
    match std::fs::remove_file(info) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Item deleted, but metadata cleanup failed: {e}")),
    }
}

/// Reference-counted Win32 event handle so `DirWatch::drop` and its worker thread never race on `CloseHandle`.
struct EventHandle(isize);
impl Drop for EventHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(HANDLE(self.0 as _));
        }
    }
}

/// Cancellable live directory watcher so an open folder refreshes automatically when files change.
pub struct DirWatch {
    stop: Arc<AtomicBool>,
    event: Arc<EventHandle>,
}

impl DirWatch {
    pub fn start(dir: &str, post: Post<()>) -> Option<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()).ok()? };
        let event = Arc::new(EventHandle(event.0 as isize));
        let event_bg = event.clone();
        let stop_bg = stop.clone();
        let dir_wide: Vec<u16> = dir.encode_utf16().chain(Some(0)).collect();
        util::thread("dir-watch", move || unsafe {
            let flags = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
            let Ok(h) = FindFirstChangeNotificationW(PCWSTR(dir_wide.as_ptr()), false, flags) else {
                return;
            };
            let handles = [h, HANDLE(event_bg.0 as _)];
            while !stop_bg.load(Relaxed) {
                let r = WaitForMultipleObjects(&handles, false, INFINITE);
                if r != WAIT_OBJECT_0 || stop_bg.load(Relaxed) {
                    break;
                }
                let more = FindNextChangeNotification(h).is_ok();
                std::thread::sleep(std::time::Duration::from_millis(120));
                if !stop_bg.load(Relaxed) {
                    post(());
                }
                if !more {
                    break;
                }
            }
            let _ = FindCloseChangeNotification(h);
        });
        Some(Self { stop, event })
    }
}

impl Drop for DirWatch {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        unsafe {
            let _ = SetEvent(HANDLE(self.event.0 as _));
        }
    }
}

/// Rich metadata for Smooth's native glass Properties dialog.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileProps {
    pub path: String,
    pub name: String,
    pub parent: String,
    pub dir: bool,
    pub is_drive: bool,
    pub ext: String,
    pub size: u64,
    pub created: i64,
    pub modified: i64,
    pub accessed: i64,
    pub readonly: bool,
    pub hidden: bool,
    pub system: bool,
    pub fs_name: Option<String>,
    pub drive_label: String,
    pub drive_used: u64,
    pub drive_total: u64,
    pub folder_bytes: Option<u64>,
    pub folder_dirs: usize,
    pub folder_files: usize,
    pub calculating: bool,
}

fn time_secs(t: std::io::Result<std::time::SystemTime>) -> i64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| to_local(d.as_secs() as i64)).unwrap_or(0)
}

/// Inspect a file, folder, or drive root for the glass Properties sheet.
pub fn inspect_props(path: &str) -> std::result::Result<FileProps, String> {
    let norm = norm_path(path);
    let p = Path::new(&norm);
    let b = norm.as_bytes();
    let is_drive = b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    let meta = std::fs::metadata(p).map_err(|e| e.to_string())?;
    let attrs = meta.file_attributes();
    let dir = is_drive || attrs & ATTR_DIR != 0 || meta.is_dir();
    let name = if is_drive { norm.clone() } else { p.file_name().and_then(|s| s.to_str()).unwrap_or(&norm).to_string() };
    let parent = if is_drive { String::new() } else { p.parent().map(|x| norm_path(&x.to_string_lossy())).unwrap_or_default() };
    let ext = if dir { String::new() } else { p.extension().and_then(|s| s.to_str()).unwrap_or("").to_string() };
    let mut fs_name = None;
    let mut drive_label = String::new();
    let mut drive_used = 0u64;
    let mut drive_total = 0u64;
    if is_drive {
        let wide: Vec<u16> = norm.encode_utf16().chain(Some(0)).collect();
        let mut label = [0u16; 261];
        let mut fsbuf = [0u16; 64];
        let mut total = 0u64;
        let mut free = 0u64;
        unsafe {
            let _ = GetVolumeInformationW(PCWSTR(wide.as_ptr()), Some(&mut label), None, None, None, Some(&mut fsbuf));
            let _ = GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), None, Some(&mut total), Some(&mut free));
        }
        let ln = label.iter().position(|c| *c == 0).unwrap_or(label.len());
        let fn_len = fsbuf.iter().position(|c| *c == 0).unwrap_or(fsbuf.len());
        drive_label = String::from_utf16_lossy(&label[..ln]);
        let fs_s = String::from_utf16_lossy(&fsbuf[..fn_len]);
        if !fs_s.is_empty() {
            fs_name = Some(fs_s);
        }
        drive_total = total;
        drive_used = total.saturating_sub(free);
    }
    Ok(FileProps {
        path: norm,
        name,
        parent,
        dir,
        is_drive,
        ext,
        size: if dir { 0 } else { meta.file_size() },
        created: time_secs(meta.created()),
        modified: time_secs(meta.modified()),
        accessed: time_secs(meta.accessed()),
        readonly: attrs & ATTR_READONLY != 0,
        hidden: attrs & ATTR_HIDDEN != 0,
        system: attrs & ATTR_SYSTEM != 0,
        fs_name,
        drive_label,
        drive_used,
        drive_total,
        folder_bytes: None,
        folder_dirs: 0,
        folder_files: 0,
        calculating: dir && !is_drive,
    })
}

/// Recursively measure a folder's total size, subfolder count, and file count (cancellable).
pub fn measure_folder(path: &str, cancel: &AtomicBool) -> (u64, usize, usize) {
    let mut bytes = 0u64;
    let mut dirs = 0usize;
    let mut files = 0usize;
    let mut stack = vec![PathBuf::from(path)];
    while let Some(dir) = stack.pop() {
        if cancel.load(Relaxed) || dirs + files > 250_000 {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for item in rd.flatten() {
            if cancel.load(Relaxed) {
                break;
            }
            let Ok(meta) = item.metadata() else { continue };
            // Skip reparse points / symlinks to avoid cycles.
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                continue;
            }
            if meta.is_dir() {
                dirs += 1;
                stack.push(item.path());
            } else {
                files += 1;
                bytes = bytes.saturating_add(meta.file_size());
            }
        }
    }
    (bytes, dirs, files)
}

/// Update Windows Read-only and Hidden file attributes.
pub fn set_attributes(path: &str, readonly: bool, hidden: bool) -> std::result::Result<(), String> {
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut attrs = GetFileAttributesW(PCWSTR(wide.as_ptr()));
        if attrs == INVALID_FILE_ATTRIBUTES {
            return Err("Could not read file attributes".into());
        }
        if readonly {
            attrs |= ATTR_READONLY;
        } else {
            attrs &= !ATTR_READONLY;
        }
        if hidden {
            attrs |= ATTR_HIDDEN;
        } else {
            attrs &= !ATTR_HIDDEN;
        }
        SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attrs)).map_err(|e| e.to_string())
    }
}

/// A candidate application for Smooth's glass "Open with" dialog.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenWithApp {
    pub name: String,
    pub exe: String,
}

fn reg_value_names(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &windows::core::HSTRING::from(path), Some(0), KEY_READ, &mut k).is_err() {
            return out;
        }
        let mut idx = 0u32;
        let mut buf = [0u16; 260];
        loop {
            let mut len = buf.len() as u32;
            if RegEnumValueW(k, idx, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
            idx += 1;
        }
        let _ = RegCloseKey(k);
    }
    out
}

fn expand_env(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(j) = after.find('%') {
            let var = &after[..j];
            if !var.is_empty() {
                if let Ok(v) = std::env::var(var) {
                    out.push_str(&v);
                } else {
                    out.push('%');
                    out.push_str(var);
                    out.push('%');
                }
            }
            rest = &after[j + 1..];
        } else {
            out.push_str(&rest[i..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn extract_exe_from_command(cmd: &str) -> Option<String> {
    let s = cmd.trim();
    let raw = if let Some(rest) = s.strip_prefix('"') { rest.split('"').next()? } else { s.split_whitespace().next()? };
    let expanded = expand_env(raw);
    let p = Path::new(&expanded);
    if p.is_file() {
        return Some(norm_path(&expanded));
    }
    // Check PATH / System32 for bare exe names like `notepad.exe`.
    if !expanded.contains('\\') {
        let sys = PathBuf::from(util::system(&expanded));
        if sys.is_file() {
            return Some(norm_path(&sys.to_string_lossy()));
        }
    }
    None
}

fn resolve_progid_exe(progid: &str) -> Option<OpenWithApp> {
    let cmd = reg_text(HKEY_CLASSES_ROOT, &format!(r"{progid}\shell\open\command"), "")?;
    let exe = extract_exe_from_command(&cmd)?;
    let friendly = reg_text(HKEY_CLASSES_ROOT, &format!(r"{progid}\Application"), "ApplicationName")
        .filter(|s| !s.is_empty() && !s.starts_with('@'))
        .or_else(|| Path::new(&exe).file_stem().and_then(|s| s.to_str()).map(String::from))?;
    Some(OpenWithApp { name: friendly, exe })
}

/// Discover registered Windows applications for opening `path`'s extension.
pub fn open_with_apps(path: &str) -> Vec<OpenWithApp> {
    let ext = Path::new(path).extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut out: Vec<OpenWithApp> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push = |app: OpenWithApp| {
        let key = app.exe.to_ascii_lowercase();
        if !key.ends_with("rundll32.exe") && !key.ends_with("explorer.exe") && seen.insert(key) {
            out.push(app);
        }
    };
    if !ext.is_empty() {
        let dot = format!(".{ext}");
        // 1. UserChoice & default ProgID.
        if let Some(pid) = reg_text(HKEY_CURRENT_USER, &format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{dot}\UserChoice"), "ProgId") {
            if let Some(app) = resolve_progid_exe(&pid) {
                push(app);
            }
        }
        if let Some(pid) = reg_text(HKEY_CLASSES_ROOT, &dot, "") {
            if let Some(app) = resolve_progid_exe(&pid) {
                push(app);
            }
        }
        // 2. OpenWithProgids (HKCU + HKCR).
        for (root, sub) in [(HKEY_CURRENT_USER, format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{dot}\OpenWithProgids")), (HKEY_CLASSES_ROOT, format!(r"{dot}\OpenWithProgids"))]
        {
            for pid in reg_value_names(root, &sub) {
                if let Some(app) = resolve_progid_exe(&pid) {
                    push(app);
                }
            }
        }
        // 3. OpenWithList executables.
        let list_path = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{dot}\OpenWithList");
        for val in reg_value_names(HKEY_CURRENT_USER, &list_path) {
            if val.eq_ignore_ascii_case("MRUList") {
                continue;
            }
            if let Some(exe_name) = reg_text(HKEY_CURRENT_USER, &list_path, &val) {
                if let Some(app) = resolve_progid_exe(&format!(r"Applications\{exe_name}")) {
                    push(app);
                }
            }
        }
    }
    // Always include Notepad as a universal fallback if present.
    let notepad = util::system("notepad.exe");
    if Path::new(&notepad).is_file() {
        push(OpenWithApp { name: "Notepad".into(), exe: norm_path(&notepad) });
    }
    out
}

/// Launch a file with a chosen executable.
pub fn launch_with(exe: &str, file: &str) -> bool {
    Command::new(exe).arg(file).spawn().is_ok()
}

unsafe fn desktop_def_view() -> Option<HWND> {
    let def = windows::core::w!("SHELLDLL_DefView");
    if let Ok(progman) = FindWindowW(windows::core::w!("Progman"), None) {
        if let Ok(v) = FindWindowExW(Some(progman), None, def, None) {
            return Some(v);
        }
    }
    let mut worker = HWND::default();
    while let Ok(w) = FindWindowExW(None, Some(worker), windows::core::w!("WorkerW"), None) {
        if let Ok(v) = FindWindowExW(Some(w), None, def, None) {
            return Some(v);
        }
        worker = w;
    }
    None
}

unsafe fn desktop_list_view() -> Option<HWND> {
    let def = desktop_def_view()?;
    FindWindowExW(Some(def), None, windows::core::w!("SysListView32"), None).ok()
}
