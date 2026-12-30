//! What game launchers, the Microsoft Store and browsers are downloading.
//!
//! No account is asked for and nothing is put into another program. What is known comes from the files those programs
//! keep on this computer, from the list of processes, and from Windows itself. How far that goes differs from one to
//! the next; the README has the table.
//!
//! Brought over from Desktopsoftware by rafatahmed210907 (github.com/rafatahmed210907/desktopsoftware-claude, GPL-3.0).
use crate::util::{local_now, reg_keys, reg_text, reg_u32, to_local};
use crate::Post;
use smooth_core::config::DownloadSource as Source;
use smooth_core::date::Date;
use smooth_core::feeds::vdf;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};
use windows::core::*;
use windows::Management::Deployment::PackageManager;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Services::*;
use windows::Win32::System::WinRT::RoActivateInstance;
use windows::Win32::UI::Shell::FOLDERID_Downloads;
use windows_collections::IVectorView;

/// How often while something is downloading, while something only waits, and while there is nothing.
const STEP: Duration = Duration::from_secs(2);
const WAITING: Duration = Duration::from_secs(4);
const IDLE: Duration = Duration::from_secs(10);
/// How long a paused download stays.
const PAUSED_FOR: Duration = Duration::from_secs(600);
/// One that was watched for less than this has been seen by whoever started it: no word when it is done.
const WORTH_A_WORD: Duration = Duration::from_secs(20);
/// The points of the graph: the last minute.
pub const HISTORY: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Paused,
    Queued,
    Verifying,
    Installing,
}
impl State {
    pub fn at_work(self) -> bool {
        matches!(self, State::Running | State::Verifying | State::Installing)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    /// Says which one is meant, for as long as it lasts.
    pub key: String,
    pub name: String,
    pub source: Source,
    /// What the program is called: "Steam", "Edge".
    pub from: &'static str,
    /// Bytes that are here.
    pub done: u64,
    /// `None`: nobody says how much there is to come.
    pub total: Option<u64>,
    /// Bytes per second, smoothed.
    pub speed: f64,
    pub state: State,
    pub picture: Option<PathBuf>,
    pub can_pause: bool,
    /// The speed is what the program writes to the disk, and there is nothing else to know.
    pub disk: bool,
    /// The speed over the last minute, oldest first.
    pub history: Vec<f32>,
}
impl Download {
    fn new(key: String, name: String, source: Source, from: &'static str) -> Self {
        Download { key, name, source, from, done: 0, total: None, speed: 0.0, state: State::Running, picture: None, can_pause: false, disk: false, history: vec![] }
    }
    /// For tests and pictures.
    pub fn sample(key: &str, source: Source, from: &'static str) -> Self {
        Self::new(key.into(), key.into(), source, from)
    }
    /// 0–1, if the whole is known.
    pub fn share(&self) -> Option<f32> {
        self.total.filter(|t| *t > 0).map(|t| (self.done as f64 / t as f64).min(1.0) as f32)
    }
    /// Seconds until it is done, if that can be told.
    pub fn left(&self) -> Option<i64> {
        let t = self.total?;
        // Over the last twenty seconds, so that the time does not jump with every look.
        let lately: Vec<f64> = self.history.iter().rev().take(10).map(|v| *v as f64).filter(|v| *v > 0.0).collect();
        let speed = if lately.is_empty() { self.speed } else { lately.iter().sum::<f64>() / lately.len() as f64 };
        (self.state == State::Running && self.speed > 16_384.0 && speed > 16_384.0 && t > self.done).then(|| ((t - self.done) as f64 / speed).ceil() as i64)
    }
}

/// All of them as one.
#[derive(Debug, Default, PartialEq)]
pub struct Sum {
    pub done: u64,
    /// Of those that say how much they are: what is here of them, and how much they are. The others, such as
    /// downloads of browsers, are left out of the percent.
    pub known: u64,
    pub total: Option<u64>,
    pub speed: f64,
    pub history: Vec<f32>,
}
impl Sum {
    pub fn of(all: &[Download]) -> Sum {
        let mut s = Sum::default();
        let long = all.iter().map(|d| d.history.len()).max().unwrap_or(0);
        s.history = vec![0.0; long];
        for d in all {
            s.done += d.done;
            if let Some(t) = d.total {
                s.known += d.done;
                s.total = Some(s.total.unwrap_or(0) + t);
            }
            s.speed += d.speed;
            // Newest next to newest.
            for (to, v) in s.history.iter_mut().rev().zip(d.history.iter().rev()) {
                *to += v;
            }
        }
        s
    }
    pub fn share(&self) -> Option<f32> {
        self.total.filter(|t| *t > 0).map(|t| (self.known as f64 / t as f64).min(1.0) as f32)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub all: Vec<Download>,
    /// Those that have just finished.
    pub ready: Vec<Download>,
}

pub enum Cmd {
    /// Whether anybody wants to know.
    On(bool),
    Sources(Vec<Source>),
    /// Pause one, or go on with it. Only for those with `can_pause`.
    Pause(String, bool),
}

pub fn start(post: Post<Report>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("loads", move || {
        let mut memory = Memory::default();
        let (mut on, mut sources, mut last) = (false, Source::ALL.to_vec(), vec![]);
        // A time, not a wait: messages that change nothing must not put the next look off.
        let mut due = Instant::now();
        loop {
            let wait = if on { due.saturating_duration_since(Instant::now()) } else { Duration::from_secs(86_400) };
            match rx.recv_timeout(wait) {
                Ok(Cmd::On(now)) if now == on => continue,
                Ok(Cmd::On(now)) => {
                    on = now;
                    memory.rest();
                }
                Ok(Cmd::Sources(s)) if s == sources => continue,
                Ok(Cmd::Sources(s)) => sources = s,
                Ok(Cmd::Pause(key, pause)) => {
                    memory.store.pause(&key, pause);
                    std::thread::sleep(Duration::from_millis(300));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if on {
                let r = memory.look(&sources);
                due = Instant::now()
                    + if r.all.iter().any(|d| d.state.at_work()) || sources == [Source::Browsers] {
                        STEP
                    } else if r.all.is_empty() {
                        IDLE
                    } else {
                        WAITING
                    };
                if r.all != last || !r.ready.is_empty() {
                    last = r.all.clone();
                    post(r);
                }
            }
        }
    });
    tx
}

/// The browser this program is, by its file: as in `Download::from`.
pub fn browser(exe: &str) -> Option<&'static str> {
    let file = exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_ascii_lowercase();
    BROWSERS.iter().find(|b| b.0 == file).map(|b| b.1)
}

/// The folder browsers put their files in.
pub fn folder() -> String {
    crate::apps::known_dir(&FOLDERID_Downloads).map_or_else(String::new, |p| p.to_string_lossy().into_owned())
}

/// One of these, in the folder itself or in one with a long name in it, where Steam keeps newer ones.
fn picture(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    let folders: Vec<PathBuf> = std::iter::once(dir.to_path_buf()).chain(fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).take(16)).collect();
    names.iter().find_map(|name| folders.iter().map(|f| f.join(name)).find(|p| p.is_file()))
}

/// What one source has found: the downloads with the speed of this moment, and the keys of those that are done.
#[derive(Default)]
struct Found {
    all: Vec<Download>,
    finished: Vec<String>,
}

#[derive(Default)]
struct Memory {
    procs: Procs,
    tracks: Tracks,
    steam: Steam,
    epic: Epic,
    web: Web,
    busy: HashMap<&'static str, Busy>,
    store: Store,
}

impl Memory {
    /// Nothing was watched for a while, so there is no speed to be had from before.
    fn rest(&mut self) {
        self.procs = Procs::default();
        self.web.at = None;
    }
    fn look(&mut self, sources: &[Source]) -> Report {
        let on = |s| sources.contains(&s);
        let mut found = Found::default();
        if *sources == [Source::Browsers] && self.web.idle() {
            return self.tracks.settle(found, Instant::now());
        }
        if sources.iter().any(|s| *s != Source::Store) {
            self.procs.look();
        }
        if on(Source::Steam) {
            self.steam.look(&self.procs, &mut found);
        }
        if on(Source::Epic) {
            self.epic.look(&self.procs, &mut found);
        }
        if on(Source::Store) {
            self.store.look(&mut found);
        }
        for (source, from, programs) in ACTIVITY {
            if on(source) {
                let rate = self.procs.rate(|p| programs.contains(&p.file.as_str()) && (p.file != "agent.exe" || battle_net(p.pid)));
                if let Some(d) = self.busy.entry(from).or_default().step(rate, self.procs.secs, Instant::now()) {
                    found.all.push(Download { done: d, speed: rate, disk: true, ..Download::new(from.into(), from.into(), source, from) });
                }
            }
        }
        if on(Source::Browsers) {
            self.web.look(&self.procs, &mut found);
        }
        self.tracks.settle(found, Instant::now())
    }
}

// Processes.

struct Proc {
    pid: u32,
    /// In small letters.
    file: String,
    /// Bytes per second written since the last look.
    write: f64,
}

#[derive(Default)]
struct Procs {
    all: Vec<Proc>,
    written: HashMap<u32, u64>,
    at: Option<Instant>,
    /// Since the look before.
    secs: f64,
}
impl Procs {
    fn look(&mut self) {
        let now = Instant::now();
        self.secs = self.at.map_or(0.0, |t| (now - t).as_secs_f64());
        self.at = Some(now);
        let list = crate::writes::all();
        let before = std::mem::take(&mut self.written);
        self.written = list.iter().map(|p| (p.0, p.2)).collect();
        let secs = self.secs;
        self.all = list
            .into_iter()
            .map(|(pid, file, w)| Proc { pid, file: file.to_lowercase(), write: before.get(&pid).filter(|_| secs > 0.2).map_or(0.0, |b| w.saturating_sub(*b) as f64 / secs) })
            .collect();
    }
    fn runs(&self, file: &str) -> bool {
        self.all.iter().any(|p| p.file == file)
    }
    fn rate(&self, which: impl Fn(&Proc) -> bool) -> f64 {
        self.all.iter().filter(|p| which(p)).map(|p| p.write).sum()
    }
}

// Those of which only their writing to the disk is to be seen.

const ACTIVITY: [(Source, &str, &[&str]); 4] = [
    (Source::Ea, "EA app", &["eadesktop.exe", "eabackgroundservice.exe"]),
    (Source::Ubisoft, "Ubisoft Connect", &["upc.exe"]),
    (Source::BattleNet, "Battle.net", &["agent.exe"]),
    (Source::Gog, "GOG Galaxy", &["galaxyclient.exe"]),
];

/// Many programs call a helper `Agent.exe`.
fn battle_net(pid: u32) -> bool {
    crate::util::process_path(pid).is_some_and(|p| p.to_lowercase().contains("battle.net"))
}

/// Writing this much twice in a row is a download; less than `STILL` for half a minute is the end of it.
const BUSY: f64 = 1_048_576.0;
const STILL: f64 = 204_800.0;

#[derive(Default)]
struct Busy {
    over: u8,
    written: f64,
    last: Option<Instant>,
}
impl Busy {
    /// How much has been written, while there is something to show.
    fn step(&mut self, rate: f64, secs: f64, now: Instant) -> Option<u64> {
        if let Some(last) = self.last {
            if rate >= STILL {
                self.last = Some(now);
                self.written += rate * secs;
            } else if now.duration_since(last) > Duration::from_secs(30) {
                *self = Busy::default();
            }
        } else if rate >= BUSY {
            self.over += 1;
            self.written += rate * secs;
            if self.over >= 2 {
                self.last = Some(now);
            }
        } else {
            (self.over, self.written) = (0, 0.0);
        }
        self.last.map(|_| self.written as u64)
    }
}

// Steam.

#[derive(Clone, Debug, Default, PartialEq)]
struct Manifest {
    name: String,
    flags: u64,
    to_download: u64,
    downloaded: u64,
    to_stage: u64,
}
impl Manifest {
    fn parse(t: &str) -> Option<Manifest> {
        let one = |k| vdf(t, k).into_iter().next();
        let number = |k| one(k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        Some(Manifest {
            name: one("name")?.to_string(),
            flags: one("StateFlags")?.parse().ok()?,
            to_download: number("BytesToDownload"),
            downloaded: number("BytesDownloaded"),
            to_stage: number("BytesToStage"),
        })
    }
    /// Installed, and nothing is asked of it.
    fn done(&self) -> bool {
        self.flags & INSTALLED != 0 && self.flags & (REQUIRED | RUNNING | PAUSED | STARTED) == 0
    }
}
// The bits of `StateFlags`.
const REQUIRED: u64 = 2;
const INSTALLED: u64 = 4;
const RUNNING: u64 = 256;
const PAUSED: u64 = 512;
const STARTED: u64 = 1024;
const VALIDATING: u64 = 1 << 17;
const DOWNLOADING: u64 = 1 << 20;
const STAGING: u64 = 1 << 21;
const COMMITTING: u64 = 1 << 22;

/// What it does, and from which moment on how much of it was there.
type AppLog = (Option<State>, Option<(i64, u64)>);
/// What Steam's `content_log.txt` has told so far.
#[derive(Default)]
struct Log {
    /// By app.
    apps: HashMap<u32, AppLog>,
    /// Local time and bytes per second; Steam says one about every minute.
    rates: VecDeque<(i64, f64)>,
}
impl Log {
    fn feed(&mut self, text: &str) {
        for line in text.lines() {
            let Some((at, rest)) = stamp(line) else { continue };
            // Steam starts. What it said before counts no more: after a crash or a power cut it never took it back.
            if rest.starts_with("Client version: ") {
                *self = Log::default();
                continue;
            }
            if let Some(r) = rest.strip_prefix("Current download rate: ") {
                if let Some(mbps) = r.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()) {
                    self.rates.push_back((at, mbps * 1e6 / 8.0));
                    while self.rates.len() > 2000 {
                        self.rates.pop_front();
                    }
                }
                continue;
            }
            let Some((id, what)) = rest.strip_prefix("AppID ").and_then(|r| r.split_once(' ')) else { continue };
            let Ok(id) = id.parse::<u32>() else { continue };
            let app = self.apps.entry(id).or_default();
            if let Some(s) = what.strip_prefix("state changed : ") {
                app.0 = if s.contains("Suspended") || s.contains("Update Paused") {
                    Some(State::Paused)
                } else if s.contains("Update Running") {
                    // What kind of work, the other lines say.
                    app.0.filter(|s| s.at_work()).or(Some(State::Running))
                } else if s.contains("Update Queued") || s.contains("Update Required") {
                    Some(State::Queued)
                } else {
                    None
                };
            } else if let Some(s) = what.strip_prefix("App update changed : ") {
                if s.contains("Stopping") {
                } else if s.contains("Downloading") {
                    app.0 = Some(State::Running);
                } else if s.contains("Verifying") {
                    app.0 = Some(State::Verifying);
                } else if s.contains("Committing") {
                    app.0 = Some(State::Installing);
                }
            } else if let Some(s) = what.strip_prefix("update started : download ") {
                if let Some(done) = s.split('/').next().and_then(|v| v.parse().ok()) {
                    app.1 = Some((at, done));
                }
            }
        }
    }
}
/// `[2026-12-28 20:16:44] …` → that moment in seconds of local time, and the rest.
fn stamp(line: &str) -> Option<(i64, &str)> {
    let (when, rest) = line.strip_prefix('[')?.split_once("] ")?;
    let (day, time) = when.split_once(' ')?;
    let mut t = time.split(':').map(|v| v.parse::<i64>().ok());
    let (h, m, s) = (t.next()??, t.next()??, t.next()??);
    Some((Date::parse(day)?.at(h * 60 + m) + s, rest))
}

/// How much is here now: what was there at `base`, plus the rates told since, plus the speed of this moment since the last
/// of those. A silence of more than a little over a minute is not counted: Steam was not downloading then.
fn progress(base: (i64, u64), rates: &VecDeque<(i64, f64)>, speed: f64, now: i64, total: u64) -> u64 {
    let (mut at, mut done) = (base.0, base.1 as f64);
    for &(t, r) in rates.iter().filter(|r| r.0 > base.0) {
        done += r * (t - at).clamp(0, 70) as f64;
        at = t;
    }
    done += speed * (now - at).clamp(0, 70) as f64;
    (done as u64).min(total.saturating_sub(1).max(base.1))
}

/// What one app of Steam does: what the log said last, or else what the manifest says.
fn steam_state(log: Option<State>, flags: u64) -> State {
    match log {
        _ if flags & PAUSED != 0 => State::Paused,
        Some(s) => s,
        None if flags & VALIDATING != 0 => State::Verifying,
        None if flags & COMMITTING != 0 => State::Installing,
        None if flags & (RUNNING | DOWNLOADING | STAGING) != 0 => State::Running,
        None => State::Queued,
    }
}

const STEAM_APPS: &str = r"Software\Valve\Steam\Apps";
/// The last part of the log is enough to begin with.
const TAIL: u64 = 2 << 20;

#[derive(Default)]
struct Steam {
    log: Log,
    read: u64,
    /// By app: its manifest, and when it was written.
    manifests: HashMap<u32, (PathBuf, SystemTime, Manifest)>,
    covers: HashMap<u32, Option<PathBuf>>,
    libs: Vec<PathBuf>,
    libs_at: Option<Instant>,
    /// Those that were seen downloading, until they are done.
    seen: HashSet<u32>,
}
impl Steam {
    fn look(&mut self, procs: &Procs, out: &mut Found) {
        if !procs.runs("steam.exe") {
            return;
        }
        let Some(root) = reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath").map(PathBuf::from) else { return };
        let mut ids: HashSet<u32> =
            reg_keys(HKEY_CURRENT_USER, STEAM_APPS).iter().filter_map(|k| k.parse().ok()).filter(|id| reg_u32(HKEY_CURRENT_USER, &format!(r"{STEAM_APPS}\{id}"), "Updating") == Some(1)).collect();
        ids.extend(&self.seen);
        if ids.is_empty() {
            return;
        }
        if self.libs_at.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            self.libs = crate::apps::steam_libs();
            self.libs_at = Some(Instant::now());
        }
        self.read_log(&root.join("logs/content_log.txt"));
        let now = local_now();
        let written = procs.rate(|p| p.file == "steam.exe");
        let mut ids: Vec<u32> = ids.into_iter().collect();
        ids.sort_unstable();
        for id in ids {
            let Some((changed, m)) = self.manifest(id) else { continue };
            let key = format!("steam:{id}");
            if m.done() {
                if self.seen.remove(&id) {
                    out.finished.push(key);
                }
                continue;
            }
            let (said, anchor) = self.log.apps.get(&id).copied().unwrap_or_default();
            let state = steam_state(said, m.flags);
            let mut d = Download::new(key, m.name.clone(), Source::Steam, "Steam");
            d.state = state;
            d.total = (m.to_download > 0).then_some(m.to_download);
            // What is written is the game unpacked: less than that came over the line.
            if state == State::Running {
                d.speed = written * if m.to_stage > 0 { (m.to_download as f64 / m.to_stage as f64).min(1.0) } else { 1.0 };
            }
            let kept = (to_local(changed.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64)), m.downloaded);
            // The log is newer while Steam runs; the manifest is written when it starts, pauses and ends.
            let base = anchor.filter(|a| !(kept.0 > a.0 && kept.1 > a.1)).unwrap_or(kept);
            // Since the last line of the log: at the rate it told, which is steadier than that of this moment.
            let told = self.log.rates.back().filter(|r| r.0 > base.0 && now - r.0 <= 70).map(|r| r.1);
            let since = if procs.secs > 0.0 && d.speed < STILL { 0.0 } else { told.unwrap_or(d.speed) };
            d.done = if state == State::Running && anchor.is_some() { progress(base, &self.log.rates, since, now, m.to_download) } else { m.downloaded };
            d.picture = self.covers.entry(id).or_insert_with(|| cover(&root.join(format!("appcache/librarycache/{id}")))).clone();
            if state.at_work() {
                self.seen.insert(id);
            }
            out.all.push(d);
        }
    }
    fn manifest(&mut self, id: u32) -> Option<(SystemTime, Manifest)> {
        let known = self.manifests.get(&id).map(|m| m.0.clone()).filter(|p| p.is_file());
        let path = known.or_else(|| self.libs.iter().map(|l| l.join(format!("steamapps/appmanifest_{id}.acf"))).find(|p| p.is_file()))?;
        let changed = fs::metadata(&path).ok()?.modified().ok()?;
        match self.manifests.get(&id) {
            Some((p, t, m)) if *p == path && *t == changed => Some((changed, m.clone())),
            last => {
                // While Steam rewrites it, the one from before stands.
                let m = fs::read_to_string(&path).ok().and_then(|t| Manifest::parse(&t)).or_else(|| last.map(|l| l.2.clone()))?;
                self.manifests.insert(id, (path, changed, m.clone()));
                Some((changed, m))
            }
        }
    }
    /// Only what has been added since the last time.
    fn read_log(&mut self, path: &Path) {
        let Ok(mut f) = fs::File::open(path) else { return };
        let Ok(long) = f.metadata().map(|m| m.len()) else { return };
        if long < self.read {
            (self.read, self.log) = (0, Log::default());
        }
        let from = self.read.max(long.saturating_sub(TAIL));
        let mut b = vec![];
        if from >= long || f.seek(SeekFrom::Start(from)).is_err() || f.take(long - from).read_to_end(&mut b).is_err() {
            return;
        }
        // Whole lines only; the rest next time.
        if let Some(end) = b.iter().rposition(|c| *c == b'\n') {
            self.log.feed(&String::from_utf8_lossy(&b[..=end]));
            self.read = from + end as u64 + 1;
        }
    }
}
/// The wide picture of a game, among what Steam keeps for its library. Newer ones lie in folders with long names.
fn cover(dir: &Path) -> Option<PathBuf> {
    picture(dir, &["library_header.jpg", "header.jpg", "library_hero.jpg"])
}

