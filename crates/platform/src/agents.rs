//! Coding agents on this computer: T3 Code's local database and standalone CLI sessions. Nothing is written there.
use crate::sqlite::Db;
use crate::util::{now, process_path, text as wide};
use crate::wins::Win;
use smooth_core::agents::{self, Agent, AntigravityRow, Phase, Row, Service, Source, PANEL_RECENT};
use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;

use crate::util::{read as text, reg_text, system, utf16};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

mod live;
mod reviews;
pub use live::Monitor;

/// The folder of T3 Code.
pub fn root() -> Option<PathBuf> {
    std::env::var_os("T3CODE_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".t3")))
}
fn database(root: &Path) -> PathBuf {
    root.join(r"userdata\statev2.sqlite")
}

/// Changes whenever something was written, and costs next to nothing to ask for. `None` when T3 Code has
/// not been used on this computer.
pub fn stamp(root: &Path) -> Option<(u64, SystemTime)> {
    let db = database(root);
    // New entries go to a second file first, which is not there while the program is closed. The time
    // in the folder lags behind, only an open file tells the real one.
    let m = File::open(db.with_extension("sqlite-wal")).or_else(|_| File::open(&db)).ok()?.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Only what has moved in the last days, and of a conversation nothing but its title and provider.
const THREADS: &CStr = c"
SELECT t.thread_id, t.title,
  (SELECT p.title FROM projection_projects p WHERE p.project_id = t.project_id),
  CASE json_extract(t.payload_json, '$.lineage.relationshipToParent')
    WHEN 'subagent' THEN json_extract(t.payload_json, '$.lineage.parentThreadId') END,
  r.run_id, r.status,
  EXISTS (SELECT 1 FROM orchestration_v2_projection_runs q WHERE q.thread_id = t.thread_id AND q.status = 'queued'),
  (SELECT q.kind FROM orchestration_v2_projection_runtime_requests q
    WHERE q.thread_id = t.thread_id AND q.status = 'pending' ORDER BY q.created_at DESC LIMIT 1),
  (SELECT q.payload_json FROM orchestration_v2_projection_runtime_requests q
    WHERE q.thread_id = t.thread_id AND q.status = 'pending' ORDER BY q.created_at DESC LIMIT 1),
  (SELECT SUBSTR(json_extract(m.payload_json, '$.text'), 1, 280) FROM orchestration_v2_projection_messages m
    WHERE m.thread_id = t.thread_id AND m.role = 'assistant'
      AND LENGTH(TRIM(COALESCE(json_extract(m.payload_json, '$.text'), ''))) > 0
    ORDER BY m.created_at DESC LIMIT 1),
  (SELECT json_extract(p.payload_json, '$.pendingBackgroundTasks') FROM orchestration_v2_projection_provider_threads p
    WHERE p.provider_thread_id = t.active_provider_thread_id),
  COALESCE(r.provider, t.default_provider),
  t.updated_at,
  (SELECT COALESCE(
      json_extract(p.payload_json, '$.resumeCursor.sessionId'),
      json_extract(p.payload_json, '$.resumeCursor.threadId'),
      p.provider_session_id
    ) FROM orchestration_v2_projection_provider_threads p
    WHERE p.provider_thread_id = t.active_provider_thread_id)
FROM orchestration_v2_projection_threads t
LEFT JOIN orchestration_v2_projection_runs r ON r.run_id = (
  SELECT l.run_id FROM orchestration_v2_projection_runs l
  WHERE l.thread_id = t.thread_id AND l.status <> 'queued' ORDER BY l.ordinal DESC LIMIT 1)
WHERE t.updated_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || ?1 || ' days')
  AND t.archived_at IS NULL AND t.deleted_at IS NULL";

/// Map T3 Code custom provider `instanceId`s to their driver slug, from its cached provider files.
fn provider_drivers(root: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(entries) = std::fs::read_dir(root.join("caches")) else { return map };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        if let Some((id, driver)) = agents::provider_driver(&text) {
            map.insert(id, driver);
        }
    }
    map
}

/// `None` when there is no such database, or one of a version this does not understand.
pub fn read(root: &Path) -> Option<Vec<Row>> {
    let drivers = provider_drivers(root);
    let rows = Db::open(&database(root))?.rows(THREADS, 2)?;
    let row = |v: Vec<String>| {
        let [id, title, project, parent, run, status, queued, request, request_payload, preview, background, provider, updated, session_id] = <[String; 14]>::try_from(v).ok()?;
        let provider = drivers.get(&provider).cloned().unwrap_or(provider);
        Some(Row { id, title, project, parent, run, status, queued: queued == "1", request, request_payload, preview, background, provider, updated_at: agents::parse_timestamp(&updated), session_id })
    };
    rows.into_iter().map(row).collect()
}

/// The address that shows a thread in T3 Code.
pub fn link(root: &Path, thread: &str) -> Option<String> {
    let env = text(root.join(r"userdata\environment-id"))?;
    let e = smooth_core::search::encode;
    Some(format!("t3code://threads/{}/{}", e(env.trim()), e(thread)))
}

struct Proc {
    pid: u32,
    parent: u32,
    name: String,
}

fn processes() -> Vec<Proc> {
    let mut out = Vec::with_capacity(256);
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            out.push(Proc { pid: e.th32ProcessID, parent: e.th32ParentProcessID, name: wide(&e.szExeFile).to_ascii_lowercase() });
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    out
}

