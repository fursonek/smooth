//! Torrents come through a process of their own: what strangers send is read there, and it can start nothing. From here it is told what to
//! fetch and where that goes, and here the files get their names at the end.
use crate::fetch::{finish, room, sleep, Said, Stop};
use smooth_core::fetch::{Download, Part, State};
use smooth_core::torrent::{hex, magnet, read, unhex, Order, Told, Torrent};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
use windows::Win32::System::Threading::{
    ProcessChildProcessPolicy, ProcessDynamicCodePolicy, ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy, ProcessStrictHandleCheckPolicy, SetProcessMitigationPolicy,
    BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, PROCESS_MITIGATION_POLICY,
};

pub const ARG: &str = "--torrent";
const KEEP: Duration = Duration::from_secs(10);

/// Where the torrent of a download is kept, so that it can go on. Nobody else needs to know what there is.
fn file(d: &Download) -> PathBuf {
    crate::util::data_dir().join("torrents").join(format!("{:x}", d.id))
}
fn keep(d: &Download, t: &Torrent) {
    let p = file(d);
    let _ = p.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(p, crate::vault::seal(t.bytes.clone()));
}
/// Fills in what is known of a torrent file. Then it can be started.
pub fn from_file(d: &mut Download, b: &[u8]) -> Result<(), String> {
    let t = read(b)?;
    known(d, &t);
    keep(d, &t);
    Ok(())
}
pub fn from_link(d: &mut Download, link: &str) -> bool {
    let Some(m) = magnet(link) else { return false };
    d.name = if m.name.is_empty() { "Torrent".into() } else { m.name };
    (d.torrent, d.url) = (m.link.clone(), m.link);
    true
}
fn known(d: &mut Download, t: &Torrent) {
    (d.name, d.size, d.programs, d.again) = (t.name.clone(), Some(t.size), t.programs(), true);
    d.parts = vec![Part { from: 0, to: t.size, at: 0 }];
    if d.torrent.is_empty() {
        d.torrent = "file".into();
    }
}
/// The torrent, and what there is of it if it is not whole.
pub fn throw_away(d: &Download) {
    let _ = std::fs::remove_file(file(d));
    if d.state != State::Done {
        let p = d.draft();
        let _ = if std::path::Path::new(&p).is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
    }
}

pub fn start(d: Download, share: bool, said: impl Fn(Said) + Send + Sync + 'static) -> Stop {
    let stop = Stop::default();
    let s = stop.clone();
    crate::util::thread("torrent", move || {
        let d = whole(d, share, &s, &|d: &Download, kept| said(Said { d: d.clone(), kept, over: false }));
        said(Said { d, kept: true, over: true });
    });
    stop
}

