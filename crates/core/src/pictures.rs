//! A new desktop picture every day: which one it is, and where to get it. The name of a picture says which
//! service has it: `OHR.…` Bing, `wh-…` Wallhaven, `ps-…` photos of Unsplash through Picsum. None of them is told
//! anything about the user.
use crate::config::Subject;
use crate::search::encode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A subject goes through this many pages of its best pictures, one a day.
const DAYS: i64 = 30;
/// Asked for at least this much, however large the screen.
const ENOUGH: (u32, u32) = (3840, 2160);

/// Kept in `wallpaper.json`: what was put up last, and when.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Last {
    pub day: i64,
    pub subject: Subject,
    pub id: String,
}
impl Last {
    /// Once a day, and at once when another subject is chosen.
    pub fn due(&self, day: i64, subject: Subject) -> bool {
        self.id.is_empty() || self.day != day || self.subject != subject
    }
}

/// Wallhaven's kind (100 general, 010 anime) and what to look for.
fn search(s: Subject) -> Option<(&'static str, &'static str)> {
    Some(match s {
        Subject::Nature => ("100", "nature landscape -women"),
        Subject::Space => ("100", "space -women"),
        Subject::City => ("100", "cityscape -women"),
        Subject::Minimal => ("100", "minimalism -women"),
        Subject::Calm => ("010", "landscape -women"),
        Subject::Anime => ("010", "anime -women"),
        Subject::Ghibli => ("010", "studio ghibli"),
        Subject::Photos | Subject::Bing => return None,
    })
}

/// Only plain names: an id becomes part of a path and of an address.
fn safe(id: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    ["OHR.", "wh-", "ps-"].iter().any(|p| id.starts_with(p)) && id.len() <= 120 && id.chars().all(plain) && !id.contains("..")
}
fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v.get(k).and_then(Value::as_array).into_iter().flatten()
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}

fn bing(v: &Value) -> Vec<String> {
    list(v, "images").filter_map(|i| text(i, "urlbase").strip_prefix("/th?id=").map(String::from)).filter(|id| safe(id)).collect()
}
/// The pictures marked safe for work, and how many pages there are.
fn wallhaven(v: &Value) -> (Vec<String>, i64) {
    let one = |i: &Value| {
        let ext = match text(i, "file_type") {
            "image/jpeg" => "jpg",
            "image/png" => "png",
            _ => return None,
        };
        let id = text(i, "id");
        (id.len() >= 4 && id.chars().all(|c| c.is_ascii_alphanumeric()) && text(i, "purity") == "sfw").then(|| format!("wh-{id}-{ext}"))
    };
    let pages = v.pointer("/meta/last_page").and_then(Value::as_i64).unwrap_or(1);
    (list(v, "data").filter_map(one).collect(), pages.clamp(1, DAYS))
}
fn picsum(v: &Value) -> Vec<String> {
    let one = |i: &Value| {
        let wide = i.get("width")?.as_u64()? > i.get("height")?.as_u64()?;
        let id: u32 = text(i, "id").parse().ok()?;
        wide.then(|| format!("ps-{id}"))
    };
    v.as_array().into_iter().flatten().filter_map(one).collect()
}

/// The page for a day, and how many times all pages were gone through.
fn page_of(day: i64, pages: i64) -> (i64, usize) {
    (1 + day.rem_euclid(pages), day.div_euclid(pages).max(0) as usize)
}
fn ratio((w, h): (u32, u32)) -> &'static str {
    match w as f32 / h.max(1) as f32 {
        r if r < 1.0 => "9x16",
        r if r > 2.0 => "21x9",
        _ => "16x9",
    }
}
fn question(kind: &str, words: &str, page: i64, size: (u32, u32)) -> String {
    let (w, h) = (size.0.min(ENOUGH.0), size.1.min(ENOUGH.1));
    format!("https://wallhaven.cc/api/v1/search?q={}&categories={kind}&purity=100&sorting=favorites&atleast={w}x{h}&ratios={}&page={page}", encode(words), ratio(size))
}

/// The picture of a day. `get` fetches a document; `None` when a service did not answer or has nothing.
pub fn of_day(get: impl Fn(&str) -> Option<String>, subject: Subject, day: i64, size: (u32, u32)) -> Option<String> {
    let ask = |url: &str| serde_json::from_str::<Value>(&get(url)?).ok();
    let Some((kind, words)) = search(subject) else {
        return match subject {
            Subject::Photos => {
                let (page, round) = page_of(day, DAYS);
                let all = picsum(&ask(&format!("https://picsum.photos/v2/list?page={page}&limit=24"))?);
                all.get(round % all.len().max(1)).cloned()
            }
            _ => bing(&ask("https://www.bing.com/HPImageArchive.aspx?format=js&idx=0&n=8&mkt=en-US")?).into_iter().next(),
        };
    };
    let (page, mut round) = page_of(day, DAYS);
    let (mut all, pages) = wallhaven(&ask(&question(kind, words, page, size))?);
    if pages < DAYS {
        // There are fewer than was thought.
        let (right, r) = page_of(day, pages);
        round = r;
        if right != page {
            all = wallhaven(&ask(&question(kind, words, right, size))?).0;
        }
    }
    all.get(round % all.len().max(1)).cloned()
}

