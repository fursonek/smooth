//! What Claude Code runs at every turn. It writes down what a session does, and lets the island answer when Claude asks for a
//! permission. The question stands in the terminal at the same time; whoever answers first is heard.
use crate::clawd::{today, Settings, ASKS, SESSIONS};
use crate::{connect, now, wt};
use serde_json::{json, Value};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

fn state_of(event: &str) -> Option<&'static str> {
    Some(match event {
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "PostToolUseFailure" => "working",
        "Notification" | "PermissionRequest" => "waiting",
        "SessionStart" | "Stop" | "Interrupt" => "idle",
        "StopFailure" => "failed",
        "SessionEnd" => "closed",
        _ => return None,
    })
}
fn str<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}
fn int(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(Value::as_i64).unwrap_or(0)
}
fn read(p: &Path) -> Value {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn write(p: &Path, v: &Value) {
    let _ = p.parent().map(std::fs::create_dir_all);
    let new = p.with_extension(format!("{}.new", std::process::id()));
    if std::fs::write(&new, v.to_string()).and_then(|_| std::fs::rename(&new, p)).is_err() {
        let _ = std::fs::remove_file(new);
    }
}

/// What it does with a tool, in words, and which of Clawd's pictures goes with that.
fn doing(tool: &str, input: &Value) -> (String, &'static str) {
    let path = [str(input, "file_path"), str(input, "notebook_path")].concat();
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    match tool {
        "Bash" | "PowerShell" | "Monitor" => (Some(str(input, "description")).filter(|d| !d.is_empty()).unwrap_or("runs a command").into(), "run"),
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => (format!("{} {name}", "edits"), "type"),
        "Read" => (format!("{} {name}", "reads"), "read"),
        "Grep" | "Glob" => ("searches the code".into(), "read"),
        "WebSearch" => ("searches the web".into(), "web"),
        "WebFetch" => ("reads a page".into(), "web"),
        "Task" | "Agent" => ("waits for a helper".into(), "help"),
        _ => match tool.strip_prefix("mcp__") {
            Some(m) => (format!("{} {}", "asks", m.split("__").next().unwrap_or_default().replace('_', " ")), "web"),
            None => (String::new(), "run"),
        },
    }
}

/// Where a session runs, as it says itself.
struct Home {
    distro: String,
    /// `CLAUDE_CONFIG_DIR`, or nothing.
    config: String,
}
impl Home {
    fn here() -> Home {
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        Home { distro: var("WSL_DISTRO_NAME"), config: var("CLAUDE_CONFIG_DIR") }
    }
    fn path(&self, p: &str) -> PathBuf {
        wt::path(&self.distro, p)
    }
    fn account(&self) -> String {
        let own = std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".claude"));
        let name = if self.config.is_empty() || own.is_some_and(|o| o == Path::new(&self.config)) { String::new() } else { smooth_core::usage::claude_account(&self.config) };
        if name.is_empty() {
            "claude".into()
        } else {
            format!("claude-{name}")
        }
    }
    /// The transcript, where Windows can read it. It does not follow the links of Linux, and asking Linux takes a while, so that is done once.
    fn transcript(&self, p: &str, old: &str) -> PathBuf {
        let (direct, old) = (self.path(p), PathBuf::from(old));
        if self.distro.is_empty() || !p.starts_with('/') || direct.exists() {
            return direct;
        }
        if old.file_name().is_some() && old.file_name() == direct.file_name() {
            return old;
        }
        connect::real(&self.distro, &[p.to_string()]).pop().unwrap_or(direct)
    }
    /// Claude Code keeps a file for each session that is open, by its process: `sessions/<pid>.json`.
    fn about(&self, v: &Value, old: &Value) -> (i64, String) {
        // Without the variable it is the folder in which the transcript is.
        let transcript = str(v, "transcript_path").replace('\\', "/");
        let folder = if self.config.is_empty() { transcript.split_once("/projects/").map_or("", |p| p.0) } else { &self.config };
        if folder.is_empty() {
            return (0, String::new());
        }
        let (dir, id) = (self.path(folder).join("sessions"), str(v, "session_id"));
        let look = |p: &Path| Some(read(p)).filter(|d| str(d, "sessionId") == id).map(|d| (int(&d, "pid"), str(&d, "name").to_string()));
        let known = look(&dir.join(format!("{}.json", int(old, "pid"))));
        let all = || std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json"));
        known.or_else(|| all().find_map(|p| look(&p))).unwrap_or_default()
    }
}

