//! Downloads: what is fetched, in what order, and what becomes of it. They belong to this program and not to a browser, so they go on
//! when that is closed, and where they were when the computer has been off.
use crate::app::{App, Tick};
use crate::jobs::{Link, Msg};
use crate::state::*;
use crate::views::topic;
use serde_json::{json, Value};
use smooth_core::config::{Config, Island};
use smooth_core::downloads::starts_something;
use smooth_core::fetch::{together, Download, Offer, Pace, State as Stands};
use smooth_core::i18n::tr;
use smooth_platform::fetch::{self, Said, Stop};
use smooth_platform::util::{self, thread};
use smooth_platform::{apps, torrent};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::time::{Duration, Instant};

pub const FILE: &str = "downloads.json";
/// How many that are over stay on the list.
const MOST: usize = 100;
/// A browser waits for an answer, but not for ever.
const ANSWER: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Get(String),
    Pause(u64),
    Go(u64),
    /// Stop it, and take away what is there of it. One that is over only leaves the list.
    Drop(u64),
    PauseAll,
    GoAll,
    /// Those that are over leave the list.
    Tidy,
    /// Choose the folder they go to; `true`: that of Windows again.
    Folder(bool),
    /// Put the extension in place and open the page of that browser.
    Browser(&'static str),
    Torrents,
}

pub enum News {
    Said(Said),
    /// Another copy brings something, and waits for an answer.
    Handed(Value, SyncSender<Value>),
    Folder(String),
    Wrong(String),
}

#[derive(Default)]
pub struct Loads {
    /// The newest first.
    pub all: Vec<Download>,
    pace: HashMap<u64, Pace>,
    going: HashMap<u64, Stop>,
    /// Those that go on as soon as they have come to a stop, and those that are gone by then.
    again: HashSet<u64>,
    gone: HashSet<u64>,
    /// What browsers said about them. Kept nowhere else.
    with: HashMap<u64, Offer>,
    answers: HashMap<u64, SyncSender<Value>>,
    /// When a browser was last heard of, and which ones there are.
    pub browser: Option<i64>,
    pub browsers: Vec<&'static str>,
    since: Option<Instant>,
}
impl Loads {
    /// As it was when the program ended. What was under way goes on.
    pub fn new(mut all: Vec<Download>) -> Self {
        for d in &mut all {
            if d.state == Stands::Runs {
                d.state = Stands::Waits;
            }
        }
        Self { all, ..Default::default() }
    }
    pub fn get(&self, id: u64) -> Option<&Download> {
        self.all.iter().find(|d| d.id == id)
    }
    fn of(&mut self, id: u64) -> Option<&mut Download> {
        self.all.iter_mut().find(|d| d.id == id)
    }
    /// Those somebody still waits for.
    pub fn open(&self) -> impl Iterator<Item = &Download> {
        self.all.iter().filter(|d| d.open())
    }
    pub fn busy(&self) -> usize {
        self.all.iter().filter(|d| d.busy()).count()
    }
    /// How far those are that go on by themselves, or else those that wait for somebody.
    pub fn part(&self) -> Option<f32> {
        if self.busy() > 0 {
            together(self.all.iter().filter(|d| d.busy()))
        } else {
            together(self.open())
        }
    }
    /// Bytes in a second, and the seconds that are left.
    pub fn pace(&self, d: &Download) -> (f64, Option<i64>) {
        let Some(p) = self.pace.get(&d.id).filter(|_| d.state == Stands::Runs && !d.checks) else { return (0.0, None) };
        (p.speed(), d.size.and_then(|s| p.left(s.saturating_sub(d.have()))))
    }
    pub fn speed(&self) -> f64 {
        self.all.iter().map(|d| self.pace(d).0).sum()
    }
    /// Those to show where there is little room: what is under way, and then what has come within a day.
    pub fn lately(&self, now: i64, most: usize) -> Vec<&Download> {
        self.open().chain(self.all.iter().filter(|d| !d.open() && now - d.ended < 86_400)).take(most).collect()
    }
    fn add(&mut self, mut d: Download) -> u64 {
        d.id = self.all.iter().map(|d| d.id).max().unwrap_or(0).max(util::now() as u64 * 16) + 1;
        d.begun = util::now();
        let id = d.id;
        self.all.insert(0, d);
        id
    }
    fn forget(&mut self, id: u64) {
        self.all.retain(|d| d.id != id);
        self.pace.remove(&id);
        self.with.remove(&id);
        self.again.remove(&id);
    }
}
/// What is shown in pictures of it.
pub fn sample(l: &mut Loads) {
    let mb = |n: u64| n << 20;
    let one = |id, name: &str, size: Option<u64>, have: u64, state, ended| Download {
        id,
        name: name.into(),
        size,
        parts: vec![smooth_core::fetch::Part { from: 0, to: size.unwrap_or(u64::MAX), at: have }],
        state,
        ended,
        folder: r"C:\Users\You\Downloads".into(),
        ..Default::default()
    };
    l.all = vec![
        one(5, "ubuntu-24.04.3-desktop-amd64.iso", Some(mb(6000)), mb(2710), Stands::Runs, 0),
        one(4, "Holiday pictures.zip", Some(mb(840)), mb(310), Stands::Paused, 0),
        one(3, "drivers-setup.exe", Some(mb(412)), mb(100), Stands::Failed("The connection was lost".into()), 0),
        one(2, "Budget 2027.xlsx", Some(184_000), 184_000, Stands::Done, util::now() - 600),
        one(1, "Songs", Some(mb(96)), mb(96), Stands::Done, util::now() - 4000),
    ];
    (l.all[0].torrent, l.all[0].others) = ("magnet:?".into(), 23);
    let p = l.pace.entry(5).or_default();
    p.add(0.0, mb(2686));
    p.add(2.0, mb(2710));
    l.browsers = vec!["Brave", "Edge"];
}

