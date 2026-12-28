//! Filters in a search for files: `report ext:pdf,docx size:>10mb dm:week`.
use crate::date::Date;

/// The first and the last value that will do; `None` where there is no limit.
pub type Limits<T> = (Option<T>, Option<T>);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// What is left without the filters, with one space between the words.
    pub words: String,
    /// In small letters and without the dot. Nothing but letters and digits.
    pub exts: Vec<String>,
    /// Bytes. A size is never above what fits an `i64`.
    pub size: Limits<u64>,
    /// Days by the user's own clock.
    pub changed: Limits<Date>,
}

impl Query {
    pub fn filters(&self) -> bool {
        !self.exts.is_empty() || self.size != (None, None) || self.changed != (None, None)
    }
}

/// What starts with `ext:`, `size:` or `dm:` is never a word, not even while its value is unfinished or makes no sense: it is left out
/// then, so that what the other words find does not vanish and come back with every key. Any other colon (`C:\x`, `note:todo`) is part
/// of an ordinary word. The same filter twice narrows down (`size:>1mb size:<5mb`), except that `ext:` collects.
pub fn parse(text: &str, today: Date) -> Query {
    let mut q = Query::default();
    let mut words = vec![];
    for word in text.split_whitespace() {
        let low = word.to_lowercase();
        match low.split_once(':') {
            Some(("ext", v)) => q.exts.extend(v.split(',').map(|e| e.trim_start_matches(['*', '.'])).filter(|e| !e.is_empty() && e.chars().all(char::is_alphanumeric)).map(String::from)),
            Some(("size", v)) => {
                if let Some((lo, hi)) = limits(v, &size) {
                    // Nobody looks for a file of exactly so many bytes, so a size on its own is the least.
                    q.size = (lo.or(q.size.0), hi.filter(|_| lo != hi).or(q.size.1));
                }
            }
            Some(("dm", v)) => {
                if let Some((lo, hi)) = limits(v, &|s| days(s, today)) {
                    let date = |n: u64| Date::from_days(n as i64);
                    q.changed = (lo.map(date).or(q.changed.0), hi.map(date).or(q.changed.1));
                }
            }
            _ => words.push(word),
        }
    }
    q.words = words.join(" ");
    q
}

/// `>x`, `>=x`, `<x`, `<=x`, `x..y`, `x..`, `..y` or `x`, where `read` says from where to where an `x` reaches.
fn limits(v: &str, read: &dyn Fn(&str) -> Option<(u64, u64)>) -> Option<Limits<u64>> {
    let (lo, hi) = if let Some((a, b)) = v.split_once("..") {
        let end = |s: &str| if s.is_empty() { Some(None) } else { read(s).map(Some) };
        (end(a)?.map(|x| x.0), end(b)?.map(|x| x.1))
    } else if let Some(x) = v.strip_prefix(">=") {
        (Some(read(x)?.0), None)
    } else if let Some(x) = v.strip_prefix("<=") {
        (None, Some(read(x)?.1))
    } else if let Some(x) = v.strip_prefix('>') {
        (Some(read(x)?.1 + 1), None)
    } else if let Some(x) = v.strip_prefix('<') {
        (None, Some(read(x)?.0.checked_sub(1)?))
    } else {
        let (a, b) = read(v)?;
        (Some(a), Some(b))
    };
    // `1mb..5` is on its way to `1mb..5mb`.
    ((lo, hi) != (None, None) && lo.zip(hi).is_none_or(|(a, b)| a <= b)).then_some((lo, hi))
}

/// `500`, `500b`, `1.5kb`, `10m`. A kilobyte has 1024 bytes, as everywhere in Windows.
fn size(s: &str) -> Option<(u64, u64)> {
    let (n, unit) = s.split_at(s.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(s.len()));
    let unit = match unit {
        "" | "b" => 1u64,
        "k" | "kb" => 1 << 10,
        "m" | "mb" => 1 << 20,
        "g" | "gb" => 1 << 30,
        "t" | "tb" => 1 << 40,
        _ => return None,
    };
    let n = n.replace(',', ".").parse::<f64>().ok()? * unit as f64;
    (0.0..9e18).contains(&n).then_some((n as u64, n as u64))
}

