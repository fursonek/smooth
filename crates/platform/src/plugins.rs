//! Plugins as processes: what they print comes in line by line, and they end when we do.
use crate::util::thread;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Result, Seek, SeekFrom, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// The longest line, in bytes. Whoever writes more is ended.
const LINE: u64 = 256 << 10;
/// Between two lines, so that a chatty plugin cannot keep the bar busy. The rest waits in its pipe.
const PAUSE: Duration = Duration::from_millis(100);
/// Where its error output goes, next to `plugin.toml`; new with every start.
const ERRORS: &str = "errors.txt";

pub enum Event {
    Line(String),
    Snapshot(std::result::Result<String, String>),
    /// It is gone. The last it wrote to its error output, or why it did not start.
    End(String),
}

/// Dropping it ends the process and everything that one started.
pub struct Plugin {
    to: Option<SyncSender<String>>,
    _job: Arc<OwnedHandle>,
}
impl Plugin {
    pub fn send(&self, line: String) -> bool {
        self.to.as_ref().is_some_and(|tx| tx.try_send(line).is_ok())
    }
}

pub fn start(dir: PathBuf, command: Vec<String>, post: impl Fn(Event) + Send + 'static) -> Result<Plugin> {
    let (to, lines) = sync_channel::<String>(16);
    let job = Arc::new(job()?);
    let theirs = job.clone();
    thread("plugin", move || {
        let mut child = match spawn(&dir, &command, theirs, false) {
            Ok(x) => x,
            Err(e) => return post(Event::End(e.to_string())),
        };
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        // A plugin that never reads must not hold up anybody else.
        thread("plugin input", move || while lines.recv().is_ok_and(|l| input.write_all(l.as_bytes()).is_ok()) {});
        let mut output = BufReader::new(output);
        let mut b = vec![];
        let mut previous = vec![];
        while (&mut output).take(LINE).read_until(b'\n', &mut b).is_ok_and(|n| n > 0 && (n as u64) < LINE) {
            // Avoid waking the shell for identical reports. Don't retain large messages.
            if b != previous {
                if let Ok(line) = std::str::from_utf8(&b) {
                    post(Event::Line(line.to_owned()));
                    previous.clear();
                    if b.len() <= 4096 {
                        previous.extend_from_slice(&b);
                    }
                }
            }
            b.clear();
            std::thread::sleep(PAUSE);
        }
        post(Event::End(last_words(&dir.join(ERRORS)).unwrap_or_default()));
    });
    Ok(Plugin { to: Some(to), _job: job })
}

/// Read one bounded answer and wait for a clean exit. The UI owns the job and can cancel a stuck child.
pub fn snapshot(dir: PathBuf, command: Vec<String>, request: String, post: impl Fn(Event) + Send + 'static) -> Result<Plugin> {
    let job = Arc::new(job()?);
    let theirs = job.clone();
    thread("plugin snapshot", move || {
        let run = || -> Result<String> {
            let mut child = spawn(&dir, &command, theirs, true)?;
            // Close stdin after the request, including when the script reads until EOF.
            child.stdin.take().unwrap().write_all(request.as_bytes())?;
            let mut bytes = Vec::new();
            child.stdout.take().unwrap().take(LINE).read_to_end(&mut bytes)?;
            if bytes.len() as u64 >= LINE {
                return Err(std::io::Error::other("stdout >= 256 KiB"));
            }
            let status = child.wait()?;
            if !status.success() {
                return Err(std::io::Error::other(status.to_string()));
            }
            String::from_utf8(bytes).map_err(std::io::Error::other)
        };
        post(Event::Snapshot(run().map_err(|e| e.to_string())));
    });
    Ok(Plugin { to: None, _job: job })
}

/// Holds the job until the process is in it. If nobody else wants it by then, that ends the process at once.
fn spawn(dir: &Path, command: &[String], job: Arc<OwnedHandle>, once: bool) -> Result<Child> {
    let (name, args) = command.split_first().ok_or(std::io::ErrorKind::InvalidInput)?;
    let own = dir.join(name);
    let mut child = Command::new(if own.is_file() { own } else { name.into() })
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if once { Stdio::null() } else { File::create(dir.join(ERRORS)).map_or(Stdio::null(), Into::into) })
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()?;
    // shortcut: what it starts before this line outlives it, start it suspended once std hands out the thread
    if let Err(e) = unsafe { AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle())) } {
        let _ = child.kill();
        return Err(e.into());
    }
    Ok(child)
}

