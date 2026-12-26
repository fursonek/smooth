//! The threads of T3 Code, from the database it keeps on this computer, and the limits it knows. Nothing is written there.
use crate::sqlite::Db;
use crate::util::{reg_text, utf16};
use smooth_core::agents::Row;
use std::ffi::CStr;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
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

/// The folder on the side of Windows and the distribution, whichever of them T3 Code works in.
fn places() -> (Option<PathBuf>, Option<String>) {
    let root = root();
    let settings = root.as_ref().and_then(|r| std::fs::read_to_string(r.join(r"userdata\desktop-settings.json")).ok());
    match settings.and_then(|t| smooth_core::agents::wsl(&t)) {
        Some(w) => (root.filter(|_| !w.only), w.distro.or_else(usual)),
        None => (root, None),
    }
}

/// Changes whenever something was written, and costs next to nothing to ask for. The number is for WSL.
pub type Stamp = (Option<(u64, SystemTime)>, u32);
/// Has to be asked for again and again: it also sees to it that somebody reads in the right distribution.
pub fn stamp() -> Stamp {
    let (here, distro) = places();
    (here.and_then(|r| written(&r)), follow(distro))
}
/// `None` when T3 Code has not been used there.
fn written(root: &Path) -> Option<(u64, SystemTime)> {
    let db = database(root);
    // New entries go to a second file first, which is not there while the program is closed. The time
    // in the folder lags behind, only an open file tells the real one.
    let m = File::open(db.with_extension("sqlite-wal")).or_else(|_| File::open(&db)).ok()?.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}

const DAYS: i64 = 2;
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
pub fn read() -> Option<Vec<Row>> {
    let here = places().0.and_then(|r| read_from(&r));
    let there = THERE.lock().unwrap().rows.clone();
    (here.is_some() || there.is_some()).then(|| here.into_iter().chain(there).flatten().collect())
}
fn read_from(root: &Path) -> Option<Vec<Row>> {
    let rows = Db::open(&database(root))?.rows(THREADS, DAYS)?;
    rows.into_iter().map(|v| <[String; 9]>::try_from(v).ok().map(Row::from)).collect()
}

/// The address that shows a thread in T3 Code.
pub fn link(thread: &str) -> Option<String> {
    let there = THERE.lock().unwrap();
    let env = match there.rows.iter().flatten().any(|r| r.id == thread) {
        true => there.env.clone(),
        false => std::fs::read_to_string(root()?.join(r"userdata\environment-id")).ok()?,
    };
    let e = smooth_core::search::encode;
    Some(format!("t3code://threads/{}/{}", e(env.trim()), e(thread)))
}

/// SQLite cannot lock a database in WSL from here, so a small program asks there. It speaks only when something
/// has changed, and ends with Smooth or with T3 Code: nothing may keep a distribution awake that nobody uses.
const READER: &str = r#"
import json, os, pathlib, select, sqlite3, sys
home = os.path.join(os.environ.get("T3CODE_HOME") or os.path.expanduser("~/.t3"), "userdata")
db = os.path.join(home, "statev2.sqlite")
def text(name):
    with open(os.path.join(home, name), encoding="utf-8") as f:
        return f.read()
def stamp():
    for f in (db + "-wal", db):
        try:
            s = os.stat(f)
            return s.st_ino, s.st_size, s.st_mtime_ns
        except OSError:
            pass
def rows():
    try:
        c = sqlite3.connect(pathlib.Path(db).as_uri() + "?mode=ro", uri=True)
        try:
            return [["" if v is None else str(v) for v in r] for r in c.execute(sys.argv[1], (int(sys.argv[2]),))]
        finally:
            c.close()
    except sqlite3.Error:
        return None
def works():
    try:
        return os.path.exists("/proc/%d" % json.loads(text("server-runtime.json"))["pid"])
    except (OSError, ValueError, KeyError, TypeError):
        return False
last = None
while works():
    now = stamp()
    if now != last:
        last = now
        print(json.dumps([text("environment-id").strip(), rows()]), flush=True)
    if select.select([sys.stdin], [], [], 2)[0]:
        break
"#;
/// How long to wait before looking again whether T3 Code works there.
const AGAIN: Duration = Duration::from_secs(60);

/// What was read in WSL.
struct There {
    distro: Option<String>,
    /// Goes up with every change, also with a change of the distribution. What an older reader still says is not for us.
    changes: u32,
    env: String,
    rows: Option<Vec<Row>>,
    reader: Option<Child>,
    /// Wakes the thread that waits to look again, by going away.
    _awake: Option<Sender<()>>,
}
static THERE: Mutex<There> = Mutex::new(There { distro: None, changes: 0, env: String::new(), rows: None, reader: None, _awake: None });

