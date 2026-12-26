//! A second, tiny process that waits for the first one to end. However that happens, the
//! Windows taskbar comes back.
use smooth_platform::{taskbar, util};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;

/// What a program that has panicked ends with.
pub const PANIC: u32 = 101;

fn spawn(how: &str, pid: u32) {
    if let Ok(exe) = std::env::current_exe() {
        // Its own process group, so closing a console does not take it along.
        let _ = Command::new(exe).args([how, &pid.to_string()]).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn();
    }
}
pub fn start() {
    spawn("--guard", std::process::id());
}
/// The guard is started by a process that ends at once. That way it belongs to nobody, and
/// "End process tree" in Task Manager does not reach it.
pub fn detach(pid: u32) {
    spawn("--watch", pid);
}

/// The guard itself.
pub fn watch(pid: u32) {
    let code = unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return taskbar::restore();
        };
        // Holds almost nothing in memory while it waits.
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        let started = util::now();
        WaitForSingleObject(p, INFINITE);
        let mut code = 0;
        let _ = GetExitCodeProcess(p, &mut code);
        let _ = CloseHandle(p);
        (code, util::now() - started)
    };
    // The next copy may be there already. It looks after the taskbar itself.
    if !running() {
        taskbar::restore();
    }
    let second = Duration::from_secs(1);
    std::thread::sleep(second * 2);
    taskbar::settle();
    // Come back after a crash, but not in circles, and not when somebody ended it on purpose.
    let (code, lived) = code;
    if code == APEX_PAUSE {
        // Stay out through Alt-Tab, recorder restarts and brief transitions between game processes.
        let mut absent = 0;
        while !running() {
            absent = if matches!(capture_processes(), Some(Capture { apex: false, .. })) { absent + 1 } else { 0 };
            if absent >= 2 {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = Command::new(exe).spawn();
                }
                break;
            }
            std::thread::sleep(second * 2);
        }
        return;
    }
    if (code == PANIC || code >= 0xC000_0000) && lived > 60 {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe).spawn();
        }
        return;
    }
    // Explorer itself may be down, or just starting. Wait until there is a taskbar to give back,
    // unless another copy has taken over.
    for _ in 0..600 {
        if !taskbar::hidden() || running() {
            break;
        }
        std::thread::sleep(second);
        taskbar::restore();
        if !taskbar::hidden() {
            std::thread::sleep(second * 2);
            taskbar::settle();
        }
    }
}

/// Each data folder has its own instance.
fn name() -> HSTRING {
    let id = util::data_dir().to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    HSTRING::from(format!("Local\\SmoothShell-{id:016x}"))
}
fn running() -> bool {
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name()).map(|m| CloseHandle(m)).is_ok() }
}
/// `true` when this is the only instance using this data folder.
pub fn alone() -> bool {
    unsafe {
        let Ok(m) = CreateMutexW(None, false, &name()) else { return false };
        // Kept open until the process ends, but not if it belongs to somebody else: it would outlive them.
        let ours = GetLastError() != ERROR_ALREADY_EXISTS;
        if !ours {
            let _ = CloseHandle(m);
        }
        ours
    }
}
/// Wait for a process to end, but not for longer than that.
pub fn ended(pid: u32, time: Duration) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let gone = WaitForSingleObject(p, time.as_millis() as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(p);
        gone
    }
}

// Private exit status after App::leave restored Explorer. The existing guard
// has no windows, input hooks or compositor and can wait independently.
pub const APEX_PAUSE: u32 = 0x41504558;

#[derive(Default)]
struct Capture {
    apex: bool,
    medal: bool,
}

impl Capture {
    fn observe(&mut self, name: &str) {
        self.apex |= name.eq_ignore_ascii_case("r5apex.exe") || name.eq_ignore_ascii_case("r5apex_dx12.exe");
        self.medal |= name.eq_ignore_ascii_case("MedalEncoder.exe");
    }
}

pub fn apex_with_medal() -> bool {
    capture_processes().is_some_and(|c| c.apex && c.medal)
}

// Read names only. No handle to the protected game or its anti-cheat is needed.
fn capture_processes() -> Option<Capture> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut found = Capture::default();
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry);
        while more.is_ok() {
            if matches!(entry.szExeFile[0], 82 | 114 | 77 | 109) {
                found.observe(&util::text(&entry.szExeFile));
            }
            if found.apex && found.medal {
                break;
            }
            more = Process32NextW(list, &mut entry);
        }
        let complete = more.is_ok() || GetLastError() == ERROR_NO_MORE_FILES;
        let _ = CloseHandle(list);
        complete.then_some(found)
    }
}

#[cfg(test)]
mod capture_tests {
    use super::*;
    #[test]
    fn only_apex_with_encoder() {
        for name in ["r5apex.exe", "R5APEX_DX12.EXE"] {
            let mut c = Capture::default();
            c.observe(name);
            assert!(c.apex && !c.medal);
            c.observe("Medal.exe");
            assert!(!c.medal);
            c.observe("medalencoder.exe");
            assert!(c.apex && c.medal);
        }
        let mut c = Capture::default();
        c.observe("MedalEncoder.exe");
        c.observe("EAAntiCheat.GameServiceLauncher.exe");
        c.observe("r5apex.exe.bak");
        assert!(c.medal && !c.apex);
    }
    #[test]
    fn process_snapshot_completes() {
        assert!(capture_processes().is_some());
    }
}
