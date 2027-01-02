//! How another copy of this program hands something to the one that runs: a download from the browser, or a torrent that was opened. One
//! line goes there, and one comes back.
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{FlushFileBuffers, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION};
use windows::Win32::System::Pipes::*;

/// Cookies can be long, but not as long as this.
const LONGEST: u64 = 1 << 20;

/// Two copies with data of their own do not hear each other.
fn name() -> String {
    let at = crate::util::data_dir().to_string_lossy().to_lowercase();
    format!(r"\\.\pipe\smooth-hand-{}", &crate::util::sha256(at.as_bytes())[..16])
}
/// `take` gets every line, each on a thread of its own, and says what to answer. Nothing is done until one comes.
pub fn listen(take: impl Fn(&str) -> String + Clone + Send + 'static) {
    listen_at(name(), take);
}
fn listen_at(name: String, take: impl Fn(&str) -> String + Clone + Send + 'static) {
    crate::util::thread("hand", move || {
        // Whoever else has the name already gets nothing from us, and we do not pass for them.
        let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
        loop {
            let pipe =
                unsafe { CreateNamedPipeW(&HSTRING::from(&name), PIPE_ACCESS_DUPLEX | first, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 4096, 4096, 0, None) };
            if pipe.is_invalid() {
                return;
            }
            first = Default::default();
            // An error says that somebody was there already, or has left again. Reading finds out.
            let _ = unsafe { ConnectNamedPipe(pipe, None) };
            let f = unsafe { File::from_raw_handle(pipe.0) };
            let take = take.clone();
            crate::util::thread("handed", move || {
                let mut line = String::new();
                if BufReader::new((&f).take(LONGEST)).read_line(&mut line).is_ok() && line.ends_with('\n') {
                    let _ = (&f).write_all((take(line.trim_end()) + "\n").as_bytes());
                    let _ = unsafe { FlushFileBuffers(HANDLE(f.as_raw_handle())) };
                }
            });
        }
    });
}
/// Hands it over, and brings the answer. `None` if no copy runs, or something else has taken its place.
pub fn ask(line: &str) -> Option<String> {
    ask_at(&name(), line)
}
fn ask_at(name: &str, line: &str) -> Option<String> {
    let until = Instant::now() + Duration::from_secs(2);
    let f = loop {
        match File::options().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(name) {
            Ok(f) => break f,
            // Somebody else is being served at the moment.
            Err(e) if e.raw_os_error() == Some(231) && Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return None,
        }
    };
    let mut pid = 0;
    unsafe { GetNamedPipeServerProcessId(HANDLE(f.as_raw_handle()), &mut pid) }.ok()?;
    // What a browser knows of a website is nothing for anybody else.
    let (there, here) = (crate::util::process_path(pid)?, std::env::current_exe().ok()?);
    if !there.eq_ignore_ascii_case(&here.to_string_lossy()) {
        return None;
    }
    (&f).write_all((line.replace(['\r', '\n'], " ") + "\n").as_bytes()).ok()?;
    let mut back = String::new();
    BufReader::new((&f).take(LONGEST)).read_line(&mut back).ok()?;
    Some(back.trim_end().into()).filter(|b: &String| !b.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_line_goes_there_and_one_comes_back() {
        let name = format!(r"\\.\pipe\smooth-test-{}", std::process::id());
        assert_eq!(ask_at(&name, "x"), None, "nobody is there");
        listen_at(name.clone(), |l| l.to_uppercase());
        let until = Instant::now() + Duration::from_secs(5);
        while ask_at(&name, "a").is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        let all: Vec<_> = (0..8)
            .map(|i| {
                let n = name.clone();
                std::thread::spawn(move || ask_at(&n, &format!("line {i}\nmore")))
            })
            .collect();
        for (i, t) in all.into_iter().enumerate() {
            assert_eq!(t.join().unwrap(), Some(format!("LINE {i} MORE")));
        }
    }
}
