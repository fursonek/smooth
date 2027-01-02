//! Programs nobody looks at do their work on the thrifty part of the processor, and are the first to give memory back. That is
//! what Windows calls efficiency mode. It is taken back as soon as one of their windows is there again.
use crate::util::{file_stem, process_path, text};
use crate::wins::Win;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;

/// Those that were made quiet here, and no others.
static QUIET: Mutex<Vec<u32>> = Mutex::new(vec![]);

/// The programs all of whose windows are minimised. What belongs to the system or plays something is not among them.
pub fn unseen(wins: &[Win], playing: &[String]) -> Vec<u32> {
    let seen: HashSet<u32> = wins.iter().filter(|w| !w.minimized).map(|w| w.pid).collect();
    let mut all: Vec<u32> = wins
        .iter()
        .filter(|w| !seen.contains(&w.pid) && w.pid != 0 && !w.exe.is_empty())
        .filter(|w| !file_stem(&w.exe).eq_ignore_ascii_case("explorer") && !playing.iter().any(|p| p.eq_ignore_ascii_case(&w.exe)))
        .map(|w| w.pid)
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Each of them together with the further processes of the same program that it has started, as browsers do.
fn family(of: &[u32]) -> Vec<u32> {
    if of.is_empty() {
        return vec![];
    }
    let mut all: HashMap<u32, (u32, String)> = HashMap::new();
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return of.to_vec() };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            all.insert(e.th32ProcessID, (e.th32ParentProcessID, text(&e.szExeFile).to_lowercase()));
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    relatives(of, &all)
}
fn relatives(of: &[u32], all: &HashMap<u32, (u32, String)>) -> Vec<u32> {
    let same = |p: &(&u32, &(u32, String))| of.contains(&p.1 .0) && all.get(&p.1 .0).is_some_and(|o| o.1 == p.1 .1);
    let mut out: Vec<u32> = of.iter().copied().chain(all.iter().filter(same).map(|p| *p.0)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn set(pid: u32, quiet: bool) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let size = size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32;
        let mut now = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ..Default::default() };
        // Some decide that for themselves, and then it stays that way.
        let own = quiet && GetProcessInformation(p, ProcessPowerThrottling, &mut now as *mut _ as _, size).is_ok() && now.ControlMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED != 0;
        let mut done = false;
        if !own {
            let on = if quiet { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 };
            let state = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: on, StateMask: on };
            let memory = MEMORY_PRIORITY_INFORMATION { MemoryPriority: if quiet { MEMORY_PRIORITY_LOW } else { MEMORY_PRIORITY_NORMAL } };
            done = SetProcessInformation(p, ProcessPowerThrottling, &state as *const _ as _, size).is_ok();
            let _ = SetProcessInformation(p, ProcessMemoryPriority, &memory as *const _ as _, size_of::<MEMORY_PRIORITY_INFORMATION>() as u32);
        }
        let _ = CloseHandle(p);
        done
    }
}

/// From now on exactly these are quiet, with what belongs to them.
pub fn keep(of: &[u32]) {
    let want = family(of);
    let mut now = QUIET.lock().unwrap_or_else(|e| e.into_inner());
    now.retain(|p| {
        want.contains(p) || {
            set(*p, false);
            false
        }
    });
    for p in want {
        if !now.contains(&p) && p != std::process::id() && process_path(p).is_some() && set(p, true) {
            now.push(p);
        }
    }
}
/// Whether one of those is to be seen again.
pub fn wakes(unseen: &[u32]) -> bool {
    let now = QUIET.lock().unwrap_or_else(|e| e.into_inner());
    !now.is_empty() && now.iter().any(|p| !unseen.contains(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn win(pid: u32, exe: &str, minimized: bool) -> Win {
        Win { hwnd: 1, title: String::new(), aumid: String::new(), exe: exe.into(), pid, minimized, monitor: 0 }
    }
    #[test]
    fn only_programs_with_no_window_in_sight_are_quiet() {
        let all = [win(1, "a.exe", true), win(1, "a.exe", false), win(2, "b.exe", true), win(2, "b.exe", true), win(3, r"C:\Windows\explorer.exe", true), win(4, "music.exe", true), win(5, "", true)];
        assert_eq!(unseen(&all, &["MUSIC.exe".into()]), [2]);
    }
    #[test]
    fn what_it_has_started_counts_if_it_is_the_same_program() {
        let p = |n: u32, parent: u32, exe: &str| (n, (parent, exe.to_string()));
        let all = [p(10, 1, "browser.exe"), p(11, 10, "browser.exe"), p(12, 10, "player.exe"), p(13, 1, "browser.exe")].into();
        assert_eq!(relatives(&[10], &all), [10, 11]);
    }
    #[test]
    fn a_process_gets_quiet_and_loud_again() {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new(crate::util::system("cmd.exe"))
            .args(["/c", "pause"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .unwrap();
        let mask = || unsafe {
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, c.id()).unwrap();
            let mut s = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ..Default::default() };
            GetProcessInformation(p, ProcessPowerThrottling, &mut s as *mut _ as _, size_of_val(&s) as u32).unwrap();
            let _ = CloseHandle(p);
            s.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        };
        keep(&[c.id()]);
        let quiet = mask();
        assert!(wakes(&[]) && !wakes(&family(&[c.id()])));
        keep(&[]);
        assert_eq!((quiet, mask()), (PROCESS_POWER_THROTTLING_EXECUTION_SPEED, 0));
        let _ = (c.kill(), c.wait());
    }
}
