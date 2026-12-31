//! The VPN connections that are set up in Windows: which there are, and connecting them.
//!
//! `Windows.Networking.Vpn` knows those of apps from the Store, but leaves out others that the settings of Windows show, without an error
//! (#1745). Those are in the phone book of RAS.
use crate::util::text;
use std::mem::size_of;
use std::ptr::{addr_of_mut, null_mut};
use std::time::Duration;
use windows::core::{Interface, Result, BOOL, HSTRING, PCWSTR};
use windows::Networking::Vpn::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::Rras::*;

pub const PAGE: &str = "ms-settings:network-vpn";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vpn {
    pub name: String,
    pub connected: bool,
    /// Windows keeps it, and we may connect it and let it go. The VPN of a program of its own is only looked at.
    pub managed: bool,
}

fn profiles() -> Result<(VpnManagementAgent, Vec<IVpnProfile>)> {
    let a = VpnManagementAgent::new()?;
    let all = a.GetProfilesAsync()?.join()?.into_iter().collect();
    Ok((a, all))
}

/// The ones Windows keeps, which we may connect and may let go.
pub fn list() -> Vec<Vpn> {
    let one = |p: &IVpnProfile| {
        // Those of apps from the Store have a type of their own.
        let state = p.cast::<VpnNativeProfile>().and_then(|p| p.ConnectionStatus()).or_else(|_| p.cast::<VpnPlugInProfile>()?.ConnectionStatus());
        Some(Vpn { name: p.ProfileName().ok()?.to_string(), connected: state == Ok(VpnManagementConnectionStatus::Connected), managed: true })
    };
    let known = profiles().map_or(vec![], |(_, all)| all.iter().filter_map(one).collect());
    let up: Vec<String> = connections().iter().filter(|c| connected(c.hrasconn)).map(|c| text(&c.szEntryName)).collect();
    let book = entries().into_iter().map(|e| text(&e.szEntryName)).map(|name| Vpn { connected: up.contains(&name), name, managed: true });
    join(known, book)
}
/// Each name once: a VPN for all users can be called like one of this user.
fn join(mut known: Vec<Vpn>, book: impl Iterator<Item = Vpn>) -> Vec<Vpn> {
    for v in book {
        if !known.iter().any(|k| k.name == v.name) {
            known.push(v);
        }
    }
    known
}

/// Those of programs of their own, which Windows does not keep. Their tunnel adapter is up while they are connected, and
/// their own program says whether they are: of us they ask nothing.
fn tunnels() -> Vec<Vpn> {
    let mut table = std::ptr::null_mut();
    let mut all = vec![];
    unsafe {
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return all;
        }
        for row in std::slice::from_raw_parts((&raw const (*table).Table).cast::<MIB_IF_ROW2>(), (*table).NumEntries as usize) {
            // The WAN Miniports belong to the connections of Windows, whatever their profile is called.
            let name = text(&row.Alias);
            if row.Type == IF_TYPE_TUNNEL && row.OperStatus == IfOperStatusUp && !name.is_empty() && !name.starts_with("WAN Miniport") {
                all.push(Vpn { name, connected: true, managed: false });
            }
        }
        FreeMibTable(table.cast());
    }
    all
}

/// All of them: those of Windows, and those of programs of their own that Windows does not know of.
pub fn all() -> Vec<Vpn> {
    merge(list(), tunnels())
}

/// What Windows keeps comes first, and a tunnel is only added when none of them says the same name.
fn merge(kept: Vec<Vpn>, tunnels: Vec<Vpn>) -> Vec<Vpn> {
    let names: Vec<String> = kept.iter().map(|v| v.name.clone()).collect();
    let mut all = kept;
    all.extend(tunnels.into_iter().filter(|t| !names.contains(&t.name)));
    all
}

/// Whether that worked. It can take long, and somebody may have to approve it on a phone.
pub fn switch(name: &str, on: bool) -> bool {
    let known = profiles().ok().and_then(|(a, all)| {
        let p = all.into_iter().find(|p| p.ProfileName().is_ok_and(|n| n == name))?;
        let a = if on { a.ConnectProfileAsync(&p) } else { a.DisconnectProfileAsync(&p) };
        Some(a.and_then(|a| a.join()) == Ok(VpnManagementErrorStatus::Ok))
    });
    known.unwrap_or_else(|| if on { dial(name) } else { hang_up(name) })
}

