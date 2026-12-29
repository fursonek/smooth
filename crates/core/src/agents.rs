//! What coding agents are doing, from T3 Code and standalone sessions on this computer.
use crate::config::Agents;
use crate::date::{Date, DAY};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// A failed agent stays highlighted on the bar for this long.
pub const RECENT_FAILED: i64 = 30 * 60;
/// A finished agent shows as recently done on the bar for this long.
pub const RECENT_DONE: i64 = 15 * 60;
/// Recent finished or failed sessions stay listed in the panel for this long.
pub const PANEL_RECENT: i64 = 6 * 3600;

/// Which AI service runs an agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Service {
    Claude,
    OpenAi,
    Gemini,
    Copilot,
    #[default]
    Other,
}

impl Service {
    /// The four main services on the Agents tab, in order.
    pub const CORE: [Service; 4] = [Service::Claude, Service::OpenAi, Service::Gemini, Service::Copilot];

    pub fn from_provider(raw: &str) -> Service {
        let s = raw.trim().to_ascii_lowercase();
        if s.is_empty() {
            return Service::Other;
        }
        if s.contains("claude") || s.contains("anthropic") {
            Service::Claude
        } else if s.contains("codex") || s.contains("openai") || s.contains("chatgpt") || s.starts_with("gpt") {
            Service::OpenAi
        } else if s.contains("gemini") || s.contains("antigravity") || s.contains("google") {
            Service::Gemini
        } else if s.contains("copilot") {
            Service::Copilot
        } else {
            Service::Other
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Service::Claude => "Claude",
            Service::OpenAi => "OpenAI",
            Service::Gemini => "Gemini",
            Service::Copilot => "Copilot",
            Service::Other => "Other",
        }
    }
}

/// Read `(instanceId, driver)` from one of T3 Code's cached provider files.
pub fn provider_driver(json: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(json).ok()?;
    let id = v.get("instanceId").and_then(Value::as_str)?.trim();
    let driver = v.get("driver").and_then(Value::as_str)?.trim();
    (!id.is_empty() && !driver.is_empty()).then(|| (id.to_string(), driver.to_string()))
}

/// Human-readable service name for a provider slug.
pub fn provider_label(raw: &str, service: Service) -> String {
    if service != Service::Other {
        return service.name().into();
    }
    let s = raw.trim();
    if s.eq_ignore_ascii_case("opencode") {
        "OpenCode".into()
    } else if s.is_empty() {
        String::new()
    } else {
        crate::i18n::capital(s)
    }
}

/// Where an agent runs, and how a click reaches it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Program(Maker),
    /// A standalone CLI or app outside T3 Code.
    Standalone {
        tool: String,
        pid: u32,
        /// The row id came from Codex, not an editor's own conversation id.
        codex: bool,
    },
}

/// The program an agent works in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Maker {
    #[default]
    T3,
    Copilot,
    OpenCode,
    /// Sessions shown only on the AI island, independent of the pill.
    Standalone,
}
impl Maker {
    pub const ALL: [Maker; 4] = [Maker::T3, Maker::Copilot, Maker::OpenCode, Maker::Standalone];
    pub fn name(self) -> &'static str {
        self.apps().first().copied().unwrap_or("Other")
    }
    /// The apps that show its agents. OpenChamber lets OpenCode do the work.
    pub fn apps(self) -> &'static [&'static str] {
        match self {
            Maker::T3 => &["T3 Code"],
            Maker::Copilot => &["GitHub Copilot"],
            Maker::OpenCode => &["OpenCode", "OpenChamber"],
            Maker::Standalone => &[],
        }
    }
}

/// One thread the way its program keeps it. What does not apply is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub project: String,
    /// The thread that started this one to do a part of its work.
    pub parent: String,
    /// The last run that has begun, and how it is going.
    pub run: String,
    pub status: String,
    /// Another message is waiting for its turn.
    pub queued: bool,
    /// What kind of answer it asks for.
    pub request: String,
    /// Raw JSON of the pending runtime request, if any.
    pub request_payload: String,
    /// Latest assistant message snippet, if any.
    pub preview: String,
    /// Work that goes on after the run, as JSON.
    pub background: String,
    /// Provider or driver slug, such as `claudeAgent`, `codex`, `antigravity`, `copilot`.
    pub provider: String,
    /// Last update time in Unix seconds, or 0 when unknown.
    pub updated_at: i64,
    /// Underlying provider session id, used to avoid counting the same session twice.
    pub session_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Stopped by the user, or never started.
    Idle,
    Working,
    /// It has asked something.
    Question,
    /// It wants to do something it may not do by itself.
    Approval,
    Done,
    Failed,
}
impl Phase {
    /// Nothing happens until the user does something.
    pub fn waits(self) -> bool {
        matches!(self, Phase::Question | Phase::Approval)
    }
    pub fn active(self) -> bool {
        self == Phase::Working || self.waits()
    }
    pub fn wanted(self, by: Agents) -> bool {
        match by {
            Agents::Off => false,
            Agents::Needed => self.waits() || self == Phase::Failed,
            Agents::All => self.waits() || matches!(self, Phase::Failed | Phase::Done),
        }
    }
    /// Ordering priority: things that need the user come first.
    pub fn rank(self) -> u8 {
        match self {
            Phase::Approval => 5,
            Phase::Question => 4,
            Phase::Working => 3,
            Phase::Failed => 2,
            Phase::Done => 1,
            Phase::Idle => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub id: String,
    pub title: String,
    pub project: String,
    /// Short 1-line preview of the pending question/approval or latest assistant reply.
    pub detail: String,
    pub run: String,
    pub phase: Phase,
    /// Process ancestry for opening a session in its own terminal.
    pub within: Vec<u32>,
    /// The client's read receipt. None when the client does not provide one.
    pub unread: Option<bool>,
    pub service: Service,
    pub provider: String,
    pub source: Source,
    /// Last activity time in Unix seconds, or 0 when unknown.
    pub updated_at: i64,
}

impl Agent {
    pub fn unread_completion(&self) -> bool {
        self.phase == Phase::Done && self.unread == Some(true)
    }

    fn completion_visible(&self, now: i64, window: i64) -> bool {
        self.unread.unwrap_or_else(|| within(self.updated_at, now, window))
    }

    fn listed(&self, now: i64) -> bool {
        match self.phase {
            Phase::Done => self.completion_visible(now, PANEL_RECENT),
            Phase::Failed => within(self.updated_at, now, PANEL_RECENT),
            other => other.active(),
        }
    }

    pub fn by(&self) -> Maker {
        match self.source {
            Source::Program(by) => by,
            Source::Standalone { .. } => Maker::Standalone,
        }
    }
    pub fn is_t3(&self) -> bool {
        self.by() == Maker::T3
    }
    pub fn source_name(&self) -> &str {
        match &self.source {
            Source::Program(by) => by.name(),
            Source::Standalone { tool, .. } => tool.as_str(),
        }
    }
}

/// Summary of one service across all known agents, for the bar and panel headers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceStatus {
    pub service: Service,
    pub label: String,
    pub phase: Phase,
    pub working: usize,
    pub waiting: usize,
    pub failed: usize,
    pub done: usize,
}
impl ServiceStatus {
    pub fn active(&self) -> usize {
        self.working + self.waiting
    }
}

/// Parse an ISO-8601 UTC/offset timestamp like `2026-12-26T17:50:51.000Z` or `2026-12-26 17:50:51+00:00` into Unix seconds.
pub fn parse_timestamp(s: &str) -> i64 {
    let s = s.trim();
    let Some(day) = s.get(..10).and_then(Date::parse) else { return 0 };
    let part = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<i64>().ok());
    let mut t = day.days() * DAY;
    if s.len() > 10 {
        let (Some(h), Some(m)) = (part(11..13), part(14..16)) else { return 0 };
        t += h * 3600 + m * 60 + part(17..19).unwrap_or(0);
    }
    let zone = s.len().checked_sub(6).and_then(|i| s.get(i..)).filter(|z| s.len() > 19 && z.starts_with(['+', '-']) && z.as_bytes()[3] == b':');
    if let Some(z) = zone {
        if let (Some(zh), Some(zm)) = (z.get(1..3).and_then(|x| x.parse::<i64>().ok()), z.get(4..6).and_then(|x| x.parse::<i64>().ok())) {
            let away = zh * 3600 + zm * 60;
            t -= if z.starts_with('-') { -away } else { away };
        }
    }
    t.max(0)
}

