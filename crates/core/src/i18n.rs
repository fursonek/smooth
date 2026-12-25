//! English is the source language; the key is the English text itself.
use crate::config::Lang;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// The place of the language in `Lang::ALL`.
static NOW: AtomicU8 = AtomicU8::new(Lang::En as u8);

/// `Auto` has no words of its own and counts as English; whoever knows Windows resolves it first.
pub fn set(l: Lang) {
    NOW.store(if l == Lang::Auto { Lang::En } else { l } as u8, Ordering::Relaxed);
}
pub fn lang() -> Lang {
    Lang::ALL[NOW.load(Ordering::Relaxed) as usize]
}

impl Lang {
    /// What the language calls itself.
    pub fn name(self) -> &'static str {
        match self {
            Lang::Auto => tr("Automatic"),
            Lang::En => "English",
            Lang::Pl => "Polski",
            Lang::ZhTw => "繁體中文",
            Lang::ZhCn => "简体中文",
            Lang::Ja => "日本語",
            Lang::Ko => "한국어",
        }
    }
    /// The tag Windows knows it by. Han characters look different in each of these, so the renderer needs it too.
    pub fn tag(self) -> &'static str {
        match self {
            Lang::Auto | Lang::En => "en",
            Lang::Pl => "pl",
            Lang::ZhTw => "zh-TW",
            Lang::ZhCn => "zh-CN",
            Lang::Ja => "ja",
            Lang::Ko => "ko",
        }
    }
    /// The language for a tag of Windows like `zh-Hant-HK` or `pl-PL`; `None` when there is no translation.
    pub fn from_tag(tag: &str) -> Option<Lang> {
        let tag = tag.to_lowercase();
        let mut parts = tag.split(['-', '_']);
        Some(match parts.next()? {
            "en" => Lang::En,
            "pl" => Lang::Pl,
            "ja" => Lang::Ja,
            "ko" => Lang::Ko,
            "zh" => {
                let rest: Vec<_> = parts.collect();
                // The script decides; without one, the region does.
                let old = rest.contains(&"hant") || (!rest.contains(&"hans") && rest.iter().any(|p| ["tw", "hk", "mo"].contains(p)));
                if old {
                    Lang::ZhTw
                } else {
                    Lang::ZhCn
                }
            }
            _ => return None,
        })
    }
}

type Table = HashMap<&'static str, &'static str>;

fn table(l: Lang) -> Option<&'static Table> {
    static T: [OnceLock<Table>; Lang::ALL.len()] = [const { OnceLock::new() }; Lang::ALL.len()];
    let text = match l {
        Lang::Auto | Lang::En => return None,
        Lang::Pl => include_str!("pl.txt"),
        Lang::ZhTw => include_str!("zh-tw.txt"),
        Lang::ZhCn => include_str!("zh-cn.txt"),
        Lang::Ja => include_str!("ja.txt"),
        Lang::Ko => include_str!("ko.txt"),
    };
    Some(T[l as usize].get_or_init(|| text.lines().filter_map(|l| l.split_once(" = ")).collect()))
}

pub fn tr(en: &'static str) -> &'static str {
    table(lang()).and_then(|t| t.get(en).copied()).unwrap_or(en)
}
/// Whether `l` has its own words for a text. English always does.
pub fn known(l: Lang, en: &str) -> bool {
    table(l).is_none_or(|t| t.contains_key(en))
}

/// A translated text and what follows it: `in` and `5 min`. A language that wants the value elsewhere has `{}` in its text.
pub fn with(text: &str, value: &str) -> String {
    if text.contains("{}") {
        text.replace("{}", value)
    } else {
        format!("{text} {value}")
    }
}
/// The same for a text that comes after its value: `3h` and `left`.
pub fn after(value: &str, text: &str) -> String {
    if text.contains("{}") {
        text.replace("{}", value)
    } else {
        format!("{value} {text}")
    }
}

/// `n` of something, with Polish plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
/// The other languages have one form, in their files under the English plural.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    let word = match lang() {
        Lang::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        l => match table(l).and_then(|t| t.get(many)) {
            Some(w) => w,
            None if n == 1 => one,
            None => many,
        },
    };
    format!("{n} {word}")
}

