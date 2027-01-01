//! Another version of a text that was copied: in capitals, without the spaces that came along, with its JSON laid out, or a
//! link without the part that only tells where it was clicked.
use serde::de::IgnoredAny;

/// Nobody looks at the result of more than this, and a menu must not wait for it.
const FAR: usize = 200_000;
/// Nobody nests things further than this by hand.
const DEEP: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rewrite {
    Upper,
    Lower,
    Spaces,
    Json,
    Link,
}
impl Rewrite {
    pub const ALL: [Rewrite; 5] = [Rewrite::Upper, Rewrite::Lower, Rewrite::Spaces, Rewrite::Json, Rewrite::Link];

    /// The other version; `None` where there is nothing to change. `turkish`: the small `i` keeps its point in capitals.
    pub fn of(self, text: &str, turkish: bool) -> Option<String> {
        if text.len() > FAR {
            return None;
        }
        // An address is no longer the same one in capitals.
        let link = is_link(text);
        let new = match self {
            Rewrite::Link => return link.then(|| untracked(text.trim())).flatten(),
            _ if link => return None,
            Rewrite::Upper if turkish => text.replace('i', "İ").to_uppercase(),
            Rewrite::Upper => text.to_uppercase(),
            Rewrite::Lower if turkish => text.replace('I', "ı").replace('İ', "i").to_lowercase(),
            Rewrite::Lower => text.to_lowercase(),
            Rewrite::Spaces => tidy(text),
            Rewrite::Json => json(text)?,
        };
        (new != text && !new.is_empty()).then_some(new)
    }
}

fn is_link(text: &str) -> bool {
    let t = text.trim();
    ["https://", "http://"].iter().any(|s| t.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s))) && !t.contains(char::is_whitespace)
}

/// One space between words, none at the ends of a line, and no more than one empty line in a row.
fn tidy(text: &str) -> String {
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = vec![];
    for l in text.lines() {
        let l = l.split_whitespace().collect::<Vec<_>>().join(" ");
        if !l.is_empty() || lines.last().is_some_and(|l| !l.is_empty()) {
            lines.push(l);
        }
    }
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join(end)
}

