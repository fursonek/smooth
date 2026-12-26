//! The threads of T3 Code, from the database it keeps on this computer, and the limits it knows. Nothing is written there.
use crate::sqlite::Db;
use crate::util::{reg_text, utf16};
use smooth_core::agents::Row;
use std::ffi::CStr;
use std::fs::File;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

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

/// The files in which T3 Code keeps the state of its providers, one for each. `None` when it has not
/// been used on this computer. Takes a moment when it works in WSL.
pub fn limits() -> Option<Vec<String>> {
    let root = root()?;
    let wsl = std::fs::read_to_string(root.join(r"userdata\desktop-settings.json")).ok().and_then(|t| smooth_core::agents::wsl(&t));
    let here = if wsl.as_ref().is_some_and(|w| w.only) { None } else { files(&root.join("caches")) };
    let there = wsl.map(|w| in_wsl(w.distro));
    (here.is_some() || there.is_some()).then(|| here.into_iter().chain(there).flatten().collect())
}
fn files(dir: &Path) -> Option<Vec<String>> {
    let mut v: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    Some(v.iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect())
}

/// The shell that starts T3 Code there knows its folder. Whatever that shell says by itself comes before the first zero.
const CACHES: &str = r#"printf '\0'; for f in "${T3CODE_HOME:-$HOME/.t3}"/caches/*.json; do cat "$f"; printf '\0'; done"#;

fn in_wsl(distro: Option<String>) -> Vec<String> {
    static KEPT: Mutex<(String, Vec<String>)> = Mutex::new((String::new(), vec![]));
    let Some(distro) = distro.or_else(usual) else { return vec![] };
    let mut kept = KEPT.lock().unwrap();
    if kept.0 != distro {
        *kept = (distro.clone(), vec![]);
    }
    // To look into a distribution starts it. While it is off nothing changes there either.
    let runs = ask(&["--list", "--running", "--quiet"]).is_some_and(|b| utf16(&b).lines().any(|l| l.trim().eq_ignore_ascii_case(&distro)));
    if let Some(b) = runs.then(|| ask(&["-d", &distro, "--exec", "bash", "-lc", CACHES])).flatten() {
        kept.1 = String::from_utf8_lossy(&b).split('\0').skip(1).filter(|t| !t.is_empty()).map(String::from).collect();
    }
    kept.1.clone()
}
/// The distribution Windows takes when nobody says which.
fn usual() -> Option<String> {
    const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let id = reg_text(HKEY_CURRENT_USER, LXSS, "DefaultDistribution")?;
    reg_text(HKEY_CURRENT_USER, &format!(r"{LXSS}\{id}"), "DistributionName")
}
/// What `wsl.exe` answers, if it does so in time and all went well.
fn ask(args: &[&str]) -> Option<Vec<u8>> {
    // With that variable its own words would not be UTF-16.
    let mut c = Command::new("wsl.exe");
    c.args(args).env_remove("WSL_UTF8").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut p = c.creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    let mut out = p.stdout.take()?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut b = vec![];
        let _ = tx.send(out.read_to_end(&mut b).ok().map(|_| b));
    });
    let b = rx.recv_timeout(Duration::from_secs(20)).ok().flatten();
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
        for v in [in_wsl(None), limits().unwrap()] {
            assert!(v.iter().any(|t| smooth_core::usage::t3(t).is_some()), "{} files", v.len());
        }
    }
}
