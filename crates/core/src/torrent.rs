//! What is in a torrent and in a magnet link. Anybody can make one, so only what is needed is taken out of it, and only names that lead
//! nowhere else. Fetching it is done elsewhere.
use crate::downloads::starts_something;
use crate::fetch::{numbered, safe};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::IpAddr;

/// More than this is no torrent, but somebody who wants the memory.
pub const LIMIT: usize = 32 << 20;
const MOST_FILES: usize = 50_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Torrent {
    pub name: String,
    pub size: u64,
    /// Where each of its files goes, seen from where the whole goes, and how big it is. `None`: only there to fill up. One file alone
    /// has an empty path: it is the whole.
    pub files: Vec<(Option<String>, u64)>,
    /// It is a folder.
    pub folder: bool,
    /// The same torrent, without what we have no use for.
    pub bytes: Vec<u8>,
}
impl Torrent {
    pub fn programs(&self) -> bool {
        starts_something(&self.name) && !self.folder || self.files.iter().any(|f| f.0.as_deref().is_some_and(starts_something))
    }
}

/// What the process that fetches torrents is asked for, one a line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Order {
    /// Find out from others what is behind this link.
    Find(String),
    Fetch {
        /// In hexadecimal digits.
        torrent: String,
        files: Vec<Option<String>>,
        sizes: Vec<u64>,
        /// Others get some of it meanwhile.
        share: bool,
        /// Whom to ask first. Only for trying it out.
        #[serde(default)]
        peers: Vec<std::net::SocketAddr>,
    },
}
/// And what it says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Told {
    Found(String),
    At { have: u64, others: u32, checks: bool },
    Done,
    Failed(String),
}

macro_rules! lines {
    ($($t:ty),*) => {$(impl $t {
        pub fn line(&self) -> String {
            serde_json::to_string(self).unwrap_or_default()
        }
        pub fn read(l: &str) -> Option<Self> {
            serde_json::from_str(l).ok()
        }
    })*};
}
lines!(Order, Told);

pub fn hex(b: &[u8]) -> String {
    b.iter().flat_map(|b| [b >> 4, b & 15]).map(|d| char::from_digit(d as u32, 16).unwrap_or('0')).collect()
}
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    s.as_bytes().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).ok().filter(|c| c.len() == 2 && !c.starts_with('+'))?, 16).ok()).collect()
}

/// A value of the format torrents are written in. Each points at where it was read.
enum Item<'a> {
    Number(i64),
    Text(&'a [u8]),
    List(Vec<Item<'a>>),
    Dict(Vec<(&'a [u8], Item<'a>, &'a [u8])>),
}
impl<'a> Item<'a> {
    fn get(&self, key: &str) -> Option<&Item<'a>> {
        let Item::Dict(all) = self else { return None };
        all.iter().find(|e| e.0 == key.as_bytes()).map(|e| &e.1)
    }
    fn text(&self) -> Option<&'a [u8]> {
        if let Item::Text(t) = self {
            Some(t)
        } else {
            None
        }
    }
    fn number(&self) -> Option<u64> {
        if let Item::Number(n) = self {
            (*n).try_into().ok()
        } else {
            None
        }
    }
    fn list(&self) -> Option<&[Item<'a>]> {
        if let Item::List(l) = self {
            Some(l)
        } else {
            None
        }
    }
}
/// Reads one value at `at`, and says where it ends.
fn item<'a>(b: &'a [u8], at: &mut usize, deep: u32) -> Option<Item<'a>> {
    if deep > 12 {
        return None;
    }
    let until = |at: &mut usize, end: u8| {
        let n = b[*at..].iter().take(21).position(|c| *c == end)?;
        let s = std::str::from_utf8(&b[*at..*at + n]).ok()?;
        *at += n + 1;
        Some(s)
    };
    match *b.get(*at)? {
        b'i' => {
            *at += 1;
            until(at, b'e')?.parse().ok().map(Item::Number)
        }
        b'0'..=b'9' => {
            let n: usize = until(at, b':')?.parse().ok()?;
            let t = b.get(*at..at.checked_add(n)?)?;
            *at += n;
            Some(Item::Text(t))
        }
        b'l' => {
            *at += 1;
            let mut v = vec![];
            while *b.get(*at)? != b'e' {
                v.push(item(b, at, deep + 1)?);
            }
            *at += 1;
            Some(Item::List(v))
        }
        b'd' => {
            *at += 1;
            let mut v = vec![];
            while *b.get(*at)? != b'e' {
                let Item::Text(k) = item(b, at, deep + 1)? else { return None };
                let from = *at;
                let value = item(b, at, deep + 1)?;
                v.push((k, value, &b[from..*at]));
            }
            *at += 1;
            Some(Item::Dict(v))
        }
        _ => None,
    }
}

