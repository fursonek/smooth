// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Wired Ethernet detection, WLAN SSID snapshot/reconnect, AWDL interface metric, and region channel selection.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::null_mut;

const AWDL_METRIC: u32 = 9999;

const UNII3_REGIONS: &[&str] = &[
    "TW", "CN", "HK", "MO", "US", "CA", "MX", "BR", "AR", "CL", "CO", "PE", "KR", "SG", "MY", "TH",
    "VN", "PH", "ID", "IN", "AU", "NZ",
];

#[cfg(windows)]
pub fn system_country_code() -> String {
    use windows_sys::Win32::Globalization::GetUserDefaultGeoName;
    let mut buf = [0u16; 16];
    let len = unsafe { GetUserDefaultGeoName(buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 1 {
        return "CN".into();
    }
    let code = String::from_utf16_lossy(&buf[..(len as usize - 1)]);
    if code.len() == 2 && code.is_ascii() {
        code.to_ascii_uppercase()
    } else {
        "CN".into()
    }
}

#[cfg(not(windows))]
pub fn system_country_code() -> String {
    "CN".into()
}

pub fn preferred_awdl_channel(country: &str) -> i32 {
    if UNII3_REGIONS
        .iter()
        .any(|c| c.eq_ignore_ascii_case(country))
    {
        149
    } else {
        44
    }
}

#[cfg(windows)]
pub fn wired_ethernet_up() -> bool {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::Networking::WinSock::AF_INET;

    unsafe fn utf16_str(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }

    unsafe {
        let mut len = 16384u32;
        for _ in 0..3 {
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            let mut p = buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            match GetAdaptersAddresses(0, GAA_FLAG_INCLUDE_GATEWAYS, null_mut(), p, &mut len) {
                111 => continue,
                0 => {}
                _ => return false,
            }
            while let Some(a) = p.as_ref() {
                p = a.Next;
                if a.OperStatus != 1 {
                    continue;
                }
                if !matches!(a.IfType, 6 | 62 | 69 | 117) {
                    continue;
                }
                let name = utf16_str(a.FriendlyName).to_ascii_lowercase();
                let desc = utf16_str(a.Description).to_ascii_lowercase();
                if matches!(
                    name.as_str(),
                    "nekodrop" | "nekodrop-tap" | "nekodrop-tap-backup" | "awdl0"
                ) {
                    continue;
                }
                if desc.contains("hyper-v virtual") && name.contains("default switch") {
                    continue;
                }
                if [
                    "tap-windows",
                    "wintun",
                    "wireguard",
                    "remote ndis",
                    "apple mobile device",
                    "bluetooth",
                    "radmin vpn",
                    "vmware",
                ]
                .iter()
                .any(|d| desc.contains(d))
                {
                    continue;
                }
                let mut has_gw = false;
                let mut gw = a.FirstGatewayAddress;
                while let Some(g) = gw.as_ref() {
                    gw = g.Next;
                    if let Some(sa) = g.Address.lpSockaddr.as_ref() {
                        if sa.sa_family == AF_INET {
                            let ip = Ipv4Addr::new(
                                sa.sa_data[2] as u8,
                                sa.sa_data[3] as u8,
                                sa.sa_data[4] as u8,
                                sa.sa_data[5] as u8,
                            );
                            if !ip.is_unspecified() && !ip.is_loopback() {
                                has_gw = true;
                                break;
                            }
                        }
                    }
                }
                if has_gw {
                    return true;
                }
            }
            return false;
        }
    }
    false
}

#[cfg(not(windows))]
pub fn wired_ethernet_up() -> bool {
    false
}

fn netsh_path() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join(r"System32\netsh.exe")
}

/// Captures the currently connected Wi-Fi profile name via `netsh wlan show interfaces`.
pub fn current_wifi_profile() -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = Command::new(netsh_path())
            .args(["wlan", "show", "interfaces"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut connected = false;
        let mut profile = None;
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some((k, v)) = trimmed.split_once(':') {
                let kl = k.trim().to_ascii_lowercase();
                let val = v.trim();
                if kl == "state" || kl == "状态" {
                    connected = val.eq_ignore_ascii_case("connected") || val == "已连接";
                } else if (kl == "profile" || kl == "配置文件") && !val.is_empty() {
                    profile = Some(val.to_string());
                }
            }
        }
        if connected {
            profile
        } else {
            None
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Reconnects Windows Wi-Fi to the given profile after handing back the driver.
pub fn reconnect_wifi_profile(profile: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = Command::new(netsh_path())
            .args(["wlan", "connect", &format!("name={profile}")])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
}

/// Sets a high metric on `awdl0` so Windows never routes general traffic through it.
pub fn set_awdl_metric(alias: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let netsh = netsh_path();
        for family in ["ipv4", "ipv6"] {
            let _ = Command::new(&netsh)
                .args([
                    "interface",
                    family,
                    "set",
                    "interface",
                    alias,
                    &format!("metric={AWDL_METRIC}"),
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
    }
}

/// Ensures IPv6 is enabled on `awdl0` (fixes Wintun `error 1168` on some setups).
pub fn ensure_awdl_ipv6(alias: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let ps = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let cmd = format!(
            "$ErrorActionPreference='SilentlyContinue'; \
             $b=Get-NetAdapterBinding -Name '{alias}' -ComponentID ms_tcpip6; \
             if ($b -and -not $b.Enabled) {{ Enable-NetAdapterBinding -Name '{alias}' -ComponentID ms_tcpip6 }}"
        );
        let _ = Command::new(ps)
            .args(["-NoProfile", "-NonInteractive", "-Command", &cmd])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
}

/// Ensures an inbound Windows Firewall rule exists for the current `airdrop-send.exe`
/// so mDNS responses and AirDrop TLS replies on `awdl0` are never blocked.
pub fn ensure_firewall_rule() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::sync::OnceLock;
        static DONE: OnceLock<()> = OnceLock::new();
        DONE.get_or_init(|| {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let Ok(exe) = std::env::current_exe() else { return };
            let exe_str = exe.to_string_lossy();
            let netsh = netsh_path();
            if let Ok(out) = Command::new(&netsh)
                .args(["advfirewall", "firewall", "show", "rule", "name=smooth-airdrop-send", "verbose"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                let text = String::from_utf8_lossy(&out.stdout);
                if out.status.success() && text.to_ascii_lowercase().contains(&exe_str.to_ascii_lowercase()) {
                    return;
                }
            }
            let _ = Command::new(&netsh)
                .args([
                    "advfirewall",
                    "firewall",
                    "delete",
                    "rule",
                    "name=smooth-airdrop-send",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            let _ = Command::new(&netsh)
                .args([
                    "advfirewall",
                    "firewall",
                    "add",
                    "rule",
                    "name=smooth-airdrop-send",
                    "dir=in",
                    "action=allow",
                    &format!("program={exe_str}"),
                    "enable=yes",
                    "profile=any",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        });
    }
}
