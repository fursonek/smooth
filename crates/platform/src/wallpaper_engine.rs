//! Integration with Wallpaper Engine: live detection, active preview per monitor,
//! listing Workshop/local projects, switching via `-control openWallpaper`, and watching `config.json`.
use crate::apps::steam_libs;
use crate::util::{process_path, reg_text};
use crate::Post;
use smooth_core::wallpaper_engine as core;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::WaitForSingleObject;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WORKSHOP_APP_ID: &str = "431960";

#[derive(Clone, Debug)]
pub struct Install {
    pub dir: PathBuf,
    pub exe: PathBuf,
}

fn username() -> String {
    std::env::var("USERNAME").unwrap_or_default()
}

/// Returns the running Wallpaper Engine executable and install directory, if running.
pub fn running() -> Option<Install> {
    let mut found: Option<Install> = None;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return None };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                let is_64 = name.eq_ignore_ascii_case("wallpaper64.exe");
                let is_32 = name.eq_ignore_ascii_case("wallpaper32.exe");
                if is_64 || is_32 {
                    if let Some(p) = process_path(entry.th32ProcessID) {
                        let exe = PathBuf::from(p);
                        if let Some(dir) = exe.parent().map(Path::to_path_buf) {
                            found = Some(Install { dir, exe });
                            if is_64 {
                                break;
                            }
                        }
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    found
}

/// Finds Wallpaper Engine whether or not it is currently running.
pub fn find_install() -> Option<Install> {
    if let Some(r) = running() {
        return Some(r);
    }
    let from_dir = |dir: PathBuf| -> Option<Install> {
        for name in ["wallpaper64.exe", "wallpaper32.exe"] {
            let exe = dir.join(name);
            if exe.is_file() {
                return Some(Install { dir, exe });
            }
        }
        None
    };
    if let Some(p) = reg_text(HKEY_CURRENT_USER, r"Software\WallpaperEngine", "installPath") {
        let path = PathBuf::from(&p);
        let dir = if path.is_file() { path.parent().map(Path::to_path_buf) } else { Some(path) };
        if let Some(i) = dir.and_then(from_dir) {
            return Some(i);
        }
    }
    for lib in steam_libs() {
        if let Some(i) = from_dir(lib.join(r"steamapps\common\wallpaper_engine")) {
            return Some(i);
        }
    }
    None
}

/// All active Wallpaper Engine selected wallpaper paths across monitors.
/// Maps files like `scene.pkg` / `video.mp4` inside a project folder to their sibling `project.json`.
pub fn active_projects() -> Vec<String> {
    let Some(inst) = running() else { return vec![] };
    let Ok(cfg) = std::fs::read_to_string(inst.dir.join("config.json")) else { return vec![] };
    let user = username();
    core::all_selected(&cfg, &user, &inst.dir)
        .into_iter()
        .map(|s| {
            let p = core::canonical_project(&s, Path::is_file);
            if core::is_project(&p) {
                core::preferred_path(&p, &cfg, &user, &inst.dir).replace('/', "\\")
            } else {
                p
            }
        })
        .collect()
}

/// Wallpaper Engine's own recently used wallpapers (newest first), canonicalized to `project.json`.
pub fn recent_projects() -> Vec<String> {
    let Some(inst) = find_install() else { return vec![] };
    let Ok(cfg) = std::fs::read_to_string(inst.dir.join("config.json")) else { return vec![] };
    let user = username();
    core::recent_wallpapers(&cfg, &user, &inst.dir)
        .into_iter()
        .map(|s| {
            let p = core::canonical_project(&s, Path::is_file);
            if core::is_project(&p) {
                core::preferred_path(&p, &cfg, &user, &inst.dir).replace('/', "\\")
            } else {
                p
            }
        })
        .filter(|s| Path::new(s).is_file())
        .collect()
}

/// Preview image path for the wallpaper Wallpaper Engine is currently showing on `monitor_id`.
pub fn active(monitor_id: &str) -> Option<String> {
    let inst = running()?;
    let cfg = std::fs::read_to_string(inst.dir.join("config.json")).ok()?;
    let selected = core::selected_wallpaper(&cfg, &username(), monitor_id, &inst.dir)?;
    let canon = core::canonical_project(&selected, Path::is_file);
    let p = Path::new(&canon);
    if core::is_project(&canon) {
        let json = std::fs::read_to_string(p).ok()?;
        core::preview_path(p, &json, Path::is_file)
    } else if core::is_image(&canon) && p.is_file() {
        Some(canon)
    } else {
        // Fallback: check preview.* right beside scene.pkg / video.mp4 / index.html.
        core::preview_path(&Path::new(&selected).parent()?.join("project.json"), "{}", Path::is_file)
    }
}

/// Preview image path for a Wallpaper Engine `project.json`.
pub fn preview_of(project_path: &str) -> Option<String> {
    let p = Path::new(project_path);
    let json = std::fs::read_to_string(p).ok()?;
    core::preview_path(p, &json, Path::is_file)
}

/// Display title for a Wallpaper Engine `project.json`.
pub fn title_of(project_path: &str) -> Option<String> {
    let json = std::fs::read_to_string(project_path).ok()?;
    core::title_from_json(&json)
}

/// Returns `(installed, running)` for Wallpaper Engine.
pub fn status() -> (bool, bool) {
    if running().is_some() {
        (true, true)
    } else {
        (find_install().is_some(), false)
    }
}

/// Sends a `-control <cmd>` message (e.g. `pause`, `play`, `mute`, `unmute`) to the running instance.
pub fn control(cmd: &str) -> bool {
    let Some(inst) = running() else { return false };
    Command::new(inst.exe).args(["-control", cmd]).creation_flags(CREATE_NO_WINDOW).spawn().is_ok()
}

/// Asks Wallpaper Engine to skip to the next wallpaper via `-control nextWallpaper`.
pub fn next_wallpaper(monitor_index: Option<u32>) -> bool {
    let Some(inst) = running() else { return false };
    let mut cmd = Command::new(inst.exe);
    cmd.args(["-control", "nextWallpaper"]).creation_flags(CREATE_NO_WINDOW);
    if let Some(m) = monitor_index {
        cmd.args(["-monitor", &m.to_string()]);
    }
    cmd.spawn().is_ok()
}

/// Opens Wallpaper Engine (starting it if it is not running yet).
pub fn open_ui() -> bool {
    let Some(inst) = find_install() else { return false };
    Command::new(inst.exe).creation_flags(CREATE_NO_WINDOW).spawn().is_ok()
}

fn find_running_pid() -> Option<u32> {
    let mut found = None;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return None };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if name.eq_ignore_ascii_case("wallpaper64.exe") {
                    found = Some(entry.th32ProcessID);
                    break;
                }
                if name.eq_ignore_ascii_case("wallpaper32.exe") {
                    found = Some(entry.th32ProcessID);
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    found
}

fn integrity_level(pid: u32) -> Option<u32> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::*;
    use windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut tok = HANDLE::default();
        let ok = OpenProcessToken(proc, TOKEN_QUERY, &mut tok).is_ok();
        let _ = CloseHandle(proc);
        if !ok {
            return None;
        }
        let mut needed = 0u32;
        let _ = GetTokenInformation(tok, TokenIntegrityLevel, None, 0, &mut needed);
        if needed == 0 {
            let _ = CloseHandle(tok);
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(tok, TokenIntegrityLevel, Some(buf.as_mut_ptr() as _), needed, &mut needed).is_ok();
        let _ = CloseHandle(tok);
        if !ok {
            return None;
        }
        let tml = &*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
        let cnt = *GetSidSubAuthorityCount(tml.Label.Sid);
        if cnt == 0 {
            return None;
        }
        Some(*GetSidSubAuthority(tml.Label.Sid, (cnt - 1) as u32))
    }
}