struct Helper {
    child: Child,
    to: Option<ChildStdin>,
    last: Arc<Mutex<Vec<Told>>>,
}
impl Helper {
    fn new() -> std::io::Result<Helper> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg(ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0)
            .spawn()?;
        let last = Arc::new(Mutex::new(vec![]));
        let (to, from) = (child.stdin.take(), child.stdout.take());
        let heard = last.clone();
        crate::util::thread("torrent-hears", move || {
            for l in from.into_iter().flat_map(|f| BufReader::new(f).lines().map_while(Result::ok)) {
                if let Some(t) = Told::read(&l) {
                    let mut all = heard.lock().unwrap_or_else(|e| e.into_inner());
                    // Only the newest state counts.
                    all.retain(|t| !matches!(t, Told::At { .. }));
                    all.push(t);
                }
            }
            heard.lock().unwrap_or_else(|e| e.into_inner()).push(Told::Failed("The download has stopped by itself".into()));
        });
        Ok(Helper { child, to, last })
    }
    fn tell(&mut self, o: &Order) -> std::io::Result<()> {
        self.to.as_mut().map_or(Ok(()), |t| t.write_all((o.line() + "\n").as_bytes()))
    }
    fn heard(&self) -> Vec<Told> {
        std::mem::take(&mut self.last.lock().unwrap_or_else(|e| e.into_inner()))
    }
}
impl Drop for Helper {
    fn drop(&mut self) {
        // With nobody to listen to, it ends.
        self.to = None;
        let until = Instant::now() + Duration::from_secs(5);
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn whole(mut d: Download, share: bool, stop: &Stop, said: &dyn Fn(&Download, bool)) -> Download {
    d.state = State::Runs;
    said(&d, true);
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
    let end = comes(&mut d, share, stop, said);
    unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    (d.others, d.checks) = (0, false);
    d.state = match end {
        _ if stop.dropped() => {
            throw_away(&d);
            State::Paused
        }
        Err(why) => State::Failed(why),
        Ok(false) => State::Paused,
        Ok(true) => match finish(&mut d) {
            Ok(()) => {
                let _ = std::fs::remove_file(file(&d));
                State::Done
            }
            Err(why) => State::Failed(why),
        },
    };
    d
}
/// Whether all of it is here.
fn comes(d: &mut Download, share: bool, stop: &Stop, said: &dyn Fn(&Download, bool)) -> Result<bool, String> {
    let mut h = Helper::new().map_err(|e| e.to_string())?;
    let kept = std::fs::read(file(d)).ok().and_then(|b| crate::vault::unseal(b).ok()).and_then(|b| read(&b).ok());
    let t = match kept {
        Some(t) => t,
        None => {
            let m = magnet(&d.torrent).ok_or("The torrent is no longer known")?;
            h.tell(&Order::Find(m.link)).map_err(|e| e.to_string())?;
            loop {
                if stop.on() {
                    return Ok(false);
                }
                match h.heard().into_iter().find(|t| !matches!(t, Told::At { .. })) {
                    Some(Told::Found(t)) => break read(&unhex(&t).ok_or("This is not a torrent")?)?,
                    Some(Told::Failed(e)) => return Err(e),
                    _ => sleep(stop, Duration::from_millis(200)),
                }
            }
        }
    };
    let at = d.have();
    let fresh = d.size.is_none() || !std::path::Path::new(&d.draft()).exists();
    known(d, &t);
    keep(d, &t);
    let root = d.draft();
    std::fs::create_dir_all(&d.folder).map_err(|e| e.to_string())?;
    if fresh && !room(&d.folder, t.size) {
        return Err(crate::fetch::NO_ROOM.into());
    }
    d.parts[0].at = if fresh { 0 } else { at.min(t.size) };
    said(d, true);
    let files: Vec<Option<String>> = t.files.iter().map(|f| f.0.as_ref().map(|p| if p.is_empty() { root.clone() } else { format!("{root}\\{p}") })).collect();
    h.tell(&Order::Fetch { torrent: hex(&t.bytes), files, sizes: t.files.iter().map(|f| f.1).collect(), share, peers: vec![] }).map_err(|e| e.to_string())?;
    let mut since = Instant::now();
    loop {
        sleep(stop, Duration::from_millis(500));
        if stop.on() {
            return Ok(false);
        }
        let heard = h.heard();
        if heard.is_empty() {
            continue;
        }
        for t in heard {
            match t {
                Told::At { have, others, checks } => {
                    (d.others, d.checks) = (others, checks);
                    // While it looks at what is here, that is no less than it was.
                    if !checks {
                        d.parts[0].at = have.min(t_size(d));
                    }
                }
                Told::Done => {
                    d.parts[0].at = t_size(d);
                    return Ok(true);
                }
                Told::Failed(e) => return Err(e),
                Told::Found(_) => {}
            }
        }
        let keep = since.elapsed() > KEEP;
        if keep {
            since = Instant::now();
        }
        said(d, keep);
    }
}
fn t_size(d: &Download) -> u64 {
    d.size.unwrap_or_default()
}

/// Takes from this process what it has no need for: it can start no other, run nothing it has made up itself, and load nothing from
/// elsewhere. It does not come back.
pub fn confine() -> bool {
    let set = |which: PROCESS_MITIGATION_POLICY, flags: u32| unsafe { SetProcessMitigationPolicy(which, &flags as *const u32 as _, size_of::<u32>()) }.is_ok();
    // Each is a number of switches: see the structures of the same names.
    let all = [
        set(ProcessChildProcessPolicy, 1),
        set(ProcessDynamicCodePolicy, 1),
        set(ProcessExtensionPointDisablePolicy, 1),
        set(ProcessImageLoadPolicy, 0b111),
        set(ProcessStrictHandleCheckPolicy, 0b11),
    ];
    all.iter().all(|ok| *ok)
}
