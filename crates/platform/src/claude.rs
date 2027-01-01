//! The logs Claude Code keeps of its conversations on this computer, for what they say about tokens. Nothing is written there.
use smooth_core::store::write_atomic;
use smooth_core::usage::Ledger;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The folder with a folder for each project.
pub fn root() -> Option<PathBuf> {
    let home = own_folder().or_else(|| Some(profile()?.join(".claude")))?;
    Some(home.join("projects")).filter(|p| p.is_dir())
}
/// Where Claude Code keeps which account it is signed in with. The keys to it are in another file.
fn settings() -> Option<PathBuf> {
    Some(own_folder().or_else(profile)?.join(".claude.json"))
}
fn own_folder() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").filter(|p| !p.is_empty()).map(PathBuf::from)
}
fn profile() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

/// Helpers have folders of their own below that of a conversation.
const DEEP: u32 = 6;
/// A line that is longer is no answer.
const LONGEST: u64 = 16 << 20;
/// Less than this is read faster than it is searched.
const NEAR: u64 = 4 << 20;
/// How often what is known is written down. If that did not happen in time, the last of it is only read again.
const SAVE: Duration = Duration::from_secs(1800);

#[derive(Default)]
struct Kept {
    ledger: Ledger,
    saved: Option<Instant>,
    new: bool,
    /// The files that say whose the tokens are, and when each was written the last time it was read.
    whose: HashMap<PathBuf, SystemTime>,
}
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
static READY: AtomicBool = AtomicBool::new(false);

/// Whether the logs have been read once. That can take a while: there can be gigabytes of them.
pub fn ready() -> bool {
    READY.load(SeqCst)
}
/// It was switched off: nothing of it stays, here or on the disk.
pub fn forget(file: &Path) {
    if READY.swap(false, SeqCst) {
        *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let _ = std::fs::remove_file(file);
    }
}
/// Reads what was added to the logs, and has a look at all of it. `app` is the folder of the Claude app, and `file` is where that is kept until
/// the next start.
pub fn follow<T>(root: &Path, app: Option<&Path>, file: &Path, now: i64, look: impl FnOnce(&Ledger) -> T) -> T {
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let k = kept.get_or_insert_with(|| Kept { ledger: crate::util::read(file).map(|t| Ledger::load(&t)).unwrap_or_default(), ..Default::default() });
    whose(k, settings().as_deref(), app, now);
    k.new |= read_on(root, now - Ledger::KEPT, &mut k.ledger);
    if k.new && k.saved.is_none_or(|t| t.elapsed() > SAVE) {
        let _ = write_atomic(file, k.ledger.save().as_bytes());
        (k.saved, k.new) = (Some(Instant::now()), false);
    }
    READY.store(true, SeqCst);
    look(&k.ledger)
}

