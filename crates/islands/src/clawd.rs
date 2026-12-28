//! What is on the island and in its panel. The hook in `hook` writes a small file for each session; this only reads them, and answers.
use crate::art::{clawd, Mood};
use crate::connect::{self, Other, Place};
use crate::{listen, now, wt, Voice, Word};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Session {
    id: String,
    /// `working`, `waiting`, `idle` or `closed`.
    state: String,
    /// Since when, and when it was last heard of. Unix seconds.
    since: i64,
    seen: i64,
    began: i64,
    /// `claude` or `claude-2`.
    account: String,
    /// What Claude Code calls it.
    name: String,
    cwd: String,
    distro: String,
    /// `CLAUDE_CONFIG_DIR`, or nothing.
    config: String,
    pid: u32,
    /// The name of its tab, if it was opened from here.
    tab: String,
    message: String,
    /// What it is doing right now, in words and as `run`, `type`, `read`, `web` or `help`.
    doing: String,
    kind: String,
    /// The root of the repository it works in.
    repo: String,
    /// How much of its context is used, in per cent.
    context: u32,
    /// When its last task ended, and when a tool failed last.
    ended: i64,
    oops: i64,
    /// Tasks finished on `day`, and the seconds they took.
    day: String,
    done: u32,
    worked: i64,
    /// Sent away from the panel. The next thing that happens in it brings it back.
    hidden: bool,
}

/// Nobody says when somebody stops Claude with Esc, so after this long without a word it is not working any more.
const SILENT: i64 = 15 * 60;
const GONE: i64 = 24 * 3600;
/// How many of those that are closed can be opened again from here.
const CLOSED: usize = 5;
/// How long the bar tells what has just happened.
const NEWS: i64 = 8;
/// A task shorter than this is not worth telling.
const SHORT: i64 = 10;
/// When Clawd begins to yawn, and when it falls asleep.
const BORED: i64 = 5 * 60;
const TIRED: i64 = 10 * 60;
/// Above this a context will soon be summed up.
const FULL: u32 = 75;
/// Above this Clawd begins to sweat.
const HOT: f64 = 90.0;

impl Session {
    fn state(&self, now: i64) -> State {
        match self.state.as_str() {
            "waiting" => State::Waiting,
            "working" if now - self.seen < SILENT => State::Working,
            "closed" => State::Closed,
            "failed" if now - self.since < NEWS => State::Failed,
            _ => State::Idle,
        }
    }
    fn folder(&self) -> &str {
        self.cwd.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or("/")
    }
    fn title(&self) -> &str {
        if self.name.is_empty() {
            self.folder()
        } else {
            &self.name
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    Waiting,
    Failed,
    Working,
    Idle,
    Closed,
}

fn sessions(dir: &Path, now: i64) -> Vec<Session> {
    let mut v = vec![];
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = f.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(s) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Session>(&b).ok()) else { continue };
        if now - s.seen > GONE {
            let _ = std::fs::remove_file(path);
        } else {
            v.push(s);
        }
    }
    // Among those that rest, the latest first.
    let key = |s: &Session| (s.state(now), if s.state(now) < State::Idle { s.since } else { -s.seen });
    v.sort_by(|a, b| key(a).cmp(&key(b)).then_with(|| a.id.cmp(&b.id)));
    v
}

/// The file is written anew by the hook, so this lasts until then.
fn hide(dir: &Path, id: &str) {
    let p = dir.join(format!("{id}.json"));
    let Some(mut v) = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return };
    v["hidden"] = json!(true);
    let _ = smooth_core::store::write_atomic(&p, v.to_string().as_bytes());
}

pub fn today() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

/// How much of a limit is used, in per cent, and when it starts over.
#[derive(Clone, Debug, PartialEq)]
struct Limit {
    /// In seconds.
    length: i64,
    used: f64,
    resets_at: i64,
}
const FIVE: i64 = 5 * 3600;
const WEEK: i64 = 7 * 86400;
impl Limit {
    fn name(&self) -> &'static str {
        if self.length == WEEK {
            "Week"
        } else {
            "5 hours"
        }
    }
    fn short(&self) -> &'static str {
        if self.length == WEEK {
            "7d"
        } else {
            "5h"
        }
    }
}
impl Limit {
    /// When it will be used up, if it goes on like this, and if that is before it starts over. Not told while there is little to go by.
    fn end(&self, now: i64) -> Option<i64> {
        let gone = now - (self.resets_at - self.length);
        if self.used < 5.0 || self.used >= 100.0 || gone < self.length / 20 || self.resets_at <= now {
            return None;
        }
        let at = now + ((100.0 - self.used) * gone as f64 / self.used) as i64;
        (at < self.resets_at).then_some(at)
    }
}
/// The time on the clock so many seconds from now, or how long it is until then.
fn clock(secs: i64) -> String {
    if secs > 18 * 3600 {
        return format!("in {}", span(secs));
    }
    let n = unsafe { GetLocalTime() };
    let m = (n.wHour as i64 * 60 + n.wMinute as i64 + secs / 60) % 1440;
    format!("at {:02}:{:02}", m / 60, m % 60)
}
/// The desktop app keeps a history of the limits for itself, in one folder for each edition of it.
fn desktop(now: i64) -> Option<Account> {
    const NAME: &str = "plan-usage-history.json";
    let dir = |v: &str| std::env::var_os(v).map(PathBuf::from);
    let editions = std::fs::read_dir(dir("LOCALAPPDATA")?.join("Claude-Data")).into_iter().flatten().flatten().map(|e| e.path());
    let files = editions.chain(dir("APPDATA").map(|d| d.join("Claude"))).map(|d| d.join(NAME));
    let newest = files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f))).max_by_key(|f| f.0)?.1;
    let plan = smooth_core::usage::claude_app(&std::fs::read_to_string(newest).ok()?, now)?;
    let mut limits: Vec<Limit> =
        plan.windows.iter().filter(|w| w.label.is_empty()).map(|w| Limit { length: if w.length > 86400 { WEEK } else { FIVE }, used: w.used as f64, resets_at: w.resets_at }).collect();
    limits.sort_by_key(|l| l.length);
    Some(Account { id: DESKTOP.into(), name: "Desktop".into(), limits })
}
const DESKTOP: &str = "desktop";

