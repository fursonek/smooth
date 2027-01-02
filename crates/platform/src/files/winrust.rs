//! Asks the search service of WinRust, which keeps the names of all files of a disk in memory. There is a named pipe for each
//! disk: a question goes in, paths come out, and the service hangs up.
//! After the client in WinRust (https://github.com/HuhDept/WinRust, MIT or Apache-2.0) and the one for Smooth in
//! https://github.com/baki203/smooth-winrust (GPL-3.0).
use super::{home, of_use, words, Hit};
use smooth_core::winrust::{left_out, paths, question, within};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::Path;
use std::time::Duration;
use windows::Win32::Foundation::{LocalFree, ERROR_PIPE_BUSY, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
use windows::Win32::Security::{IsWellKnownSid, WinBuiltinAdministratorsSid, WinLocalSystemSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID};
use windows::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;

/// What programs keep for themselves, in the words of the service, and what compilers leave behind by the thousand.
const PRIVATE: [&str; 8] = [r"\target\debug", r"\target\release", r"\AppData", r"\Start Menu", r"\node_modules", r"\.git", r"\__pycache__", r"\$Recycle.Bin"];
/// A hundred paths are far less.
const LONGEST: u64 = 1024 * 1024;

/// Files and folders of the user. `None`: there is no service for that disk, so somebody else has to be asked.
pub fn search(query: &str, max: usize) -> Option<Vec<Hit>> {
    let home = home()?;
    let disk = home.chars().next()?;
    // The service knows no "only in there".
    let system = ["Windows", "ProgramData", "Program Files", "Program Files (x86)"].map(|d| format!(r"{disk}:\{d}"));
    ask(disk, query, &system, |p| within(p, &home), max)
}
/// What is not the user's on one disk.
pub fn elsewhere(disk: char, query: &str, max: usize) -> Option<Vec<Hit>> {
    let home = home()?;
    let without = [home.clone(), format!(r"{disk}:\Windows"), format!(r"{disk}:\ProgramData")];
    ask(disk, query, &without, |p| !within(p, &home), max)
}

fn ask(disk: char, query: &str, without: &[String], wanted: impl Fn(&str) -> bool, max: usize) -> Option<Vec<Hit>> {
    let words = words(query).collect::<Vec<_>>().join(" ");
    let mut pipe = open(disk)?;
    if words.is_empty() {
        return Some(vec![]);
    }
    let theirs = std::env::var_os("APPDATA").and_then(|d| std::fs::read_to_string(Path::new(&d).join(r"WinRust\search-exclude.txt")).ok());
    let theirs = left_out(&theirs.unwrap_or_default());
    let without = without.iter().map(String::as_str).chain(PRIVATE).chain(theirs.iter().map(String::as_str));
    pipe.write_all(question(&words, without).as_bytes()).ok()?;
    let mut answer = vec![];
    // That it hangs up at the end counts as an error here.
    let _ = pipe.take(LONGEST).read_to_end(&mut answer);
    let answer = String::from_utf8_lossy(&answer);
    let found = paths(&answer).filter(|p| of_use(p) && wanted(p)).take(max);
    Some(found.map(|p| Hit { name: p.rsplit('\\').next().unwrap_or(p).into(), path: p.into(), folder: Path::new(p).is_dir() }).collect())
}

fn open(disk: char) -> Option<File> {
    let name = format!(r"\\.\pipe\rs-search-{disk}");
    for _ in 0..25 {
        // Whoever holds the pipe may know who asks, and do nothing in their name.
        match OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(&name) {
            Ok(pipe) => return Some(pipe).filter(trusted),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => return None,
        }
    }
    None
}
/// Any program can make a pipe of that name, but only one of the system or an administrator belongs to them.
fn trusted(pipe: &File) -> bool {
    unsafe {
        let (mut owner, mut all) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
        if GetSecurityInfo(HANDLE(pipe.as_raw_handle()), SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut owner), None, None, None, Some(&mut all)).is_err() {
            return false;
        }
        let ok = [WinLocalSystemSid, WinBuiltinAdministratorsSid].into_iter().any(|s| IsWellKnownSid(owner, s).as_bool());
        let _ = LocalFree(Some(HLOCAL(all.0)));
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn without_a_service_somebody_else_is_asked() {
        // No disk has this letter.
        assert_eq!(elsewhere('?', "smooth", 8), None);
    }
    /// Needs WinRust's search: `cargo test -p smooth-platform live_winrust -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_winrust_finds_files() {
        let home = home().unwrap();
        let t = std::time::Instant::now();
        let mine = search("smooth", 8).expect("no service");
        println!("{:?} {mine:#?}", t.elapsed());
        assert!(!mine.is_empty() && mine.iter().all(|h| within(&h.path, &home) && of_use(&h.path)));
        for disk in crate::stats::fixed() {
            let t = std::time::Instant::now();
            let more = elsewhere(disk, "steam", 8);
            println!("{disk}: {:?} {:#?}", t.elapsed(), more);
            assert!(more.unwrap_or_default().iter().all(|h| !within(&h.path, &home)));
        }
        assert_eq!(search("\"*", 8), Some(vec![]));
    }
}