// Epic Games.

#[derive(Clone, Debug, PartialEq)]
struct Item {
    app: String,
    name: String,
    folder: PathBuf,
    size: u64,
    incomplete: bool,
}
impl Item {
    fn parse(t: &str) -> Option<Item> {
        let v: serde_json::Value = serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()?;
        let text = |k| v.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty());
        Some(Item {
            app: text("AppName")?.into(),
            name: text("DisplayName")?.into(),
            folder: text("InstallLocation")?.into(),
            size: v.get("InstallSize").and_then(|v| v.as_u64()).unwrap_or(0),
            incomplete: v.get("bIsIncompleteInstall").and_then(|v| v.as_bool()).unwrap_or(false),
        })
    }
}

/// How often a game folder is added up.
const MEASURE: Duration = Duration::from_secs(10);

struct Folder {
    size: u64,
    at: Instant,
    grew: Option<Instant>,
}

#[derive(Default)]
struct Epic {
    folders: HashMap<String, Folder>,
}
impl Epic {
    fn look(&mut self, procs: &Procs, out: &mut Found) {
        if !procs.runs("epicgameslauncher.exe") {
            return;
        }
        let Some(base) = std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join(r"Epic\EpicGamesLauncher\Data\Manifests")) else { return };
        // Those on their way are in `Pending` too, or only there.
        let mut items: HashMap<String, Item> = HashMap::new();
        for dir in [base.join("Pending"), base] {
            for e in fs::read_dir(dir).into_iter().flatten().flatten().take(500) {
                if e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("item")) {
                    if let Some(i) = fs::read_to_string(e.path()).ok().and_then(|t| Item::parse(&t)) {
                        items.insert(i.app.clone(), i);
                    }
                }
            }
        }
        for app in self.folders.keys() {
            if items.get(app).is_some_and(|i| !i.incomplete) {
                out.finished.push(format!("epic:{app}"));
            }
        }
        self.folders.retain(|app, _| items.get(app).is_some_and(|i| i.incomplete));
        let now = Instant::now();
        let mut open: Vec<&Item> = items.values().filter(|i| i.incomplete).collect();
        open.sort_by(|a, b| a.name.cmp(&b.name));
        for i in &open {
            let f = self.folders.entry(i.app.clone()).or_insert_with(|| Folder { size: folder_size(&i.folder), at: now, grew: None });
            if now - f.at >= MEASURE {
                let size = folder_size(&i.folder);
                if size > f.size {
                    f.grew = Some(now);
                }
                (f.size, f.at) = (size, now);
            }
        }
        // One at a time: the one whose folder grew last.
        let current = open.iter().filter_map(|i| Some((self.folders.get(&i.app)?.grew?, i.app.as_str()))).max().map(|c| c.1).or_else(|| (open.len() == 1).then(|| open[0].app.as_str()));
        let written = procs.rate(|p| p.file == "epicgameslauncher.exe");
        for i in &open {
            let Some(f) = self.folders.get(&i.app) else { continue };
            let mut d = Download::new(format!("epic:{}", i.app), i.name.clone(), Source::Epic, "Epic Games");
            d.done = f.size;
            // For an update the folder is as large as the game already: then nobody knows how much is to come.
            d.total = (i.size > 0 && f.size < i.size / 100 * 99).then_some(i.size);
            d.state = if current != Some(i.app.as_str()) {
                State::Queued
            } else if written > STILL {
                State::Running
            } else {
                State::Paused
            };
            d.speed = if d.state == State::Running { written } else { 0.0 };
            out.all.push(d);
        }
    }
}
/// All the files in a folder, as far as that is quick.
fn folder_size(dir: &Path) -> u64 {
    let (mut sum, mut seen, mut open) = (0, 0, vec![dir.to_path_buf()]);
    while let Some(d) = open.pop() {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            seen += 1;
            if seen > 20_000 {
                return sum;
            }
            // Links are not followed: they may lead anywhere.
            match e.metadata() {
                Ok(m) if m.is_dir() => open.push(e.path()),
                Ok(m) if m.is_file() => sum += m.len(),
                _ => {}
            }
        }
    }
    sum
}

