//! The batteries of devices that have a receiver of their own. The drivers of BatteryHub ask for them, in a second process: one of them
//! may wait or fail without the bar noticing. See `smooth_core::batteryhub` for what they say.
use smooth_core::batteryhub::{ids, read, with, Extra, Found};
use smooth_drivers::Drivers;
use smooth_drivers_more::More;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{h, HSTRING};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX};
use windows::Win32::System::Threading::{OpenMutexW, CREATE_NO_WINDOW, SYNCHRONIZATION_SYNCHRONIZE};

/// What the program is started with to become the second process.
pub const ARG: &str = "--batteries";
const DURING_AUDIO: &str = "during-audio";

const EVERY: Duration = Duration::from_secs(60);
/// To ask a device counts as using the computer, and the screen would never go dark. So nobody is asked while nobody is there.
/// Shorter than the time between two looks, or each look would be the reason for the next.
const AWAY: Duration = Duration::from_secs(15);
const LOOK_FOR_SOMEBODY: Duration = Duration::from_secs(5);

/// BatteryHub writes after every look at the devices, which are an hour apart at most. An older file was left behind by a crash.
const OLD: Duration = Duration::from_secs(65 * 60);

/// Whether BatteryHub itself runs. Two that ask the same device get in each other's way.
fn batteryhub_runs() -> bool {
    const ITS_MUTEX: &HSTRING = h!("Local\\WirelessBatteryTray");
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, ITS_MUTEX).map(|m| CloseHandle(m)).is_ok() }
}
/// Where BatteryHub writes down what it knows. The folder has the name the program had before.
fn file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"WirelessBattery\status.json"))
}
/// On one line, as a line is what goes to the other process. Texts have no line breaks in JSON.
fn written(path: &Path) -> Option<String> {
    let age = std::fs::metadata(path).ok()?.modified().ok()?.elapsed().unwrap_or_default();
    (age < OLD).then(|| std::fs::read_to_string(path).ok())?.map(|s| s.replace(['\r', '\n'], " "))
}

/// The devices that the drivers of BatteryHub do not know, asked with those of Battery Hub.
#[derive(Default)]
struct Second {
    more: More,
    found: Vec<Extra>,
    asked: Option<Instant>,
}
impl Second {
    /// Ask them, if it is time for that. `text` is what the first drivers have just said.
    fn look(&mut self, text: &str) {
        if self.asked.is_some_and(|t| t.elapsed() < EVERY) {
            return;
        }
        let reported = ids(text);
        let all = self.more.look(|v, p| smooth_drivers::knows(v, p) || reported.contains(&(v, p)));
        self.found = all.into_iter().map(|d| Extra { name: d.name, kind: d.kind, percent: d.percent, charging: d.charging, bluetooth: d.bluetooth }).collect();
        self.asked = Some(Instant::now());
    }
}
fn say(text: String, last: &mut String) -> std::io::Result<()> {
    if text.is_empty() || text == *last {
        return Ok(());
    }
    let mut out = std::io::stdout();
    writeln!(out, "{text}")?;
    *last = text;
    out.flush()
}

/// The second process: a line whenever something is new, until the first one closes the pipe or ends. A look that has begun is
/// finished before, because a G435 stays silent if nobody does that.
pub fn serve(args: &[String]) {
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    let Some(mut drivers) = Drivers::start() else { return };
    let during_audio = args.iter().any(|a| a == DURING_AUDIO);
    let (open, closed) = channel::<()>();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut vec![]);
        drop(open);
    });
    let (mut last, mut first, mut second) = (String::new(), true, Second::default());
    loop {
        let (text, wait) = if batteryhub_runs() {
            (file().and_then(|f| written(&f)), EVERY)
        } else if !first && drivers.idle() > AWAY {
            (None, LOOK_FOR_SOMEBODY)
        } else {
            let (text, next) = drivers.look(during_audio);
            // The second ones may take a while, and nobody has to wait for them.
            if say(with(&text, &second.found), &mut last).is_err() {
                break;
            }
            second.look(&text);
            (Some(with(&text, &second.found)), next)
        };
        first = false;
        if say(text.unwrap_or_default(), &mut last).is_err() {
            break;
        }
        if closed.recv_timeout(wait) != Err(RecvTimeoutError::Timeout) {
            break;
        }
    }
}