/// What Smooth wrote down about the limits of one account.
fn limits(json: &str, now: i64) -> Vec<Limit> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    [("five_hour", FIVE), ("seven_day", WEEK)]
        .into_iter()
        .filter_map(|(key, length)| {
            let w = v.get("rate_limits")?.get(key)?;
            let resets_at = w.get("resets_at")?.as_f64()? as i64;
            let used = w.get("used_percentage")?.as_f64()?;
            Some(Limit { length, used: if resets_at <= now { 0.0 } else { used }, resets_at })
        })
        .collect()
}
struct Account {
    /// `claude` or `claude-2`, as in the file of its limits.
    id: String,
    name: String,
    limits: Vec<Limit>,
}
impl Account {
    /// The limit that is closest to its end.
    fn fullest(&self) -> f64 {
        self.limits.iter().map(|l| l.used).fold(0.0, f64::max)
    }
}
/// By account, in the order of their names: `claude.json`, `claude-2.json`.
fn accounts(dir: &Path, now: i64) -> Vec<Account> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let file = f.file_name().into_string().ok()?;
            let id = file.strip_suffix(".json")?;
            let rest = id.strip_prefix("claude")?;
            let name = if rest.is_empty() { "Claude".into() } else { format!("Claude {}", rest.strip_prefix('-')?) };
            Some(Account { id: id.into(), name, limits: limits(&std::fs::read_to_string(f.path()).ok()?, now) }).filter(|a| !a.limits.is_empty())
        })
        .collect();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

fn span(secs: i64) -> String {
    match secs.max(0) / 60 {
        0 => "less than a minute".into(),
        m @ 1..60 => format!("{m} {}", "min"),
        m @ 60..1440 => format!("{} {} {} {}", m / 60, "h", m % 60, "min"),
        m => format!("{} {} {} {}", m / 1440, "d", m % 1440 / 60, "h"),
    }
}

/// A tool that may not run without a yes, or a question. The hook writes it and waits for an answer next to it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Ask {
    id: String,
    session: String,
    tool: String,
    input: Value,
    at: i64,
}
/// What is asked, and the name and the description of each answer.
type Question = (String, Vec<(String, String)>);
impl Ask {
    fn str(&self, key: &str) -> &str {
        self.input.get(key).and_then(Value::as_str).unwrap_or_default()
    }
    /// All of what it wants to do, or `None` if that cannot be shown whole. What you cannot read you should not allow from here.
    fn what(&self) -> Option<String> {
        let s = match self.tool.as_str() {
            "Bash" | "PowerShell" | "Monitor" => self.str("command").to_string(),
            "Write" => format!("{}\n\n{}", self.str("file_path"), self.str("content")),
            "Edit" => format!("{}\n\n{}\n{}\n\n{}\n{}", self.str("file_path"), "before:", self.str("old_string"), "after:", self.str("new_string")),
            "WebFetch" => self.str("url").to_string(),
            "ExitPlanMode" | "AskUserQuestion" => return None,
            _ => serde_json::to_string_pretty(&self.input).ok()?,
        };
        // Letters that are not seen, or turn the others around, can make a command look like another one.
        let hidden = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}') || c.is_control() && c != '\n' && c != '\t';
        (!s.trim().is_empty() && s.chars().count() <= 1500 && !s.contains(hidden)).then_some(s)
    }
    /// Its questions, if each has one answer and all of them fit on buttons.
    fn questions(&self) -> Option<Vec<Question>> {
        let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let all = self.input.get("questions")?.as_array()?;
        let one = |q: &Value| {
            let options: Vec<_> = q.get("options")?.as_array()?.iter().map(|o| (s(o, "label"), s(o, "description"))).collect();
            let many = q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false);
            (!many && (1..=4).contains(&options.len()) && options.iter().all(|o| !o.0.is_empty() && o.0.chars().count() <= 80)).then(|| (s(q, "question"), options))
        };
        all.iter().map(one).collect::<Option<Vec<_>>>().filter(|v| !v.is_empty())
    }
    fn title(&self) -> String {
        match self.tool.as_str() {
            "Bash" | "PowerShell" | "Monitor" => "Run this command?".into(),
            "Write" => "Write this file?".into(),
            "Edit" => "Change this file?".into(),
            "WebFetch" => "Open this page?".into(),
            "ExitPlanMode" => "The plan is ready for you".into(),
            "AskUserQuestion" => "A question".into(),
            name => format!("{} {name}?", "Allow"),
        }
    }
}

