//! The addresses of the network adapters, who is asked for those of others, and the proxy.
use crate::admin::run;
use crate::util::reg_text;
pub use smooth_core::address::Proxy;
use smooth_core::address::{mask, Fixed};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use windows::core::*;
use windows::Win32::Foundation::{GlobalFree, ERROR_BUFFER_OVERFLOW, HGLOBAL};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinInet::*;
use windows::Win32::Networking::WinSock::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adapter {
    pub number: u32,
    pub name: String,
    pub ip: Option<(Ipv4Addr, u8)>,
    pub router: Option<Ipv4Addr>,
    pub dns: Vec<IpAddr>,
    /// The network gives it its address.
    pub given: bool,
    /// The network says who is asked for addresses.
    pub dns_given: bool,
}

fn ip(a: &SOCKET_ADDRESS) -> Option<IpAddr> {
    unsafe {
        let s = a.lpSockaddr.as_ref()?;
        match s.sa_family {
            AF_INET => Some(IpAddr::V4(Ipv4Addr::from(u32::from_be((*(a.lpSockaddr as *const SOCKADDR_IN)).sin_addr.S_un.S_addr)))),
            AF_INET6 => Some(IpAddr::V6(Ipv6Addr::from((*(a.lpSockaddr as *const SOCKADDR_IN6)).sin6_addr.u.Byte))),
            _ => None,
        }
    }
}
/// Those that are connected, the one that leads to the internet first.
pub fn adapters() -> Vec<Adapter> {
    let mut out = vec![];
    unsafe {
        let mut size = 32 * 1024u32;
        let mut b: Vec<u64> = vec![];
        for _ in 0..4 {
            b = vec![0; size as usize / 8 + 1];
            let r = GetAdaptersAddresses(AF_UNSPEC.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS, None, Some(b.as_mut_ptr() as _), &mut size);
            if r == 0 {
                break;
            }
            if r != ERROR_BUFFER_OVERFLOW.0 {
                return out;
            }
        }
        let mut best = 0;
        let _ = GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut best);
        let mut at = b.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = at.as_ref() {
            at = a.Next;
            let number = a.Anonymous1.Anonymous.IfIndex;
            if a.OperStatus != IfOperStatusUp || a.IfType == IF_TYPE_SOFTWARE_LOOPBACK || number == 0 {
                continue;
            }
            let mut x = Adapter { number, name: a.FriendlyName.to_string().unwrap_or_default(), ..Default::default() };
            let mut u = a.FirstUnicastAddress;
            while let Some(n) = u.as_ref() {
                if let (Some(IpAddr::V4(v)), None) = (ip(&n.Address), x.ip) {
                    x.ip = Some((v, n.OnLinkPrefixLength));
                }
                u = n.Next;
            }
            let mut g = a.FirstGatewayAddress;
            while let Some(n) = g.as_ref() {
                if let (Some(IpAddr::V4(v)), None) = (ip(&n.Address), x.router) {
                    x.router = Some(v);
                }
                g = n.Next;
            }
            let mut d = a.FirstDnsServerAddress;
            while let Some(n) = d.as_ref() {
                // Windows makes these up where there are none.
                x.dns.extend(ip(&n.Address).filter(|i| !i.to_string().starts_with("fec0:")));
                d = n.Next;
            }
            x.given = a.Anonymous2.Flags & IP_ADAPTER_DHCP_ENABLED != 0;
            let id = a.AdapterName.to_string().unwrap_or_default();
            let by_hand = reg_text(HKEY_LOCAL_MACHINE, &format!(r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{id}"), "NameServer");
            x.dns_given = by_hand.is_none_or(|t| t.trim().is_empty());
            out.push(x);
        }
        out.sort_by_key(|a: &Adapter| (a.number != best, a.router.is_none(), a.number));
    }
    out
}

fn netsh(args: &[&str]) -> std::result::Result<(), String> {
    run("netsh.exe", args)
}
/// Needs an administrator.
pub fn set(number: u32, to: Option<Fixed>) -> std::result::Result<(), String> {
    let name = format!("name={number}");
    let Some(f) = to else {
        // It says that it has nothing to do as if that were a mistake.
        return netsh(&["interface", "ipv4", "set", "address", &name, "source=dhcp"]).or_else(|e| if adapters().iter().any(|a| a.number == number && a.given) { Ok(()) } else { Err(e) });
    };
    let (ip, mask) = (format!("address={}", f.ip), format!("mask={}", mask(f.prefix)));
    let router = f.router.map_or("gateway=none".into(), |r| format!("gateway={r}"));
    netsh(&["interface", "ipv4", "set", "address", &name, "source=static", &ip, &mask, &router])
}
/// Needs an administrator. Without any, the network names them.
pub fn set_dns(number: u32, all: &[IpAddr]) -> std::result::Result<(), String> {
    let name = format!("name={number}");
    let one = |kind: &str, of: Vec<String>| {
        let Some((first, rest)) = of.split_first() else { return netsh(&["interface", kind, "set", "dnsservers", &name, "source=dhcp"]) };
        netsh(&["interface", kind, "set", "dnsservers", &name, "source=static", &format!("address={first}"), "validate=no"])?;
        rest.iter().enumerate().try_for_each(|(i, a)| netsh(&["interface", kind, "add", "dnsservers", &name, &format!("address={a}"), &format!("index={}", i + 2), "validate=no"]))
    };
    let of = |v4: bool| all.iter().filter(|a| a.is_ipv4() == v4).map(|a| a.to_string()).collect::<Vec<_>>();
    let (four, six) = (of(true), of(false));
    if all.is_empty() || !four.is_empty() {
        one("ipv4", four)?;
    }
    // An adapter may have none of these addresses at all.
    let late = one("ipv6", six);
    let _ = run("ipconfig.exe", &["/flushdns"]);
    if all.iter().all(|a| a.is_ipv6()) && !all.is_empty() {
        return late;
    }
    Ok(())
}

// ---- The proxy of this user ----

const PARTS: [INTERNET_PER_CONN; 4] = [INTERNET_PER_CONN_FLAGS, INTERNET_PER_CONN_PROXY_SERVER, INTERNET_PER_CONN_PROXY_BYPASS, INTERNET_PER_CONN_AUTOCONFIG_URL];
fn list(o: &mut [INTERNET_PER_CONN_OPTIONW; 4]) -> INTERNET_PER_CONN_OPTION_LISTW {
    INTERNET_PER_CONN_OPTION_LISTW { dwSize: size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32, pszConnection: PWSTR::null(), dwOptionCount: 4, dwOptionError: 0, pOptions: o.as_mut_ptr() }
}
pub fn proxy() -> Proxy {
    let mut o = PARTS.map(|p| INTERNET_PER_CONN_OPTIONW { dwOption: p, ..Default::default() });
    let mut l = list(&mut o);
    let mut n = l.dwSize;
    unsafe {
        if InternetQueryOptionW(None, INTERNET_OPTION_PER_CONNECTION_OPTION, Some(&mut l as *mut _ as _), &mut n).is_err() {
            return Proxy::default();
        }
        let text = |i: usize| {
            let p = o[i].Value.pszValue;
            if p.is_null() {
                return String::new();
            }
            let t = p.to_string().unwrap_or_default();
            let _ = GlobalFree(Some(HGLOBAL(p.0 as _)));
            t
        };
        let flags = o[0].Value.dwValue;
        Proxy { detect: flags & PROXY_TYPE_AUTO_DETECT != 0, use_script: flags & PROXY_TYPE_AUTO_PROXY_URL != 0, on: flags & PROXY_TYPE_PROXY != 0, server: text(1), past: text(2), script: text(3) }
    }
}
pub fn set_proxy(p: &Proxy) -> std::result::Result<(), String> {
    let mut flags = PROXY_TYPE_DIRECT;
    for (on, f) in [(p.detect, PROXY_TYPE_AUTO_DETECT), (p.use_script && !p.script.is_empty(), PROXY_TYPE_AUTO_PROXY_URL), (p.on && !p.server.is_empty(), PROXY_TYPE_PROXY)] {
        flags |= if on { f } else { 0 };
    }
    let mut texts = [&p.server, &p.past, &p.script].map(|t| t.encode_utf16().chain([0]).collect::<Vec<u16>>());
    let mut o = PARTS.map(|p| INTERNET_PER_CONN_OPTIONW { dwOption: p, ..Default::default() });
    o[0].Value.dwValue = flags;
    for (o, t) in o[1..].iter_mut().zip(&mut texts) {
        o.Value.pszValue = PWSTR(t.as_mut_ptr());
    }
    let l = list(&mut o);
    unsafe {
        InternetSetOptionW(None, INTERNET_OPTION_PER_CONNECTION_OPTION, Some(&l as *const _ as _), l.dwSize).map_err(|e| e.message())?;
        // Programs that run take it over.
        let _ = InternetSetOptionW(None, INTERNET_OPTION_SETTINGS_CHANGED, None, 0);
        let _ = InternetSetOptionW(None, INTERNET_OPTION_REFRESH, None, 0);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `cargo test -p smooth-platform real_addresses -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn reads_the_real_addresses() {
        println!("{:#?}\n{:?}", adapters(), proxy());
    }
}