/// Everything RAS lists; it says how much room that takes. `first` carries the size of one.
fn rows<T: Clone>(first: T, read: impl Fn(*mut T, &mut u32, &mut u32) -> u32) -> Vec<T> {
    let mut v = vec![first.clone()];
    // More can be added between two calls, but not for ever.
    for _ in 0..4 {
        let (mut bytes, mut n) = ((v.len() * size_of::<T>()) as u32, 0);
        match read(v.as_mut_ptr(), &mut bytes, &mut n) {
            0 => {
                v.truncate(n as usize);
                return v;
            }
            ERROR_BUFFER_TOO_SMALL => v.resize((bytes as usize).div_ceil(size_of::<T>()).max(v.len() + 1), first.clone()),
            _ => break,
        }
    }
    vec![]
}
/// The VPNs in the phone books of this user and of all users.
fn entries() -> Vec<RASENTRYNAMEW> {
    let first = RASENTRYNAMEW { dwSize: size_of::<RASENTRYNAMEW>() as u32, ..Default::default() };
    let mut all = rows(first, |p, bytes, n| unsafe { RasEnumEntriesW(PCWSTR::null(), PCWSTR::null(), Some(p), bytes, n) });
    all.retain(is_vpn);
    all
}
/// Modems and PPPoE are in the same book.
fn is_vpn(e: &RASENTRYNAMEW) -> bool {
    let (book, name) = (PCWSTR(e.szPhonebookPath.as_ptr()), PCWSTR(e.szEntryName.as_ptr()));
    let mut bytes = 0;
    unsafe { RasGetEntryPropertiesW(book, name, None, &mut bytes, None, None) };
    // It can be longer than the structure, with other numbers to dial behind it.
    let mut room = vec![0u32; (bytes as usize).max(size_of::<RASENTRYW>()).div_ceil(4)];
    let mut bytes = (room.len() * 4) as u32;
    let p = room.as_mut_ptr().cast::<RASENTRYW>();
    unsafe {
        (*p).dwSize = size_of::<RASENTRYW>() as u32;
        RasGetEntryPropertiesW(book, name, Some(p), &mut bytes, None, None) == 0 && (*p).dwType == RASET_Vpn
    }
}
fn connections() -> Vec<RASCONNW> {
    let first = RASCONNW { dwSize: size_of::<RASCONNW>() as u32, ..Default::default() };
    rows(first, |p, bytes, n| unsafe { RasEnumConnectionsW(Some(p), bytes, n) })
}
/// `None` when it is gone.
fn state(c: HRASCONN) -> Option<RASCONNSTATE> {
    let mut s = RASCONNSTATUSW { dwSize: size_of::<RASCONNSTATUSW>() as u32, ..Default::default() };
    (unsafe { RasGetConnectStatusW(c, &mut s) } == 0).then_some(s.rasconnstate)
}
fn connected(c: HRASCONN) -> bool {
    state(c) == Some(RASCS_Connected)
}
/// With what Windows has saved. Whatever else it needs to know, its settings ask for.
fn dial(name: &str) -> bool {
    let Some(e) = entries().into_iter().find(|e| text(&e.szEntryName) == name) else { return false };
    let book = PCWSTR(e.szPhonebookPath.as_ptr());
    let mut who = RASDIALPARAMSW { dwSize: size_of::<RASDIALPARAMSW>() as u32, szEntryName: e.szEntryName, ..Default::default() };
    let mut more = RASDIALEXTENSIONS { dwSize: size_of::<RASDIALEXTENSIONS>() as u32, ..Default::default() };
    let (mut eap, mut c) = (null_mut::<RASEAPUSERIDENTITYW>(), HRASCONN::default());
    unsafe {
        // The password comes as a handle, never as text.
        if RasGetEntryDialParamsW(book, &mut who, &mut BOOL::default()) != 0 {
            return false;
        }
        match RasGetEapUserIdentityW(book, &HSTRING::from(name), RASEAPF_NonInteractive, HWND::default(), &mut eap) {
            0 if !eap.is_null() => {
                who.szUserName = (*eap).szUserName;
                more.RasEapInfo = RASEAPINFO { dwSizeofEapInfo: (*eap).dwSizeofEapInfo, pbEapInfo: addr_of_mut!((*eap).pbEapInfo).cast() };
            }
            0 | ERROR_INVALID_FUNCTION_FOR_ENTRY => {}
            _ => return false,
        }
        // Without somebody to notify it returns when it is done.
        let done = RasDialW(Some(&more), book, &who, 0, None, &mut c) == 0;
        if !eap.is_null() {
            RasFreeEapUserIdentityW(eap);
        }
        // What failed still has to be let go, or it stays half open.
        if !done && !c.is_invalid() {
            end(c);
        }
        done
    }
}
fn hang_up(name: &str) -> bool {
    connections().iter().filter(|c| text(&c.szEntryName) == name).all(|c| end(c.hrasconn))
}
/// Windows only starts to hang up, and wants to be left alone until the connection is gone.
fn end(c: HRASCONN) -> bool {
    if unsafe { RasHangUpW(c) } != 0 {
        return false;
    }
    (0..100).any(|_| {
        let gone = state(c).is_none();
        if !gone {
            std::thread::sleep(Duration::from_millis(100));
        }
        gone
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vpn_both_know_is_listed_once() {
        let v = |name: &str, connected| Vpn { name: name.into(), connected, managed: true };
        let all = join(vec![v("Store", true)], [v("Store", false), v("Office", true), v("Office", false), v("Home", false)].into_iter());
        assert_eq!(all, [v("Store", true), v("Office", true), v("Home", false)]);
    }
    #[test]
    fn rows_ask_again_when_there_is_too_little_room() {
        let read = |have: u32| {
            move |p: *mut u32, bytes: &mut u32, n: &mut u32| {
                let room = *bytes / 4;
                (*bytes, *n) = (have * 4, have);
                if room < have {
                    return ERROR_BUFFER_TOO_SMALL;
                }
                (0..have).for_each(|i| unsafe { *p.add(i as usize) = i });
                0
            }
        };
        assert_eq!(rows(9, read(3)), [0, 1, 2]);
        assert!(rows(9, read(0)).is_empty());
        assert!(rows(9, |_, _, _| 5).is_empty());
        assert!(rows(9, |_, _, _| ERROR_BUFFER_TOO_SMALL).is_empty());
    }
    #[test]
    fn a_tunnel_is_not_said_twice() {
        let vpn = |name: &str, connected, managed| Vpn { name: name.into(), connected, managed };
        assert_eq!(merge(vec![vpn("Office", true, true)], vec![vpn("Wintun", true, false)]).len(), 2, "one of Windows, one of a program of its own");
        assert_eq!(merge(vec![vpn("Office", true, true)], vec![vpn("Office", true, false)]), vec![vpn("Office", true, true)], "the one of Windows stays, and is not doubled");
    }
}