/// Walk the process tree upward to find the top-level window hosting a CLI process (e.g. Windows Terminal or VS Code).
pub fn window_for_pid(pid: u32, wins: &[Win]) -> Option<isize> {
    if pid == 0 {
        return None;
    }
    let procs = processes();
    let parents: HashMap<u32, u32> = procs.iter().map(|p| (p.pid, p.parent)).collect();
    let mut cur = pid;
    for _ in 0..16 {
        if let Some(w) = wins.iter().find(|w| w.pid == cur) {
            return Some(w.hwnd);
        }
        let Some(&next) = parents.get(&cur) else { break };
        if next == 0 || next == cur {
            break;
        }
        cur = next;
    }
    None
}

#[derive(Default)]
struct LivePids {
    claude: u32,
    claude_vscode: bool,
    codex: u32,
    gemini: u32,
    copilot: u32,
    code: u32,
    antigravity_app: u32,
    antigravity_vscode: u32,
}

/// Find non-T3-Code standalone and IDE agent process IDs so active sessions know their host is alive and clickable.
fn live_standalone_pids() -> LivePids {
    let procs = processes();
    let parents: HashMap<u32, u32> = procs.iter().map(|p| (p.pid, p.parent)).collect();
    let mut t3_roots: HashSet<u32> = HashSet::new();
    let mut code_pids: HashSet<u32> = HashSet::new();
    for p in &procs {
        if p.name.starts_with("t3 code") || p.name == "t3.exe" || p.name == "t3-resource-monitor.exe" {
            t3_roots.insert(p.pid);
        } else if p.name == "code.exe" || p.name == "code - insiders.exe" {
            code_pids.insert(p.pid);
        }
    }
    let has_ancestor = |pid: u32, set: &HashSet<u32>| -> bool {
        let mut cur = pid;
        for _ in 0..24 {
            if set.contains(&cur) {
                return true;
            }
            let Some(&next) = parents.get(&cur) else { break };
            if next == 0 || next == cur {
                break;
            }
            cur = next;
        }
        false
    };
    let mut live = LivePids::default();
    // Pick the top-level VS Code browser process (one whose parent is not Code.exe) so window_for_pid hits directly.
    for p in &procs {
        if code_pids.contains(&p.pid) && !code_pids.contains(&p.parent) {
            live.code = p.pid;
            break;
        }
    }
    if live.code == 0 {
        if let Some(&pid) = code_pids.iter().next() {
            live.code = pid;
        }
    }
    for p in &procs {
        if has_ancestor(p.pid, &t3_roots) {
            continue;
        }
        match p.name.as_str() {
            "claude.exe" => {
                // Skip Claude Desktop Electron helper processes; prefer the CLI or VS Code extension binary.
                let path = process_path(p.pid).unwrap_or_default().to_ascii_lowercase();
                if !path.contains("anthropicclaude") && !path.contains(r"\.t3\") {
                    let in_vscode = path.contains(r"\.vscode\");
                    if live.claude == 0 || !in_vscode {
                        live.claude = p.pid;
                        live.claude_vscode = in_vscode;
                    }
                }
            }
            "codex.exe" => {
                let path = process_path(p.pid).unwrap_or_default().to_ascii_lowercase();
                if !path.contains(r"\.t3\") {
                    // Prefer a terminal Codex CLI process over an idle VS Code helper daemon.
                    let ide_daemon = path.contains(r"\.vscode\") || path.contains(r"\sdk-cache\");
                    if live.codex == 0 || !ide_daemon {
                        live.codex = p.pid;
                    }
                }
            }
            "copilot.exe" | "copilot-runtime.exe" => {
                let path = process_path(p.pid).unwrap_or_default().to_ascii_lowercase();
                if !path.contains(r"\.t3\") && (live.copilot == 0 || p.name == "copilot.exe") {
                    live.copilot = p.pid;
                }
            }
            "gemini.exe" if live.gemini == 0 => {
                let path = process_path(p.pid).unwrap_or_default().to_ascii_lowercase();
                if !path.contains(r"\.t3\") {
                    live.gemini = p.pid;
                }
            }
            "antigravity.exe" if live.antigravity_app == 0 => {
                live.antigravity_app = p.pid;
            }
            "agy.exe" => {
                if has_ancestor(p.pid, &code_pids) {
                    if live.antigravity_vscode == 0 {
                        live.antigravity_vscode = p.pid;
                    }
                } else if live.antigravity_app == 0 {
                    live.antigravity_app = p.pid;
                }
            }
            _ => {}
        }
    }
    live
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

fn mtime_secs(p: &Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

/// Read the beginning and tail of a log file so large transcripts stay cheap to inspect.
/// Always keeps complete initial lines (up to 256 KiB) so large `session_meta` headers parse intact.
fn read_head_and_tail(path: &Path, head_bytes: usize, tail_bytes: usize) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len() as usize;
    let max_head = head_bytes.max(256 << 10);
    if len <= head_bytes + tail_bytes {
        let mut buf = Vec::with_capacity(len);
        f.read_to_end(&mut buf).ok()?;
        return Some(String::from_utf8_lossy(&buf).into_owned());
    }
    let read_len = len.min(max_head);
    let mut head = vec![0u8; read_len];
    f.read_exact(&mut head).ok()?;
    // Keep at least the full first line (plus any additional complete lines up to `head_bytes`).
    let cut = match head.iter().position(|&b| b == b'\n') {
        Some(first_nl) if first_nl >= head_bytes => first_nl + 1,
        Some(_) => head[..head_bytes].iter().rposition(|&b| b == b'\n').map_or(head_bytes, |p| p + 1),
        None => head.len(),
    };
    head.truncate(cut);
    let mut out = String::from_utf8_lossy(&head).into_owned();
    let tail_start = len.saturating_sub(tail_bytes).max(cut);
    if tail_start < len {
        f.seek(SeekFrom::Start(tail_start as u64)).ok()?;
        let mut tail = Vec::with_capacity(len - tail_start);
        f.read_to_end(&mut tail).ok()?;
        if !out.ends_with('\n') {
            out.push('\n');
        }
        let tail_str = String::from_utf8_lossy(&tail);
        // Skip any partial first line when seeking into the middle of the file.
        let rest = if tail_start > cut { tail_str.split_once('\n').map_or(tail_str.as_ref(), |(_, r)| r) } else { tail_str.as_ref() };
        out.push_str(rest);
    }
    Some(out)
}

pub fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(|| Some(home_dir()?.join(".codex")))
}

pub fn codex_index() -> Option<String> {
    let path = codex_home()?.join("session_index.jsonl");
    if path.metadata().ok()?.len() > 16 << 20 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn claude_home() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(|| Some(home_dir()?.join(".claude")))
}

/// Scan recent standalone and IDE sessions across Claude Code, Codex, Copilot, Gemini, VS Code, and Antigravity.
fn other_sessions(skip_sessions: &HashSet<String>, copilot: bool, pids: &LivePids) -> Vec<Agent> {
    let ts = now();
    let cutoff = ts - PANEL_RECENT;
    let mut out = Vec::new();
    out.extend(scan_claude(cutoff, ts, pids, skip_sessions));
    if copilot {
        out.extend(scan_copilot(cutoff, ts, pids.copilot, skip_sessions));
    }
    out.extend(scan_gemini(cutoff, ts, pids.gemini, skip_sessions));
    out.extend(scan_vscode(cutoff, ts, pids.code, skip_sessions));
    out.extend(scan_antigravity(cutoff, ts, pids, skip_sessions));
    out
}

fn scan_claude(cutoff: i64, ts: i64, pids: &LivePids, skip: &HashSet<String>) -> Vec<Agent> {
    let Some(root) = claude_home().map(|d| d.join("projects")) else { return vec![] };
    let Ok(projects) = std::fs::read_dir(root) else { return vec![] };
    let mut files: Vec<(i64, PathBuf)> = Vec::new();
    for dir in projects.flatten() {
        let p = dir.path();
        if !p.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&p) else { continue };
        for e in entries.flatten() {
            let f = e.path();
            if f.extension().is_none_or(|ext| ext != "jsonl") {
                continue;
            }
            if let Some(m) = mtime_secs(&f) {
                if m >= cutoff {
                    files.push((m, f));
                }
            }
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.truncate(6);
    files
        .into_iter()
        .filter_map(|(m, f)| {
            let fallback_id = f.file_stem()?.to_string_lossy().into_owned();
            if skip.contains(&fallback_id) {
                return None;
            }
            let text = read_head_and_tail(&f, 8 << 10, 64 << 10)?;
            let mut a = agents::claude_session(&text, &fallback_id, "", m, ts, pids.claude)?;
            if pids.claude_vscode {
                a.source = Source::Standalone { tool: "VS Code".into(), pid: if pids.code != 0 { pids.code } else { pids.claude }, codex: false };
            }
            Some(a)
        })
        .collect()
}

// An open rollout can retain yesterday's modification time on Windows. The desktop
// index advances with each turn, even for a chat created outside the last few days.
const CODEX_RECENT: &CStr = c"SELECT id, rollout_path, updated_at FROM threads
    WHERE archived = 0 AND updated_at >= ?1 ORDER BY updated_at DESC LIMIT 12";

// Desktop read receipts belong to conversations, independently of Windows toasts.
// Check the date and small set of unread ids before loading titles and paths
// for thousands of old threads. Keep unread results of any age.
const CODEX_THREADS: &CStr = c"
    SELECT t.id, t.rollout_path, t.updated_at,
           CASE WHEN r.thread_id IS NOT NULL THEN r.first_unread_turn IS NOT NULL END,
           substr(t.title, 1, 160), t.cwd
    FROM threads t LEFT JOIN thread_read_receipts r ON r.thread_id = t.id
    WHERE (t.updated_at >= ?1 OR t.id IN (SELECT thread_id FROM thread_read_receipts WHERE first_unread_turn IS NOT NULL))
      AND NOT t.archived AND (t.thread_source IS NULL OR t.thread_source = 'user')
    ORDER BY t.updated_at DESC";
const CODEX_TURN: &CStr = c"SELECT status, started_at FROM thread_turns WHERE thread_id = ?1 ORDER BY rollout_ordinal DESC LIMIT 1";
const CODEX_CURSOR: &CStr = c"SELECT next_rollout_byte_offset FROM thread_history_projection_state WHERE thread_id = ?1";

// An async question can scroll out of the rollout tail while other tools keep
// running. Only a later user message in the same turn answers it.
const CODEX_INPUT: &CStr = c"
    SELECT item_type FROM thread_items
    WHERE thread_id = ?1 AND turn_id = (SELECT turn_id FROM thread_turns WHERE thread_id = ?1 ORDER BY rollout_ordinal DESC LIMIT 1)
      AND (item_type = 'userMessage' OR (item_type = 'agentMessage' AND json_array_length(item_json, '$.questions') > 0))
    ORDER BY rollout_ordinal DESC LIMIT 1";

fn indexed_rollout(root: &Path, id: &str, path: &str) -> Option<PathBuf> {
    let path = Path::new(path.strip_prefix(r"\\?\").unwrap_or(path));
    let relative = path.strip_prefix(root).ok()?;
    let mut parts = relative.components();
    for len in [4, 2, 2] {
        let part = parts.next()?.as_os_str().to_str()?;
        if part.len() != len || !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
    }
    let name = parts.next()?.as_os_str().to_str()?;
    let stem = name.strip_suffix(".jsonl")?;
    if parts.next().is_some() || !stem.starts_with("rollout-") || stem.contains(':') {
        return None;
    }
    if stem.contains('_') {
        if agents::codex_rollout_id(stem)? != id {
            return None;
        }
    } else if !stem.ends_with(&format!("-{id}")) {
        return None;
    }
    Some(root.join(relative))
}

/// After a resume the history may still describe the previous file's last
/// (often interrupted) turn. Only trust it when it has reached this file.
fn resumed_without_history(file: &Path, id: &str, history: Option<&Db>) -> bool {
    if !file.file_stem().is_some_and(|s| s.to_string_lossy().contains('_')) {
        return false;
    }
    let Ok(meta) = file.metadata() else { return false };
    let cursor = history.and_then(|db| db.rows_text(CODEX_CURSOR, id)?.pop()?.pop()?.parse::<u64>().ok());
    cursor != Some(meta.len())
}

fn recent_codex(root: &Path, cutoff: i64) -> Vec<(i64, PathBuf)> {
    let db = root.parent().map(|home| home.join("state_5.sqlite")).and_then(|path| Db::open(&path));
    if let Some(rows) = db.and_then(|db| db.rows(CODEX_RECENT, cutoff)) {
        let indexed: Vec<_> = rows
            .into_iter()
            .filter_map(|row| {
                let [id, path, updated] = row.as_slice() else { return None };
                let path = indexed_rollout(root, id, path)?;
                path.is_file().then_some((updated.parse().ok()?, path))
            })
            .collect();
        if !indexed.is_empty() {
            return indexed;
        }
    }
    // Older versions and standalone clients can have only the filesystem index.
    let newest = |p: &Path| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        v.reverse();
        v
    };
    let days = newest(root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(3));
    let mut files: Vec<(i64, PathBuf)> =
        days.take(4).flat_map(|d| newest(&d)).filter(|f| f.extension().is_some_and(|e| e == "jsonl")).filter_map(|f| Some((mtime_secs(&f)?, f))).filter(|(m, _)| *m >= cutoff).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.truncate(6);
    files
}

fn codex_rollout(path: &Path, fallback_id: &str, updated: i64, ts: i64, pid: u32) -> Option<Agent> {
    let text = read_head_and_tail(path, 12 << 10, 64 << 10)?;
    agents::codex_session(&text, fallback_id, updated, ts, pid)
}

fn desktop_codex(root: &Path, cutoff: i64, ts: i64, pid: u32, skip: &HashSet<String>) -> Option<Vec<Agent>> {
    let home = root.parent()?;
    let state = Db::open(&home.join("state_5.sqlite"))?;
    let history = Db::open(&home.join("thread_history_1.sqlite"));
    desktop_threads(root, &state, history.as_ref(), cutoff, ts, pid, skip)
}

fn desktop_threads(root: &Path, state: &Db, history: Option<&Db>, cutoff: i64, ts: i64, pid: u32, skip: &HashSet<String>) -> Option<Vec<Agent>> {
    let threads = state.rows(CODEX_THREADS, cutoff)?;
    let reviews = std::cell::OnceCell::new();
    let mut list = Vec::new();
    for row in threads {
        let [id, path, updated, receipt, title, cwd] = row.as_slice() else { continue };
        let Ok(updated_at) = updated.parse() else { continue };
        if skip.contains(id) {
            continue;
        }
        let unread = match receipt.as_str() {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        };
        // Paginated chats can lack a local rollout. Check the last turn, since
        // an older unread response can coexist with a new run in the same chat.
        let file = indexed_rollout(root, id, path);
        let resumed = file.as_deref().is_some_and(|path| resumed_without_history(path, id, history));
        let turn = history.filter(|_| !resumed).and_then(|db| db.rows_text(CODEX_TURN, id)?.pop());
        let (status, start) = match turn.as_deref() {
            Some([status, start]) => (Some(status.as_str()), start.parse::<i64>().ok()),
            _ => (None, None),
        };
        let phase = match status {
            Some("completed") if unread.is_some() => Some(Phase::Done),
            Some("inProgress") if pid != 0 && updated_at >= cutoff => {
                let prompts = reviews.get_or_init(|| reviews::pending(cutoff, ts));
                if let Some((_, phase)) = prompts.get(id).filter(|(at, _)| start.is_some_and(|s| *at >= s)) {
                    Some(*phase)
                } else {
                    let last = history.and_then(|db| db.rows_text(CODEX_INPUT, id)?.pop()?.pop());
                    (last.as_deref() == Some("agentMessage")).then_some(Phase::Question)
                }
            }
            _ => None,
        };
        if let Some(phase) = phase {
            list.push(Agent {
                id: id.clone(),
                title: agents::short_title(title),
                project: agents::path_name(cwd),
                detail: String::new(),
                run: String::new(),
                phase,
                unread,
                service: Service::OpenAi,
                provider: Service::OpenAi.name().into(),
                within: vec![],
                source: Source::Standalone { tool: "Codex".into(), pid, codex: true },
                updated_at,
            });
            continue;
        }
        let Some(file) = file else { continue };
        let Some(mut agent) = codex_rollout(&file, id, updated_at, ts, pid) else { continue };
        if &agent.id != id {
            continue;
        }
        if resumed {
            if !title.is_empty() {
                agent.title = agents::short_title(title);
            }
            if agent.phase.active() && pid != 0 && updated_at >= cutoff {
                if let Some((at, phase)) = reviews.get_or_init(|| reviews::pending(cutoff, ts)).get(id) {
                    // A request from a previous turn may still be in the Desktop log.
                    let since = state.rows_text(c"SELECT recency_at FROM threads WHERE id = ?1", id).and_then(|mut rows| rows.pop()?.pop()?.parse::<i64>().ok());
                    if since.is_none_or(|t| *at >= t) {
                        agent.phase = *phase;
                    }
                }
            }
        }
        // The rollout may still end with the previous result or an old prompt.
        agent.phase = match (status, agent.phase) {
            (Some("completed"), Phase::Question | Phase::Approval) => Phase::Done,
            (Some("failed"), Phase::Question | Phase::Approval | Phase::Done) => Phase::Failed,
            (Some("interrupted"), Phase::Question | Phase::Approval | Phase::Done) => Phase::Idle,
            (Some("inProgress"), Phase::Done) if ts.saturating_sub(updated_at) <= 300 => Phase::Working,
            (Some(s), Phase::Done) if s != "completed" => Phase::Idle,
            (_, phase) => phase,
        };
        agent.unread = unread;
        list.push(agent);
    }
    Some(list)
}

#[test]
fn resumed_codex_uses_the_current_rollout_until_history_catches_up() {
    use std::fs;
    let id = "12345678-2222-3333-4444-000000000001";
    let extra = "12345678-2222-3333-4444-000000000002";
    let root = std::env::temp_dir().join(format!("smooth-resumed-{}", std::process::id()));
    let dir = root.join(r"2026\12\29");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("rollout-2026-12-29T12-00-00-{id}_{extra}.jsonl"));
    let name = path.to_str().unwrap();
    assert_eq!(indexed_rollout(&root, id, name).as_ref(), Some(&path));
    assert!(indexed_rollout(&root, extra, name).is_none());
    assert!(indexed_rollout(&root, id, &name.replace(extra, "invalid")).is_none());
    assert!(indexed_rollout(&root, id, &name.replace("2026\\12", "2026\\..")).is_none());
    let db = Db::open(Path::new(":memory:")).unwrap();
    for sql in [
        c"CREATE TEMP TABLE threads(id, rollout_path, updated_at, title, cwd, archived, thread_source)",
        c"CREATE TEMP TABLE thread_read_receipts(thread_id, first_unread_turn)",
        c"CREATE TEMP TABLE thread_turns(thread_id, status, started_at, rollout_ordinal)",
        c"CREATE TEMP TABLE thread_history_projection_state(thread_id, next_rollout_byte_offset)",
    ] {
        db.rows(sql, 0).unwrap();
    }
    db.rows_text(c"INSERT INTO threads VALUES('12345678-2222-3333-4444-000000000001', ?1, 100, 'Resume', '', 0, 'user')", name).unwrap();
    db.rows_text(c"INSERT INTO thread_read_receipts VALUES(?1, 'new')", id).unwrap();
    db.rows_text(c"INSERT INTO thread_turns VALUES(?1, 'interrupted', 10, 1)", id).unwrap();
    db.rows_text(c"INSERT INTO thread_history_projection_state VALUES(?1, 12)", id).unwrap();
    let scan = || desktop_threads(&root, &db, Some(&db), 1, 101, 0, &HashSet::new()).unwrap();
    for (event, phase) in [("task_started", Phase::Working), ("request_user_input", Phase::Question), ("exec_approval_request", Phase::Approval), ("task_complete", Phase::Done)] {
        fs::write(&path, format!(r#"{{"type":"event_msg","payload":{{"type":"{event}"}}}}"#)).unwrap();
        let rows = scan();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id.as_str(), rows[0].phase, rows[0].unread_completion()), (id, phase, phase == Phase::Done));
    }
    db.rows(c"UPDATE thread_history_projection_state SET next_rollout_byte_offset = ?1", path.metadata().unwrap().len() as i64).unwrap();
    assert_eq!(scan()[0].phase, Phase::Idle);
    fs::write(&path, "{\"type\":\"session_meta\",\"payload\":{\"id\":\"other\"}}\n{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\"}}").unwrap();
    assert!(scan().is_empty());
    fs::remove_file(path).unwrap();
    for d in dir.ancestors().take(4) {
        fs::remove_dir(d).unwrap();
    }
}

#[test]
fn codex_questions_end_at_a_reply_or_new_turn() {
    let db = Db::open(Path::new(":memory:")).unwrap();
    let query = std::ffi::CString::new(format!(
        r#"WITH thread_turns(thread_id, turn_id, started_at, rollout_ordinal) AS (VALUES
            ('asks', 'a', 1, 1), ('reply', 'b', 2, 1), ('again', 'c', 3, 1), ('again', 'd', 4, 9)),
        thread_items(thread_id, turn_id, item_type, item_json, rollout_ordinal) AS (VALUES
            ('asks', 'a', 'agentMessage', '{{"questions":[{{"options":["A","B"]}}]}}', 2),
            ('asks', 'a', 'agentMessage', '{{"questions":[]}}', 3),
            ('asks', 'a', 'commandExecution', '{{}}', 4),
            ('reply', 'b', 'agentMessage', '{{"questions":[{{}}]}}', 2),
            ('reply', 'b', 'userMessage', '{{}}', 3),
            ('again', 'c', 'agentMessage', '{{"questions":[{{}}]}}', 2))
        {}"#,
        CODEX_INPUT.to_str().unwrap()
    ))
    .unwrap();
    assert_eq!(db.rows_text(&query, "asks").unwrap(), [["agentMessage"]]);
    assert_eq!(db.rows_text(&query, "reply").unwrap(), [["userMessage"]]);
    assert!(db.rows_text(&query, "again").unwrap().is_empty());
}

#[test]
fn codex_receipts_keep_old_unread_results_and_exclude_helpers() {
    let db = Db::open(Path::new(":memory:")).unwrap();
    let query = std::ffi::CString::new(format!(
        "WITH threads(id, rollout_path, updated_at, title, cwd, archived, thread_source) AS (VALUES
            ('old', '', 1, 'Same', '', 0, 'user'),
            ('read', '', 2, 'Same', '', 0, 'user'),
            ('recent', '', 12, 'Same', '', 0, 'user'),
            ('archived', '', 13, '', '', 1, 'user'),
            ('helper', '', 14, '', '', 0, 'subagent'),
            ('check', '', 15, '', '', 0, 'guardian_review')),
         thread_read_receipts(thread_id, first_unread_turn) AS (VALUES
            ('old', 'turn1'), ('read', NULL), ('recent', NULL), ('archived', 'turn2'))
         {}",
        CODEX_THREADS.to_str().unwrap()
    ))
    .unwrap();
    let rows = db.rows(&query, 10).unwrap();
    assert_eq!(rows, [["recent", "", "12", "0", "Same", ""], ["old", "", "1", "1", "Same", ""]]);
    let turns = std::ffi::CString::new(format!(
        "WITH thread_turns(thread_id, status, rollout_ordinal, started_at) AS (VALUES
            ('old', 'completed', 10, 20), ('old', 'inProgress', 12, 24), ('other', 'completed', 13, 26))
         {}",
        CODEX_TURN.to_str().unwrap()
    ))
    .unwrap();
    assert_eq!(db.rows_text(&turns, "old").unwrap(), [["inProgress", "24"]]);
}

