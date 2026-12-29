//! A Codex write should not have to wait for the next scan of every editor.
use super::{codex_home, codex_index, live_standalone_pids, other_sessions, read, reviews, root, scan_codex};
use crate::{files, sqlite::Db, util, Post};
use smooth_core::agents::{self, Agent, Phase, Source, PANEL_RECENT};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// Keep the other providers and the T3 exclusion list until the next regular scan.
pub(super) struct Sessions {
    skip: HashSet<String>,
    others: Vec<Agent>,
    pid: u32,
}

impl Sessions {
    pub(super) fn read(copilot: bool) -> Self {
        let skip = root().and_then(|r| read(&r)).unwrap_or_default().into_iter().flat_map(|r| [r.id, r.session_id]).filter(|s| !s.is_empty()).collect();
        let pids = live_standalone_pids();
        let others = other_sessions(&skip, copilot, &pids);
        Self { skip, others, pid: pids.codex }
    }

    pub(super) fn with_codex(&self) -> Vec<Agent> {
        let ts = util::now();
        let mut rows = scan_codex(ts - PANEL_RECENT, ts, self.pid, &self.skip);
        rows.extend(self.others.iter().cloned());
        let mut rows = agents::merge(Vec::new(), rows, &self.skip);
        if rows.iter().any(|a| matches!(a.source, Source::Standalone { codex: true, .. })) {
            if let Some(index) = codex_index() {
                agents::apply_codex_titles(&mut rows, &index);
            }
        }
        rows
    }
}

enum Request {
    All(bool),
    Codex,
    Stop,
}

fn followed(a: &Agent) -> bool {
    matches!(a.source, Source::Standalone { codex: true, .. }) && (a.phase.active() || a.unread_completion())
}

/// When the writer leaves a file open, look only at the lengths and read
/// receipts of the chats on the island. An unchanged chat needs no parsing.
#[derive(PartialEq)]
struct Progress {
    chats: Vec<(String, String, u64)>,
    prompts: HashMap<String, (i64, Phase)>,
}

fn progress(rows: &[Agent]) -> Option<Progress> {
    let home = codex_home()?;
    let db = Db::open(&home.join("state_5.sqlite"))?;
    let root = home.join("sessions");
    let mut chats = Vec::new();
    let mut running = false;
    for a in rows.iter().filter(|a| followed(a)) {
        let query = c"SELECT t.rollout_path, t.updated_at, r.first_unread_turn FROM threads t
            LEFT JOIN thread_read_receipts r ON t.id = r.thread_id WHERE t.id = ?1 AND NOT t.archived";
        let [path, updated, unread] = <[String; 3]>::try_from(db.rows_text(query, &a.id)?.pop()?).ok()?;
        let bytes = if a.phase.active() {
            running = true;
            let file = super::indexed_rollout(&root, &a.id, &path)?;
            File::open(file).ok()?.metadata().ok()?.len()
        } else {
            0
        };
        chats.push((updated, unread, bytes));
    }
    let ts = util::now();
    let prompts = if running { reviews::pending(ts - PANEL_RECENT, ts) } else { HashMap::new() };
    Some(Progress { chats, prompts })
}

/// A single reader keeps an older, slower full scan from overwriting a new answer.
pub struct Monitor(Sender<Request>);

impl Monitor {
    pub fn start(post: Post<Vec<Agent>>) -> Self {
        let (tx, rx) = channel();
        let changes = tx.clone();
        util::thread("agent-changes", move || {
            let _watches = watch(codex_home().as_deref(), reviews::root().as_deref(), &changes);
            let mut sessions = None;
            let mut last: Option<Vec<Agent>> = None;
            let mut seen = None;
            listen(rx, |full, timeout| {
                if let Some(copilot) = full {
                    sessions = Some(Sessions::read(copilot));
                }
                if timeout {
                    let now = last.as_deref().and_then(progress);
                    if now.is_some() && now == seen {
                        return true;
                    }
                    seen = now;
                } else {
                    seen = None;
                }
                if let Some(sessions) = &sessions {
                    let rows = sessions.with_codex();
                    let active = rows.iter().any(followed);
                    if last.as_ref() != Some(&rows) {
                        seen = None;
                        last = Some(rows.clone());
                        post(rows);
                    }
                    return active;
                }
                false
            });
        });
        Self(tx)
    }

    pub fn refresh(&self, copilot: bool) {
        let _ = self.0.send(Request::All(copilot));
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        let _ = self.0.send(Request::Stop);
    }
}