/// Nobody wants to know about the agents any more.
pub fn rest() {
    follow(None);
}
fn follow(distro: Option<String>) -> u32 {
    let mut t = THERE.lock().unwrap();
    if t.distro != distro {
        if let Some(mut p) = t.reader.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
        let changes = t.changes + 1;
        let (tx, rx) = channel();
        *t = There { distro: distro.clone(), changes, env: String::new(), rows: None, reader: None, _awake: Some(tx) };
        if let Some(d) = distro {
            std::thread::spawn(move || while listen(&d, &rx) && rx.recv_timeout(AGAIN) == Err(RecvTimeoutError::Timeout) {});
        }
    }
    t.changes
}
/// Until the reader ends. `false` when another distribution, or none, is wanted by now.
fn listen(distro: &str, awake: &Receiver<()>) -> bool {
    if !runs(distro) {
        return true;
    }
    // Looked at under the lock: whoever wants something else also ends the reader.
    let wanted = || awake.try_recv() != Err(TryRecvError::Disconnected);
    let days = DAYS.to_string();
    let args = ["-d", distro, "--exec", "bash", "-lc", r#"exec python3 -I -c "$@""#, "bash", READER, THREADS.to_str().unwrap_or_default(), &days];
    let out = {
        let mut t = THERE.lock().unwrap();
        if !wanted() {
            return false;
        }
        // Its input stays open as long as Smooth lives, however that ends.
        let Ok(mut p) = wsl(&args).stdin(Stdio::piped()).spawn() else { return true };
        let out = p.stdout.take();
        t.reader = Some(p);
        out
    };
    for line in out.into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(|l| l.ok()) {
        let Some((env, rows)) = smooth_core::agents::told(&line) else { continue };
        let mut t = THERE.lock().unwrap();
        if !wanted() {
            return false;
        }
        (t.env, t.rows, t.changes) = (env, rows, t.changes + 1);
    }
    let mut t = THERE.lock().unwrap();
    if !wanted() {
        return false;
    }
    if let Some(mut p) = t.reader.take() {
        let _ = p.kill();
        let _ = p.wait();
    }
    true
}

/// The files in which T3 Code keeps the state of its providers, one for each. `None` when it has not
/// been used on this computer. Takes a moment when it works in WSL.
pub fn limits() -> Option<Vec<String>> {
    let (here, distro) = places();
    let here = here.and_then(|r| files(&r.join("caches")));
    let there = distro.map(in_wsl);
    (here.is_some() || there.is_some()).then(|| here.into_iter().chain(there).flatten().collect())
}
fn files(dir: &Path) -> Option<Vec<String>> {
    let mut v: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    Some(v.iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect())
}

/// The shell that starts T3 Code there knows its folder. Whatever that shell says by itself comes before the first zero.
const CACHES: &str = r#"printf '\0'; for f in "${T3CODE_HOME:-$HOME/.t3}"/caches/*.json; do cat "$f"; printf '\0'; done"#;

fn in_wsl(distro: String) -> Vec<String> {
    static KEPT: Mutex<(String, Vec<String>)> = Mutex::new((String::new(), vec![]));
    let mut kept = KEPT.lock().unwrap();
    if kept.0 != distro {
        *kept = (distro.clone(), vec![]);
    }
    if let Some(b) = runs(&distro).then(|| ask(&["-d", &distro, "--exec", "bash", "-lc", CACHES])).flatten() {
        kept.1 = String::from_utf8_lossy(&b).split('\0').skip(1).filter(|t| !t.is_empty()).map(String::from).collect();
    }
    kept.1.clone()
}
/// To look into a distribution starts it. While it is off nothing changes there either.
fn runs(distro: &str) -> bool {
    ask(&["--list", "--running", "--quiet"]).is_some_and(|b| utf16(&b).lines().any(|l| l.trim().eq_ignore_ascii_case(distro)))
}
/// The distribution Windows takes when nobody says which.
fn usual() -> Option<String> {
    const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let id = reg_text(HKEY_CURRENT_USER, LXSS, "DefaultDistribution")?;
    reg_text(HKEY_CURRENT_USER, &format!(r"{LXSS}\{id}"), "DistributionName")
}
fn wsl(args: &[&str]) -> Command {
    // With that variable its own words would not be UTF-16.
    let mut c = Command::new("wsl.exe");
    c.args(args).env_remove("WSL_UTF8").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0);
    c
}
/// What `wsl.exe` answers, if it does so in time and all went well.
fn ask(args: &[&str]) -> Option<Vec<u8>> {
    let mut p = wsl(args).spawn().ok()?;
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
        for v in [in_wsl(usual().unwrap()), limits().unwrap()] {
            assert!(v.iter().any(|t| smooth_core::usage::t3(t).is_some()), "{} files", v.len());
        }
    }
}
