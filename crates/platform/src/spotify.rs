//! Spotify without its app. Its servers are asked from here. The sound comes from the player Spotify has for pages, as it allows no other:
//! that runs in the browser that is part of Windows, in a process of its own, in a window nobody sees, and only while there is music.
use crate::ask::Job;
use crate::util::{data_dir, now, thread};
use crate::{vault, web};
use serde_json::{json, Value};
use smooth_core::spotify::{ask, came_back, liked_by, permission, trouble, Again, Item, Now, Place, Play, BACK, PORT};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

pub const ARG: &str = "--spotify";
const TOKENS: &str = "https://accounts.spotify.com/api/token";
/// How long the player waits for more after the music has stopped. It is a browser, and not a small one.
const REST: Duration = Duration::from_secs(600);
/// How long somebody may take to sign in.
const PATIENCE: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stand {
    #[default]
    Ask,
    /// The page on which the user allows it is open.
    Asks,
    In,
    Wrong(String),
}
#[derive(Clone, Debug)]
pub enum Said {
    Stand(Stand),
    /// A page for the browser of the user.
    Open(String),
    /// What is there, and from which place on the list. At the end: whether there is more.
    Found(Place, usize, Vec<Item>, bool),
    /// It could not be had, and why.
    Missing(Place, String),
    /// The player is being started for something.
    Starts,
    Now(Option<Now>),
    /// Whether that song is one of the liked ones.
    Likes(String, bool),
    Queued,
    Failed(String),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    SignIn,
    Look(Place, usize),
    Play(Play),
    /// The liked songs are a list, but one that only goes by the name of its owner.
    Liked(Play),
    Toggle,
    Next,
    Back,
    Seek(f64),
    Volume(f32),
    Mix(bool),
    Again(Again),
    Queue(String),
    Likes(String),
    Like(String, bool),
    Quiet,
}
enum In {
    Ask(Ask),
    /// The browser came back with a code, and what we have to show for it.
    Code(Result<(String, String), String>),
    /// From the player with that number. `None`: it has ended.
    Player(u32, Option<Value>),
    End,
}