/// The questions that are open, how long each has been in sight, and the answers given so far.
#[derive(Default)]
struct Asks {
    dir: PathBuf,
    /// The time of the file, and when we saw that time first. The hook changes it as long as it waits.
    beat: HashMap<String, (SystemTime, Instant)>,
    first: HashMap<String, Instant>,
    answers: HashMap<String, serde_json::Map<String, Value>>,
    open: Vec<Ask>,
}
/// A hook that was ended leaves its question behind.
const DEAD: Duration = Duration::from_secs(8);
/// A button that has just appeared under the pointer was not meant.
const CALM: Duration = Duration::from_millis(1200);
pub const ASKS: &str = "asks";
pub const SESSIONS: &str = "sessions";

impl Asks {
    fn read(&mut self) {
        let mut open = vec![];
        for f in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let path = f.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let Some(at) = f.metadata().ok().and_then(|m| m.modified().ok()) else { continue };
            let Some(a) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Ask>(&b).ok()) else { continue };
            if path.file_stem().is_none_or(|s| s != a.id.as_str()) {
                continue;
            }
            let b = self.beat.entry(a.id.clone()).or_insert((at, Instant::now()));
            if b.0 != at {
                *b = (at, Instant::now());
            }
            if b.1.elapsed() < DEAD {
                open.push(a);
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
        open.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
        let ids: HashSet<String> = open.iter().map(|a| a.id.clone()).collect();
        self.beat.retain(|k, _| ids.contains(k));
        self.first.retain(|k, _| ids.contains(k));
        self.answers.retain(|k, _| ids.contains(k));
        for id in ids {
            self.first.entry(id).or_insert_with(Instant::now);
        }
        self.open = open;
    }
    /// The question that comes next, and its number.
    fn next(&self, a: &Ask) -> Option<(usize, Question)> {
        let given = self.answers.get(&a.id);
        a.questions()?.into_iter().enumerate().find(|(_, q)| given.is_none_or(|g| !g.contains_key(&q.0)))
    }
    fn click(&mut self, id: &str, what: &str) {
        let Some(a) = self.open.iter().find(|a| a.id == id).cloned() else { return };
        if self.first.get(id).is_none_or(|t| t.elapsed() < CALM) {
            return;
        }
        let said = match what {
            "deny" => json!({ "behavior": "deny" }),
            "allow" if a.what().is_some() => json!({ "behavior": "allow" }),
            _ => {
                // `question.option`, so that a second click on the same place does not answer the next one.
                let Some((q, o)) = what.split_once('.').and_then(|(q, o)| Some((q.parse::<usize>().ok()?, o.parse::<usize>().ok()?))) else { return };
                let Some((n, (question, options))) = self.next(&a) else { return };
                let Some(label) = options.get(o).filter(|_| q == n) else { return };
                self.answers.entry(a.id.clone()).or_default().insert(question, json!(label.0));
                if self.next(&a).is_some() {
                    self.first.insert(a.id.clone(), Instant::now());
                    return;
                }
                json!({ "answers": self.answers[&a.id] })
            }
        };
        self.answer(id, &said);
    }
    /// Words instead of a button: an answer of one's own, or a no that says what to do.
    fn write(&mut self, id: &str, text: &str) {
        let Some(a) = self.open.iter().find(|a| a.id == id).cloned() else { return };
        let said = match self.next(&a) {
            Some((_, (question, _))) => {
                self.answers.entry(a.id.clone()).or_default().insert(question, json!(text));
                if self.next(&a).is_some() {
                    self.first.insert(a.id.clone(), Instant::now());
                    return;
                }
                json!({ "answers": self.answers[&a.id] })
            }
            None => json!({ "behavior": "deny", "message": text }),
        };
        self.answer(id, &said);
    }
    fn answer(&mut self, id: &str, said: &Value) {
        let to = self.dir.join(format!("{id}.answer"));
        let new = to.with_extension("new");
        if std::fs::write(&new, said.to_string()).and_then(|_| std::fs::rename(&new, &to)).is_ok() {
            self.open.retain(|x| x.id != id);
        }
    }
    fn row(&self, a: &Ask, who: &str) -> Value {
        let terminal = json!({ "text": "To the terminal", "id": format!("open:{}", a.session) });
        let mut row = json!({ "title": a.title(), "sub": who, "mark": "#f0a040" });
        if let Some((n, (question, options))) = self.next(a) {
            let about: Vec<String> = options.iter().filter(|o| !o.1.is_empty()).map(|o| format!("{}: {}", o.0, o.1)).collect();
            row["text"] = json!([vec![question], about].concat().join("\n"));
            let mut buttons: Vec<Value> = options.iter().enumerate().map(|(i, o)| json!({ "text": o.0, "id": format!("ask:{}:{n}.{i}", a.id) })).collect();
            buttons.push(terminal);
            row["buttons"] = json!(buttons);
        } else if let Some(what) = a.what() {
            row["text"] = json!(what);
            row["buttons"] = json!([
                { "text": "Allow", "id": format!("ask:{}:allow", a.id), "on": true },
                { "text": "Refuse", "id": format!("ask:{}:deny", a.id) },
                terminal,
            ]);
        } else {
            row["text"] = json!("There is not enough room here to show all of it. Please answer in the terminal.");
            row["buttons"] = json!([terminal]);
        }
        row
    }
}