/// A number the way it is written in the language: `1.5` or `1,5`.
pub fn decimal(s: String) -> String {
    if lang() == Lang::Pl {
        s.replace('.', ",")
    } else {
        s
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];

const DAYS_ZH: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const SHORT_ZH_TW: [&str; 7] = ["週一", "週二", "週三", "週四", "週五", "週六", "週日"];
const SHORT_ZH_CN: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
const DAYS_JA: [&str; 7] = ["月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日", "日曜日"];
const SHORT_JA: [&str; 7] = ["月", "火", "水", "木", "金", "土", "日"];
const DAYS_KO: [&str; 7] = ["월요일", "화요일", "수요일", "목요일", "금요일", "토요일", "일요일"];
const SHORT_KO: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

pub fn weekday(w: usize) -> &'static str {
    let names = match lang() {
        Lang::Auto | Lang::En => DAYS,
        Lang::Pl => DAYS_PL,
        // Written the same in both.
        Lang::ZhTw | Lang::ZhCn => DAYS_ZH,
        Lang::Ja => DAYS_JA,
        Lang::Ko => DAYS_KO,
    };
    names[w % 7]
}
pub fn weekday_short(w: usize) -> &'static str {
    let names = match lang() {
        Lang::Auto | Lang::En => return &DAYS[w % 7][..3],
        Lang::Pl => SHORT_PL,
        Lang::ZhTw => SHORT_ZH_TW,
        Lang::ZhCn => SHORT_ZH_CN,
        Lang::Ja => SHORT_JA,
        Lang::Ko => SHORT_KO,
    };
    names[w % 7]
}
/// `December 2026` / `2026年12月`.
pub fn month_year(y: i32, m: u8) -> String {
    let i = (m.max(1) as usize - 1) % 12;
    match lang() {
        Lang::Auto | Lang::En => format!("{} {y}", MONTHS[i]),
        Lang::Pl => format!("{} {y}", MONTHS_PL_NOM[i]),
        Lang::ZhTw | Lang::ZhCn | Lang::Ja => format!("{y}年{}月", i + 1),
        Lang::Ko => format!("{y}년 {}월", i + 1),
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `12月24日 星期四`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    let day = weekday(d.weekday());
    match lang() {
        Lang::Auto | Lang::En => format!("{day}, {} {}", MONTHS[i], d.d),
        Lang::Pl => format!("{day}, {} {}", d.d, MONTHS_PL[i]),
        Lang::ZhTw | Lang::ZhCn | Lang::Ja => format!("{}月{}日 {day}", i + 1, d.d),
        Lang::Ko => format!("{}월 {}일 {day}", i + 1, d.d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        let day = crate::date::Date::new(2026, 12, 24);
        for (l, date, month, files) in [
            (Lang::ZhTw, "12月24日 星期四", "2026年12月", "3 個視窗"),
            (Lang::ZhCn, "12月24日 星期四", "2026年12月", "3 个窗口"),
            (Lang::Ja, "12月24日 木曜日", "2026年12月", "3 個のウィンドウ"),
            (Lang::Ko, "12월 24일 목요일", "2026년 12월", "3 개의 창"),
            // Last, because the other tests expect English.
            (Lang::En, "Thursday, December 24", "December 2026", "3 windows"),
        ] {
            set(l);
            assert_eq!((long_date(day), month_year(2026, 12), plural(3, "window", "windows", p)), (date.into(), month.into(), files.into()));
        }
    }
    #[test]
    fn tags_of_windows() {
        let l = Lang::from_tag;
        assert_eq!(["zh-TW", "zh-HK", "zh-Hant-MO", "zh-Hant"].map(l), [Some(Lang::ZhTw); 4]);
        assert_eq!(["zh-CN", "zh-SG", "zh-Hans-HK", "zh"].map(l), [Some(Lang::ZhCn); 4]);
        assert_eq!([l("ja-JP"), l("ko-KR"), l("pl-PL"), l("en-GB")], [Lang::Ja, Lang::Ko, Lang::Pl, Lang::En].map(Some));
        assert_eq!([l("de-DE"), l("")], [None, None]);
        assert!(Lang::ALL[1..].iter().all(|&x| l(x.tag()) == Some(x)));
    }
    /// The files cannot drift apart: the same texts, once each, with the same places to fill in.
    #[test]
    fn files_agree() {
        // Where the value goes is up to these, see `with` and `after`.
        const FREE: [&str; 11] =
            ["in", "left", "Code from", "Search with", "resets in", "at this pace runs out in", "Last seen", "looked at", "This is", "Found:", "Smooth cannot change its own file:"];
        let pl = table(Lang::Pl).unwrap();
        for &l in &Lang::ALL[2..] {
            let t = table(l).unwrap();
            let missing: Vec<_> = pl.keys().filter(|k| !t.contains_key(*k)).collect();
            assert!(missing.is_empty(), "{l:?}: {missing:?}");
            for (k, v) in t {
                assert!(!v.trim().is_empty(), "{l:?}: {k}");
                assert!(FREE.contains(k) || k.matches("{}").count() == v.matches("{}").count(), "{l:?}: {k}");
            }
        }
    }
    #[test]
    fn values_find_their_place() {
        assert_eq!((with("in", "5 min"), with("{} 後", "5 min")), ("in 5 min".into(), "5 min 後".into()));
        assert_eq!((after("3h", "left"), after("3h", "剩餘 {}")), ("3h left".into(), "剩餘 3h".into()));
    }
}
