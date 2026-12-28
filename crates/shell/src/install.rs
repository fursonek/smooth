//! Everything written outside the data folder: starting with Windows, the installed copy, and
//! the connection to Claude Code. All of it belongs to the current user and can be undone.
use crate::win::{call, Call};
use smooth_core::i18n::tr;
use smooth_core::store::write_atomic;
use smooth_core::APP;
use smooth_platform::{apps, taskbar, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::{w, Error, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Smooth";

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

pub fn autostart() -> bool {
    let off = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, APP).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    !off && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some()
}
pub fn set_autostart(on: bool) -> Done {
    util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
    if on {
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{}\"", exe().display()))
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        Ok(())
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
fn home() -> PathBuf {
    folder("LOCALAPPDATA", r"Programs\Smooth")
}
fn shortcut() -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\Smooth.lnk")
}

/// Ask the running copy to leave, and wait until its file is free.
fn stop(file: &Path) -> Done {
    call(Call::Quit);
    for _ in 0..60 {
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Smooth is still running")))
}

/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
pub fn install() -> Done {
    // Shortcuts are written by a COM object.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let (from, to) = (exe(), home().join("smooth.exe"));
    if from != to {
        stop(&to)?;
        std::fs::create_dir_all(home()).map_err(wrong)?;
        std::fs::copy(&from, &to).map_err(wrong)?;
    }
    let path = to.to_string_lossy();
    apps::write_link(&shortcut(), &path, "", tr("A shell for Windows 11"))?;
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    for (k, v) in [
        ("DisplayName", APP),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", env!("CARGO_PKG_AUTHORS")),
        ("DisplayIcon", &path),
        ("InstallLocation", &home().to_string_lossy()),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    if from != to {
        // From now on Windows starts the installed copy, not the downloaded one.
        if util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some() {
            util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{path}\""))?;
        }
        Command::new(&to).spawn().map_err(wrong)?;
    }
    Ok(())
}

/// After an update: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = home().join("smooth.exe");
    if exe() != to || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
}

/// Undo all of it. Settings and lists are deleted only when the user says so.
pub fn uninstall() -> Done {
    let ask = |text: &str, kind| unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), kind | MB_SETFOREGROUND) };
    if ask(tr("Remove Smooth from this computer?"), MB_YESNO | MB_ICONQUESTION) != IDYES {
        return Ok(());
    }
    let to = home().join("smooth.exe");
    call(Call::Quit);
    std::thread::sleep(Duration::from_millis(1500));
    taskbar::restore();
    // Keep the external backup even if the hook was replaced by another program.
    // A failed restore must not be followed by deleting the user's only saved command.
    // An unrelated, unreadable Claude settings file must not prevent uninstall.
    if earlier_line().try_exists().unwrap_or(true)
        || before_us(&claude_settings()).try_exists().unwrap_or(true)
        || smooth_core::config::Config::load(&crate::app::file("config.toml")).ai.claude_code
        || read_settings().is_ok_and(|m| line_of(&m).is_some_and(our_command))
    {
        claude_undo().map_err(wrong)?;
    }
    set_autostart(false)?;
    let _ = std::fs::remove_file(shortcut());
    crate::update::clean_beside(&to);
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    // A folder chosen by a variable may hold more than our files.
    let ours = std::env::var_os("SMOOTH_HOME").is_none() && util::data_dir().exists();
    if ours && ask(tr("Delete your settings, notes and lists too?"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
        let _ = std::fs::remove_dir_all(util::data_dir());
    } else if ours {
        smooth_core::store::forget(&util::data_dir());
    }
    ask(tr("Smooth has been removed."), MB_OK | MB_ICONINFORMATION);
    if exe() == to {
        // A running program cannot delete itself, so a command does it a moment later:
        // this one file, and its folder if nothing else is in it.
        let line = format!("/C ping -n 4 127.0.0.1 >nul & del /q \"{}\" & rmdir \"{}\"", to.display(), home().display());
        Command::new("cmd.exe").raw_arg(line).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(wrong)?;
    } else {
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::remove_dir(home());
    }
    Ok(())
}

pub fn failed(e: &Error) {
    if std::env::var_os("SMOOTH_TEST").is_some() {
        return eprintln!("{e}");
    }
    unsafe {
        MessageBoxW(None, &HSTRING::from(e.message()), w!("Smooth"), MB_OK | MB_ICONERROR);
    }
}

