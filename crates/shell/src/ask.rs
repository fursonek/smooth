//! Asks Claude Code and Codex how much of their limits is used. What they write down by themselves only changes while they are used in a
//! terminal. They sign in by themselves; Smooth sees percentages and times.
use smooth_core::codex_sessions::{self, ListFailure, SessionKey, SessionSnapshot, SwitchReply};
use smooth_core::usage::{self, Plan, Report};
use smooth_platform::ask::{talk, Next};
use smooth_platform::util;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// They take one or two seconds.
const PATIENCE: Duration = Duration::from_secs(30);
/// Seconds between two questions, and the age at which numbers are worth a new one, while somebody looks at all of them.
const AGAIN: i64 = 600;
/// The same while they are only on the bar.
const WATCH: i64 = 1800;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Claude,
    Codex,
}
/// How the last question went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outcome {
    #[default]
    None,
    Limits,
    /// It is not on this computer, or only one that is too old.
    Missing,
    Old,
    /// It did not start, or did not answer in time.
    Silent,
    /// An answer without limits in it.
    Nothing,
    /// The question counted towards the limits.
    Spent,
}
/// Who would see new numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    Nobody,
    /// They are on the bar, among other things.
    Bar,
    /// Somebody has opened them.
    Panel,
}

struct Memory {
    /// When it was last asked, however that went.
    at: Option<i64>,
    outcome: Outcome,
    plan: Option<Plan>,
    /// Incremented whenever the active account may have changed so late answers are discarded.
    gen: u64,
}
static MEMORY: [Mutex<Memory>; 2] = [const { Mutex::new(Memory::NEW) }; 2];

impl Memory {
    const NEW: Memory = Memory { at: None, outcome: Outcome::None, plan: None, gen: 0 };
    /// Whether to ask now. `seen`: how old the newest numbers are, whoever they come from.
    fn due(&self, now: i64, seen: Option<i64>, by: Audience) -> bool {
        let within = |time: i64| [self.at, seen].into_iter().flatten().any(|t| (0..time).contains(&(now - t)));
        self.outcome != Outcome::Spent
            && match by {
                Audience::Nobody => false,
                Audience::Bar => !within(WATCH),
                Audience::Panel => !within(AGAIN),
            }
    }
    fn heard(&mut self, answer: Result<Report, Outcome>) {
        self.outcome = match answer {
            Ok(Report::Limits(p)) => {
                self.plan = Some(p);
                Outcome::Limits
            }
            Ok(Report::Nothing) => Outcome::Nothing,
            Ok(Report::Spent) => Outcome::Spent,
            Err(o) => o,
        };
    }
    fn invalidate(&mut self) -> u64 {
        self.gen = self.gen.saturating_add(1);
        self.at = None;
        self.plan = None;
        if self.outcome != Outcome::Spent {
            self.outcome = Outcome::None;
        }
        self.gen
    }
}

/// What is known from asking so far.
pub fn known(who: Who) -> (Option<Plan>, Outcome) {
    let m = MEMORY[who as usize].lock().unwrap();
    (m.plan.clone(), m.outcome)
}
/// It was switched off, or somebody else has signed in: the next question is the first again. Unless questions cost something.
pub fn forget(who: Who) {
    let mut m = MEMORY[who as usize].lock().unwrap();
    let gen = m.gen;
    if m.outcome != Outcome::Spent {
        *m = Memory { gen, ..Memory::NEW };
    }
}
/// Advance Codex's generation and drop its cached plan without clearing `Outcome::Spent`.
pub fn invalidate_codex() -> u64 {
    MEMORY[Who::Codex as usize].lock().unwrap().invalidate()
}
pub fn codex_gen() -> u64 {
    MEMORY[Who::Codex as usize].lock().unwrap().gen
}
/// Ask if it is time to, which takes a moment. `true` if there is something new to tell.
pub fn ask(who: Who, seen: Option<i64>, by: Audience) -> bool {
    let gen = {
        let mut m = MEMORY[who as usize].lock().unwrap();
        let now = util::now();
        if !m.due(now, seen, by) {
            return false;
        }
        // Nobody else asks while this one waits for the answer.
        m.at = Some(now);
        m.gen
    };
    let answer = match who {
        Who::Claude => find_claude().and_then(|exe| claude(&exe, &util::data_dir(), PATIENCE)),
        Who::Codex => find_codex().ok_or(Outcome::Missing).and_then(|exe| codex(&exe, &util::data_dir(), PATIENCE)),
    };
    let mut m = MEMORY[who as usize].lock().unwrap();
    if m.gen != gen {
        return false;
    }
    m.heard(answer);
    true
}
/// Force a fresh Codex limits read bound to `gen`, preserving the `Outcome::Spent` guard.
pub fn ask_codex_for_gen(gen: u64) -> bool {
    {
        let mut m = MEMORY[Who::Codex as usize].lock().unwrap();
        if m.gen != gen || m.outcome == Outcome::Spent {
            return false;
        }
        m.at = Some(util::now());
    }
    let answer = find_codex().ok_or(Outcome::Missing).and_then(|exe| codex(&exe, &util::data_dir(), PATIENCE));
    let mut m = MEMORY[Who::Codex as usize].lock().unwrap();
    if m.gen != gen {
        return false;
    }
    let ok = matches!(answer, Ok(Report::Limits(_)));
    m.heard(answer);
    ok
}