/// Returns `true` when Wallpaper Engine is running at a higher Windows integrity level
/// (e.g. Administrator via its high-priority service) than Smooth, which causes UIPI to
/// silently drop `-control openWallpaper` IPC messages.
pub fn is_elevated_mismatch() -> bool {
    let Some(we_pid) = find_running_pid() else { return false };
    let (Some(we_il), Some(me_il)) = (integrity_level(we_pid), integrity_level(std::process::id())) else {
        return false;
    };
    we_il > me_il
}

/// Tells Wallpaper Engine to open `path` (always `project.json` for projects, never `scene.pkg`)
/// via its documented `-control openWallpaper -file` IPC command, matching Wallpaper Engine's
/// preferred path casing and forward-slash format from `config.json`.
pub fn set(path: &str, monitor_index: Option<u32>) -> bool {
    let Some(inst) = find_install() else { return false };
    if find_running_pid().is_none() {
        let _ = Command::new(&inst.exe).creation_flags(CREATE_NO_WINDOW).spawn();
        std::thread::sleep(Duration::from_millis(1200));
    }
    let canon = core::canonical_project(path, Path::is_file);
    let proj_path = match std::fs::read_to_string(inst.dir.join("config.json")) {
        Ok(cfg) => core::preferred_path(&canon, &cfg, &username(), &inst.dir),
        Err(_) => canon.replace('\\', "/"),
    };
    let mut cmd = Command::new(inst.exe);
    cmd.args(["-control", "openWallpaper", "-file", &proj_path]).creation_flags(CREATE_NO_WINDOW);
    if let Some(m) = monitor_index {
        cmd.args(["-monitor", &m.to_string()]);
    }
    cmd.spawn().is_ok()
}

