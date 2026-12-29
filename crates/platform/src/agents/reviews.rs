//! Codex Desktop reports a review in one process and the answer in another.
//! Both log names start with the same launch id. Request numbers restart on launch.
use smooth_core::agents::{CodexReview, Phase};
use smooth_core::date::{Date, DAY};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

#[derive(Default)]
struct Log {
    offset: u64,
    events: Vec<CodexReview>,
}

impl Log {
    fn update(&mut self, path: &Path, cutoff: i64) -> std::io::Result<()> {
        self.events.retain(|e| e.at >= cutoff);
        let mut file = File::open(path)?;
        let end = file.metadata()?.len();
        if end < self.offset {
            *self = Self::default();
        }
        if end == self.offset {
            return Ok(());
        }
        // Bound the first look, then read only complete new lines.
        let start = self.offset.max(end.saturating_sub(1 << 20));
        file.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::new();
        file.take(end - start).read_to_end(&mut buf)?;
        if let Some(last) = buf.iter().rposition(|&b| b == b'\n') {
            let lines = String::from_utf8_lossy(&buf[..=last]);
            self.events.extend(lines.lines().filter_map(CodexReview::parse).filter(|e| e.at >= cutoff));
            self.offset = start + last as u64 + 1;
        }
        Ok(())
    }
}

pub(super) fn root() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Packages\OpenAI.Codex_2p2nqsd0c76g0\LocalCache\Local\Codex\Logs"))
}

pub(super) fn pending(cutoff: i64, now: i64) -> HashMap<String, (i64, Phase)> {
    static LOGS: LazyLock<Mutex<HashMap<PathBuf, Log>>> = LazyLock::new(Default::default);
    let Some(root) = root() else { return HashMap::new() };
    let mut logs = LOGS.lock().unwrap_or_else(|e| e.into_inner());
    read(&root, &mut logs, cutoff, now)
}

fn read(root: &Path, logs: &mut HashMap<PathBuf, Log>, cutoff: i64, now: i64) -> HashMap<String, (i64, Phase)> {
    let mut paths = HashSet::new();
    for day in cutoff.div_euclid(DAY)..=now.div_euclid(DAY) {
        let dir = root.join(Date::from_days(day).key().replace('-', "/"));
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|s| s == "log") && entry.file_name().to_string_lossy().starts_with("codex-desktop-") {
                let _ = logs.entry(path.clone()).or_default().update(&path, cutoff);
                paths.insert(path);
            }
        }
    }
    logs.retain(|p, _| paths.contains(p));
    let mut answered = HashSet::new();
    let mut prompts = Vec::new();
    for (path, log) in logs {
        let Some(launch) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix("codex-desktop-")).and_then(|n| n.get(..36)) else { continue };
        for event in &log.events {
            let key = (launch, event.request);
            if let Some((id, phase)) = &event.prompt {
                prompts.push((key, id, event.at, *phase));
            } else {
                answered.insert(key);
            }
        }
    }
    let mut pending = HashMap::new();
    for (key, id, at, phase) in prompts {
        if !answered.contains(&key) {
            let entry = pending.entry(id.clone()).or_insert((at, phase));
            if (at, phase.rank()) > (entry.0, entry.1.rank()) {
                *entry = (at, phase);
            }
        }
    }
    pending
}

#[test]
fn desktop_reviews_match_responses_across_processes_but_not_launches() {
    use std::fs;
    use std::io::Write;
    let root = std::env::temp_dir().join(format!("smooth-codex-reviews-{}", std::process::id()));
    let day = root.join("1970/01/01");
    fs::create_dir_all(&day).unwrap();
    let renderer = day.join("codex-desktop-12345678-1234-1234-1234-123456789abc-42.log");
    let host = day.join("codex-desktop-12345678-1234-1234-1234-123456789abc-52.log");
    let other = day.join("codex-desktop-12345678-1234-1234-1234-123456789abd-12.log");
    fs::write(
        &renderer,
        concat!(
            "1970-01-01T00:00:10.123Z info [electron-message-handler] [windows-review-request] reveal requested conversationId=one hostId=local method=mcpServer/elicitation/request requestId=7\n",
            "1970-01-01T00:00:11.456Z info [electron-message-handler] [desktop-notifications] show notification conversationId=two kind=permission requestId=8\n",
            "1970-01-01T00:00:12.000Z info [electron-message-handler] [desktop-notifications] show notification conversationId=three kind=question requestId=undefined\n",
        ),
    )
    .unwrap();
    let reply = "1970-01-01T00:00:13.000Z info [host-app-server-manager] Sending server response id=7 method=mcpServer/elicitation/request";
    fs::write(&other, format!("{reply}\n")).unwrap();
    fs::write(&host, reply).unwrap();
    let mut logs = HashMap::new();
    assert_eq!(read(&root, &mut logs, 1, 15), HashMap::from([("one".into(), (10, Phase::Approval)), ("two".into(), (11, Phase::Approval))]));
    writeln!(fs::OpenOptions::new().append(true).open(&host).unwrap()).unwrap();
    assert_eq!(read(&root, &mut logs, 1, 16), HashMap::from([("two".into(), (11, Phase::Approval))]));
    assert!(read(&root, &mut logs, 12, 17).is_empty());
    for path in [renderer, host, other] {
        fs::remove_file(path).unwrap();
    }
    for dir in day.ancestors().take(4) {
        fs::remove_dir(dir).unwrap();
    }
}
