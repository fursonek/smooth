//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Pl,
    Zh,
}

// 0 = English, 1 = Polish, 2 = Chinese.
static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(l: Lang) {
    LANG.store(
        match l {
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
pub fn set_polish(on: bool) {
    set_lang(if on { Lang::Pl } else { Lang::En });
}
pub fn polish() -> bool {
    lang() == Lang::Pl
}
pub fn chinese() -> bool {
    lang() == Lang::Zh
}

fn pl_table() -> &'static HashMap<&'static str, &'static str> {
    static PL: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    PL.get_or_init(|| include_str!("pl.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}
fn zh_table() -> &'static HashMap<&'static str, &'static str> {
    static ZH: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    ZH.get_or_init(|| include_str!("zh.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}
fn table() -> &'static HashMap<&'static str, &'static str> {
    if chinese() {
        zh_table()
    } else {
        pl_table()
    }
}

pub fn tr(en: &'static str) -> &'static str {
    if chinese() {
        zh_table().get(en).copied().unwrap_or(en)
    } else if polish() {
        pl_table().get(en).copied().unwrap_or(en)
    } else {
        en
    }
}
pub fn known(en: &str) -> bool {
    table().contains_key(en)
}

fn plural_in(l: Lang, n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    let word = if l == Lang::Zh {
        zh_table().get(many).copied().unwrap_or(many)
    } else if l == Lang::Pl {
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

/// `n` of something, with Polish plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    plural_in(lang(), n, one, many, pl)
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_ZH: [&str; 12] = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const DAYS_ZH: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const SHORT_ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

pub fn weekday(w: usize) -> &'static str {
    if chinese() {
        DAYS_ZH[w % 7]
    } else if polish() {
        DAYS_PL[w % 7]
    } else {
        DAYS[w % 7]
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    if chinese() {
        SHORT_ZH[w % 7]
    } else if polish() {
        SHORT_PL[w % 7]
    } else {
        &DAYS[w % 7][..3]
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    if chinese() {
        MONTHS_ZH[i]
    } else if polish() {
        MONTHS_PL_NOM[i]
    } else {
        MONTHS[i]
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `12月24日 星期四`.
fn long_date_in(l: Lang, d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    if l == Lang::Zh {
        format!("{}{}日 {}", MONTHS_ZH[i], d.d, DAYS_ZH[d.weekday()])
    } else if l == Lang::Pl {
        format!("{}, {} {}", DAYS_PL[d.weekday()], d.d, MONTHS_PL[i])
    } else {
        format!("{}, {} {}", DAYS[d.weekday()], MONTHS[i], d.d)
    }
}
pub fn long_date(d: crate::date::Date) -> String {
    long_date_in(lang(), d)
}

#[cfg(test)]
mod tests {
    use super::*;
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
    #[test]
    fn chinese_strings_and_dates() {
        // Pure checks: the language is passed in, so this test does not touch the global one.
        assert_eq!(zh_table().get("Close").copied(), Some("关闭"));
        assert_eq!(plural_in(Lang::Zh, 3, "window", "windows", ["okno", "okna", "okien"]), "3 个窗口");
        assert_eq!(long_date_in(Lang::Zh, crate::date::Date::new(2026, 12, 24)), "12月24日 星期四");
    }
}