/// Where a picture is, at about this size; Wallhaven has the full one only.
pub fn address(id: &str, (w, h): (u32, u32)) -> Option<String> {
    if !safe(id) {
        return None;
    }
    if let Some(rest) = id.strip_prefix("wh-") {
        let (name, ext) = rest.split_once('-')?;
        return Some(format!("https://w.wallhaven.cc/full/{}/wallhaven-{name}.{ext}", name.get(..2)?));
    }
    if let Some(n) = id.strip_prefix("ps-") {
        return Some(format!("https://picsum.photos/id/{n}/{w}/{h}.jpg"));
    }
    Some(format!("https://www.bing.com/th?id={id}_UHD.jpg&w={w}&h={h}&rs=1&c=4"))
}

/// The ending for a file with these contents, if they are a picture at all.
pub fn ending(b: &[u8]) -> Option<&'static str> {
    match b {
        _ if b.len() < 1024 => None,
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        _ if b.starts_with(b"\x89PNG\r\n\x1a\n") => Some("png"),
        _ => None,
    }
}
/// Whether a file was fetched by us, so that it may be deleted again.
pub fn fetched(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(id, e)| safe(id) && matches!(e, "jpg" | "png"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const HD: (u32, u32) = (1920, 1080);

    #[test]
    fn only_safe_pictures_with_plain_names() {
        let (got, pages) = wallhaven(&json!({ "meta": { "last_page": 12 }, "data": [
            { "id": "ly9qzq", "file_type": "image/jpeg", "purity": "sfw" },
            { "id": "aaaaaa", "file_type": "image/png", "purity": "sketchy" },
            { "id": "../../x", "file_type": "image/png", "purity": "sfw" },
            { "id": "bbbbbb", "file_type": "video/mp4", "purity": "sfw" },
        ]}));
        assert_eq!((got, pages), (vec!["wh-ly9qzq-jpg".to_string()], 12));
        assert_eq!(wallhaven(&json!({})), (vec![], 1));
        let b = json!({ "images": [{ "urlbase": "/th?id=OHR.Old_EN-US1" }, { "urlbase": "/th?id=OHR.../../evil" }, { "title": "x" }] });
        assert_eq!(bing(&b), ["OHR.Old_EN-US1"]);
        let p = json!([{ "id": "15", "width": 6, "height": 4 }, { "id": "7", "width": 3, "height": 4 }, { "id": "x/..", "width": 6, "height": 4 }]);
        assert_eq!(picsum(&p), ["ps-15"]);
    }
    #[test]
    fn every_day_another_page_and_later_another_picture_of_it() {
        // Two pages of two pictures: four days until one comes back.
        let get = |url: &str| {
            let page = url.rsplit('=').next().unwrap().parse::<i64>().unwrap();
            let one = |n: i64| json!({ "id": format!("pic{page}{n}"), "file_type": "image/png", "purity": "sfw" });
            Some(json!({ "meta": { "last_page": 2 }, "data": if page <= 2 { vec![one(0), one(1)] } else { vec![] } }).to_string())
        };
        let mut all: Vec<_> = (20_000..20_004).map(|d| of_day(get, Subject::Nature, d, HD).unwrap()).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 4);
    }
    #[test]
    fn silence_and_nonsense_give_no_picture() {
        for s in Subject::ALL {
            assert_eq!(of_day(|_| None, *s, 5, HD), None);
            assert_eq!(of_day(|_| Some("<html>".into()), *s, 5, HD), None);
            assert_eq!(of_day(|_| Some("{}".into()), *s, 5, HD), None);
        }
    }
    #[test]
    fn addresses_stay_with_their_services() {
        assert_eq!(address("wh-ly9qzq-png", HD).unwrap(), "https://w.wallhaven.cc/full/ly/wallhaven-ly9qzq.png");
        assert_eq!(address("ps-15", HD).unwrap(), "https://picsum.photos/id/15/1920/1080.jpg");
        for bad in ["wh-ly", "x-1", "OHR.a/../b", "OHR.a&url=evil"] {
            assert_eq!(address(bad, HD), None, "{bad}");
        }
        let q = question("100", "a b", 1, (7680, 4320));
        assert!(q.contains("purity=100&") && q.contains("atleast=3840x2160") && !q.contains(' '), "{q}");
    }
    #[test]
    fn due_once_a_day_or_when_the_subject_changes() {
        let l = Last { day: 7, subject: Subject::Nature, id: "ps-1".into() };
        assert!(!l.due(7, Subject::Nature) && l.due(8, Subject::Nature) && l.due(7, Subject::Space));
        assert!(Last::default().due(0, Subject::Nature));
    }
    #[test]
    fn only_what_was_fetched_may_go() {
        assert!(fetched("wh-ly9qzq-jpg.jpg") && fetched("OHR.Old_EN-US1.jpg"));
        assert!(!fetched("yours-1.jpg") && !fetched("holiday.png") && !fetched("wh-a.txt"));
        assert_eq!((ending(&[b'<'; 5000]), ending(&[0xff, 0xd8, 0xff])), (None, None));
        let mut j = vec![0xff, 0xd8, 0xff];
        j.resize(2000, 0);
        assert_eq!(ending(&j), Some("jpg"));
    }
}
