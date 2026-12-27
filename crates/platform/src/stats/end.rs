//! Safety checks for ending a single process selected in the memory panel.
use super::{ft, Instance};
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows::Win32::System::Threading::*;

fn normal_logon(process: HANDLE) -> Option<LUID> {
    use windows::Win32::Security::*;
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let mut elevation = TOKEN_ELEVATION::default();
        let mut stats = TOKEN_STATISTICS::default();
        let mut len = 0;
        let ok = GetTokenInformation(token, TokenElevation, Some(&mut elevation as *mut _ as _), size_of::<TOKEN_ELEVATION>() as u32, &mut len).is_ok()
            && elevation.TokenIsElevated == 0
            && GetTokenInformation(token, TokenStatistics, Some(&mut stats as *mut _ as _), size_of::<TOKEN_STATISTICS>() as u32, &mut len).is_ok();
        let _ = CloseHandle(token);
        ok.then_some(stats.AuthenticationId)
    }
}

/// Use the same handle for all checks and the final operation. No elevation.
pub fn end_confirmed(instance: Instance, expected: &str) -> bool {
    if instance.pid <= 4 || instance.pid == std::process::id() || instance.created == 0 || crate::wins::is_shell(instance.pid) {
        return false;
    }
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, false, instance.pid) else { return false };
        let checked = || -> Option<()> {
            let mut critical = BOOL::default();
            IsProcessCritical(p, &mut critical).ok()?;
            if critical.as_bool() || normal_logon(GetCurrentProcess())? != normal_logon(p)? {
                return None;
            }
            let (mut created, mut exit, mut kernel, mut user) = Default::default();
            GetProcessTimes(p, &mut created, &mut exit, &mut kernel, &mut user).ok()?;
            let (mut path, mut len) = ([0u16; 1024], 1024u32);
            QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len).ok()?;
            let exe = String::from_utf16(&path[..len as usize]).ok()?;
            let mut root = [0u16; 1024];
            let n = GetWindowsDirectoryW(Some(&mut root)) as usize;
            let windows = String::from_utf16(root.get(..n)?).ok()?;
            let own = std::env::current_exe().ok()?;
            if !instance.matches(ft(created), expected, &exe) || !smooth_core::process::ordinary_app(&exe, &windows, own.to_str()?) || crate::wins::is_shell(instance.pid) {
                return None;
            }
            TerminateProcess(p, 1).ok()
        };
        let done = checked().is_some();
        let _ = CloseHandle(p);
        done
    }
}

#[test]
fn cannot_end_our_own_process() {
    let instance = Instance { pid: std::process::id(), created: 1, memory: 0 };
    assert!(!end_confirmed(instance, "smooth.exe"));
}
