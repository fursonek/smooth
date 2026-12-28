//! Which Claude Codes there are on this computer, and how each tells us what it does: by hooks in its own `settings.json`. That file
//! is changed only when somebody presses the button, and the first time a copy is kept next to it.
use crate::wt;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const HOOK: &str = "--clawd-hook";
const LINE: &str = "--claude-statusline";
/// The events, and for how many seconds Claude Code waits at most.
const EVENTS: [(&str, u32); 11] = [
    ("SessionStart", 10),
    ("UserPromptSubmit", 10),
    ("PreToolUse", 10),
    ("PostToolUse", 10),
    ("PostToolUseFailure", 10),
    ("Notification", 10),
    ("Stop", 10),
    ("StopFailure", 10),
    ("Interrupt", 10),
    ("SessionEnd", 10),
    ("PermissionRequest", 1900),
];

/// One folder of settings of Claude Code.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    /// The distribution of WSL, or nothing for Windows.
    pub distro: String,
    /// `CLAUDE_CONFIG_DIR` as that system writes it, or nothing if it is the usual folder.
    pub config: String,
    /// The folder as Windows sees it.
    pub dir: PathBuf,
    /// Its settings. Several folders may share one file.
    pub file: PathBuf,
    /// Right in the home folder.
    pub at_home: bool,
}
impl Place {
    pub fn account(&self) -> String {
        let a = if self.config.is_empty() { String::new() } else { smooth_core::usage::claude_account(&self.config) };
        if a.is_empty() {
            "claude".into()
        } else {
            format!("claude-{a}")
        }
    }
    pub fn system(&self) -> &str {
        if self.distro.is_empty() {
            "Windows"
        } else {
            &self.distro
        }
    }
    /// The folder as somebody would write it who is at home there.
    pub fn folder(&self) -> String {
        let name = self.dir.file_name().map_or(String::new(), |n| n.to_string_lossy().into());
        let p = if self.config.is_empty() { self.dir.to_string_lossy().into_owned() } else { self.config.clone() };
        let above = p.replace('\\', "/").trim_end_matches(&*name).trim_end_matches('/').to_string();
        if above.ends_with("/.config") {
            format!("~/.config/{name}")
        } else if self.at_home {
            format!("~/{name}")
        } else {
            p
        }
    }
}
/// A system in which there is nothing to connect.
#[derive(Clone, Debug, PartialEq)]
pub enum Other {
    /// To look into it would start it.
    Asleep(String),
    Nothing(String),
}