/// The same rules T3 Code itself goes by.
fn phase(r: &Row) -> Phase {
    match r.request.as_str() {
        "user_input" => return Phase::Question,
        "" | "auth_refresh" => {}
        _ => return Phase::Approval,
    }
    let tasks = serde_json::from_str::<Value>(&r.background).ok();
    let tasks = tasks.as_ref().and_then(Value::as_array).map_or(&[][..], |a| a);
    let is = |t: &Value, k: &str| t[k].as_bool() == Some(true);
    if tasks.iter().any(|t| is(t, "needsUserAction")) {
        return Phase::Question;
    }
    // A command left running does not keep a thread from being done, a helper does.
    let more = r.queued || tasks.iter().any(|t| is(t, "awaited") || matches!(t["kind"].as_str(), Some("subagent" | "background_task")));
    match r.status.as_str() {
        "preparing" | "starting" | "running" | "waiting" => Phase::Working,
        "completed" if more => Phase::Working,
        "completed" => Phase::Done,
        "failed" => Phase::Failed,
        _ => Phase::Idle,
    }
}

/// Condense markdown or prose into a clean single-line preview for compact rows.
pub fn short_preview(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len().min(160));
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("```") {
            continue;
        }
        let stripped = trimmed.trim_start_matches(['#', '>', '-', '*', ' ']).replace("**", "").replace('`', "");
        let stripped = stripped.trim();
        if stripped.is_empty() {
            continue;
        }
        if !cleaned.is_empty() {
            cleaned.push(' ');
        }
        cleaned.push_str(stripped);
        if cleaned.chars().count() >= 96 {
            break;
        }
    }
    let mut out = String::new();
    for word in cleaned.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() >= 84 {
            break;
        }
    }
    if out.chars().count() > 84 {
        out = out.chars().take(83).collect::<String>() + "…";
    }
    out
}

/// Extract a short summary of a pending T3 Code runtime request (question or approval command).
pub fn request_preview(payload_json: &str) -> String {
    let Ok(v) = serde_json::from_str::<Value>(payload_json) else { return String::new() };
    for ptr in ["/question", "/questions/0/question", "/questions/0/header", "/prompt", "/command", "/description", "/reason", "/summary", "/title", "/toolName"] {
        if let Some(s) = v.pointer(ptr).and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            return short_preview(s);
        }
    }
    String::new()
}

/// The threads the user has started. When a helper of one of them waits, the thread does.
pub fn agents(rows: &[Row], by: Maker) -> Vec<Agent> {
    let mut out: Vec<Agent> = rows
        .iter()
        .filter(|r| r.parent.is_empty())
        .map(|r| {
            let provider = if by == Maker::OpenCode { by.name() } else { &r.provider };
            let service = Service::from_provider(provider);
            let req = request_preview(&r.request_payload);
            let detail = if !req.is_empty() { req } else { short_preview(&r.preview) };
            Agent {
                id: r.id.clone(),
                title: r.title.trim().into(),
                project: r.project.clone(),
                detail,
                run: r.run.clone(),
                phase: phase(r),
                service,
                provider: provider_label(provider, service),
                unread: None,
                source: Source::Program(by),
                within: vec![],
                updated_at: r.updated_at,
            }
        })
        .collect();
    for r in rows.iter().filter(|r| !r.parent.is_empty()) {
        let asks = phase(r);
        if !asks.waits() {
            continue;
        }
        let mut top = r;
        // Helpers can have helpers. Not more often than there are rows, whatever is written there.
        for _ in 0..rows.len() {
            match rows.iter().find(|p| p.id == top.parent) {
                Some(p) => top = p,
                None => break,
            }
        }
        if let Some(a) = out.iter_mut().find(|a| a.id == top.id && a.phase == Phase::Working) {
            a.phase = asks;
            let req = request_preview(&r.request_payload);
            if !req.is_empty() {
                a.detail = req;
            }
        }
    }
    out
}

/// Combine T3 Code threads and standalone sessions, skipping any standalone session that belongs to a T3 Code thread.
/// If the same standalone session appears from two sources (e.g. VS Code index and Codex rollout), keeps the more urgent live state.
pub fn merge(t3: Vec<Agent>, standalone: Vec<Agent>, t3_sessions: &HashSet<String>) -> Vec<Agent> {
    let mut out = Vec::with_capacity(t3.len() + standalone.len());
    let mut seen_t3: HashSet<String> = HashSet::with_capacity(t3.len());
    for a in t3 {
        seen_t3.insert(a.id.clone());
        out.push(a);
    }
    for a in standalone {
        if t3_sessions.contains(&a.id) || seen_t3.contains(&a.id) {
            continue;
        }
        if let Some(existing) = out.iter_mut().find(|x| !x.is_t3() && x.id == a.id) {
            if a.phase.rank() > existing.phase.rank() {
                existing.phase = a.phase;
            }
            existing.unread = existing.unread.or(a.unread);
            if !a.title.is_empty() && (existing.title.is_empty() || existing.title == existing.project || existing.title == existing.source_name()) {
                existing.title = a.title;
            }
            if existing.project.is_empty() && !a.project.is_empty() {
                existing.project = a.project;
            }
            if existing.detail.is_empty() && !a.detail.is_empty() {
                existing.detail = a.detail;
            }
            let prefer_source = match (&existing.source, &a.source) {
                (Source::Standalone { tool: et, pid: ep, codex: ec }, Source::Standalone { tool: nt, pid: np, codex: nc }) => {
                    if ec != nc {
                        *nc
                    } else {
                        (nt == "VS Code" && et != "VS Code") || (*ep == 0 && *np != 0)
                    }
                }
                _ => false,
            };
            if prefer_source {
                existing.source = a.source;
            }
            existing.updated_at = existing.updated_at.max(a.updated_at);
        } else {
            out.push(a);
        }
    }
    out
}

fn within(updated_at: i64, now: i64, window: i64) -> bool {
    updated_at == 0 || now <= 0 || now.saturating_sub(updated_at) <= window
}

/// Status of the four main services (Claude, OpenAI, Gemini, Copilot) plus any other active or recent provider.
pub fn summary(agents: &[Agent], now: i64) -> Vec<ServiceStatus> {
    let mut out: Vec<ServiceStatus> = Service::CORE.into_iter().map(|s| ServiceStatus { service: s, label: s.name().into(), phase: Phase::Idle, working: 0, waiting: 0, failed: 0, done: 0 }).collect();
    let mut others: Vec<String> = vec![];
    for a in agents {
        if a.service == Service::Other && a.listed(now) {
            let label = if a.provider.is_empty() { Service::Other.name().into() } else { a.provider.clone() };
            if !others.contains(&label) {
                others.push(label);
            }
        }
    }
    for label in others {
        out.push(ServiceStatus { service: Service::Other, label, phase: Phase::Idle, working: 0, waiting: 0, failed: 0, done: 0 });
    }
    for st in &mut out {
        for a in agents {
            if !matches_service(a, st) {
                continue;
            }
            match a.phase {
                Phase::Approval => {
                    st.waiting += 1;
                    st.phase = Phase::Approval;
                }
                Phase::Question => {
                    st.waiting += 1;
                    if st.phase != Phase::Approval {
                        st.phase = Phase::Question;
                    }
                }
                Phase::Working => {
                    st.working += 1;
                    if !st.phase.waits() {
                        st.phase = Phase::Working;
                    }
                }
                Phase::Failed if within(a.updated_at, now, RECENT_FAILED) => {
                    st.failed += 1;
                    if !st.phase.active() {
                        st.phase = Phase::Failed;
                    }
                }
                Phase::Done if a.completion_visible(now, RECENT_DONE) => {
                    st.done += 1;
                    if st.phase == Phase::Idle {
                        st.phase = Phase::Done;
                    }
                }
                Phase::Failed | Phase::Done | Phase::Idle => {}
            }
        }
    }
    out
}

fn matches_service(a: &Agent, st: &ServiceStatus) -> bool {
    if a.service != st.service {
        return false;
    }
    if st.service != Service::Other {
        return true;
    }
    let label = if a.provider.is_empty() { Service::Other.name() } else { a.provider.as_str() };
    label == st.label
}

/// Active and recent agents for one service, ordered by urgency then recency.
pub fn visible_for<'a>(agents: &'a [Agent], st: &ServiceStatus, now: i64) -> Vec<&'a Agent> {
    let mut list: Vec<&Agent> = agents.iter().filter(|a| matches_service(a, st) && a.listed(now)).collect();
    list.sort_by(|a, b| {
        b.phase.rank().cmp(&a.phase.rank()).then_with(|| b.unread_completion().cmp(&a.unread_completion())).then_with(|| b.updated_at.cmp(&a.updated_at)).then_with(|| a.title.cmp(&b.title))
    });
    list
}

