//! Notes to oneself. A note has no title of its own: its first line is one.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Memo {
    pub id: u64,
    pub text: String,
    /// When it was last written in, in seconds of UTC.
    pub changed: i64,
}

impl Memo {
    pub fn title(&self) -> &str {
        self.lines().next().unwrap_or_default()
    }
    /// What comes after the title.
    pub fn rest(&self) -> String {
        // Enough for one line of the list.
        let mut out = String::new();
        for l in self.lines().skip(1) {
            if out.len() > 120 {
                break;
            }
            out += if out.is_empty() { "" } else { " " };
            out += l;
        }
        out
    }
    fn lines(&self) -> impl Iterator<Item = &str> {
        self.text.lines().map(str::trim).filter(|l| !l.is_empty())
    }
    pub fn blank(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// A new, empty one; says which.
pub fn add(v: &mut Vec<Memo>, now: i64) -> u64 {
    let id = v.iter().map(|m| m.id).max().unwrap_or(0) + 1;
    v.insert(0, Memo { id, text: String::new(), changed: now });
    id
}
/// Take over what was written. The one written in last comes first. Says whether anything is different.
pub fn write(v: &mut [Memo], id: u64, text: &str, now: i64) -> bool {
    let Some(i) = v.iter().position(|m| m.id == id && m.text != text) else { return false };
    (v[i].text, v[i].changed) = (text.into(), now);
    v[..=i].rotate_right(1);
    true
}
/// Empty ones are not kept, except the one that is being written.
pub fn tidy(v: &mut Vec<Memo>, open: Option<u64>) {
    v.retain(|m| !m.blank() || Some(m.id) == open);
}

/// What a note was before. Everything is saved at once, so there has to be a way back.
#[derive(Debug, Default)]
pub struct Past {
    before: Vec<String>,
    after: Vec<String>,
    /// When the last step was added, in seconds.
    at: i64,
}
impl Past {
    const MOST: usize = 200;
    /// It was `old` and is `new`. Letters typed one after the other are one step.
    pub fn changed(&mut self, old: &str, new: &str, now: i64) {
        let small = old.len().abs_diff(new.len()) <= 4;
        if !small || self.before.is_empty() || !self.after.is_empty() || now - self.at > 1 {
            self.before.push(old.into());
            if self.before.len() > Self::MOST {
                self.before.remove(0);
            }
        }
        self.after.clear();
        self.at = if small { now } else { i64::MIN / 2 };
    }
    pub fn undo(&mut self, now: &str) -> Option<String> {
        let s = self.before.pop()?;
        self.after.push(now.into());
        Some(s)
    }
    pub fn redo(&mut self, now: &str) -> Option<String> {
        let s = self.after.pop()?;
        self.before.push(now.into());
        self.at = i64::MIN / 2;
        Some(s)
    }
}
/// The addresses in a text: from which character to which, and where they lead.
pub fn links(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = vec![];
    let mut at = 0;
    for word in text.split(char::is_whitespace) {
        let n = word.chars().count();
        // Brackets and quotes around it are not part of it, nor is what ends a sentence.
        let start = word.trim_start_matches(['(', '[', '{', '<', '"', '\'', '«', '“', '„']);
        let mut link = start;
        loop {
            let end = link.trim_end_matches(['.', ',', ';', ':', '!', '?', ']', '}', '>', '"', '\'', '»', '”', '…']);
            // Some addresses have brackets of their own.
            let end = if end.ends_with(')') && end.matches(')').count() > end.matches('(').count() { &end[..end.len() - 1] } else { end };
            if end.len() == link.len() {
                break;
            }
            link = end;
        }
        if let Some(to) = address(link) {
            let from = at + n - start.chars().count();
            out.push((from, from + link.chars().count(), to));
        }
        at += n + 1;
    }
    out
}
/// `https://…`, `www.…`, or a name with something behind it: `t.me/…`.
fn address(s: &str) -> Option<String> {
    let low = s.to_ascii_lowercase();
    let (whole, rest) = match low.strip_prefix("https://").or(low.strip_prefix("http://")) {
        Some(r) => (true, r),
        None => (false, low.as_str()),
    };
    let host = rest.split(['/', '?', '#']).next()?.split(':').next()?;
    let last = host.rsplit('.').next()?;
    let name = host.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '-'));
    if whole {
        return (!host.is_empty()).then(|| s.to_string());
    }
    let known = host.starts_with("www.") && host.matches('.').count() > 1 || rest.len() > host.len() + 1 && rest[host.len()..].starts_with('/');
    let site = host.is_ascii() && host.contains('.') && name && last.len() > 1 && last.chars().all(|c| c.is_ascii_alphabetic());
    (known && site).then(|| format!("https://{s}"))
}
/// Where two texts stop being the same, seen from the end: the caret goes there after a step back.
pub fn differs(old: &str, new: &str) -> usize {
    let same = old.chars().rev().zip(new.chars().rev()).take_while(|(a, b)| a == b).count();
    new.chars().count() - same
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_first_line_is_the_title() {
        let m = |t: &str| Memo { text: t.into(), ..Default::default() };
        assert_eq!((m("\n  Milk \n\nbread\n eggs").title(), m("\n  Milk \n\nbread\n eggs").rest().as_str()), ("Milk", "bread eggs"));
        assert_eq!((m("").title(), m("").rest().as_str()), ("", ""));
        assert!(m(" \n").blank());
        assert!(m(&format!("a\n{}", "word\n".repeat(9999))).rest().len() < 200);
    }
    #[test]
    fn addresses_are_found() {
        let to = |t: &str| links(t).into_iter().map(|l| l.2).collect::<Vec<_>>();
        assert_eq!(links("Глянь https://a.b/c?d=1, ок"), [(6, 23, "https://a.b/c?d=1".into())]);
        assert_eq!(links("x\n(t.me/abc)\ty"), [(3, 11, "https://t.me/abc".into())]);
        assert_eq!(to("www.youtube.com HTTP://X.io/ \"github.com/a/b\"."), ["https://www.youtube.com", "HTTP://X.io/", "https://github.com/a/b"]);
        assert_eq!(to("https://en.wikipedia.org/wiki/Rust_(film) (see http://localhost:80/x)"), ["https://en.wikipedia.org/wiki/Rust_(film)", "http://localhost:80/x"]);
        assert!(
            to("milk 1.5/2 и/или and/or C:\\a.b/c config.toml a.b https:// www. mail@x.com ./a.b/c ..").is_empty(),
            "{:?}",
            to("milk 1.5/2 и/или and/or C:\\a.b/c config.toml a.b https:// www. mail@x.com ./a.b/c ..")
        );
    }
    #[test]
    fn there_is_a_way_back() {
        let mut p = Past::default();
        assert_eq!(p.undo("x"), None);
        p.changed("", "m", 10);
        p.changed("m", "mi", 10);
        p.changed("mi", "milk", 11);
        p.changed("milk and bread", "x", 11);
        p.changed("x", "xy", 11);
        assert_eq!(p.undo("xy").as_deref(), Some("x"));
        assert_eq!(p.undo("x").as_deref(), Some("milk and bread"));
        assert_eq!(p.redo("milk and bread").as_deref(), Some("x"));
        assert_eq!(p.undo("x").as_deref(), Some("milk and bread"));
        assert_eq!(p.undo("milk and bread").as_deref(), Some(""));
        assert_eq!((p.undo(""), p.redo("").as_deref()), (None, Some("milk and bread")));
        assert_eq!((differs("ab cd", "ab x cd"), differs("ab", ""), differs("", "ab")), (4, 0, 2));
    }
    #[test]
    fn the_last_one_written_comes_first() {
        let mut v = vec![];
        let (a, b) = (add(&mut v, 1), add(&mut v, 2));
        assert!(write(&mut v, a, "one", 3) && write(&mut v, b, "two", 4) && write(&mut v, a, "one!", 5));
        assert!(!write(&mut v, a, "one!", 6) && !write(&mut v, 99, "x", 6));
        assert_eq!(v.iter().map(|m| (m.text.as_str(), m.changed)).collect::<Vec<_>>(), [("one!", 5), ("two", 4)]);
        let c = add(&mut v, 7);
        assert!(c > a && c > b);
        tidy(&mut v, Some(c));
        assert_eq!(v.len(), 3);
        tidy(&mut v, None);
        assert_eq!(v.len(), 2);
    }
}
