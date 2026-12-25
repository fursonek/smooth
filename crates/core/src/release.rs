//! New versions: what GitHub says about the newest one, and what is remembered from one run to the next.
//!
//! Three channels. Stable is tagged releases. Canary is a prerelease the author publishes on purpose,
//! tagged `v0.5.0-canary.1`. Nightly is a build of the newest code, published every day under the one
//! rolling `nightly` tag, so its name carries the day and the commit it was built from.
use crate::config::Channel;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Where releases come from.
pub const REPO: &str = "fursonek/smooth";
/// The file of a release that is the program.
const FILE: &str = "smooth.exe";
/// Nothing this program has a reason to be bigger than.
pub const LARGEST: u64 = 64 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);
impl Version {
    /// `0.2.0`, also with a `v` in front. A beta has more after that and is not for everybody, so it is none.
    pub fn parse(s: &str) -> Option<Version> {
        let mut n = s.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit())));
        let v = Version(n.next()??, n.next()??, n.next()??);
        n.next().is_none().then_some(v)
    }
    /// The one that is running.
    pub fn own() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Which sort of build this is, beside its version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Stable,
    /// The number in `0.5.0-canary.1`.
    Canary(u32),
    /// When it was built and from what: `2026-12-25 21:30 abc1234`, in UTC. The words sort in time order.
    Nightly(String),
}

/// One build of the program: a version, and which sort it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    pub version: Version,
    pub kind: Kind,
}
impl Build {
    pub fn stable(version: Version) -> Build {
        Build { version, kind: Kind::Stable }
    }
    /// A release tag: `v0.5.0`, or `v0.5.0-canary.1`. Anything else after the version is none.
    pub fn parse_tag(s: &str) -> Option<Build> {
        let s = s.trim().trim_start_matches('v');
        match s.split_once("-canary.") {
            Some((v, n)) => {
                let n = n.bytes().all(|b| b.is_ascii_digit()).then(|| n.parse::<u32>().ok()).flatten().filter(|n| *n > 0)?;
                Some(Build { version: Version::parse(v)?, kind: Kind::Canary(n) })
            }
            None => Some(Build::stable(Version::parse(s)?)),
        }
    }
    /// The build that is running. The workflows stamp canary and nightly builds through `SMOOTH_BUILD`;
    /// a build without the stamp is a stable one, whatever it was built from.
    pub fn own() -> Build {
        Build { version: Version::own(), kind: kind_of(option_env!("SMOOTH_BUILD")) }
    }
    /// Where it stands among builds of one version: canaries first, then the nightly of that version,
    /// then the release itself, which is the same code with the testing done.
    fn rank(&self) -> u32 {
        match self.kind {
            Kind::Canary(n) => n,
            Kind::Nightly(_) => u32::MAX - 1,
            Kind::Stable => u32::MAX,
        }
    }
    fn key(&self) -> (Version, u32) {
        (self.version, self.rank())
    }
}
/// What a workflow stamp says: `canary.1`, or `nightly 2026-12-25 21:30 abc1234`.
/// Anything else, including no stamp at all, is a stable build.
fn kind_of(stamp_env: Option<&str>) -> Kind {
    match stamp_env {
        Some(s) if s.starts_with("canary.") => s[7..].parse::<u32>().ok().filter(|n| *n > 0).map_or(Kind::Stable, Kind::Canary),
        Some(s) => s.strip_prefix("nightly ").filter(|t| stamp(t)).map_or(Kind::Stable, |t| Kind::Nightly(t.into())),
        None => Kind::Stable,
    }
}
/// `2026-12-25 21:30 abc1234`, the shape the nightly workflow stamps.
fn stamp(s: &str) -> bool {
    let mut p = s.split(' ');
    let (Some(day), Some(time), Some(sha), None) = (p.next(), p.next(), p.next(), p.next()) else { return false };
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let day = day.split('-').collect::<Vec<_>>();
    day.len() == 3
        && digits(day[0], 4)
        && digits(day[1], 2)
        && digits(day[2], 2)
        && time.split_once(':').is_some_and(|(h, m)| digits(h, 2) && digits(m, 2))
        && (7..=40).contains(&sha.len())
        && sha.bytes().all(|b| b.is_ascii_hexdigit())
}
impl fmt::Display for Build {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.kind {
            Kind::Stable => write!(f, "{}", self.version),
            Kind::Canary(n) => write!(f, "{}-canary.{n}", self.version),
            Kind::Nightly(t) => write!(f, "{} (nightly {t})", self.version),
        }
    }
}

