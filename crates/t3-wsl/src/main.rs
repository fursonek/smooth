#[cfg(target_os = "linux")]
#[path = "../../platform/src/sqlite.rs"]
mod sqlite;
#[cfg(target_os = "linux")]
#[path = "../../platform/src/t3_query.rs"]
mod t3_query;

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Build and run smooth-t3-wsl inside WSL.");
}

#[cfg(target_os = "linux")]
fn main() {
    use std::io::{self, Read, Write};
    use std::path::PathBuf;
    use std::sync::mpsc::{sync_channel, RecvTimeoutError};
    use std::time::Duration;

    if std::env::args_os().nth(1).is_some_and(|a| a == "--check") {
        let db = sqlite::Db::open(std::path::Path::new(":memory:"));
        if db.and_then(|db| db.rows(c"SELECT json_valid('{}')", 0)).is_none() {
            std::process::exit(1);
        }
        return;
    }
    let home = std::env::var_os("T3CODE_HOME").filter(|s| !s.is_empty()).map(PathBuf::from);
    let Some(root) = home.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".t3"))) else { return };
    let dir = root.join("userdata");
    let runtime = dir.join("server-runtime.json");
    let (tx, rx) = sync_channel(0);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut byte = [0];
        while input.read_exact(&mut byte).is_ok() && byte == *b"?" && tx.send(()).is_ok() {}
    });

    let mut last = None;
    let mut out = io::stdout().lock();
    // Smooth may not ask again for half a minute when the display is off.
    while alive(&runtime) {
        match rx.recv_timeout(Duration::from_secs(2)) {
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => continue,
            Ok(()) => {
                let line = answer(&dir, &mut last);
                if writeln!(out, "{}", line.as_deref().unwrap_or("null")).and_then(|_| out.flush()).is_err() {
                    break;
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn alive(runtime: &std::path::Path) -> bool {
    let Ok(data) = std::fs::read(runtime) else { return false };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&data) else { return false };
    let Some(pid) = v["pid"].as_u64().filter(|n| *n > 0) else { return false };
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
    stat.rsplit_once(") ").is_some_and(|(_, state)| !state.starts_with(['Z', 'X']))
}

#[cfg(target_os = "linux")]
type Stamp = (u64, u64, u64, std::time::SystemTime);

#[cfg(target_os = "linux")]
fn stamp(path: &std::path::Path) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt;
    let m = path.metadata().ok()?;
    Some((m.dev(), m.ino(), m.len(), m.modified().ok()?))
}

#[cfg(target_os = "linux")]
fn answer(dir: &std::path::Path, last: &mut Option<(Stamp, Option<Stamp>, String)>) -> Option<String> {
    let db = dir.join("statev2.sqlite");
    let env = std::fs::read_to_string(dir.join("environment-id")).ok()?;
    if env.trim().is_empty() {
        return None;
    }
    // Opening a database for reading can itself create an empty WAL.
    let wal = stamp(&db.with_extension("sqlite-wal")).filter(|&(_, _, len, _)| len > 0);
    let now = (stamp(&db)?, wal, env);
    if last.as_ref() == Some(&now) {
        return Some("[]".into());
    }
    let rows = sqlite::Db::open(&db)?.rows(t3_query::THREADS, t3_query::DAYS)?;
    let line = serde_json::to_string(&(now.2.trim(), rows)).ok()?;
    if line.len() >= 8 << 20 {
        return None;
    }
    *last = Some(now);
    Some(line)
}