pub fn read(b: &[u8]) -> Result<Torrent, String> {
    let no = || "This is not a torrent".to_string();
    if b.len() > LIMIT {
        return Err(no());
    }
    let all = item(b, &mut 0, 0).ok_or_else(no)?;
    let Item::Dict(top) = &all else { return Err(no()) };
    let (_, info, raw) = top.iter().find(|e| e.0 == b"info").ok_or_else(no)?;
    if info.get("pieces").is_none() {
        return Err("Torrents of this new kind are not supported".into());
    }
    let text = |i: Option<&Item>| i.and_then(|i| i.text()).map(|t| String::from_utf8_lossy(t).into_owned());
    let name = safe(&text(info.get("name.utf-8").or_else(|| info.get("name"))).unwrap_or_default());
    let mut files = vec![];
    let folder = info.get("files").is_some();
    if let Some(l) = info.get("files") {
        let l = l.list().filter(|l| !l.is_empty() && l.len() <= MOST_FILES).ok_or_else(no)?;
        // Windows takes `A` for `a`.
        let (mut taken, mut folders) = (HashSet::new(), HashSet::new());
        for f in l {
            let size = f.get("length").and_then(Item::number).ok_or_else(no)?;
            if f.get("attr").and_then(Item::text).is_some_and(|a| a.contains(&b'p')) {
                files.push((None, size));
                continue;
            }
            let path = f.get("path.utf-8").or_else(|| f.get("path")).and_then(Item::list).filter(|p| !p.is_empty() && p.len() < 30).ok_or_else(no)?;
            let mut path: Vec<String> = path.iter().map(|p| text(Some(p)).map(|p| safe(&p))).collect::<Option<_>>().ok_or_else(no)?;
            let last = path.pop().unwrap_or_default();
            let mut at = String::new();
            for p in &path {
                at += p;
                folders.insert(at.to_lowercase());
                if taken.contains(&at.to_lowercase()) {
                    return Err("The names in this torrent contradict each other".into());
                }
                at.push('\\');
            }
            let free = (1..1000).map(|n| at.clone() + &if n == 1 { last.clone() } else { numbered(&last, n) }).find(|p| !folders.contains(&p.to_lowercase()) && !taken.contains(&p.to_lowercase()));
            let p = free.ok_or_else(no)?;
            taken.insert(p.to_lowercase());
            files.push((Some(p), size));
        }
    } else {
        files.push((Some(String::new()), info.get("length").and_then(Item::number).ok_or_else(no)?));
    }
    let size = files.iter().try_fold(0u64, |a, f| a.checked_add(f.1)).filter(|s| *s < 1 << 50).ok_or_else(no)?;
    let many = all.get("announce-list").and_then(Item::list).unwrap_or_default().iter().filter_map(Item::list).flatten();
    let mut servers: Vec<String> = vec![];
    for t in all.get("announce").into_iter().chain(many).filter_map(|t| text(Some(t))) {
        if server(&t) && !servers.contains(&t) && servers.len() < 50 {
            servers.push(t);
        }
    }
    let mut bytes = b"d".to_vec();
    if let Some(first) = servers.first() {
        bytes.extend(format!("8:announce{}:{first}13:announce-listl", first.len()).bytes());
        servers.iter().for_each(|s| bytes.extend(format!("l{}:{s}e", s.len()).bytes()));
        bytes.push(b'e');
    }
    bytes.extend_from_slice(b"4:info");
    bytes.extend_from_slice(raw);
    bytes.push(b'e');
    Ok(Torrent { name, size, files, folder, bytes })
}

