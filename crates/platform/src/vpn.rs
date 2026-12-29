//! The VPN connections that are set up in Windows: which there are, and connecting them.
use std::os::windows::{ffi::OsStringExt, process::CommandExt};
use windows::core::{Interface, Result, PCWSTR};
use windows::Networking::Vpn::*;
use windows::Win32::NetworkManagement::Rras::{RasEnumConnectionsW, RasEnumEntriesW, ERROR_BUFFER_TOO_SMALL, RASCONNW, RASENTRYNAMEW};
use windows::Win32::System::{SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW};

pub const PAGE: &str = "ms-settings:network-vpn";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vpn {
    pub name: String,
    pub connected: bool,
}

fn profiles() -> Result<(VpnManagementAgent, Vec<IVpnProfile>)> {
    let a = VpnManagementAgent::new()?;
    let all = a.GetProfilesAsync()?.join()?.into_iter().collect();
    Ok((a, all))
}
pub fn list() -> Vec<Vpn> {
    let one = |p: &IVpnProfile| {
        // Those of apps from the Store have a type of their own.
        let state = p.cast::<VpnNativeProfile>().and_then(|p| p.ConnectionStatus()).or_else(|_| p.cast::<VpnPlugInProfile>()?.ConnectionStatus());
        Some(Vpn { name: p.ProfileName().ok()?.to_string(), connected: state == Ok(VpnManagementConnectionStatus::Connected) })
    };
    let mut items = profiles().map_or(vec![], |(_, all)| all.iter().filter_map(one).collect());
    merge_entries(&mut items, entries(), &connections());
    items
}

// WinRT may omit phonebook entries, including VPN plug-ins visible in Settings.
fn merge_entries(items: &mut Vec<Vpn>, names: Vec<String>, active: &[String]) {
    for name in names {
        if !items.iter().any(|item| item.name == name) {
            items.push(Vpn { connected: active.contains(&name), name });
        }
    }
}

fn entries() -> Vec<String> {
    let row = RASENTRYNAMEW { dwSize: size_of::<RASENTRYNAMEW>() as u32, ..Default::default() };
    enumerate(row, |ptr, bytes, count| unsafe { RasEnumEntriesW(PCWSTR::null(), PCWSTR::null(), Some(ptr), bytes, count) }, |r| r.szEntryName)
}

fn connections() -> Vec<String> {
    let row = RASCONNW { dwSize: size_of::<RASCONNW>() as u32, ..Default::default() };
    enumerate(row, |ptr, bytes, count| unsafe { RasEnumConnectionsW(Some(ptr), bytes, count) }, |r| r.szEntryName)
}

fn enumerate<T: Copy>(row: T, call: impl Fn(*mut T, &mut u32, &mut u32) -> u32, name: impl Fn(T) -> [u16; 257]) -> Vec<String> {
    let mut rows = vec![row];
    // The phonebook can grow between the size query and the retry.
    for _ in 0..3 {
        let mut bytes = std::mem::size_of_val(rows.as_slice()) as u32;
        let mut count = 0;
        match call(rows.as_mut_ptr(), &mut bytes, &mut count) {
            ERROR_BUFFER_TOO_SMALL if bytes > 0 && bytes <= 16 * 1024 * 1024 => rows.resize((bytes as usize).div_ceil(size_of::<T>()), row),
            0 => {
                return rows
                    .into_iter()
                    .take(count as usize)
                    .map(name)
                    .filter_map(|buf| {
                        let end = buf.iter().position(|&c| c == 0)?;
                        String::from_utf16(&buf[..end]).ok().filter(|s| !s.is_empty())
                    })
                    .collect();
            }
            _ => break,
        }
    }
    vec![]
}

/// Whether that worked. It can take long, and somebody may have to approve it on a phone.
pub fn switch(name: &str, on: bool) -> bool {
    if let Some((a, p)) = profiles().ok().and_then(|(agent, all)| all.into_iter().find(|p| p.ProfileName().is_ok_and(|n| n == name)).map(|p| (agent, p))) {
        let a = if on { a.ConnectProfileAsync(&p) } else { a.DisconnectProfileAsync(&p) };
        return a.and_then(|op| op.join()) == Ok(VpnManagementErrorStatus::Ok);
    }

    if name.trim_start().starts_with(['/', '-']) || !entries().iter().any(|n| n == name) {
        return false;
    }
    let mut dir = [0; 260];
    let len = unsafe { GetSystemDirectoryW(Some(&mut dir)) } as usize;
    if len == 0 || len >= dir.len() {
        return false;
    }
    let system = std::path::PathBuf::from(std::ffi::OsString::from_wide(&dir[..len]));
    let mut cmd = std::process::Command::new(system.join("rasdial.exe"));
    cmd.creation_flags(CREATE_NO_WINDOW.0).arg(name);
    if !on {
        cmd.arg("/disconnect");
    }
    cmd.output().is_ok_and(|out| out.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_winrt_status_and_adds_missing_phonebook_entries_once() {
        let mut items = vec![Vpn { name: "Office".into(), connected: true }];
        let extra = "🇫🇮 Finland";
        merge_entries(&mut items, vec!["Office".into(), extra.into(), extra.into(), "Home".into()], &[extra.into()]);
        assert_eq!(items.iter().map(|v| (v.name.as_str(), v.connected)).collect::<Vec<_>>(), [("Office", true), (extra, true), ("Home", false)]);
    }
}