/// Where T3 Code works when that is not Windows itself, by its `desktop-settings.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Wsl {
    /// `None` is the one Windows takes when nobody says which.
    pub distro: Option<String>,
    /// Nothing runs on the side of Windows, what is there was left behind.
    pub only: bool,
}
pub fn wsl(settings: &str) -> Option<Wsl> {
    let v: Value = serde_json::from_str(settings).ok()?;
    let on = |k: &str| v.get(k).and_then(Value::as_bool) == Some(true);
    let distro = v.get("wslDistro").and_then(Value::as_str).filter(|d| !d.is_empty()).map(String::from);
    on("wslBackendEnabled").then(|| Wsl { distro, only: on("wslOnly") })
}

/// What the user may want to hear about since the last look. That a thread seen for the first time is over is no news:
/// it has only been renamed or opened again. That it waits for the user is.
pub fn news<'a>(was: &[Agent], now: &'a [Agent]) -> Vec<&'a Agent> {
    now.iter()
        .filter(|a| {
            let before = was.iter().find(|b| b.id == a.id);
            match a.phase {
                Phase::Idle | Phase::Working => false,
                Phase::Question | Phase::Approval => before.is_none_or(|b| b.phase != a.phase),
                Phase::Done | Phase::Failed => before.is_some_and(|b| b.run != a.run || b.phase == Phase::Working || b.phase.waits()),
            }
        })
        .collect()
}

/// Last folder name from a Windows or POSIX path.
pub fn path_name(path: &str) -> String {
    path.trim().trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or_default().to_string()
}

/// Single-line title trimmed to a sensible width for rows.
pub fn short_title(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() >= 72 {
            break;
        }
    }
    if out.chars().count() > 72 {
        out = out.chars().take(71).collect::<String>() + "…";
    }
    out
}

/// A resumed Desktop rollout can append a second UUID after an underscore.
/// Only the first UUID identifies the conversation, including in deep links.
pub fn codex_rollout_id(stem: &str) -> Option<&str> {
    let stem = stem.strip_prefix("rollout-")?;
    let base = match stem.split_once('_') {
        Some((base, suffix)) if crate::toast::valid_thread_id(suffix) => base,
        Some(_) => return None,
        None => stem,
    };
    let tail = base.get(base.len().checked_sub(37)?..)?.strip_prefix('-')?;
    crate::toast::valid_thread_id(tail).then_some(tail)
}

/// Rollout tails can miss the first message. Prefer the latest name for this exact id,
/// including manual renames, and keep the rollout's title when the index is incomplete.
pub fn apply_codex_titles(agents: &mut [Agent], index: &str) {
    let mut pending: std::collections::HashMap<_, _> = agents.iter_mut().filter(|a| matches!(a.source, Source::Standalone { codex: true, .. })).map(|a| (a.id.as_str(), &mut a.title)).collect();
    for line in index.lines().rev() {
        if pending.is_empty() {
            break;
        }
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        let Some(id) = entry["id"].as_str() else { continue };
        if let Some(title) = pending.remove(id) {
            if let Some(name) = entry["thread_name"].as_str().filter(|s| !s.trim().is_empty()) {
                *title = short_title(name);
            }
        }
    }
}

/// Desktop reports some approvals only in the renderer and app-server logs.
/// A response has a request id but no conversation id. Never keep its contents.
#[derive(Debug, PartialEq)]
pub struct CodexReview {
    pub at: i64,
    pub request: u64,
    pub prompt: Option<(String, Phase)>,
}

impl CodexReview {
    pub fn parse(line: &str) -> Option<Self> {
        let (time, msg) = line.split_once(" info ")?;
        let field = |key| msg.split_ascii_whitespace().find_map(|part| part.strip_prefix(key));
        let (id, phase) = if msg.starts_with("[electron-message-handler] [windows-review-request] reveal requested ") {
            if field("hostId=") != Some("local") {
                return None;
            }
            let phase = match field("method=")? {
                "item/tool/requestUserInput" => Phase::Question,
                "mcpServer/elicitation/request" | "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" | "item/permissions/requestApproval" => Phase::Approval,
                _ => return None,
            };
            (field("requestId=")?, Some(phase))
        } else if msg.starts_with("[electron-message-handler] [desktop-notifications] show notification ") {
            let phase = match field("kind=")? {
                "permission" => Phase::Approval,
                "question" => Phase::Question,
                _ => return None,
            };
            (field("requestId=")?, Some(phase))
        } else if msg.starts_with("[host-app-server-manager] Sending server response ") {
            (field("id=")?, None)
        } else {
            return None;
        };
        // Async questions have requestId=undefined. Their answers are user messages.
        let request = id.parse().ok()?;
        let prompt = match phase {
            Some(p) => Some((field("conversationId=")?.to_owned(), p)),
            None => None,
        };
        Some(Self { at: parse_timestamp(time), request, prompt })
    }
}

/// Other tools can finish while a prompt is still open. Only a matching
/// result, a reply from the user or a turn boundary dismisses the prompt.
#[derive(Default)]
struct Prompts {
    calls: HashMap<String, Phase>,
    async_question: bool,
}

impl Prompts {
    fn ask(&mut self, id: &Value, phase: Phase) {
        self.calls.insert(id.as_str().unwrap_or_default().into(), phase);
    }

    fn answered(&mut self, id: &Value) {
        self.calls.remove(id.as_str().unwrap_or_default());
    }

    fn clear(&mut self) {
        self.calls.clear();
        self.async_question = false;
    }

    fn phase(&self) -> Phase {
        self.calls.values().copied().max_by_key(|p| p.rank()).unwrap_or(if self.async_question { Phase::Question } else { Phase::Working })
    }
}

// A user can leave a question open much longer than the ordinary activity
// timeout. Still let an abandoned rollout expire when the client disappears.
fn quiet_limit(phase: Phase, pid: u32, closed: i64) -> i64 {
    if pid == 0 {
        closed
    } else if phase.waits() {
        PANEL_RECENT
    } else {
        300
    }
}