/// Whether the build a channel found should be offered to the one that is running.
///
/// A calmer channel always wins over the build in hand: a nightly or canary build that asks Stable is
/// offered the newest stable even when that is formally older, and a nightly build that asks Canary is
/// offered the newest canary or stable. Without that, switching back would change nothing. Nightly stays
/// purely nightly: a stable release is built from code the nightly already has, or the next nightly has
/// it within a day, so offering it would only bounce the user off the channel they chose.
pub fn offered(channel: Channel, own: &Build, found: &Release) -> bool {
    let b = &found.build;
    match channel {
        Channel::Stable => b.kind == Kind::Stable && (own.kind != Kind::Stable || b.version > own.version),
        Channel::Canary => matches!(b.kind, Kind::Stable | Kind::Canary(_)) && (matches!(own.kind, Kind::Nightly(_)) || b.key() > own.key()),
        Channel::Nightly => match (&b.kind, &own.kind) {
            (Kind::Nightly(new), Kind::Nightly(mine)) => new > mine,
            (Kind::Nightly(_), _) => true,
            _ => false,
        },
    }
}

/// The words a bug report wants: which build, on which channel, on what computer.
/// A fact that could not be read is left out rather than guessed.
pub fn report(build: &Build, channel: Channel, windows: Option<&str>, cpu: Option<&str>, gpu: Option<&str>) -> String {
    let name = match channel {
        Channel::Stable => "Stable",
        Channel::Canary => "Canary",
        Channel::Nightly => "Nightly",
    };
    let mut lines = vec![format!("Smooth {build}"), format!("Channel: {name}")];
    for (label, value) in [("", windows), ("CPU: ", cpu), ("GPU: ", gpu)] {
        if let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) {
            lines.push(format!("{label}{v}"));
        }
    }
    lines.join("\n")
}

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Head(String),
    Item(String),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub build: Build,
    pub notes: Vec<Note>,
    /// Where the program can be fetched, and the same for somebody who has signed in.
    pub url: String,
    pub api: String,
    pub size: u64,
    /// SHA-256 in small hexadecimal letters.
    pub sum: String,
    pub page: String,
}

/// The answer for one release: `/releases/latest`, or `/releases/tags/nightly` on the Nightly channel.
/// A release that lacks anything needed to check the file is none, and so is one the channel may not see.
pub fn read(json: &str, channel: Channel) -> Option<Release> {
    one(&serde_json::from_str(json).ok()?, channel)
}

/// The answer of `/releases`, for the Canary channel, which may see stable releases and canaries alike.
/// The newest of those wins. Drafts and the nightly tag are not its to see.
pub fn read_list(json: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    v.as_array()?.iter().filter_map(|r| one(r, Channel::Canary)).max_by_key(|r| r.build.key())
}