/// Laid out in lines. Only the spaces change: read and written again, a long number would lose digits and `1.10` its zero.
fn json(text: &str) -> Option<String> {
    let t = text.trim();
    if !t.starts_with(['{', '[']) || serde_json::from_str::<IgnoredAny>(t).is_err() {
        return None;
    }
    let mut out = String::with_capacity(t.len() * 2);
    let mut deep = 0usize;
    let line = |out: &mut String, deep: usize| {
        out.push_str("\r\n");
        out.extend(std::iter::repeat_n("  ", deep));
    };
    let mut all = t.chars().peekable();
    while let Some(c) = all.next() {
        match c {
            '"' => {
                out.push(c);
                // To the end of the string, whatever is in it.
                while let Some(c) = all.next() {
                    out.push(c);
                    match c {
                        '\\' => out.extend(all.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '{' | '[' => {
                out.push(c);
                while all.next_if(|c| c.is_ascii_whitespace()).is_some() {}
                // What is empty stays on its line.
                if let Some(end) = all.next_if(|c| matches!(c, '}' | ']')) {
                    out.push(end);
                } else {
                    deep += 1;
                    // Each level makes every line below it longer, so the result could be any size.
                    if deep > DEEP {
                        return None;
                    }
                    line(&mut out, deep);
                }
            }
            '}' | ']' => {
                deep = deep.saturating_sub(1);
                line(&mut out, deep);
                out.push(c);
            }
            ',' => {
                out.push(c);
                line(&mut out, deep);
            }
            ':' => out.push_str(": "),
            c if c.is_ascii_whitespace() => {}
            c => out.push(c),
        }
    }
    Some(out)
}

/// What shops, letters and networks put behind an address to follow whoever clicks it. Only names nobody uses for anything else.
const TRACKS: [&str; 24] = [
    "fbclid",
    "gclid",
    "gclsrc",
    "gbraid",
    "wbraid",
    "dclid",
    "msclkid",
    "yclid",
    "ttclid",
    "twclid",
    "li_fat_id",
    "igsh",
    "igshid",
    "mc_cid",
    "mc_eid",
    "mkt_tok",
    "_hsenc",
    "_hsmi",
    "vero_id",
    "oly_enc_id",
    "oly_anon_id",
    "srsltid",
    "ref_src",
    "wt_mc",
];
/// Places that call it `si`, which may be anything elsewhere.
const SHARES: [&str; 3] = ["youtube.com", "youtu.be", "open.spotify.com"];

fn untracked(link: &str) -> Option<String> {
    let (rest, mark) = link.split_at(link.find('#').unwrap_or(link.len()));
    let (page, query) = rest.split_once('?')?;
    let host = page.split('/').nth(2).unwrap_or("").to_ascii_lowercase();
    let shares = SHARES.iter().any(|s| host.strip_suffix(s).is_some_and(|sub| sub.is_empty() || sub.ends_with('.')));
    let follows = |part: &&str| {
        let name = part.split('=').next().unwrap_or("").to_ascii_lowercase();
        name.starts_with("utm_") || TRACKS.contains(&name.as_str()) || shares && name == "si"
    };
    let all: Vec<&str> = query.split('&').collect();
    let keep: Vec<&str> = all.iter().copied().filter(|p| !follows(p)).collect();
    if keep.len() == all.len() {
        return None;
    }
    let sign = if keep.is_empty() { "" } else { "?" };
    Some(format!("{page}{sign}{}{mark}", keep.join("&")))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(r: Rewrite, t: &str) -> Option<String> {
        r.of(t, false)
    }
    #[test]
    fn capitals_and_back() {
        assert_eq!(of(Rewrite::Upper, "straße 5, příliš").as_deref(), Some("STRASSE 5, PŘÍLIŠ"));
        assert_eq!(of(Rewrite::Lower, "ŽLUŤOUČKÝ Kůň").as_deref(), Some("žluťoučký kůň"));
        assert_eq!((of(Rewrite::Upper, "ABC 1"), of(Rewrite::Lower, "abc 1"), of(Rewrite::Upper, "日本")), (None, None, None), "nothing would change");
        assert_eq!((Rewrite::Upper.of("iı", true).as_deref(), Rewrite::Lower.of("Iİ", true).as_deref()), (Some("İI"), Some("ıi")));
    }
    #[test]
    fn spaces_that_came_along_go() {
        assert_eq!(of(Rewrite::Spaces, "  a \t b\u{a0}c \r\n\r\n\r\n\r\n d  \r\n\r\n").as_deref(), Some("a b c\r\n\r\nd"));
        assert_eq!(of(Rewrite::Spaces, "\n\na\n  b").as_deref(), Some("a\nb"));
        assert_eq!((of(Rewrite::Spaces, "a b\n\nc"), of(Rewrite::Spaces, " \n ")), (None, None));
    }
    #[test]
    fn json_gets_lines_and_keeps_every_sign() {
        let t = r#"{"a":[1.10,12345678901234567890123, true],"b":{},"c":[ ],"d, {":"x\\\" : [1,2]","a":null}"#;
        let new = of(Rewrite::Json, t).unwrap();
        assert_eq!(
            new.replace("\r\n", "\n"),
            "{\n  \"a\": [\n    1.10,\n    12345678901234567890123,\n    true\n  ],\n  \"b\": {},\n  \"c\": [],\n  \"d, {\": \"x\\\\\\\" : [1,2]\",\n  \"a\": null\n}"
        );
        assert_eq!(of(Rewrite::Json, &new), None, "it is laid out already");
        assert_eq!(["{a}", "[1,2", "12", "\"a\"", "[1] [2]", ""].map(|t| of(Rewrite::Json, t)), [const { None }; 6]);
        let nested = |n: usize| of(Rewrite::Json, &("[".repeat(n) + "1" + &"]".repeat(n))).is_some();
        assert!(nested(DEEP) && !nested(DEEP + 1) && !nested(90_000), "too deep to be meant");
    }
    #[test]
    fn links_lose_what_follows_people() {
        let link = |t| of(Rewrite::Link, t);
        assert_eq!(link("https://a.example/p?id=7&utm_source=x&UTM_Medium=y&fbclid=1#part").as_deref(), Some("https://a.example/p?id=7#part"));
        assert_eq!(link(" https://a.example/?gclid=1 \n").as_deref(), Some("https://a.example/"));
        assert_eq!(link("https://youtu.be/abc?si=1&t=30").as_deref(), Some("https://youtu.be/abc?t=30"));
        assert_eq!(link("https://www.youtube.com/watch?v=abc&si=1").as_deref(), Some("https://www.youtube.com/watch?v=abc"));
        assert_eq!(["https://notyoutu.be/?si=1", "https://a.example/?id=1", "https://a.example/#?utm_source=1", "see https://a.example/?gclid=1"].map(link), [const { None }; 4]);
        assert_eq!((of(Rewrite::Upper, "https://a.example/b"), of(Rewrite::Lower, "https://a.example/B")), (None, None), "another address");
    }
    #[test]
    fn a_whole_book_is_left_alone() {
        assert_eq!(of(Rewrite::Upper, &"a".repeat(FAR + 1)), None);
    }
}