/// Read live status from a Codex CLI / VS Code session rollout `.jsonl`.
/// Returns `None` for sessions originated by T3 Code (already tracked via SQLite).
pub fn codex_session(jsonl: &str, fallback_id: &str, mtime: i64, now: i64, pid: u32) -> Option<Agent> {
    let mut id = codex_rollout_id(fallback_id).unwrap_or(fallback_id).to_string();
    let mut project = String::new();
    let mut title = String::new();
    let mut tool = "Codex".to_string();
    let mut phase = Phase::Idle;
    let mut prompts = Prompts::default();
    let mut updated = mtime;
    let mut any_turn = false;
    for line in jsonl.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if let Some(ts) = v.get("timestamp").and_then(Value::as_str) {
            let parsed = parse_timestamp(ts);
            if parsed > updated {
                updated = parsed;
            }
        }
        let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
        let payload = v.get("payload");
        match kind {
            "session_meta" => {
                if let Some(p) = payload {
                    if let Some(orig) = p.get("originator").and_then(Value::as_str) {
                        let lo = orig.to_ascii_lowercase();
                        if lo.starts_with("t3") {
                            return None;
                        }
                        if lo.contains("vscode") {
                            tool = "VS Code".into();
                        }
                    }
                    if let Some(sid) = p.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                        id = sid.to_string();
                    }
                    if let Some(cwd) = p.get("cwd").and_then(Value::as_str) {
                        project = path_name(cwd);
                    }
                }
            }
            "response_item" => {
                let Some(p) = payload else { continue };
                let ptype = p.get("type").and_then(Value::as_str).unwrap_or_default();
                let call = &p["call_id"];
                match ptype {
                    "function_call" => match p["name"].as_str() {
                        Some("request_user_input") => prompts.ask(call, Phase::Question),
                        Some("request_permissions") => prompts.ask(call, Phase::Approval),
                        // The immediate output acknowledges delivery, not the user's answer.
                        Some("request_user_input_async") => prompts.async_question = true,
                        _ => {}
                    },
                    "function_call_output" | "custom_tool_call_output" => prompts.answered(call),
                    "message" if p["role"] == "user" => prompts.async_question = false,
                    _ => {}
                }
                let is_final = ptype == "message" && p.get("phase").and_then(Value::as_str) == Some("final_answer");
                if !ptype.is_empty() && !is_final {
                    any_turn = true;
                    phase = prompts.phase();
                }
            }
            "token_usage_record" => {
                any_turn = true;
                phase = prompts.phase();
            }
            "event_msg" => {
                let Some(p) = payload else { continue };
                match p.get("type").and_then(Value::as_str).unwrap_or_default() {
                    "user_message" | "task_started" => {
                        any_turn = true;
                        prompts.clear();
                        phase = Phase::Working;
                        if title.is_empty() {
                            if let Some(msg) = p.get("message").and_then(Value::as_str) {
                                title = short_title(msg);
                            }
                        }
                    }
                    "item_completed" => {
                        any_turn = true;
                        let item = &p["item"];
                        if item["type"] == "AgentMessage" && item["questions"].as_array().is_some_and(|q| !q.is_empty()) {
                            prompts.async_question = true;
                        } else if item["type"] == "UserMessage" {
                            prompts.async_question = false;
                        } else if matches!(item["type"].as_str(), Some("CommandExecution" | "FileChange")) {
                            prompts.answered(&item["id"]);
                        }
                        phase = prompts.phase();
                    }
                    "exec_command_begin" | "patch_apply_begin" | "exec_command_end" | "patch_apply_end" => {
                        any_turn = true;
                        prompts.answered(&p["call_id"]);
                        phase = prompts.phase();
                    }
                    "agent_reasoning" | "agent_message" | "token_count" => {
                        any_turn = true;
                        phase = prompts.phase();
                    }
                    "request_user_input" | "exec_approval_request" | "apply_patch_approval_request" | "request_permissions" => {
                        any_turn = true;
                        prompts.ask(&p["call_id"], if p["type"] == "request_user_input" { Phase::Question } else { Phase::Approval });
                        phase = prompts.phase();
                    }
                    "task_complete" => {
                        any_turn = true;
                        prompts.clear();
                        phase = Phase::Done;
                    }
                    "turn_aborted" => {
                        any_turn = true;
                        prompts.clear();
                        phase = Phase::Idle;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if !any_turn {
        return None;
    }
    // A crashed or closed session can leave mid-turn events without `task_complete`.
    let max_quiet = quiet_limit(phase, pid, 120);
    if phase.active() && now > 0 && now.saturating_sub(updated) > max_quiet {
        phase = Phase::Idle;
    }
    if title.is_empty() {
        title = if project.is_empty() { tool.clone() } else { project.clone() };
    }
    Some(Agent {
        id,
        title,
        project,
        detail: String::new(),
        run: String::new(),
        phase,
        service: Service::OpenAi,
        provider: Service::OpenAi.name().into(),
        unread: None,
        within: vec![],
        source: Source::Standalone { tool, pid, codex: true },
        updated_at: updated,
    })
}

/// Read live status from a standalone Claude Code session `.jsonl`.
pub fn claude_session(jsonl: &str, fallback_id: &str, fallback_project: &str, mtime: i64, now: i64, pid: u32) -> Option<Agent> {
    let mut id = fallback_id.to_string();
    let mut project = fallback_project.to_string();
    let mut title = String::new();
    let mut phase = Phase::Idle;
    let mut prompts = Prompts::default();
    let mut updated = mtime;
    let mut any_turn = false;
    for line in jsonl.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if let Some(ts) = v.get("timestamp").and_then(Value::as_str) {
            let parsed = parse_timestamp(ts);
            if parsed > updated {
                updated = parsed;
            }
        }
        if let Some(sid) = v.get("sessionId").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            id = sid.to_string();
        }
        if let Some(cwd) = v.get("cwd").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            project = path_name(cwd);
        }
        let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
        match kind {
            "user" => {
                if v.get("isMeta").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                any_turn = true;
                let content = &v["message"]["content"];
                if let Some(items) = content.as_array().filter(|items| items.iter().any(|i| i["type"] == "tool_result")) {
                    for item in items {
                        prompts.answered(&item["tool_use_id"]);
                    }
                } else {
                    prompts.clear();
                }
                phase = prompts.phase();
                if title.is_empty() {
                    if let Some(txt) = extract_claude_user_text(v.pointer("/message/content")) {
                        title = short_title(&txt);
                    }
                }
            }
            "progress" => {
                any_turn = true;
                phase = prompts.phase();
            }
            "assistant" => {
                any_turn = true;
                let stop = v.pointer("/message/stop_reason").and_then(Value::as_str).unwrap_or_default();
                if matches!(stop, "tool_use" | "") {
                    for item in v["message"]["content"].as_array().into_iter().flatten().filter(|i| i["type"] == "tool_use") {
                        match item["name"].as_str() {
                            Some("AskUserQuestion") => prompts.ask(&item["id"], Phase::Question),
                            Some("ExitPlanMode") => prompts.ask(&item["id"], Phase::Approval),
                            _ => {}
                        }
                    }
                    phase = prompts.phase();
                } else {
                    prompts.clear();
                    phase = Phase::Done;
                }
            }
            "system" => match v.get("subtype").and_then(Value::as_str).unwrap_or_default() {
                "turn_duration" => {
                    any_turn = true;
                    prompts.clear();
                    phase = Phase::Done;
                }
                "error" | "api_error" => {
                    any_turn = true;
                    prompts.clear();
                    phase = Phase::Failed;
                }
                _ => {}
            },
            _ => {}
        }
    }
    if !any_turn {
        return None;
    }
    let max_quiet = quiet_limit(phase, pid, 90);
    if phase.active() && now > 0 && now.saturating_sub(updated) > max_quiet {
        phase = Phase::Idle;
    }
    if title.is_empty() {
        title = if project.is_empty() { "Claude Code".into() } else { project.clone() };
    }
    Some(Agent {
        id,
        title,
        project,
        detail: String::new(),
        run: String::new(),
        phase,
        service: Service::Claude,
        provider: Service::Claude.name().into(),
        unread: None,
        within: vec![],
        source: Source::Standalone { tool: "Claude Code".into(), pid, codex: false },
        updated_at: updated,
    })
}

fn extract_claude_user_text(content: Option<&Value>) -> Option<String> {
    match content? {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Array(items) => items
            .iter()
            .find_map(|item| (item.get("type").and_then(Value::as_str) == Some("text")).then(|| item.get("text").and_then(Value::as_str)).flatten().filter(|s| !s.trim().is_empty()).map(String::from)),
        _ => None,
    }
}

/// Read live status from a standalone GitHub Copilot CLI session (`events.jsonl` + `workspace.yaml`).
pub fn copilot_session(events_jsonl: &str, workspace_yaml: &str, fallback_id: &str, mtime: i64, now: i64, pid: u32) -> Option<Agent> {
    let mut project = String::new();
    let mut title = String::new();
    for line in workspace_yaml.lines() {
        let Some((k, val)) = line.split_once(':') else { continue };
        let val = val.trim().trim_matches(['"', '\'']);
        if val.is_empty() {
            continue;
        }
        match k.trim() {
            "cwd" => project = path_name(val),
            "repository" if project.is_empty() => project = path_name(val),
            "summary" if title.is_empty() => title = short_title(val),
            _ => {}
        }
    }
    let mut id = fallback_id.to_string();
    let mut phase = Phase::Idle;
    let mut prompts = Prompts::default();
    let mut updated = mtime;
    let mut any_turn = false;
    for line in events_jsonl.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if let Some(ts) = v.get("timestamp").and_then(Value::as_str) {
            let parsed = parse_timestamp(ts);
            if parsed > updated {
                updated = parsed;
            }
        }
        if let Some(sid) = v.pointer("/data/sessionId").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            id = sid.to_string();
        }
        let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
        let data = &v["data"];
        match kind {
            "user.message" => {
                any_turn = true;
                prompts.clear();
                phase = Phase::Working;
                if title.is_empty() {
                    if let Some(msg) = v.pointer("/data/content").and_then(Value::as_str) {
                        title = short_title(msg);
                    }
                }
            }
            "assistant.turn_start" | "tool.execution_start" => {
                any_turn = true;
                if matches!(data["toolName"].as_str(), Some("ask_user" | "exit_plan_mode")) {
                    prompts.ask(&data["toolCallId"], Phase::Question);
                }
                phase = prompts.phase();
            }
            "permission.request" | "permission.requested" | "user_input.request" => {
                any_turn = true;
                prompts.ask(&data["requestId"], if kind == "user_input.request" { Phase::Question } else { Phase::Approval });
                phase = prompts.phase();
            }
            "permission.completed" | "user_input.completed" | "tool.execution_complete" => {
                any_turn = true;
                prompts.answered(if kind == "tool.execution_complete" { &data["toolCallId"] } else { &data["requestId"] });
                phase = prompts.phase();
            }
            "assistant.turn_end" | "session.idle" => {
                any_turn = true;
                prompts.clear();
                phase = Phase::Done;
            }
            "session.error" => {
                any_turn = true;
                prompts.clear();
                phase = Phase::Failed;
            }
            _ => {}
        }
    }
    if !any_turn {
        return None;
    }
    let max_quiet = quiet_limit(phase, pid, 120);
    if phase.active() && now > 0 && now.saturating_sub(updated) > max_quiet {
        phase = Phase::Idle;
    }
    if title.is_empty() {
        title = if project.is_empty() { "Copilot CLI".into() } else { project.clone() };
    }
    Some(Agent {
        id,
        title,
        project,
        detail: String::new(),
        run: String::new(),
        phase,
        service: Service::Copilot,
        provider: Service::Copilot.name().into(),
        unread: None,
        within: vec![],
        source: Source::Standalone { tool: "Copilot CLI".into(), pid, codex: false },
        updated_at: updated,
    })
}

