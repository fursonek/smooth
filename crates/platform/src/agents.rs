//! The threads of T3 Code and OpenChamber, from what they keep on this computer. Nothing is written there.
use crate::sqlite::Db;
use serde_json::Value;
use smooth_core::agents::{Agent, Row};
use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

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

/// Only what has moved in the last days, and of a conversation nothing but its title.
const THREADS: &CStr = c"
SELECT t.thread_id, t.title,
  (SELECT p.title FROM projection_projects p WHERE p.project_id = t.project_id),
  CASE json_extract(t.payload_json, '$.lineage.relationshipToParent')
    WHEN 'subagent' THEN json_extract(t.payload_json, '$.lineage.parentThreadId') END,
  r.run_id, r.status,
  EXISTS (SELECT 1 FROM orchestration_v2_projection_runs q WHERE q.thread_id = t.thread_id AND q.status = 'queued'),
  (SELECT q.kind FROM orchestration_v2_projection_runtime_requests q
    WHERE q.thread_id = t.thread_id AND q.status = 'pending' ORDER BY q.created_at DESC LIMIT 1),
  (SELECT json_extract(p.payload_json, '$.pendingBackgroundTasks') FROM orchestration_v2_projection_provider_threads p
    WHERE p.provider_thread_id = t.active_provider_thread_id)
FROM orchestration_v2_projection_threads t
LEFT JOIN orchestration_v2_projection_runs r ON r.run_id = (
  SELECT l.run_id FROM orchestration_v2_projection_runs l
  WHERE l.thread_id = t.thread_id AND l.status <> 'queued' ORDER BY l.ordinal DESC LIMIT 1)
WHERE t.updated_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || ?1 || ' days')
  AND t.archived_at IS NULL AND t.deleted_at IS NULL";

/// `None` when there is no such database, or one of a version this does not understand.
pub fn read(root: &Path) -> Option<Vec<Row>> {
    let rows = Db::open(&database(root))?.rows(THREADS, 2)?;
    let row = |v: Vec<String>| {
        let [id, title, project, parent, run, status, queued, request, background] = <[String; 9]>::try_from(v).ok()?;
        Some(Row { id, title, project, parent, run, status, queued: queued == "1", request, background })
    };
    rows.into_iter().map(row).collect()
}

/// The address that shows a thread in T3 Code.
pub fn link(root: &Path, thread: &str) -> Option<String> {
    let env = std::fs::read_to_string(root.join(r"userdata\environment-id")).ok()?;
    let e = smooth_core::search::encode;
    Some(format!("t3code://threads/{}/{}", e(env.trim()), e(thread)))
}

fn openchamber_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("OPENCHAMBER_DATA_DIR").filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(r".config\openchamber"))
}
fn openchamber_settings() -> Option<PathBuf> {
    Some(openchamber_dir()?.join("settings.json"))
}
/// Whether OpenChamber has been set up on this computer.
pub fn openchamber_installed() -> bool {
    openchamber_settings().is_some_and(|p| p.exists())
}
fn openchamber_port() -> Option<u16> {
    let text = std::fs::read_to_string(openchamber_settings()?).ok()?;
    smooth_core::agents::openchamber_port(&text)
}
fn openchamber_parent(s: &Value) -> Option<&str> {
    s.get("parentID").and_then(Value::as_str).filter(|p| !p.is_empty()).or_else(|| s.pointer("/metadata/openchamber/parentID").and_then(Value::as_str).filter(|p| !p.is_empty()))
}

type IdleDetail = (u64, String, bool, Instant);
fn idle_cache() -> &'static Mutex<HashMap<String, IdleDetail>> {
    static CACHE: OnceLock<Mutex<HashMap<String, IdleDetail>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Live sessions of OpenChamber Desktop from its local API. `None` when it is not running or did not answer fully.
