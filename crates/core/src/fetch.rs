//! Downloads of our own: what one is called, in which parts it comes, how fast that goes, and what a browser hands over.
use crate::downloads::page_ending;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// A piece of the file: from where to where, and how far it has come. Nobody knows the end of a file whose size was not told.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub from: u64,
    pub to: u64,
    pub at: u64,
}
impl Part {
    pub fn done(&self) -> bool {
        self.at >= self.to
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// For others to be done.
    #[default]
    Waits,
    Runs,
    Paused,
    Done,
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Download {
    pub id: u64,
    pub url: String,
    /// The page it was started from.
    pub page: String,
    pub name: String,
    /// What sort of file it is, in the words of the server or the browser.
    pub kind: String,
    pub folder: String,
    pub size: Option<u64>,
    pub parts: Vec<Part>,
    /// Where a torrent is found: its magnet link. Of everything else it is empty.
    pub torrent: String,
    /// There is a program in it, which nobody should start who does not know where it comes from.
    pub programs: bool,
    /// How many send something right now, and whether what is here is being looked at. Only of a torrent, and only for now.
    #[serde(skip)]
    pub others: u32,
    #[serde(skip)]
    pub checks: bool,
    /// What the server calls this version of the file.
    pub tag: String,
    /// The server can begin in the middle, so that nothing is lost by a pause.
    pub again: bool,
    pub state: State,
    /// When it was asked for, and when it was here, in seconds since 1970.
    pub begun: i64,
    pub ended: i64,
}
impl Download {
    pub fn have(&self) -> u64 {
        self.parts.iter().map(|p| p.at - p.from).sum()
    }
    /// From 0 to 1, if that is known.
    pub fn part(&self) -> Option<f32> {
        match (&self.state, self.size) {
            (State::Done, _) => Some(1.0),
            (_, Some(s)) if s > 0 => Some((self.have() as f64 / s as f64).min(1.0) as f32),
            _ => None,
        }
    }
    /// Somebody still waits for it, or has to decide.
    pub fn open(&self) -> bool {
        self.state != State::Done
    }
    /// It goes on by itself.
    pub fn busy(&self) -> bool {
        matches!(self.state, State::Runs | State::Waits)
    }
    pub fn path(&self) -> String {
        format!("{}\\{}", self.folder.trim_end_matches('\\'), self.name)
    }
    /// The file it is in until it is whole.
    pub fn draft(&self) -> String {
        format!("{}.{:x}.smooth", self.path(), self.id)
    }
}

/// How much of some downloads is here, if the size of each is known.
pub fn together<'a>(all: impl Iterator<Item = &'a Download>) -> Option<f32> {
    let (mut have, mut of) = (0, 0);
    for d in all {
        have += d.have();
        of += d.size?;
    }
    (of > 0).then(|| (have as f64 / of as f64).min(1.0) as f32)
}

/// Less than this is not worth a connection of its own.
const LEAST: u64 = 4 << 20;
/// More parts than connections, so that a slow one does not hold up the end.
pub fn split(size: u64, connections: usize) -> Vec<Part> {
    let n = if connections < 2 { 1 } else { (size / LEAST).clamp(1, connections as u64 * 4) };
    (0..n).map(|i| (size * i / n, size * (i + 1) / n)).map(|(from, to)| Part { from, to, at: from }).collect()
}

/// How fast it comes, over the last seconds.
#[derive(Clone, Debug, Default)]
pub struct Pace(VecDeque<(f64, u64)>);
impl Pace {
    /// `now` in seconds, and how much there is by then.
    pub fn add(&mut self, now: f64, have: u64) {
        // It has started over.
        if self.0.back().is_some_and(|l| l.1 > have) {
            self.0.clear();
        }
        self.0.push_back((now, have));
        while self.0.len() > 2 && now - self.0[0].0 > 6.0 {
            self.0.pop_front();
        }
    }
    /// Bytes in a second.
    pub fn speed(&self) -> f64 {
        match (self.0.front(), self.0.back()) {
            (Some(a), Some(b)) if b.0 - a.0 > 0.2 => (b.1 - a.1) as f64 / (b.0 - a.0),
            _ => 0.0,
        }
    }
    /// Seconds until the rest is here.
    pub fn left(&self, rest: u64) -> Option<i64> {
        let s = self.speed();
        (s > 1.0).then(|| (rest as f64 / s).ceil()).filter(|s| *s < 360_000.0).map(|s| s as i64)
    }
}

/// A name Windows takes, which leads nowhere else and is what it looks like.
pub fn safe(name: &str) -> String {
    const TAKEN: [&str; 6] = ["con", "prn", "aux", "nul", "com", "lpt"];
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    // Some letters turn the direction of what follows, so that `exe.gpj` reads as a picture.
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}');
    let s: String = name.chars().filter(|c| !c.is_control() && !turns(*c)).map(|c| if "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let s = s.trim().trim_end_matches(['.', ' ']);
    let (stem, end) = s.rsplit_once('.').filter(|(a, b)| !a.is_empty() && b.chars().count() <= 12).map_or((s, None), |(a, b)| (a, Some(b)));
    let first = s.split('.').next().unwrap_or_default().trim().to_lowercase();
    let taken = TAKEN.iter().enumerate().any(|(n, t)| first == *t && n < 4 || n > 3 && first.strip_prefix(t).is_some_and(|d| d.chars().count() == 1 && !d.chars().all(char::is_alphabetic)));
    let mut stem: String = stem.chars().take(150).collect();
    if taken {
        stem.insert(0, '_');
    }
    match end {
        _ if s.is_empty() => "download".into(),
        Some(e) => format!("{stem}.{e}"),
        None => stem,
    }
}
/// The name with a number, for when there is one like it already.
pub fn numbered(name: &str, n: usize) -> String {
    match name.rsplit_once('.').filter(|(a, _)| !a.is_empty()) {
        // `.tar.gz` belongs together.
        Some((a, b)) => match a.strip_suffix(".tar") {
            Some(a) => format!("{a} ({n}).tar.{b}"),
            None => format!("{a} ({n}).{b}"),
        },
        None => format!("{name} ({n})"),
    }
}
fn decoded(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = b.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|e| e.into_bytes().iter().map(|b| *b as char).collect())
}
/// What the server wants it to be called, from `Content-Disposition`.
fn disposition(h: &str) -> Option<String> {
    let (mut plain, mut better) = (None, None);
    let (mut rest, mut quoted, mut all, mut piece) = (h.chars().peekable(), false, vec![], String::new());
    while let Some(c) = rest.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' if quoted => piece.extend(rest.next()),
            ';' if !quoted => all.push(std::mem::take(&mut piece)),
            c => piece.push(c),
        }
    }
    all.push(piece);
    for p in all {
        let Some((k, v)) = p.split_once('=') else { continue };
        match k.trim().to_lowercase().as_str() {
            "filename*" => better = v.splitn(3, '\'').nth(2).map(decoded),
            "filename" => plain = Some(decoded(v.trim())),
            _ => {}
        }
    }
    better.or(plain).filter(|n| !n.trim().is_empty())
}
/// The last piece of the path of an address.
fn last(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |u| u.1);
    let path = rest.split(['?', '#']).next().unwrap_or_default();
    path.split_once('/').map_or("", |p| p.1).rsplit('/').next().unwrap_or_default()
}
/// What a download is called. `told`: how the browser would have called it.
pub fn name(told: &str, header: Option<&str>, url: &str, kind: &str) -> String {
    let n = Some(told.to_string()).filter(|t| !t.trim().is_empty()).or_else(|| header.and_then(disposition)).unwrap_or_else(|| decoded(last(url)));
    let mut n = safe(&n);
    if !n.contains('.') {
        let end = match kind.split(';').next().unwrap_or_default().trim().to_lowercase().as_str() {
            "application/pdf" => "pdf",
            "application/zip" | "application/x-zip-compressed" => "zip",
            "application/x-7z-compressed" => "7z",
            "application/vnd.rar" | "application/x-rar-compressed" => "rar",
            "application/x-msdownload" | "application/vnd.microsoft.portable-executable" => "exe",
            "application/json" => "json",
            "image/jpeg" => "jpg",
            "image/png" => "png",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "video/mp4" => "mp4",
            "video/webm" => "webm",
            "audio/mpeg" => "mp3",
            "text/plain" => "txt",
            "text/csv" => "csv",
            _ => "",
        };
        if !end.is_empty() {
            n = format!("{n}.{end}");
        }
    }
    n
}
/// Whether an address looks like that of a file, and not of a page.
pub fn is_file(url: &str) -> bool {
    let (web, last) = (url.starts_with("http://") || url.starts_with("https://"), decoded(last(url)));
    web && last.rsplit_once('.').is_some_and(|(a, e)| !a.is_empty() && (1..=8).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()) && !page_ending(e))
}