/// Claude Code answers `/usage` by itself, and that costs nothing. Anything else in its place would be a question to the model, so these go to
/// the program as they are, never through a shell. Versions without `--safe-mode` refuse to start with it, before they send anything; it also
/// keeps out hooks, plugins and servers of the user, which have no business here.
const QUESTION: [&str; 9] = ["-p", "/usage", "--output-format", "stream-json", "--verbose", "--safe-mode", "--no-session-persistence", "--tools", ""];
/// The first version with `--safe-mode`.
const OLDEST: Version = [2, 1, 169];
type Version = [u32; 3];

fn claude(exe: &Path, dir: &Path, time: Duration) -> Result<Report, Outcome> {
    let mut all = String::new();
    let done = talk(exe, &QUESTION, dir, time, None, |line| {
        all += line;
        all.push('\n');
        Next::Listen
    });
    match (usage::claude_report(&all, util::now()), done) {
        (Report::Nothing, Err(_) | Ok(false)) => Err(Outcome::Silent),
        (r, _) => Ok(r),
    }
}
/// Codex brings a server for programs like editors, which talks through its input and output, one JSON object per line.
fn codex(exe: &Path, dir: &Path, time: Duration) -> Result<Report, Outcome> {
    let hello = format!(r#"{{"id":1,"method":"initialize","params":{{"clientInfo":{{"name":"smooth","title":"Smooth","version":"{}"}},"capabilities":null}}}}"#, env!("CARGO_PKG_VERSION"));
    let mut answer = None;
    let done = talk(exe, &["app-server"], dir, time, Some(&hello), |line| {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return Next::Listen };
        // It tells news in between, which have no number.
        match v.get("id").and_then(|i| i.as_i64()) {
            Some(1) if v.get("result").is_some() => Next::Say("{\"method\":\"initialized\"}\n{\"id\":2,\"method\":\"account/rateLimits/read\"}".into()),
            Some(1 | 2) => {
                answer = Some(usage::codex_report(&v["result"], util::now()));
                Next::End
            }
            _ => Next::Listen,
        }
    });
    done.ok().and(answer).ok_or(Outcome::Silent)
}

