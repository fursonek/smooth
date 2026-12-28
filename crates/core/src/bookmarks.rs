//! What browsers keep as bookmarks. Only addresses of the web: the others can run something.
use serde_json::Value;
use std::collections::HashSet;

/// More than anybody keeps, and still quick to go through at every key.
pub const MAX: usize = 20_000;
const TITLE: usize = 200;
/// What is longer is no page to come back to, and a part of an address leads nowhere.
const URL: usize = 4000;

#[derive(Clone, Debug, PartialEq)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}
impl Bookmark {
    /// `None` when it does not lead to the web.
    pub fn new(title: &str, url: &str) -> Option<Bookmark> {
        let web = ["https://", "http://"].iter().any(|s| url.len() > s.len() && url.get(..s.len()).is_some_and(|b| b.eq_ignore_ascii_case(s)));
        // Browsers write a quote as %22. A bare one could end the address on the command line of the browser and begin an option.
        if !web || url.len() > URL || url.contains(|c: char| c == '"' || c.is_control()) {
            return None;
        }
        let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(TITLE).collect();
        Some(Bookmark { title: if title.is_empty() { url.into() } else { title }, url: url.into() })
    }
    /// The name of the site, without the `www.` many begin with.
    pub fn host(&self) -> &str {
        let rest = self.url.split_once("://").map_or("", |u| u.1);
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = host.rsplit('@').next().unwrap_or("");
        host.strip_prefix("www.").unwrap_or(host)
    }
}

/// The file `Bookmarks` of Chrome and its relatives; a damaged one is the same as none.
pub fn chromium(json: &str) -> Vec<Bookmark> {
    // Refuses what is nested deeper than 128 levels, some 60 folders, so nothing here can run out of stack.
    let Ok(all) = serde_json::from_str::<Value>(json) else { return vec![] };
    let mut out = vec![];
    // What is still to be looked at, the next one last.
    let mut todo: Vec<&Value> = all["roots"].as_object().map_or(vec![], |r| r.values().rev().collect());
    while let Some(x) = todo.pop() {
        if out.len() == MAX {
            break;
        }
        if let Some(url) = x["url"].as_str() {
            out.extend(Bookmark::new(x["name"].as_str().unwrap_or(""), url));
        }
        todo.extend(x["children"].as_array().into_iter().flatten().rev());
    }
    out
}

/// Each address once, the way it came first: several browsers often keep the same ones.
pub fn unique(mut v: Vec<Bookmark>) -> Vec<Bookmark> {
    let mut seen = HashSet::new();
    let first: Vec<bool> = v.iter().map(|b| seen.insert(b.url.as_str())).collect();
    let mut first = first.into_iter();
    v.retain(|_| first.next() == Some(true));
    v.truncate(MAX);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn titles(json: &str) -> Vec<String> {
        chromium(json).into_iter().map(|b| b.title).collect()
    }
    fn page(title: &str, url: &str) -> String {
        format!(r#"{{"type":"url","name":"{title}","url":"{url}"}}"#)
    }
    #[test]
    fn folders_of_every_root_are_read_in_order() {
        let (a, b, c, d) = (page("Zażółć 日本", "https://a.example/"), page("b", "http://b.example/"), page("c", "HTTPS://C.example/"), page("d", "https://d.example/"));
        let json = format!(
            r#"{{"checksum":"x","roots":{{"bookmark_bar":{{"type":"folder","name":"Bar","children":[{a},{{"type":"folder","children":[{{"children":[{b}]}}]}},{c}]}},"other":{{"children":[{d}]}},"synced":{{"children":[]}}}},"version":1}}"#
        );
        assert_eq!(titles(&json), ["Zażółć 日本", "b", "c", "d"]);
        assert_eq!(chromium(&json)[2].url, "HTTPS://C.example/");
        assert!((0..json.len()).filter_map(|n| json.get(..n)).all(|part| chromium(part).is_empty()), "a file that was cut off");
    }
    #[test]
    fn what_is_not_a_bookmark_is_left_out() {
        for json in ["", "null", "[]", "3", r#"{"roots":[]}"#, r#"{"roots":"x"}"#, r#"{"roots":{"a":null,"b":[1],"c":{"children":{}},"d":{"url":7},"e":{"children":[null,"x",[],{"url":[]}]}}}"#] {
            assert!(chromium(json).is_empty(), "{json}");
        }
        assert_eq!(titles(r#"{"roots":{"a":{"children":[1,{"name":5,"url":"https://a.example/"}]}}}"#), ["https://a.example/"]);
    }
    #[test]
    fn folders_without_end_are_refused() {
        let deep = |n: usize| format!(r#"{{"roots":{{"a":{}{}{}}}}}"#, r#"{"children":["#.repeat(n), page("x", "https://a.example/"), "]}".repeat(n));
        assert_eq!(titles(&deep(50)), ["x"]);
        assert!(chromium(&deep(100_000)).is_empty());
    }
    #[test]
    fn only_addresses_of_the_web_are_kept() {
        for url in [
            "javascript:alert(1)",
            "file:///C:/a.exe",
            "data:text/html,x",
            "chrome://settings",
            "about:blank",
            "ftp://a.example",
            "https://",
            "http:/a",
            "",
            "żółć://a",
            "https://a.example/\" --run",
            "https://a\n.example/",
        ] {
            assert!(Bookmark::new("x", url).is_none(), "{url}");
        }
        assert!(Bookmark::new("x", &format!("https://a.example/{}", "a".repeat(URL))).is_none());
    }
    #[test]
    fn a_title_is_one_short_line() {
        let title = |t: &str| Bookmark::new(t, "https://a.example/").unwrap().title;
        assert_eq!(title(" two\n lines\t"), "two lines");
        assert_eq!(title("  "), "https://a.example/");
        assert_eq!(title(&"ż".repeat(5000)).chars().count(), TITLE);
    }
    #[test]
    fn the_site_is_known_by_its_name() {
        for (url, host) in [
            ("https://www.a.example/x?y", "a.example"),
            ("HTTP://a.example:80", "a.example:80"),
            ("https://me:pw@a.example/@b", "a.example"),
            ("https://a.example?u=http://b", "a.example"),
            ("https:///", ""),
        ] {
            assert_eq!(Bookmark::new("", url).unwrap().host(), host, "{url}");
        }
    }
    #[test]
    fn the_same_address_counts_once() {
        let v = [("a", "https://a.example/"), ("b", "https://b.example/"), ("again", "https://a.example/"), ("other", "https://a.example/#x")];
        let v = unique(v.iter().filter_map(|(t, u)| Bookmark::new(t, u)).collect());
        assert_eq!(v.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["a", "b", "other"]);
    }
    #[test]
    fn there_is_a_limit() {
        let many: Vec<String> = (0..MAX + 5).map(|n| page("x", &format!("https://a.example/{n}"))).collect();
        assert_eq!(chromium(&format!(r#"{{"roots":{{"a":{{"children":[{}]}}}}}}"#, many.join(","))).len(), MAX);
    }
}