/// `today`, `yesterday`, `2026-12-01`, `2026-12`, `2026`, and `week`, `month` and `year` for the last 7, 30 and 365 days, today included.
fn days(s: &str, today: Date) -> Option<(u64, u64)> {
    let (a, b) = match s {
        "today" => (today, today),
        "yesterday" => (today.add(-1), today.add(-1)),
        "week" => (today.add(-6), today),
        "month" => (today.add(-29), today),
        "year" => (today.add(-364), today),
        _ => ["", "-01", "-01-01"].iter().find_map(|rest| {
            let whole = format!("{s}{rest}");
            // `Date::parse` forgives what would be a guess here, such as `2026-1-05`.
            let d = Date::parse(&whole).filter(|d| d.key() == whole && (1970..3000).contains(&d.y))?;
            Some((d, if rest.is_empty() { d } else { d.add_months(if rest.len() == 3 { 1 } else { 12 }).add(-1) }))
        })?,
    };
    Some((a.days().try_into().ok()?, b.days().try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    fn q(text: &str) -> Query {
        parse(text, Date::new(2026, 12, 24))
    }
    fn dates(text: &str) -> (String, String) {
        let key = |d: Option<Date>| d.map_or("-".into(), |d| d.key());
        (key(q(text).changed.0), key(q(text).changed.1))
    }
    #[test]
    fn kinds_of_files() {
        assert_eq!(q("report ext:pdf"), Query { words: "report".into(), exts: vec!["pdf".into()], ..Default::default() });
        for t in ["ext:jpg,png", "EXT:.JPG,*.png", "ext:jpg ext:png", "ext:jpg,,png,", "ext:jpg,\",p*g,a\"b,png"] {
            assert_eq!(q(t).exts, ["jpg", "png"], "{t}");
        }
        assert_eq!(q("ext:7z").exts, ["7z"]);
    }
    #[test]
    fn sizes() {
        for (t, want) in [
            ("size:>10mb", (Some(10 * MB + 1), None)),
            ("size:>=10MB", (Some(10 * MB), None)),
            ("size:<500kb", (None, Some(500 * KB - 1))),
            ("size:<=500k", (None, Some(500 * KB))),
            ("size:1mb..5mb", (Some(MB), Some(5 * MB))),
            ("size:1mb..", (Some(MB), None)),
            ("size:..5mb", (None, Some(5 * MB))),
            ("size:10mb", (Some(10 * MB), None)),
            ("size:1.5gb", (Some(1536 * MB), None)),
            ("size:1,5gb", (Some(1536 * MB), None)),
            ("size:>=2t", (Some(2 * MB * MB), None)),
            ("size:>100", (Some(101), None)),
            ("size:>1mb size:<5mb", (Some(MB + 1), Some(5 * MB - 1))),
        ] {
            assert_eq!(q(t).size, want, "{t}");
            assert!(q(t).filters() && q(t).words.is_empty(), "{t}");
        }
    }
    #[test]
    fn dates_of_the_last_change() {
        for (t, from, to) in [
            ("dm:today", "2026-12-24", "2026-12-24"),
            ("dm:Yesterday", "2026-12-23", "2026-12-23"),
            ("dm:week", "2026-12-18", "2026-12-24"),
            ("dm:month", "2026-11-25", "2026-12-24"),
            ("dm:year", "2025-12-25", "2026-12-24"),
            ("dm:<week", "-", "2026-12-17"),
            ("dm:2026", "2026-01-01", "2026-12-31"),
            ("dm:2026-12", "2026-12-01", "2026-12-31"),
            ("dm:2024-02", "2024-02-01", "2024-02-29"),
            ("dm:2026-12-01", "2026-12-01", "2026-12-01"),
            ("dm:>2026-12-01", "2026-12-02", "-"),
            ("dm:>=2026-12-01", "2026-12-01", "-"),
            ("dm:>2026-11", "2026-12-01", "-"),
            ("dm:<2026-12", "-", "2026-11-30"),
            ("dm:<=2026-12", "-", "2026-12-31"),
            ("dm:2026-11-01..2026-11-30", "2026-11-01", "2026-11-30"),
            ("dm:2026-10..2026-11", "2026-10-01", "2026-11-30"),
            ("dm:2026-11..today", "2026-11-01", "2026-12-24"),
        ] {
            assert_eq!(dates(t), (from.into(), to.into()), "{t}");
        }
        assert_eq!(parse("dm:yesterday", Date::new(2027, 1, 1)).changed.0, Some(Date::new(2026, 12, 31)));
    }
    #[test]
    fn a_filter_that_is_not_finished_is_not_there() {
        for t in [
            "ext:",
            "ext:,",
            "ext:.",
            "ext:\"",
            "ext:p*f",
            "size:",
            "size:>",
            "size:abc",
            "size:10xb",
            "size:-5",
            "size:<0",
            "size:..",
            "size:5mb..1mb",
            "size:1mb..5",
            "size:.",
            "size:1e9",
            "size:inf",
            "size:>99999999999999tb",
            "size:5%",
            "dm:",
            "dm:foo",
            "dm:>",
            "dm:202",
            "dm:2026-",
            "dm:2026-1",
            "dm:2026-13",
            "dm:2026-12-",
            "dm:2026-12-1",
            "dm:2026-02-30",
            "dm:2026-12-011",
            "dm:99999",
            "dm:0000",
            "dm:<1970",
            "dm:..",
            "dm:2026-12..2026-11",
            "dm:2026-12-01\"",
            "dm:±2026",
        ] {
            assert_eq!(q(t), Query::default(), "{t}");
            assert_eq!(q(&format!("tax {t}  report")), Query { words: "tax report".into(), ..Default::default() }, "{t}");
        }
    }
    #[test]
    fn other_colons_are_ordinary_words() {
        for t in [r"C:\x", "note:todo", "https://a.b/ext:pdf", "\"ext:pdf\"", "next:pdf", ":", "::", "ext", "size", "Zażółć: 😀"] {
            assert_eq!(q(t), Query { words: t.into(), ..Default::default() }, "{t}");
        }
        assert!(!q("").filters() && !q("report").filters());
    }
    #[test]
    fn all_of_them_together() {
        let x = q("ext:pdf  Annual size:>1mb report dm:2026-12");
        assert_eq!((x.words.as_str(), x.exts.len(), x.size), ("Annual report", 1, (Some(MB + 1), None)));
        assert_eq!(x.changed, (Some(Date::new(2026, 12, 1)), Some(Date::new(2026, 12, 31))));
    }
}