/// What Clawd does, and what the bar says next to it. `None`: nothing new, so there is room for the limits.
fn mood(all: &[Session], asks: &[Ask], now: i64) -> (Mood, Option<String>) {
    let name = |id: &str| all.iter().find(|s| s.id == id).map_or("Claude", |s| s.title()).to_string();
    if let Some(a) = asks.first() {
        return (Mood::Waiting, Some(format!("{} {}", "Needs an answer:", name(&a.session))));
    }
    let of = |s: State| all.iter().find(|x| x.state(now) == s);
    if let Some(s) = of(State::Waiting) {
        return (Mood::Waiting, Some(format!("{} {}", "Waits for you:", s.title())));
    }
    if let Some(s) = of(State::Failed) {
        return (Mood::Sad, Some(format!("{} {}", "Failed:", s.title())));
    }
    let done = all.iter().filter(|s| s.state(now) == State::Idle && now - s.ended < NEWS).max_by_key(|s| s.ended);
    if let Some(s) = done {
        return (Mood::Happy, (s.ended - s.began >= SHORT).then(|| format!("{} {}", "Done:", s.title())));
    }
    // The one that did something last.
    if let Some(s) = all.iter().filter(|s| s.state(now) == State::Working).max_by_key(|s| s.seen) {
        let m = match s.kind.as_str() {
            _ if now - s.oops < 3 => Mood::Oops,
            "type" => Mood::Type,
            "read" => Mood::Read,
            "web" => Mood::Web,
            "help" => Mood::Help,
            _ => Mood::Run,
        };
        return (m, None);
    }
    let quiet = all.iter().filter(|s| s.state(now) == State::Idle).map(|s| now - s.seen).min();
    let m = match quiet {
        Some(t) if t < BORED => Mood::Idle,
        Some(t) if t < TIRED => Mood::Yawn,
        _ => Mood::Asleep,
    };
    (m, None)
}

/// Repositories in which more than one session is open.
fn crowded(all: &[Session], now: i64) -> HashSet<&str> {
    let mut seen = HashSet::new();
    all.iter().filter(|s| s.state(now) != State::Closed && !s.repo.is_empty()).filter(|s| !seen.insert(s.repo.as_str())).map(|s| s.repo.as_str()).collect()
}

struct View<'a> {
    all: &'a [Session],
    asks: &'a Asks,
    accounts: &'a [Account],
    chosen: &'a str,
    today: &'a str,
    now: i64,
    tick: u64,
    /// Tell on the bar what has just happened.
    news: bool,
    /// Show those that are closed.
    recent: bool,
}

fn face(v: &View) -> (Value, Mood) {
    let (all, now) = (v.all, v.now);
    let chosen = v.accounts.iter().find(|a| a.id == v.chosen);
    let (mood, news) = mood(all, &v.asks.open, now);
    let news = news.filter(|_| v.news);
    let hot = v.accounts.iter().any(|a| a.fullest() >= HOT);
    // Five hours first, then the week.
    let limits = || chosen.map_or(String::new(), |a| a.limits.iter().map(|l| format!("{} {:.0}%", l.short(), l.used)).collect::<Vec<_>>().join(" · "));
    let picture = clawd(mood, hot, v.tick);
    let meters: Vec<Value> = chosen.iter().flat_map(|a| &a.limits).map(|l| json!({ "text": l.short(), "value": l.used / 100.0 })).collect();

    let (done, worked) = all.iter().filter(|s| s.day == v.today).fold((0, 0), |n, s| (n.0 + s.done, n.1 + s.worked));
    let day = if done == 0 { "no tasks yet today".into() } else { format!("{} {done}, {} {}", "tasks today:", "at work for", span(worked)) };
    let title = match mood {
        Mood::Waiting => "Needs you",
        Mood::Happy => "Done!",
        Mood::Sad => "Something broke",
        Mood::Oops => "Oops",
        _ if hot => "Nearly out of limit",
        Mood::Run | Mood::Type | Mood::Read | Mood::Web | Mood::Help => "At work",
        Mood::Idle => "Here",
        Mood::Yawn => "Bored",
        Mood::Asleep => "Asleep",
    };

    let who = |s: &Session| v.accounts.iter().find(|a| a.id == s.account).map_or("Claude", |a| &a.name).to_string();
    let mut rows: Vec<Value> = vec![];
    for a in &v.asks.open {
        let from = all.iter().find(|s| s.id == a.session).map_or("Claude".into(), |s| format!("{} · {}", s.title(), who(s)));
        rows.push(v.asks.row(a, &from));
    }
    for l in chosen.iter().flat_map(|a| &a.limits) {
        let sub = match l.resets_at {
            0 => String::new(),
            at if at > now => {
                let end = l.end(now).map(|e| format!(" · at this pace used up {}", clock(e - now)));
                format!("starts over in {}{}", span(at - now), end.unwrap_or_default())
            }
            _ => "has started over".into(),
        };
        rows.push(json!({ "title": format!("{} · {:.0}%", l.name(), l.used), "sub": sub, "chart": [l.used / 100.0] }));
    }
    if v.accounts.is_empty() && all.is_empty() {
        rows.push(json!({
            "title": "Clawd does not know your Claude yet",
            "sub": "Claude Code of Windows or WSL, or the desktop app",
            "buttons": [{ "text": "Connect", "id": "settings", "on": true }],
        }));
    }
    let crowded = crowded(all, now);
    let mut group = |name: &str, of: &mut dyn Iterator<Item = &Session>| {
        let mut first = true;
        for s in of {
            if std::mem::take(&mut first) {
                let mut caption = json!({ "title": name, "caption": true });
                if s.state(now) == State::Closed {
                    caption["side"] = json!({ "text": "Clear", "id": "clear" });
                }
                rows.push(caption);
            }
            let time = span(now - s.since);
            let state = s.state(now);
            let (mark, what) = match state {
                State::Waiting => ("#f0a040", format!("{} {time}{}", "waits", after(": ", &s.message))),
                State::Failed => ("#f0506e", format!("{}{}", "failed", after(": ", &s.message))),
                State::Working => ("#3fb96a", format!("{time}{}", after(" · ", &s.doing))),
                State::Idle => ("#8a8a8a", "free".into()),
                State::Closed => ("", format!("{} {time}{}", "closed", " ago")),
            };
            let place = if s.name.is_empty() { who(s) } else { format!("{} · {}", s.folder(), who(s)) };
            let mut more = vec![];
            if state != State::Closed && crowded.contains(s.repo.as_str()) {
                more.push("not the only session in this folder".to_string());
            }
            if state != State::Closed && s.context >= FULL {
                more.push(format!("{} {}%{}", "context at", s.context, ", will be summed up soon"));
            }
            let full = if state != State::Closed && (1..FULL).contains(&s.context) { format!(" · {} {}%", "context", s.context) } else { String::new() };
            let mut row = json!({ "title": s.title(), "sub": format!("{what} · {place}{full}"), "mark": mark, "id": format!("open:{}", s.id) });
            if matches!(state, State::Idle | State::Closed) {
                row["gone"] = json!(format!("gone:{}", s.id));
            }
            if !more.is_empty() {
                row["text"] = json!(more.join(" · "));
            }
            rows.push(row);
        }
    };
    group("Tasks", &mut all.iter().filter(|s| s.state(now) != State::Closed && !s.hidden));
    group("Recent", &mut all.iter().filter(|s| v.recent && s.state(now) == State::Closed && !s.hidden).take(CLOSED));

    let field = v.asks.open.first().map_or(json!({}), |a| {
        let hint = if a.tool == "AskUserQuestion" { "Or answer in your own words" } else { "Or say what to do instead" };
        json!({ "text": hint, "id": format!("ask:{}:{}", a.id, v.asks.next(a).map_or(0, |n| n.0)) })
    });
    let tab = |a: &Account| json!({ "text": a.name, "id": format!("account:{}", a.id), "on": a.id == v.chosen });
    let face = json!({
        "sprite": picture,
        "meters": if news.is_some() { vec![] } else { meters },
        "text": news.map_or_else(limits, |n| short(&n, 34)),
        "head": { "sprite": picture, "title": title, "sub": day, "settings": "settings" },
        "tabs": if v.accounts.len() > 1 { v.accounts.iter().map(tab).collect() } else { vec![] },
        "button": { "text": format!("{}, {}", "New session", chosen.map_or("Claude", |a| &a.name)), "id": "new" },
        "field": field,
        "panel": rows,
    });
    (face, mood)
}
fn short(s: &str, most: usize) -> String {
    if s.chars().count() <= most {
        s.into()
    } else {
        s.chars().take(most - 1).collect::<String>().trim_end().to_string() + "…"
    }
}
fn after(between: &str, s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!("{between}{s}")
    }
}