/// Finds out which account the tokens belong to. The app has its conversations with Claude Code in `<account>/<organization>/<conversation>.json`.
fn whose(k: &mut Kept, settings: Option<&Path>, app: Option<&Path>, now: i64) {
    let below = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten();
    let mut new = |path: PathBuf, written: std::io::Result<std::fs::Metadata>| {
        let written = written.ok()?.modified().ok()?;
        if k.whose.get(&path) == Some(&written) {
            return None;
        }
        let text = crate::util::read(&path)?;
        k.whose.insert(path, written);
        Some(text)
    };
    if let Some(text) = settings.and_then(|f| new(f.into(), f.metadata())) {
        k.ledger.signed_in(&text, now);
    }
    for organization in app.into_iter().flat_map(|a| below(&a.join("claude-code-sessions"))).flat_map(|account| below(&account.path())) {
        let id = organization.file_name();
        for f in below(&organization.path()).filter(|f| f.path().extension().is_some_and(|x| x == "json")) {
            if let Some(text) = new(f.path(), f.metadata()) {
                k.ledger.belongs(&text, &id.to_string_lossy());
            }
        }
    }
}
/// `true` if there was something new.
fn read_on(root: &Path, since: i64, ledger: &mut Ledger) -> bool {
    let mut logs = vec![];
    if below(root, DEEP, &mut logs).is_none() {
        // It is not there at the moment, which says nothing about what was in it.
        return false;
    }
    let mut new = false;
    for (path, len, written) in &logs {
        let place = *ledger.place(path);
        // Nothing in one that was not touched for so long can matter any more.
        if *len == place || (place == 0 && *written < since) {
            continue;
        }
        // One that is shorter than it was is another one. What was in the old one still counts, and only once.
        let from = if *len < place || place == 0 { begin(Path::new(path), *len, since) } else { place };
        let read = |l: &str| {
            ledger.read(l, since);
            true
        };
        let to = lines(Path::new(path), from, read).unwrap_or(place);
        new |= to != place;
        *ledger.place(path) = to;
    }
    ledger.tidy(logs.iter().map(|l| l.0.as_str()), since);
    new
}
/// The logs in a folder and those below: the path, the length, and when something was written. `None` if it cannot be read.
fn below(dir: &Path, deep: u32, found: &mut Vec<(String, u64, i64)>) -> Option<()> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        // Both come with the list, so no file has to be opened.
        let Ok(m) = e.metadata() else { continue };
        let path = e.path();
        if m.is_dir() && deep > 0 {
            below(&path, deep - 1, found);
        } else if m.is_file() && path.extension().is_some_and(|x| x == "jsonl") {
            let written = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
            found.push((path.to_string_lossy().into_owned(), m.len(), written));
        }
    }
    Some(())
}
/// About where a log gets as new as `since`. It only ever grows at its end, so what is old is in front, and of a long one that can be most.
fn begin(file: &Path, len: u64, since: i64) -> u64 {
    let (mut old, mut new) = (0, len);
    while new.saturating_sub(old) > NEAR {
        let middle = old + (new - old) / 2;
        let mut written = None;
        // It starts within a line, and some do not say when they were written.
        let next = lines(file, middle, |l| {
            written = Ledger::when(l);
            written.is_none()
        });
        match next {
            Some(next) if written.is_some_and(|t| t < since) => old = next,
            _ => new = middle,
        }
    }
    old
}
/// Gives every whole line from there on until `each` has enough, and tells where the last of them ended. One that is still being written
/// waits for the next look.
fn lines(file: &Path, from: u64, mut each: impl FnMut(&str) -> bool) -> Option<u64> {
    let mut f = File::open(file).ok()?;
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut f = BufReader::with_capacity(256 << 10, f);
    // `at` is where the last whole line ended, and `read` how much there was of the next one that was too long to keep.
    let (mut at, mut read, mut line) = (from, 0, vec![]);
    loop {
        line.clear();
        match f.by_ref().take(LONGEST).read_until(b'\n', &mut line) {
            Ok(n) if line.ends_with(b"\n") => {
                let more = std::str::from_utf8(&line).ok().filter(|_| read == 0).is_none_or(&mut each);
                at += read + n as u64;
                read = 0;
                if !more {
                    return Some(at);
                }
            }
            Ok(n) if n as u64 == LONGEST => read += n as u64,
            _ => return Some(at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn answer(id: &str) -> String {
        format!(r#"{{"message":{{"id":"{id}","model":"claude-opus-5-6","usage":{{"output_tokens":1}}}},"type":"assistant","timestamp":"2026-12-24T10:00:00Z"}}"#) + "\n"
    }
    /// How many answers of `answer` have been counted.
    fn count(l: &Ledger) -> usize {
        let v = l.save();
        v.split_once(r#""seen":{"#).unwrap().1.split_once('}').unwrap().0.matches('[').count()
    }

    #[test]
    fn reads_only_what_was_added() {
        let root = std::env::temp_dir().join(format!("smooth-claude-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let deep = root.join("project").join("conversation").join("subagents");
        std::fs::create_dir_all(&deep).unwrap();
        let (log, helper) = (root.join("project").join("a.jsonl"), deep.join("b.jsonl"));
        let add = |f: &Path, t: &str| File::options().create(true).append(true).open(f).unwrap().write_all(t.as_bytes()).unwrap();
        let mut l = Ledger::default();
        let mut look = |since| (read_on(&root, since, &mut l), count(&l));

        assert_eq!(look(0), (false, 0));
        add(&log, &answer("a"));
        add(&helper, &answer("b"));
        std::fs::write(root.join("project").join("notes.txt"), answer("x")).unwrap();
        assert_eq!(look(0), (true, 2));
        assert_eq!(look(0), (false, 2));
        // One line in two parts, and one that is damaged.
        let next = answer("c");
        add(&log, &format!("{{\"type\":\"assistant\"\n{}", &next[..30]));
        assert_eq!(look(0), (true, 2));
        assert_eq!(look(0), (false, 2));
        add(&log, &next[30..]);
        assert_eq!(look(0), (true, 3));
        // A new one in its place, with an answer that is known, and one that is gone.
        std::fs::write(&log, answer("c")).unwrap();
        std::fs::remove_file(&helper).unwrap();
        assert_eq!(look(0), (true, 3));
        add(&log, &answer("d"));
        assert_eq!(look(0), (true, 4));
        // While somebody holds on to it, it can wait.
        use std::os::windows::fs::OpenOptionsExt;
        let alone = File::options().append(true).share_mode(0).open(&log).unwrap();
        (&alone).write_all(answer("e").as_bytes()).unwrap();
        assert_eq!(look(0).1, 4);
        drop(alone);
        assert_eq!(look(0), (true, 5));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(look(0), (false, 5), "the folder is gone, but not what is known");
    }
    #[test]
    fn old_logs_are_not_even_opened() {
        let root = std::env::temp_dir().join(format!("smooth-claude-old-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.jsonl"), answer("a")).unwrap();
        let mut l = Ledger::default();
        assert!(!read_on(&root, crate::util::now() + 3600, &mut l));
        assert_eq!(count(&l), 0);
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn a_line_without_an_end_is_not_kept_in_memory() {
        let f = std::env::temp_dir().join(format!("smooth-claude-long-{}.jsonl", std::process::id()));
        let long = "x".repeat(LONGEST as usize + 10);
        std::fs::write(&f, format!("a\n{long}\nb\n{long}")).unwrap();
        let mut all = vec![];
        let to = lines(&f, 0, |l| {
            all.push(l.to_string());
            true
        });
        assert_eq!((all, to.unwrap()), (vec!["a\n".to_string(), "b\n".into()], 2 + long.len() as u64 + 1 + 2));
        let _ = std::fs::remove_file(f);
    }
    #[test]
    fn what_is_too_old_is_skipped() {
        let f = std::env::temp_dir().join(format!("smooth-claude-begin-{}.jsonl", std::process::id()));
        let filler = "x".repeat(60 << 10);
        // Every other line does not say when it was written.
        let all: Vec<String> = (1000..1400).flat_map(|t| [format!("{{\"timestamp\":{t},\"text\":\"{filler}\"}}\n"), format!("{{\"text\":\"{filler}\"}}\n")]).collect();
        std::fs::write(&f, all.concat()).unwrap();
        let len = f.metadata().unwrap().len();
        let at = |since: usize| all[..2 * (since - 1000)].iter().map(|l| l.len() as u64).sum::<u64>();
        for since in [1000, 1001, 1150, 1200, 1377, 1399] {
            let from = begin(&f, len, since as i64);
            assert!(from <= at(since) && at(since) - from <= NEAR, "{since}: {from} of {}", at(since));
            assert!(from == 0 || all.concat().as_bytes()[from as usize - 1] == b'\n', "it is where a line begins");
        }
        assert!(len - begin(&f, len, 9999) <= NEAR);
        std::fs::write(&f, format!("{filler}\n").repeat(200)).unwrap();
        assert_eq!(begin(&f, f.metadata().unwrap().len(), 1200), 0, "nothing says that it is old");
        let _ = std::fs::remove_file(f);
    }
    #[test]
    fn says_whose_the_tokens_are() {
        let app = std::env::temp_dir().join(format!("smooth-claude-whose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&app);
        let folder = app.join("claude-code-sessions").join("person").join("organization");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("local_1.json"), r#"{"cliSessionId":"one"}"#).unwrap();
        std::fs::write(folder.join("scheduled-tasks.json"), r#"{"scheduledTasks":[]}"#).unwrap();
        let settings = app.join(".claude.json");
        std::fs::write(&settings, r#"{"oauthAccount":{"accountUuid":"person","organizationUuid":"organization"}}"#).unwrap();
        let mut expected = Ledger::default();
        expected.signed_in(&std::fs::read_to_string(&settings).unwrap(), 7);
        expected.belongs(r#"{"cliSessionId":"one"}"#, "organization");
        let mut k = Kept::default();
        whose(&mut k, Some(&settings), Some(&app), 7);
        assert_eq!((&k.ledger, k.whose.len()), (&expected, 3));
        whose(&mut k, Some(&settings), Some(&app), 9);
        whose(&mut k, None, None, 9);
        assert_eq!(k.ledger, expected);
        let _ = std::fs::remove_dir_all(&app);
    }
}