/// How much of the context is used, by the last answer in the transcript.
fn context(v: &Value, transcript: &Path) -> Option<i64> {
    let size = v.pointer("/context_window/context_window_size")?.as_f64().filter(|s| *s > 0.0)?;
    // A helper has a context of its own.
    if v.get("agent_id").is_some() {
        return None;
    }
    let mut f = std::fs::File::open(transcript).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(300 << 10))).ok()?;
    let mut b = vec![];
    f.read_to_end(&mut b).ok()?;
    let used = |l: &str| {
        let d: Value = l.contains("\"usage\"").then(|| serde_json::from_str(l).ok())??;
        let own = str(&d, "type") == "assistant" && d.get("isSidechain") != Some(&Value::Bool(true));
        let u = d.pointer("/message/usage").filter(|_| own)?;
        Some(["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"].iter().map(|k| int(u, k)).sum::<i64>())
    };
    String::from_utf8_lossy(&b).lines().rev().find_map(used).map(|n| (n as f64 * 100.0 / size).round() as i64)
}

fn repo(home: &Home, cwd: &str) -> String {
    if cwd.is_empty() {
        return String::new();
    }
    home.path(cwd).ancestors().find(|d| d.join(".git").exists()).map_or(String::new(), |d| d.to_string_lossy().into())
}

/// A terminal that is closed does not always say so.
fn tidy(dir: &Path, own: &str, home: &Home) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
        if f.extension().is_none_or(|e| e != "json") || f.file_stem().is_some_and(|s| s == own) {
            continue;
        }
        let mut d = read(&f);
        // Another distribution may be asleep, and looking would wake it.
        if d.is_object() && str(&d, "state") != "closed" && str(&d, "distro") == home.distro && !wt::alive(&home.distro, int(&d, "pid") as u32) {
            d["since"] = d["seen"].clone();
            d["state"] = json!("closed");
            write(&f, &d);
        }
    }
}

fn note(v: &Value, event: &str, home: &Home, file: &Path) -> Option<()> {
    let state = state_of(event)?;
    let old = read(file);
    let (now, was) = (now(), str(&old, "state"));
    let (act, kind) = if event == "PreToolUse" {
        let d = doing(str(v, "tool_name"), v.get("tool_input").unwrap_or(&Value::Null));
        (d.0.chars().take(80).collect(), d.1.to_string())
    } else if event == "UserPromptSubmit" {
        Default::default()
    } else {
        (str(&old, "doing").to_string(), str(&old, "kind").to_string())
    };
    let fresh = was == "working" && now - int(&old, "seen") < 20;
    if fresh && (event == "PostToolUse" || event == "PreToolUse" && act == str(&old, "doing")) || event == "SessionEnd" && !old.is_object() {
        return None;
    }
    let since = if was.is_empty() { now } else { int(&old, "since") };
    let mut began = if event == "UserPromptSubmit" || was.is_empty() { now } else { int(&old, "began") };
    if state == "working" && was == "waiting" && event != "UserPromptSubmit" {
        // It did not work while it waited for an answer.
        began += (now - since).max(0);
    }
    let today = today();
    let same = str(&old, "day") == today;
    let (mut done, mut worked, mut ended) = (if same { int(&old, "done") } else { 0 }, if same { int(&old, "worked") } else { 0 }, int(&old, "ended"));
    if event == "Stop" && matches!(was, "working" | "waiting") {
        (done, worked, ended) = (done + 1, worked + (now - began).max(0), now);
    }
    let (pid, name) = home.about(v, &old);
    let (mut transcript, mut full) = (str(&old, "transcript").to_string(), None);
    if matches!(event, "PreToolUse" | "Stop") {
        let p = home.transcript(str(v, "transcript_path"), &transcript);
        full = context(v, &p);
        transcript = p.to_string_lossy().into();
    }
    let cwd = Some(str(v, "cwd")).filter(|c| !c.is_empty()).unwrap_or(str(&old, "cwd"));
    let repo = if cwd == str(&old, "cwd") && old.get("repo").is_some() { str(&old, "repo").into() } else { repo(home, cwd) };
    let working = state == "working";
    let message: String = [str(v, "message"), str(v, "error")].concat().chars().take(100).collect();
    write(
        file,
        &json!({
            "id": str(v, "session_id"),
            "state": state,
            "since": if working { began } else if was == state { since } else { now },
            "began": began, "seen": now, "day": today, "done": done, "worked": worked, "ended": ended,
            "oops": if event == "PostToolUseFailure" { now } else { int(&old, "oops") },
            "account": home.account(), "distro": home.distro, "config": home.config,
            "pid": if pid > 0 { pid } else { int(&old, "pid") },
            "name": if name.is_empty() { str(&old, "name").into() } else { name },
            "cwd": cwd, "repo": repo, "transcript": transcript,
            "tab": std::env::var("CLAWD_TAB").unwrap_or_default(),
            "context": full.unwrap_or(int(&old, "context")),
            "doing": if working { act } else { String::new() }, "kind": if working { kind } else { String::new() },
            "message": if matches!(state, "waiting" | "failed") { message } else { String::new() },
        }),
    );
    Some(())
}

