//! The threads of T3 Code, from the database it keeps on this computer, and the limits it knows. Nothing is written there.
use crate::sqlite::Db;
use crate::util::{read as text, reg_text, system, utf16};
use smooth_core::agents::{self, Agent};
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

#[path = "t3_query.rs"]
mod query;
mod reader;

/// The folder of T3 Code.
fn root() -> Option<PathBuf> {
    std::env::var_os("T3CODE_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".t3")))
}
fn database(root: &Path) -> PathBuf {
    root.join(r"userdata\statev2.sqlite")
}

/// Changes whenever something was written, and costs next to nothing to ask for. `None` when T3 Code has
/// not been used on this computer.
fn stamp(root: &Path) -> Option<(u64, SystemTime)> {
    let db = database(root);
    // New entries go to a second file first, which is not there while the program is closed. The time
    // in the folder lags behind, only an open file tells the real one.
    let m = File::open(db.with_extension("sqlite-wal")).or_else(|_| File::open(&db)).ok()?.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}

fn read(root: &Path) -> Option<Vec<Agent>> {
    let env = text(root.join(r"userdata\environment-id")).unwrap_or_default();
    let rows = Db::open(&database(root))?.rows(query::THREADS, query::DAYS)?;
    agents::t3(&env, rows)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReaderFile {
    pub distro: String,
    pub stamp: Option<String>,
}

/// Owned by the agent worker, so turning it off also closes the reader's input.
#[derive(Default)]
pub struct Follow {
    settings: Option<SystemTime>,
    wsl: Option<agents::Wsl>,
    at: Option<(u64, SystemTime)>,
    here: Option<Vec<Agent>>,
    there: Option<Vec<Agent>>,
    distro: Option<String>,
    reader: Option<reader::Reader>,
    tried: Option<Instant>,
    pub file: Option<ReaderFile>,
}

impl Follow {
    pub fn change_reader(&mut self, file: &ReaderFile, bytes: &'static [u8]) -> bool {
        let current = root().and_then(|r| text(r.join(r"userdata\desktop-settings.json"))).and_then(|t| agents::wsl(&t)).and_then(|w| w.distro.or_else(usual));
        if self.file.as_ref() != Some(file) || current.as_ref() != Some(&file.distro) {
            return false;
        }
        let done = reader::change(file, bytes);
        self.reader = None;
        self.tried = None;
        done
    }

    /// The first answer from either environment is a baseline, not a notification.
    pub fn look(&mut self, mut changed: impl FnMut(Option<Vec<Agent>>, bool)) {
        let Some(root) = root() else { return };
        let settings = root.join(r"userdata\desktop-settings.json");
        let written = settings.metadata().and_then(|m| m.modified()).ok();
        if self.settings != written {
            self.wsl = text(settings).and_then(|t| agents::wsl(&t));
            self.settings = written;
        }
        let at = if self.wsl.as_ref().is_some_and(|w| w.only) { None } else { stamp(&root) };
        let distro = self.wsl.as_ref().and_then(|w| w.distro.clone().or_else(usual));
        let first = self.here.is_none();
        let mut new = false;
        if self.distro != distro {
            self.reader = None;
            self.tried = None;
            self.file = None;
            self.distro = distro;
            new = self.there.take().is_some();
        }
        if self.at != at {
            if at.is_none() {
                self.here = None;
                self.at = None;
                new = true;
            } else if let Some(all) = read(&root) {
                self.here = Some(all);
                self.at = at;
                new = true;
            }
        }
        if new {
            changed(self.all(), first);
        }
        let Some(distro) = &self.distro else { return };
        if self.reader.is_none() {
            if self.tried.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
                return;
            }
            self.tried = Some(Instant::now());
            self.file = None;
            self.reader = reader::Reader::start(distro, &mut self.file);
        }
        let line = self.reader.as_mut().and_then(reader::Reader::poll);
        let line = line.as_deref().map(<[u8]>::trim_ascii);
        if matches!(line, Some(b"[]" | b"null")) {
            return;
        }
        let first = self.there.is_none();
        if let Some(all) = line.and_then(agents::from_wsl) {
            self.there = Some(all);
        } else {
            self.reader = None;
            self.tried = Some(Instant::now());
            if self.there.take().is_none() {
                return;
            }
        }
        changed(self.all(), first);
    }

    fn all(&self) -> Option<Vec<Agent>> {
        (self.here.is_some() || self.there.is_some()).then(|| self.here.iter().chain(&self.there).flatten().cloned().collect())
    }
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
    if let Some(b) = runs(&distro).then(|| ask(&["-d", &distro, "--exec", "sh", "-c", CACHES])).flatten() {
        files = String::from_utf8_lossy(&b).split('\0').filter(|t| !t.is_empty()).map(String::from).collect();
    }
    kept.insert(Kept { distro, files, at: Instant::now() }).files.clone()
}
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
    let mut c = Command::new(system("wsl.exe"));
    c.args(args).env_remove("WSL_UTF8").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0);
    c
}
/// What `wsl.exe` answers, if it does so in time, not at too great length, and all went well.
fn ask(args: &[&str]) -> Option<Vec<u8>> {
    exchange(args, &[])
}
fn exchange(args: &[&str], input: &'static [u8]) -> Option<Vec<u8>> {
    const MOST: u64 = 8 << 20;
    let mut p = wsl(args).stdin(if input.is_empty() { Stdio::null() } else { Stdio::piped() }).spawn().ok()?;
    let out = p.stdout.take()?;
    let stdin = p.stdin.take();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        if let Some(mut pipe) = stdin {
            if pipe.write_all(input).is_err() {
                return;
            }
        }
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
