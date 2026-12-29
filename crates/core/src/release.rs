//! New versions: what GitHub says about the newest one, and what is remembered from one run to the next.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Where official releases come from. Never follow another repository.
pub const REPO: &str = "fursonek/smooth";
pub const LATEST_API: &str = "https://api.github.com/repos/fursonek/smooth/releases/latest";
/// The existing notification and rollback state file.
pub const MEMORY_FILE: &str = "update.json";
/// The file of a release that is the program, for this processor. Older copies know the first name only.
const FILE: &str = if cfg!(target_arch = "aarch64") { "smooth-arm64.exe" } else { "smooth.exe" };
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

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Head(String),
    Item(String),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub notes: Vec<Note>,
    /// Where the program can be fetched.
    pub url: String,
    pub size: u64,
    /// SHA-256 in small hexadecimal letters.
    pub sum: String,
    pub page: String,
}

impl Release {
    /// Exact release/tag/architecture addresses only: prefix checks would also allow
    /// adjacent repository names, mismatched tags, encoded paths and query fragments.
    pub fn from_our_channel(&self) -> bool {
        let tag = format!("v{}", self.version);
        self.url == format!("https://github.com/{REPO}/releases/download/{tag}/{FILE}")
            && self.page == format!("https://github.com/{REPO}/releases/tag/{tag}")
            && self.sum.len() == 64
            && self.sum.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            && (1..=LARGEST).contains(&self.size)
    }

    /// What the checked executable must report before an update replaces anything.
    pub fn matches_identity(&self, output: &str) -> bool {
        output == identity(self.version)
    }
}

/// Unlike --version, this identity includes the release channel. Future official
/// releases report it, preventing accidental cross-channel replacement.
pub fn identity(version: Version) -> String {
    format!("{REPO} {version}")
}