/// Session files and review logs are dated. The two databases at the root also
/// change on read receipts and replies. Ignore unrelated writes and SQLite's shared memory.
fn watch(home: Option<&Path>, logs: Option<&Path>, tx: &Sender<Request>) -> Vec<files::Watch> {
    let mut watches = Vec::new();
    for dir in [home.map(|h| h.join("sessions")), logs.map(Path::to_owned)].into_iter().flatten() {
        let tx = tx.clone();
        watches.extend(files::watch_changes(&dir, true, move || {
            let _ = tx.send(Request::Codex);
        }));
    }
    if let Some(home) = home {
        let paths = ["state_5.sqlite-wal", "thread_history_1.sqlite-wal", "state_5.sqlite", "thread_history_1.sqlite"].map(|name| home.join(name));
        let stamp = move || {
            paths.each_ref().map(|p| {
                let m = File::open(p).ok()?.metadata().ok()?;
                Some((m.len(), m.modified().ok()?))
            })
        };
        let mut last = stamp();
        let tx = tx.clone();
        watches.extend(files::watch(home, move || {
            let now = stamp();
            if now != std::mem::replace(&mut last, now) {
                let _ = tx.send(Request::Codex);
            }
        }));
    }
    watches
}

/// Give a transaction time to finish. A burst of writes has one deadline,
/// even if a tool keeps streaming. Changes during a scan get the next turn.
fn listen(rx: Receiver<Request>, mut scan: impl FnMut(Option<bool>, bool) -> bool) {
    let mut next = Instant::now();
    let mut active = false;
    loop {
        // Windows can defer the notification until an open log is flushed or closed.
        let first = if active {
            match rx.recv_timeout(Duration::from_millis(220)) {
                Ok(req) => Some(req),
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => None,
            }
        } else {
            let Ok(req) = rx.recv() else { return };
            Some(req)
        };
        if matches!(first, Some(Request::Codex)) {
            std::thread::sleep(next.saturating_duration_since(Instant::now()).max(Duration::from_millis(55)));
        }
        let mut full = None;
        let mut timeout = true;
        for req in first.into_iter().chain(rx.try_iter()) {
            timeout = false;
            match req {
                Request::Stop => return,
                Request::All(copilot) => full = Some(copilot),
                Request::Codex => {}
            }
        }
        next = Instant::now() + Duration::from_millis(200);
        active = scan(full, timeout);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_during_a_scan_are_coalesced_and_open_files_get_a_fallback() {
        let (tx, rx) = channel();
        let (out, events) = channel();
        let monitor = Monitor(tx.clone());
        monitor.refresh(false);
        monitor.refresh(true);
        let worker = std::thread::spawn(move || {
            listen(rx, |full, timeout| {
                if full.is_some() {
                    for _ in 0..50 {
                        tx.send(Request::Codex).unwrap();
                    }
                }
                out.send((full, timeout)).unwrap();
                !timeout
            });
        });
        let event = || events.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(event(), (Some(true), false));
        assert_eq!(event(), (None, false));
        assert_eq!(event(), (None, true));
        assert!(matches!(events.recv_timeout(Duration::from_millis(300)), Err(RecvTimeoutError::Timeout)));
        drop(monitor);
        worker.join().unwrap();
    }

    #[test]
    fn dated_sessions_and_receipts_wake_the_reader() {
        let home = std::env::temp_dir().join(format!("smooth-live-codex-{}", std::process::id()));
        let day = home.join("sessions/2025/03/15");
        std::fs::create_dir_all(&day).unwrap();
        let (tx, rx) = channel();
        let watches = watch(Some(&home), None, &tx);
        let write = |path: &Path| {
            (0..60).any(|i| {
                std::fs::write(path, vec![b'0'; i + 1]).unwrap();
                matches!(rx.recv_timeout(Duration::from_millis(100)), Ok(Request::Codex))
            })
        };
        let rollout = day.join("rollout.jsonl");
        let wal = home.join("state_5.sqlite-wal");
        assert!(write(&rollout));
        while rx.recv_timeout(Duration::from_millis(100)).is_ok() {}
        assert!(write(&wal));
        drop(watches);
        drop(tx);
        while rx.recv_timeout(Duration::from_secs(5)).is_ok() {}
        std::fs::remove_file(rollout).unwrap();
        std::fs::remove_file(wal).unwrap();
        for dir in day.ancestors().take(5) {
            std::fs::remove_dir(dir).unwrap();
        }
    }
}