pub fn openchamber() -> Option<Vec<Agent>> {
    let started = Instant::now();
    let port = openchamber_port()?;
    let status_text = crate::web::get_local(port, "/api/sessions/status?origin=own").ok()?;
    let status: Value = serde_json::from_str(&status_text).ok()?;
    if status.get("complete").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let empty = serde_json::Map::new();
    let sessions = status.get("sessions").and_then(Value::as_object).unwrap_or(&empty);
    let pending = status.get("pending").and_then(Value::as_object).unwrap_or(&empty);
    let now = status.get("serverTime").and_then(Value::as_u64).unwrap_or_else(|| SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64));
    // Pending requests also carry keys like `global` or `workflow-run:…`; only real sessions can be read here.
    let session_id = |id: &str| id.starts_with("ses");
    // A finished session only needs to stay long enough to tell about it. Busy and waiting ones always stay.
    let keep_idle_ms = 10 * 60 * 1000;
    let mut ids: Vec<String> = Vec::new();
    for (id, state) in sessions {
        if !session_id(id) {
            continue;
        }
        let s = state.get("status").and_then(Value::as_str).unwrap_or("");
        let last = state.get("lastUpdateAt").and_then(Value::as_u64).unwrap_or(0);
        if s != "idle" || pending.contains_key(id) || now.saturating_sub(last) <= keep_idle_ms {
            ids.push(id.clone());
        }
    }
    for id in pending.keys() {
        if session_id(id) && !ids.iter().any(|x| x == id) {
            ids.push(id.clone());
        }
    }
    if ids.is_empty() {
        return Some(vec![]);
    }
    let mut data = Vec::new();
    let mut seen = HashSet::new();
    let mut at = 0;
    while at < ids.len() {
        let id = ids[at].clone();
        at += 1;
        if !seen.insert(id.clone()) {
            continue;
        }
        if started.elapsed() > Duration::from_secs(3) {
            return None;
        }
        let state = sessions.get(&id);
        let idle = state.and_then(|s| s.get("status")).and_then(Value::as_str) == Some("idle") && !pending.contains_key(&id);
        let last = state.and_then(|s| s.get("lastUpdateAt")).and_then(Value::as_u64).unwrap_or(0);
        let cached = if idle {
            let cache = idle_cache().lock().unwrap();
            cache.get(&id).filter(|(at, _, goal, seen)| *at == last && !*goal && seen.elapsed() < Duration::from_secs(15)).map(|(_, body, _, _)| body.clone())
        } else {
            None
        };
        let body = if let Some(body) = cached {
            body
        } else {
            let path = format!("/api/session/{}", smooth_core::search::encode(&id));
            let body = match crate::web::get_local(port, &path) {
                Ok(b) => b,
                Err(e) if crate::web::client_error(&e) => continue,
                Err(_) => return None,
            };
            let v: Value = serde_json::from_str(&body).ok()?;
            let goal = v.pointer("/data/metadata/openchamber/goal/status").and_then(Value::as_str) == Some("active");
            let mut cache = idle_cache().lock().unwrap();
            cache.retain(|_, (_, _, _, seen)| seen.elapsed() < Duration::from_secs(60));
            if idle {
                cache.insert(id.clone(), (last, body.clone(), goal, Instant::now()));
            } else {
                cache.remove(&id);
            }
            body
        };
        let v: Value = serde_json::from_str(&body).ok()?;
        let Some(s) = v.get("data").filter(|s| s.is_object()) else { continue };
        if let Some(parent) = openchamber_parent(s).filter(|p| session_id(p)) {
            ids.push(parent.to_string());
        }
        data.push(s.clone());
    }
    if data.is_empty() {
        return Some(vec![]);
    }
    let sessions_text = serde_json::json!({ "data": data }).to_string();
    smooth_core::agents::openchamber(&status_text, &sessions_text)
}
/// The address that shows a session in OpenChamber.
pub fn openchamber_link(session: &str) -> String {
    format!("openchamber://session/{}?host=local", smooth_core::search::encode(session))
}