/// The answer of `/repos/…/releases/latest`. A release that lacks anything needed to check the file is none.
pub fn read(json: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if ["draft", "prerelease"].iter().any(|k| v.get(k).and_then(Value::as_bool) != Some(false)) {
        return None;
    }
    let tag = text(&v, "tag_name");
    let version = Version::parse(&tag)?;
    if tag != format!("v{version}") {
        return None;
    }
    let mut files = v.get("assets")?.as_array()?.iter().filter(|a| text(a, "name") == FILE);
    let file = files.next()?;
    if files.next().is_some() {
        return None;
    }
    let asset_api = text(file, "url");
    let id = asset_api.strip_prefix(&format!("https://api.github.com/repos/{REPO}/releases/assets/"))?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digest = text(file, "digest").to_lowercase();
    let r = Release {
        version,
        notes: notes(&text(&v, "body")),
        url: text(file, "browser_download_url"),
        size: file.get("size")?.as_u64()?,
        sum: digest.strip_prefix("sha256:")?.into(),
        page: text(&v, "html_url"),
    };
    r.from_our_channel().then_some(r)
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

/// Kept in the update memory file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The version that ran last.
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
    /// Called once at every start: is there something to say about the version now running?
    pub fn begin(&mut self, own: Version) -> Option<News> {
        let was = Version::parse(&std::mem::replace(&mut self.ran, own.to_string()));
        match std::mem::take(&mut self.failed) {
            f if !f.is_empty() => Some(News::Failed(f)),
            _ => was.filter(|w| *w < own).map(|_| News::Updated),
        }
    }
    /// Whether this version is still news. It is only once.
    pub fn tell(&mut self, v: Version) -> bool {
        let new = Version::parse(&self.told).is_none_or(|t| t < v);
        if new {
            self.told = v.to_string();
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(change: impl Fn(&mut Value)) -> Option<Release> {
        let mut v = serde_json::json!({
            "tag_name": "v0.3.0", "draft": false, "prerelease": false, "html_url": format!("https://github.com/{REPO}/releases/tag/v0.3.0"),
            "body": "## New\r\n\r\n- **Updates** from the [program](https://x.y/z) itself,\r\n  with `notes`\r\n* Second\r\n\r\nThanks!\r\n",
            "assets": [{
                "name": FILE, "size": 3000000, "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
                "url": format!("https://api.github.com/repos/{REPO}/releases/assets/1"),
                "browser_download_url": format!("https://github.com/{REPO}/releases/download/v0.3.0/{FILE}"),
            }],
        });
        change(&mut v);
        read(&v.to_string())
    }

    /// The program for the other kind of processor.
    const OTHER: &str = if cfg!(target_arch = "aarch64") { "smooth.exe" } else { "smooth-arm64.exe" };

    #[test]
    fn versions() {
        let v = |s| Version::parse(s);
        assert_eq!(v("v0.2.10"), Some(Version(0, 2, 10)));
        assert!(v("0.2.10") > v("0.2.9") && v("1.0.0") > v("0.99.99"));
        for bad in ["", "v", "1.2", "1.2.3.4", "0.3.0-beta", "1.+2.3", "1.2.99999999999"] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert_eq!(Version::own().to_string(), env!("CARGO_PKG_VERSION"));
    }
    #[test]
    fn a_release() {
        let r = answer(|_| {}).unwrap();
        assert_eq!((r.version, r.size), (Version(0, 3, 0), 3_000_000));
        assert!(r.sum.starts_with("ba7816bf"));
        assert_eq!(r.notes, [Note::Head("New".into()), Note::Item("Updates from the program itself, with notes".into()), Note::Item("Second".into()), Note::Text("Thanks!".into())]);
    }
    #[test]
    fn each_processor_gets_its_own_file() {
        let r = answer(|v| {
            let mut other = v["assets"][0].clone();
            (other["name"], other["size"]) = (OTHER.into(), 1.into());
            other["browser_download_url"] = format!("https://github.com/{REPO}/releases/download/v0.3.0/{OTHER}").into();
            v["assets"].as_array_mut().unwrap().insert(0, other);
        });
        assert_eq!(r.unwrap().size, 3_000_000);
    }
    /// Whatever cannot be checked, or comes from somewhere else, is not offered.
    #[test]
    fn not_a_release() {
        assert_eq!(answer(|v| v["prerelease"] = true.into()), None);
        assert_eq!(answer(|v| v["assets"][0]["name"] = OTHER.into()), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = Value::Null), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = "sha256:12".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["size"] = (1u64 << 40).into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = format!("https://github.com/fursonek/smooth-shell/releases/download/v0.3.0/{FILE}").into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = format!("http://github.com/{REPO}/releases/download/v0.3.0/{FILE}").into()), None);
        assert_eq!(read(r#"{"message": "Not Found"}"#), None);
    }
    #[test]
    fn official_release_cannot_be_swapped_for_another_repository() {
        let other_repo = "0xp47/smooth";
        assert_eq!(
            answer(|v| {
                v["html_url"] = format!("https://github.com/{other_repo}/releases/tag/v0.3.0").into();
                v["assets"][0]["url"] = format!("https://api.github.com/repos/{other_repo}/releases/assets/1").into();
                v["assets"][0]["browser_download_url"] = format!("https://github.com/{other_repo}/releases/download/v0.3.0/{FILE}").into();
            }),
            None
        );
        // Reject the wrong origin even if only one of the three addresses differs.
        assert_eq!(answer(|v| v["html_url"] = format!("https://github.com/{other_repo}/releases/tag/v0.3.0").into()), None);
        assert_eq!(answer(|v| v["assets"][0]["url"] = format!("https://api.github.com/repos/{other_repo}/releases/assets/1").into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = format!("https://github.com/{other_repo}/releases/download/v0.3.0/{FILE}").into()), None);
    }
    #[test]
    fn exact_tag_and_asset_identity_are_required() {
        for tag in ["0.3.0", "vv0.3.0", "v00.3.0", "v0.3.1"] {
            assert_eq!(answer(|v| v["tag_name"] = tag.into()), None);
        }
        for tail in [format!("v0.3.1/{FILE}"), format!("v0.3.0/{OTHER}"), format!("v0.3.0/{FILE}?download=1"), format!("v0.3.0/../{FILE}")] {
            assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = format!("https://github.com/{REPO}/releases/download/{tail}").into()), None);
        }
        assert_eq!(answer(|v| v["draft"] = true.into()), None);
        assert_eq!(answer(|v| v["prerelease"] = Value::Null), None);
        assert_eq!(
            answer(|v| {
                let duplicate = v["assets"][0].clone();
                v["assets"].as_array_mut().unwrap().push(duplicate);
            }),
            None
        );
        assert_eq!(answer(|v| v["assets"][0]["size"] = 0.into()), None);
        let r = answer(|_| {}).unwrap();
        assert!(r.matches_identity("fursonek/smooth 0.3.0"));
        assert!(!r.matches_identity("0xp47/smooth 0.3.0"));
        assert!(!r.matches_identity("Smooth 0.3.0"));
        assert!(!r.matches_identity("fursonek/smooth 0.3.1"));
        assert_eq!(MEMORY_FILE, "update.json");
    }
    #[test]
    fn told_once() {
        let mut m = Memory::default();
        assert!(m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 2, 9)) && m.tell(Version(0, 3, 1)));
    }
    #[test]
    fn after_an_update() {
        let mut m = Memory::default();
        // The very first start is no update.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        assert_eq!(m.begin(Version(0, 3, 0)), Some(News::Updated));
        assert_eq!(m.begin(Version(0, 3, 0)), None);
        // Back to an old one by hand.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        m.failed = "0.3.1".into();
        assert_eq!(m.begin(Version(0, 2, 0)), Some(News::Failed("0.3.1".into())));
        assert_eq!(m.begin(Version(0, 2, 0)), None);
    }
}
