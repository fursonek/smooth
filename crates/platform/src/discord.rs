//! Talks with the Discord app on this computer, over the pipe it has for other programs. The user allows it once, in a window of
//! Discord; what we get for that is kept sealed and goes to nobody but Discord.
use crate::util::{data_dir, now};
use crate::{vault, web};
use serde_json::{json, Value};
use smooth_core::discord::{letters, Call, Talk, Told, Wish, SCOPES, STREAM};
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use windows::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;
use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, PeekNamedPipe};
use windows::Win32::System::IO::CancelSynchronousIo;

const TOKENS: &str = "https://discord.com/api/oauth2/token";
/// How long until it is looked again whether Discord runs. Nothing tells when a pipe appears.
const AGAIN: Duration = Duration::from_secs(10);
/// A call with everybody in a large server is long, but not as long as this.
const LONGEST: usize = 8 << 20;
const DAY: i64 = 86_400;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stand {
    /// The user has not allowed it yet, or not any more.
    #[default]
    Ask,
    /// Discord asks the user at the moment.
    Asks,
    /// Discord does not run.
    Away,
    In,
    Wrong(String),
}
#[derive(Clone, Debug)]
pub enum Said {
    Stand(Stand),
    Call(Option<Call>),
    /// What the user has allowed: to mute and to leave, and to share the screen.
    Can(bool, bool),
}

/// Ends it when it is dropped.
pub struct Line {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Line {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let Some(t) = self.thread.take() else { return };
        // It may be about to read just now, so once is not enough.
        crate::util::thread("discord-end", move || {
            while !t.is_finished() {
                let _ = unsafe { CancelSynchronousIo(HANDLE(t.as_raw_handle())) };
                t.thread().unpark();
                std::thread::sleep(Duration::from_millis(20));
            }
        });
    }
}

/// What we have to show for ourselves.
struct Pass {
    app: String,
    access: String,
    renew: String,
    until: i64,
    /// What it is good for, with spaces in between.
    scope: String,
}
fn file() -> std::path::PathBuf {
    data_dir().join("discord.json")
}
impl Pass {
    fn kept(app: &str) -> Option<Pass> {
        let v: Value = serde_json::from_slice(&vault::read(file()).ok()?).ok()?;
        let s = |k: &str| v[k].as_str().map(str::to_string);
        Some(Pass { app: s("app")?, access: s("access")?, renew: s("renew")?, until: v["until"].as_i64()?, scope: s("scope").unwrap_or_default() }).filter(|p| p.app == app)
    }
    fn keep(&self) {
        let v = json!({ "app": self.app, "access": self.access, "renew": self.renew, "until": self.until, "scope": self.scope });
        let _ = smooth_core::store::write_atomic(&file(), &vault::seal(v.to_string().into_bytes()));
    }
    fn read(app: &str, v: &Value) -> Option<Pass> {
        let s = |k: &str| v[k].as_str().map(str::to_string);
        Some(Pass { app: app.into(), access: s("access_token")?, renew: s("refresh_token")?, until: now() + v["expires_in"].as_i64()?, scope: s("scope").unwrap_or_default() })
    }
    fn can(&self, what: &str) -> bool {
        self.scope.split(' ').any(|s| s == what)
    }
}
/// Nothing is kept of what the user had allowed.
pub fn forget() {
    let _ = std::fs::remove_file(file());
}

enum Bad {
    /// The line is gone. Later, perhaps.
    Gone,
    /// The user has to allow it anew.
    Ask,
    Wrong(String),
}
impl From<std::io::Error> for Bad {
    fn from(_: std::io::Error) -> Self {
        Bad::Gone
    }
}
type Res<T> = std::result::Result<T, Bad>;