/// Read live status from a standalone Gemini CLI chat log (`.jsonl` or `.json`).
pub fn gemini_session(content: &str, fallback_id: &str, fallback_project: &str, mtime: i64, now: i64, pid: u32) -> Option<Agent> {
    let mut id = fallback_id.to_string();
    let project = fallback_project.to_string();
    let mut title = String::new();
    let mut phase = Phase::Idle;
    let mut updated = mtime;
    let mut any_turn = false;
    let mut inspect = |v: &Value| {
        if let Some(ts) = v.get("timestamp").and_then(Value::as_str) {
            let parsed = parse_timestamp(ts);
            if parsed > updated {
                updated = parsed;
            }
        }
        let role = v.get("type").or_else(|| v.get("role")).and_then(Value::as_str).unwrap_or_default();
        match role {
            "user" => {
                any_turn = true;
                phase = Phase::Working;
                if title.is_empty() {
                    let txt = v.get("content").and_then(Value::as_str).or_else(|| v.pointer("/parts/0/text").and_then(Value::as_str));
                    if let Some(t) = txt {
                        title = short_title(t);
                    }
                }
            }
            "gemini" | "model" => {
                any_turn = true;
                let has_tool = v.get("toolCalls").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) && v.get("content").and_then(Value::as_str).unwrap_or_default().trim().is_empty();
                phase = if has_tool { Phase::Working } else { Phase::Done };
            }
            "error" => {
                any_turn = true;
                phase = Phase::Failed;
            }
            _ => {}
        }
    };
    if let Ok(root) = serde_json::from_str::<Value>(content) {
        if let Some(sid) = root.get("sessionId").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            id = sid.to_string();
        }
        if let Some(list) = root.get("messages").or_else(|| root.get("history")).and_then(Value::as_array) {
            for item in list {
                inspect(item);
            }
        } else {
            inspect(&root);
        }
    } else {
        for line in content.lines() {
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                inspect(&v);
            }
        }
    }
    if !any_turn {
        return None;
    }
    let max_quiet = if pid != 0 { 300 } else { 120 };
    if phase.active() && now > 0 && now.saturating_sub(updated) > max_quiet {
        phase = Phase::Idle;
    }
    if title.is_empty() {
        title = if project.is_empty() { "Gemini CLI".into() } else { project.clone() };
    }
    Some(Agent {
        id,
        title,
        project,
        detail: String::new(),
        run: String::new(),
        phase,
        service: Service::Gemini,
        provider: Service::Gemini.name().into(),
        unread: None,
        within: vec![],
        source: Source::Standalone { tool: "Gemini CLI".into(), pid, codex: false },
        updated_at: updated,
    })
}

/// Extract an underlying SDK/session UUID from VS Code `agent-host.db` `chats_v2.provider_data`.
pub fn vscode_provider_session_id(provider_data: &str) -> Option<String> {
    let v: Value = serde_json::from_str(provider_data).ok()?;
    for key in ["sdkSessionId", "sessionId", "threadId"] {
        if let Some(s) = v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            return Some(s.to_string());
        }
    }
    None
}

/// Extract the folder name from VS Code's `workspace.json` (`{"folder": "file:///..."}`).
pub fn vscode_workspace_project(json: &str) -> String {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return String::new() };
    let uri = v.get("folder").or_else(|| v.get("workspace")).and_then(Value::as_str).unwrap_or_default();
    let decoded = uri.replace("%20", " ").replace("%3A", ":").replace("%3a", ":");
    path_name(&decoded)
}

/// Parse VS Code's `chat.ChatSessionStore.index` JSON (Copilot Chat, Agent Host Codex/Claude/Copilot, BYOK Gemini).
/// `id_aliases`: maps VS Code session UUID -> underlying CLI/SDK session UUID so duplicate log entries merge cleanly.
/// `live_mtimes`: maps VS Code session UUID -> `agentSessionData/<uuid>/session.db` modification time in Unix seconds.
pub fn vscode_chat_index(
    json: &str,
    project: &str,
    now: i64,
    code_pid: u32,
    id_aliases: &std::collections::HashMap<String, String>,
    live_mtimes: &std::collections::HashMap<String, i64>,
) -> Vec<Agent> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    let Some(entries) = v.get("entries").and_then(Value::as_object) else { return vec![] };
    let mut out = Vec::new();
    for entry in entries.values() {
        if entry.get("isEmpty").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(raw_id) = entry.get("sessionId").and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
        let (scheme, uuid) = match raw_id.split_once(":/") {
            Some((s, rest)) => (s, rest.trim_start_matches('/')),
            None => ("", raw_id),
        };
        let mut updated = entry.get("lastMessageDate").and_then(Value::as_i64).unwrap_or(0);
        if updated > 100_000_000_000 {
            updated /= 1000;
        }
        if let Some(ended) = entry.pointer("/timing/lastRequestEnded").and_then(Value::as_i64) {
            let secs = if ended > 100_000_000_000 { ended / 1000 } else { ended };
            updated = updated.max(secs);
        }
        let db_mtime = live_mtimes.get(uuid).copied().unwrap_or(0);
        updated = updated.max(db_mtime);
        let live_db = code_pid != 0 && db_mtime > 0 && now > 0 && now.saturating_sub(db_mtime) <= 30;
        // VS Code `ResponseModelState`: 0=Pending, 1=Complete, 2=Cancelled, 3=Failed, 4=NeedsInput.
        let state = entry.get("lastResponseState").and_then(Value::as_i64);
        let mut phase = if live_db {
            Phase::Working
        } else {
            match state {
                Some(0) => Phase::Working,
                Some(4) => Phase::Question,
                Some(3) => Phase::Failed,
                Some(1) => Phase::Done,
                Some(2) => Phase::Idle,
                _ => Phase::Idle,
            }
        };
        if phase == Phase::Working && !live_db && (code_pid == 0 || now > 0 && now.saturating_sub(updated) > 300) {
            phase = Phase::Idle;
        }
        if phase == Phase::Question && (code_pid == 0 || now > 0 && now.saturating_sub(updated) > 1800) {
            phase = Phase::Idle;
        }
        if !phase.active() && !within(updated, now, PANEL_RECENT) {
            continue;
        }
        let vendor = entry.pointer("/inputState/selectedModel/metadata/vendor").and_then(Value::as_str).unwrap_or_default();
        let ident = entry.pointer("/inputState/selectedModel/identifier").and_then(Value::as_str).unwrap_or_default();
        let service = vscode_service(scheme, vendor, ident);
        let provider = if service != Service::Other { service.name().into() } else { provider_label(if !vendor.is_empty() { vendor } else { scheme }, service) };
        let title = entry.get("title").and_then(Value::as_str).map(short_title).filter(|t| !t.is_empty()).unwrap_or_else(|| if project.is_empty() { provider.clone() } else { project.to_string() });
        let canonical_id = id_aliases.get(uuid).cloned().unwrap_or_else(|| uuid.to_string());
        out.push(Agent {
            id: canonical_id,
            title,
            project: project.to_string(),
            detail: String::new(),
            run: String::new(),
            phase,
            service,
            provider,
            unread: None,
            within: vec![],
            source: Source::Standalone { tool: "VS Code".into(), pid: code_pid, codex: service == Service::OpenAi && scheme.contains("codex") && id_aliases.contains_key(uuid) },
            updated_at: updated,
        });
    }
    out
}

fn vscode_service(scheme: &str, vendor: &str, ident: &str) -> Service {
    let s = scheme.to_ascii_lowercase();
    if s.contains("claude") {
        return Service::Claude;
    }
    if s.contains("codex") || s.contains("openai") {
        return Service::OpenAi;
    }
    if s.contains("gemini") || s.contains("antigravity") {
        return Service::Gemini;
    }
    if s.contains("copilot") {
        return Service::Copilot;
    }
    let v = Service::from_provider(vendor);
    if v != Service::Other {
        return v;
    }
    let i = Service::from_provider(ident);
    if i != Service::Other {
        return i;
    }
    // Local VS Code chat sessions without an external scheme belong to GitHub Copilot Chat.
    Service::Copilot
}

/// One row from Antigravity's local `conversation_summaries.db` (standalone app or VS Code Antigravity extension).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AntigravityRow {
    pub id: String,
    pub title: String,
    pub workspace_uris: String,
    pub status: String,
    pub updated_at: i64,
    pub not_fully_idle: bool,
    pub has_waiting_steps: bool,
}