// The Microsoft Store and the Xbox app, which go through the same queue of Windows.

// The bindings for Rust leave `Windows.ApplicationModel.Store.Preview.InstallControl` out, so what is used of it is
// written down here, in the order and with the numbers Windows' own metadata (`WinMetadata`) gives.
#[interface("9353e170-8441-4b45-bd72-7c2fa925beee")]
unsafe trait IAppInstallManager: IUnknown {
    // The three of every Windows Runtime object.
    unsafe fn iids(&self) -> HRESULT;
    unsafe fn class(&self) -> HRESULT;
    unsafe fn trust(&self) -> HRESULT;
    unsafe fn items(&self, out: *mut Option<IVectorView<IInspectable>>) -> HRESULT;
}
#[interface("49d3dfab-168a-4cbf-a93a-9e448c82737d")]
unsafe trait IAppInstallItem: IUnknown {
    // The three of every Windows Runtime object.
    unsafe fn iids(&self) -> HRESULT;
    unsafe fn class(&self) -> HRESULT;
    unsafe fn trust(&self) -> HRESULT;
    unsafe fn product_id(&self, out: *mut HSTRING) -> HRESULT;
    unsafe fn family(&self, out: *mut HSTRING) -> HRESULT;
    unsafe fn install_type(&self) -> HRESULT;
    unsafe fn user_initiated(&self) -> HRESULT;
    unsafe fn status(&self, out: *mut Option<IInspectable>) -> HRESULT;
    unsafe fn cancel(&self) -> HRESULT;
    unsafe fn pause(&self) -> HRESULT;
    unsafe fn restart(&self) -> HRESULT;
}
#[interface("936dccfa-2450-4126-88b1-6127a644dd5c")]
unsafe trait IAppInstallStatus: IUnknown {
    // The three of every Windows Runtime object.
    unsafe fn iids(&self) -> HRESULT;
    unsafe fn class(&self) -> HRESULT;
    unsafe fn trust(&self) -> HRESULT;
    unsafe fn state(&self, out: *mut i32) -> HRESULT;
    unsafe fn size(&self, out: *mut u64) -> HRESULT;
    unsafe fn downloaded(&self, out: *mut u64) -> HRESULT;
}