/// Where a click on one leads. A program is only shown: nobody should start it by a click on a list.
pub fn opens(d: &Download) -> Act {
    match d.state {
        Stands::Done if starts_something(&d.name) || d.programs => Act::Reveal(d.path()),
        Stands::Done => Act::Url(d.path()),
        _ => Act::None,
    }
}
pub fn folder(c: &Config) -> String {
    if c.downloads.folder.trim().is_empty() {
        apps::downloads().unwrap_or_else(|| util::data_dir().join("downloads").to_string_lossy().into_owned())
    } else {
        c.downloads.folder.trim().into()
    }
}

/// A trial has the data of the copy that runs beside it, unless it was given its own. Two at the same files would spoil them.
pub fn alone() -> bool {
    std::env::var_os("SMOOTH_HOME").is_some()
}
fn no() -> Value {
    json!({ "ok": false })
}
/// Hears what other copies bring.
pub fn listen(link: &Link) {
    let link = link.clone();
    smooth_platform::hand::listen(move |line| {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return no().to_string() };
        let (to, answer) = sync_channel(1);
        link.send(Msg::Load(News::Handed(v, to)));
        answer.recv_timeout(ANSWER).unwrap_or_else(|_| no()).to_string()
    });
}

impl App {
    /// After the start: whatever was under way goes on.
    pub fn resume_loads(&mut self) {
        if self.run.trial && !alone() {
            return;
        }
        listen(&self.link);
        if !alone() {
            thread("browser", crate::browser::renew);
        }
        self.next_loads();
    }
    fn loads_changed(&mut self, keep: bool) {
        self.dirty |= topic::LOADS;
        if keep {
            self.unsaved.loads = true;
            self.after(Tick::Save, 500);
        }
    }
    pub fn load(&mut self, d: Do) {
        match d {
            Do::Get(url) => {
                if url.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("magnet:")) {
                    self.get_link(&url);
                } else {
                    let f = folder(&self.st.cfg);
                    self.st.loads.add(Download { url, folder: f, ..Default::default() });
                }
                self.meet_island();
                self.next_loads();
            }
            Do::Pause(id) => self.pause_load(id),
            Do::Go(id) => {
                self.go_load(id);
                self.next_loads();
            }
            Do::PauseAll => {
                let all: Vec<u64> = self.st.loads.all.iter().filter(|d| d.busy()).map(|d| d.id).collect();
                all.into_iter().for_each(|id| self.pause_load(id));
            }
            Do::GoAll => {
                let all: Vec<u64> = self.st.loads.open().filter(|d| !d.busy()).map(|d| d.id).collect();
                all.into_iter().for_each(|id| self.go_load(id));
                self.next_loads();
            }
            Do::Drop(id) => self.drop_load(id),
            Do::Tidy => {
                let over: Vec<u64> = self.st.loads.all.iter().filter(|d| !d.open()).map(|d| d.id).collect();
                over.into_iter().for_each(|id| self.st.loads.forget(id));
            }
            Do::Folder(true) => self.set(|c| c.downloads.folder.clear()),
            Do::Folder(false) => {
                let link = self.link.clone();
                thread("folder", move || {
                    if let Some(f) = crate::pick::folder() {
                        link.send(Msg::Load(News::Folder(f)));
                    }
                });
            }
            Do::Browser(name) => {
                self.open_beside();
                let link = self.link.clone();
                thread("browser", move || {
                    let done = crate::browser::set_up().and_then(|_| if crate::browser::open_page(name) { Ok(()) } else { Err(format!("{name} could not be opened")) });
                    if let Err(e) = done {
                        link.send(Msg::Load(News::Wrong(e)));
                    }
                });
            }
            Do::Torrents => {
                self.open_beside();
                let link = self.link.clone();
                thread("torrents", move || match crate::browser::offer_torrents() {
                    Ok(()) => {
                        util::open("ms-settings:defaultapps?registeredAppUser=Smooth");
                    }
                    Err(e) => link.send(Msg::Load(News::Wrong(e))),
                });
            }
        }
        self.loads_changed(true);
    }
    fn pause_load(&mut self, id: u64) {
        let l = &mut self.st.loads;
        l.again.remove(&id);
        if let Some(s) = l.going.get(&id) {
            s.pause();
        }
        if let Some(d) = l.of(id).filter(|d| d.busy()) {
            d.state = Stands::Paused;
        }
        self.next_loads();
    }
    fn go_load(&mut self, id: u64) {
        let l = &mut self.st.loads;
        let stops = l.going.contains_key(&id);
        if let Some(d) = l.of(id).filter(|d| d.open() && !d.busy()) {
            d.state = Stands::Waits;
            // It has not come to a stop yet. Two at once would write into the same file.
            if stops {
                l.again.insert(id);
            }
        }
    }
    fn drop_load(&mut self, id: u64) {
        let l = &mut self.st.loads;
        let Some(d) = l.get(id).cloned() else { return };
        match l.going.get(&id) {
            Some(s) => {
                s.drop_it();
                l.gone.insert(id);
            }
            None if d.open() => thread("drop", move || if d.torrent.is_empty() { fetch::throw_away(&d) } else { torrent::throw_away(&d) }),
            None => {}
        }
        l.forget(id);
        self.next_loads();
    }
    fn get_link(&mut self, link: &str) -> bool {
        let mut d = Download { folder: folder(&self.st.cfg), ..Default::default() };
        if !torrent::from_link(&mut d, link) {
            return false;
        }
        // It is there already.
        let there = self.st.loads.open().find(|o| o.torrent == d.torrent).map(|d| d.id);
        if let Some(id) = there {
            self.go_load(id);
            return true;
        }
        self.st.loads.add(d);
        true
    }
    /// A torrent that lies on the disk.
    fn get_file(&mut self, path: &str) -> Result<(), String> {
        let m = std::fs::metadata(path).map_err(|e| e.to_string())?;
        if m.len() > smooth_core::torrent::LIMIT as u64 {
            return Err("This is not a torrent".into());
        }
        let b = std::fs::read(path).map_err(|e| e.to_string())?;
        let id = self.st.loads.add(Download { folder: folder(&self.st.cfg), ..Default::default() });
        let d = self.st.loads.of(id).expect("just added");
        let r = torrent::from_file(d, &b);
        if r.is_err() {
            self.st.loads.forget(id);
        }
        r
    }
    /// Starts those whose turn it is, the oldest first.
    fn next_loads(&mut self) {
        loop {
            let (l, c) = (&self.st.loads, &self.st.cfg.downloads);
            let free = l.all.iter().filter(|d| d.state == Stands::Runs).count() < c.at_once.max(1) as usize;
            let next = l.all.iter().rev().find(|d| d.state == Stands::Waits && !l.going.contains_key(&d.id) && (free || l.answers.contains_key(&d.id))).cloned();
            let Some(mut d) = next else { return };
            let link = self.link.clone();
            let said = move |s| link.send(Msg::Load(News::Said(s)));
            d.state = Stands::Runs;
            let stop = if d.torrent.is_empty() { fetch::start(d.clone(), l.with.get(&d.id).cloned(), c.connections as usize, said) } else { torrent::start(d.clone(), c.share, said) };
            let l = &mut self.st.loads;
            l.going.insert(d.id, stop);
            l.pace.remove(&d.id);
            if let Some(x) = l.of(d.id) {
                x.state = Stands::Runs;
            }
        }
    }

    pub fn load_news(&mut self, n: News) {
        match n {
            News::Said(s) => self.load_said(s),
            News::Folder(f) => {
                self.set(move |c| c.downloads.folder = f.clone());
                self.loads_changed(false);
            }
            News::Wrong(e) => self.say(tr("That did not work"), &e),
            News::Handed(v, to) => self.handed(&v, to),
        }
    }
    fn handed(&mut self, v: &Value, to: SyncSender<Value>) {
        let answer = |ok: bool| {
            let _ = to.send(json!({ "ok": ok }));
        };
        match v["kind"].as_str().unwrap_or_default() {
            "hello" => {
                self.st.loads.browser = Some(util::now());
                answer(true);
            }
            "torrent" => {
                let ok = self.get_link(v["url"].as_str().unwrap_or_default());
                answer(ok);
                if ok {
                    self.show_loads();
                }
            }
            "file" => {
                let path = v["path"].as_str().unwrap_or_default();
                answer(true);
                match self.get_file(path) {
                    Ok(()) => self.show_loads(),
                    Err(e) => self.say("This torrent cannot be opened", &e),
                }
            }
            "download" => {
                self.st.loads.browser = Some(util::now());
                let Some(o) = Offer::read(v).filter(|_| self.st.cfg.downloads.browser) else { return answer(false) };
                let d = Download { url: o.url.clone(), page: o.page.clone(), name: o.name.clone(), kind: o.kind.clone(), size: o.size, folder: folder(&self.st.cfg), ..Default::default() };
                let id = self.st.loads.add(d);
                self.st.loads.with.insert(id, o);
                // The answer comes when the server has sent what the browser was about to get.
                self.st.loads.answers.insert(id, to);
                self.meet_island();
            }
            _ => answer(false),
        }
        self.next_loads();
        self.loads_changed(true);
    }
    fn meet_island(&mut self) {
        if !self.st.cfg.bar.met_downloads {
            self.set(|c| c.bar.meet_downloads());
        }
    }
    /// Somebody has opened one and wants to see what becomes of it.
    fn show_loads(&mut self) {
        self.meet_island();
        if self.st.cfg.bar.zone(Island::Downloads).is_some() && self.panel().is_none() {
            self.open(What::Widget(Island::Downloads), None, None);
        }
    }
    fn load_said(&mut self, s: Said) {
        let id = s.d.id;
        let now = self.st.loads.since.get_or_insert_with(Instant::now).elapsed().as_secs_f64();
        let l = &mut self.st.loads;
        if s.over {
            l.going.remove(&id);
            if l.gone.remove(&id) {
                return self.next_loads();
            }
        }
        let ok = !matches!(s.d.state, Stands::Failed(_));
        if let Some(to) = l.answers.remove(&id) {
            // If the browser does not wait any longer, it fetches the file itself.
            if to.send(json!({ "ok": ok })).is_err() || !ok {
                if let Some(stop) = l.going.get(&id) {
                    stop.drop_it();
                    l.gone.insert(id);
                }
                l.forget(id);
                self.loads_changed(true);
                return self.next_loads();
            }
        }
        let Some(d) = l.of(id) else { return };
        // Whoever has paused it meanwhile does not want to hear that it runs.
        let stands = if s.over { s.d.state.clone() } else { d.state.clone() };
        *d = Download { state: stands, ..s.d };
        let d = d.clone();
        if !d.checks {
            l.pace.entry(id).or_default().add(now, d.have());
        }
        if s.over {
            if l.again.remove(&id) && d.open() {
                if let Some(d) = l.of(id) {
                    d.state = Stands::Waits;
                }
            } else {
                match &d.state {
                    Stands::Done => self.load_done(&d),
                    Stands::Failed(e) => {
                        let (title, e) = (format!("{} did not arrive", if d.name.is_empty() { "A download" } else { &d.name }), e.clone());
                        if self.st.cfg.alerts.in_pill && !self.quiet() {
                            self.say(&title, &e);
                        }
                    }
                    _ => {}
                }
            }
            self.next_loads();
        }
        self.loads_changed(s.kept);
    }
    fn load_done(&mut self, d: &Download) {
        self.st.loads.with.remove(&d.id);
        // What was wanted is what is in it.
        if d.torrent.is_empty() && d.name.to_lowercase().ends_with(".torrent") && self.get_file(&d.path()).is_ok() {
            let _ = std::fs::remove_file(d.path());
            self.st.loads.forget(d.id);
            return;
        }
        let over: Vec<u64> = self.st.loads.all.iter().filter(|d| !d.open()).skip(MOST).map(|d| d.id).collect();
        over.into_iter().for_each(|id| self.st.loads.forget(id));
        self.downloaded(smooth_platform::downloads::Download { path: d.path(), bytes: d.size.unwrap_or_default() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_ran_goes_on_and_the_rest_stays_as_it_was() {
        let d = |id, state| Download { id, state, ..Default::default() };
        let l = Loads::new(vec![d(1, Stands::Runs), d(2, Stands::Paused), d(3, Stands::Done)]);
        assert_eq!(l.all.iter().map(|d| d.state.clone()).collect::<Vec<_>>(), [Stands::Waits, Stands::Paused, Stands::Done]);
        assert_eq!((l.busy(), l.open().count()), (1, 2));
    }
    #[test]
    fn little_room_shows_what_matters() {
        let mut l = Loads::default();
        sample(&mut l);
        let now = util::now();
        assert_eq!(l.lately(now, 4).iter().map(|d| d.id).collect::<Vec<_>>(), [5, 4, 3, 2]);
        assert_eq!(l.lately(now + 90_000, 9).len(), 3, "older ones are only on the whole list");
        assert_eq!(l.part().map(|p| (p * 100.0) as i32), Some(45), "the one that runs");
        assert_eq!(l.pace(&l.all[0]).0 as u64 >> 20, 12);
        assert!(l.pace(&l.all[1]).0 == 0.0);
    }
    #[test]
    fn a_program_is_only_shown() {
        let d = |name: &str, programs, state| Download { name: name.into(), folder: r"C:\x".into(), programs, state, ..Default::default() };
        assert!(matches!(opens(&d("a.pdf", false, Stands::Done)), Act::Url(p) if p == r"C:\x\a.pdf"));
        assert!(matches!(opens(&d("a.exe", false, Stands::Done)), Act::Reveal(p) if p == r"C:\x\a.exe"));
        assert!(matches!(opens(&d("folder", true, Stands::Done)), Act::Reveal(_)));
        assert!(matches!(opens(&d("a.pdf", false, Stands::Runs)), Act::None));
    }
}