/// A new pass from Discord, for a code or for the one before.
fn pass(app: &str, what: &[(&str, &str)]) -> Res<Pass> {
    // All of these are letters, digits and a few signs that an address may have. Anything else has no business there.
    let plain = |s: &str| s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b));
    if !what.iter().all(|(_, v)| plain(v)) {
        return Err(Bad::Ask);
    }
    let form = what.iter().fold(format!("client_id={app}"), |f, (k, v)| format!("{f}&{k}={v}"));
    let (code, text) = web::post(TOKENS, &form).map_err(|_| Bad::Gone)?;
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    match code {
        200 => {
            let p = Pass::read(app, &v).ok_or(Bad::Ask)?;
            p.keep();
            Ok(p)
        }
        // Discord has trouble of its own, or has been asked too often.
        429 | 500.. => Err(Bad::Gone),
        _ if v["error"] == "invalid_client" => Err(Bad::Wrong("Switch on “Public Client” for the application, on its OAuth2 page at Discord".into())),
        _ => Err(Bad::Ask),
    }
}

struct Pipe(File);
impl Pipe {
    fn send(&mut self, op: u32, v: &Value) -> Res<()> {
        let b = v.to_string().into_bytes();
        let all = [&op.to_le_bytes()[..], &(b.len() as u32).to_le_bytes(), &b].concat();
        Ok(self.0.write_all(&all)?)
    }
    /// The next message that is about something.
    fn next(&mut self) -> Res<Value> {
        loop {
            let mut head = [0u8; 8];
            self.0.read_exact(&mut head)?;
            let n = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap_or_default());
            let (op, len) = (n(0), n(4) as usize);
            if len > LONGEST {
                return Err(Bad::Gone);
            }
            let mut b = vec![0; len];
            self.0.read_exact(&mut b)?;
            let v: Value = serde_json::from_slice(&b).unwrap_or_default();
            match op {
                1 => return Ok(v),
                2 if v["code"] == 4000 => return Err(Bad::Wrong("Discord does not know an application with this ID".into())),
                2 => return Err(Bad::Gone),
                3 => self.send(4, &v)?,
                _ => {}
            }
        }
    }
    /// The Discord that answers first.
    fn open(app: &str) -> Res<Pipe> {
        for i in 0..10 {
            let Ok(f) = File::options().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(format!(r"\\.\pipe\discord-ipc-{i}")) else { continue };
            let mut pid = 0;
            let known = unsafe { GetNamedPipeServerProcessId(HANDLE(f.as_raw_handle()), &mut pid) }.is_ok();
            // Other programs take the same name to hear what games say. They have no calls.
            let exe = crate::util::process_path(pid).filter(|_| known).unwrap_or_default();
            if !crate::util::file_stem(&exe).to_lowercase().starts_with("discord") {
                continue;
            }
            let mut p = Pipe(f);
            p.send(0, &json!({ "v": 1, "client_id": app }))?;
            match p.next() {
                Ok(v) if v["evt"] == "READY" => return Ok(p),
                Err(Bad::Wrong(e)) => return Err(Bad::Wrong(e)),
                _ => {}
            }
        }
        Err(Bad::Gone)
    }
}
/// Something only we know, and the sum of it. Whoever shows the first later is the one who has shown the second before.
pub(crate) fn proof() -> Option<(String, String)> {
    let mut b = [0u8; 32];
    if unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_err() {
        return None;
    }
    let proof = letters(&b);
    let sum = crate::util::sha256(proof.as_bytes());
    let sum: Vec<u8> = (0..sum.len() / 2).filter_map(|i| u8::from_str_radix(&sum[i * 2..i * 2 + 2], 16).ok()).collect();
    (sum.len() == 32).then(|| (proof, letters(&sum)))
}
/// Lets Discord ask the user.
fn may_we(p: &mut Pipe, talk: &mut Talk, app: &str, scopes: &[&str]) -> Res<Pass> {
    let (proof, sum) = proof().ok_or(Bad::Gone)?;
    p.send(1, &talk.may_we(app, &sum, scopes))?;
    loop {
        let v = p.next()?;
        if v["cmd"] != "AUTHORIZE" {
            continue;
        }
        if let Some(code) = v["data"]["code"].as_str() {
            return pass(app, &[("grant_type", "authorization_code"), ("code", code), ("code_verifier", &proof)]);
        }
        return match v["data"]["message"].as_str() {
            Some(m) if v["evt"] == "ERROR" && !m.contains("denied") && !m.contains("cancel") => Err(Bad::Wrong(m.chars().take(200).collect())),
            _ => Err(Bad::Ask),
        };
    }
}

