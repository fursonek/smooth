//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Polish,
    Chinese,
}

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set_language(language: Language) {
    LANGUAGE.store(
        match language {
            Language::English => 0,
            Language::Polish => 1,
            Language::Chinese => 2,
        },
        Ordering::Relaxed,
    );
}
pub fn language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Language::Polish,
        2 => Language::Chinese,
        _ => Language::English,
    }
}
pub fn set_polish(on: bool) {
    set_language(if on { Language::Polish } else { Language::English });
}
pub fn polish() -> bool {
    language() == Language::Polish
}
pub fn chinese() -> bool {
    language() == Language::Chinese
}

fn parse(lines: &'static str) -> HashMap<&'static str, &'static str> {
    lines.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn table_pl() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| parse(include_str!("pl.txt")))
}
fn table_zh() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| parse(include_str!("zh.txt")))
}

pub fn tr(en: &'static str) -> &'static str {
    match language() {
        Language::English => en,
        Language::Polish => table_pl().get(en).copied().unwrap_or(en),
        Language::Chinese => table_zh().get(en).copied().unwrap_or(en),
    }
}
pub fn known(en: &str) -> bool {
    table_pl().contains_key(en)
}
pub fn known_chinese(en: &str) -> bool {
    table_zh().contains_key(en)
}

/// `n` of something: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], "个应用")`.
/// Chinese has no plural forms, so it gets one word and the same spacing as the other languages.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], zh: &str) -> String {
    let word = match language() {
        Language::Chinese => zh,
        Language::Polish => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        Language::English if n == 1 => one,
        Language::English => many,
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const DAYS_ZH: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const SHORT_ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

pub fn weekday(w: usize) -> &'static str {
    match language() {
        Language::Polish => DAYS_PL[w % 7],
        Language::Chinese => DAYS_ZH[w % 7],
        Language::English => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match language() {
        Language::Polish => SHORT_PL[w % 7],
        Language::Chinese => SHORT_ZH[w % 7],
        Language::English => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match language() {
        Language::Polish => MONTHS_PL_NOM[i],
        Language::Chinese => MONTHS_ZH[i],
        Language::English => MONTHS[i],
    }
}
const MONTHS_ZH: [&str; 12] = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `2026年12月24日 星期四`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match language() {
        Language::Polish => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Language::Chinese => format!("{}年{}月{}日 {}", d.y, i + 1, d.d, weekday(d.weekday())),
        Language::English => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
    }
}
/// `December 2026` / `Grudzień 2026` / `2026年12月`.
pub fn month_year(y: i32, m: u8) -> String {
    if chinese() {
        format!("{y}年{}月", m.max(1))
    } else {
        format!("{} {}", month(m), y)
    }
}
/// A short date on the bar: `Thu 24` / `czw. 24` / `24日 周四`.
pub fn short_date(d: crate::date::Date) -> String {
    if chinese() {
        format!("{}日 {}", d.d, weekday_short(d.weekday()))
    } else {
        format!("{} {}", weekday_short(d.weekday()), d.d)
    }
}
/// The date and time together, as a tooltip or screen-reader name: `Thursday, December 24, 13:05`.
pub fn date_time(d: crate::date::Date, time: &str) -> String {
    if chinese() {
        format!("{} {}", long_date(d), time)
    } else {
        format!("{}, {}", long_date(d), time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p, "个文件");
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_polish(true);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_language(Language::Chinese);
        assert_eq!([f(1), f(2), f(12)], ["1 个文件", "2 个文件", "12 个文件"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "2026年12月24日 星期四");
        assert_eq!((month_year(2026, 12), short_date(crate::date::Date::new(2026, 12, 24))), ("2026年12月".into(), "24日 周四".into()));
        assert_eq!([weekday(0), weekday_short(0), month(12)], ["星期一", "周一", "12月"]);
        set_language(Language::English);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
    #[test]
    fn every_polish_entry_has_chinese() {
        let zh = parse(include_str!("zh.txt"));
        let bad: Vec<_> = include_str!("zh.txt").lines().filter(|l| !l.trim().is_empty() && !l.contains(" = ")).collect();
        assert!(bad.is_empty(), "{bad:?}");
        let missing: Vec<_> = table_pl().keys().filter(|k| !zh.contains_key(*k)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
