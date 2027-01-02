//! What only an administrator may do. Windows asks for it each time, and a second copy of this program does that one thing and ends. It
//! does nothing but what is listed here, and looks at every word it is given once more.
use crate::shells::Shell;
use crate::util::short_path;
use crate::{address, memory, security, shells, updates};
use smooth_core::address::Fixed;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::net::IpAddr;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::FromRawHandle;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, SECURITY_IDENTIFICATION};
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub const ARG: &str = "--as-administrator";
/// Every name of a pipe of ours begins like this. To nothing else the other copy writes.
const PIPE: &str = r"\\.\pipe\smooth-admin-";

#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    /// Install these updates of Windows.
    Updates(Vec<String>),
    /// Who is asked for addresses by the adapter with that number; nobody: whom the network names.
    Dns(u32, Vec<IpAddr>),
    /// Its own address; `None`: the one the network gives it.
    Address(u32, Option<Fixed>),
    /// Switch the firewall on, for every kind of network.
    Firewall,
    /// Put the part in place that clears the memory, or take it away.
    Memory(bool),
    /// Clear it once.
    Clear,
    /// Keep a program of Windows from starting, or no longer.
    Block(Shell, bool),
    /// Take away everything that was put in place here.
    Leave,
}
impl Job {
    fn words(&self) -> Vec<String> {
        let on = |b: &bool| if *b { "on" } else { "off" }.to_string();
        let w = |name: &str, rest: Vec<String>| [vec![name.to_string()], rest].concat();
        match self {
            Job::Updates(ids) => w("updates", ids.clone()),
            Job::Dns(n, all) => w("dns", [n.to_string()].into_iter().chain(all.iter().map(|a| a.to_string())).collect()),
            Job::Address(n, None) => w("address", vec![n.to_string()]),
            Job::Address(n, Some(f)) => w("address", [n.to_string(), f.ip.to_string(), f.prefix.to_string()].into_iter().chain(f.router.map(|r| r.to_string())).collect()),
            Job::Firewall => w("firewall", vec![]),
            Job::Memory(b) => w("memory", vec![on(b)]),
            Job::Clear => w("clear", vec![]),
            Job::Block(s, b) => w("block", vec![s.exe().into(), on(b)]),
            Job::Leave => w("leave", vec![]),
        }
    }
    fn read(words: &[String]) -> Option<Job> {
        let (name, rest) = words.split_first()?;
        let on = |s: Option<&String>| match s?.as_str() {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        };
        // An id of an update is letters, numbers and lines, and the number of its version after a dot.
        let id = |s: &String| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
        let number = || rest.first()?.parse::<u32>().ok().filter(|n| *n > 0);
        Some(match (name.as_str(), rest.len()) {
            ("updates", 1..) if rest.iter().all(id) => Job::Updates(rest.to_vec()),
            ("dns", 1..) => Job::Dns(number()?, rest[1..].iter().map(|a| a.parse().ok()).collect::<Option<_>>()?),
            ("address", 1) => Job::Address(number()?, None),
            ("address", 3 | 4) => Job::Address(number()?, Some(Fixed::read(&rest[1], &rest[2], rest.get(3).map_or("", |s| s)).ok()?)),
            ("firewall", 0) => Job::Firewall,
            ("memory", 1) => Job::Memory(on(rest.first())?),
            ("clear", 0) => Job::Clear,
            ("block", 2) => Job::Block(Shell::ALL.into_iter().find(|s| s.exe() == rest[0])?, on(rest.get(1))?),
            ("leave", 0) => Job::Leave,
            _ => return None,
        })
    }
}

/// Have it done, and wait for that. `said` hears how far it is. Nothing in the error means that somebody has said no.
pub fn ask(job: &Job, said: impl Fn(&str) + Send + Sync) -> std::result::Result<(), String> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = format!("{PIPE}{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (file, args) = (HSTRING::from(exe.as_os_str()), HSTRING::from(format!("{ARG} {name} {}", job.words().join(" "))));
    let wrong = Mutex::new(None::<String>);
    unsafe {
        let pipe = CreateNamedPipeW(&HSTRING::from(&name), PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 0, 4096, 0, None);
        if pipe.is_invalid() {
            return Err(Error::from_thread().message());
        }
        let pipe_at = pipe.0 as isize;
        let code = std::thread::scope(|s| {
            s.spawn(|| {
                let pipe = HANDLE(pipe_at as _);
                let _ = ConnectNamedPipe(pipe, None);
                for l in BufReader::new(File::from_raw_handle(pipe.0)).lines().map_while(std::result::Result::ok) {
                    match l.strip_prefix("error ") {
                        Some(e) => *wrong.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.into()),
                        None if !l.is_empty() => said(&l),
                        None => {}
                    }
                }
            });
            let mut i = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
                lpVerb: w!("runas"),
                lpFile: PCWSTR(file.as_ptr()),
                lpParameters: PCWSTR(args.as_ptr()),
                nShow: SW_HIDE.0,
                ..Default::default()
            };
            let started = ShellExecuteExW(&mut i);
            let mut code = 1;
            if started.is_ok() {
                WaitForSingleObject(i.hProcess, INFINITE);
                let _ = GetExitCodeProcess(i.hProcess, &mut code);
                let _ = CloseHandle(i.hProcess);
            }
            // If it has never come, somebody else has to, or the other thread would wait for ever.
            let _ = std::fs::OpenOptions::new().write(true).open(&name);
            started.map(|_| code)
        });
        match code {
            Ok(0) => Ok(()),
            Ok(_) => Err(wrong.into_inner().unwrap_or_else(|e| e.into_inner()).unwrap_or_else(|| "Windows did not allow it".into())),
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Err(String::new()),
            Err(e) => Err(e.message()),
        }
    }
}