/// What an app in the queue says about itself.
struct App {
    item: IAppInstallItem,
    id: String,
    family: String,
    /// `AppInstallState`.
    state: i32,
    done: u64,
    size: u64,
}
impl App {
    fn read(item: IInspectable) -> Option<App> {
        let item: IAppInstallItem = item.cast().ok()?;
        unsafe {
            let (mut id, mut family, mut status) = (HSTRING::new(), HSTRING::new(), None);
            item.product_id(&mut id).ok().ok()?;
            let _ = item.family(&mut family);
            item.status(&mut status).ok().ok()?;
            let status: IAppInstallStatus = status?.cast().ok()?;
            let (mut state, mut size, mut done) = (0, 0, 0);
            status.state(&mut state).ok().ok()?;
            let _ = status.size(&mut size);
            let _ = status.downloaded(&mut done);
            Some(App { item, id: id.to_string(), family: family.to_string(), state, done, size })
        }
    }
}

const COMPLETED: i32 = 6;
const CANCELED: i32 = 7;
/// What an `AppInstallState` means here.
fn store_state(s: i32) -> State {
    match s {
        // Starting, asking for the licence, downloading, restoring.
        1..=4 => State::Running,
        5 => State::Installing,
        // Waiting its turn, or ready to begin.
        0 | 13 => State::Queued,
        _ => State::Paused,
    }
}