/// The Codex executable used for optional session requests.
pub fn codex_session_exe() -> Option<PathBuf> {
    find_codex()
}
fn codex_experimental_hello() -> String {
    format!(r#"{{"id":1,"method":"initialize","params":{{"clientInfo":{{"name":"smooth","title":"Smooth","version":"{}"}},"capabilities":{{"experimentalApi":true}}}}}}"#, env!("CARGO_PKG_VERSION"))
}
/// List saved Codex logins via the experimental `accountSession/list` RPC without refreshing workspace metadata.
pub fn codex_list_sessions(exe: &Path, dir: &Path, time: Duration, generation: u64) -> Result<SessionSnapshot, ListFailure> {
    let hello = codex_experimental_hello();
    let mut out: Option<Result<SessionSnapshot, ListFailure>> = None;
    let done = talk(exe, &["app-server"], dir, time, Some(&hello), |line| {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return Next::Listen };
        match v.get("id").and_then(|i| i.as_i64()) {
            Some(1) if v.get("result").is_some() => Next::Say("{\"method\":\"initialized\"}\n{\"id\":2,\"method\":\"accountSession/list\",\"params\":{\"refreshWorkspaceMetadata\":false}}".into()),
            Some(1) => {
                out = Some(Err(ListFailure::Unsupported));
                Next::End
            }
            Some(2) => {
                out = Some(if let Some(err) = v.get("error") {
                    let code = err.get("code").and_then(|c| c.as_i64());
                    if code == Some(-32601) {
                        Err(ListFailure::Unsupported)
                    } else {
                        Err(ListFailure::Failed)
                    }
                } else if let Some(res) = v.get("result") {
                    codex_sessions::parse_snapshot(res, generation).map_err(|_| ListFailure::Malformed)
                } else {
                    Err(ListFailure::Malformed)
                });
                Next::End
            }
            _ => Next::Listen,
        }
    });
    match (done, out) {
        (Ok(_), Some(res)) => res,
        (Ok(false), None) => Err(ListFailure::Timeout),
        (Ok(true), None) => Err(ListFailure::Failed),
        (Err(_), _) => Err(ListFailure::Missing),
    }
}
/// Send exactly one `accountSession/switch` request with `allowBrowserLogin: false`.
/// Never launches a browser or exposes raw server payloads / login URLs.
pub fn codex_switch_session(exe: &Path, dir: &Path, time: Duration, target: &SessionKey) -> SwitchReply {
    let hello = codex_experimental_hello();
    let req = serde_json::json!({
        "id": 2,
        "method": "accountSession/switch",
        "params": {
            "sessionId": target.session_id,
            "accountId": target.workspace_account_id,
            "allowBrowserLogin": false,
        }
    })
    .to_string();
    let mut out = SwitchReply::Uncertain;
    let done = talk(exe, &["app-server"], dir, time, Some(&hello), |line| {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return Next::Listen };
        match v.get("id").and_then(|i| i.as_i64()) {
            Some(1) if v.get("result").is_some() => Next::Say(format!("{{\"method\":\"initialized\"}}\n{req}")),
            Some(1) => {
                out = SwitchReply::Error;
                Next::End
            }
            Some(2) => {
                out = if v.get("error").is_some() {
                    SwitchReply::Error
                } else if let Some(res) = v.get("result").and_then(|r| r.as_object()) {
                    if res.contains_key("auth_url") || res.contains_key("login_id") {
                        SwitchReply::Challenge
                    } else if res.get("sessions").is_some_and(serde_json::Value::is_array) {
                        SwitchReply::Ok
                    } else {
                        SwitchReply::Uncertain
                    }
                } else {
                    SwitchReply::Uncertain
                };
                Next::End
            }
            _ => Next::Listen,
        }
    });
    if done.is_err() {
        SwitchReply::Uncertain
    } else {
        out
    }
}

