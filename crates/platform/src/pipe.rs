//! Lines of text between programs of one user, over a named pipe. A pipe cannot be reached from the
//! network or by a web page, and Windows checks who is at the other end.
use std::fs::File;
use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Result, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT};
use windows::Win32::Security::{
    EqualSid, GetTokenInformation, IsWellKnownSid, TokenUser, WinBuiltinAdministratorsSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION};
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::IO::CancelIoEx;

/// So many programs may be connected at once.
const MOST: u32 = 16;
/// Who says nothing for so long, or does not listen, makes room for others.
const PATIENCE: Duration = Duration::from_secs(30);

/// A line, without its end. `None` when the other side is gone.
pub fn line(from: &mut impl BufRead, longest: usize) -> Result<Option<String>> {
    let mut b = vec![];
    from.take(longest as u64 + 1).read_until(b'\n', &mut b)?;
    if b.is_empty() {
        return Ok(None);
    }
    if b.len() > longest {
        return Err(Error::new(ErrorKind::InvalidData, "the line is too long"));
    }
    Ok(Some(String::from_utf8_lossy(&b).trim_end().to_string()))
}
fn say(to: &mut impl Write, text: &str) -> Result<()> {
    // In one piece, or the other side may see half a line.
    to.write_all(format!("{text}\n").as_bytes())
}