/// A word about an app of the Store only when it is this large: they update small ones all day.
const LARGE: u64 = 100 << 20;

#[derive(Default)]
struct Store {
    manager: Option<IAppInstallManager>,
    names: HashMap<String, String>,
    /// By product: how much was here, of how much, and when.
    last: HashMap<String, (u64, u64, Instant)>,
}
impl Store {
    fn apps(&mut self) -> Vec<App> {
        if self.manager.is_none() {
            self.manager = unsafe { RoActivateInstance(h!("Windows.ApplicationModel.Store.Preview.InstallControl.AppInstallManager")) }.and_then(|m| m.cast()).ok();
        }
        let mut list = None;
        let Some(m) = &self.manager else { return vec![] };
        if unsafe { m.items(&mut list) }.is_err() {
            return vec![];
        }
        let Some(list) = list else { return vec![] };
        (0..list.Size().unwrap_or(0).min(50)).filter_map(|i| App::read(list.GetAt(i).ok()?)).collect()
    }
    fn look(&mut self, out: &mut Found) {
        // The service of Windows that installs them only runs while there is something to do.
        if self.last.is_empty() && !service_runs(w!("InstallService")) {
            return;
        }
        let now = Instant::now();
        let mut there = HashSet::new();
        for app in self.apps() {
            let key = format!("store:{}", app.id);
            match app.state {
                CANCELED => {
                    self.last.remove(&app.id);
                    continue;
                }
                COMPLETED => {
                    if self.last.remove(&app.id).is_some_and(|l| l.0 >= LARGE) {
                        out.finished.push(key);
                    }
                    continue;
                }
                _ => {}
            }
            let name = self.names.entry(app.family.clone()).or_insert_with(|| package_name(&app.family).unwrap_or_default()).clone();
            let mut d = Download::new(key, if name.is_empty() { "Microsoft Store".into() } else { name }, Source::Store, "Microsoft Store");
            d.done = app.done;
            d.total = Some(app.size).filter(|t| *t > 0);
            d.state = store_state(app.state);
            d.can_pause = true;
            d.speed = self.last.get(&app.id).filter(|_| d.state == State::Running).map_or(0.0, |(was, _, at)| app.done.saturating_sub(*was) as f64 / (now - *at).as_secs_f64().max(0.5));
            self.last.insert(app.id.clone(), (app.done, app.size, now));
            there.insert(app.id);
            out.all.push(d);
        }
        // Gone from the queue with nearly all of it here: installed. Otherwise it was called off.
        for (id, (done, size, _)) in &self.last {
            if !there.contains(id) && *done >= LARGE && *done >= *size / 10 * 9 {
                out.finished.push(format!("store:{id}"));
            }
        }
        self.last.retain(|id, _| there.contains(id));
    }
    fn pause(&mut self, key: &str, pause: bool) {
        let Some(id) = key.strip_prefix("store:") else { return };
        for app in self.apps().into_iter().filter(|a| a.id == id) {
            // Refused for some, such as updates Windows insists on: then it simply goes on.
            unsafe {
                let _ = if pause { app.item.pause() } else { app.item.restart() };
            }
        }
    }
}
fn package_name(family: &str) -> Option<String> {
    let found = PackageManager::new().ok()?.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family)).ok()?;
    let name = found.into_iter().next()?.DisplayName().ok()?.to_string();
    (!name.is_empty()).then_some(name)
}
fn service_runs(name: PCWSTR) -> bool {
    unsafe {
        let Ok(all) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) else { return false };
        let mut runs = false;
        if let Ok(one) = OpenServiceW(all, name, SERVICE_QUERY_STATUS) {
            let mut s = SERVICE_STATUS::default();
            runs = QueryServiceStatus(one, &mut s).is_ok() && s.dwCurrentState == SERVICE_RUNNING;
            let _ = CloseServiceHandle(one);
        }
        let _ = CloseServiceHandle(all);
        runs
    }
}

