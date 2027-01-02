//! The address of this computer in its network, and who tells it where the others are.
use std::net::{IpAddr, Ipv4Addr};

/// An address that was set by hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fixed {
    pub ip: Ipv4Addr,
    pub prefix: u8,
    pub router: Option<Ipv4Addr>,
}
/// `255.255.255.0`, `24` or `/24`.
pub fn prefix(s: &str) -> Option<u8> {
    let s = s.trim().trim_start_matches('/');
    let n = match s.parse::<u8>() {
        Ok(n) => n,
        Err(_) => {
            let bits = u32::from(s.parse::<Ipv4Addr>().ok()?);
            (bits.leading_ones() + bits.trailing_zeros() == 32).then(|| bits.leading_ones() as u8)?
        }
    };
    (1..=30).contains(&n).then_some(n)
}
pub fn mask(prefix: u8) -> Ipv4Addr {
    Ipv4Addr::from(u32::MAX.checked_shl(32 - prefix.min(32) as u32).unwrap_or(0))
}
impl Fixed {
    /// What somebody has typed. Says what is wrong with it, as with a wrong one the computer is offline.
    pub fn read(ip: &str, mask_: &str, router: &str) -> Result<Fixed, &'static str> {
        let ip: Ipv4Addr = ip.trim().parse().map_err(|_| "The IP address needs four numbers, such as 192.168.1.20")?;
        let prefix = prefix(mask_).ok_or("The subnet mask looks like 255.255.255.0")?;
        let net = |a: Ipv4Addr| u32::from(a) & u32::from(mask(prefix));
        // The first and the last one of a network are for all of it.
        let host = |a: Ipv4Addr| !a.is_loopback() && !a.is_multicast() && !a.is_unspecified() && u32::from(a) != net(a) && u32::from(a) != net(a) | !u32::from(mask(prefix));
        if !host(ip) {
            return Err("No computer can have this IP address");
        }
        let router = match router.trim() {
            "" => None,
            r => Some(r.parse::<Ipv4Addr>().map_err(|_| "The router needs an address such as 192.168.1.1")?),
        };
        if router.is_some_and(|r| net(r) != net(ip) || r == ip || !host(r)) {
            return Err("The router has to be in the same network, with another address");
        }
        Ok(Fixed { ip, prefix, router })
    }
}

/// Who can be asked for addresses, and where they are.
pub const DNS: [(&str, [&str; 4]); 4] = [
    ("Cloudflare", ["1.1.1.1", "1.0.0.1", "2606:4700:4700::1111", "2606:4700:4700::1001"]),
    ("Google", ["8.8.8.8", "8.8.4.4", "2001:4860:4860::8888", "2001:4860:4860::8844"]),
    ("Quad9, blocks harmful pages", ["9.9.9.9", "149.112.112.112", "2620:fe::fe", "2620:fe::9"]),
    ("AdGuard, blocks ads", ["94.140.14.14", "94.140.15.15", "2a10:50c0::ad1:ff", "2a10:50c0::ad2:ff"]),
];
/// Addresses with commas or spaces between them; `None` if one of them is none.
pub fn servers(s: &str) -> Option<Vec<IpAddr>> {
    let all: Option<Vec<IpAddr>> = s.split([',', ';', ' ']).filter(|p| !p.is_empty()).map(|p| p.parse().ok()).collect();
    all.filter(|a| (1..=6).contains(&a.len()) && !a.iter().any(|a| a.is_unspecified() || a.is_multicast()))
}
/// The name of who is asked now, if it is one of those.
pub fn dns_name(now: &[IpAddr]) -> Option<&'static str> {
    let first = now.iter().find(|a| a.is_ipv4())?.to_string();
    DNS.iter().find(|(_, all)| all[..2].contains(&first.as_str())).map(|d| d.0)
}

/// How programs reach the internet through another computer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proxy {
    /// Ask the network whether there is one.
    pub detect: bool,
    /// The address of a script that tells; kept while it is not used.
    pub script: String,
    pub use_script: bool,
    pub server: String,
    pub on: bool,
    /// What is reached without it, with semicolons between.
    pub past: String,
}
/// `name:port`, without spaces. Who pastes a whole address means what is in it.
pub fn proxy_server(s: &str) -> Option<String> {
    let s = s.trim();
    // One for each protocol, as Windows writes that.
    if s.contains('=') {
        return (!s.contains(' ')).then(|| s.into());
    }
    let s = s.strip_prefix("http://").or(s.strip_prefix("https://")).unwrap_or(s).trim_end_matches('/');
    let (host, port) = s.rsplit_once(':')?;
    let fine = !host.is_empty() && !host.contains(|c: char| c.is_whitespace() || "/@\"".contains(c)) && port.parse::<u16>().is_ok_and(|p| p > 0);
    fine.then(|| s.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_an_address_and_says_what_is_wrong() {
        let f = Fixed::read(" 192.168.2.23 ", "255.255.255.0", "192.168.2.1").unwrap();
        assert_eq!((f.prefix, mask(f.prefix).to_string()), (24, "255.255.255.0".into()));
        assert_eq!(Fixed::read("10.0.0.5", "/8", "").unwrap().router, None);
        for (ip, m, r) in [
            ("192.168.2", "24", ""),
            ("192.168.2.0", "24", ""),
            ("192.168.2.255", "24", ""),
            ("127.0.0.1", "8", ""),
            ("192.168.2.23", "255.0.255.0", ""),
            ("192.168.2.23", "24", "192.168.3.1"),
            ("192.168.2.23", "24", "192.168.2.23"),
            ("192.168.2.23", "24", "x"),
        ] {
            assert!(Fixed::read(ip, m, r).is_err(), "{ip} {m} {r}");
        }
    }
    #[test]
    fn knows_who_is_asked() {
        assert_eq!(servers("1.1.1.1, 1.0.0.1").unwrap().len(), 2);
        assert!(servers("").is_none() && servers("1.1.1").is_none() && servers("0.0.0.0").is_none());
        assert_eq!(dns_name(&servers("2620:fe::fe 9.9.9.9").unwrap()), Some("Quad9, blocks harmful pages"));
        assert_eq!(dns_name(&servers("192.168.1.1").unwrap()), None);
        for (_, all) in DNS {
            assert_eq!(servers(&all.join(",")).unwrap().iter().filter(|a| a.is_ipv4()).count(), 2);
        }
    }
    #[test]
    fn a_proxy_has_a_name_and_a_port() {
        assert_eq!(proxy_server("http://proxy.local:8080/").as_deref(), Some("proxy.local:8080"));
        assert_eq!(proxy_server("http=a:80;https=b:81").as_deref(), Some("http=a:80;https=b:81"));
        for no in ["", "proxy", "proxy:", "proxy:99999", ":80", "me@proxy:80", "a b:80"] {
            assert_eq!(proxy_server(no), None, "{no}");
        }
    }
}