fn one(v: &Value, channel: Channel) -> Option<Release> {
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    if flag("draft") {
        return None;
    }
    let tag = text(v, "tag_name");
    let build = match channel {
        // The newest stable, and nothing with a suffix after its version.
        Channel::Stable => Build::parse_tag(&tag).filter(|b| b.kind == Kind::Stable && !flag("prerelease"))?,
        // A stable release or a canary, each marked the way it should be.
        Channel::Canary => Build::parse_tag(&tag).filter(|b| match b.kind {
            Kind::Stable => !flag("prerelease"),
            Kind::Canary(_) => flag("prerelease"),
            Kind::Nightly(_) => false,
        })?,
        // The one rolling prerelease. Its name is its identity, as `--version` prints it,
        // because the tag never changes and the version alone does not say which night it is.
        Channel::Nightly => {
            if tag != "nightly" || !flag("prerelease") {
                return None;
            }
            let name = text(v, "name");
            let (version, rest) = name.strip_prefix("Smooth ")?.split_once(" (nightly ")?;
            let t = rest.strip_suffix(')').filter(|t| stamp(t))?;
            Build { version: Version::parse(version)?, kind: Kind::Nightly(t.into()) }
        }
    };
    let file = v.get("assets")?.as_array()?.iter().find(|a| text(a, "name") == FILE)?;
    let digest = text(file, "digest").to_lowercase();
    let r = Release {
        build,
        notes: notes(&text(v, "body")),
        url: text(file, "browser_download_url"),
        api: text(file, "url"),
        size: file.get("size")?.as_u64()?,
        sum: digest.strip_prefix("sha256:")?.into(),
        page: text(v, "html_url"),
    };
    let ours = r.url.starts_with(&format!("https://github.com/{REPO}/releases/download/"))
        && r.api.starts_with(&format!("https://api.github.com/repos/{REPO}/releases/assets/"))
        && r.page.starts_with(&format!("https://github.com/{REPO}/releases/"));
    let whole = r.sum.len() == 64 && r.sum.bytes().all(|b| b.is_ascii_hexdigit()) && (1..=LARGEST).contains(&r.size);
    (ours && whole).then_some(r)
}

/// The Markdown of a release as plain lines.
fn notes(md: &str) -> Vec<Note> {
    let mut v: Vec<Note> = vec![];
    // Whether the next line still belongs to the last one.
    let mut on = false;
    for l in md.lines().map(str::trim) {
        if l.is_empty() || l.starts_with("<!--") {
            on = false;
        } else if l.starts_with('#') {
            v.push(Note::Head(plain(l.trim_start_matches('#'))));
            on = false;
        } else if let Some(t) = l.strip_prefix("- ").or(l.strip_prefix("* ")) {
            v.push(Note::Item(plain(t)));
            on = true;
        } else if let (true, Some(Note::Item(t) | Note::Text(t))) = (on, v.last_mut()) {
            *t = format!("{t} {}", plain(l));
        } else {
            v.push(Note::Text(plain(l)));
            on = true;
        }
    }
    v.retain(|n| !matches!(n, Note::Head(t) | Note::Item(t) | Note::Text(t) if t.is_empty()));
    v.truncate(60);
    v
}
/// Without the signs that make words bold, and with links reduced to their words.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        let Some((b, c)) = rest[a..].find("](").and_then(|b| Some((a + b, a + b + rest[a + b..].find(')')?))) else { break };
        out += &rest[..a];
        out += &rest[a + 1..b];
        rest = &rest[c + 1..];
    }
    out += rest;
    out.replace("**", "").replace('`', "").trim().chars().take(400).collect()
}

