//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// The language of the interface. `Auto` is resolved by the shell before this module is told anything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    En,
    Pl,
    Zh,
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    LANG.store(
        match lang {
            Lang::En => 0,
            Lang::Pl => 1,
            Lang::Zh => 2,
        },
        Ordering::Relaxed,
    );
}
pub fn lang() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::Pl,
        2 => Lang::Zh,
        _ => Lang::En,
    }
}
pub fn polish() -> bool {
    lang() == Lang::Pl
}
pub fn chinese() -> bool {
    lang() == Lang::Zh
}

fn parse(text: &'static str) -> HashMap<&'static str, &'static str> {
    text.lines().filter_map(|l| l.split_once(" = ")).collect()
}

fn polish_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| parse(include_str!("pl.txt")))
}
fn chinese_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| parse(include_str!("zh.txt")))
}
fn table() -> &'static HashMap<&'static str, &'static str> {
    if chinese() {
        chinese_table()
    } else {
        polish_table()
    }
}

pub fn tr(en: &'static str) -> &'static str {
    if lang() == Lang::En {
        en
    } else {
        table().get(en).copied().unwrap_or(en)
    }
}
/// Whether every language has this text; the test in `search.rs` uses it to catch a forgotten one.
pub fn known(en: &str) -> bool {
    polish_table().contains_key(en) && chinese_table().contains_key(en)
}

/// `n` of something, with Polish plural forms and the Chinese word that follows the number:
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], "个应用")`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], zh: &str) -> String {
    if chinese() {
        // Chinese has no plural forms and no space between the number and what it counts.
        return format!("{n}{zh}");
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
const MONTHS_ZH: [&str; 12] = ["一月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月", "十一月", "十二月"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const DAYS_ZH: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const SHORT_ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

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
    } else if chinese() {
        MONTHS_ZH[i]
    } else {
        MONTHS[i]
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `星期四，12月24日`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    if polish() {
        format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i])
    } else if chinese() {
        format!("{}，{}月{}日", weekday(d.weekday()), i + 1, d.d)
    } else {
        format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d)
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
        set(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set(Lang::Zh);
        assert_eq!([f(1), f(3), f(0)], ["1个文件", "3个文件", "0个文件"].map(String::from));
        assert_eq!(tr("Settings"), "设置");
        assert_eq!(tr("Not in either file"), "Not in either file");
        assert_eq!(weekday(3), "星期四");
        assert_eq!(month(12), "十二月");
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "星期四，12月24日");
        set(Lang::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
        assert_eq!(tr("Settings"), "Settings");
    }
}