/// The same for the question and for the end of the same tool.
fn key(session: &str, v: &Value) -> String {
    let mut h = DefaultHasher::new();
    (session, str(v, "tool_name"), v.get("tool_input").map(|i| i.to_string())).hash(&mut h);
    format!("{}-{:016x}", session.chars().take(8).collect::<String>(), h.finish())
}
fn forget(asks: &Path, start: &str) {
    for f in std::fs::read_dir(asks).into_iter().flatten().flatten() {
        if f.file_name().to_string_lossy().starts_with(start) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// Waits for an answer from the island. `None` if there was one in the terminal, or none at all.
fn ask(asks: &Path, session: &str, v: &Value, home: &Home, pid: u32) -> Option<Value> {
    let k = key(session, v);
    let (question, answer) = (asks.join(format!("{k}.json")), asks.join(format!("{k}.answer")));
    let _ = std::fs::remove_file(&answer);
    let helper = v.get("agent_id").is_some();
    write(&question, &json!({ "id": k, "session": session, "tool": str(v, "tool_name"), "input": v.get("tool_input"), "at": now() }));
    // Nobody is asked in the terminal for a helper in the background, and it must not be held up for long.
    let (start, most) = (Instant::now(), Duration::from_secs(if helper { 120 } else { 1800 }));
    let (mut beat, mut look) = (Instant::now(), Instant::now());
    let mut said = None;
    while start.elapsed() < most && question.exists() {
        let a = read(&answer);
        if a.is_object() {
            said = Some(a);
            break;
        }
        if beat.elapsed() > Duration::from_secs(2) {
            beat = Instant::now();
            // As long as the time of the file changes, the island knows that somebody waits.
            let _ = std::fs::File::options().write(true).open(&question).and_then(|f| f.set_modified(SystemTime::now()));
        }
        if look.elapsed() > Duration::from_secs(15) {
            look = Instant::now();
            if pid > 0 && !wt::alive(&home.distro, pid) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let _ = std::fs::remove_file(question);
    let _ = std::fs::remove_file(answer);
    said
}
fn decision(said: &Value, input: &Value) -> Option<Value> {
    let d = match (said.get("answers"), str(said, "behavior")) {
        (Some(a), _) => {
            let mut input = input.clone();
            input.as_object_mut()?.insert("answers".into(), a.clone());
            json!({ "behavior": "allow", "updatedInput": input })
        }
        (_, "allow") => json!({ "behavior": "allow" }),
        (_, "deny") => json!({ "behavior": "deny", "message": match str(said, "message") {
            "" => "The user said no to this from the bar.".into(),
            m => format!("The user said no to this from the bar, and wrote: {m}"),
        } }),
        _ => return None,
    };
    Some(json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": d } }))
}

/// `dir` is the folder of the island. Whatever goes wrong here must not get into the way of Claude Code.
pub fn run(dir: &Path) {
    // `claude -p` in somebody's script is nobody's task.
    if std::env::var("CLAUDE_CODE_ENTRYPOINT").is_ok_and(|e| e.starts_with("sdk")) {
        return;
    }
    let mut b = vec![];
    let _ = std::io::stdin().read_to_end(&mut b);
    let v: Value = serde_json::from_slice(&b).unwrap_or_default();
    let (event, session) = (str(&v, "hook_event_name"), str(&v, "session_id"));
    let good = !session.is_empty() && session.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    // The context is summed up in the middle of the work.
    if !good || state_of(event).is_none() || event == "SessionStart" && str(&v, "source") == "compact" {
        return;
    }
    let (sessions, asks, home) = (dir.join(SESSIONS), dir.join(ASKS), Home::here());
    match event {
        "PostToolUse" | "PostToolUseFailure" => forget(&asks, &key(session, &v)),
        "UserPromptSubmit" | "Stop" | "StopFailure" | "Interrupt" | "SessionEnd" => forget(&asks, &session.chars().take(8).collect::<String>()),
        _ => {}
    }
    let file = sessions.join(format!("{session}.json"));
    note(&v, event, &home, &file);
    if matches!(event, "SessionStart" | "Stop") {
        tidy(&sessions, session, &home);
    }
    if event == "PermissionRequest" && Settings::load(dir).answers {
        let pid = int(&read(&file), "pid") as u32;
        if let Some(d) = ask(&asks, session, &v, &home, pid).and_then(|a| decision(&a, v.get("tool_input")?)) {
            println!("{d}");
            note(&json!({ "session_id": session, "transcript_path": v["transcript_path"], "cwd": v["cwd"] }), "PostToolUse", &home, &file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("clawd-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn a_turn_is_written_down() {
        let (dir, home) = (at("turn"), Home { distro: String::new(), config: String::new() });
        let f = dir.join("s.json");
        let send = |event: &str, more: Value| {
            let mut v = json!({ "session_id": "s", "cwd": "C:\\nowhere\\app" });
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            note(&v, event, &home, &f);
            read(&f)
        };
        assert_eq!(send("SessionStart", json!({}))["state"], "idle");
        assert_eq!(send("UserPromptSubmit", json!({}))["state"], "working");
        let s = send("PreToolUse", json!({ "tool_name": "Edit", "tool_input": { "file_path": "/a/bar.rs" } }));
        assert!(s["kind"] == "type" && s["doing"].as_str().unwrap().ends_with("bar.rs"));
        assert_eq!(send("PermissionRequest", json!({}))["state"], "waiting");
        assert_eq!(send("PostToolUse", json!({}))["state"], "working");
        let s = send("Stop", json!({}));
        assert_eq!((s["state"].as_str(), s["done"].as_i64()), (Some("idle"), Some(1)));
        assert_eq!(send("SessionEnd", json!({}))["state"], "closed");
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn answers_become_decisions() {
        let of = |said: Value| decision(&said, &json!({ "questions": [1] })).map(|d| d["hookSpecificOutput"]["decision"].clone());
        assert_eq!(of(json!({ "behavior": "allow" })), Some(json!({ "behavior": "allow" })));
        assert_eq!(of(json!({ "behavior": "deny" })).unwrap()["behavior"], "deny");
        assert!(of(json!({ "behavior": "deny", "message": "use npm" })).unwrap()["message"].as_str().unwrap().ends_with("use npm"));
        assert_eq!(of(json!({ "answers": { "?": "a" } })).unwrap()["updatedInput"], json!({ "questions": [1], "answers": { "?": "a" } }));
        assert_eq!(of(json!({ "behavior": "always" })), None);
    }
    #[test]
    fn a_question_goes_away_with_its_tool() {
        let dir = at("asks");
        let v = |c: &str| json!({ "tool_name": "Bash", "tool_input": { "command": c } });
        for c in ["a", "b"] {
            write(&dir.join(format!("{}.json", key("0123456789", &v(c)))), &json!({}));
        }
        forget(&dir, &key("0123456789", &v("a")));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        forget(&dir, "01234567");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