/// Installed Wallpaper Engine projects as `(project_json_path, title)`.
pub fn choices(max: usize) -> Vec<(String, String)> {
    let Some(inst) = find_install() else { return vec![] };
    let mut dirs = vec![inst.dir.join(r"projects\myprojects"), inst.dir.join(r"projects\defaultprojects")];
    for lib in steam_libs() {
        dirs.push(lib.join(format!(r"steamapps\workshop\content\{WORKSHOP_APP_ID}")));
    }
    let mut out: Vec<(String, String)> = vec![];
    for root in dirs {
        for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let proj = entry.path().join("project.json");
            if !proj.is_file() {
                continue;
            }
            let Ok(json) = std::fs::read_to_string(&proj) else { continue };
            if !core::is_wallpaper_project(&json) {
                continue;
            }
            if core::preview_path(&proj, &json, Path::is_file).is_none() {
                continue;
            }
            let path = proj.to_string_lossy().into_owned();
            if out.iter().any(|(p, _)| p.eq_ignore_ascii_case(&path)) {
                continue;
            }
            let title = core::title_from_json(&json).unwrap_or_else(|| entry.file_name().to_string_lossy().into_owned());
            out.push((path, title));
        }
    }
    out.sort_by_key(|a| a.1.to_lowercase());
    out.truncate(max);
    out
}

/// Watches Wallpaper Engine's `config.json` and calls `post` when the selected wallpapers change.
/// Sleeps on a kernel handle when idle; exits immediately if Wallpaper Engine is not installed.
pub fn watch(post: Post<()>) {
    crate::util::thread("we-watch", move || {
        let Some(inst) = find_install() else { return };
        let cfg_path = inst.dir.join("config.json");
        let user = username();
        let fingerprint = || std::fs::read_to_string(&cfg_path).ok().and_then(|t| core::selected_fingerprint(&t, &user));
        let mut last = fingerprint();
        let h = unsafe { FindFirstChangeNotificationW(&HSTRING::from(inst.dir.to_string_lossy().as_ref()), false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME) };
        let Ok(h) = h else { return };
        loop {
            let r = unsafe { WaitForSingleObject(h, u32::MAX) };
            if r != WAIT_OBJECT_0 {
                break;
            }
            // Let Wallpaper Engine finish flushing config.json before reading it.
            std::thread::sleep(Duration::from_millis(150));
            let now = fingerprint();
            if now != last {
                last = now;
                post(());
            }
            if unsafe { FindNextChangeNotification(h) }.is_err() {
                break;
            }
        }
        unsafe {
            let _ = FindCloseChangeNotification(h);
        }
    });
}
