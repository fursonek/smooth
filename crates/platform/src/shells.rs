//! Programs Windows starts for its own desktop, which nobody needs who uses something else for that. Windows has a list of what to start
//! in place of a program, for those who look for mistakes in it. Ours is a small program of Windows that ends at once.
use crate::util::{process_path, reg_delete, reg_set_text, reg_text, system, text};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::Threading::*;

const LIST: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";
const DEBUGGER: &str = "Debugger";
/// Tells ours from those of others.
const MARK: &str = "blocked-by-smooth";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    Start,
    Search,
    Widgets,
    Phone,
}
impl Shell {
    pub const ALL: [Shell; 4] = [Shell::Start, Shell::Search, Shell::Widgets, Shell::Phone];
    pub fn exe(self) -> &'static str {
        match self {
            Shell::Start => "StartMenuExperienceHost.exe",
            Shell::Search => "SearchHost.exe",
            Shell::Widgets => "Widgets.exe",
            Shell::Phone => "CrossDeviceResume.exe",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Free,
    Blocked,
    /// Another program does that, WinRust for example. That is not ours to change.
    ByOther,
}

fn key(s: Shell) -> String {
    format!(r"{LIST}\{}", s.exe())
}
fn of(entry: Option<&str>) -> State {
    match entry {
        Some(e) if e.contains(MARK) => State::Blocked,
        Some(e) if !e.trim().is_empty() => State::ByOther,
        _ => State::Free,
    }
}
pub fn state(s: Shell) -> State {
    of(reg_text(HKEY_LOCAL_MACHINE, &key(s), DEBUGGER).as_deref())
}
/// Needs an administrator.
pub fn block(s: Shell, on: bool) -> Result<(), String> {
    match (state(s), on) {
        (State::ByOther, _) => return Err("Another program has changed this already".into()),
        (State::Blocked, true) | (State::Free, false) => {}
        (State::Blocked, false) => reg_delete(HKEY_LOCAL_MACHINE, &key(s), DEBUGGER),
        (State::Free, true) => reg_set_text(HKEY_LOCAL_MACHINE, &key(s), DEBUGGER, &format!("{} {MARK}", system("systray.exe"))).map_err(|e| e.message())?,
    }
    if (state(s) == State::Blocked) != on {
        return Err("Windows did not allow it".into());
    }
    if on {
        end(s.exe());
    }
    Ok(())
}
/// End those of Windows with that name.
fn end(exe: &str) {
    let windows = std::path::Path::new(&crate::util::explorer()).parent().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    for (pid, _) in running(exe) {
        if !process_path(pid).is_some_and(|p| p.to_lowercase().starts_with(&windows)) {
            continue;
        }
        unsafe {
            if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(p, 0);
                let _ = CloseHandle(p);
            }
        }
    }
}
fn running(exe: &str) -> Vec<(u32, String)> {
    let mut all = vec![];
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            let name = text(&e.szExeFile);
            if name.eq_ignore_ascii_case(exe) {
                all.push((e.th32ProcessID, name));
            }
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leaves_the_entries_of_others_alone() {
        assert_eq!([None, Some(""), Some("cmd.exe /c exit"), Some(r"C:\Windows\System32\systray.exe blocked-by-smooth")].map(of), [State::Free, State::Free, State::ByOther, State::Blocked]);
    }
    /// What is started in its place has to end by itself, or there would be one more each time.
    #[test]
    fn what_takes_its_place_ends_at_once() {
        let mut c = std::process::Command::new(system("systray.exe")).args([MARK, r"C:\Windows\x.exe"]).spawn().unwrap();
        let since = std::time::Instant::now();
        while c.try_wait().unwrap().is_none() {
            if since.elapsed().as_secs() > 5 {
                let _ = (c.kill(), c.wait());
                panic!("it stays");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    /// `cargo test -p smooth-platform real_shells -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn reads_the_real_shells() {
        for s in Shell::ALL {
            println!("{s:?} {:?} {:?}", state(s), running(s.exe()));
        }
    }
}