/// Listens until it is dropped.
pub struct Server {
    name: String,
    off: Arc<AtomicBool>,
}
impl Server {
    /// `answer` is called on a thread of its own for each program that connects.
    pub fn start(name: &str, longest: usize, answer: impl Fn(&str) -> String + Send + Sync + 'static) -> Server {
        Server::patient(name, longest, PATIENCE, answer)
    }
    fn patient(name: &str, longest: usize, patience: Duration, answer: impl Fn(&str) -> String + Send + Sync + 'static) -> Server {
        let off = Arc::new(AtomicBool::new(false));
        // The pipes of those who are connected. Each leaves before it is closed.
        let guests = Arc::new(Mutex::new(Vec::<isize>::new()));
        let (path, stop, answer) = (name.to_string(), off.clone(), Arc::new(answer));
        crate::util::thread("pipe", move || {
            let mut first = true;
            while !stop.load(SeqCst) {
                let Some(pipe) = instance(&path, first) else {
                    // All are taken, or the server before this one has not quite gone.
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                };
                first = false;
                if stop.load(SeqCst) {
                    break;
                }
                let (stop, answer, guests) = (stop.clone(), answer.clone(), guests.clone());
                let h = pipe.as_raw_handle() as isize;
                guests.lock().unwrap().push(h);
                crate::util::thread("pipe client", move || {
                    let (alive, sign) = channel::<()>();
                    // Both directions share the one handle, so there is a single one to cancel.
                    let watch = std::thread::spawn(move || loop {
                        match sign.recv_timeout(patience) {
                            Ok(()) => {}
                            // Again and again, as it may be just about to read.
                            Err(RecvTimeoutError::Timeout) => drop(unsafe { CancelIoEx(HANDLE(h as _), None) }),
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    });
                    let mut from = BufReader::new(&pipe);
                    while !stop.load(SeqCst) {
                        let Ok(Some(l)) = line(&mut from, longest) else { break };
                        let text = answer(&l);
                        let _ = alive.send(());
                        if stop.load(SeqCst) || say(&mut &pipe, &text).is_err() {
                            break;
                        }
                        let _ = alive.send(());
                    }
                    // It must not cancel anything on a handle that is closed.
                    drop(alive);
                    let _ = watch.join();
                    guests.lock().unwrap().retain(|g| *g != h);
                });
            }
            // Those who are connected and say nothing would stay for ever, and the name with them. More than once,
            // as one may be just about to read again.
            loop {
                let left = guests.lock().unwrap();
                if left.is_empty() {
                    break;
                }
                for h in left.iter() {
                    let _ = unsafe { CancelIoEx(HANDLE(*h as _), None) };
                }
                drop(left);
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        Server { name: name.into(), off }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.off.store(true, SeqCst);
        // It waits for somebody to connect. While all are taken that can take a moment, which the interface does not have.
        let name = std::mem::take(&mut self.name);
        crate::util::thread("pipe end", move || drop(open(&name)));
    }
}

/// Waits until somebody connects.
fn instance(name: &str, first: bool) -> Option<File> {
    unsafe {
        // Whoever the pipe belongs to, and nobody else.
        let mut who = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:P(A;;GA;;;OW)"), SDDL_REVISION_1, &mut who, None).ok()?;
        let safe = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: who.0, bInheritHandle: false.into() };
        // The first one must be the first, or somebody else has taken the name.
        let mode = if first { PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE } else { PIPE_ACCESS_DUPLEX };
        let h = CreateNamedPipeW(&HSTRING::from(name), mode, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, MOST, 65_536, 65_536, 0, Some(&safe));
        let _ = LocalFree(Some(HLOCAL(who.0)));
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let pipe = File::from_raw_handle(h.0);
        match ConnectNamedPipe(h, None) {
            Ok(()) => Some(pipe),
            // It was quicker than we were.
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => Some(pipe),
            Err(_) => None,
        }
    }
}

/// Does the pipe belong to this user? Another one could have taken the name while Smooth was not running, to hear what is
/// asked and answer in its place. An owner cannot be made up.
fn ours(pipe: &File) -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        // Eight bytes each, for the pointer at the beginning.
        let mut me = [0u64; 32];
        let known = GetTokenInformation(token, TokenUser, Some(me.as_mut_ptr() as _), size_of_val(&me) as u32, &mut 0).is_ok();
        let _ = CloseHandle(token);
        let (mut owner, mut all) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
        if !known || GetSecurityInfo(HANDLE(pipe.as_raw_handle()), SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut owner), None, None, None, Some(&mut all)).is_err() {
            return false;
        }
        // What an administrator starts belongs to all of them.
        let yes = EqualSid(owner, (*(me.as_ptr() as *const TOKEN_USER)).User.Sid).is_ok() || IsWellKnownSid(owner, WinBuiltinAdministratorsSid).as_bool();
        let _ = LocalFree(Some(HLOCAL(all.0)));
        yes
    }
}
fn connect(name: &str) -> Result<File> {
    let pipe = open(name)?;
    if ours(&pipe) {
        Ok(pipe)
    } else {
        Err(Error::new(ErrorKind::PermissionDenied, "the pipe belongs to somebody else"))
    }
}
fn open(name: &str) -> Result<File> {
    let since = Instant::now();
    loop {
        match File::options().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(name) {
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) && since.elapsed() < Duration::from_secs(2) => std::thread::sleep(Duration::from_millis(20)),
            r => return r,
        }
    }
}
/// Send a line to the server and wait for its answer, but not for longer than that.
pub fn ask(name: &str, text: &str, time: Duration) -> Result<String> {
    let (name, text) = (name.to_string(), text.to_string());
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("pipe question", move || {
        let talk = || {
            let mut to = connect(&name)?;
            say(&mut to, &text)?;
            line(&mut BufReader::new(to), 64 * 1024 * 1024)?.ok_or_else(|| Error::from(ErrorKind::UnexpectedEof))
        };
        let _ = tx.send(talk());
    });
    rx.recv_timeout(time).unwrap_or_else(|_| Err(ErrorKind::TimedOut.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ask(name: &str, text: &str) -> Result<String> {
        super::ask(name, text, Duration::from_secs(5))
    }
    fn wait_for(name: &str) {
        let since = Instant::now();
        while ask(name, "a").is_err() && since.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    fn off_and_on_again_with_a_silent_guest() {
        let name = format!(r"\\.\pipe\smooth-silent-{}", std::process::id());
        let s = Server::start(&name, 1000, |l| l.into());
        wait_for(&name);
        let mut silent = connect(&name).unwrap();
        let mut half = connect(&name).unwrap();
        half.write_all(b"no end").unwrap();
        drop(s);
        // Both are shown out.
        assert!(!matches!(silent.read(&mut [0; 8]), Ok(1..)) && !matches!(half.read(&mut [0; 8]), Ok(1..)));
        let _s = Server::start(&name, 1000, |l| format!("new {l}"));
        wait_for(&name);
        assert_eq!(ask(&name, "b").unwrap(), "new b");
    }
    #[test]
    fn who_says_nothing_makes_room() {
        let name = format!(r"\\.\pipe\smooth-full-{}", std::process::id());
        let s = Server::patient(&name, 1000, Duration::from_millis(300), |l| l.into());
        wait_for(&name);
        let mut silent = vec![];
        while silent.len() < MOST as usize {
            silent.extend(connect(&name));
        }
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(ask(&name, "b").unwrap(), "b");
        // Switching it off does not keep the caller, however many there are.
        let since = Instant::now();
        drop(s);
        assert!(since.elapsed() < Duration::from_millis(200));
    }
    #[test]
    fn nobody_waits_for_ever() {
        let name = format!(r"\\.\pipe\smooth-slow-{}", std::process::id());
        let _s = Server::start(&name, 1000, |l| {
            if l == "slow" {
                std::thread::sleep(Duration::from_secs(2));
            }
            l.into()
        });
        wait_for(&name);
        assert_eq!(super::ask(&name, "slow", Duration::from_millis(100)).unwrap_err().kind(), ErrorKind::TimedOut);
    }
    #[test]
    fn there_and_back() {
        let name = format!(r"\\.\pipe\smooth-test-{}", std::process::id());
        assert!(ask(&name, "nobody").is_err());
        let s = Server::start(&name, 1000, |l| format!("<{l}>"));
        wait_for(&name);
        let many: Vec<_> = (0..8)
            .map(|n| {
                let name = name.clone();
                std::thread::spawn(move || ask(&name, &format!("żółć {n}")).unwrap())
            })
            .collect();
        for (n, t) in many.into_iter().enumerate() {
            assert_eq!(t.join().unwrap(), format!("<żółć {n}>"));
        }
        // Too long: cut off, and the next one is served all the same.
        assert!(ask(&name, &"x".repeat(5000)).is_err());
        assert_eq!(ask(&name, "b").unwrap(), "<b>");
        drop(s);
        std::thread::sleep(Duration::from_millis(100));
        assert!(ask(&name, "c").is_err());
    }
}
