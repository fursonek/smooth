//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Pl,
    Zh,
}
static LANG: AtomicUsize = AtomicUsize::new(0);

pub fn set_lang(l: Lang) {
    LANG.store(l as usize, Ordering::Relaxed);
}
pub fn lang() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::Pl,
        2 => Lang::Zh,
        _ => Lang::En,
    }
}
/// The decimal comma and the Polish plural rules; kept because views ask about it directly.
pub fn polish() -> bool {
    lang() == Lang::Pl
}

static T_PL: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
fn pl_table() -> &'static HashMap<&'static str, &'static str> {
    T_PL.get_or_init(|| include_str!("pl.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}
static T_ZH: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
fn zh_table() -> &'static HashMap<&'static str, &'static str> {
    T_ZH.get_or_init(|| include_str!("zh.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    match lang() {
        Lang::Pl => pl_table().get(en).copied().unwrap_or(en),
        Lang::Zh => zh_table().get(en).copied().unwrap_or(en),
        Lang::En => en,
    }
}
pub fn known(en: &str) -> bool {
    pl_table().contains_key(en) || zh_table().contains_key(en)
}

/// `n` of something, with the Polish and Chinese forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], "应用")`.
/// Chinese does not inflect, so `zh` is used for every `n`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], zh: &str) -> String {
    let word = match lang() {
        Lang::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        Lang::Zh => zh,
        Lang::En if n == 1 => one,
        Lang::En => many,
    };
    format!("{n} {word}")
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
    match lang() {
        Lang::Pl => DAYS_PL[w % 7],
        Lang::Zh => DAYS_ZH[w % 7],
        Lang::En => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match lang() {
        Lang::Pl => SHORT_PL[w % 7],
        Lang::Zh => SHORT_ZH[w % 7],
        Lang::En => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match lang() {
        Lang::Pl => MONTHS_PL_NOM[i],
        Lang::Zh => MONTHS_ZH[i],
        Lang::En => MONTHS[i],
    }
}
/// `December 2026` / `Grudzień 2026` / `2026年12月` — the Chinese way puts the year first.
pub fn month_year(m: u8, y: i32) -> String {
    let i = (m.max(1) as usize - 1) % 12;
    match lang() {
        Lang::Pl => format!("{} {y}", MONTHS_PL_NOM[i]),
        Lang::Zh => format!("{y}年{}", MONTHS_ZH[i]),
        Lang::En => format!("{} {y}", MONTHS[i]),
    }
}
/// Polish names of days are written small, but not at the beginning of a line. Chinese has no case.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `12月24日 星期四`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match lang() {
        Lang::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Lang::Zh => format!("{}月{}日 {}", d.m, d.d, weekday(d.weekday())),
        Lang::En => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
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
        set_lang(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_lang(Lang::Zh);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "12月24日 星期四");
        assert_eq!([f(1), f(5)], ["1 个文件", "5 个文件"].map(String::from));
        assert_eq!(weekday(0), "星期一");
        assert_eq!(month_year(12, 2026), "2026年12月");
        set_lang(Lang::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
        assert_eq!(month_year(12, 2026), "December 2026");
    }
}
