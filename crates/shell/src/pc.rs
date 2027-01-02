//! What the pages about Windows in the settings show and change, as far as nothing else in Smooth needs it. Each of it is read and
//! done away from the interface, as some of it takes minutes.
use crate::app::{App, Tick};
use crate::jobs::{Link, Msg};
use crate::small::{self, Told};
use crate::state::*;
use crate::views::topic;
use smooth_core::address::{Fixed, Proxy};
use smooth_core::config::{Glass, VideoAt};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::updates::{self as found, End};
use smooth_core::winrust::options::Look;
use smooth_platform::address::{self, Adapter};
use smooth_platform::admin::{self, Job};
use smooth_platform::display::{self, Change, Together, Undo};
use smooth_platform::memory::{self, Memory};
use smooth_platform::power::{self, Idle};
use smooth_platform::security::{self, Security};
use smooth_platform::shells::{self, Shell};
use smooth_platform::storage::{self, Junk};
use smooth_platform::updates::{self, Past, Update};
use smooth_platform::util::thread;
use smooth_platform::wallpaper::{self, Fit};
use smooth_platform::{apps, audio, engine, pip, quiet, scale, stats, winrust, wins};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Somebody who cannot see the picture any more cannot say so either.
const TRIAL: Duration = Duration::from_secs(15);
/// A game shows other windows first, or sets up its own.
const SETTLED: u64 = 3000;
/// Who minimises a window may want it back in a moment.
const UNSEEN: u64 = 10_000;
/// How often it is looked whether memory is free, and how long it is left alone once it was cleared.
const MEMORY: u64 = 30_000;
const REST: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Size(String, (u32, u32)),
    /// This program is a game, or is none after all.
    Game(String, bool),
    Rate(String, u32),
    Together(Together),
    /// What is being tried out stays, or goes.
    Keep,
    Back,
    Scale(String, u32),
    /// Sleep or only the screen, on battery or not, after so many seconds.
    Idle(bool, bool, u32),
    Clean,
    /// Choose a folder that Windows shall keep smaller, or take this one.
    Folder(Option<String>),
    Shrink(String, bool),
    /// Take it off the list.
    Leave(String),
    Fit(Fit),
    /// Choose a picture for the desktop, or take this one.
    Picture(Option<String>),
    Engine(engine::Cmd),
    Borderless(isize, bool),
    /// Every window of that program, whenever one comes.
    Always(String, bool),
    /// Look for updates of Windows and of apps.
    Look,
    /// Install that one, or not.
    Choose(String),
    /// Install those of Windows that are chosen, or of the apps.
    InstallWindows,
    InstallApps,
    /// No further one after that which is under way.
    StopApps,
    Scan,
    Renew,
    Firewall,
    /// Show the address of that adapter.
    Adapter(u32),
    /// The address is typed here, or the network gives it.
    ByHand(bool),
    UseAddress,
    /// Who is asked for addresses; nobody: whom the network names.
    Dns(u32, Vec<IpAddr>),
    Proxy(Proxy),
    /// Clear the memory whenever it runs short, or once.
    ClearAlways(bool),
    Clear,
    Block(Shell, bool),
    /// A window on the whole screen with a larger picture, or `None` to have it small again.
    Enlarge(Option<isize>),
}

/// A folder that is or could be kept smaller.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folder {
    /// How large its files are and what they take on the disk; none while that is being counted.
    pub sizes: Option<(u64, u64)>,
    pub busy: bool,
}
impl Folder {
    /// Too little to speak of is what is left over by every kind of disk.
    pub fn small(&self) -> bool {
        self.sizes.is_some_and(|(all, real)| real < all / 100 * 97)
    }
}

/// How something new on a screen goes back by itself.
pub struct Trial {
    pub until: Instant,
    undo: Undo,
}
impl Trial {
    pub fn new(undo: Undo) -> Self {
        Self { until: Instant::now() + TRIAL, undo }
    }
}

/// How far an app is that is being updated.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Waits,
    Runs,
    Ended(End),
}
#[derive(Default)]
pub struct Updates {
    /// When it was last looked for them, in seconds since 1970.
    pub at: Option<i64>,
    /// How many answers are still to come.
    pub looking: u32,
    pub windows: Vec<Update>,
    pub apps: Vec<found::App>,
    /// Why there is no list.
    pub wrong: [Option<String>; 2],
    pub past: Vec<Past>,
    pub restart: bool,
    /// Those that are chosen.
    pub chosen: HashSet<String>,
    /// How far those of Windows are.
    pub doing: Option<String>,
    pub steps: HashMap<String, Step>,
    stop: Arc<AtomicBool>,
}
impl Updates {
    pub fn apps_run(&self) -> bool {
        self.steps.values().any(|s| matches!(s, Step::Waits | Step::Runs))
    }
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    /// How many of these are chosen.
    pub fn count<'a>(&self, ids: impl Iterator<Item = &'a String>) -> usize {
        ids.filter(|i| self.chosen.contains(*i)).count()
    }
}
/// What makes the computer faster, and needs an administrator to be put in place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Speed {
    pub clears: bool,
    pub shells: Vec<(Shell, shells::State)>,
    pub memory: Option<Memory>,
}