#[test]
fn codex_index_stays_within_the_expected_rollout_tree() {
    let root = Path::new(r"C:\Codex\sessions");
    let path = r"C:\Codex\sessions\2026\12\21\rollout-2026-12-21T12-00-00-abc.jsonl";
    assert_eq!(indexed_rollout(root, "abc", path), Some(PathBuf::from(path)));
    assert_eq!(indexed_rollout(root, "abc", &format!(r"\\?\{path}")), Some(PathBuf::from(path)));
    assert_eq!(indexed_rollout(root, "other", path), None);
    assert_eq!(indexed_rollout(root, "abc", &path.replace("2026", "..")), None);
    assert_eq!(indexed_rollout(root, "abc", &path.replace("sessions", "elsewhere")), None);
}

fn scan_codex(cutoff: i64, ts: i64, pid: u32, skip: &HashSet<String>) -> Vec<Agent> {
    let Some(root) = codex_home().map(|d| d.join("sessions")) else { return vec![] };
    if let Some(threads) = desktop_codex(&root, cutoff, ts, pid, skip) {
        return threads;
    }
    recent_codex(&root, cutoff)
        .into_iter()
        .filter_map(|(m, f)| {
            let fallback_id = f.file_stem()?.to_string_lossy().into_owned();
            if skip.contains(&fallback_id) {
                return None;
            }
            let a = codex_rollout(&f, &fallback_id, m, ts, pid)?;
            (!skip.contains(&a.id)).then_some(a)
        })
        .collect()
}