/// Windows ends all processes in it when the last handle is closed, and closes ours even after a crash.
fn job() -> Result<OwnedHandle> {
    unsafe {
        let job = CreateJobObjectW(None, None)?;
        let owned = OwnedHandle::from_raw_handle(job.0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // A plugin may set free what it opens for the user, an editor with unsaved work for one.
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limits as *const _ as _, size_of_val(&limits) as u32)?;
        Ok(owned)
    }
}

fn last_words(errors: &Path) -> Result<String> {
    let mut f = File::open(errors)?;
    let len = f.metadata()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(4096)))?;
    let mut b = vec![];
    f.take(4096).read_to_end(&mut b)?;
    Ok(String::from_utf8_lossy(&b).lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or_default().chars().take(300).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};
    fn run(name: &str, script: &str) -> (Plugin, Receiver<Event>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("smooth-plugin-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("run.cmd"), format!("@echo off\r\n{script}\r\n")).unwrap();
        let (tx, rx) = channel();
        let p = start(dir.clone(), vec!["run.cmd".into()], move |e| drop(tx.send(e))).unwrap();
        (p, rx, dir)
    }
    fn line(rx: &Receiver<Event>) -> String {
        match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
            Event::Line(l) => l.trim().into(),
            Event::End(e) => format!("end: {e}"),
            Event::Snapshot(_) => panic!("unexpected snapshot from stream"),
        }
    }
    #[test]
    fn snapshot_reads_one_request_and_exits_without_a_log_file() {
        let dir = std::env::temp_dir().join(format!("smooth-plugin-snapshot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("read.cmd"), "@echo off\r\nset /p x=\r\necho %x%\r\n").unwrap();
        let (tx, rx) = channel();
        let p = snapshot(dir.clone(), vec!["read.cmd".into()], "{\"click\":\"7\"}\n".into(), move |e| drop(tx.send(e))).unwrap();
        let Ok(Event::Snapshot(Ok(line))) = rx.recv_timeout(Duration::from_secs(10)) else { panic!("missing snapshot") };
        assert_eq!(line.trim(), "{\"click\":\"7\"}");
        assert!(!dir.join(ERRORS).exists());
        drop(p);
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn failed_snapshot_does_not_publish_partial_output() {
        let (tx, rx) = channel();
        let cmd = ["cmd.exe", "/d", "/c", "set /p x= & echo {} & exit /b 1"].map(String::from).to_vec();
        let _p = snapshot(std::env::temp_dir(), cmd, "{}\n".into(), move |e| drop(tx.send(e))).unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(10)), Ok(Event::Snapshot(Err(_)))));
    }
    #[test]
    fn identical_reports_do_not_wake_the_shell() {
        let (_p, rx, dir) = run("repeated", "echo ready\r\necho ready\r\necho changed");
        assert_eq!((line(&rx), line(&rx)), ("ready".into(), "changed".into()));
        assert!(line(&rx).starts_with("end:"));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn it_talks_listens_and_says_why_it_ended() {
        let (p, rx, dir) = run("talk", "echo ready\r\nset /p x=\r\necho got %x%\r\necho first>&2\r\necho broken>&2");
        assert_eq!(line(&rx), "ready");
        p.send("hello\n".into());
        assert_eq!((line(&rx), line(&rx)), ("got hello".into(), "end: broken".into()));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn nothing_it_started_outlives_it() {
        let (p, rx, dir) = run("tree", "echo ready\r\nping -n 60 127.0.0.1 >&2");
        assert_eq!(line(&rx), "ready");
        // Give `ping` time to be there. It holds the pipe too, so the end comes only when it is gone as well.
        std::thread::sleep(Duration::from_millis(500));
        drop(p);
        assert!(line(&rx).starts_with("end:"));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn a_missing_program_is_told() {
        let (tx, rx) = channel();
        let _p = start(std::env::temp_dir(), vec!["smooth-no-such-program".into()], move |e| drop(tx.send(e))).unwrap();
        assert!(line(&rx).len() > "end: ".len());
    }
}