/// Kept in `update.json`. Builds are kept as they print, so a canary and a nightly are remembered
/// as themselves, not as the version they happen to share with a stable release.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The build that ran last.
    pub ran: String,
    /// The newest one the user was told about.
    pub told: String,
    /// One that did not start and was taken back.
    pub failed: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Updated,
    Failed(String),
}
impl Memory {
    /// Called once at every start: is there something to say about the build now running?
    /// A different build than last time is news, also when it is the way back to a calmer channel.
    pub fn begin(&mut self, own: &Build) -> Option<News> {
        let was = std::mem::replace(&mut self.ran, own.to_string());
        match std::mem::take(&mut self.failed) {
            f if !f.is_empty() => Some(News::Failed(f)),
            _ => (!was.is_empty() && was != own.to_string()).then_some(News::Updated),
        }
    }
    /// Whether this build is still news. It is only once; the same build is never told twice.
    pub fn tell(&mut self, b: &Build) -> bool {
        let new = self.told != b.to_string();
        if new {
            self.told = b.to_string();
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(change: impl Fn(&mut Value)) -> Option<Release> {
        answer_on(Channel::Stable, change)
    }
    fn answer_on(channel: Channel, change: impl Fn(&mut Value)) -> Option<Release> {
        read(&release_json(change).to_string(), channel)
    }
    fn release_json(change: impl Fn(&mut Value)) -> Value {
        let mut v = serde_json::json!({
            "tag_name": "v0.3.0", "name": "Smooth 0.3.0", "draft": false, "prerelease": false, "html_url": "https://github.com/fursonek/smooth/releases/tag/v0.3.0",
            "body": "## New\r\n\r\n- **Updates** from the [program](https://x.y/z) itself,\r\n  with `notes`\r\n* Second\r\n\r\nThanks!\r\n",
            "assets": [{
                "name": "smooth.exe", "size": 3000000, "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
                "url": "https://api.github.com/repos/fursonek/smooth/releases/assets/1",
                "browser_download_url": "https://github.com/fursonek/smooth/releases/download/v0.3.0/smooth.exe",
            }],
        });
        change(&mut v);
        v
    }
    fn nightly_json(stamp: &str) -> Value {
        release_json(|v| {
            v["tag_name"] = "nightly".into();
            v["name"] = format!("Smooth 0.3.0 (nightly {stamp})").into();
            v["prerelease"] = true.into();
            v["html_url"] = "https://github.com/fursonek/smooth/releases/tag/nightly".into();
            v["assets"][0]["browser_download_url"] = "https://github.com/fursonek/smooth/releases/download/nightly/smooth.exe".into();
        })
    }
    fn build(s: &str) -> Build {
        Build::parse_tag(s).unwrap()
    }
    fn nightly(stamp: &str) -> Build {
        Build { version: Version(0, 3, 0), kind: Kind::Nightly(stamp.into()) }
    }
    fn found(b: Build) -> Release {
        Release { build: b, notes: vec![], url: String::new(), api: String::new(), size: 1, sum: String::new(), page: String::new() }
    }

    #[test]
    fn versions() {
        let v = |s| Version::parse(s);
        assert_eq!(v("v0.2.10"), Some(Version(0, 2, 10)));
        assert!(v("0.2.10") > v("0.2.9") && v("1.0.0") > v("0.99.99"));
        for bad in ["", "v", "1.2", "1.2.3.4", "0.3.0-beta", "0.3.0-canary.1", "1.+2.3", "1.2.99999999999"] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert_eq!(Version::own().to_string(), env!("CARGO_PKG_VERSION"));
    }
    #[test]
    fn canary_order() {
        let key = |s| build(s).key();
        assert!(key("v0.5.0-canary.1") < key("v0.5.0-canary.2"));
        assert!(key("v0.5.0-canary.2") < key("v0.5.0"));
        assert!(key("v0.5.0") < key("v0.6.0-canary.1"));
        assert_eq!(build("v0.5.0-canary.2").to_string(), "0.5.0-canary.2");
        for bad in ["v0.5.0-canary.0", "v0.5.0-canary.x", "v0.5.0-beta.1", "nightly", "v0.5-canary.1"] {
            assert_eq!(Build::parse_tag(bad), None, "{bad}");
        }
    }
    #[test]
    fn the_stamp_a_workflow_leaves() {
        assert_eq!(kind_of(Some("canary.2")), Kind::Canary(2));
        assert_eq!(kind_of(Some("nightly 2026-12-25 21:30 abc1234")), Kind::Nightly("2026-12-25 21:30 abc1234".into()));
        for bad in [None, Some(""), Some("canary.0"), Some("canary.x"), Some("nightly yesterday"), Some("beta")] {
            assert_eq!(kind_of(bad), Kind::Stable, "{bad:?}");
        }
    }
    #[test]
    fn a_release() {
        let r = answer(|_| {}).unwrap();
        assert_eq!((r.build, r.size), (Build::stable(Version(0, 3, 0)), 3_000_000));
        assert!(r.sum.starts_with("ba7816bf"));
        assert_eq!(r.notes, [Note::Head("New".into()), Note::Item("Updates from the program itself, with notes".into()), Note::Item("Second".into()), Note::Text("Thanks!".into())]);
    }
    /// Whatever cannot be checked, or comes from somewhere else, is not offered.
    #[test]
    fn not_a_release() {
        assert_eq!(answer(|v| v["prerelease"] = true.into()), None);
        assert_eq!(answer(|v| v["assets"][0]["name"] = "smooth-arm64.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = Value::Null), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = "sha256:12".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["size"] = (1u64 << 40).into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "https://github.com/fursonek/smooth-shell/releases/download/v0.3.0/smooth.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "http://github.com/fursonek/smooth/releases/download/v0.3.0/smooth.exe".into()), None);
        assert_eq!(read(r#"{"message": "Not Found"}"#, Channel::Stable), None);
        assert_eq!(read("not json", Channel::Nightly), None);
        assert_eq!(read_list(r#"{"message": "Not Found"}"#), None);
    }
    /// Stable never sees a canary or the nightly, however they are marked.
    #[test]
    fn stable_sees_only_stable() {
        let canary = |v: &mut Value| {
            v["tag_name"] = "v0.4.0-canary.1".into();
            v["prerelease"] = true.into();
        };
        assert_eq!(answer(canary), None);
        assert_eq!(
            answer(|v| {
                canary(v);
                v["prerelease"] = false.into();
            }),
            None
        );
        assert_eq!(read(&nightly_json("2026-12-25 21:30 abc1234").to_string(), Channel::Stable), None);
        assert_eq!(read(&nightly_json("2026-12-25 21:30 abc1234").to_string(), Channel::Canary), None);
    }
    #[test]
    fn the_nightly() {
        let r = read(&nightly_json("2026-12-25 21:30 abc1234").to_string(), Channel::Nightly).unwrap();
        assert_eq!(r.build, nightly("2026-12-25 21:30 abc1234"));
        assert_eq!(r.build.to_string(), "0.3.0 (nightly 2026-12-25 21:30 abc1234)");
        // Marked wrong, named wrong, or not the rolling tag: none of it is the nightly.
        for bad in [
            release_json(|v| {
                v["tag_name"] = "nightly".into();
                v["name"] = "Smooth 0.3.0 (nightly 2026-12-25 21:30 abc1234)".into();
            }),
            release_json(|v| {
                v["tag_name"] = "nightly".into();
                v["prerelease"] = true.into();
                v["name"] = "Nightly".into();
            }),
            nightly_json("yesterday"),
            nightly_json("2026-12-25 21:30 xyz"),
        ] {
            assert_eq!(read(&bad.to_string(), Channel::Nightly), None);
        }
    }
    /// The Canary channel picks the newest it may see from the list, and only that.
    #[test]
    fn canary_picks_from_the_list() {
        let rel = |tag: &str, pre: bool, draft: bool| {
            release_json(|v| {
                v["tag_name"] = tag.into();
                v["prerelease"] = pre.into();
                v["draft"] = draft.into();
            })
        };
        let list = |items: Vec<Value>| read_list(&Value::Array(items).to_string()).map(|r| r.build.to_string());
        let night = nightly_json("2026-12-25 21:30 abc1234");
        // A newer canary beats the stable before it; the nightly and a draft are skipped.
        assert_eq!(list(vec![night.clone(), rel("v0.6.0-canary.9", true, true), rel("v0.5.0-canary.1", true, false), rel("v0.4.0", false, false)]), Some("0.5.0-canary.1".into()));
        // The release itself beats its canaries, and an older canary does not come back.
        assert_eq!(list(vec![rel("v0.5.0-canary.2", true, false), rel("v0.5.0", false, false), rel("v0.5.0-canary.1", true, false)]), Some("0.5.0".into()));
        // A canary that is not marked as a prerelease, or a stable that is, is not trusted.
        assert_eq!(list(vec![rel("v0.9.0-canary.1", false, false), rel("v0.8.0", true, false), rel("v0.4.0", false, false)]), Some("0.4.0".into()));
        assert_eq!(list(vec![night]), None);
    }
    #[test]
    fn what_each_channel_offers() {
        use Channel::*;
        let yes = |c, own: &str, found_b: Build| offered(c, &build(own), &found(found_b));
        // Stable: newer stable only, unless the build in hand is not stable, then the way back is offered.
        assert!(yes(Stable, "v0.3.0", build("v0.4.0")));
        assert!(!yes(Stable, "v0.3.0", build("v0.3.0")));
        assert!(!yes(Stable, "v0.3.0", build("v0.4.0-canary.1")));
        assert!(offered(Stable, &build("v0.5.0-canary.1"), &found(build("v0.4.0"))));
        assert!(offered(Stable, &nightly("2026-12-25 21:30 abc1234"), &found(build("v0.3.0"))));
        // Canary: whichever of stable and canary is newer; a nightly build is offered the way back.
        assert!(yes(Canary, "v0.4.0", build("v0.5.0-canary.1")));
        assert!(yes(Canary, "v0.5.0-canary.1", build("v0.5.0")));
        assert!(!yes(Canary, "v0.5.0-canary.2", build("v0.5.0-canary.1")));
        assert!(!yes(Canary, "v0.5.0", build("v0.5.0-canary.2")));
        assert!(offered(Canary, &nightly("2026-12-25 21:30 abc1234"), &found(build("v0.3.0"))));
        assert!(!yes(Canary, "v0.3.0", nightly("2026-12-25 21:30 abc1234")));
        // Nightly: the nightly only, and only a newer stamp than the one running.
        assert!(yes(Nightly, "v0.3.0", nightly("2026-12-25 21:30 abc1234")));
        assert!(offered(Nightly, &build("v0.5.0-canary.1"), &found(nightly("2026-12-25 21:30 abc1234"))));
        assert!(offered(Nightly, &nightly("2026-12-24 21:30 abc1234"), &found(nightly("2026-12-25 21:30 def5678"))));
        assert!(!offered(Nightly, &nightly("2026-12-25 21:30 abc1234"), &found(nightly("2026-12-25 21:30 abc1234"))));
        assert!(!offered(Nightly, &nightly("2026-12-25 21:30 abc1234"), &found(nightly("2026-12-24 21:30 def5678"))));
        assert!(!yes(Nightly, "v0.3.0", build("v0.9.0")));
    }
    #[test]
    fn the_copy_block() {
        let full = report(&nightly("2026-12-25 21:30 abc1234"), Channel::Nightly, Some("Windows 11 build 26300"), Some("Intel(R) Celeron(R) N5105"), Some("Intel(R) UHD Graphics"));
        assert_eq!(full, "Smooth 0.3.0 (nightly 2026-12-25 21:30 abc1234)\nChannel: Nightly\nWindows 11 build 26300\nCPU: Intel(R) Celeron(R) N5105\nGPU: Intel(R) UHD Graphics");
        // What could not be read is left out; the version and the channel are always there.
        assert_eq!(report(&build("v0.5.0-canary.1"), Channel::Stable, None, Some("  "), None), "Smooth 0.5.0-canary.1\nChannel: Stable");
    }
    #[test]
    fn told_once() {
        let mut m = Memory::default();
        assert!(m.tell(&build("v0.3.0")) && !m.tell(&build("v0.3.0")) && m.tell(&build("v0.3.1")));
        assert!(m.tell(&nightly("2026-12-25 21:30 abc1234")) && !m.tell(&nightly("2026-12-25 21:30 abc1234")));
        assert!(m.tell(&build("v0.5.0-canary.1")) && !m.tell(&build("v0.5.0-canary.1")));
    }
    #[test]
    fn after_an_update() {
        let mut m = Memory::default();
        // The very first start is no update.
        assert_eq!(m.begin(&build("v0.2.0")), None);
        assert_eq!(m.begin(&build("v0.3.0")), Some(News::Updated));
        assert_eq!(m.begin(&build("v0.3.0")), None);
        // On to a nightly of the same version, and back to the stable: both are a change worth a word.
        assert_eq!(m.begin(&nightly("2026-12-25 21:30 abc1234")), Some(News::Updated));
        assert_eq!(m.begin(&build("v0.3.0")), Some(News::Updated));
        m.failed = "0.3.1".into();
        assert_eq!(m.begin(&build("v0.3.0")), Some(News::Failed("0.3.1".into())));
        assert_eq!(m.begin(&build("v0.3.0")), None);
    }
}
