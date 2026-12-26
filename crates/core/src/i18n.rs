//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    En,
    Pl,
    Zh,
}

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set_language(lang: Language) {
    LANGUAGE.store(lang as u8, Ordering::Relaxed);
}
pub fn language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Language::Pl,
        2 => Language::Zh,
        _ => Language::En,
    }
}
pub fn polish() -> bool {
    language() == Language::Pl
}

fn table(lang: Language) -> &'static HashMap<&'static str, &'static str> {
    fn parse(text: &'static str) -> HashMap<&'static str, &'static str> {
        text.lines().filter_map(|l| l.split_once(" = ")).collect()
    }
    static PL: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static ZH: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static EN: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    match lang {
        Language::Pl => PL.get_or_init(|| parse(include_str!("pl.txt"))),
        Language::Zh => ZH.get_or_init(|| parse(include_str!("zh.txt"))),
        Language::En => EN.get_or_init(HashMap::new),
    }
}

pub fn tr(en: &'static str) -> &'static str {
    match language() {
        Language::En => en,
        lang => table(lang).get(en).copied().unwrap_or(en),
    }
}
pub fn known(en: &str, lang: Language) -> bool {
    lang == Language::En || table(lang).contains_key(en)
}

/// `n` of something, with Polish plural forms and the Chinese measure word:
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], "个应用")`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], zh: &str) -> String {
    let word = match language() {
        Language::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        Language::Zh => zh,
        Language::En if n == 1 => one,
        Language::En => many,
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
    match language() {
        Language::Pl => DAYS_PL[w % 7],
        Language::Zh => DAYS_ZH[w % 7],
        Language::En => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match language() {
        Language::Pl => SHORT_PL[w % 7],
        Language::Zh => SHORT_ZH[w % 7],
        Language::En => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match language() {
        Language::Pl => MONTHS_PL_NOM[i],
        Language::Zh => MONTHS_ZH[i],
        Language::En => MONTHS[i],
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
    match language() {
        Language::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Language::Zh => format!("{}{}日 {}", MONTHS_ZH[i], d.d, weekday(d.weekday())),
        Language::En => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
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
        set_language(Language::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_language(Language::Zh);
        assert_eq!([f(1), f(3)], ["1 个文件", "3 个文件"].map(String::from));
        assert_eq!((0..7).map(weekday).collect::<String>(), "星期一星期二星期三星期四星期五星期六星期日");
        assert_eq!((0..7).map(weekday_short).collect::<String>(), "周一周二周三周四周五周六周日");
        assert_eq!(month(12), "12月");
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "12月24日 星期四");
        assert_eq!(tr("Quick settings"), "快速设置");
        set_language(Language::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
    #[test]
    fn tables_have_the_same_keys() {
        let keys = |text: &'static str| text.lines().filter_map(|l| l.split_once(" = ")).map(|(k, _)| k).collect::<std::collections::HashSet<_>>();
        assert_eq!(keys(include_str!("pl.txt")), keys(include_str!("zh.txt")));
    }
}
