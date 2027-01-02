//! Read-only IPC plus account-independent local Codex totals.
use serde_json::Value;
use smooth_core::{
    date::{Date, DAY},
    usage::{self, Plan},
};
use smooth_platform::util;
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

pub fn query() -> Option<Vec<Plan>> {
    let line = util::pipe_line(r"\\.\pipe\CCSwitch.CodexQuota.v1", b"GET /v1/codex/quota\n")?;
    usage::cc_accounts(&line, util::now())
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Week {
    pub today: Date,
    pub days: [u64; 7],
    pub partial: bool,
}
#[derive(Clone, Copy)]
struct Event {
    day: Date,
    cumulative: Option<u64>,
    amount: u64,
}
fn event(line: &[u8]) -> Option<Event> {
    if !line.windows(13).any(|s| s == b"\"token_count\"") {
        return None;
    }
    let v: Value = serde_json::from_slice(line).ok()?;
    if v["type"] != "event_msg" || v["payload"]["type"] != "token_count" {
        return None;
    }
    let info = &v["payload"]["info"];
    let u = &info["last_token_usage"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    // Codex includes cache reads in input, and reasoning in output.
    let amount = u["total_tokens"].as_u64().unwrap_or_else(|| n("input_tokens").saturating_add(n("output_tokens")));
    let utc = usage::moment(&v["timestamp"])?;
    if !(0..=10_000_000_000).contains(&utc) || amount == 0 {
        return None;
    }
    Some(Event { day: Date::of(util::to_local(utc)), cumulative: info["total_token_usage"]["total_tokens"].as_u64(), amount })
}
#[derive(Default)]
struct History {
    modified: Option<SystemTime>,
    len: u64,
    offset: u64,
    events: Vec<Event>,
}
impl History {
    fn update(&mut self, path: &Path, modified: SystemTime, len: u64) -> std::io::Result<()> {
        use std::io::{Seek, SeekFrom};
        if self.modified == Some(modified) && len == self.len {
            return Ok(());
        }
        if len <= self.len {
            *self = Self::default();
        }
        let mut file = std::fs::File::open(path)?;
        file.seek(SeekFrom::Start(self.offset))?;
        let mut reader = BufReader::new(file.take(len - self.offset));
        let mut buf = Vec::new();
        loop {
            buf.clear();
            // A single session line can include an entire file or an image.
            const LIMIT: u64 = 4 << 20;
            let size = reader.by_ref().take(LIMIT).read_until(b'\n', &mut buf)?;
            if size as u64 == LIMIT && !buf.ends_with(b"\n") {
                let skipped = reader.skip_until(b'\n')?;
                if skipped == 0 {
                    break;
                }
                self.offset += size as u64 + skipped as u64;
                continue;
            }
            if size == 0 || buf.last() != Some(&b'\n') {
                break;
            }
            self.offset += size as u64;
            if let Some(e) = event(&buf) {
                self.events.push(e);
            }
        }
        self.modified = Some(modified);
        self.len = len;
        Ok(())
    }
}
fn add(week: &mut Week, events: &[Event]) {
    let mut seen = HashSet::new();
    for e in events {
        if e.cumulative.is_some_and(|n| !seen.insert(n)) {
            continue;
        }
        let age = week.today.days() - e.day.days();
        if (0..7).contains(&age) {
            let slot = &mut week.days[6 - age as usize];
            *slot = slot.saturating_add(e.amount);
        }
    }
}
pub fn week(home: &Path) -> Week {
    static CACHE: Mutex<Option<HashMap<PathBuf, History>>> = Mutex::new(None);
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);
    let mut week = Week { today: Date::of(util::local_now()), ..Default::default() };
    let mut todo = vec![home.join("sessions"), home.join("archived_sessions")];
    let mut files = HashMap::new();
    while let Some(dir) = todo.pop() {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    week.partial = true;
                }
                continue;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                week.partial = true;
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                week.partial = true;
                continue;
            };
            let p = entry.path();
            if meta.is_symlink() {
                continue;
            }
            if meta.is_dir() {
                todo.push(p);
                continue;
            }
            if !meta.is_file() || !p.extension().is_some_and(|x| x == "jsonl") {
                continue;
            }
            let Ok(t) = meta.modified() else {
                week.partial = true;
                continue;
            };
            if t.elapsed().is_ok_and(|age| age.as_secs() > 8 * DAY as u64) {
                continue;
            }
            // A rollout can move into archived_sessions mid-scan.
            let file = files.entry(entry.file_name()).or_insert((p.clone(), t, meta.len()));
            if file.2 < meta.len() {
                *file = (p, t, meta.len());
            }
        }
    }
    let mut keep = HashSet::new();
    for (p, t, len) in files.into_values() {
        keep.insert(p.clone());
        let history = cache.entry(p.clone()).or_default();
        if history.update(&p, t, len).is_err() {
            week.partial = true;
        }
        add(&mut week, &history.events);
    }
    cache.retain(|p, _| keep.contains(p));
    week
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_once_across_local_days() {
        let line=br#"{"timestamp":"2026-12-30T18:00:00Z","type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":100,"cached_input_tokens":55,"output_tokens":27,"reasoning_output_tokens":7},"total_token_usage":{"total_tokens":129}}}}"#;
        let e = event(line).unwrap();
        let mut w = Week { today: e.day, ..Default::default() };
        add(&mut w, &[e, e, Event { day: e.day.add(-1), amount: 30, cumulative: Some(1) }]);
        add(&mut w, &[e]);
        assert_eq!(w.days, [0, 0, 0, 0, 0, 30, 254]);
    }
    #[test]
    fn incomplete_lines_and_session_moves_do_not_duplicate_tokens() {
        use std::io::Write;
        let home = std::env::temp_dir().join(format!("smooth-usage-{}-{}", std::process::id(), util::now()));
        std::fs::create_dir(&home).unwrap();
        let sessions = home.join("sessions");
        let archived = home.join("archived_sessions");
        std::fs::create_dir(&sessions).unwrap();
        std::fs::create_dir(&archived).unwrap();
        let path = sessions.join("rollout-a.jsonl");
        let record = |n: u64| {
            serde_json::json!({"type":"event_msg","timestamp":util::now(),"payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":n},"last_token_usage":{"total_tokens":30}}}})
                .to_string()
        };
        std::fs::write(&path, format!("{}\n{}", record(30), record(60))).unwrap();
        assert_eq!(week(&home).days[6], 30);
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"\n").unwrap();
        assert_eq!(week(&home).days[6], 60);
        let moved = archived.join("rollout-a.jsonl");
        std::fs::copy(&path, &moved).unwrap();
        assert_eq!(week(&home).days[6], 60);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(week(&home).days[6], 60);
        std::fs::remove_file(moved).unwrap();
        std::fs::remove_dir(sessions).unwrap();
        std::fs::remove_dir(archived).unwrap();
        std::fs::remove_dir(home).unwrap();
    }
}