/// To the tab where it is open. One that was closed is opened again.
fn enter(s: &Session) {
    if !s.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || !wt::plain(&s.id) {
        return;
    }
    if s.state != "closed" && wt::alive(&s.distro, s.pid) {
        wt::go(if s.tab.is_empty() { &s.name } else { &s.tab });
    } else {
        wt::open(&s.distro, &s.config, &s.cwd, s.title(), &format!("--resume {}", s.id));
    }
}
fn new(account: &str, name: &str, all: &[Session], known: &[Known]) {
    if account == DESKTOP {
        // Windows hands the address to the app.
        let _ = std::process::Command::new("explorer.exe").arg("claude://").spawn();
        return;
    }
    let last = all.iter().find(|s| s.account == account).map(|s| (s.distro.clone(), s.config.clone()));
    let (distro, config) = last.or_else(|| known.iter().find(|k| k.account == account).map(|k| (k.distro.clone(), k.config.clone()))).unwrap_or_default();
    let dir = if distro.is_empty() { std::env::var("USERPROFILE").unwrap_or_default() } else { "~".into() };
    let time = unsafe { GetLocalTime() };
    // The time tells one from another.
    wt::open(&distro, &config, &dir, &format!("{name} {:02}.{:02}.{:02}", time.wHour, time.wMinute, time.wSecond), "");
}

/// Where a connected Claude Code is, so that a session can be started before there was any.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    account: String,
    distro: String,
    config: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Permissions and questions can be answered from the panel.
    pub answers: bool,
    news: bool,
    /// Those that are closed are listed too.
    recent: bool,
    /// The limits of the desktop app. Until somebody says so, only if there are no others.
    desktop: Option<bool>,
    account: String,
    known: Vec<Known>,
}
impl Default for Settings {
    fn default() -> Settings {
        Settings { answers: true, news: true, recent: true, desktop: None, account: String::new(), known: vec![] }
    }
}
const SETTINGS: &str = "settings.json";
impl Settings {
    pub fn load(dir: &Path) -> Settings {
        std::fs::read(dir.join(SETTINGS)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    fn save(&self, dir: &Path) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = smooth_core::store::write_atomic(&dir.join(SETTINGS), s.as_bytes());
        }
    }
}