// Browsers.

const BROWSERS: [(&str, &str); 5] = [("msedge.exe", "Edge"), ("chrome.exe", "Chrome"), ("brave.exe", "Brave"), ("opera.exe", "Opera"), ("firefox.exe", "Firefox")];

#[derive(Debug, PartialEq)]
enum Partial {
    Chromium,
    Firefox,
    Opera,
}
/// The kind of an unfinished file, and the name it will have if that can be told from it.
fn partial(file: &str) -> Option<(Partial, Option<String>)> {
    let (stem, ext) = file.rsplit_once('.')?;
    let kind = match ext.to_ascii_lowercase().as_str() {
        "crdownload" => Partial::Chromium,
        "part" => Partial::Firefox,
        "opdownload" => Partial::Opera,
        _ => return None,
    };
    if stem.is_empty() || stem.starts_with("Unconfirmed ") {
        return Some((kind, None));
    }
    let mut name = stem.to_string();
    if kind == Partial::Firefox {
        // `setup.Ab3dE9-x.exe.part`: eight signs of its own stand before the ending.
        if let Some((head, end)) = stem.rsplit_once('.') {
            if let Some((start, odd)) = head.rsplit_once('.') {
                if odd.len() == 8 && odd.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                    name = format!("{start}.{end}");
                }
            }
        }
    }
    Some((kind, Some(name)))
}

struct Part {
    size: u64,
    grew: Option<Instant>,
    /// What the browser has written down about it, and how often that was looked for.
    noted: Option<crate::webload::Noted>,
    asked: u8,
}

/// So many looks a browser has to write down how large a file is.
const ASK: u8 = 15;

#[derive(Default)]
struct Web {
    files: HashMap<String, Part>,
    at: Option<Instant>,
}
impl Web {
    fn look(&mut self, procs: &Procs, out: &mut Found) {
        let running: Vec<&str> = BROWSERS.iter().filter(|b| procs.runs(b.0)).map(|b| b.1).collect();
        if running.is_empty() {
            return;
        }
        let Some(dir) = crate::apps::known_dir(&FOLDERID_Downloads) else { return };
        self.look_in(&dir, &running, crate::webload::find, out);
    }
    /// Is there anything to look at? Asking that costs next to nothing.
    fn idle(&self) -> bool {
        let Some(dir) = crate::apps::known_dir(&FOLDERID_Downloads) else { return true };
        self.files.is_empty() && !fs::read_dir(dir).into_iter().flatten().flatten().any(|e| partial(&e.file_name().to_string_lossy()).is_some())
    }
    fn look_in(&mut self, dir: &Path, running: &[&'static str], note: impl Fn(&str) -> Option<crate::webload::Noted>, out: &mut Found) {
        let now = Instant::now();
        let secs = self.at.map_or(0.0, |t| (now - t).as_secs_f64());
        self.at = Some(now);
        let mut there = HashSet::new();
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            let Some((kind, name)) = partial(&file) else { continue };
            // The listing is behind for a file that is being written; the file itself is not.
            let Ok(meta) = fs::metadata(e.path()) else { continue };
            if !meta.is_file() {
                continue;
            }
            let size = meta.len();
            let fresh = meta.modified().ok().and_then(|t| t.elapsed().ok()).is_none_or(|age| age < Duration::from_secs(30));
            let was = self.files.get(&file);
            let speed = was.filter(|_| secs > 0.2).map_or(0.0, |w| size.saturating_sub(w.size) as f64 / secs);
            let grew = match was {
                Some(w) if size > w.size => Some(now),
                Some(w) => w.grew,
                None => fresh.then_some(now),
            };
            let (mut noted, mut asked) = was.map_or((None, 0), |w| (w.noted.clone(), w.asked));
            // It is there a moment after the start. A server that does not say how much it is never will.
            if noted.as_ref().is_none_or(|n| n.total.is_none()) && asked < ASK && grew.is_some() {
                asked += 1;
                noted = note(&file).or(noted);
            }
            let known = noted.clone();
            self.files.insert(file.clone(), Part { size, grew, noted, asked });
            there.insert(file.clone());
            // One left over from long ago is not a download.
            let Some(grew) = grew else { continue };
            let chromium: Vec<_> = running.iter().filter(|b| matches!(**b, "Edge" | "Chrome" | "Brave")).collect();
            let from = match kind {
                Partial::Firefox => "Firefox",
                Partial::Opera => "Opera",
                Partial::Chromium if chromium.len() == 1 => chromium[0],
                Partial::Chromium => "Browser",
            };
            let from = known.as_ref().map_or(from, |k| k.from);
            let name = name.or(known.as_ref().and_then(|k| k.target.clone()));
            let mut d = Download::new(format!("web:{file}"), name.unwrap_or_else(|| "Download".into()), Source::Browsers, from);
            d.total = known.and_then(|k| k.total).filter(|t| *t >= size);
            d.done = size;
            d.speed = speed;
            d.state = if now - grew < Duration::from_secs(8) { State::Running } else { State::Paused };
            out.all.push(d);
        }
        // Gone, and the file it was to become is there: done. Otherwise it was called off.
        for (file, p) in &self.files {
            if !there.contains(file) && p.grew.is_some() {
                let target = p.noted.as_ref().and_then(|n| n.target.clone()).or_else(|| partial(file).and_then(|x| x.1));
                if target.is_some_and(|t| fs::metadata(dir.join(t)).is_ok_and(|m| m.len() > 0)) {
                    out.finished.push(format!("web:{file}"));
                }
            }
        }
        self.files.retain(|f, _| there.contains(f));
        out.all.sort_by(|a, b| a.key.cmp(&b.key));
    }
}