/// The other copy, or the one the task of Windows starts.
pub fn serve(args: &[String]) -> bool {
    let Some((name, words)) = args.split_first() else { return false };
    let mut to = name
        .strip_prefix(PIPE)
        .filter(|n| n.chars().all(|c| c.is_ascii_digit() || c == '-'))
        .and_then(|_| std::fs::OpenOptions::new().write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(name).ok());
    let mut say = |t: &str| {
        if let Some(f) = &mut to {
            let _ = f.write_all(format!("{}\n", t.replace(['\r', '\n'], " ")).as_bytes());
        }
    };
    let done = match Job::read(words) {
        None => Err("This is not understood".into()),
        Some(Job::Updates(ids)) => updates::install(&ids, &mut say),
        Some(Job::Dns(n, all)) => address::set_dns(n, &all),
        Some(Job::Address(n, f)) => address::set(n, f),
        Some(Job::Firewall) => security::firewall_on(),
        Some(Job::Memory(true)) => memory::put(),
        Some(Job::Memory(false)) => memory::take_away(),
        Some(Job::Clear) => memory::purge(),
        Some(Job::Block(s, on)) => shells::block(s, on),
        Some(Job::Leave) => {
            let all: Vec<_> = Shell::ALL.into_iter().filter(|s| shells::state(*s) == shells::State::Blocked).map(|s| shells::block(s, false)).collect();
            memory::take_away().and(all.into_iter().collect())
        }
    };
    if let Err(e) = &done {
        say(&format!("error {e}"));
    }
    done.is_ok()
}

/// Whether anything was put in place that only an administrator can take away.
pub fn anything_left() -> bool {
    memory::ready() || Shell::ALL.into_iter().any(|s| shells::state(s) == shells::State::Blocked)
}

/// Run a program of Windows without a window, and take what it says as the reason if it fails.
pub(crate) fn run(exe: &str, args: &[&str]) -> std::result::Result<(), String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new(crate::util::system(exe)).args(args).stdin(std::process::Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Err(if text.is_empty() { format!("{} could not do it", short_path(std::path::Path::new(exe))) } else { text })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_other_copy_understands_every_job_and_nothing_else() {
        let fixed = Fixed::read("192.168.2.23", "24", "192.168.2.1").unwrap();
        let jobs = [
            Job::Updates(vec!["0a1b-22.200".into(), "ffff-1.1".into()]),
            Job::Dns(8, vec![]),
            Job::Dns(8, smooth_core::address::servers("1.1.1.1 2606:4700:4700::1111").unwrap()),
            Job::Address(8, None),
            Job::Address(8, Some(fixed)),
            Job::Address(8, Some(Fixed { router: None, ..fixed })),
            Job::Firewall,
            Job::Memory(true),
            Job::Memory(false),
            Job::Clear,
            Job::Leave,
        ];
        let blocks = Shell::ALL.into_iter().flat_map(|s| [Job::Block(s, true), Job::Block(s, false)]);
        for j in jobs.into_iter().chain(blocks) {
            let w = j.words();
            // They go over a command line.
            assert!(w.iter().all(|w| !w.contains([' ', '"', '\''])), "{w:?}");
            assert_eq!(Job::read(&w), Some(j));
        }
        for no in [
            "",
            "updates",
            "updates a;b",
            "dns",
            "dns x",
            "dns 0",
            "dns 8 name",
            "address 8 1.2.3.4",
            "address 8 1.2.3.0 24",
            "block notepad.exe on",
            "block StartMenuExperienceHost.exe maybe",
            "clear now",
            "format c:",
        ] {
            let w: Vec<String> = no.split_whitespace().map(String::from).collect();
            assert_eq!(Job::read(&w), None, "{no}");
        }
    }
    #[test]
    fn it_writes_to_no_file() {
        let f = std::env::temp_dir().join(format!("smooth-admin-{}.txt", std::process::id()));
        std::fs::write(&f, "mine").unwrap();
        for name in [f.to_string_lossy().into_owned(), format!(r"{PIPE}..\{}", f.display())] {
            assert!(!serve(&[name, "nonsense".into()]));
        }
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "mine");
        let _ = std::fs::remove_file(f);
    }
}
