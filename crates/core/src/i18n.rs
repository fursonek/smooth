//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

const ENGLISH: u8 = 0;
const POLISH: u8 = 1;
const CHINESE: u8 = 2;
static LANG: AtomicU8 = AtomicU8::new(ENGLISH);

fn set(lang: u8) {
    LANG.store(lang, Ordering::Relaxed);
}
pub fn set_english() {
    set(ENGLISH);
}
pub fn set_polish(on: bool) {
    set(if on { POLISH } else { ENGLISH });
}
/// Traditional Chinese, as it is written in Taiwan.
pub fn set_chinese() {
    set(CHINESE);
}
pub fn polish() -> bool {
    LANG.load(Ordering::Relaxed) == POLISH
}
pub fn chinese() -> bool {
    LANG.load(Ordering::Relaxed) == CHINESE
}
/// The language tag for fonts, so that Han characters get the shapes of the right region.
pub fn tag() -> &'static str {
    if chinese() {
        "zh-TW"
    } else {
        ""
    }
}

type Table = HashMap<&'static str, &'static str>;
fn read(text: &'static str) -> Table {
    text.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| read(include_str!("pl.txt")))
}
fn table_zh() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| read(include_str!("zh-tw.txt")))
}

pub fn tr(en: &'static str) -> &'static str {
    if polish() {
        table().get(en).copied().unwrap_or(en)
    } else if chinese() {
        table_zh().get(en).copied().unwrap_or(en)
    } else {
        en
    }
}
/// "Later" on a button that puts something off. Chinese has another word for this than for the later days of a calendar.
pub fn not_now() -> &'static str {
    if chinese() {
        "稍後"
    } else {
        tr("Later")
    }
}
pub fn known(en: &str) -> bool {
    table().contains_key(en) && table_zh().contains_key(en)
}

/// What is counted, in Chinese, with `#` for the number.
fn counted_zh(many: &str) -> Option<&'static str> {
    Some(match many {
        "windows" => "# 個視窗",
        "agents wait for you" => "# 個 AI 代理在等你",
        "agents at work" => "# 個 AI 代理工作中",
        "items" => "# 個項目",
        "characters" => "# 個字元",
        "days" => "# 天前",
        "accounts with limits" => "# 個有額度資料的帳號",
        "resets left to use" => "還可重設 # 次",
        _ => return None,
    })
}

/// `n` of something, with Polish plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    if let Some(what) = counted_zh(many).filter(|_| chinese()) {
        return what.replace('#', &n.to_string());
    }
    let word = if polish() {
        match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        }
    } else if n == 1 {
        one
    } else {
        many
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const DAYS_ZH: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const SHORT_ZH: [&str; 7] = ["週一", "週二", "週三", "週四", "週五", "週六", "週日"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];

pub fn weekday(w: usize) -> &'static str {
    if polish() {
        DAYS_PL[w % 7]
    } else if chinese() {
        DAYS_ZH[w % 7]
    } else {
        DAYS[w % 7]
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    if polish() {
        SHORT_PL[w % 7]
    } else if chinese() {
        SHORT_ZH[w % 7]
    } else {
        &DAYS[w % 7][..3]
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    if polish() {
        MONTHS_PL_NOM[i]
    } else {
        MONTHS[i]
    }
}
/// `December 2026` / `2026 年 12 月`.
pub fn month_title(d: crate::date::Date) -> String {
    if chinese() {
        format!("{} 年 {} 月", d.y, d.m)
    } else {
        format!("{} {}", month(d.m), d.y)
    }
}
/// The day on the bar: `Thu 24` / `12/24 週四`.
pub fn short_date(d: crate::date::Date) -> String {
    let w = weekday_short(d.weekday());
    if chinese() {
        format!("{}/{} {w}", d.m, d.d)
    } else {
        format!("{w} {}", d.d)
    }
}
fn long_zh(d: crate::date::Date) -> String {
    format!("{} 月 {} 日 {}", d.m, d.d, DAYS_ZH[d.weekday() % 7])
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    if polish() {
        format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i])
    } else if chinese() {
        long_zh(d)
    } else {
        format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chinese_is_complete() {
        let (pl, zh) = (table(), table_zh());
        assert_eq!(include_str!("zh-tw.txt").lines().count(), zh.len());
        for (en, t) in zh {
            assert!(pl.contains_key(en), "{en}");
            assert_eq!(en.matches("{}").count(), t.matches("{}").count(), "{en}");
        }
        assert_eq!(pl.len(), zh.len());
        assert_eq!(counted_zh("resets left to use"), Some("還可重設 # 次"));
        assert_eq!(long_zh(crate::date::Date::new(2026, 12, 24)), "12 月 24 日 星期四");
    }
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_polish(true);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_polish(false);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
}
