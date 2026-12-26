//! Who turns names into addresses for a connection. Asking is free, changing it takes an administrator.
use std::net::IpAddr;
use windows::core::*;
use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::NetworkManagement::IpHelper::*;

pub struct Service {
    pub name: &'static str,
    /// What it is good for, in English.
    pub about: &'static str,
    pub servers: [&'static str; 4],
}
pub const SERVICES: [Service; 7] = [
    Service { name: "Cloudflare", about: "Fast and private", servers: ["1.1.1.1", "1.0.0.1", "2606:4700:4700::1111", "2606:4700:4700::1001"] },
    Service { name: "Google", about: "Fast and reliable", servers: ["8.8.8.8", "8.8.4.4", "2001:4860:4860::8888", "2001:4860:4860::8844"] },
    Service { name: "AdGuard", about: "Blocks ads and trackers", servers: ["94.140.14.14", "94.140.15.15", "2a10:50c0::ad1:ff", "2a10:50c0::ad2:ff"] },
    Service { name: "AdGuard Family", about: "Blocks ads and adult sites", servers: ["94.140.14.15", "94.140.15.16", "2a10:50c0::bad1:ff", "2a10:50c0::bad2:ff"] },
    Service { name: "Quad9", about: "Blocks dangerous sites", servers: ["9.9.9.9", "149.112.112.112", "2620:fe::fe", "2620:fe::9"] },
    Service { name: "Cloudflare Security", about: "Blocks dangerous sites", servers: ["1.1.1.2", "1.0.0.2", "2606:4700:4700::1112", "2606:4700:4700::1002"] },
    Service { name: "OpenDNS", about: "Blocks phishing", servers: ["208.67.222.222", "208.67.220.220", "2620:119:35::35", "2620:119:53::53"] },
];
/// The service these servers belong to.
pub fn service(servers: &[String]) -> Option<&'static Service> {
    let first = servers.first()?;
    SERVICES.iter().find(|s| s.servers.contains(&first.as_str()))
}

/// Addresses with commas or spaces between them; `None` if anything else is in there.
pub fn parse(s: &str) -> Option<Vec<IpAddr>> {
    let v: Vec<IpAddr> = s.split([',', ';', ' ']).filter(|p| !p.is_empty()).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    (1..=8).contains(&v.len()).then_some(v)
}

fn blank(flags: u32) -> DNS_INTERFACE_SETTINGS {
    DNS_INTERFACE_SETTINGS { Version: DNS_INTERFACE_SETTINGS_VERSION1, Flags: flags as u64, ..unsafe { std::mem::zeroed() } }
}

/// The servers somebody has chosen for this connection. None: it takes those of the router.
pub fn chosen(interface: GUID) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for family in [0, DNS_SETTING_IPV6] {
        let mut s = blank(family);
        unsafe {
            if GetInterfaceDnsSettings(interface, &mut s) != WIN32_ERROR(0) {
                continue;
            }
            // Those of the network count before those of the adapter.
            let lists = [s.ProfileNameServer, s.NameServer].map(|p| if p.is_null() { String::new() } else { p.to_string().unwrap_or_default() });
            let list = lists.iter().find(|l| !l.is_empty()).cloned().unwrap_or_default();
            FreeInterfaceDnsSettings(&mut s);
            out.extend(list.split([',', ' ']).filter(|p| !p.is_empty()).map(String::from));
        }
    }
    out
}

/// Use these servers on the network this connection is in now, or those of the router if there are none.
pub fn choose(interface: GUID, servers: &[IpAddr]) -> std::result::Result<(), u32> {
    let mut wrong = Ok(());
    for v6 in [false, true] {
        let mine: Vec<String> = servers.iter().filter(|a| a.is_ipv6() == v6).map(|a| a.to_string()).collect();
        let list: Vec<u16> = mine.join(",").encode_utf16().chain([0]).collect();
        let none = [0u16];
        // What was set for the whole adapter would still be in the way.
        for (flag, text) in [(DNS_SETTING_NAMESERVER, &none[..]), (DNS_SETTING_PROFILE_NAMESERVER, &list[..])] {
            let mut s = blank(flag | if v6 { DNS_SETTING_IPV6 } else { 0 });
            let p = PWSTR(text.as_ptr() as *mut _);
            if flag == DNS_SETTING_NAMESERVER {
                s.NameServer = p;
            } else {
                s.ProfileNameServer = p;
            }
            let r = unsafe { SetInterfaceDnsSettings(interface, &s) };
            // An adapter without IPv6 has nothing to change there.
            if r != WIN32_ERROR(0) && !v6 {
                wrong = Err(r.0);
            }
        }
    }
    wrong
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_addresses_get_through() {
        assert_eq!(parse("1.1.1.1, 2606:4700:4700::1111").unwrap().len(), 2);
        for bad in ["", " , ", "dns.google", "1.1.1", "1.1.1.1 & calc", "1.1.1.1 -x"] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }
    #[test]
    fn services_are_well_formed() {
        for s in &SERVICES {
            let v = parse(&s.servers.join(",")).unwrap();
            assert!(!v[0].is_ipv6() && !v[1].is_ipv6() && v[2].is_ipv6() && v[3].is_ipv6());
            assert_eq!(service(&[s.servers[0].to_string()]).unwrap().name, s.name);
        }
    }
}