/// Convert an Antigravity conversation summary row into an `Agent`.
pub fn antigravity_agent(r: &AntigravityRow, now: i64, pid: u32, tool: &str) -> Option<Agent> {
    if r.id.is_empty() {
        return None;
    }
    let st = r.status.to_ascii_uppercase();
    let mut phase = if r.has_waiting_steps || st.contains("WAIT") {
        Phase::Question
    } else if st.contains("RUN") || st.contains("PROGRESS") || r.not_fully_idle {
        Phase::Working
    } else if st.contains("FAIL") || st.contains("ERROR") {
        Phase::Failed
    } else if st.contains("IDLE") || st.contains("COMPLETE") {
        Phase::Done
    } else {
        Phase::Idle
    };
    let max_quiet = if pid != 0 { 300 } else { 120 };
    if phase.active() && now > 0 && now.saturating_sub(r.updated_at) > max_quiet {
        phase = Phase::Idle;
    }
    if !phase.active() && !within(r.updated_at, now, PANEL_RECENT) {
        return None;
    }
    let project = extract_workspace_project(&r.workspace_uris);
    let title = short_title(&r.title);
    let title = if title.is_empty() {
        if project.is_empty() {
            tool.to_string()
        } else {
            project.clone()
        }
    } else {
        title
    };
    Some(Agent {
        id: r.id.clone(),
        title,
        project,
        detail: String::new(),
        run: String::new(),
        phase,
        service: Service::Gemini,
        provider: Service::Gemini.name().into(),
        unread: None,
        within: vec![],
        source: Source::Standalone { tool: tool.to_string(), pid, codex: false },
        updated_at: r.updated_at,
    })
}