/// The page behind the gear.
#[derive(Default)]
struct Page {
    places: Vec<(Place, (bool, bool))>,
    others: Vec<Other>,
    /// Distributions that somebody wanted to be looked into.
    wake: Vec<String>,
    /// The one that is being started.
    busy: String,
    app: bool,
    wrong: Option<(usize, String)>,
}
impl Page {
    fn look(wake: Vec<String>) -> Page {
        let (places, others) = connect::places(&wake);
        Page { places: places.into_iter().map(|p| (p.clone(), connect::state(&p))).collect(), others, wake, app: desktop(now()).is_some(), ..Default::default() }
    }
    fn face(&self, s: &Settings, shown: bool, tick: u64) -> Value {
        const WINDOWS: &str = "\u{E7F8}";
        const LINUX: &str = "\u{E756}";
        let icon = |system: &str| if system == "Windows" { WINDOWS } else { LINUX };
        let mut rows = vec![json!({ "title": "Claude Code", "caption": true })];
        for (i, (p, (on, line))) in self.places.iter().enumerate() {
            let blind = if *on && !line { " · no limits: it has a status line of its own" } else { "" };
            let mut row = json!({ "icon": icon(p.system()), "title": p.system(), "sub": format!("{}{blind}", p.folder()), "switch": on, "id": format!("place:{i}") });
            if let Some((_, w)) = self.wrong.as_ref().filter(|w| w.0 == i) {
                row["text"] = json!(w);
            }
            rows.push(row);
        }
        for o in &self.others {
            rows.push(match o {
                Other::Nothing(d) => json!({ "icon": icon(d), "title": d, "sub": "no Claude Code here", "card": true }),
                Other::Asleep(d) if *d == self.busy => json!({ "icon": LINUX, "title": d, "sub": "starting…", "card": true }),
                Other::Asleep(d) => json!({ "icon": LINUX, "title": d, "sub": "WSL, not running", "side": { "text": "Look inside", "id": format!("wake:{d}") } }),
            });
        }
        rows.push(json!({ "title": "Claude Desktop", "caption": true }));
        rows.push(if self.app {
            json!({ "icon": "\u{EC4A}", "title": "Show its limits", "sub": "as the app knows them", "switch": shown, "id": "desktop" })
        } else {
            json!({ "icon": "\u{EC4A}", "title": "Not found", "sub": "or it has no limits yet", "card": true })
        });
        rows.push(json!({ "title": "Clawd", "caption": true }));
        rows.push(json!({ "icon": "\u{E8BD}", "title": "Answer from here", "sub": "permissions and questions", "switch": s.answers, "id": "answers" }));
        rows.push(json!({ "icon": "\u{EA8F}", "title": "News on the bar", "sub": "who is done and who needs you", "switch": s.news, "id": "news" }));
        rows.push(json!({ "icon": "\u{E81C}", "title": "Recent tasks", "sub": "closed ones, to open them again", "switch": s.recent, "id": "recent" }));
        let picture = clawd(Mood::Idle, false, tick);
        json!({
            "sprite": picture,
            "head": { "sprite": picture, "title": "Settings", "sub": "restart the sessions that are open" },
            "button": { "text": "Done", "id": "back" },
            "panel": rows,
        })
    }
    /// Connects or disconnects.
    fn press(&mut self, i: usize, s: &mut Settings) {
        let Some((p, (on, _))) = self.places.get(i).cloned() else { return };
        let done = if on { connect::disconnect(&p) } else { connect::connect(&p) };
        self.wrong = done.err().map(|e| (i, e));
        // Two folders may share one file.
        self.places.iter_mut().for_each(|p| p.1 = connect::state(&p.0));
        s.known = self.places.iter().filter(|p| p.1 .0).map(|(p, _)| Known { account: p.account(), distro: p.distro.clone(), config: p.config.clone() }).collect();
    }
}

