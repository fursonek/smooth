//! Windows fills free memory with files it has read, and gives it back when a program needs it. Some games stutter while it does. Who
//! wants to can have it cleared before that. Only an administrator may, so a task of Windows does it, without asking each time. It
//! runs a copy of this program from a folder only administrators can write to, and that copy takes no orders.
use crate::admin;
use crate::util::take;
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Performance::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

const TASK: &str = "Smooth memory";

/// In bytes: what is free at once, what is filled with files and could be, and all there is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Memory {
    pub free: u64,
    pub cache: u64,
    pub all: u64,
}
impl Memory {
    /// Hardly anything is free at once, and clearing would change that.
    pub fn short(&self) -> bool {
        const MB: u64 = 1 << 20;
        let little = (self.all / 24).clamp(384 * MB, 1536 * MB);
        self.all > 0 && self.free < little && self.cache > 2 * little
    }
}
pub fn now() -> Option<Memory> {
    const NAMES: [PCWSTR; 4] =
        [w!(r"\Memory\Free & Zero Page List Bytes"), w!(r"\Memory\Standby Cache Normal Priority Bytes"), w!(r"\Memory\Standby Cache Reserve Bytes"), w!(r"\Memory\Standby Cache Core Bytes")];
    unsafe {
        let mut q = PDH_HQUERY::default();
        if PdhOpenQueryW(None, 0, &mut q) != 0 {
            return None;
        }
        let read = || {
            let mut all = [PDH_HCOUNTER::default(); 4];
            for (c, n) in all.iter_mut().zip(NAMES) {
                (PdhAddEnglishCounterW(q, n, 0, c) == 0).then_some(())?;
            }
            (PdhCollectQueryData(q) == 0).then_some(())?;
            let mut out = [0u64; 4];
            for (v, c) in out.iter_mut().zip(all) {
                let mut f = PDH_FMT_COUNTERVALUE::default();
                (PdhGetFormattedCounterValue(c, PDH_FMT_LARGE, None, &mut f) == 0).then_some(())?;
                *v = f.Anonymous.largeValue.max(0) as u64;
            }
            Some(out)
        };
        let v = read();
        PdhCloseQuery(q);
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        GlobalMemoryStatusEx(&mut m).ok()?;
        v.map(|[free, a, b, c]| Memory { free, cache: a + b + c, all: m.ullTotalPhys })
    }
}

/// Needs an administrator.
pub fn purge() -> std::result::Result<(), String> {
    type Set = unsafe extern "system" fn(i32, *const u32, u32) -> NTSTATUS;
    const SYSTEM_MEMORY_LIST: i32 = 80;
    const PURGE_STANDBY: u32 = 4;
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t).map_err(|e| e.message())?;
        let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        let _ = LookupPrivilegeValueW(None, SE_PROF_SINGLE_PROCESS_NAME, &mut p.Privileges[0].Luid);
        let _ = AdjustTokenPrivileges(t, false, Some(&p), 0, None, None);
        let _ = CloseHandle(t);
        let f = GetModuleHandleW(w!("ntdll.dll")).ok().and_then(|m| GetProcAddress(m, s!("NtSetSystemInformation"))).ok_or("Windows does not have that")?;
        let set = std::mem::transmute::<unsafe extern "system" fn() -> isize, Set>(f);
        set(SYSTEM_MEMORY_LIST, &PURGE_STANDBY, 4).ok().map_err(|e| e.message())
    }
}

fn tasks() -> Result<ITaskFolder> {
    unsafe {
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let none = VARIANT::default();
        s.Connect(&none, &none, &none, &none)?;
        s.GetFolder(&BSTR::from("\\"))
    }
}
/// Whether the task is there.
pub fn ready() -> bool {
    tasks().and_then(|t| unsafe { t.GetTask(&BSTR::from(TASK)) }).is_ok()
}
/// Have it cleared, without a question.
pub fn clear() -> std::result::Result<(), String> {
    tasks().and_then(|t| unsafe { t.GetTask(&BSTR::from(TASK))?.Run(&VARIANT::default()) }).map(drop).map_err(|e| e.message())
}

/// The name in the environment could be changed by anybody.
fn folder() -> std::result::Result<PathBuf, String> {
    unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }.map(|p| PathBuf::from(take(p)).join("Smooth")).map_err(|e| e.message())
}
fn description(exe: &str) -> String {
    let exe = exe.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Clears the file cache when Uni Launcher finds that memory runs short. Uni Launcher starts it; it does nothing by itself.</Description></RegistrationInfo>
  <Triggers />
  <Principals><Principal id="Author"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <ExecutionTimeLimit>PT1M</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author"><Exec><Command>"{exe}"</Command><Arguments>{} - clear</Arguments></Exec></Actions>
</Task>"#,
        admin::ARG
    )
}
/// Needs an administrator.
pub fn put() -> std::result::Result<(), String> {
    let dir = folder()?;
    let exe = dir.join("smooth-memory.exe");
    let from = std::env::current_exe().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(from, &exe)).map_err(|e| e.to_string())?;
    // The system itself and administrators may do everything with it, who is signed in may read and start it.
    let who = VARIANT::from("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;IU)");
    let none = VARIANT::default();
    let made =
        tasks().and_then(|t| unsafe { t.RegisterTask(&BSTR::from(TASK), &BSTR::from(description(&exe.to_string_lossy())), TASK_CREATE_OR_UPDATE.0, &none, &none, TASK_LOGON_SERVICE_ACCOUNT, &who) });
    made.map(drop).map_err(|e| {
        let _ = take_away();
        e.message()
    })
}
/// Needs an administrator.
pub fn take_away() -> std::result::Result<(), String> {
    if ready() {
        tasks().and_then(|t| unsafe { t.DeleteTask(&BSTR::from(TASK), 0) }).map_err(|e| e.message())?;
    }
    let dir = folder()?;
    let _ = std::fs::remove_file(dir.join("smooth-memory.exe"));
    // Only if nothing else is in it.
    let _ = std::fs::remove_dir(dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn is_short_only_when_clearing_helps() {
        const GB: u64 = 1 << 30;
        let m = |free, cache, all| Memory { free, cache, all }.short();
        assert!(m(GB / 2, 12 * GB, 32 * GB) && m(GB / 4, 3 * GB, 8 * GB));
        // Plenty free, or the programs have it all.
        assert!(!m(7 * GB, 7 * GB, 32 * GB) && !m(GB / 4, GB / 2, 8 * GB) && !m(0, 0, 0));
    }
    #[test]
    fn reads_how_much_is_free() {
        let m = now().unwrap();
        assert!(m.all > 1 << 30 && m.free < m.all && m.cache < m.all, "{m:?}");
        println!("{m:?} {}", m.short());
    }
    #[test]
    fn the_task_runs_only_our_copy() {
        let d = description(r"C:\Program Files\Smooth\smooth-memory.exe");
        assert!(d.contains(r#"<Command>"C:\Program Files\Smooth\smooth-memory.exe"</Command><Arguments>--as-administrator - clear</Arguments>"#));
        assert!(folder().unwrap().is_absolute());
    }
}