// Claude Code tells its status line command how much of the limits is used. Being that command
// is the documented way to know, and needs no access to the user's account.

const FLAG: &str = "--claude-statusline";

fn claude_settings() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| folder("USERPROFILE", ".claude")).join("settings.json")
}
/// How the settings of Claude Code were before Smooth first changed them.
fn before_us(settings: &Path) -> PathBuf {
    settings.with_extension("json.before-smooth")
}
/// The status line the user had before, which keeps working.
fn earlier_line() -> PathBuf {
    util::data_dir().join("claude-line.txt")
}
fn read_settings() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let p = claude_settings();
    match std::fs::read_to_string(&p) {
        Ok(t) if t.trim().is_empty() => Ok(Default::default()),
        Ok(t) => match serde_json::from_str(t.trim_start_matches('\u{feff}')) {
            Ok(serde_json::Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(format!("{}: {}", tr("This file cannot be read"), p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn write_settings(m: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    write_atomic(&claude_settings(), (text + "\n").as_bytes()).map_err(|e| e.to_string())
}
fn line_of(m: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    m.get("statusLine")?.get("command")?.as_str()
}
/// Checking for a Code connection is separate from reading desktop app usage.
pub fn claude_ready(ai: &smooth_core::config::Ai) -> bool {
    ai.claude && ai.claude_code && read_settings().is_ok_and(|m| line_of(&m).is_some_and(our_command))
}

fn our_command(line: &str) -> bool {
    let Some(path) = copy(line) else { return false };
    let this = exe();
    let matches = |name: &str| path.to_string_lossy().replace('/', "\\").eq_ignore_ascii_case(&name.replace('/', "\\"));
    matches(&this.to_string_lossy()) || matches(&util::short_path(&this))
}

/// Only a plain executable path followed by the exact switch belongs to this hook.
fn copy(line: &str) -> Option<&Path> {
    let before = line.trim().strip_suffix(FLAG)?.strip_suffix(' ')?.trim();
    let p = before.strip_prefix('"').and_then(|p| p.strip_suffix('"')).unwrap_or(before);
    (Path::new(p).is_absolute() && !p.contains('"') && p.matches(':').count() == 1).then_some(Path::new(p))
}
/// Called only when the user asks for it.
pub fn claude_setup() -> Result<(), String> {
    let mut m = read_settings()?;
    let p = claude_settings();
    if !p.parent().is_some_and(|d| d.is_dir()) {
        return Err(tr("Claude Code was not found on this computer").into());
    }
    match line_of(&m) {
        Some(c) if our_command(c) => {}
        Some(c) if c.contains(FLAG) => return Err(format!("{}: {}", tr("That did not work"), p.display())),
        Some(c) if !c.trim().is_empty() && m["statusLine"].get("type").and_then(|v| v.as_str()) == Some("command") => write_atomic(&earlier_line(), c.as_bytes()).map_err(|e| e.to_string())?,
        Some(_) => return Err(format!("{}: {}", tr("That did not work"), p.display())),
        // An empty marker means there was no earlier hook. A missing file never means that.
        None if !m.contains_key("statusLine") => write_atomic(&earlier_line(), b"").map_err(|e| e.to_string())?,
        None => return Err(format!("{}: {}", tr("That did not work"), p.display())),
    }
    let copy = before_us(&p);
    if p.exists() && !copy.exists() {
        std::fs::copy(&p, &copy).map_err(|e| e.to_string())?;
    }
    // Runs in whatever shell Claude Code uses: forward slashes work in all of them.
    let path = util::short_path(&exe()).replace('\\', "/");
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
    let mut line = m.get("statusLine").and_then(|l| l.as_object()).cloned().unwrap_or_default();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{path} {FLAG}").into());
    m.insert("statusLine".into(), line.into());
    write_settings(m)
}
/// Only undo our own direct status line. Never guess whether a missing backup used to contain a command.
fn restore_line(m: &mut serde_json::Map<String, serde_json::Value>, saved: &Path, backup: &Path) -> Result<bool, String> {
    if !line_of(m).is_some_and(our_command) || m["statusLine"].get("type").and_then(|v| v.as_str()) != Some("command") {
        return Ok(false);
    }
    // Older versions used no marker when there had been no status line.
    // Require an independent, valid settings backup confirming that absence.
    let no_previous = || {
        std::fs::read_to_string(backup)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(raw.trim_start_matches('\u{feff}')).ok())
            .is_some_and(|old| !old.contains_key("statusLine"))
    };
    let earlier = match std::fs::read_to_string(saved) {
        Ok(cmd) => cmd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && no_previous() => String::new(),
        Err(_) => return Err(format!("{}: {}\n{}: {} → statusLine", tr("This file cannot be read"), saved.display(), tr("Edit manually"), backup.with_extension("").display())),
    };
    if !earlier.is_empty() {
        m["statusLine"]["command"] = earlier.into();
    } else if m["statusLine"].as_object().is_some_and(|line| line.len() == 2) {
        m.shift_remove("statusLine");
    } else {
        return Err(format!("{}: {}", tr("That did not work"), saved.display()));
    }
    Ok(true)
}
pub fn claude_undo() -> Result<(), String> {
    let _ = std::fs::remove_file(crate::jobs::claude_file());
    let mut m = read_settings()?;
    if restore_line(&mut m, &earlier_line(), &before_us(&claude_settings()))? {
        write_settings(m)?;
    }
    Ok(())
}

/// Windows would look in its own folder first and find the `bash` of its Linux subsystem there.
fn git_bash() -> Option<PathBuf> {
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let path = std::env::var_os("PATH")?;
    let told = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let found = std::env::split_paths(&path).filter(|d| {
        let d = d.to_string_lossy().to_lowercase();
        !d.starts_with(&windows) && !d.contains("windowsapps")
    });
    told.into_iter().chain(found.map(|d| d.join("bash.exe"))).find(|p| p.is_file())
}

/// Persist only the two usage windows, never the session, transcript path or workspace.
fn status_limits(ai: &smooth_core::config::Ai, json: &str) -> Option<smooth_core::usage::Plan> {
    (ai.claude && ai.claude_code).then(|| smooth_core::usage::claude(json, util::now())).flatten()
}
fn quota_snapshot(plan: &smooth_core::usage::Plan) -> String {
    let mut windows = serde_json::Map::new();
    for w in &plan.windows {
        let key = if w.length < 86400 { "five_hour" } else { "seven_day" };
        windows.insert(key.into(), serde_json::json!({"used_percentage": w.used, "resets_at": w.resets_at}));
    }
    serde_json::json!({"rate_limits": windows}).to_string()
}

/// The user's previous status line still works if Smooth's integration is disabled.
pub fn claude_line() {
    let ai = smooth_core::config::Config::load(&crate::app::file("config.toml")).ai;
    let earlier = std::fs::read_to_string(earlier_line()).ok().filter(|s| !s.is_empty());
    let enabled = ai.claude && ai.claude_code;
    if !enabled && earlier.is_none() {
        return;
    }
    let mut json = String::new();
    let _ = std::io::stdin().read_to_string(&mut json);
    let plan = status_limits(&ai, &json);
    if let Some(p) = &plan {
        let _ = write_atomic(&crate::jobs::claude_file(), quota_snapshot(p).as_bytes());
    }
    if let Some(line) = earlier {
        let bash = (std::env::var_os("MSYSTEM").is_some() || std::env::var_os("SHELL").is_some()).then(git_bash).flatten();
        let args = if bash.is_some() { &["-c"][..] } else { &["-NoProfile", "-Command"][..] };
        let mut c = Command::new(bash.unwrap_or("powershell.exe".into()));
        c.args(args).arg(line).stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Ok(mut p) = c.spawn() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(json.as_bytes());
            }
            let _ = p.wait();
            return;
        }
    }
    if !enabled {
        return;
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let left = if ai.count == smooth_core::config::Count::Left { " left" } else { "" };
    let mut out = v.pointer("/model/display_name").and_then(|m| m.as_str()).unwrap_or("Claude").to_string();
    for w in plan.iter().flat_map(|p| &p.windows) {
        out += &format!(" · {} {:.0}%{left}", if w.length < 86400 { "5h" } else { "7d" }, ai.shown(w.used / 100.0) * 100.0);
    }
    println!("{out}");
}

#[cfg(test)]
mod tests {
    use super::copy;
    use std::path::Path;

    #[test]
    fn only_explicit_code_mode_can_cache_limits_and_nothing_else() {
        let raw = r#"{"session_id":"hidden","transcript_path":"private","rate_limits":{"five_hour":{"used_percentage":8.25,"resets_at":1000,"anything":"private"},"seven_day":{"used_percentage":45,"resets_at":2000}}}"#;
        let mut ai = smooth_core::config::Ai::default();
        assert!(super::status_limits(&ai, raw).is_none());
        ai.claude = true;
        assert!(super::status_limits(&ai, raw).is_none());
        ai.claude_code = true;
        assert!(super::status_limits(&ai, "{}").is_none());
        let snapshot = super::quota_snapshot(&super::status_limits(&ai, raw).unwrap());
        let expected = serde_json::json!({"rate_limits":{"five_hour":{"used_percentage":8.25,"resets_at":1000},"seven_day":{"used_percentage":45.0,"resets_at":2000}}});
        assert_eq!(serde_json::from_str::<serde_json::Value>(&snapshot).unwrap(), expected);
        assert_eq!(super::status_limits(&ai, &snapshot).unwrap().windows.len(), 2);
        ai.claude = false;
        assert!(super::status_limits(&ai, raw).is_none());
    }

    #[test]
    fn undo_requires_our_command_and_an_intact_record_of_the_previous_line() {
        let tmp = std::env::temp_dir().join(format!("smooth-restore-test-{}-{}", std::process::id(), super::util::now()));
        std::fs::create_dir(&tmp).unwrap();
        let marker = tmp.join("saved.txt");
        let backup = tmp.join("settings.json.before-smooth");
        let cmd = format!("\"{}\" {}", super::exe().display(), super::FLAG);
        let document = |line: &str| serde_json::json!({"other":true,"statusLine":{"type":"command","command":line}}).as_object().unwrap().clone();
        let mut m = document(&cmd);
        for file in [&marker, &tmp] {
            assert!(super::restore_line(&mut m, file, &backup).is_err());
            assert_eq!(m, document(&cmd));
        }
        for raw in ["", "broken", r#"{"statusLine":{"command":"previous"}}"#, r#"{"statusLine":null}"#] {
            std::fs::write(&backup, raw).unwrap();
            assert!(super::restore_line(&mut m, &marker, &backup).is_err());
            assert_eq!(m, document(&cmd));
        }
        std::fs::write(&backup, r#"{"other":true}"#).unwrap();
        let mut legacy = document(&cmd);
        assert!(super::restore_line(&mut legacy, &marker, &backup).unwrap());
        assert!(!legacy.contains_key("statusLine"));
        assert_eq!(legacy["other"], true);
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), r#"{"other":true}"#);
        assert!(super::restore_line(&mut m, &tmp, &backup).is_err());
        assert_eq!(m, document(&cmd));
        std::fs::remove_file(&backup).unwrap();
        std::fs::write(&marker, "").unwrap();
        let mut wrapper = document(&format!("{cmd} | more"));
        let before = wrapper.clone();
        assert!(!super::restore_line(&mut wrapper, &marker, &backup).unwrap());
        assert_eq!(wrapper, before);
        m["statusLine"]["padding"] = 3.into();
        let before = m.clone();
        assert!(super::restore_line(&mut m, &marker, &backup).is_err());
        assert_eq!(m, before);
        let mut plain = document(&cmd);
        assert!(super::restore_line(&mut plain, &marker, &backup).unwrap());
        assert!(!plain.contains_key("statusLine"));
        assert_eq!(plain["other"], true);
        std::fs::write(&marker, "previous-command").unwrap();
        assert!(super::restore_line(&mut m, &marker, &backup).unwrap());
        assert_eq!(m["statusLine"]["command"], "previous-command");
        assert_eq!(m["statusLine"]["padding"], 3);
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), "previous-command");
        std::fs::remove_file(&marker).unwrap();
        std::fs::remove_dir(tmp).unwrap();
    }

    #[test]
    fn knows_which_copy_a_status_line_runs() {
        assert_eq!(copy("C:/Apps/smooth.exe --claude-statusline"), Some(Path::new("C:/Apps/smooth.exe")));
        assert_eq!(copy("\"C:/My Apps/smooth.exe\" --claude-statusline"), Some(Path::new("C:/My Apps/smooth.exe")));
        for own in [
            "bash -c 'C:/Apps/smooth.exe --claude-statusline | head -1'",
            "& \"C:/Apps/smooth.exe\" --claude-statusline",
            "C:/wrap.exe C:/Apps/smooth.exe --claude-statusline",
            "~/smooth.exe --claude-statusline",
            "ccusage statusline",
        ] {
            assert_eq!(copy(own), None, "{own}");
        }
    }
}