/// `data` is the folder of Smooth, with the limits; what we keep ourselves is in `dir`.
pub fn run(data: &Path, dir: &Path) {
    let (tx, clicks) = channel();
    std::thread::spawn(move || {
        for l in std::io::stdin().lines().map_while(Result::ok) {
            if listen(&l).is_some_and(|w| tx.send(w).is_err()) {
                break;
            }
        }
        // The end of the input means that Smooth is gone.
        std::process::exit(0);
    });
    let _ = std::fs::create_dir_all(dir.join(SESSIONS));
    let mut voice = Voice::default();
    let mut settings = Settings::load(dir);
    let mut asks = Asks { dir: dir.join(ASKS), ..Default::default() };
    let (mut known, mut read, mut all) = (vec![], None::<Instant>, vec![]);
    let mut page: Option<Page> = None;
    // The limits are looked at now and then.
    let mut fresh = None::<Instant>;
    for tick in 0u64.. {
        let now = now();
        if read.is_none_or(|t| t.elapsed() > Duration::from_millis(450)) {
            read = Some(Instant::now());
            all = sessions(&dir.join(SESSIONS), now);
            asks.read();
        }
        if fresh.is_none_or(|t| t.elapsed() > Duration::from_secs(4)) {
            fresh = Some(Instant::now());
            known = accounts(data, now);
            if settings.desktop.unwrap_or(known.is_empty()) {
                known.extend(desktop(now));
            }
        }
        if !known.iter().any(|a| a.id == settings.account) {
            settings.account = known.first().map_or("claude".into(), |a| a.id.clone());
        }
        let (said, mood) = match &page {
            Some(p) => (p.face(&settings, known.iter().any(|a| a.id == DESKTOP), tick), Mood::Idle),
            None => face(&View { all: &all, asks: &asks, accounts: &known, chosen: &settings.account, today: &today(), now, tick, news: settings.news, recent: settings.recent }),
        };
        voice.say(&said);
        let w = match clicks.recv_timeout(Duration::from_millis(mood.pace())) {
            Ok(Word::Click(w)) => w,
            Ok(Word::Text(to, text)) => {
                if let Some((id, _)) = to.strip_prefix("ask:").and_then(|r| r.split_once(':')) {
                    asks.write(id, &text);
                }
                continue;
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let before = settings.clone();
        match w.split_once(':').unwrap_or((&w, "")) {
            ("account", a) => settings.account = a.into(),
            ("ask", rest) => {
                if let Some((id, what)) = rest.split_once(':') {
                    asks.click(id, what);
                }
            }
            ("open", id) => {
                if let Some(s) = all.iter().find(|s| s.id == id) {
                    enter(s);
                }
            }
            ("new", _) => new(&settings.account, known.iter().find(|a| a.id == settings.account).map_or("Claude", |a| &a.name), &all, &settings.known),
            ("settings", _) => page = Some(Page::look(vec![])),
            ("back", _) => page = None,
            ("place", i) => {
                if let (Some(p), Ok(i)) = (&mut page, i.parse()) {
                    p.press(i, &mut settings);
                }
            }
            ("wake", d) => {
                if let Some(p) = &mut page {
                    // It takes some seconds to start.
                    p.busy = d.into();
                    voice.say(&p.face(&settings, known.iter().any(|a| a.id == DESKTOP), tick));
                    let mut wake = std::mem::take(&mut p.wake);
                    wake.push(d.into());
                    page = Some(Page::look(wake));
                }
            }
            ("desktop", _) => {
                settings.desktop = Some(!known.iter().any(|a| a.id == DESKTOP));
                fresh = None;
            }
            ("answers", _) => settings.answers ^= true,
            ("news", _) => settings.news ^= true,
            ("recent", _) => settings.recent ^= true,
            ("gone" | "clear", id) => {
                for s in all.iter_mut().filter(|s| if id.is_empty() { s.state(now) == State::Closed } else { s.id == id }) {
                    s.hidden = true;
                    hide(&dir.join(SESSIONS), &s.id);
                }
            }
            _ => {}
        }
        if settings != before {
            settings.save(dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(state: &str, since: i64, seen: i64) -> Session {
        Session { id: state.into(), state: state.into(), since, seen, cwd: format!("/home/{state}"), account: "claude".into(), ..Default::default() }
    }
    fn account(id: &str, five: f64, week: f64) -> Account {
        let l = |length, used| Limit { length, used, resets_at: 200_000 };
        Account { id: id.into(), name: id.into(), limits: vec![l(FIVE, five), l(WEEK, week)] }
    }
    fn show(all: &[Session], asks: &Asks, accounts: &[Account], now: i64) -> Value {
        face(&View { all, asks, accounts, chosen: "claude", today: "d", now, tick: 0, news: true, recent: true }).0
    }
    fn ask(tool: &str, input: Value) -> Ask {
        Ask { id: "a".into(), session: "waiting".into(), tool: tool.into(), input, at: 0 }
    }
    #[test]
    fn a_session_that_went_silent_is_not_working() {
        assert_eq!(s("working", 0, 0).state(SILENT - 1), State::Working);
        assert_eq!(s("working", 0, 0).state(SILENT), State::Idle);
        assert_eq!(s("waiting", 0, 0).state(SILENT * 2), State::Waiting);
        assert_eq!(s("failed", 0, 0).state(NEWS), State::Idle);
    }
    #[test]
    fn limits_that_are_over_start_at_zero() {
        let json = r#"{"rate_limits":{"five_hour":{"used_percentage":13,"resets_at":900},"seven_day":{"used_percentage":66.4,"resets_at":200000}},"sessions":{}}"#;
        assert_eq!(limits(json, 1000).iter().map(|l| l.used).collect::<Vec<_>>(), [0.0, 66.4]);
        assert_eq!((limits("nope", 0), limits("{}", 0)), (vec![], vec![]));
    }
    #[test]
    fn the_bar_has_the_limits_until_there_is_news() {
        let (none, two) = (Asks::default(), [account("claude", 25.0, 66.4), account("claude-2", 1.0, 2.0)]);
        assert_eq!(show(&[s("working", 990, 990)], &none, &two, 1000)["text"], "5h 25% · 7d 66%");
        let mut done = s("idle", 995, 995);
        (done.began, done.ended) = (900, 995);
        assert_eq!(show(&[done.clone()], &none, &two, 1000)["text"], "Done: idle");
        assert_eq!(show(&[done.clone()], &none, &two, 1000 + NEWS)["text"], "5h 25% · 7d 66%");
        done.began = 994;
        assert_eq!(mood(&[done], &[], 1000), (Mood::Happy, None));
        assert_eq!(show(&[s("waiting", 0, 0), s("working", 990, 990)], &none, &two, 1000)["text"], "Waits for you: waiting");
        assert_eq!(short("абвгд", 4), "абв…");
    }
    #[test]
    fn it_does_what_the_session_does() {
        let mut w = s("working", 990, 990);
        for (kind, m) in [("type", Mood::Type), ("read", Mood::Read), ("web", Mood::Web), ("help", Mood::Help), ("", Mood::Run)] {
            w.kind = kind.into();
            assert_eq!(mood(&[w.clone()], &[], 1000).0, m);
        }
        w.oops = 999;
        assert_eq!(mood(&[w], &[], 1000).0, Mood::Oops);
        assert_eq!(mood(&[s("idle", 0, 0)], &[], BORED).0, Mood::Yawn);
        assert_eq!(mood(&[s("idle", 0, 0)], &[], TIRED).0, Mood::Asleep);
        assert_eq!(mood(&[], &[], 0).0, Mood::Asleep);
    }
    #[test]
    fn two_in_one_repository_are_told() {
        let (mut a, mut b, mut c) = (s("working", 990, 990), s("idle", 900, 900), s("closed", 900, 900));
        (a.repo, b.repo, c.repo, a.context) = ("/r".into(), "/r".into(), "/q".into(), 80);
        assert_eq!(crowded(&[a.clone(), b.clone(), c], 1000), HashSet::from(["/r"]));
        let f = show(&[a, b.clone()], &Asks::default(), &[], 1000);
        assert_eq!(f["panel"][1]["text"], "not the only session in this folder · context at 80%, will be summed up soon");
        assert!(show(&[b], &Asks::default(), &[], 1000)["panel"][1].get("text").is_none());
    }
    #[test]
    fn only_what_is_seen_whole_can_be_allowed() {
        let allowed = |a: &Ask| Asks::default().row(a, "").to_string().contains(":allow");
        assert!(allowed(&ask("Bash", json!({ "command": "ls\n-la" }))));
        assert!(allowed(&ask("mcp__x__y", json!({ "a": 1 }))));
        for bad in ["x".repeat(1501), "ls \u{202e}fr- mr".into(), "ls\u{200b}".into(), "a\rb".into(), " ".into()] {
            assert!(!allowed(&ask("Bash", json!({ "command": bad }))), "{bad:?}");
        }
        assert!(!allowed(&ask("ExitPlanMode", json!({ "plan": "p" }))));
    }
    #[test]
    fn questions_come_one_by_one() {
        let q = |t: &str| json!({ "question": t, "options": [{ "label": "да", "description": "x" }, { "label": "нет" }], "multiSelect": false });
        let a = ask("AskUserQuestion", json!({ "questions": [q("первый?"), q("второй?")] }));
        let mut all = Asks { open: vec![a.clone()], ..Default::default() };
        assert_eq!(all.row(&a, "")["buttons"][1]["id"], "ask:a:0.1");
        // Too soon after it has appeared.
        all.first.insert("a".into(), Instant::now());
        all.click("a", "0.1");
        assert_eq!(all.next(&a).unwrap().0, 0);
        all.first.insert("a".into(), Instant::now() - CALM);
        all.click("a", "0.1");
        assert_eq!((all.next(&a).unwrap().0, &all.answers["a"]["первый?"]), (1, &json!("нет")));
        let many = ask("AskUserQuestion", json!({ "questions": [{ "question": "?", "options": [{ "label": "a" }], "multiSelect": true }] }));
        assert!(many.questions().is_none());
    }
    #[test]
    fn a_limit_that_will_not_last_is_told() {
        let l = |used, resets_at| Limit { length: FIVE, used, resets_at };
        // Two of five hours are gone.
        let now = 1_000_000;
        let at = now + 3 * 3600;
        assert_eq!(l(50.0, at).end(now), Some(now + 2 * 3600));
        assert_eq!((l(40.0, at).end(now), l(100.0, at).end(now), l(2.0, at).end(now)), (None, None, None));
        assert_eq!(l(50.0, now + FIVE - 60).end(now), None, "too early to say");
        assert_eq!(clock(40 * 3600), "in 1 d 16 h");
    }
    #[test]
    fn an_answer_in_words() {
        let dir = std::env::temp_dir().join(format!("clawd-words-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let said = |a: Ask| {
            let mut all = Asks { dir: dir.clone(), open: vec![a.clone()], ..Default::default() };
            let f = show(&[], &all, &[], 1000);
            assert!(f["field"]["id"].as_str().unwrap().starts_with("ask:a:"));
            all.write("a", "use npm");
            assert!(all.open.is_empty() && show(&[], &all, &[], 1000)["field"].get("id").is_none());
            serde_json::from_slice::<Value>(&std::fs::read(dir.join("a.answer")).unwrap()).unwrap()
        };
        assert_eq!(said(ask("Bash", json!({ "command": "yarn" }))), json!({ "behavior": "deny", "message": "use npm" }));
        let q = json!({ "questions": [{ "question": "which?", "options": [{ "label": "a" }] }] });
        assert_eq!(said(ask("AskUserQuestion", q)), json!({ "answers": { "which?": "use npm" } }));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn what_was_sent_away_stays_away() {
        let titles = |all: &[Session]| show(all, &Asks::default(), &[account("claude", 25.0, 66.4)], 1000)["panel"].to_string();
        let (mut old, busy) = (s("closed", 900, 900), s("working", 990, 990));
        assert!(titles(&[busy.clone(), old.clone()]).contains("gone:closed") && !titles(std::slice::from_ref(&busy)).contains("gone:"));
        old.hidden = true;
        assert!(!titles(&[busy, old]).contains("closed"));
    }
    #[test]
    fn who_has_connected_nothing_is_told_how() {
        let f = show(&[], &Asks::default(), &[], 1000);
        assert_eq!((f["panel"][0]["buttons"][0]["id"].as_str(), f["head"]["settings"].as_str()), (Some("settings"), Some("settings")));
        let place = Place { distro: "Debian".into(), ..Default::default() };
        let p = Page {
            places: vec![(place, (false, false))],
            others: vec![Other::Asleep("Arch".into()), Other::Nothing("Windows".into())],
            app: true,
            wrong: Some((0, "no".into())),
            ..Default::default()
        };
        let f = p.face(&Settings::default(), false, 0);
        assert_eq!((&f["panel"][1]["switch"], &f["panel"][1]["text"], &f["panel"][2]["side"]["id"]), (&json!(false), &json!("no"), &json!("wake:Arch")));
    }
}