fn extract_workspace_project(uris: &str) -> String {
    let first = if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(uris) {
        arr.first().and_then(Value::as_str).unwrap_or_default().to_string()
    } else {
        uris.split([',', '\n']).next().unwrap_or_default().trim().to_string()
    };
    let decoded = first.replace("%20", " ").replace("%3A", ":").replace("%3a", ":");
    path_name(&decoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: &str, status: &str) -> Row {
        Row { id: id.into(), title: format!("{id} "), run: "1".into(), status: status.into(), ..Default::default() }
    }
    fn one(r: Row) -> Phase {
        agents(&[r], Maker::T3)[0].phase
    }
    #[test]
    fn each_state_has_its_meaning() {
        for (s, p) in [("running", Phase::Working), ("waiting", Phase::Working), ("completed", Phase::Done), ("failed", Phase::Failed), ("interrupted", Phase::Idle), ("", Phase::Idle)] {
            assert_eq!(one(row("a", s)), p, "{s}");
        }
        assert_eq!(one(Row { request: "user_input".into(), ..row("a", "running") }), Phase::Question);
        assert_eq!(one(Row { request: "command".into(), ..row("a", "running") }), Phase::Approval);
        assert_eq!(one(Row { request: "auth_refresh".into(), ..row("a", "running") }), Phase::Working);
    }
    #[test]
    fn it_is_not_done_while_something_goes_on() {
        let with = |b: &str| one(Row { background: b.into(), ..row("a", "completed") });
        assert_eq!(one(Row { queued: true, ..row("a", "completed") }), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"subagent"}]"#), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"command","awaited":true}]"#), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"command","needsUserAction":true}]"#), Phase::Question);
        for quiet in [r#"[{"taskId":"x","kind":"command"}]"#, "[]", "null", "", "{", r#"{"kind":"subagent"}"#] {
            assert_eq!(with(quiet), Phase::Done, "{quiet}");
        }
    }
    #[test]
    fn a_helper_speaks_through_its_thread() {
        let asks = Row { parent: "b".into(), request: "command".into(), ..row("c", "running") };
        let v = agents(&[row("a", "running"), Row { parent: "a".into(), ..row("b", "running") }, asks.clone()], Maker::T3);
        assert_eq!((v.len(), v[0].phase, v[0].title.as_str()), (1, Phase::Approval, "a"));
        // One that goes in circles.
        assert!(agents(&[Row { parent: "c".into(), ..row("b", "running") }, asks], Maker::T3).is_empty());
    }
    #[test]
    fn it_can_work_in_a_distribution() {
        let of = |distro: Option<&str>, only| Some(Wsl { distro: distro.map(String::from), only });
        assert_eq!(wsl(r#"{"wslBackendEnabled":true,"wslDistro":"Ubuntu","wslOnly":true}"#), of(Some("Ubuntu"), true));
        assert_eq!(wsl(r#"{"wslBackendEnabled":true,"wslDistro":null}"#), of(None, false));
        // T3 Code stays on Windows unless the first of the two is on as well.
        for off in [r#"{"wslBackendEnabled":false,"wslDistro":"Ubuntu","wslOnly":true}"#, r#"{"wslOnly":true}"#, "{}", "[]", "", r#"{"wslBackendEnabled":"true"}"#] {
            assert_eq!(wsl(off), None, "{off}");
        }
    }
    #[test]
    fn only_changes_are_news() {
        let v = |s: &str, run: &str| agents(&[Row { run: run.into(), ..row("a", s) }], Maker::T3);
        let phases = |was: &[Agent], now: &[Agent]| news(was, now).iter().map(|a| a.phase).collect::<Vec<_>>();
        assert_eq!(phases(&v("running", "1"), &v("completed", "1")), [Phase::Done]);
        assert_eq!(phases(&v("completed", "1"), &v("completed", "2")), [Phase::Done], "it was over before the next look");
        assert_eq!(phases(&v("completed", "1"), &v("completed", "1")), []);
        assert_eq!(phases(&[], &v("completed", "1")), []);
        assert_eq!(phases(&v("running", "1"), &v("interrupted", "1")), []);
        let asks = agents(&[Row { request: "user_input".into(), ..row("a", "running") }], Maker::T3);
        assert_eq!(phases(&v("running", "1"), &asks), [Phase::Question]);
        assert_eq!(phases(&[], &asks), [Phase::Question], "it began and asked between two looks");
        assert_eq!(phases(&asks, &asks), []);
        assert!(!Phase::Done.wanted(Agents::Needed) && Phase::Done.wanted(Agents::All) && !Phase::Question.wanted(Agents::Off));
    }
    #[test]
    fn maps_providers_to_the_four_services() {
        for (raw, want) in [
            ("claudeAgent", Service::Claude),
            ("claude_work", Service::Claude),
            ("anthropic", Service::Claude),
            ("codex", Service::OpenAi),
            ("openai-personal", Service::OpenAi),
            ("antigravity", Service::Gemini),
            ("gemini-cli", Service::Gemini),
            ("copilot", Service::Copilot),
            ("github-copilot", Service::Copilot),
            ("cursor", Service::Other),
            ("", Service::Other),
        ] {
            assert_eq!(Service::from_provider(raw), want, "{raw}");
        }
        assert_eq!(provider_label("opencode", Service::Other), "OpenCode");
        assert_eq!(provider_label("claudeAgent", Service::Claude), "Claude");
        assert_eq!(provider_driver(r#"{"instanceId":"work_claude","driver":"claudeAgent"}"#), Some(("work_claude".into(), "claudeAgent".into())));
        assert_eq!(provider_driver(r#"{"instanceId":"","driver":"codex"}"#), None);
    }
    #[test]
    fn summary_always_lists_four_services_and_respects_recency() {
        let now = 100_000;
        let list = agents(
            &[
                Row { provider: "claudeAgent".into(), updated_at: now - 10, ..row("c1", "running") },
                Row { provider: "claudeAgent".into(), request: "user_input".into(), updated_at: now - 5, ..row("c2", "running") },
                Row { provider: "codex".into(), updated_at: now - 60, ..row("o1", "failed") },
                Row { provider: "antigravity".into(), updated_at: now - 4000, ..row("g1", "failed") },
                Row { provider: "copilot".into(), updated_at: now - 120, ..row("p1", "completed") },
                Row { provider: "cursor".into(), updated_at: now - 5, ..row("u1", "running") },
            ],
            Maker::T3,
        );
        let sum = summary(&list, now);
        assert_eq!(sum.len(), 5);
        assert_eq!((sum[0].service, sum[0].phase, sum[0].working, sum[0].waiting), (Service::Claude, Phase::Question, 1, 1));
        assert_eq!((sum[1].service, sum[1].phase, sum[1].failed), (Service::OpenAi, Phase::Failed, 1));
        assert_eq!((sum[2].service, sum[2].phase, sum[2].failed), (Service::Gemini, Phase::Idle, 0), "an old failure does not stay red");
        assert_eq!((sum[3].service, sum[3].phase, sum[3].done), (Service::Copilot, Phase::Done, 1));
        assert_eq!((sum[4].service, sum[4].label.as_str(), sum[4].working), (Service::Other, "Cursor", 1));
        let claude_rows = visible_for(&list, &sum[0], now);
        assert_eq!(claude_rows.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["c2", "c1"]);
    }
    #[test]
    fn codex_receipts_override_both_age_windows_only_for_finished_tasks() {
        let now = PANEL_RECENT * 3;
        let mut a = codex_session(r#"{"type":"event_msg","payload":{"type":"task_complete"}}"#, "id", 1, now, 42).unwrap();
        let visible = |a: &Agent| {
            let rows = std::slice::from_ref(a);
            let service = summary(rows, now).into_iter().find(|s| s.service == Service::OpenAi).unwrap();
            (service.done, service.active(), visible_for(rows, &service, now).len())
        };
        assert_eq!(visible(&a), (0, 0, 0));
        a.unread = Some(true);
        assert!(a.unread_completion());
        assert_eq!(visible(&a), (1, 0, 1));
        a.updated_at = now - 1;
        a.unread = Some(false);
        assert_eq!(visible(&a), (0, 0, 0));
        a.unread = None;
        assert_eq!(visible(&a), (1, 0, 1), "no receipt keeps the old recent-results behavior");
        for phase in [Phase::Working, Phase::Approval, Phase::Question] {
            a.phase = phase;
            for unread in [false, true] {
                a.unread = Some(unread);
                assert!(!a.unread_completion());
                assert_eq!(visible(&a), (0, 1, 1));
            }
        }
    }

    #[test]
    fn duplicate_editor_rows_keep_the_codex_read_receipt() {
        let mut desktop = codex_session(r#"{"type":"event_msg","payload":{"type":"task_complete"}}"#, "id", 100, 101, 42).unwrap();
        let mut editor = desktop.clone();
        editor.source = Source::Standalone { tool: "VS Code".into(), pid: 3, codex: false };
        desktop.unread = Some(true);
        for sessions in [vec![editor.clone(), desktop.clone()], vec![desktop, editor]] {
            let rows = merge(vec![], sessions, &HashSet::new());
            assert_eq!(rows.len(), 1);
            assert!(rows[0].unread_completion());
            assert_eq!(rows[0].source_name(), "Codex");
        }
    }

    #[test]
    fn codex_titles_follow_renames_and_leave_unknown_sessions_alone() {
        let session = |id| codex_session(r#"{"type":"event_msg","payload":{"type":"task_started"}}"#, id, 100, 101, 2).unwrap();
        let mut rows = [session("one"), session("two")];
        let fallback = rows[1].title.clone();
        apply_codex_titles(
            &mut rows,
            r#"{"id":"one","thread_name":"Old title"}
{"id":"one","thread_name":"New title"}
{"partial":"#,
        );
        assert_eq!(rows[0].title, "New title");
        assert_eq!(rows[1].title, fallback);
    }

    #[test]
    fn resumed_codex_rollouts_link_to_the_conversation_even_without_a_header() {
        let id = "12345678-2222-3333-4444-000000000001";
        let stem = format!("rollout-2026-12-29T12-00-00-{id}_12345678-2222-3333-4444-000000000002");
        let a = codex_session(r#"{"type":"event_msg","payload":{"type":"task_started"}}"#, &stem, 100, 101, 42).unwrap();
        assert_eq!(a.id, id);
        assert_eq!(crate::toast::codex_url(&a.id), Some(format!("codex://threads/{id}")));
        assert_eq!(codex_rollout_id(&format!("{stem}_invalid")), None);
        assert_eq!(codex_rollout_id("rollout-Ж12345678-2222-3333-4444-000000000001"), None);
    }

    #[test]
    fn codex_prompts_follow_their_own_result_and_turn() {
        let phase = |s: &str| codex_session(s, "one", 100, 105, 10).unwrap().phase;
        let approval = r#"{"type":"event_msg","payload":{"type":"exec_approval_request","call_id":"a"}}"#;
        let ask = r#"{"type":"response_item","payload":{"type":"function_call","name":"request_user_input","call_id":"q"}}"#;
        let started = r#"{"type":"event_msg","payload":{"type":"exec_command_begin","call_id":"a"}}"#;
        let answer = r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"q"}}"#;
        assert_eq!(phase(approval), Phase::Approval);
        assert_eq!(phase(ask), Phase::Question);
        assert_eq!(phase(&format!("{approval}\n{ask}\n{answer}")), Phase::Approval);
        assert_eq!(phase(&format!("{ask}\n{approval}\n{started}")), Phase::Question);
        assert_eq!(phase(&format!("{ask}\n{approval}\n{started}\n{answer}")), Phase::Working);
        for (event, expected) in [("turn_aborted", Phase::Idle), ("task_complete", Phase::Done), ("task_started", Phase::Working)] {
            assert_eq!(phase(&format!("{ask}\n{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"{event}\"}}}}")), expected);
        }
        let escalated = r#"{"type":"response_item","payload":{"type":"function_call","name":"exec_command","arguments":"{\"sandbox_permissions\":\"require_escalated\"}"}}"#;
        assert_eq!(phase(escalated), Phase::Working, "an automatic review is not a request to the user");
    }

    #[test]
    fn codex_async_delivery_is_not_an_answer() {
        let ask = r#"{"type":"response_item","payload":{"type":"function_call","name":"request_user_input_async","call_id":"q"}}
{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","questions":[{"title":"Which?","options":["A","B"]}]}}}
{"type":"response_item","payload":{"type":"function_call_output","call_id":"q","output":"{\"accepted\":true}"}}
{"type":"event_msg","payload":{"type":"token_count"}}"#;
        assert_eq!(codex_session(ask, "a", 100, 700, 42).unwrap().phase, Phase::Question);
        assert_eq!(codex_session(ask, "a", 100, 700, 0).unwrap().phase, Phase::Idle);
        let answer = r#"{"type":"response_item","payload":{"type":"message","role":"user"}}"#;
        assert_eq!(codex_session(&format!("{ask}\n{answer}"), "a", 100, 101, 42).unwrap().phase, Phase::Working);
        let approval = r#"{"type":"event_msg","payload":{"type":"apply_patch_approval_request","call_id":"p"}}"#;
        assert_eq!(codex_session(&format!("{ask}\n{approval}\n{answer}"), "a", 100, 101, 42).unwrap().phase, Phase::Approval);
    }

    #[test]
    fn cli_prompts_ignore_unrelated_tool_results() {
        let claude = |s: &str| claude_session(s, "c", "", 100, 101, 1).unwrap().phase;
        let ask = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"q","name":"AskUserQuestion"}],"stop_reason":"tool_use"}}
{"type":"progress"}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"other"}]}}"#;
        assert_eq!(claude(ask), Phase::Question);
        assert_eq!(claude(&ask.replace("AskUserQuestion", "ExitPlanMode")), Phase::Approval);
        assert_eq!(claude(&ask.replace("other", "q")), Phase::Working);
        let copilot = |s: &str| copilot_session(s, "", "c", 100, 101, 1).unwrap().phase;
        let asks = r#"{"type":"permission.requested","data":{"requestId":"p"}}
{"type":"tool.execution_start","data":{"toolCallId":"q","toolName":"ask_user"}}"#;
        let yes = r#"{"type":"permission.completed","data":{"requestId":"p"}}"#;
        let reply = r#"{"type":"tool.execution_complete","data":{"toolCallId":"q"}}"#;
        assert_eq!(copilot(asks), Phase::Approval);
        assert_eq!(copilot(&format!("{asks}\n{yes}")), Phase::Question);
        assert_eq!(copilot(&format!("{asks}\n{yes}\n{reply}")), Phase::Working);
    }

    #[test]
    fn parses_standalone_sessions_and_deduplicates_t3_code() {
        let now = 1_700_000_100;
        let codex_t3 = r#"{"type":"session_meta","payload":{"id":"s1","cwd":"T:\\proj","originator":"t3code"}}
{"type":"event_msg","payload":{"type":"task_started"}}"#;
        assert!(codex_session(codex_t3, "f", now - 5, now, 123).is_none(), "T3 Code sessions are skipped");

        let codex_cli = r#"{"type":"session_meta","payload":{"id":"s2","cwd":"T:\\Projects\\smooth","originator":"codex_cli_rs"}}
{"type":"event_msg","payload":{"type":"user_message","message":"Fix the bar layout"}}
{"type":"event_msg","payload":{"type":"task_started"}}"#;
        let c = codex_session(codex_cli, "f", now - 5, now, 456).unwrap();
        assert_eq!((c.service, c.phase, c.project.as_str(), c.title.as_str()), (Service::OpenAi, Phase::Working, "smooth", "Fix the bar layout"));
        // Stale session with no live process falls back to Idle.
        assert_eq!(codex_session(codex_cli, "f", now - 500, now, 0).unwrap().phase, Phase::Idle);

        let claude_log = r#"{"sessionId":"cl-1","cwd":"T:\\Projects\\app","type":"user","message":{"role":"user","content":"Add dark mode"}}
{"sessionId":"cl-1","type":"assistant","message":{"stop_reason":"end_turn"}}"#;
        let cl = claude_session(claude_log, "f", "", now - 10, now, 0).unwrap();
        assert_eq!((cl.service, cl.phase, cl.project.as_str(), cl.title.as_str()), (Service::Claude, Phase::Done, "app", "Add dark mode"));

        let copilot_log = r#"{"type":"user.message","data":{"content":"Write unit tests"}}
{"type":"permission.request","data":{}}"#;
        let cp = copilot_session(copilot_log, "cwd: C:\\work\\api\n", "cp-1", now - 2, now, 789).unwrap();
        assert_eq!((cp.service, cp.phase, cp.project.as_str(), cp.title.as_str()), (Service::Copilot, Phase::Approval, "api", "Write unit tests"));

        let gemini_log = r#"{"sessionId":"gm-1","messages":[{"role":"user","parts":[{"text":"Explain Rust lifetimes"}]}]}"#;
        let gm = gemini_session(gemini_log, "f", "demo", now - 3, now, 321).unwrap();
        assert_eq!((gm.service, gm.phase, gm.project.as_str(), gm.title.as_str()), (Service::Gemini, Phase::Working, "demo", "Explain Rust lifetimes"));

        let t3 = agents(&[Row { provider: "claudeAgent".into(), session_id: "cl-1".into(), ..row("t3-1", "running") }], Maker::T3);
        let merged = merge(t3, vec![cl, c], &HashSet::from(["cl-1".into()]));
        assert_eq!(merged.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["t3-1", "s2"]);
    }
    #[test]
    fn extracts_previews_from_requests_and_markdown() {
        assert_eq!(short_preview("## Done\n**Fixed** `bar.rs` layout cleanly.\n"), "Done Fixed bar.rs layout cleanly.");
        assert_eq!(request_preview(r#"{"questions":[{"question":"Deploy to staging now?"}]}"#), "Deploy to staging now?");
        assert_eq!(request_preview(r#"{"command":"cargo test --workspace"}"#), "cargo test --workspace");
        let list = agents(
            &[Row {
                provider: "claudeAgent".into(),
                request: "user_input".into(),
                request_payload: r#"{"question":"Keep the sidebar compact?"}"#.into(),
                preview: "Earlier reply".into(),
                ..row("q1", "running")
            }],
            Maker::T3,
        );
        assert_eq!(list[0].detail, "Keep the sidebar compact?");
    }
    #[test]
    fn parses_iso_timestamps() {
        assert_eq!(parse_timestamp("1970-01-02T00:00:10.500Z"), DAY + 10);
        assert_eq!(parse_timestamp("1970-01-02 00:00:10.500+00:00"), DAY + 10);
        assert_eq!(parse_timestamp("1970-01-01T02:00:00+02:00"), 0);
        assert_eq!(parse_timestamp("not-a-date"), 0);
    }
    #[test]
    fn detects_active_vscode_codex_copilot_claude_and_antigravity_sessions() {
        let now = 1_798_312_500;
        // Long Codex turn inside VS Code where `task_started` scrolled past the tail slice.
        let long_codex = r#"{"type":"session_meta","payload":{"id":"cx-1","cwd":"T:\\Projects\\app","originator":"vscode_agent_host"}}
{"type":"event_msg","payload":{"type":"task_complete"}}
{"type":"response_item","payload":{"type":"custom_tool_call"}}
{"type":"event_msg","payload":{"type":"token_count"}}"#;
        let cx = codex_session(long_codex, "f", now - 4, now, 999).unwrap();
        assert_eq!((cx.service, cx.phase, cx.source_name()), (Service::OpenAi, Phase::Working, "VS Code"));
        // Even if session_meta is absent, rollout filenames normalize to their trailing UUID.
        let cx_fallback = codex_session(r#"{"type":"event_msg","payload":{"type":"task_started"}}"#, "rollout-2026-12-26T12-34-44-01a2b36b-5082-7363-9d36-5ee459327550", now - 2, now, 999).unwrap();
        assert_eq!(cx_fallback.id, "01a2b36b-5082-7363-9d36-5ee459327550");

        // VS Code ChatSessionStore.index covering Codex (live session.db), Copilot (NeedsInput), Claude (Complete).
        let idx = format!(
            r#"{{"entries":{{
              "a":{{"sessionId":"agent-host-codex:/vs-1","title":"Refactor bar","lastMessageDate":{},"lastResponseState":2,"isEmpty":false,"inputState":{{"selectedModel":{{"identifier":"agent-host-codex:gpt","metadata":{{"vendor":"agent-host-codex"}}}}}}}},
              "b":{{"sessionId":"agent-host-copilotcli:/vs-2","title":"Fix tests","lastMessageDate":{},"lastResponseState":4,"isEmpty":false,"inputState":{{"selectedModel":{{"identifier":"agent-host-copilotcli:auto","metadata":{{"vendor":"agent-host-copilotcli"}}}}}}}},
              "c":{{"sessionId":"agent-host-claude:/vs-3","title":"Review PR","lastMessageDate":{},"lastResponseState":1,"isEmpty":false,"inputState":{{"selectedModel":{{"identifier":"agent-host-claude:sonnet","metadata":{{"vendor":"agent-host-claude"}}}}}}}},
              "d":{{"sessionId":"local-1","title":"","lastMessageDate":{},"lastResponseState":1,"isEmpty":true}}
            }}}}"#,
            (now - 200) * 1000,
            (now - 30) * 1000,
            (now - 60) * 1000,
            (now - 10) * 1000,
        );
        let aliases = std::collections::HashMap::from([("vs-1".to_string(), "cx-1".to_string())]);
        let live = std::collections::HashMap::from([("vs-1".to_string(), now - 3)]);
        let vs = vscode_chat_index(&idx, "smooth", now, 1234, &aliases, &live);
        assert_eq!(vs.len(), 3);
        let find = |id: &str| vs.iter().find(|a| a.id == id).unwrap();
        assert_eq!((find("cx-1").service, find("cx-1").phase, find("cx-1").title.as_str()), (Service::OpenAi, Phase::Working, "Refactor bar"));
        assert_eq!((find("vs-2").service, find("vs-2").phase), (Service::Copilot, Phase::Question));
        assert_eq!((find("vs-3").service, find("vs-3").phase), (Service::Claude, Phase::Done));

        // Merging VS Code entry + Codex rollout deduplicates on canonical id `cx-1` and keeps title + Working.
        // Merging a Claude SDK rollout (`Working`) with its aliased VS Code entry (`Done`) upgrades source to VS Code.
        let cl_working = claude_session(r#"{"sessionId":"cl-sdk","cwd":"T:\\Projects\\smooth","type":"user","message":{"role":"user","content":"Check PR"}}"#, "cl-sdk", "", now - 5, now, 0).unwrap();
        let aliases2 = std::collections::HashMap::from([("vs-1".to_string(), "cx-1".to_string()), ("vs-3".to_string(), "cl-sdk".to_string())]);
        let vs2 = vscode_chat_index(&idx, "smooth", now, 1234, &aliases2, &live);
        let merged = merge(vec![], [vec![cx, cl_working], vs2].concat(), &HashSet::new());
        assert_eq!(merged.iter().filter(|a| a.id == "cx-1").count(), 1);
        assert_eq!(merged.iter().find(|a| a.id == "cx-1").unwrap().title, "Refactor bar");
        let cl_merged = merged.iter().find(|a| a.id == "cl-sdk").unwrap();
        assert_eq!((cl_merged.phase, cl_merged.source_name()), (Phase::Working, "VS Code"));

        // Antigravity row from conversation_summaries.db.
        let ag = antigravity_agent(
            &AntigravityRow {
                id: "ag-1".into(),
                title: "Build widget".into(),
                workspace_uris: r#"["file:///t%3A/Projects/git/smooth"]"#.into(),
                status: "CASCADE_RUN_STATUS_RUNNING".into(),
                updated_at: now - 5,
                not_fully_idle: true,
                has_waiting_steps: false,
            },
            now,
            555,
            "VS Code",
        )
        .unwrap();
        assert_eq!((ag.service, ag.phase, ag.project.as_str(), ag.source_name()), (Service::Gemini, Phase::Working, "smooth", "VS Code"));
    }
}