/// Whether an address may be asked who else has it. One in the house is not: it would be somebody outside who makes us knock there.
fn server(url: &str) -> bool {
    let Some((kind, rest)) = url.split_once("://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    let host = host.trim_end_matches('.').to_lowercase();
    let outside = match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(a)) => {
            !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_unspecified() || a.is_broadcast() || a.is_multicast() || a.octets()[0] == 100 && a.octets()[1] & 0xc0 == 64)
        }
        // Of these only what is given out to everybody.
        Ok(IpAddr::V6(a)) => a.segments()[0] & 0xe000 == 0x2000,
        // `2130706433` and `0x7f.1` are addresses, too, for some.
        Err(_) => {
            host.contains('.')
                && host.rsplit('.').next().is_some_and(|e| e.chars().all(|c| c.is_ascii_alphabetic() || c == '-') || e.starts_with("xn--"))
                && ![".local", ".localhost", ".lan", ".home", ".internal", ".intranet", ".arpa"].iter().any(|e| host.ends_with(e))
        }
    };
    matches!(kind.to_lowercase().as_str(), "udp" | "http" | "https") && outside && !url.chars().any(|c| c.is_control() || c == ' ')
}

#[derive(Clone, Debug, PartialEq)]
pub struct Magnet {
    /// By this it is known, in 40 digits.
    pub hash: String,
    pub name: String,
    /// The same link with only what is needed.
    pub link: String,
}
pub fn magnet(link: &str) -> Option<Magnet> {
    let rest = link.trim().get(..8).filter(|s| s.eq_ignore_ascii_case("magnet:?")).and_then(|_| link.trim().get(8..)).filter(|r| r.len() < 32_000)?;
    let (mut hash, mut name, mut servers) = (None, String::new(), vec![]);
    for (k, v) in rest.split('&').filter_map(|p| p.split_once('=')) {
        let v = decoded(v);
        match k.to_lowercase().split('.').next().unwrap_or_default() {
            "xt" => hash = hash.or_else(|| v.to_lowercase().strip_prefix("urn:btih:").and_then(digits)),
            "dn" if name.is_empty() => name = v.replace('+', " "),
            "tr" if server(&v) && servers.len() < 50 => servers.push(v),
            _ => {}
        }
    }
    let hash = hash?;
    let link = format!("magnet:?xt=urn:btih:{hash}{}", servers.iter().map(|s| format!("&tr={}", encoded(s))).collect::<String>());
    Some(Magnet { name: if name.trim().is_empty() { String::new() } else { safe(&name) }, hash, link })
}
/// The hash in the one way it is written or the other.
fn digits(s: &str) -> Option<String> {
    match s.len() {
        40 => unhex(s).map(|b| hex(&b)),
        32 => {
            let (mut out, mut bits, mut n) = (vec![], 0u32, 0);
            for c in s.bytes() {
                let d = b"abcdefghijklmnopqrstuvwxyz234567".iter().position(|x| *x == c)? as u32;
                (bits, n) = (bits << 5 | d, n + 5);
                if n >= 8 {
                    n -= 8;
                    out.push((bits >> n) as u8);
                }
            }
            Some(hex(&out))
        }
        _ => None,
    }
}
fn decoded(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let c = b.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| unhex(std::str::from_utf8(h).ok()?)).map(|v| v[0]);
        out.push(c.unwrap_or(b[i]));
        i += if c.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}