fn scan_copilot(cutoff: i64, ts: i64, pid: u32, skip: &HashSet<String>) -> Vec<Agent> {
    let Some(root) = home_dir().map(|d| d.join(r".copilot\session-state")) else { return vec![] };
    let Ok(entries) = std::fs::read_dir(root) else { return vec![] };
    let mut dirs: Vec<(i64, PathBuf, PathBuf)> = Vec::new();
    for e in entries.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let events = dir.join("events.jsonl");
        if let Some(m) = mtime_secs(&events) {
            if m >= cutoff {
                dirs.push((m, dir, events));
            }
        }
    }
    dirs.sort_by_key(|d| std::cmp::Reverse(d.0));
    dirs.truncate(6);
    dirs.into_iter()
        .filter_map(|(m, dir, events)| {
            let fallback_id = dir.file_name()?.to_string_lossy().into_owned();
            if skip.contains(&fallback_id) {
                return None;
            }
            let yaml = std::fs::read_to_string(dir.join("workspace.yaml")).unwrap_or_default();
            let text = read_head_and_tail(&events, 8 << 10, 64 << 10)?;
            agents::copilot_session(&text, &yaml, &fallback_id, m, ts, pid)
        })
        .collect()
}

fn scan_gemini(cutoff: i64, ts: i64, pid: u32, skip: &HashSet<String>) -> Vec<Agent> {
    let Some(root) = home_dir().map(|d| d.join(r".gemini\tmp")) else { return vec![] };
    let Ok(entries) = std::fs::read_dir(root) else { return vec![] };
    let mut files: Vec<(i64, PathBuf)> = Vec::new();
    for e in entries.flatten() {
        let chats = e.path().join("chats");
        let Ok(list) = std::fs::read_dir(chats) else { continue };
        for c in list.flatten() {
            let f = c.path();
            if !f.extension().is_some_and(|ext| ext == "jsonl" || ext == "json") {
                continue;
            }
            if let Some(m) = mtime_secs(&f) {
                if m >= cutoff {
                    files.push((m, f));
                }
            }
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.truncate(6);
    files
        .into_iter()
        .filter_map(|(m, f)| {
            let fallback_id = f.file_stem()?.to_string_lossy().into_owned();
            if skip.contains(&fallback_id) {
                return None;
            }
            let text = read_head_and_tail(&f, 8 << 10, 96 << 10)?;
            agents::gemini_session(&text, &fallback_id, "", m, ts, pid)
        })
        .collect()
}

const VSCODE_CHAT_INDEX: &CStr = c"SELECT value FROM ItemTable WHERE key = 'chat.ChatSessionStore.index' LIMIT 1";
const VSCODE_AGENT_HOST_CHATS: &CStr = c"SELECT owner_session_uri, provider_data FROM chats_v2 WHERE provider_data IS NOT NULL AND tombstoned = 0 ORDER BY rowid DESC LIMIT ?1";
const VSCODE_CODEX_THREAD_ID: &CStr = c"SELECT value FROM session_metadata WHERE key = 'codex.threadId' LIMIT 1";
const ANTIGRAVITY_SUMMARIES: &CStr = c"
SELECT conversation_id, title, workspace_uris, status, last_modified_time, not_fully_idle, has_waiting_steps
FROM conversation_summaries
WHERE non_top_level = 0 AND parent_conversation_id = '' AND killed = 0
ORDER BY last_modified_time DESC LIMIT ?1";

fn appdata_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

fn uri_uuid(uri: &str) -> &str {
    match uri.split_once(":/") {
        Some((_, rest)) => rest.trim_start_matches('/'),
        None => uri,
    }
}

/// Scan VS Code's Copilot Chat & Agent Host (Codex, Claude, Copilot CLI) sessions across Stable and Insiders.
fn scan_vscode(cutoff: i64, ts: i64, code_pid: u32, skip: &HashSet<String>) -> Vec<Agent> {
    let Some(appdata) = appdata_dir() else { return vec![] };
    let mut out = Vec::new();
    for dir_name in ["Code", "Code - Insiders"] {
        let base = appdata.join(dir_name);
        if !base.is_dir() {
            continue;
        }
        // 1. Record main `session.db` mtime BEFORE opening any DB (opening WAL DBs can touch `-wal`).
        let mut live_mtimes: HashMap<String, i64> = HashMap::new();
        let mut recent_session_dbs: Vec<(i64, String, PathBuf)> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(base.join("agentSessionData")) {
            for e in entries.flatten() {
                let d = e.path();
                let db = d.join("session.db");
                let Some(m) = mtime_secs(&db) else { continue };
                if m < cutoff {
                    continue;
                }
                let Some(uuid) = d.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
                live_mtimes.insert(uuid.clone(), m);
                recent_session_dbs.push((m, uuid, db));
            }
        }
        recent_session_dbs.sort_by_key(|x| std::cmp::Reverse(x.0));
        recent_session_dbs.truncate(16);

        // 2. Build VS Code session UUID -> underlying SDK/Codex session UUID map for deduplication.
        let mut id_aliases: HashMap<String, String> = HashMap::new();
        let agent_host = base.join(r"User\globalStorage\agent-host.db");
        if let Some(db) = Db::open(&agent_host) {
            if let Some(rows) = db.rows(VSCODE_AGENT_HOST_CHATS, 200) {
                for row in rows {
                    if let [uri, pd] = row.as_slice() {
                        let uuid = uri_uuid(uri);
                        if let Some(sdk_id) = agents::vscode_provider_session_id(pd) {
                            if !uuid.is_empty() && sdk_id != uuid {
                                id_aliases.entry(uuid.to_string()).or_insert(sdk_id);
                            }
                        }
                    }
                }
            }
        }
        for (_, uuid, db_path) in recent_session_dbs {
            if id_aliases.contains_key(&uuid) {
                continue;
            }
            if let Some(db) = Db::open(&db_path) {
                if let Some(rows) = db.rows(VSCODE_CODEX_THREAD_ID, 0) {
                    if let Some(val) = rows.first().and_then(|r| r.first()) {
                        let clean = val.trim().trim_matches('"');
                        if !clean.is_empty() && clean != uuid {
                            id_aliases.insert(uuid, clean.to_string());
                        }
                    }
                }
            }
        }

        // 3. Scan the most recently active workspace `state.vscdb` files (+ globalStorage for empty-window chats).
        let mut vscdbs: Vec<(i64, PathBuf, PathBuf)> = Vec::new();
        if let Ok(workspaces) = std::fs::read_dir(base.join(r"User\workspaceStorage")) {
            for e in workspaces.flatten() {
                let wdir = e.path();
                let db = wdir.join("state.vscdb");
                let Some(m) = mtime_secs(&db) else { continue };
                if m >= cutoff {
                    vscdbs.push((m, wdir, db));
                }
            }
        }
        vscdbs.sort_by_key(|x| std::cmp::Reverse(x.0));
        vscdbs.truncate(8);
        let global_db = base.join(r"User\globalStorage\state.vscdb");
        if let Some(m) = mtime_secs(&global_db) {
            if m >= cutoff {
                vscdbs.push((m, base.join(r"User\globalStorage"), global_db));
            }
        }
        for (_, wdir, db_path) in vscdbs {
            let Some(db) = Db::open(&db_path) else { continue };
            let Some(rows) = db.rows(VSCODE_CHAT_INDEX, 0) else { continue };
            let Some(json) = rows.first().and_then(|r| r.first()) else { continue };
            let project = std::fs::read_to_string(wdir.join("workspace.json")).map(|s| agents::vscode_workspace_project(&s)).unwrap_or_default();
            for a in agents::vscode_chat_index(json, &project, ts, code_pid, &id_aliases, &live_mtimes) {
                if !skip.contains(&a.id) {
                    out.push(a);
                }
            }
        }
    }
    out
}

/// Scan standalone / VS Code Antigravity conversations (`~/.gemini/antigravity/conversation_summaries.db`).
fn scan_antigravity(cutoff: i64, ts: i64, pids: &LivePids, skip: &HashSet<String>) -> Vec<Agent> {
    let Some(db_path) = home_dir().map(|d| d.join(r".gemini\antigravity\conversation_summaries.db")) else { return vec![] };
    let db_mtime = mtime_secs(&db_path).max(mtime_secs(&db_path.with_extension("db-wal")));
    if db_mtime.is_none_or(|m| m < cutoff) {
        return vec![];
    }
    let Some(db) = Db::open(&db_path) else { return vec![] };
    let Some(rows) = db.rows(ANTIGRAVITY_SUMMARIES, 8) else { return vec![] };
    let (pid, tool) = if pids.antigravity_vscode != 0 { (if pids.code != 0 { pids.code } else { pids.antigravity_vscode }, "VS Code") } else { (pids.antigravity_app, "Antigravity") };
    rows.into_iter()
        .filter_map(|v| {
            let [id, title, workspace_uris, status, modified, not_idle, waiting] = <[String; 7]>::try_from(v).ok()?;
            if skip.contains(&id) {
                return None;
            }
            let r = AntigravityRow {
                id,
                title,
                workspace_uris,
                status,
                updated_at: agents::parse_timestamp(&modified),
                not_fully_idle: not_idle == "1" || not_idle.eq_ignore_ascii_case("true"),
                has_waiting_steps: waiting == "1" || waiting.eq_ignore_ascii_case("true"),
            };
            agents::antigravity_agent(&r, ts, pid, tool)
        })
        .collect()
}

/// The pill already watches Copilot when its own notifications are on.
/// T3 sessions are tracked separately and can also appear in CLI histories.
pub fn outside(copilot: bool) -> Vec<Agent> {
    live::Sessions::read(copilot).with_codex()
}

/// The files in which T3 Code keeps the state of its providers, one for each. `None` when it has not been used on this
/// computer. Takes a moment when it works in WSL. While nobody wants to see them, nothing is read.
pub fn limits(wanted: bool) -> Option<Vec<String>> {
    let root = root()?;
    let settings = root.join(r"userdata\desktop-settings.json");
    if !wanted {
        return (settings.exists() || root.join("caches").exists()).then(Vec::new);
    }
    let wsl = text(settings).and_then(|t| smooth_core::agents::wsl(&t));
    let here = if wsl.as_ref().is_some_and(|w| w.only) { None } else { files(&root.join("caches")) };
    let there = wsl.map(|w| in_wsl(w.distro));
    (here.is_some() || there.is_some()).then(|| here.into_iter().chain(there).flatten().collect())
}
fn files(dir: &Path) -> Option<Vec<String>> {
    let mut v: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    Some(v.iter().filter_map(text).collect())
}

/// Each file with a zero after it.
const CACHES: &str = r#"for f in "${T3CODE_HOME:-$HOME/.t3}"/caches/*.json; do cat "$f"; printf '\0'; done"#;
/// What was read there, and when it was last tried.
struct Kept {
    distro: String,
    files: Vec<String>,
    at: Instant,
}
/// Asked at most every five minutes, as it starts two programs.
fn in_wsl(distro: Option<String>) -> Vec<String> {
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    let Some(distro) = distro.or_else(usual) else { return vec![] };
    let mut kept = KEPT.lock().unwrap();
    let mut files = match kept.take().filter(|k| k.distro == distro) {
        Some(k) if k.at.elapsed() < Duration::from_secs(290) => return kept.insert(k).files.clone(),
        Some(k) => k.files,
        None => vec![],
    };
    // To look into a distribution starts it. While it is off nothing changes there either.
    let runs = ask(&["--list", "--running", "--quiet"]).is_some_and(|b| utf16(&b).lines().any(|l| l.trim().eq_ignore_ascii_case(&distro)));
    if let Some(b) = runs.then(|| ask(&["-d", &distro, "--exec", "sh", "-c", CACHES])).flatten() {
        files = String::from_utf8_lossy(&b).split('\0').filter(|t| !t.is_empty()).map(String::from).collect();
    }
    kept.insert(Kept { distro, files, at: Instant::now() }).files.clone()
}
/// The distribution Windows takes when nobody says which.
fn usual() -> Option<String> {
    const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let id = reg_text(HKEY_CURRENT_USER, LXSS, "DefaultDistribution")?;
    reg_text(HKEY_CURRENT_USER, &format!(r"{LXSS}\{id}"), "DistributionName")
}
/// What `wsl.exe` answers, if it does so in time, not at too great length, and all went well.
fn ask(args: &[&str]) -> Option<Vec<u8>> {
    const MOST: u64 = 8 << 20;
    // With that variable its own words would not be UTF-16.
    let mut c = Command::new(system("wsl.exe"));
    c.args(args).env_remove("WSL_UTF8").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut p = c.creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    let out = p.stdout.take()?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut b = vec![];
        let whole = out.take(MOST).read_to_end(&mut b).is_ok_and(|n| (n as u64) < MOST);
        let _ = tx.send(whole.then_some(b));
    });
    let b = rx.recv_timeout(Duration::from_secs(10)).ok().flatten();
    if b.is_none() {
        let _ = p.kill();
    }
    p.wait().ok()?.success().then_some(b?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "needs T3 Code in WSL, and that it runs"]
    fn limits_come_out_of_wsl() {
        for v in [in_wsl(None), limits(true).unwrap()] {
            assert!(v.iter().any(|t| smooth_core::usage::t3(t).is_some()), "{} files", v.len());
        }
    }
}