// Putting it together.

struct Track {
    shown: Download,
    since: Instant,
    ran: Option<Instant>,
    missed: u8,
}

#[derive(Default)]
struct Tracks(Vec<Track>);
impl Tracks {
    /// Smooths the speeds, keeps the history, and says which are worth showing and which have finished.
    fn settle(&mut self, found: Found, now: Instant) -> Report {
        let mut ready = vec![];
        for key in &found.finished {
            if let Some(n) = self.0.iter().position(|t| t.shown.key == *key) {
                let t = self.0.remove(n);
                if t.ran.is_some() && now.duration_since(t.since) >= WORTH_A_WORD {
                    ready.push(t.shown);
                }
            }
        }
        for t in &mut self.0 {
            t.missed += 1;
        }
        for mut d in found.all {
            let n = self.0.iter().position(|t| t.shown.key == d.key);
            let raw = d.speed;
            if let Some(t) = n.map(|n| &self.0[n]) {
                let was = &t.shown;
                d.speed = match d.state {
                    State::Running if was.speed > 0.0 => was.speed * 0.65 + raw * 0.35,
                    State::Running => raw,
                    _ => 0.0,
                };
                // A guess that was a little high does not go back.
                if d.total == was.total && d.done < was.done && d.state != State::Verifying {
                    d.done = was.done;
                }
                d.history = was.history.clone();
            } else if d.state != State::Running {
                d.speed = 0.0;
            }
            d.history.push(d.speed as f32);
            d.history.drain(..d.history.len().saturating_sub(HISTORY));
            let ran = d.state.at_work().then_some(now);
            match n {
                Some(n) => {
                    let t = &mut self.0[n];
                    (t.shown, t.ran, t.missed) = (d, ran.or(t.ran), 0);
                }
                None => self.0.push(Track { shown: d, since: now, ran, missed: 0 }),
            }
        }
        // Missing once may be a file that is just being rewritten.
        self.0.retain(|t| t.missed < 2);
        let at_work: Vec<Source> = self.0.iter().filter(|t| t.shown.state.at_work()).map(|t| t.shown.source).collect();
        let all = self
            .0
            .iter()
            .filter(|t| match t.shown.state {
                State::Queued => at_work.contains(&t.shown.source),
                State::Paused => t.ran.is_some_and(|r| now.duration_since(r) < PAUSED_FOR),
                _ => true,
            })
            .map(|t| t.shown.clone())
            .collect();
        Report { all, ready }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(key: &str, state: State, speed: f64, done: u64) -> Download {
        Download { state, speed, done, total: Some(1000), ..Download::new(key.into(), key.into(), Source::Steam, "Steam") }
    }
    fn found(all: Vec<Download>) -> Found {
        Found { all, finished: vec![] }
    }

    #[test]
    fn a_manifest_of_steam() {
        let t = "\"AppState\"\n{\n\t\"appid\"\t\t\"10\"\n\t\"name\"\t\t\"A Game\"\n\t\"StateFlags\"\t\t\"1026\"\n\t\"BytesToDownload\"\t\t\"900\"\n\t\"BytesDownloaded\"\t\t\"100\"\n\t\"BytesToStage\"\t\t\"1000\"\n}";
        let m = Manifest::parse(t).unwrap();
        assert_eq!(m, Manifest { name: "A Game".into(), flags: 1026, to_download: 900, downloaded: 100, to_stage: 1000 });
        assert!(!m.done());
        assert!(Manifest { flags: 4, ..m.clone() }.done());
        assert!(!Manifest { flags: 6, ..m }.done(), "an update is asked for");
        assert_eq!(Manifest::parse("\"name\" \"half written"), None);
    }

    #[test]
    fn the_log_of_steam() {
        let mut log = Log::default();
        log.feed("[2026-03-01 10:00:00] AppID 10 state changed : Update Required,Update Queued,Update Running,Update Started,\n");
        log.feed("[2026-03-01 10:00:01] AppID 10 update started : download 100/900, store 0/0, reuse 0/0, delta 0/0, stage 0/1000 \n");
        log.feed("[2026-03-01 10:00:01] AppID 10 App update changed : Running Update,Downloading,Staging,\n");
        log.feed("[2026-03-01 10:01:01] Current download rate: 8.000 Mbps\nnot a line\n[broken] x\n");
        let at = Date::new(2026, 3, 1).at(600);
        assert_eq!(log.apps[&10], (Some(State::Running), Some((at + 1, 100))));
        assert_eq!(log.rates, [(at + 61, 1_000_000.0)]);
        log.feed("[2026-03-01 10:02:00] AppID 10 App update changed : Running Update,Downloading,Staging,Stopping,\n");
        log.feed("[2026-03-01 10:02:00] AppID 10 state changed : Update Required,Update Queued,Update Started, (Suspended)\n");
        assert_eq!(log.apps[&10].0, Some(State::Paused));
        log.feed("[2026-03-01 10:03:00] AppID 10 state changed : Fully Installed,\n");
        assert_eq!(log.apps[&10].0, None);
        log.feed("[2026-03-01 11:00:00] Client version: 1\n");
        assert!(log.apps.is_empty() && log.rates.is_empty(), "Steam has started again");
    }

    #[test]
    fn progress_between_the_lines_of_the_log() {
        let rates = VecDeque::from([(40, 99.0), (160, 10.0), (220, 20.0)]);
        // 60 s at 10, 60 s at 20 and 5 s at the speed of now; the rate from before the anchor does not count.
        assert_eq!(progress((100, 1000), &rates, 30.0, 225, 1_000_000), 1000 + 600 + 1200 + 150);
        assert_eq!(progress((100, 1000), &rates, 30.0, 90_000, 1_000_000), 1000 + 600 + 1200 + 30 * 70, "a long silence");
        assert_eq!(progress((100, 1000), &rates, 30.0, 225, 2000), 1999, "never all of it before Steam says so");
    }

    #[test]
    fn what_steam_does() {
        assert_eq!(steam_state(Some(State::Running), 1026), State::Running);
        assert_eq!(steam_state(Some(State::Running), 1538), State::Paused);
        assert_eq!(steam_state(None, 1026), State::Queued);
        assert_eq!(steam_state(None, 1026 | DOWNLOADING), State::Running);
    }

    #[test]
    fn a_manifest_of_epic() {
        let i = Item::parse("\u{feff}{\"AppName\":\"Fox\",\"DisplayName\":\"A Fox\",\"InstallLocation\":\"X:\\\\Fox\",\"InstallSize\":500,\"bIsIncompleteInstall\":true}").unwrap();
        assert_eq!((i.name.as_str(), i.size, i.incomplete), ("A Fox", 500, true));
        assert_eq!(Item::parse("{\"DisplayName\":\"no more\"}"), None);
        assert_eq!(Item::parse("{"), None);
    }

    #[test]
    fn unfinished_files_of_browsers() {
        let name = |f: &str| partial(f).and_then(|p| p.1);
        assert_eq!(name("setup.exe.crdownload").as_deref(), Some("setup.exe"));
        assert_eq!(name("Unconfirmed 1234.crdownload"), None);
        assert_eq!(name("film.Ab3dE9_x.mkv.part").as_deref(), Some("film.mkv"));
        assert_eq!(name("my.long.film.mkv.part").as_deref(), Some("my.long.film.mkv"));
        assert_eq!(partial("a.zip.opdownload").map(|p| p.0), Some(Partial::Opera));
        assert_eq!(partial("a.zip"), None);
    }

    #[test]
    fn a_growing_file_is_a_download_and_an_old_one_is_not() {
        let dir = std::env::temp_dir().join(format!("smooth-downloads-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let part = dir.join("a.zip.crdownload");
        fs::write(&part, [0u8; 100]).unwrap();
        let old = fs::File::create(dir.join("old.zip.part")).unwrap();
        old.set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap();
        drop(old);
        let note = |f: &str| (f == "a.zip.crdownload").then(|| crate::webload::Noted { from: "Chrome", total: Some(400), target: Some("b.zip".into()) });
        let mut web = Web::default();
        let mut out = Found::default();
        web.look_in(&dir, &["Edge"], note, &mut out);
        assert_eq!(out.all.iter().map(|d| (d.name.as_str(), d.from, d.done)).collect::<Vec<_>>(), [("a.zip", "Chrome", 100)]);
        assert_eq!(out.all[0].share(), Some(0.25), "the browser knows how much it will be");
        fs::rename(&part, dir.join("b.zip")).unwrap();
        let mut out = Found::default();
        web.look_in(&dir, &["Edge"], note, &mut out);
        assert!(out.all.is_empty());
        assert_eq!(out.finished, ["web:a.zip.crdownload"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn writing_hard_twice_is_a_download() {
        let (mut b, t) = (Busy::default(), Instant::now());
        let at = |s| t + Duration::from_secs(s);
        assert_eq!(b.step(5e6, 2.0, at(0)), None);
        assert_eq!(b.step(100.0, 2.0, at(2)), None, "a single burst is not");
        assert_eq!(b.step(5e6, 2.0, at(4)), None);
        assert_eq!(b.step(5e6, 2.0, at(6)), Some(20_000_000));
        assert_eq!(b.step(0.0, 2.0, at(20)), Some(20_000_000), "a short stop");
        assert_eq!(b.step(0.0, 2.0, at(40)), None);
    }

    #[test]
    fn speeds_are_smoothed_and_a_paused_one_goes_after_a_while() {
        let (mut tracks, t) = (Tracks::default(), Instant::now());
        let at = |s| t + Duration::from_secs(s);
        let r = tracks.settle(found(vec![one("a", State::Running, 100.0, 10)]), at(0));
        assert_eq!((r.all[0].speed, r.all[0].history.len()), (100.0, 1));
        let r = tracks.settle(found(vec![one("a", State::Running, 200.0, 8)]), at(2));
        assert_eq!((r.all[0].speed, r.all[0].done), (135.0, 10), "and what is here does not go back");
        // Missing once changes nothing.
        assert_eq!(tracks.settle(found(vec![]), at(4)).all.len(), 1);
        assert_eq!(tracks.settle(found(vec![one("a", State::Paused, 0.0, 10)]), at(6)).all[0].speed, 0.0);
        assert!(tracks.settle(found(vec![one("a", State::Paused, 0.0, 10)]), at(700)).all.is_empty());
        // One that was never seen at work is not shown paused.
        assert!(tracks.settle(found(vec![one("b", State::Paused, 0.0, 10)]), at(702)).all.is_empty());
    }

    #[test]
    fn finished_ones_are_told_about_once() {
        let (mut tracks, t) = (Tracks::default(), Instant::now());
        let at = |s| t + Duration::from_secs(s);
        tracks.settle(found(vec![one("a", State::Running, 1.0, 1), one("b", State::Queued, 0.0, 0)]), at(0));
        let done = || Found { all: vec![], finished: vec!["a".into()] };
        assert_eq!(tracks.settle(done(), at(30)).ready.len(), 1);
        assert!(tracks.settle(done(), at(32)).ready.is_empty());
        tracks.settle(found(vec![one("c", State::Running, 1.0, 1)]), at(40));
        assert!(tracks.settle(Found { all: vec![], finished: vec!["c".into()] }, at(42)).ready.is_empty(), "too quick to matter");
    }

    #[test]
    fn several_add_up() {
        let mut a = one("a", State::Running, 10.0, 100);
        a.history = vec![1.0, 2.0, 3.0];
        let mut b = one("b", State::Running, 5.0, 400);
        b.history = vec![10.0];
        let s = Sum::of(&[a.clone(), b.clone()]);
        assert_eq!((s.done, s.total, s.speed, s.history.clone()), (500, Some(2000), 15.0, vec![1.0, 2.0, 13.0]));
        assert_eq!(s.share(), Some(0.25));
        b.total = None;
        assert_eq!(Sum::of(&[a.clone(), b.clone()]).share(), Some(0.1), "of the one whose size is known");
        assert_eq!(Sum::of(&[b]).share(), None);
        assert_eq!(a.share(), Some(0.1));
    }

    #[test]
    #[ignore = "looks at this computer, and takes its time"]
    fn what_this_computer_downloads() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let mut memory = Memory::default();
        for n in 0..8 {
            let t = Instant::now();
            let r = memory.look(Source::ALL);
            println!("look {n}: {:?}", t.elapsed());
            for d in r.all {
                println!("  {} [{}] {:?} {} of {:?}, {:.1} Mbps, {:?}, picture: {}", d.name, d.from, d.state, d.done, d.total, d.speed * 8.0 / 1e6, d.left(), d.picture.is_some());
            }
            std::thread::sleep(STEP);
        }
        let mut procs = Procs::default();
        for _ in 0..3 {
            let t = Instant::now();
            procs.look();
            println!("processes {:?}", t.elapsed());
            let t = Instant::now();
            service_runs(w!("InstallService"));
            println!("service {:?}", t.elapsed());
        }
    }
}