fn encoded(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(s: &str) -> String {
        format!("{}:{s}", s.len())
    }
    fn many(files: &[(&[&str], u64)]) -> Vec<u8> {
        let f: String = files.iter().map(|(p, n)| format!("d6:lengthi{n}e4:pathl{}ee", p.iter().map(|p| t(p)).collect::<String>())).collect();
        format!("d8:announce{}4:infod5:filesl{f}e4:name{}12:piece lengthi16384e6:pieces0:ee", t("http://a.example/announce"), t("All of it")).into_bytes()
    }
    fn paths(files: &[(&[&str], u64)]) -> Vec<String> {
        read(&many(files)).unwrap().files.into_iter().filter_map(|f| f.0).collect()
    }
    #[test]
    fn one_file_and_many() {
        let b = format!("d8:announce{}3:badi1e4:infod6:lengthi7e4:name{}12:piece lengthi16384e6:pieces0:ee", t("udp://a.example:1/announce"), t("a.iso"));
        let r = read(b.as_bytes()).unwrap();
        assert_eq!((r.name.as_str(), r.size, r.folder, r.files.clone()), ("a.iso", 7, false, vec![(Some(String::new()), 7)]));
        assert!(r.programs() && !r.bytes.windows(5).any(|w| w == b"3:bad"));
        assert_eq!(read(&r.bytes).unwrap(), r, "what is left is a torrent");
        let r = read(&many(&[(&["a", "b.txt"], 3), (&["c.mkv"], 4)])).unwrap();
        assert_eq!((r.size, r.folder, r.programs()), (7, true, false));
        assert_eq!(r.files, [(Some("a\\b.txt".into()), 3), (Some("c.mkv".into()), 4)]);
        assert!(read(&many(&[(&["a", "run.exe"], 3)])).unwrap().programs());
    }
    #[test]
    fn no_name_leads_out() {
        assert_eq!(paths(&[(&["..", "..", "x.txt"], 1)]), [r"download\download\x.txt"]);
        assert_eq!(paths(&[(&[r"C:\Windows", "a:b"], 1)]), [r"Windows\a_b"]);
        assert_eq!(paths(&[(&["/etc/passwd"], 1), (&["NUL"], 1), (&[r"\\host\share"], 1)]), ["passwd", "_NUL", "share"]);
        assert_eq!(paths(&[(&["A.txt"], 1), (&["a.txt"], 1)]), ["A.txt", "a (2).txt"]);
        assert!(read(&many(&[(&["a"], 1), (&["a", "b"], 1)])).is_err());
        assert_eq!(paths(&[(&["a", "b"], 1), (&["a"], 1)]), [r"a\b", "a (2)"]);
    }
    #[test]
    fn nonsense_is_turned_away() {
        let deep = "l".repeat(100_000);
        let big = format!("d4:infod6:lengthi{}e4:name1:a6:pieces0:ee", i64::MAX);
        for b in ["", "d", "i5e", "d4:infoe", "d4:info3:abce", "99999999999:a", "d4:infod6:lengthi-5e4:name1:a6:pieces0:ee", "18446744073709551615:a", &deep, &big] {
            assert!(read(b.as_bytes()).is_err(), "{}", &b[..b.len().min(40)]);
        }
        assert!(read(b"d4:infod4:name1:a12:meta versioni2eee").unwrap_err().contains("new kind"));
        let whole = many(&[(&["a"], 1)]);
        (0..whole.len()).for_each(|n| assert!(read(&whole[..n]).is_err()));
    }
    #[test]
    fn nobody_makes_us_knock_at_home() {
        for yes in ["udp://tracker.example.org:1337/announce", "https://t.example/a?key=1", "http://8.8.8.8/announce", "udp://[2606:4700::1]:80"] {
            assert!(server(yes), "{yes}");
        }
        for no in [
            "http://192.168.1.1/reboot",
            "http://10.0.0.1/",
            "http://127.0.0.1:8080/",
            "http://localhost/",
            "http://router/",
            "http://nas.local/",
            "http://[::1]/",
            "http://[fe80::1]/",
            "http://[::ffff:192.168.0.1]/",
            "http://2130706433/",
            "http://0x7f.0x1/",
            "http://127.1/",
            "http://a.example@192.168.0.1/",
            "file://a.example/x",
            "http://169.254.169.254/",
            "http://a.example/a b",
        ] {
            assert!(!server(no), "{no}");
        }
    }
    #[test]
    fn a_link_keeps_only_what_is_needed() {
        let h = "a1dfefec1a9dd7fa8a041ebeeea271db55126d2f";
        let m =
            magnet(&format!("MAGNET:?xt=urn:btih:{}&dn=My+%2e%2e%2fFilm.mkv&tr=udp%3A%2F%2Fa.example%3A1%2Fx&tr=http://192.168.1.1/&x.pe=10.0.0.1:1&ws=http://b.example", h.to_uppercase())).unwrap();
        assert_eq!((m.hash.as_str(), m.name.as_str()), (h, "Film.mkv"));
        assert_eq!(m.link, format!("magnet:?xt=urn:btih:{h}&tr=udp%3A%2F%2Fa.example%3A1%2Fx"));
        assert_eq!(magnet(&m.link).unwrap().link, m.link);
        assert_eq!(magnet("magnet:?xt=urn:btih:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAB").unwrap().hash, format!("{}1", "0".repeat(39)));
        for no in ["magnet:?dn=x", "magnet:?xt=urn:btih:xyz", "magnet:?xt=urn:btmh:1220aa", "https://a.b", "", "ż"] {
            assert_eq!(magnet(no), None, "{no}");
        }
    }
    #[test]
    fn digits_there_and_back() {
        assert_eq!(unhex(&hex(&[0, 255, 16])), Some(vec![0, 255, 16]));
        assert!(["abc", "zz", "+1", "żż"].iter().all(|s| unhex(s).is_none()));
    }
}
