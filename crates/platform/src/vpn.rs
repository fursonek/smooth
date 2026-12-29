//! The VPN connections that are set up in Windows: which there are, and connecting them.
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{Interface, Result};
use windows::Networking::Vpn::*;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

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

fn read_text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn phonebook_profiles() -> Vec<String> {
    let mut all = Vec::new();
    for var in ["APPDATA", "PROGRAMDATA"] {
        let Some(base) = std::env::var_os(var) else { continue };
        let path = PathBuf::from(base).join(r"Microsoft\Network\Connections\Pbk\rasphone.pbk");
        if let Some(text) = read_text(&path) {
            all.extend(smooth_core::vpn::parse_phonebook(&text));
        }
    }
    all
}

fn active_adapters() -> HashSet<String> {
    let mut table = std::ptr::null_mut();
    let mut out = HashSet::new();
    unsafe {
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return out;
        }
        for row in std::slice::from_raw_parts((&raw const (*table).Table).cast::<MIB_IF_ROW2>(), (*table).NumEntries as usize) {
            if row.OperStatus == IfOperStatusUp {
                let alias = crate::util::text(&row.Alias);
                if !alias.is_empty() {
                    out.insert(alias.to_lowercase());
                }
            }
        }
        FreeMibTable(table.cast());
    }
    out
}

pub fn list() -> Vec<Vpn> {
    let one = |p: &IVpnProfile| {
        // Those of apps from the Store have a type of their own.
        let state = p.cast::<VpnNativeProfile>().and_then(|p| p.ConnectionStatus()).or_else(|_| p.cast::<VpnPlugInProfile>()?.ConnectionStatus());
        Some((p.ProfileName().ok()?.to_string(), state == Ok(VpnManagementConnectionStatus::Connected)))
    };
    let winrt = profiles().map_or(vec![], |(_, all)| all.iter().filter_map(one).collect());
    // When running elevated, WinRT can miss per-user L2TP/SSTP profiles that remain in rasphone.pbk.
    let pbk = phonebook_profiles();
    let active = if pbk.is_empty() { HashSet::new() } else { active_adapters() };
    smooth_core::vpn::merge(winrt, &pbk, &active).into_iter().map(|(name, connected)| Vpn { name, connected }).collect()
}

fn rasdial(name: &str, on: bool) -> bool {
    let exe = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("rasdial.exe"), |r| PathBuf::from(r).join(r"System32\rasdial.exe"));
    let mut cmd = Command::new(exe);
    cmd.arg(name).creation_flags(CREATE_NO_WINDOW.0);
    if !on {
        cmd.arg("/DISCONNECT");
    }
    cmd.status().is_ok_and(|s| s.success())
}

/// Whether that worked. It can take long, and somebody may have to approve it on a phone.
pub fn switch(name: &str, on: bool) -> bool {
    if let Ok((a, all)) = profiles() {
        if let Some(p) = all.into_iter().find(|p| p.ProfileName().is_ok_and(|n| n == name)) {
            let op = if on { a.ConnectProfileAsync(&p) } else { a.DisconnectProfileAsync(&p) };
            return op.ok().and_then(|op| op.join().ok()) == Some(VpnManagementErrorStatus::Ok);
        }
    }
    if phonebook_profiles().iter().any(|p| p.eq_ignore_ascii_case(name)) {
        return rasdial(name, on);
    }
    false
}