fn said(c: &mut Command) -> Option<Vec<u8>> {
    use std::os::windows::process::CommandExt;
    let o = c.creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0).output().ok()?;
    o.status.success().then_some(o.stdout)
}
/// The distributions that run, and those that do not. To look into those would start them.
fn distros() -> (Vec<String>, Vec<String>) {
    let list = |more: &[&str]| {
        let b = said(Command::new("wsl.exe").args(["--list", "--quiet"]).args(more)).unwrap_or_default();
        let wide: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        String::from_utf16_lossy(&wide).lines().map(|l| l.trim().to_string()).filter(|l| wt::plain(l) && !l.starts_with("docker-desktop")).collect::<Vec<_>>()
    };
    let running = list(&["--running"]);
    let asleep = list(&[]).into_iter().filter(|d| !running.contains(d)).collect();
    (running, asleep)
}
/// Where paths of Linux lead, as Windows sees it.
pub fn real(distro: &str, paths: &[String]) -> Vec<PathBuf> {
    let b = said(Command::new("wsl.exe").args(["-d", distro, "--exec", "readlink", "-f", "--"]).args(paths)).unwrap_or_default();
    String::from_utf8_lossy(&b).lines().filter(|l| l.starts_with('/')).map(|l| wt::path(distro, l)).collect()
}
/// Has Claude Code been in this folder?
fn used(dir: &Path) -> bool {
    dir.is_dir() && ["settings.json", ".credentials.json", ".claude.json", "projects"].iter().any(|f| dir.join(f).exists())
}
/// `.claude` and what is called like it, at home and in `.config`, and the folder that `told` names: the `CLAUDE_CONFIG_DIR` of that system.
fn folders(distro: &str, home: &str, told: &str) -> Vec<Place> {
    let sep = if distro.is_empty() { '\\' } else { '/' };
    let home = home.trim_end_matches(sep);
    let mut all: Vec<(String, bool)> = vec![];
    for (above, at_home) in [(home.to_string(), true), (format!("{home}{sep}.config"), false)] {
        for f in std::fs::read_dir(wt::path(distro, &above)).into_iter().flatten().flatten() {
            let Ok(name) = f.file_name().into_string() else { continue };
            if name.to_lowercase().trim_start_matches('.').starts_with("claude") && (!at_home || name.starts_with('.')) {
                all.push((format!("{above}{sep}{name}"), at_home));
            }
        }
    }
    let told = told.trim().trim_end_matches(sep);
    if !told.is_empty() && !all.iter().any(|a| a.0.eq_ignore_ascii_case(told)) {
        all.push((told.into(), false));
    }
    let usual = format!("{home}{sep}.claude");
    let mut v: Vec<Place> = all
        .into_iter()
        .map(|(p, at_home)| {
            let dir = wt::path(distro, &p);
            Place { distro: distro.into(), config: if p == usual { String::new() } else { p }, file: dir.join("settings.json"), dir, at_home }
        })
        .filter(|p| used(&p.dir))
        .collect();
    v.sort_by(|a, b| a.dir.cmp(&b.dir));
    if !distro.is_empty() && !v.is_empty() {
        // Windows does not follow the links of Linux, so Linux has to say where they lead. Without that nothing is touched.
        let files: Vec<_> = v.iter().map(|p| format!("{}/settings.json", if p.config.is_empty() { &usual } else { &p.config })).collect();
        let real = real(distro, &files);
        if real.len() != v.len() {
            return vec![];
        }
        v.iter_mut().zip(real).for_each(|(p, f)| p.file = f);
    }
    v
}
/// Looks into a distribution, and starts it if it does not run.
fn inside(distro: &str) -> Vec<Place> {
    // The profile of the user may say something too, so there is a mark in front of what we want.
    const ASK: &str = "printf '\\n=home=%s\\n=told=%s\\n' \"$HOME\" \"$CLAUDE_CONFIG_DIR\"";
    let b = said(Command::new("wsl.exe").args(["-d", distro, "--exec", "sh", "-lc", ASK])).unwrap_or_default();
    let b = String::from_utf8_lossy(&b);
    let get = |mark: &str| b.lines().rev().find_map(|l| l.strip_prefix(mark)).unwrap_or_default().to_string();
    let home = get("=home=");
    if home.is_empty() {
        vec![]
    } else {
        folders(distro, &home, &get("=told="))
    }
}
/// All there are on this computer. Of the distributions that do not run only those in `wake` are looked into.
pub fn places(wake: &[String]) -> (Vec<Place>, Vec<Other>) {
    let told = std::env::var("CLAUDE_CONFIG_DIR").unwrap_or_default();
    let mut v = std::env::var("USERPROFILE").map_or(vec![], |h| folders("", &h, &told));
    let mut others = vec![];
    if v.is_empty() {
        others.push(Other::Nothing("Windows".into()));
    }
    let (running, asleep) = distros();
    let (look, asleep): (Vec<_>, Vec<_>) = running.iter().map(|d| (d, true)).chain(asleep.iter().map(|d| (d, false))).partition(|(d, on)| *on || wake.contains(d));
    for (d, _) in look {
        let found = inside(d);
        if found.is_empty() {
            others.push(Other::Nothing(d.clone()));
        }
        v.extend(found);
    }
    others.extend(asleep.into_iter().map(|(d, _)| Other::Asleep(d.clone())));
    (v, others)
}