/// What a browser hands over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offer {
    pub url: String,
    pub name: String,
    pub page: String,
    /// What the browser would send along, so that it is let in where the user is signed in. Never written down.
    pub cookies: String,
    pub agent: String,
    pub size: Option<u64>,
    pub kind: String,
}
impl Offer {
    /// `None` if it is nothing for us. All of it comes from outside.
    pub fn read(v: &serde_json::Value) -> Option<Offer> {
        // A line of its own would be another header.
        let text = |k: &str| v[k].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).collect::<String>();
        let url = text("url");
        let web = |u: &str| u.starts_with("https://") || u.starts_with("http://");
        (web(&url) && url.len() < 16_000).then(|| Offer {
            name: text("name"),
            page: Some(text("page")).filter(|p| web(p)).unwrap_or_default(),
            cookies: text("cookies"),
            agent: text("agent"),
            size: v["size"].as_u64().filter(|s| *s > 0),
            kind: text("mime"),
            url,
        })
    }
    /// Whether this answer is what the browser was about to get. A page in place of a file asks to sign in, or says that it is late.
    pub fn fits(&self, kind: &str, size: Option<u64>) -> bool {
        let page = |k: &str| k.trim().to_lowercase().starts_with("text/html");
        (!page(kind) || page(&self.kind) || self.kind.is_empty() && !self.name.is_empty() && self.name.to_lowercase().contains(".htm")) && self.size.zip(size).is_none_or(|(a, b)| a == b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_what_they_look_like() {
        for (from, to) in [
            ("report.pdf", "report.pdf"),
            (r"..\..\Start Menu\evil.exe", "evil.exe"),
            ("/etc/passwd", "passwd"),
            ("a:b?.txt", "a_b_.txt"),
            ("file.txt:hidden.exe", "file.txt_hidden.exe"),
            ("photo\u{202e}gpj.exe", "photogpj.exe"),
            ("name. . .", "name"),
            ("NUL.txt", "_NUL.txt"),
            ("com1", "_com1"),
            ("common.zip", "common.zip"),
            ("console.log", "console.log"),
            ("", "download"),
            ("...", "download"),
            (".env", ".env"),
        ] {
            assert_eq!(safe(from), to, "{from:?}");
        }
        let long = safe(&format!("{}.zip", "ä".repeat(400)));
        assert!(long.ends_with(".zip") && long.chars().count() < 160);
    }
    #[test]
    fn the_server_says_what_it_is_called() {
        let n = |h: &str| name("", Some(h), "https://a.b/get?id=7", "");
        assert_eq!(n("attachment; filename=\"a; b.zip\""), "a; b.zip");
        assert_eq!(n("attachment; filename=plain.zip; filename*=UTF-8''%C5%BC%C3%B3%C5%82w.zip"), "żółw.zip");
        assert_eq!(n("attachment; filename=\"../../x.exe\""), "x.exe");
        assert_eq!(n("inline"), "get");
        assert_eq!(name("", None, "https://a.b/files/My%20File.tar.gz?x=1#y", ""), "My File.tar.gz");
        assert_eq!(name("", None, "https://a.b/", "application/pdf; charset=x"), "download.pdf");
        assert_eq!(name("mine.iso", Some("attachment; filename=other.iso"), "https://a.b/", ""), "mine.iso");
        assert_eq!((numbered("a.zip", 2), numbered("a.tar.gz", 3), numbered("a", 2)), ("a (2).zip".into(), "a (3).tar.gz".into(), "a (2)".into()));
    }
    #[test]
    fn the_parts_are_the_whole() {
        for size in [0, 1, LEAST, 3 * LEAST + 7, 10 << 30] {
            for n in [1, 4, 8] {
                let p = split(size, n);
                assert!(p[0].from == 0 && p.last().unwrap().to == size && p.windows(2).all(|w| w[0].to == w[1].from), "{size} {n}");
                assert!(p.len() <= 4 * n && p.iter().all(|p| p.at == p.from));
            }
        }
        assert_eq!((split(10 << 30, 1).len(), split(1000, 8).len(), split(10 << 30, 8).len()), (1, 1, 32));
    }
    #[test]
    fn how_far_it_is() {
        let d = |size, at| Download { size, parts: vec![Part { from: 0, to: 50, at }, Part { from: 50, to: 100, at: 50 }], ..Default::default() };
        assert_eq!((d(Some(100), 50).part(), d(None, 50).part(), d(Some(0), 0).part()), (Some(0.5), None, None));
        assert_eq!(together([d(Some(100), 50), d(Some(300), 50)].iter()), Some(0.25));
        assert_eq!(together([d(Some(100), 50), d(None, 50)].iter()), None);
        assert_eq!(together([].iter()), None);
    }
    #[test]
    fn the_pace_is_that_of_the_last_seconds() {
        let mut p = Pace::default();
        assert_eq!((p.speed(), p.left(5)), (0.0, None));
        (0..10).for_each(|i| p.add(i as f64, i * 1000));
        (1..=8).for_each(|i| p.add(9.0 + i as f64, 9000 + i * 100));
        assert_eq!((p.speed().round(), p.left(1000)), (100.0, Some(10)));
        p.add(18.0, 0);
        assert_eq!(p.speed(), 0.0, "it has started over");
    }
    #[test]
    fn files_are_told_from_pages() {
        for yes in ["https://a.b/x.zip", "http://a.b/v1.2/setup.exe?token=1", "https://a.b/My%20Film.mp4"] {
            assert!(is_file(yes), "{yes}");
        }
        for no in ["https://example.com", "https://a.b/", "https://a.b/index.html", "https://a.b/x.php?f=a.zip", "https://a.b/user/v1.2/", "ftp://a.b/x.zip", "file:///c:/x.zip", "x.zip"] {
            assert!(!is_file(no), "{no}");
        }
    }
    #[test]
    fn a_browser_cannot_slip_anything_in() {
        let v = serde_json::json!({ "url": "https://a.b/x", "cookies": "a=1\r\nHost: evil", "page": "javascript:x", "size": 0, "name": 7 });
        let o = Offer::read(&v).unwrap();
        assert_eq!((o.cookies.as_str(), o.page.as_str(), o.size, o.name.as_str()), ("a=1Host: evil", "", None, ""));
        for no in ["file:///c:/secret", "blob:https://a.b/1", "data:text/plain,x", ""] {
            assert_eq!(Offer::read(&serde_json::json!({ "url": no })), None);
        }
        assert_eq!(Offer::read(&serde_json::Value::Null), None);
    }
    #[test]
    fn a_page_is_not_the_file() {
        let o = Offer { kind: "application/zip".into(), size: Some(10), ..Default::default() };
        assert!(o.fits("application/octet-stream", Some(10)) && o.fits("application/zip", None));
        assert!(!o.fits("text/html; charset=utf-8", None) && !o.fits("application/zip", Some(11)));
        assert!(Offer { kind: "text/html".into(), ..Default::default() }.fits("text/html", None));
        assert!(!Offer::default().fits("text/html", None));
    }
    #[test]
    fn what_was_written_down_is_read_again() {
        let d = Download { id: 3, state: State::Failed("x".into()), parts: split(100, 1), size: Some(100), ..Default::default() };
        assert_eq!(serde_json::from_str::<Download>(&serde_json::to_string(&d).unwrap()).unwrap(), d);
        assert_eq!(serde_json::from_str::<Download>("{}").unwrap(), Download::default());
    }
}