/// The newest Claude Code on this computer.
fn find_claude() -> Result<PathBuf, Outcome> {
    newest(claude_places(), |p| {
        let says = |what| smooth_platform::wins::says(&p.to_string_lossy(), what);
        // The Claude app is called `claude.exe` too, and would open a window.
        says("ProductName").filter(|n| n == "Claude Code").and_then(|_| version(&says("ProductVersion")?))
    })
}
fn newest(all: Vec<PathBuf>, about: impl Fn(&Path) -> Option<Version>) -> Result<PathBuf, Outcome> {
    let (v, p) = all.into_iter().filter_map(|p| Some((about(&p)?, p))).max_by_key(|x| x.0).ok_or(Outcome::Missing)?;
    if v >= OLDEST {
        Ok(p)
    } else {
        Err(Outcome::Old)
    }
}
fn version(s: &str) -> Option<Version> {
    let mut n = s.split('.').map(|n| n.trim().parse().ok());
    Some([n.next()??, n.next()??, n.next()??])
}

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
}
fn list(dir: PathBuf) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
}
fn named(p: &Path, start: &str) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(start))
}
/// Where programs for the terminal are, those of npm too.
fn commands() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).filter(|d| d.is_absolute()).collect();
    dirs.extend(var("USERPROFILE").map(|h| h.join(r".local\bin")));
    dirs.extend(var("APPDATA").map(|d| d.join("npm")));
    dirs
}
/// The folders of an extension for VS Code, and for whatever is made from that.
fn extensions(start: &str) -> Vec<PathBuf> {
    let editors = var("USERPROFILE").into_iter().flat_map(list).filter(|p| named(p, "."));
    editors.flat_map(|e| list(e.join("extensions"))).filter(|p| named(p, start)).collect()
}
fn claude_places() -> Vec<PathBuf> {
    // npm puts a script on the path. The program it starts lies next to it.
    let mut all: Vec<PathBuf> = commands().iter().flat_map(|d| [d.join("claude.exe"), d.join(r"node_modules\@anthropic-ai\claude-code\bin\claude.exe")]).collect();
    all.extend(extensions("anthropic.claude-code-").iter().map(|p| p.join(r"resources\native-binary\claude.exe")));
    // The Claude app brings one of its own, in a folder for its version and there perhaps in one more.
    let editions = var("LOCALAPPDATA").into_iter().flat_map(|l| {
        let packages = list(l.join("Packages")).filter(|p| named(p, "Claude_")).map(|p| p.join(r"LocalCache\Roaming\Claude"));
        list(l.join("Claude-Data")).chain(packages).collect::<Vec<_>>()
    });
    for version in editions.chain(var("APPDATA").map(|d| d.join("Claude"))).flat_map(|d| list(d.join("claude-code"))) {
        all.extend(list(version.clone()).map(|d| d.join("claude.exe")));
        all.push(version.join("claude.exe"));
    }
    all.retain(|p| p.is_file());
    all
}
/// The Codex that was installed last. Its file does not say which version it is.
fn find_codex() -> Option<PathBuf> {
    let mut all: Vec<PathBuf> = commands().iter().map(|d| d.join("codex.exe")).filter(|p| p.is_file()).collect();
    // npm and the extensions keep one for each kind of processor, some folders down.
    for root in commands().iter().map(|d| d.join(r"node_modules\@openai")).chain(extensions("openai.chatgpt-").iter().map(|p| p.join("bin"))) {
        below(root, 8, &mut all);
    }
    all.into_iter().filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p))).max().map(|x| x.1)
}
fn below(dir: PathBuf, deep: u32, found: &mut Vec<PathBuf>) {
    for p in list(dir) {
        if p.is_dir() {
            if deep > 0 {
                below(p, deep - 1, found);
            }
        } else if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("codex.exe")) {
            found.push(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// PowerShell alone can take half a minute to start on a busy machine.
    const LONG: Duration = Duration::from_secs(180);

    #[test]
    fn asks_only_when_it_is_worth_it() {
        let due = |at, outcome, seen, by| Memory { at, outcome, plan: None, gen: 0 }.due(5000, seen, by);
        assert!(due(None, Outcome::None, None, Audience::Bar) && due(None, Outcome::None, Some(4000), Audience::Panel));
        assert!(!due(None, Outcome::None, None, Audience::Nobody), "nobody sees it");
        assert!(!due(None, Outcome::None, Some(4500), Audience::Panel), "somebody else has just told");
        // A failure waits as long as an answer does.
        for o in [Outcome::Limits, Outcome::Missing, Outcome::Silent, Outcome::Nothing] {
            assert!(!due(Some(4500), o, None, Audience::Panel) && due(Some(4400), o, None, Audience::Panel), "{o:?}");
        }
        assert!(due(Some(3200), Outcome::Limits, None, Audience::Bar) && !due(Some(3201), Outcome::Limits, None, Audience::Bar), "every half hour on the bar");
        assert!(due(Some(9000), Outcome::Limits, Some(9000), Audience::Panel), "the clock was set back");
        assert!(!due(Some(0), Outcome::Spent, None, Audience::Panel), "never again");
    }
    #[test]
    fn invalidate_preserves_spent_and_advances_generation() {
        let mut m = Memory { at: Some(100), outcome: Outcome::Spent, plan: Some(Plan { id: "codex".into(), ..Default::default() }), gen: 2 };
        let g = m.invalidate();
        assert_eq!((g, m.outcome, m.plan.is_none(), m.at.is_none()), (3, Outcome::Spent, true, true));
        let mut m2 = Memory { at: Some(100), outcome: Outcome::Limits, plan: Some(Plan { id: "codex".into(), ..Default::default() }), gen: 0 };
        let g2 = m2.invalidate();
        assert_eq!((g2, m2.outcome, m2.plan.is_none(), m2.at.is_none()), (1, Outcome::None, true, true));
    }
    #[test]
    fn takes_the_newest_program_that_knows_the_question() {
        let of = |all: &[&str]| newest(all.iter().map(PathBuf::from).collect(), |p| version(p.to_str()?));
        assert_eq!(of(&["2.1.99", "2.1.358.0", "2.1.217"]), Ok("2.1.358.0".into()));
        assert_eq!((of(&["2.1.168", "1.9.999"]), of(&["2.1.169"])), (Err(Outcome::Old), Ok("2.1.169".into())));
        assert_eq!((of(&[]), of(&["", "2.1", "2.x.400"])), (Err(Outcome::Missing), Err(Outcome::Missing)));
    }
    /// A program that does this, in a folder of its own.
    fn fake(name: &str, script: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("smooth-ask-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("fake.cmd");
        std::fs::write(&exe, format!("@echo off\r\n{script}\r\n")).unwrap();
        (exe, dir)
    }
    #[test]
    fn never_asks_again_once_it_cost_something() {
        for (name, says, outcome, times) in [
            ("spent", r#"{"type":"result","num_turns":1,"total_cost_usd":0.01}"#, Outcome::Spent, 1),
            ("free", r#"{"usage_report":{"rate_limits":{"limits":[{"group":"session","percent":7}]}}}"#, Outcome::Limits, 3),
        ] {
            let (exe, dir) = fake(name, &format!("echo %*>>\"%~dp0asked.txt\"\r\necho {says}"));
            let mut m = Memory::NEW;
            for now in [10_000, 20_000, 30_000] {
                if m.due(now, None, Audience::Panel) {
                    m.at = Some(now);
                    m.heard(claude(&exe, &dir, LONG));
                }
            }
            let asked = std::fs::read_to_string(dir.join("asked.txt")).unwrap();
            assert!(asked.lines().all(|l| l.trim() == "-p /usage --output-format stream-json --verbose --safe-mode --no-session-persistence --tools \"\""), "{asked}");
            assert_eq!((m.outcome, asked.lines().count()), (outcome, times));
            let _ = std::fs::remove_dir_all(dir);
        }
    }
    #[test]
    fn talks_with_codex() {
        // Batch files lose a line that comes together with another one.
        let script = r#"$in = [Console]::In
$a = $in.ReadLine()
'{"method":"news"}'
'{"id":1,"result":{}}'
$b = $in.ReadLine() + $in.ReadLine()
Set-Content "$PSScriptRoot\a.txt" $a
Set-Content "$PSScriptRoot\b.txt" $b
'{"id":2,"result":{"rateLimits":{"limitId":"codex","primary":{"usedPercent":19,"resetsAt":700}}}}'
Start-Sleep 300"#;
        let (exe, dir) = fake("codex", "powershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0fake.ps1\"");
        std::fs::write(dir.join("fake.ps1"), script).unwrap();
        let Ok(Report::Limits(p)) = codex(&exe, &dir, LONG) else { panic!("no limits") };
        assert_eq!((p.id.as_str(), p.windows[0].used), ("codex", 19.0));
        let said = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
        assert!(said("a.txt").contains(r#""method":"initialize""#));
        assert_eq!(said("b.txt").trim(), r#"{"method":"initialized"}{"id":2,"method":"account/rateLimits/read"}"#);
        let _ = std::fs::remove_dir_all(dir);
        // One that is not signed in, and one that hangs.
        let (exe, dir) = fake("codex-no", "set /p a=\r\necho {\"id\":1,\"error\":{\"message\":\"no\"}}");
        assert_eq!(codex(&exe, &dir, LONG), Ok(Report::Nothing));
        let _ = std::fs::remove_dir_all(dir);
        let (exe, dir) = fake("codex-hangs", "ping -n 300 127.0.0.1 >nul");
        assert_eq!(codex(&exe, &dir, Duration::from_secs(2)), Err(Outcome::Silent));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn codex_session_rpcs_validate_responses_and_reject_challenges() {
        let target = SessionKey { session_id: "login-B".into(), workspace_account_id: "ws-B1".into() };
        let list_reply = r#"{"id":2,"result":{"supportsChatgptAccountSwitching":true,"activeSessionId":"login-A","sessions":[{"sessionId":"login-A","isActive":true,"lastUsedAt":1,"selectedWorkspaceAccountId":"ws-A1","workspaces":[{"accountId":"ws-A1","canAccessWithSession":true}]},{"sessionId":"login-B","isActive":false,"lastUsedAt":2,"selectedWorkspaceAccountId":"ws-B1","workspaces":[{"accountId":"ws-B1","canAccessWithSession":true}]}]}}"#;
        let script = format!(
            r#"$in = [Console]::In
$a = $in.ReadLine()
'{{"method":"ignored/news"}}'
'{{"id":1,"result":{{}}}}'
$b = $in.ReadLine() + $in.ReadLine()
Set-Content "$PSScriptRoot\a.txt" $a
Set-Content "$PSScriptRoot\b.txt" $b
'{list_reply}'
Start-Sleep 300"#
        );
        let (exe, dir) = fake("codex-sess-list", "powershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0fake.ps1\"");
        std::fs::write(dir.join("fake.ps1"), script).unwrap();
        let snap = codex_list_sessions(&exe, &dir, LONG, 7).unwrap();
        assert_eq!((snap.generation, snap.can_switch(), snap.sessions.len()), (7, true, 2));
        let a = std::fs::read_to_string(dir.join("a.txt")).unwrap();
        assert!(a.contains(r#""experimentalApi":true"#));
        let b = std::fs::read_to_string(dir.join("b.txt")).unwrap();
        assert!(b.contains(r#""accountSession/list""#) && b.contains(r#""refreshWorkspaceMetadata":false"#));
        let _ = std::fs::remove_dir_all(dir);

        // Unsupported method error (-32601).
        let unsup = "$in = [Console]::In\r\n$null = $in.ReadLine()\r\n'{\"id\":1,\"result\":{}}'\r\n$null = $in.ReadLine()\r\n$null = $in.ReadLine()\r\n'{\"id\":2,\"error\":{\"code\":-32601,\"message\":\"not found\"}}'\r\nStart-Sleep 300";
        let (exe, dir) = fake("codex-sess-unsup", "powershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0fake.ps1\"");
        std::fs::write(dir.join("fake.ps1"), unsup).unwrap();
        assert_eq!(codex_list_sessions(&exe, &dir, LONG, 1), Err(ListFailure::Unsupported));
        let _ = std::fs::remove_dir_all(dir);

        // Unexpected browser login challenge never returns OK or opens a browser.
        let challenge = "$in = [Console]::In\r\n$null = $in.ReadLine()\r\n'{\"id\":1,\"result\":{}}'\r\n$b = $in.ReadLine() + $in.ReadLine()\r\nSet-Content \"$PSScriptRoot\\sw.txt\" $b\r\n'{\"id\":2,\"result\":{\"auth_url\":\"https://example.invalid/sso\",\"login_id\":\"fake\"}}'\r\nStart-Sleep 300";
        let (exe, dir) = fake("codex-sess-chal", "powershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0fake.ps1\"");
        std::fs::write(dir.join("fake.ps1"), challenge).unwrap();
        assert_eq!(codex_switch_session(&exe, &dir, LONG, &target), SwitchReply::Challenge);
        let sw = std::fs::read_to_string(dir.join("sw.txt")).unwrap();
        assert!(sw.contains(r#""allowBrowserLogin":false"#));
        let _ = std::fs::remove_dir_all(dir);

        // Hanging switch returns Uncertain without retrying.
        let (exe, dir) = fake("codex-sess-hang", "ping -n 300 127.0.0.1 >nul");
        assert_eq!(codex_switch_session(&exe, &dir, Duration::from_secs(2), &target), SwitchReply::Uncertain);
        let _ = std::fs::remove_dir_all(dir);

        // Child exiting before reply returns Uncertain.
        let (exe, dir) = fake("codex-sess-exit", "exit /b 1");
        assert_eq!(codex_switch_session(&exe, &dir, LONG, &target), SwitchReply::Uncertain);
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn finds_codex_some_folders_down() {
        let (_, dir) = fake("below", "");
        let deep = dir.join(r"codex\node_modules\@openai\codex-win32-x64\vendor\x86_64-pc-windows-msvc\codex");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("codex.exe"), "x").unwrap();
        let mut found = vec![];
        below(dir.clone(), 8, &mut found);
        assert_eq!(found, [deep.join("codex.exe")]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
