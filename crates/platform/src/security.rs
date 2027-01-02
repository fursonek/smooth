//! Whether this computer is protected, as Windows itself judges that, and what makes it safer. Nothing here makes it less safe.
use crate::util::{reg_bytes, reg_u32, system};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use windows::core::*;
use windows::Win32::Foundation::{VARIANT_BOOL, VARIANT_TRUE};
use windows::Win32::NetworkManagement::WindowsFirewall::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Good,
    Poor,
    /// It was switched off for a while.
    Paused,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Security {
    pub virus: Health,
    pub firewall: Health,
    /// Windows asks before a program gets the rights of an administrator.
    pub asks: Health,
    /// When the list of viruses was last renewed, in seconds since 1970; none where another program than the one of Windows looks for them.
    pub signatures: Option<i64>,
    /// Only signed systems can start.
    pub secure_boot: Option<bool>,
    /// The core of Windows is kept apart from everything else.
    pub isolated: Option<bool>,
}

fn health(of: u32) -> Health {
    type Get = unsafe extern "system" fn(u32, *mut i32) -> HRESULT;
    unsafe {
        // A Windows for servers does not have it.
        let Some(f) = LoadLibraryExW(w!("wscapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().and_then(|m| GetProcAddress(m, s!("WscGetSecurityProviderHealth"))) else { return Health::Unknown };
        let mut h = -1;
        let ok = std::mem::transmute::<unsafe extern "system" fn() -> isize, Get>(f)(of, &mut h);
        match h {
            0 if ok.0 == 0 => Health::Good,
            2 if ok.0 == 0 => Health::Poor,
            3 if ok.0 == 0 => Health::Paused,
            _ => Health::Unknown,
        }
    }
}
fn policy() -> Result<INetFwPolicy2> {
    unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_ALL) }
}
const KINDS: [NET_FW_PROFILE_TYPE2; 3] = [NET_FW_PROFILE2_DOMAIN, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC];
/// For every kind of network; another program may do it instead, and then Windows says so.
fn firewall() -> Health {
    let all = policy().map(|p| KINDS.iter().all(|k| unsafe { p.get_FirewallEnabled(*k) }.is_ok_and(|b: VARIANT_BOOL| b.as_bool())));
    match (health(1), all) {
        (Health::Good, _) | (_, Ok(true)) => Health::Good,
        (_, Ok(false)) => Health::Poor,
        (h, _) => h,
    }
}
pub fn read() -> Security {
    let signatures = reg_bytes(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows Defender\Signature Updates", "SignaturesLastUpdated")
        .and_then(|b| Some(u64::from_le_bytes(b.try_into().ok()?)))
        .map(|t| (t / 10_000_000) as i64 - 11_644_473_600)
        .filter(|t| *t > 0 && reg_u32(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows Defender", "PassiveMode").unwrap_or(0) == 0);
    let flag = |path: &str, name: &str| reg_u32(HKEY_LOCAL_MACHINE, path, name).map(|v| v != 0);
    Security {
        virus: health(4),
        firewall: firewall(),
        asks: health(32),
        signatures,
        secure_boot: flag(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State", "UEFISecureBootEnabled"),
        isolated: flag(r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity", "Enabled"),
    }
}

/// Needs an administrator.
pub fn firewall_on() -> std::result::Result<(), String> {
    let p = policy().map_err(|e| e.message())?;
    for k in KINDS {
        unsafe { p.put_FirewallEnabled(k, VARIANT_TRUE) }.map_err(|e| e.message())?;
    }
    Ok(())
}

/// The virus scanner of Windows can be told what to do by everybody.
fn defender(args: &[&str]) -> std::result::Result<i32, String> {
    let dir = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }.map(crate::util::take).map_err(|e| e.message())?;
    let mut c = Command::new(format!(r"{dir}\Windows Defender\MpCmdRun.exe"));
    c.args(args).current_dir(system("")).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0);
    Ok(c.status().map_err(|_| "The virus scanner of Windows was not found")?.code().unwrap_or(1))
}
/// Look where viruses usually are. Takes some minutes. Says whether everything was fine.
pub fn scan() -> std::result::Result<bool, String> {
    defender(&["-Scan", "-ScanType", "1"]).map(|c| c == 0)
}
/// Get the newest list of viruses.
pub fn renew() -> std::result::Result<(), String> {
    match defender(&["-SignatureUpdate"])? {
        0 => Ok(()),
        _ => Err("The list of viruses could not be renewed".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `cargo test -p smooth-platform real_security -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn reads_the_real_security() {
        println!("{:#?} now {}", read(), crate::util::now());
    }
}