fn read(p: &Path) -> Result<Map<String, Value>, String> {
    match std::fs::read_to_string(p) {
        Ok(s) if s.trim().is_empty() => Ok(Map::new()),
        Ok(s) => match serde_json::from_str(s.trim_start_matches('\u{feff}')) {
            Ok(Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(format!("{}: {}", "This file cannot be read", p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(e.to_string()),
    }
}
/// In place and not by swapping files: the settings of several accounts may be links to one file.
fn write(p: &Path, m: Map<String, Value>) -> Result<(), String> {
    let copy = p.with_extension("json.before-clawd");
    if p.exists() && !copy.exists() {
        std::fs::copy(p, &copy).map_err(|e| e.to_string())?;
    }
    let s = serde_json::to_string_pretty(&Value::Object(m)).map_err(|e| e.to_string())? + "\n";
    std::fs::write(p, s).map_err(|e| e.to_string())
}
fn command(m: &Value) -> &str {
    m.get("command").and_then(Value::as_str).unwrap_or_default()
}

/// Takes our hooks out, and leaves everybody else's as they are.
fn without(m: &mut Map<String, Value>) {
    let Some(hooks) = m.get_mut("hooks").and_then(Value::as_object_mut) else { return };
    let mut gone = vec![];
    for (event, groups) in hooks.iter_mut() {
        let Some(groups) = groups.as_array_mut() else { continue };
        let before = groups.len();
        groups.retain_mut(|g| {
            let Some(own) = g.get_mut("hooks").and_then(Value::as_array_mut) else { return true };
            let n = own.len();
            own.retain(|h| !command(h).contains(HOOK));
            n == own.len() || !own.is_empty()
        });
        if groups.is_empty() && before > 0 {
            gone.push(event.clone());
        }
    }
    gone.iter().for_each(|e| drop(hooks.shift_remove(e)));
    if hooks.is_empty() {
        m.shift_remove("hooks");
    }
}
/// `run` starts Smooth from the shell of that system.
fn with(m: &mut Map<String, Value>, run: &str) -> Result<(), String> {
    without(m);
    let wrong = || "The hooks in the settings are not what they should be".to_string();
    let hooks = m.entry("hooks").or_insert_with(|| json!({})).as_object_mut().ok_or_else(wrong)?;
    for (event, timeout) in EVENTS {
        let mut g = json!({ "hooks": [{ "type": "command", "command": format!("{run} {HOOK}"), "timeout": timeout }] });
        if event == "Notification" {
            g["matcher"] = json!("permission_prompt|elicitation_dialog");
        }
        hooks.entry(event).or_insert_with(|| json!([])).as_array_mut().ok_or_else(wrong)?.push(g);
    }
    // Who has a status line keeps it.
    if m.get("statusLine").is_none_or(|l| command(l).contains(LINE)) {
        m.insert("statusLine".into(), json!({ "type": "command", "command": format!("{run} {LINE}") }));
    }
    Ok(())
}

/// Is it connected, and does it tell its limits too?
pub fn state(p: &Place) -> (bool, bool) {
    let Ok(m) = read(&p.file) else { return (false, false) };
    let ours = |g: &Value| g.get("hooks").and_then(Value::as_array).is_some_and(|h| h.iter().any(|h| command(h).contains(HOOK)));
    let on = m.get("hooks").and_then(|h| h.get("Stop")).and_then(Value::as_array).is_some_and(|g| g.iter().any(ours));
    (on, m.get("statusLine").is_some_and(|l| command(l).contains(LINE)))
}
pub fn connect(p: &Place) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy();
    let run = if p.distro.is_empty() {
        // Forward slashes work in every shell that Claude Code may use.
        format!("\"{}\"", exe.replace('\\', "/"))
    } else {
        // The backslashes would not survive the shell in between.
        let path = said(Command::new("wsl.exe").args(["-d", &p.distro, "--", "wslpath", "-a", &exe.replace('\\', "/")])).map(|b| String::from_utf8_lossy(&b).trim().to_string());
        let path = path.filter(|p| p.starts_with('/') && !p.contains('\'')).ok_or("This system does not see the drives of Windows")?;
        format!("WSLENV=CLAUDE_CONFIG_DIR:CLAWD_TAB:WSL_DISTRO_NAME:CLAUDE_CODE_ENTRYPOINT '{path}'")
    };
    let mut m = read(&p.file)?;
    with(&mut m, &run)?;
    write(&p.file, m)
}
pub fn disconnect(p: &Place) -> Result<(), String> {
    let mut m = read(&p.file)?;
    without(&mut m);
    // On Windows Smooth has a switch of its own for the status line, and gives an earlier one back.
    if !p.distro.is_empty() && m.get("statusLine").is_some_and(|l| command(l).contains(LINE)) {
        m.shift_remove("statusLine");
    }
    write(&p.file, m)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }
    #[test]
    fn other_hooks_and_the_order_stay() {
        let theirs = map(json!({ "model": "x", "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "ring" }] }], "Setup": [] }, "statusLine": { "command": "mine" }, "z": 1 }));
        let mut m = theirs.clone();
        with(&mut m, "'/c/smooth.exe'").unwrap();
        with(&mut m, "'/d/smooth.exe'").unwrap();
        assert_eq!((m["hooks"]["Stop"].as_array().unwrap().len(), m["hooks"].as_object().unwrap().len()), (2, EVENTS.len() + 1));
        assert_eq!(m["statusLine"]["command"], "mine");
        assert!(!json!(m).to_string().contains("/c/smooth.exe"));
        without(&mut m);
        assert_eq!(json!(m).to_string(), json!(theirs).to_string());
        let mut empty = Map::new();
        with(&mut empty, "s").unwrap();
        assert_eq!(empty["statusLine"]["command"], "s --claude-statusline");
        assert!(with(&mut map(json!({ "hooks": 5 })), "s").is_err());
    }
    #[test]
    fn folders_of_any_name_are_found() {
        let home = std::env::temp_dir().join(format!("clawd-home-{}", std::process::id()));
        for d in [".claude", ".claude-work", ".claude-empty", ".config\\claude", "claude-notes", "elsewhere\\cc"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
            if d != ".claude-empty" {
                std::fs::write(home.join(d).join("settings.json"), "{}").unwrap();
            }
        }
        let h = home.to_string_lossy();
        let mut v: Vec<_> = folders("", &h, &format!("{h}\\elsewhere\\cc")).iter().map(|p| (p.folder(), p.config.is_empty())).collect();
        v.sort();
        let far = format!("{h}\\elsewhere\\cc");
        let mut want = vec![("~/.claude".to_string(), true), ("~/.claude-work".into(), false), ("~/.config/claude".into(), false), (far, false)];
        want.sort();
        assert_eq!(v, want);
        let _ = std::fs::remove_dir_all(home);
    }
    #[test]
    fn a_place_is_connected_and_left_again() {
        let dir = std::env::temp_dir().join(format!("clawd-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = Place { dir: dir.clone(), file: dir.join("settings.json"), ..Default::default() };
        assert_eq!(state(&p), (false, false));
        std::fs::write(dir.join("settings.json"), "{\"model\":\"x\"}").unwrap();
        connect(&p).unwrap();
        assert_eq!(state(&p), (true, true));
        disconnect(&p).unwrap();
        assert!(!state(&p).0);
        std::fs::write(dir.join("settings.json"), "{ // mine").unwrap();
        assert!(connect(&p).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("settings.json")).unwrap(), "{ // mine");
        let _ = std::fs::remove_dir_all(dir);
    }
}