struct Pass {
    app: String,
    access: String,
    renew: String,
    until: i64,
    /// Who it is, as Spotify calls them.
    user: String,
}
fn file() -> std::path::PathBuf {
    data_dir().join("spotify.json")
}
impl Pass {
    fn kept(app: &str) -> Option<Pass> {
        let v: Value = serde_json::from_slice(&vault::read(file()).ok()?).ok()?;
        let s = |k: &str| v[k].as_str().map(str::to_string);
        Some(Pass { app: s("app")?, access: s("access")?, renew: s("renew")?, until: v["until"].as_i64()?, user: s("user").unwrap_or_default() }).filter(|p| p.app == app)
    }
    fn keep(&self) {
        let v = json!({ "app": self.app, "access": self.access, "renew": self.renew, "until": self.until, "user": self.user });
        let _ = smooth_core::store::write_atomic(&file(), &vault::seal(v.to_string().into_bytes()));
    }
}
/// Nothing is kept of what the user had allowed, nor of the browser that played.
pub fn forget() {
    let _ = std::fs::remove_file(file());
    thread("spotify-forget", || {
        // It may still be about to end.
        for _ in 0..20 {
            if std::fs::remove_dir_all(room()).is_ok() || !room().exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}
/// Where the browser keeps its things.
fn room() -> std::path::PathBuf {
    data_dir().join("spotify")
}
/// Whether the user has allowed it, without asking anybody.
pub fn known(app: &str) -> bool {
    Pass::kept(app).is_some()
}

enum Bad {
    /// Spotify cannot be reached.
    Gone,
    /// The user has to sign in anew.
    Ask,
    Wrong(String),
}
type Res<T> = std::result::Result<T, Bad>;
impl Bad {
    fn words(self) -> String {
        match self {
            Bad::Gone => "Spotify cannot be reached".into(),
            Bad::Ask => "Sign in again in the settings".into(),
            Bad::Wrong(e) => e,
        }
    }
}

/// A new pass, for a code or for the one before.
fn pass(app: &str, before: Option<&Pass>, what: &[(&str, &str)]) -> Res<Pass> {
    let form = what.iter().fold(format!("client_id={app}"), |f, (k, v)| format!("{f}&{k}={}", smooth_core::search::encode(v)));
    let (code, text) = web::post(TOKENS, &form).map_err(|_| Bad::Gone)?;
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    match code {
        200 => {
            let s = |k: &str| v[k].as_str().map(str::to_string);
            let p = Pass {
                app: app.into(),
                access: s("access_token").ok_or(Bad::Ask)?,
                // It may leave the old one as it is.
                renew: s("refresh_token").or_else(|| before.map(|p| p.renew.clone())).ok_or(Bad::Ask)?,
                until: now() + v["expires_in"].as_i64().unwrap_or(3600),
                user: before.map(|p| p.user.clone()).unwrap_or_default(),
            };
            p.keep();
            Ok(p)
        }
        429 | 500.. => Err(Bad::Gone),
        _ if v["error"] == "invalid_client" => Err(Bad::Wrong("Spotify does not know an application with this ID".into())),
        _ => Err(Bad::Ask),
    }
}

/// Nobody waits any more, as it was asked anew or is over.
const STOPPED: &str = "stopped";
/// Waits for the browser of the user to come back. Nobody but this computer can reach it.
fn wait(l: TcpListener, state: &str, over: impl Fn() -> bool) -> Result<String, String> {
    let _ = l.set_nonblocking(true);
    let since = Instant::now();
    while since.elapsed() < PATIENCE && !over() {
        let Ok((mut c, _)) = l.accept() else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        let end = came_back(&first_line(&mut c), state);
        let (code, text) = match &end {
            Some(Ok(_)) => ("200 OK", "Uni Launcher may use your Spotify now. You can close this page."),
            Some(Err(_)) => ("200 OK", "Nothing was allowed. You can close this page."),
            None => ("404 Not Found", ""),
        };
        let page = format!("<!doctype html><meta charset=utf-8><title>Uni Launcher</title><body style=\"font:18px Segoe UI,sans-serif;margin:20vh auto;text-align:center\">{text}");
        let _ = write!(c, "HTTP/1.1 {code}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{page}", page.len());
        if let Some(e) = end {
            return e;
        }
    }
    Err(if over() { STOPPED } else { "timeout" }.into())
}
fn first_line(c: &mut TcpStream) -> String {
    let _ = c.set_nonblocking(false);
    let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
    let mut all = vec![];
    let mut b = [0u8; 2048];
    while all.len() < 16384 && !all.windows(4).any(|w| w == b"\r\n\r\n") {
        match c.read(&mut b) {
            Ok(n) if n > 0 => all.extend_from_slice(&b[..n]),
            _ => break,
        }
    }
    String::from_utf8_lossy(&all).lines().next().unwrap_or_default().to_string()
}

/// The process with the player in it.
struct Player {
    number: u32,
    child: Child,
    to: Option<ChildStdin>,
    /// What Spotify calls it, as soon as it is ready.
    device: Option<String>,
    _job: Option<Job>,
}
impl Player {
    fn new(number: u32, volume: f32, back: Sender<In>) -> std::io::Result<Player> {
        let mut child =
            Command::new(std::env::current_exe()?).args([ARG, &volume.to_string()]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn()?;
        // A browser left behind would keep its folder to itself, and the next one could not start.
        let job = Job::new().ok().filter(|j| j.take(&child).is_ok());
        let (to, from) = (child.stdin.take(), child.stdout.take());
        thread("spotify-hears", move || {
            for l in from.into_iter().flat_map(|f| BufReader::new(f).lines().map_while(Result::ok)) {
                if let Ok(v) = serde_json::from_str(&l) {
                    let _ = back.send(In::Player(number, Some(v)));
                }
            }
            let _ = back.send(In::Player(number, None));
        });
        Ok(Player { number, child, to, device: None, _job: job })
    }
    fn tell(&mut self, v: Value) {
        if let Some(t) = &mut self.to {
            let _ = t.write_all(format!("{v}\n").as_bytes());
        }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        // With nobody to listen to, it ends.
        self.to = None;
        let until = Instant::now() + Duration::from_secs(3);
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(30));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Ends with everything that belongs to it when it is dropped.
pub struct Line {
    to: Sender<In>,
    stop: Arc<AtomicBool>,
}
impl Line {
    pub fn ask(&self, a: Ask) {
        let _ = self.to.send(In::Ask(a));
    }
}
impl Drop for Line {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.to.send(In::End);
    }
}

pub fn open(app: String, volume: f32, said: impl Fn(Said) + Send + 'static) -> Line {
    let (to, from) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let mut w =
        Worker { app, volume, said: Box::new(said), to: to.clone(), stop: stop.clone(), pass: None, player: None, count: 0, asks: Default::default(), wants: None, now: None, quiet: Instant::now() };
    thread("spotify", move || w.run(from));
    Line { to, stop }
}

struct Worker {
    app: String,
    volume: f32,
    said: Box<dyn Fn(Said) + Send>,
    to: Sender<In>,
    stop: Arc<AtomicBool>,
    pass: Option<Pass>,
    player: Option<Player>,
    count: u32,
    /// Ends the waiting for somebody who signs in.
    asks: Arc<AtomicBool>,
    /// What is to play as soon as the player is ready.
    wants: Option<Play>,
    now: Option<Now>,
    /// Since when nothing plays.
    quiet: Instant,
}
impl Worker {
    fn run(&mut self, from: Receiver<In>) {
        self.pass = Pass::kept(&self.app);
        (self.said)(Said::Stand(if self.pass.is_some() { Stand::In } else { Stand::Ask }));
        loop {
            let busy = self.now.as_ref().is_some_and(|n| n.playing) || self.wants.is_some();
            let next = match &self.player {
                Some(_) if !busy => from.recv_timeout(REST.saturating_sub(self.quiet.elapsed())),
                _ => from.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match next {
                _ if self.stop.load(Ordering::SeqCst) => return,
                Ok(In::Ask(a)) => self.asked(a),
                Ok(In::Code(c)) => self.signed_in(c),
                Ok(In::Player(n, v)) if self.player.as_ref().is_some_and(|p| p.number == n) => self.heard(v),
                Ok(In::Player(..)) => {}
                // What was on stays there to go on with.
                Err(RecvTimeoutError::Timeout) => self.player = None,
                Ok(In::End) | Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
    fn say(&self, s: Said) {
        (self.said)(s);
    }
    fn fail(&mut self, e: Bad) {
        if matches!(e, Bad::Ask) {
            self.out();
        }
        self.say(Said::Failed(e.words()));
    }
    /// The user has taken it back, or it was too long ago.
    fn out(&mut self) {
        (self.pass, self.player, self.wants, self.now) = (None, None, None, None);
        let _ = std::fs::remove_file(file());
        self.say(Said::Now(None));
        self.say(Said::Stand(Stand::Ask));
    }

    fn sign_in(&mut self) {
        let (Some((proof, sum)), Some((state, _))) = (crate::discord::proof(), crate::discord::proof()) else { return };
        // The page may have been closed by accident. Whoever waited for it gives the port back in a moment.
        self.asks.store(true, Ordering::SeqCst);
        self.asks = Default::default();
        let bind = || TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).map_err(|_| std::thread::sleep(Duration::from_millis(150))).ok();
        let l = match (0..8).find_map(|_| bind()) {
            Some(l) => l,
            None => return self.say(Said::Stand(Stand::Wrong(format!("Another program is using port {PORT}, or another Uni Launcher is signing in")))),
        };
        self.say(Said::Stand(Stand::Asks));
        self.say(Said::Open(permission(&self.app, &state, &sum)));
        let (to, stop, asks) = (self.to.clone(), self.stop.clone(), self.asks.clone());
        thread("spotify-wait", move || {
            let _ = to.send(In::Code(wait(l, &state, || stop.load(Ordering::SeqCst) || asks.load(Ordering::SeqCst)).map(|c| (c, proof))));
        });
    }
    fn signed_in(&mut self, c: Result<(String, String), String>) {
        let stand = match c {
            Err(e) if e == STOPPED => return,
            Err(e) if e == "access_denied" || e == "timeout" => Stand::Ask,
            Err(e) => Stand::Wrong(format!("Spotify says: {e}")),
            Ok((code, proof)) => match pass(&self.app, None, &[("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", BACK), ("code_verifier", &proof)]) {
                Ok(p) => {
                    self.pass = Some(p);
                    match self.request("GET", &ask::me(), "") {
                        Ok(me) => {
                            if let Some(p) = &mut self.pass {
                                p.user = me["id"].as_str().unwrap_or_default().into();
                                p.keep();
                            }
                            if me["product"].as_str().is_some_and(|p| p != "premium") {
                                self.say(Said::Failed("You can look around, but Spotify plays here only with Premium".into()));
                            }
                            Stand::In
                        }
                        // Everything else would be refused as well.
                        Err(Bad::Wrong(e)) => {
                            self.pass = None;
                            let _ = std::fs::remove_file(file());
                            Stand::Wrong(e)
                        }
                        Err(_) => Stand::In,
                    }
                }
                Err(Bad::Ask) => Stand::Wrong("Spotify did not accept the sign-in. Try it once more".into()),
                Err(e) => Stand::Wrong(e.words()),
            },
        };
        self.say(Said::Stand(stand));
    }

    /// The pass, a new one if it is about to end.
    fn fresh(&mut self, anew: bool) -> Res<String> {
        let p = self.pass.as_ref().ok_or(Bad::Ask)?;
        if anew || p.until - now() < 120 {
            let new = match pass(&self.app, Some(p), &[("grant_type", "refresh_token"), ("refresh_token", &p.renew)]) {
                Ok(new) => new,
                Err(Bad::Gone) if !anew && p.until > now() => return Ok(p.access.clone()),
                Err(e) => return Err(e),
            };
            self.pass = Some(new);
        }
        Ok(self.pass.as_ref().ok_or(Bad::Ask)?.access.clone())
    }
    fn request(&mut self, method: &str, url: &str, body: &str) -> Res<Value> {
        for anew in [false, true] {
            let pass = self.fresh(anew)?;
            let (code, text) = web::with_pass(method, url, &pass, body).map_err(|_| Bad::Gone)?;
            match code {
                200..=299 => return Ok(serde_json::from_str(&text).unwrap_or_default()),
                401 if !anew => {}
                401 => return Err(Bad::Ask),
                _ => return Err(Bad::Wrong(trouble(code, &text))),
            }
        }
        Err(Bad::Ask)
    }

    fn asked(&mut self, a: Ask) {
        let device = self.player.as_ref().and_then(|p| p.device.clone());
        match a {
            Ask::SignIn => self.sign_in(),
            Ask::Look(p, from) => {
                let Some(url) = p.address(from) else { return };
                match self.request("GET", &url, "") {
                    Ok(v) => {
                        let (all, more) = p.read(&v);
                        self.say(Said::Found(p, from, all, more));
                    }
                    Err(e) => {
                        if matches!(e, Bad::Ask) {
                            self.out();
                        }
                        self.say(Said::Missing(p, e.words()));
                    }
                }
            }
            Ask::Liked(mut p) => {
                p.from = self.pass.as_ref().map(|p| liked_by(&p.user)).unwrap_or_default();
                self.play(p);
            }
            Ask::Play(p) => self.play(p),
            Ask::Toggle => match (&mut self.player, &self.now) {
                (Some(p), Some(_)) if p.device.is_some() => p.tell(json!({ "do": "toggle" })),
                // The player has ended since. It goes on where it was.
                (_, Some(n)) => {
                    let p = Play { from: n.from.clone(), first: n.song.uri.clone(), songs: vec![n.song.uri.clone()], at: n.at, mixed: None };
                    self.play(p);
                }
                _ => {}
            },
            Ask::Next => self.tell(json!({ "do": "next" })),
            Ask::Back => self.tell(json!({ "do": "back" })),
            Ask::Quiet => self.tell(json!({ "do": "pause" })),
            Ask::Seek(s) => self.tell(json!({ "seek": (s.max(0.0) * 1000.0) as u64 })),
            Ask::Volume(v) => {
                self.volume = v.clamp(0.0, 1.0);
                self.tell(json!({ "volume": self.volume }));
            }
            Ask::Mix(_) | Ask::Again(_) | Ask::Queue(_) if device.is_none() => self.say(Said::Failed("Play something first".into())),
            Ask::Mix(on) => self.order("PUT", ask::mix(on, &device.unwrap_or_default())),
            Ask::Again(a) => self.order("PUT", ask::again(a, &device.unwrap_or_default())),
            Ask::Queue(uri) => match self.request("POST", &ask::queue(&uri, &device.unwrap_or_default()), "") {
                Ok(_) => self.say(Said::Queued),
                Err(e) => self.fail(e),
            },
            Ask::Likes(uri) => {
                // Not worth a word if it cannot be had.
                if let Ok(v) = self.request("GET", &ask::likes(&uri), "") {
                    self.say(Said::Likes(uri, v[0] == true));
                }
            }
            Ask::Like(uri, on) => match self.request(if on { "PUT" } else { "DELETE" }, &ask::like(&uri), "") {
                Ok(_) => self.say(Said::Likes(uri, on)),
                Err(e) => {
                    self.say(Said::Likes(uri, !on));
                    self.fail(e);
                }
            },
        }
    }
    fn tell(&mut self, v: Value) {
        if let Some(p) = &mut self.player {
            p.tell(v);
        }
    }
    fn order(&mut self, method: &str, url: String) {
        if let Err(e) = self.request(method, &url, "") {
            self.fail(e);
        }
    }

    fn play(&mut self, p: Play) {
        if self.pass.is_none() {
            return self.say(Said::Stand(Stand::Ask));
        }
        if self.player.as_ref().is_some_and(|p| p.device.is_some()) {
            return self.begin(p);
        }
        self.wants = Some(p);
        if self.player.is_none() {
            self.say(Said::Starts);
            self.count += 1;
            match Player::new(self.count, self.volume, self.to.clone()) {
                Ok(p) => self.player = Some(p),
                Err(e) => {
                    self.wants = None;
                    self.say(Said::Failed(e.to_string()));
                }
            }
        }
    }
    fn begin(&mut self, p: Play) {
        let Some(device) = self.player.as_ref().and_then(|p| p.device.clone()) else { return };
        self.quiet = Instant::now();
        let mut last = Bad::Wrong("There is nothing to play here".into());
        for o in p.orders() {
            // Spotify may need a moment until it knows its own player.
            for again in 0..4 {
                match self.request("PUT", &ask::play(&device), &o.to_string()) {
                    Ok(_) => {
                        if let Some(on) = p.mixed.filter(|on| *on != self.now.as_ref().is_some_and(|n| n.mixed)) {
                            self.order("PUT", ask::mix(on, &device));
                        }
                        return;
                    }
                    Err(Bad::Wrong(e)) if e.contains("not ready") && again < 3 => std::thread::sleep(Duration::from_millis(700)),
                    Err(Bad::Wrong(e)) => {
                        last = Bad::Wrong(e);
                        break;
                    }
                    Err(e) => return self.fail(e),
                }
            }
        }
        self.say(Said::Now(self.now.clone()));
        self.fail(last);
    }
    fn heard(&mut self, v: Option<Value>) {
        let Some(v) = v else {
            (self.player, self.wants) = (None, None);
            if let Some(n) = &mut self.now {
                n.playing = false;
            }
            return self.say(Said::Now(self.now.clone()));
        };
        if v["ask"] == "pass" {
            match self.fresh(false) {
                Ok(p) => self.tell(json!({ "pass": p })),
                Err(e) => self.fail(e),
            }
        } else if let Some(id) = v["ready"].as_str() {
            if let Some(p) = &mut self.player {
                p.device = Some(id.into());
            }
            if let Some(p) = self.wants.take() {
                self.begin(p);
            }
        } else if v["away"] == true {
            if let Some(p) = &mut self.player {
                p.device = None;
            }
        } else if let Some(s) = v.get("now") {
            // Nothing: it goes on somewhere else, or nowhere.
            let new = Now::read(s);
            match new {
                Some(n) => self.now = Some(n),
                None => {
                    if let Some(n) = &mut self.now {
                        n.playing = false;
                    }
                }
            }
            if !self.now.as_ref().is_some_and(|n| n.playing) {
                self.quiet = Instant::now();
            }
            self.say(Said::Now(self.now.clone()));
        } else if let Some(w) = v["wrong"].as_str() {
            let why = v["why"].as_str().unwrap_or_default();
            let text = match w {
                "account_error" => "Spotify plays here only with Premium".into(),
                "authentication_error" => "Spotify did not accept the sign-in for playing. Disconnect and connect it again in the settings".into(),
                "initialization_error" => "The browser of Windows cannot play music from Spotify here".into(),
                "load" | "connect" => "The player of Spotify cannot be reached".into(),
                _ => format!("Spotify cannot play this{}", if why.is_empty() { String::new() } else { format!(" ({})", why.chars().take(120).collect::<String>()) }),
            };
            if w != "playback_error" {
                (self.player, self.wants) = (None, None);
                self.say(Said::Now(self.now.clone()));
            }
            self.say(Said::Failed(text));
        }
    }
}

pub use page::serve;
/// The process with the browser.
mod page {
    use super::room;
    use std::io::{BufRead, Write};
    use std::sync::mpsc::{channel, Receiver};
    use std::time::Duration;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::*;
    use windows::core::*;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::*;

    const PAGE: &str = include_str!("spotify.html");
    /// Something has come for the page.
    const NEWS: u32 = WM_APP + 1;
    /// Spotify only plays in pages that came over a safe line. Nobody can own a name that ends like this.
    const HOST: &str = "smooth.invalid";

    extern "system" fn quiet(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }
    fn browser(folder: &std::path::Path, h: HWND) -> std::result::Result<ICoreWebView2Controller, Box<dyn std::error::Error>> {
        let o = CoreWebView2EnvironmentOptions::default();
        unsafe {
            // Nobody can click into a page that is not seen, and without a click it would not be allowed to make a sound.
            o.set_additional_browser_arguments("--autoplay-policy=no-user-gesture-required".into());
        }
        let o: ICoreWebView2EnvironmentOptions = o.into();
        let (folder, (to, from)) = (HSTRING::from(folder), channel());
        CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |f| unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &o, &f) }.map_err(webview2_com::Error::WindowsError)),
            Box::new(move |e, v| e.map(|_| drop(to.send(v)))),
        )?;
        let env = from.recv()?.ok_or("no browser")?;
        let (to, from) = channel();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |f| unsafe { env.CreateCoreWebView2Controller(h, &f) }.map_err(webview2_com::Error::WindowsError)),
            Box::new(move |e, v| e.map(|_| drop(to.send(v)))),
        )?;
        Ok(from.recv()?.ok_or("no browser")?)
    }
    fn show(c: &ICoreWebView2Controller, page: &std::path::Path, volume: f32) -> windows::core::Result<ICoreWebView2> {
        unsafe {
            let w = c.CoreWebView2()?;
            let s = w.Settings()?;
            s.SetAreDevToolsEnabled(false)?;
            s.SetAreHostObjectsAllowed(false)?;
            s.SetIsStatusBarEnabled(false)?;
            // It counts as seen, although its window is never shown: a page that is hidden from the start gets no sound at all.
            c.SetIsVisible(true)?;
            w.cast::<ICoreWebView2_3>()?.SetVirtualHostNameToFolderMapping(&HSTRING::from(HOST), &HSTRING::from(page), COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY)?;
            let mut t = 0;
            w.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(|_, a| {
                    let mut s = PWSTR::null();
                    if a.is_some_and(|a| a.TryGetWebMessageAsString(&mut s).is_ok()) {
                        let mut o = std::io::stdout().lock();
                        let _ = writeln!(o, "{}", CoTaskMemPWSTR::from(s));
                        let _ = o.flush();
                    }
                    Ok(())
                })),
                &mut t,
            )?;
            // It stays on its page, opens no other, and ends with it.
            w.add_NewWindowRequested(&NewWindowRequestedEventHandler::create(Box::new(|_, a| a.map_or(Ok(()), |a| a.SetHandled(true)))), &mut t)?;
            let me = GetCurrentThreadId();
            w.add_ProcessFailed(&ProcessFailedEventHandler::create(Box::new(move |_, _| PostThreadMessageW(me, WM_QUIT, WPARAM(0), LPARAM(0)))), &mut t)?;
            w.Navigate(&HSTRING::from(format!("https://{HOST}/player.html?volume={volume}")))?;
            Ok(w)
        }
    }
    fn hears(me: u32) -> Receiver<String> {
        let (to, from) = channel();
        std::thread::spawn(move || {
            for l in std::io::stdin().lock().lines().map_while(std::io::Result::ok) {
                let _ = to.send(l);
                let _ = unsafe { PostThreadMessageW(me, NEWS, WPARAM(0), LPARAM(0)) };
            }
            // With nobody to play for, it ends.
            let _ = unsafe { PostThreadMessageW(me, WM_QUIT, WPARAM(0), LPARAM(0)) };
        });
        from
    }

    /// Plays until nobody tells it anything any more.
    pub fn serve(args: &[String]) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let volume = args.first().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.5).clamp(0.0, 1.0);
        let page = room().join("page");
        std::fs::create_dir_all(&page)?;
        std::fs::write(page.join("player.html"), PAGE)?;
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let class = w!("SmoothSpotify");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(quiet), lpszClassName: class, ..Default::default() });
            let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!("Spotify"), WS_POPUP, 0, 0, 320, 200, None, None, None, None)?;
            let from = hears(GetCurrentThreadId());
            // One that ended the hard way may still have its folder for a moment, and then it is another one.
            let c = (0..6)
                .find_map(|n| {
                    let c = browser(&room().join(if n < 5 { "browser" } else { "browser2" }), h).ok();
                    if c.is_none() {
                        std::thread::sleep(Duration::from_millis(400));
                    }
                    c
                })
                .ok_or("the browser of Windows does not start")?;
            let w = show(&c, &page, volume)?;
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.hwnd.is_invalid() && m.message == NEWS {
                    for l in from.try_iter() {
                        w.PostWebMessageAsString(&HSTRING::from(l))?;
                    }
                    continue;
                }
                DispatchMessageW(&m);
            }
            c.Close()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_browser_comes_back_to_us_and_to_nobody_else() {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let at = l.local_addr().unwrap();
        let t = std::thread::spawn(move || wait(l, "right", || false));
        let get = |path: &str| {
            let mut c = TcpStream::connect(at).unwrap();
            write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut s = String::new();
            let _ = c.read_to_string(&mut s);
            s
        };
        assert!(get("/favicon.ico").starts_with("HTTP/1.1 404"));
        assert!(get("/smooth?code=bad&state=wrong").starts_with("HTTP/1.1 404"));
        assert!(get("/smooth?code=good&state=right").contains("You can close this page"));
        assert_eq!(t.join().unwrap(), Ok("good".into()));
    }
    #[test]
    fn nobody_waits_for_a_browser_when_it_is_over() {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let t = Instant::now();
        assert!(wait(l, "s", || true) == Err(STOPPED.into()) && t.elapsed() < Duration::from_secs(1));
    }
    /// Spotify itself, with a pass it does not know.
    #[test]
    #[ignore = "asks Spotify"]
    fn spotify_refuses_a_pass_it_does_not_know() {
        for (m, u) in [("GET", ask::me()), ("PUT", ask::mix(true, "x")), ("POST", ask::queue("spotify:track:x", "x")), ("DELETE", ask::like("spotify:track:4iV5W9uYEdYUVa79Axb7Rh"))] {
            let (code, text) = web::with_pass(m, &u, "nobody", "").unwrap();
            println!("{m} {code} {}", trouble(code, &text));
            assert_eq!(code, 401, "{m} {text}");
        }
        assert!(matches!(pass(&"0".repeat(32), None, &[("grant_type", "refresh_token"), ("refresh_token", "x")]), Err(Bad::Wrong(_) | Bad::Ask)));
    }
}