#[derive(Default)]
struct Pipe {
    /// Closing it is how the other process is told to end.
    open: Option<ChildStdin>,
    ended: bool,
}
/// The second process runs for as long as this is kept.
pub struct Helper(Arc<Mutex<Pipe>>);
impl Drop for Helper {
    fn drop(&mut self) {
        let mut p = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *p = Pipe { open: None, ended: true };
    }
}
/// Start the second process, and say what it finds.
pub fn start(during_audio: bool, found: impl FnMut(Vec<Found>) + Send + 'static) -> Helper {
    let program = move || {
        let mut c = Command::new(std::env::current_exe().unwrap_or_default());
        c.arg(ARG).args(during_audio.then_some(DURING_AUDIO));
        c
    };
    keep_running(program, Duration::from_secs(30), found)
}
/// One that ends by itself has crashed. It gets a few more chances, later and later.
fn keep_running(program: impl Fn() -> Command + Send + 'static, pause: Duration, mut found: impl FnMut(Vec<Found>) + Send + 'static) -> Helper {
    const CHANCES: u32 = 5;
    let pipe = Arc::new(Mutex::new(Pipe::default()));
    let kept = Helper(pipe.clone());
    crate::util::thread("batteries", move || {
        for n in 1..=CHANCES {
            let child = {
                let mut p = pipe.lock().unwrap_or_else(|e| e.into_inner());
                if p.ended {
                    return;
                }
                let mut child = program().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn();
                p.open = child.as_mut().ok().and_then(|c| c.stdin.take());
                child
            };
            if let Ok(mut child) = child {
                for line in child.stdout.take().into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok) {
                    found(read(&line));
                }
                let _ = child.wait();
            }
            if pipe.lock().unwrap_or_else(|e| e.into_inner()).ended {
                return;
            }
            std::thread::sleep(pause * n);
        }
        found(vec![]);
    });
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUSE: &str = r#"{"devices": [{"name": "Mouse", "kind": "mouse", "via": "2.4 GHz receiver", "percent": 50}]}"#;
    fn temp(name: &str, text: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("smooth-{name}-{}.json", std::process::id()));
        std::fs::write(&path, text).unwrap();
        path
    }
    /// Prints a file, and then does something else.
    fn cmd(path: &Path, then: &'static str) -> impl Fn() -> Command + Send + 'static {
        let path = path.display().to_string();
        move || {
            let mut c = Command::new("cmd");
            c.raw_arg(format!("/d /c type \"{path}\" & echo. & {then}"));
            c
        }
    }
    #[test]
    fn one_that_crashes_gets_a_few_chances() {
        let path = temp("crash", MOUSE);
        let (tx, rx) = channel();
        let _kept = keep_running(cmd(&path, "exit 1"), Duration::from_millis(1), move |f| _ = tx.send(f.len()));
        let all: Vec<_> = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(10)).ok()).collect();
        assert_eq!(all.iter().filter(|n| **n == 1).count(), 5);
        assert_eq!(all.last(), Some(&0), "in the end nothing is left of it");
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn it_ends_when_nobody_wants_it_any_more() {
        let path = temp("end", MOUSE);
        let (tx, rx) = channel();
        // Waits for its input to close.
        let kept = keep_running(cmd(&path, "findstr x"), Duration::from_millis(1), move |f| _ = tx.send(f.len()));
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(1));
        drop(kept);
        // The sender goes with the thread, and that only ends after the process.
        while let Ok(n) = rx.recv_timeout(Duration::from_secs(10)) {
            assert_eq!(n, 0, "not started again");
        }
        assert_eq!(rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn what_a_crash_left_behind_counts_for_nothing() {
        let path = temp("old", "{\n\"devices\": []\r\n}");
        assert_eq!(written(&path).as_deref(), Some("{ \"devices\": []  }"));
        let f = std::fs::File::options().write(true).open(&path).unwrap();
        f.set_modified(std::time::SystemTime::now() - OLD - Duration::from_secs(60)).unwrap();
        drop(f);
        assert_eq!(written(&path), None);
        let _ = std::fs::remove_file(&path);
        assert_eq!(written(&path), None);
    }
}