/// From the first word until the line breaks.
fn talk(app: &str, ask: &mut bool, stop: &AtomicBool, said: &impl Fn(Said)) -> Res<()> {
    let kept = Pass::kept(app);
    if kept.is_none() && !*ask {
        return Err(Bad::Ask);
    }
    let mut pipe = Pipe::open(app)?;
    let mut talk = Talk::default();
    let renewed = |p: &Pass| pass(app, &[("grant_type", "refresh_token"), ("refresh_token", &p.renew)]);
    let mut pass = match kept {
        Some(p) if p.until - now() > DAY => p,
        Some(p) => match renewed(&p) {
            Ok(p) => p,
            // It is still good for now.
            Err(Bad::Gone) if p.until > now() => p,
            Err(e) => return Err(e),
        },
        None => {
            said(Said::Stand(Stand::Asks));
            // Once, and not again each time Discord starts.
            *ask = false;
            let all = [&SCOPES[..], &STREAM].concat();
            match may_we(&mut pipe, &mut talk, app, &all) {
                // The rest is worth having without that.
                Err(Bad::Wrong(e)) if e.to_lowercase().contains("scope") => may_we(&mut pipe, &mut talk, app, &SCOPES)?,
                r => r?,
            }
        }
    };
    pipe.send(1, &talk.here_we_are(&pass.access))?;
    let (mut fresh, mut out) = (false, vec![]);
    while !stop.load(Ordering::SeqCst) {
        match talk.hear(&pipe.next()?, &mut out) {
            Told::Nothing => {}
            Told::In => {
                said(Said::Can(pass.can(SCOPES[2]), pass.can(STREAM[1])));
                said(Said::Stand(Stand::In));
            }
            Told::Changed => said(Said::Call(talk.call.clone())),
            // It may have been taken back, or only be too old.
            Told::Out if fresh => return Err(Bad::Ask),
            Told::Out => {
                fresh = true;
                pass = renewed(&pass)?;
                pipe.send(1, &talk.here_we_are(&pass.access))?;
            }
        }
        for m in out.drain(..) {
            pipe.send(1, &m)?;
        }
    }
    Ok(())
}

/// Listens to the calls of this user until the line is dropped. With `ask` the user is asked if they have not allowed it yet.
pub fn listen(app: String, mut ask: bool, said: impl Fn(Said) + Send + 'static) -> Line {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let on = std::thread::Builder::new().name("discord".into()).stack_size(512 * 1024).spawn(move || loop {
        let end = talk(&app, &mut ask, &s, &said);
        if s.load(Ordering::SeqCst) {
            return;
        }
        said(Said::Call(None));
        match end {
            Ok(()) | Err(Bad::Gone) => said(Said::Stand(Stand::Away)),
            Err(Bad::Ask) => {
                forget();
                return said(Said::Stand(Stand::Ask));
            }
            Err(Bad::Wrong(e)) => return said(Said::Stand(Stand::Wrong(e))),
        }
        std::thread::park_timeout(AGAIN);
    });
    Line { stop, thread: on.ok() }
}