#[derive(Default)]
pub struct Pc {
    /// The programs Windows takes for games.
    pub games: Vec<String>,
    /// The windows that were open when it was last asked.
    asked: HashSet<isize>,
    pub updates: Updates,
    pub security: Option<Security>,
    /// What the virus scanner does, or has found.
    pub scan: Option<&'static str>,
    pub scanning: bool,
    pub adapters: Vec<Adapter>,
    /// The one whose address is shown.
    pub adapter: u32,
    pub by_hand: bool,
    pub proxy: Option<Proxy>,
    pub speed: Option<Speed>,
    /// Windows is asking for an administrator, or one is at work.
    pub admin: bool,
    pub screens: Vec<display::Screen>,
    pub together: Option<Together>,
    /// Those in use and those that are not.
    pub plugged: usize,
    pub trial: Option<Trial>,
    pub idle: Option<Idle>,
    pub disks: Vec<stats::Disk>,
    pub junk: Option<Junk>,
    pub cleaning: bool,
    pub folders: BTreeMap<String, Folder>,
    pub defaults: Vec<(&'static str, String)>,
    pub fit: Option<Fit>,
    pub engine: Option<engine::Engine>,
    /// Windows that lost their frame here.
    pub borderless: HashSet<isize>,
    /// Those that were looked at for that.
    seen: HashSet<isize>,
    pub enlarged: Option<scale::Enlarged>,
    /// What Win+Shift+Z needs, and whether another program has it.
    shortcut: Option<scale::Shortcut>,
    pub shortcut_taken: bool,
    /// What the programs of WinRust were last given.
    dressed: Option<Look>,
    video: Option<pip::Small>,
    /// The one before, until the new one can be seen.
    leaving: Option<pip::Small>,
    /// Whether somebody has chosen the call or the video, while there are both.
    chosen: Option<bool>,
    both: bool,
    /// What somebody does not want to see small.
    unwanted: Option<String>,
    /// The same for the picture of the call, until that ends.
    call_unwanted: bool,
    /// Somebody asked for it, so all of Discord is shown if nothing in it looks like a video.
    pub call_whole: bool,
    /// Discord is there in a call, and nobody sees it.
    pub call_behind: bool,
}
impl State {
    pub fn is_game(&self, w: &wins::Win) -> bool {
        smooth_core::games::is_game(&w.exe, self.pc.games.contains(&w.exe.to_lowercase()), &self.cfg.games.exes)
    }
}
impl Pc {
    /// The number Wallpaper Engine has for a screen. It counts them as Windows numbers its displays.
    pub fn number(&self, monitor: isize) -> usize {
        let mut all: Vec<_> = self.screens.iter().collect();
        all.sort_by_key(|s| (s.device.len(), &s.device));
        all.iter().position(|s| s.monitor == monitor).unwrap_or(0)
    }
}

pub enum News {
    Screens(Vec<display::Screen>, Option<Together>, usize),
    Tried(Undo),
    Idle(Option<Idle>),
    Disks(Vec<stats::Disk>),
    Junk(Junk),
    Folder(String, Option<(u64, u64)>),
    Chosen(String),
    Defaults(Vec<(&'static str, String)>),
    Fit(Option<Fit>),
    Engine(Option<engine::Engine>),
    Borderless(isize, bool),
    Wrong(String),
    Games(Vec<String>),
    Updates(Result<Vec<Update>, String>),
    Apps(Result<Vec<found::App>, String>),
    Past(Vec<Past>, bool),
    /// How far Windows is with its updates; `None` when that is over.
    Doing(Option<String>),
    Step(String, Step),
    Security(Security),
    Scan(bool, &'static str),
    Addresses(Vec<Adapter>, Proxy),
    Speed(Speed),
    /// Nobody is asked any more.
    Asked,
    Shortcut,
    /// What was done with the small video.
    Video(isize, pip::Said),
    /// It is small again, and why if that was not wanted.
    Small(isize, Option<String>),
}

/// Two changes at once would each take the other for how it was.
static ONE: Mutex<()> = Mutex::new(());

fn job(link: &Link, f: impl FnOnce(&dyn Fn(News)) + Send + 'static) {
    let link = link.clone();
    thread("settings of windows", move || f(&|n| link.send(Msg::Pc(n))));
}
fn speed() -> Speed {
    Speed { clears: memory::ready(), shells: Shell::ALL.map(|s| (s, shells::state(s))).into(), memory: memory::now() }
}
fn send_addresses(send: &dyn Fn(News)) {
    // An adapter is without any while it changes.
    std::thread::sleep(Duration::from_millis(1500));
    send(News::Addresses(address::adapters(), address::proxy()));
}
fn screens() -> News {
    News::Screens(display::screens(), display::together(), display::plugged_in())
}
fn told(send: &dyn Fn(News), done: Result<(), String>) {
    // Who has said no knows that.
    if let Some(e) = done.err().filter(|e| !e.is_empty()) {
        send(News::Wrong(e));
    }
}
/// Steam and our own list may write the same folder in two ways.
pub fn path(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_string()
}

impl App {
    /// Read what a page is going to show.
    pub fn read_pc(&mut self, p: Page) {
        match p {
            Page::Display => job(&self.link, |send| send(screens())),
            Page::Power => job(&self.link, |send| {
                send(News::Idle(power::idle()));
                send(News::Speed(speed()));
            }),
            Page::Update => {
                let u = &self.st.pc.updates;
                if u.at.is_none() && u.looking == 0 {
                    return self.pc(Do::Look, 0);
                }
                job(&self.link, |send| send(News::Past(updates::history(), updates::wants_restart())));
            }
            Page::Security => job(&self.link, |send| send(News::Security(security::read()))),
            Page::Network => {
                self.st.pc.by_hand = false;
                job(&self.link, |send| send(News::Addresses(address::adapters(), address::proxy())));
            }
            Page::Storage => {
                let small: Vec<String> = self.st.cfg.games.smaller.iter().filter(|f| self.st.pc.folders.get(*f).is_none_or(|x| !x.busy)).cloned().collect();
                for f in &small {
                    self.st.pc.folders.entry(f.clone()).or_default();
                }
                job(&self.link, move |send| {
                    send(News::Disks(stats::disks()));
                    send(News::Junk(storage::junk()));
                    for f in small {
                        let sizes = storage::measure(Path::new(&f));
                        send(News::Folder(f, Some(sizes)));
                    }
                });
            }
            Page::Downloads => self.st.loads.browsers = crate::browser::there(),
            Page::Games => job(&self.link, |send| send(News::Games(wins::listed_games()))),
            Page::Programs => job(&self.link, |send| send(News::Defaults(apps::defaults()))),
            Page::Wallpaper => {
                crate::jobs::wallpapers(&self.link);
                job(&self.link, |send| {
                    send(screens());
                    send(News::Fit(wallpaper::fit()));
                    send(News::Engine(engine::read()));
                });
            }
            _ => {}
        }
    }

    pub fn pc(&mut self, d: Do, monitor: isize) {
        self.dirty |= topic::VIEW;
        match d {
            Do::Size(..) | Do::Rate(..) | Do::Together(_) => {
                // The first of two changes would be forgotten.
                if self.st.pc.trial.is_some() {
                    return;
                }
                let screen = |device: &str| self.st.pc.screens.iter().find(|s| s.device == device).cloned();
                let what = match d {
                    Do::Size(device, to) => screen(&device).map(|s| (Some(s), to, 0, None)),
                    Do::Rate(device, hz) => screen(&device).map(|s| (Some(s), (0, 0), hz, None)),
                    Do::Together(t) => Some((None, (0, 0), 0, Some(t))),
                    _ => None,
                };
                let Some((s, to, hz, t)) = what else { return };
                job(&self.link, move |send| {
                    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
                    let change = match (s, t) {
                        (Some(s), _) if hz > 0 => Some(Change::Mode(s.device, s.size, hz)),
                        (Some(s), _) => display::resize(&s, to),
                        (_, t) => t.map(Change::Together),
                    };
                    match change.ok_or_else(|| "The screen does not have that any more".to_string()).and_then(|c| display::change(&c)) {
                        Ok(undo) => send(News::Tried(undo)),
                        Err(e) => send(News::Wrong(e)),
                    }
                    send(screens());
                });
            }
            Do::Keep | Do::Back => {
                let Some(t) = self.st.pc.trial.take() else { return };
                self.cancel(Tick::Trial);
                let stays = d == Do::Keep;
                job(&self.link, move |send| {
                    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
                    told(send, if stays { display::keep(&t.undo) } else { display::undo(&t.undo) });
                    send(screens());
                });
            }
            Do::Scale(device, percent) => job(&self.link, move |send| {
                let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
                told(send, display::set_scale(&device, percent));
                send(screens());
            }),
            Do::Idle(sleep, battery, seconds) => job(&self.link, move |send| {
                if !power::set_idle(sleep, battery, seconds) {
                    send(News::Wrong(tr("Windows did not allow it").into()));
                }
                send(News::Idle(power::idle()));
            }),
            Do::Clean => {
                if std::mem::replace(&mut self.st.pc.cleaning, true) {
                    return;
                }
                job(&self.link, |send| {
                    storage::clean();
                    send(News::Junk(storage::junk()));
                    send(News::Disks(stats::disks()));
                });
            }
            Do::Folder(None) => job(&self.link, |send| {
                if let Some(f) = crate::pick::folder() {
                    send(News::Chosen(f));
                }
            }),
            Do::Folder(Some(f)) => self.count(path(&f)),
            Do::Shrink(f, small) => {
                let x = self.st.pc.folders.entry(f.clone()).or_default();
                if std::mem::replace(&mut x.busy, true) {
                    return;
                }
                let kept = f.clone();
                self.set(move |c| {
                    c.games.smaller.retain(|x| *x != kept);
                    if small {
                        c.games.smaller.push(kept);
                    }
                });
                job(&self.link, move |send| {
                    let done = storage::shrink(&f, small);
                    let sizes = storage::measure(Path::new(&f));
                    let no_use = small && done.is_ok() && !Folder { sizes: Some(sizes), busy: false }.small();
                    told(send, done);
                    if no_use {
                        send(News::Wrong("It did not get smaller. Its files are packed already, or Windows did not allow it".into()));
                    }
                    send(News::Folder(f, Some(sizes)));
                    send(News::Disks(stats::disks()));
                });
            }
            Do::Leave(f) => {
                self.st.pc.folders.remove(&f);
                self.set(move |c| c.games.smaller.retain(|x| *x != f));
            }
            Do::Fit(to) => job(&self.link, move |send| {
                wallpaper::set_fit(to);
                send(News::Fit(wallpaper::fit()));
            }),
            Do::Picture(p) => {
                let (x, y) = self.screen(monitor).map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
                let n = self.st.pc.number(monitor);
                let live = self.st.pc.engine.as_ref().is_some_and(|e| e.runs && e.on(n).is_some());
                job(&self.link, move |send| {
                    let Some(p) = p.or_else(crate::pick::picture) else { return };
                    // Nobody would see it behind a moving one.
                    if live {
                        told(send, engine::tell(&engine::Cmd::Leave(n)));
                    }
                    if !wallpaper::set(&p, x, y) {
                        send(News::Wrong(p));
                    } else if live {
                        send(News::Engine(engine::read().map(|mut e| {
                            e.now.retain(|s| s.0 != n);
                            e
                        })));
                    }
                });
            }
            Do::Engine(c) => {
                if let Some(e) = &mut self.st.pc.engine {
                    match &c {
                        engine::Cmd::Show(folder, n) => {
                            let to = e.all.iter().position(|w| w.folder == *folder);
                            e.now.retain(|s| s.0 != *n);
                            e.now.extend(to.map(|i| (*n, i)));
                            e.runs = true;
                        }
                        engine::Cmd::Leave(n) => e.now.retain(|s| s.0 != *n),
                        _ => {}
                    }
                }
                job(&self.link, move |send| told(send, engine::tell(&c)));
            }
            Do::Borderless(h, on) => {
                self.st.pc.seen.insert(h);
                job(&self.link, move |send| {
                    let done = wins::borderless(h, on);
                    if done {
                        send(News::Borderless(h, on));
                    } else {
                        send(News::Wrong("The window kept its frame. If it runs as an administrator, Uni Launcher cannot change it".into()));
                    }
                });
            }
            Do::Enlarge(None) => self.st.pc.enlarged = None,
            Do::Enlarge(Some(h)) => {
                // The other one has to be gone first, as both would hold the mouse.
                if self.st.pc.enlarged.take().is_some() {
                    return;
                }
                if wins::foreground() != h {
                    self.pick_window(h);
                }
                let link = self.link.clone();
                match scale::start(h, self.st.cfg.games.dots, move |h, e| link.send(Msg::Pc(News::Small(h, e)))) {
                    Ok(e) => self.st.pc.enlarged = Some(e),
                    Err(e) => self.say(tr("That did not work"), &e),
                }
                // The bar steps aside once the picture is there.
                self.later(Tick::Look, 800);
            }
            Do::Look => {
                let u = &mut self.st.pc.updates;
                if u.looking > 0 || u.doing.is_some() || u.apps_run() {
                    return;
                }
                (u.looking, u.wrong) = (2, [None, None]);
                u.steps.clear();
                job(&self.link, |send| {
                    send(News::Past(updates::history(), updates::wants_restart()));
                    send(News::Updates(updates::look()));
                });
                job(&self.link, |send| send(News::Apps(updates::apps())));
            }
            Do::Choose(id) => {
                let all = &mut self.st.pc.updates.chosen;
                if !all.remove(&id) {
                    all.insert(id);
                }
            }
            Do::InstallWindows => {
                let u = &mut self.st.pc.updates;
                let ids: Vec<String> = u.windows.iter().map(|w| &w.id).filter(|i| u.chosen.contains(*i)).cloned().collect();
                if ids.is_empty() || self.st.pc.admin {
                    return;
                }
                u.doing = Some("Windows asks whether it may".into());
                let link = self.link.clone();
                self.ask(
                    Job::Updates(ids),
                    move |t| link.send(Msg::Pc(News::Doing(Some(t.into())))),
                    |send, ok| {
                        if ok {
                            send(News::Doing(Some("Looking for what is left…".into())));
                            send(News::Past(updates::history(), updates::wants_restart()));
                            send(News::Updates(updates::look()));
                        }
                        send(News::Doing(None));
                    },
                );
            }
            Do::InstallApps => {
                let u = &mut self.st.pc.updates;
                let ids: Vec<String> = u.apps.iter().map(|w| &w.id).filter(|i| u.chosen.contains(*i) && !matches!(u.steps.get(*i), Some(Step::Ended(End::Done | End::Restart)))).cloned().collect();
                if ids.is_empty() || u.apps_run() {
                    return;
                }
                u.steps.extend(ids.iter().map(|i| (i.clone(), Step::Waits)));
                u.stop = Default::default();
                let stop = u.stop.clone();
                job(&self.link, move |send| {
                    for id in ids {
                        if stop.load(Ordering::Relaxed) {
                            send(News::Step(id, Step::Ended(End::Failed("Not begun".into()))));
                            continue;
                        }
                        send(News::Step(id.clone(), Step::Runs));
                        let end = updates::update(&id);
                        send(News::Step(id, Step::Ended(end)));
                    }
                });
            }
            Do::StopApps => self.st.pc.updates.stop.store(true, Ordering::Relaxed),
            Do::Scan | Do::Renew => {
                if std::mem::replace(&mut self.st.pc.scanning, true) {
                    return;
                }
                let scan = d == Do::Scan;
                self.st.pc.scan = Some(if scan { "Looking for viruses. That takes some minutes…" } else { "Getting the newest list…" });
                job(&self.link, move |send| {
                    let done = if scan {
                        security::scan().map(|fine| if fine { "Nothing was found" } else { "Something was found, or the scan was stopped. Open it to see more" })
                    } else {
                        security::renew().map(|_| "The list is up to date")
                    };
                    send(News::Scan(false, done.as_ref().map_or("That did not work", |t| t)));
                    told(send, done.map(drop));
                    send(News::Security(security::read()));
                });
            }
            Do::Firewall => self.ask(Job::Firewall, |_| {}, |send, _| send(News::Security(security::read()))),
            Do::Adapter(n) => {
                (self.st.pc.adapter, self.st.pc.by_hand) = (n, false);
                self.fill_addresses();
            }
            Do::ByHand(true) => {
                self.st.pc.by_hand = true;
                self.fill_addresses();
            }
            Do::ByHand(false) => {
                let pc = &mut self.st.pc;
                pc.by_hand = false;
                let n = pc.adapter;
                if pc.adapters.iter().any(|a| a.number == n && !a.given) {
                    self.ask(Job::Address(n, None), |_| {}, |send, _| send_addresses(send));
                }
            }
            Do::UseAddress => {
                let [ip, mask, router] = [Field::Address, Field::Mask, Field::Router].map(|f| self.st.draft(f).to_string());
                match Fixed::read(&ip, &mask, &router) {
                    Ok(f) => {
                        self.set_field(None);
                        self.ask(Job::Address(self.st.pc.adapter, Some(f)), |_| {}, |send, _| send_addresses(send));
                    }
                    Err(e) => self.say("This address does not work", e),
                }
            }
            Do::Dns(n, all) => self.ask(Job::Dns(n, all), |_| {}, |send, _| send_addresses(send)),
            Do::Proxy(p) => {
                self.st.pc.proxy = Some(p.clone());
                job(&self.link, move |send| {
                    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
                    told(send, address::set_proxy(&p));
                    send(News::Addresses(address::adapters(), address::proxy()));
                });
            }
            Do::ClearAlways(on) => self.ask(Job::Memory(on), |_| {}, |send, _| send(News::Speed(speed()))),
            Do::Clear => {
                if self.st.pc.speed.as_ref().is_some_and(|s| s.clears) {
                    return job(&self.link, |send| {
                        told(send, memory::clear());
                        std::thread::sleep(Duration::from_millis(1500));
                        send(News::Speed(speed()));
                    });
                }
                self.ask(Job::Clear, |_| {}, |send, _| send(News::Speed(speed())));
            }
            Do::Block(s, on) => self.ask(Job::Block(s, on), |_| {}, |send, _| send(News::Speed(speed()))),
            Do::Game(exe, on) => self.set(move |c| {
                c.games.exes.retain(|e| !smooth_core::games::said(&exe, std::slice::from_ref(e)));
                if on {
                    c.games.exes.push(exe);
                }
            }),
            Do::Always(exe, on) => self.set(move |c| {
                c.games.borderless.retain(|e| !e.eq_ignore_ascii_case(&exe));
                if on {
                    c.games.borderless.push(exe);
                }
            }),
        }
    }

    /// Show a folder in the list, and how large it is.
    fn count(&mut self, f: String) {
        if !storage::may_shrink(&f) {
            return self.say("This folder has to stay as it is", &f);
        }
        self.st.pc.folders.entry(f.clone()).or_default();
        job(&self.link, move |send| {
            let sizes = storage::measure(Path::new(&f));
            send(News::Folder(f, Some(sizes)));
        });
    }

    pub fn pc_news(&mut self, n: News) {
        self.dirty |= topic::VIEW;
        let pc = &mut self.st.pc;
        match n {
            News::Screens(all, together, plugged) => (pc.screens, pc.together, pc.plugged) = (all, together, plugged),
            News::Tried(undo) => {
                pc.trial = Some(Trial::new(undo));
                self.after(Tick::Trial, 1000);
            }
            News::Idle(i) => pc.idle = i,
            News::Disks(d) => pc.disks = d,
            News::Junk(j) => (pc.junk, pc.cleaning) = (Some(j), false),
            News::Folder(f, sizes) => {
                // It may have been taken off the list meanwhile.
                if let Some(x) = pc.folders.get_mut(&f) {
                    *x = Folder { sizes, busy: false };
                }
            }
            News::Chosen(f) => self.count(path(&f)),
            News::Defaults(d) => pc.defaults = d,
            News::Fit(f) => pc.fit = f,
            News::Engine(e) => pc.engine = e,
            News::Borderless(h, on) => {
                if on {
                    pc.borderless.insert(h);
                } else {
                    pc.borderless.remove(&h);
                }
            }
            News::Shortcut => {
                let front = wins::foreground();
                let to = (pc.enlarged.is_none() && self.st.wins.iter().any(|w| w.hwnd == front)).then_some(front);
                self.pc(Do::Enlarge(to), 0);
            }
            News::Video(h, said) => {
                // It may have been about one that is gone already.
                if pc.video.as_ref().is_none_or(|v| v.window != h) {
                    // Somebody has changed their mind before the new one was there.
                    if pc.leaving.as_ref().is_some_and(|v| v.window == h) && matches!(said, pip::Said::Switch | pip::Said::Closed) {
                        pc.leaving = None;
                    } else {
                        return;
                    }
                }
                match said {
                    pip::Said::Closed if pc.video.take().is_some_and(|v| v.call) => {
                        (pc.call_unwanted, pc.call_whole) = (true, false);
                        self.dirty |= topic::CALL;
                    }
                    pip::Said::Closed => {
                        pc.unwanted = self.st.track.as_ref().map(|t| t.title.clone());
                    }
                    pip::Said::Toggle => {
                        let at = self.keyboard();
                        self.act(Act::Media(smooth_platform::media::Cmd::Toggle), at);
                    }
                    pip::Said::Corner(right, bottom) => self.set(move |c| {
                        c.pill.video_at = match (right, bottom) {
                            (false, true) => VideoAt::BottomLeft,
                            (true, true) => VideoAt::BottomRight,
                            (false, false) => VideoAt::TopLeft,
                            (true, false) => VideoAt::TopRight,
                        }
                    }),
                    pip::Said::Shown => pc.leaving = None,
                    pip::Said::Switch => {
                        let to = pc.video.as_ref().is_some_and(|v| !v.call);
                        // Who asks for the call wants to see something of it.
                        (pc.chosen, pc.call_whole) = (Some(to), pc.call_whole || to);
                        self.look_for_video();
                    }
                    pip::Said::Wish(w) => self.talk(crate::call::Do::Wish(w)),
                    pip::Said::Width(w) => self.set(move |c| c.pill.video_width = w),
                }
            }
            News::Small(h, why) => {
                pc.enlarged.take_if(|e| e.window == h);
                if let Some(e) = why {
                    self.say("The window was not enlarged", &e);
                }
                self.look_around();
            }
            News::Updates(all) => {
                let u = &mut pc.updates;
                (u.looking, u.at) = (u.looking.saturating_sub(1), Some(smooth_platform::util::now()));
                u.chosen.retain(|i| !u.windows.iter().any(|w| w.id == *i));
                match all {
                    Ok(all) => {
                        u.chosen.extend(all.iter().filter(|w| !w.optional).map(|w| w.id.clone()));
                        u.windows = all;
                    }
                    Err(e) => (u.windows, u.wrong[0]) = (vec![], Some(e)),
                }
            }
            News::Apps(all) => {
                let u = &mut pc.updates;
                u.looking = u.looking.saturating_sub(1);
                u.chosen.retain(|i| !u.apps.iter().any(|w| w.id == *i));
                match all {
                    Ok(all) => {
                        u.chosen.extend(all.iter().filter(|a| a.usual()).map(|a| a.id.clone()));
                        u.apps = all;
                    }
                    Err(e) => (u.apps, u.wrong[1]) = (vec![], Some(e)),
                }
            }
            News::Past(all, restart) => (pc.updates.past, pc.updates.restart) = (all, restart),
            News::Doing(t) => pc.updates.doing = t,
            News::Step(id, s) => {
                pc.updates.steps.insert(id, s);
            }
            News::Security(s) => pc.security = Some(s),
            News::Scan(on, t) => (pc.scanning, pc.scan) = (on, Some(t)),
            News::Addresses(all, p) => {
                if !all.iter().any(|a| a.number == pc.adapter) {
                    // The one that leads somewhere, before those that programs have made.
                    pc.adapter = all.iter().find(|a| a.router.is_some()).or(all.first()).map_or(0, |a| a.number);
                }
                if all.iter().any(|a| a.number == pc.adapter && !a.given) {
                    pc.by_hand = true;
                }
                (pc.adapters, pc.proxy) = (all, Some(p));
                self.fill_addresses();
            }
            News::Speed(s) => {
                let clears = s.clears;
                pc.speed = Some(s);
                if !clears {
                    self.cancel(Tick::Memory);
                } else if !self.waiting(Tick::Memory) {
                    self.after(Tick::Memory, MEMORY);
                }
            }
            News::Asked => pc.admin = false,
            News::Games(all) => pc.games = all,
            News::Wrong(e) => self.say(tr("That did not work"), &e),
        }
    }

    /// Have an administrator do something. Windows asks whether it may, and one question at a time is enough.
    fn ask(&mut self, what: Job, said: impl Fn(&str) + Send + Sync + 'static, then: impl FnOnce(&dyn Fn(News), bool) + Send + 'static) {
        if std::mem::replace(&mut self.st.pc.admin, true) {
            return;
        }
        job(&self.link, move |send| {
            let done = admin::ask(&what, said);
            let ok = done.is_ok();
            told(send, done);
            send(News::Asked);
            then(send, ok);
        });
    }
    /// Write what is so now into the fields, unless somebody is writing there.
    fn fill_addresses(&mut self) {
        let pc = &self.st.pc;
        let a = pc.adapters.iter().find(|a| a.number == pc.adapter).cloned().unwrap_or_default();
        let p = pc.proxy.clone().unwrap_or_default();
        let dns = if a.dns_given { String::new() } else { a.dns.iter().filter(|d| d.is_ipv4()).map(|d| d.to_string()).collect::<Vec<_>>().join(", ") };
        let all = [
            (Field::Address, a.ip.map_or(String::new(), |i| i.0.to_string())),
            (Field::Mask, a.ip.map_or(String::new(), |i| smooth_core::address::mask(i.1).to_string())),
            (Field::Router, a.router.map_or(String::new(), |r| r.to_string())),
            (Field::Dns, dns),
            (Field::Proxy, p.server),
            (Field::ProxyScript, p.script),
            (Field::ProxyPast, p.past),
        ];
        for (f, t) in all {
            if self.st.field != Some(f) {
                self.st.drafts.insert(f, TextBox::new(&t));
            }
        }
        self.dirty |= topic::EDIT;
    }
    /// What was typed about addresses and the proxy.
    pub fn pc_field(&mut self, f: Field, text: &str) {
        let n = self.st.pc.adapter;
        let mut p = self.st.pc.proxy.clone().unwrap_or_default();
        match f {
            Field::Address | Field::Mask | Field::Router => return self.pc(Do::UseAddress, 0),
            Field::Dns if text.is_empty() => {
                self.set_field(None);
                return self.pc(Do::Dns(n, vec![]), 0);
            }
            Field::Dns => {
                return match smooth_core::address::servers(text) {
                    Some(all) => {
                        self.set_field(None);
                        self.pc(Do::Dns(n, all), 0)
                    }
                    None => self.say("Addresses look like 1.1.1.1, with commas between them", text),
                }
            }
            Field::Proxy if text.is_empty() => (p.server, p.on) = (String::new(), false),
            Field::Proxy => match smooth_core::address::proxy_server(text) {
                Some(s) => (p.server, p.on) = (s, true),
                None => return self.say("A proxy looks like proxy.example.com:8080", text),
            },
            Field::ProxyScript if text.is_empty() || text.contains("://") => (p.script, p.use_script) = (text.into(), !text.is_empty()),
            Field::ProxyScript => return self.say("The address of a script begins with https://", text),
            Field::ProxyPast => p.past = text.into(),
            _ => return,
        }
        self.set_field(None);
        self.pc(Do::Proxy(p), 0);
    }
    /// Clear the memory if hardly any is free, and look again later.
    pub fn look_at_memory(&mut self) {
        static LAST: Mutex<Option<Instant>> = Mutex::new(None);
        if self.st.pc.speed.as_ref().is_none_or(|s| !s.clears) {
            return;
        }
        self.after(Tick::Memory, MEMORY);
        job(&self.link, |_| {
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            if last.is_none_or(|l| l.elapsed() > REST) && memory::now().is_some_and(|m| m.short()) {
                *last = Some(Instant::now());
                let _ = memory::clear();
            }
        });
    }

    /// A second less to say whether the new picture is right.
    pub fn trial(&mut self) {
        let Some(t) = &self.st.pc.trial else { return };
        if Instant::now() >= t.until {
            return self.pc(Do::Back, 0);
        }
        // With another size the screens start over, and the question went with them.
        if self.panel().is_none() {
            self.open(What::Settings(Page::Display), None, None);
        }
        self.dirty |= topic::VIEW;
        self.after(Tick::Trial, 1000);
    }

    /// What has to go on as the settings say, whenever they may have changed.
    pub fn follow_settings(&mut self) {
        let on = self.st.cfg.games.enlarge_key && !self.run.trial && !self.run.hands_off;
        if !on {
            (self.st.pc.shortcut, self.st.pc.shortcut_taken) = (None, false);
        } else if self.st.pc.shortcut.is_none() && !self.st.pc.shortcut_taken {
            let link = self.link.clone();
            self.st.pc.shortcut = scale::shortcut(move || link.send(Msg::Pc(News::Shortcut)));
            self.st.pc.shortcut_taken = self.st.pc.shortcut.is_none();
        }
        self.dress_winrust();
        // Whether the memory is to be cleared is known only to Windows.
        if self.st.pc.speed.is_none() && !self.run.trial && !self.run.hands_off {
            self.st.pc.speed = Some(Speed::default());
            job(&self.link, |send| send(News::Speed(speed())));
        }
        self.look_for_quiet();
        self.look_for_video();
    }
    /// Give the programs of WinRust our look when that has changed, or their own when that is no longer wanted.
    fn dress_winrust(&mut self) {
        let t = &self.st.cfg.tools;
        let wanted = t.winrust && t.winrust_look && !self.run.trial && !self.run.hands_off && self.st.contrast.is_none();
        let font = Some(self.st.cfg.look.font.clone()).filter(|f| !f.is_empty() && f != "system").unwrap_or_else(|| "Segoe UI Variable Text".into());
        let to = wanted.then_some(Look { palette: self.st.pal, font });
        if to == self.st.pc.dressed {
            return;
        }
        self.st.pc.dressed = to.clone();
        job(&self.link, move |send| {
            let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
            told(send, winrust::dress(to.as_ref()));
        });
    }
    pub fn close_video(&mut self) {
        (self.st.pc.video, self.st.pc.leaving) = (None, None);
    }
    /// Show a video small that plays behind the window in front, or no longer.
    pub fn look_for_video(&mut self) {
        let is = self.st.pc.video.as_ref().map(|v| (v.window, v.call));
        let now = is.filter(|n| !n.1).map(|n| n.0);
        // Who stops it there wants to go on there.
        let plays = self.st.track.as_ref().filter(|t| (t.playing || now.is_some()) && self.st.cfg.pill.video && !self.run.trial && !self.run.hands_off).map(|t| t.title.clone());
        if self.st.pc.unwanted.is_some() && self.st.pc.unwanted != self.st.track.as_ref().map(|t| t.title.clone()) {
            self.st.pc.unwanted = None;
        }
        let front = wins::foreground();
        let ours = self.screens.iter().any(|s| s.input == front);
        let wanted = plays.filter(|t| self.st.pc.unwanted.as_ref() != Some(t) && !self.covers_all()).and_then(|t| {
            let shows = |w: &&wins::Win| !w.minimized && smooth_core::video::shows(&smooth_platform::util::file_stem(&w.exe), &w.title, &t);
            self.st.wins.iter().find(shows).map(|w| w.hwnd)
        });
        // One of our own panels is no other window, so nothing changes for it.
        let wanted = wanted.filter(|h| if ours { now == Some(*h) } else { front != *h && pip::hidden(*h, front) });
        let call = self.call_behind(front, ours);
        self.st.pc.both = wanted.is_some() && call.is_some();
        if self.st.talks.call.is_none() {
            self.st.pc.chosen = None;
        }
        let wanted = smooth_core::video::which(wanted, call, is.map(|i| i.1), self.st.pc.chosen);
        if is != wanted {
            // It stays until the other one has found its picture, if it was not taken away.
            let was = self.st.pc.video.take();
            self.st.pc.leaving = was.filter(|_| self.st.pc.both);
            let Some((h, call)) = wanted else { return };
            let link = self.link.clone();
            self.st.pc.video = pip::start(h, call, move |said| link.send(Msg::Pc(News::Video(h, said))));
        }
        if self.st.pc.video.is_some() {
            let told = self.video_told();
            if let (Some(v), Some(t)) = (&mut self.st.pc.video, told) {
                v.tell(t.write());
            }
        }
    }
    /// The window of Discord, if somebody is in a call and does not see it.
    fn call_behind(&mut self, front: isize, ours: bool) -> Option<isize> {
        let has = self.st.pc.video.as_ref().filter(|v| v.call).map(|v| v.window);
        let all: Vec<isize> = self.st.wins.iter().filter(|w| smooth_core::video::is_discord(&smooth_platform::util::file_stem(&w.exe))).map(|w| w.hwnd).collect();
        // Left there by a picture that has crashed.
        if has != Some(front) && all.contains(&front) && pip::is_away(front) {
            pip::rescue(front);
        }
        let d = &self.st.cfg.discord;
        let on = d.call && d.picture && self.st.talks.call.is_some() && !self.run.trial && !self.run.hands_off && !self.covers_all();
        if self.st.talks.call.is_none() {
            (self.st.pc.call_unwanted, self.st.pc.call_whole) = (false, false);
        }
        let unseen = |h: isize| h != front && (wins::minimized(h) || pip::is_away(h) || if ours { has == Some(h) } else { pip::hidden(h, front) });
        // A call can have a window of its own. Whoever sees one of them needs no picture.
        let found = has.filter(|h| all.contains(h)).or(all.first().copied()).filter(|_| on && all.iter().all(|h| unseen(*h)));
        if std::mem::replace(&mut self.st.pc.call_behind, found.is_some()) != found.is_some() {
            self.dirty |= topic::CALL;
        }
        found.filter(|_| !self.st.pc.call_unwanted)
    }
    pub fn show_call(&mut self) {
        (self.st.pc.call_unwanted, self.st.pc.call_whole) = (false, true);
        self.look_for_video();
    }
    fn video_told(&self) -> Option<Told> {
        let (cfg, call) = (&self.st.cfg, self.st.pc.video.as_ref().is_some_and(|v| v.call));
        let (title, artist, playing) = if call {
            let c = self.st.talks.call.as_ref()?;
            (if c.name.is_empty() { "Call".into() } else { c.name.clone() }, crate::call::who_talks(c), true)
        } else {
            let t = self.st.track.as_ref()?;
            (t.title.clone(), t.artist.clone(), t.playing)
        };
        let (room, gap, scale, foot) = self.room_for_video()?;
        let (at, anchor) = small::place(cfg.pill.video_at, room, gap, foot);
        let live = cfg.look.glass != Glass::Solid && smooth_platform::util::live_glass() && self.st.look.transparency && !self.st.saving();
        Some(Told {
            at,
            anchor,
            width: cfg.pill.video_width,
            scale,
            room: [room.left, room.top, room.right, room.bottom],
            gap,
            dark: self.st.pal.dark,
            accent: self.st.pal.accent,
            live,
            title,
            artist,
            playing,
            call,
            whole: call && self.st.pc.call_whole,
            both: self.st.pc.both,
            // If Discord does not say whether the user shares something, they may.
            secret: !cfg.discord.in_stream && self.st.talks.call.as_ref().is_some_and(|c| c.streams || !self.st.talks.can.1),
            wishes: if call { self.st.talks.wishes().into_iter().map(|(w, _, _, on)| (w, on)).collect() } else { vec![] },
        })
    }
    /// Programs nobody sees get quiet after a while, and loud again at once.
    pub fn look_for_quiet(&mut self) {
        let wanted = self.st.cfg.games.quiet && !self.run.trial;
        let unseen = if wanted { quiet::unseen(&self.st.wins, &[]) } else { vec![] };
        if quiet::wakes(&unseen) {
            self.cancel(Tick::Quiet);
            self.make_quiet();
        } else if !unseen.is_empty() && !self.waiting(Tick::Quiet) {
            self.after(Tick::Quiet, UNSEEN);
        }
    }
    pub fn make_quiet(&mut self) {
        let wins = if self.st.cfg.games.quiet { self.st.wins.clone() } else { vec![] };
        job(&self.link, move |_| {
            static IN_TURN: Mutex<()> = Mutex::new(());
            let _turn = IN_TURN.lock().unwrap_or_else(|e| e.into_inner());
            let playing = if wins.is_empty() { vec![] } else { audio::playing() };
            quiet::keep(&quiet::unseen(&wins, &playing));
        });
    }

    /// New windows of the programs that never want a frame.
    pub fn look_for_frames(&mut self) {
        let here: HashSet<isize> = self.st.wins.iter().map(|w| w.hwnd).collect();
        self.st.pc.seen.retain(|h| here.contains(h));
        self.st.pc.borderless.retain(|h| here.contains(h));
        // Windows notices a new game once it is open.
        if self.panel() == Some(&What::Settings(Page::Games)) && self.st.pc.asked != here {
            self.read_pc(Page::Games);
        }
        self.st.pc.asked = here;
        if self.unframed().next().is_some() {
            self.later(Tick::Borderless, SETTLED);
        }
    }
    fn unframed(&self) -> impl Iterator<Item = isize> + '_ {
        let all = &self.st.cfg.games.borderless;
        self.st.wins.iter().filter(move |w| !w.minimized && all.iter().any(|e| e.eq_ignore_ascii_case(&w.exe)) && !self.st.pc.seen.contains(&w.hwnd)).map(|w| w.hwnd)
    }
    pub fn take_frames(&mut self) {
        let all: Vec<isize> = self.unframed().collect();
        for h in all {
            // One without a frame is looked at once, and then left alone.
            if wins::framed(h) {
                self.pc(Do::Borderless(h, true), 0);
            }
            self.st.pc.seen.insert(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wallpaper_engine_counts_the_screens_as_windows_does() {
        let s = |device: &str, monitor| display::Screen { device: device.into(), monitor, ..Default::default() };
        // The main one comes first here, whatever its number is.
        let pc = Pc { screens: vec![s(r"\\.\DISPLAY10", 7), s(r"\\.\DISPLAY2", 8), s(r"\\.\DISPLAY1", 9)], ..Default::default() };
        assert_eq!([7, 8, 9].map(|m| pc.number(m)), [2, 1, 0]);
        assert_eq!(Pc::default().number(5), 0);
    }
    #[test]
    fn a_folder_is_small_only_when_it_shows() {
        let f = |sizes| Folder { sizes, busy: false }.small();
        assert!(f(Some((1000, 600))) && !f(Some((1000, 990))) && !f(Some((1000, 1100))) && !f(None) && !f(Some((0, 0))));
    }
}