/// Does what the user wishes in their call. It has a line of its own, as the other one waits for news all the time and nobody can speak
/// on it meanwhile. That one stays: Discord takes everything back when whoever has muted somebody is gone.
pub struct Hand(Sender<(Wish, (bool, bool))>);
impl Hand {
    pub fn new(app: String, failed: impl Fn(Wish, String) + Send + 'static) -> Hand {
        let (to, from) = channel();
        crate::util::thread("discord-do", move || {
            let mut line: Option<Pipe> = None;
            let mut n = 0;
            for (wish, stands) in from {
                let (cmd, args) = Wish::order(wish, stands);
                // The line may be from before Discord was started anew.
                for again in [false, true] {
                    n += 1;
                    let done = match line.take().map_or_else(|| dial(&app), Ok) {
                        Ok(mut p) => p.ask(&json!({ "cmd": cmd, "args": args, "nonce": format!("w{n}") }), ANSWER).map(|a| (p, a)),
                        Err(e) => Err(e),
                    };
                    match done {
                        Ok((p, a)) => {
                            line = Some(p);
                            if let Some(a) = a.filter(|a| a["evt"] == "ERROR") {
                                failed(wish, a["data"]["message"].as_str().unwrap_or_default().chars().take(200).collect());
                            }
                            break;
                        }
                        Err(Bad::Gone) if !again => {}
                        Err(Bad::Wrong(e)) => {
                            failed(wish, e);
                            break;
                        }
                        Err(Bad::Gone) => failed(wish, "Discord does not answer".into()),
                        Err(Bad::Ask) => {
                            failed(wish, "Connect it again in the settings".into());
                            break;
                        }
                    }
                }
            }
        });
        Hand(to)
    }
    /// `stands`: whether the user is muted, and whether they hear nobody.
    pub fn wish(&self, w: Wish, stands: (bool, bool)) {
        let _ = self.0.send((w, stands));
    }
}
/// How long an answer is waited for. Discord may first ask the user something, and then it is not worth waiting.
const ANSWER: Duration = Duration::from_secs(2);
fn dial(app: &str) -> Res<Pipe> {
    let pass = Pass::kept(app).ok_or(Bad::Ask)?;
    let mut p = Pipe::open(app)?;
    match p.ask(&Talk::default().here_we_are(&pass.access), ANSWER * 2)? {
        Some(a) if a["evt"] != "ERROR" => Ok(p),
        Some(_) => Err(Bad::Ask),
        None => Err(Bad::Gone),
    }
}
impl Pipe {
    /// Says something and waits for the answer to it, but not for ever.
    fn ask(&mut self, v: &Value, most: Duration) -> Res<Option<Value>> {
        self.send(1, v)?;
        let since = std::time::Instant::now();
        while since.elapsed() < most {
            let mut there = 0;
            if unsafe { PeekNamedPipe(HANDLE(self.0.as_raw_handle()), None, 0, None, Some(&mut there), None) }.is_err() {
                return Err(Bad::Gone);
            }
            if there == 0 {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            let a = self.next()?;
            if a["nonce"] == v["nonce"] {
                return Ok(Some(a));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// With the Discord of whoever runs it: `DISCORD_APP` is the number of their application, and `SMOOTH_HOME` a folder for the pass.
    #[test]
    #[ignore = "needs Discord, and somebody who allows it"]
    fn hears_a_real_call() {
        let (to, from) = std::sync::mpsc::channel();
        let t = std::time::Instant::now();
        let line = listen(std::env::var("DISCORD_APP").unwrap(), true, move |s| drop(to.send(s)));
        let long = Duration::from_secs(std::env::var("DISCORD_FOR").ok().and_then(|s| s.parse().ok()).unwrap_or(60));
        while let Ok(s) = from.recv_timeout(long.saturating_sub(t.elapsed())) {
            let at = t.elapsed().as_secs_f32();
            match s {
                Said::Stand(s) => println!("{at:.1} {s:?}"),
                Said::Can(v, s) => println!("{at:.1} may mute and leave {v}, may stream {s}"),
                // No names: this is read by others.
                Said::Call(c) => println!("{at:.1} {:?}", c.map(|c| c.people.iter().map(|p| (p.talks, p.muted, p.deaf, p.picture().is_some())).collect::<Vec<_>>())),
            }
        }
        let t = std::time::Instant::now();
        drop(line);
        while from.recv_timeout(Duration::from_secs(3)).is_ok() {}
        assert!(t.elapsed() < Duration::from_secs(2), "it ends at once");
    }
}
