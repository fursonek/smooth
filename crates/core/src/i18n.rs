//! English is the source language; the key is the English text itself. Every other language is
//! one text file next to this module, with one `English = translation` line per entry.
use crate::config::Lang;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

static LANGUAGE: AtomicU8 = AtomicU8::new(lang_code(Lang::En));

const fn lang_code(lang: Lang) -> u8 {
    match lang {
        Lang::Auto | Lang::En => 0,
        Lang::Pl => 1,
        Lang::Zh => 2,
    }
}

/// Chooses the language of every `tr` and date call. `Auto` is resolved by the caller; here it
/// falls back to English.
pub fn set_language(lang: Lang) {
    LANGUAGE.store(lang_code(lang), Ordering::Relaxed);
}
pub fn language() -> Lang {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Lang::Pl,
        2 => Lang::Zh,
        _ => Lang::En,
    }
}
pub fn polish() -> bool {
    language() == Lang::Pl
}
pub fn chinese() -> bool {
    language() == Lang::Zh
}
pub fn language_code() -> &'static str {
    match language() {
        Lang::Pl => "pl",
        Lang::Zh => "zh",
        _ => "en",
    }
}

fn load(text: &'static str) -> HashMap<&'static str, &'static str> {
    text.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn polish_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| load(include_str!("pl.txt")))
}
fn chinese_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| load(include_str!("zh.txt")))
}
fn translated(table: &'static HashMap<&'static str, &'static str>, en: &'static str) -> &'static str {
    table.get(en).copied().unwrap_or(en)
}

pub fn tr(en: &'static str) -> &'static str {
    match language() {
        Lang::Pl => translated(polish_table(), en),
        Lang::Zh => translated(chinese_table(), en),
        Lang::Auto | Lang::En => en,
    }
}
/// Whether every bundled translation has an entry for this English key.
pub fn known(en: &str) -> bool {
    polish_table().contains_key(en) && chinese_table().contains_key(en)
}

/// `n` of something: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], "个应用")`.
/// Polish chooses one of three forms; Chinese does not inflect, so it has one form.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], zh: &str) -> String {
    let word = match language() {
        Lang::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        Lang::Zh => zh,
        Lang::Auto | Lang::En => {
            if n == 1 {
                one
            } else {
                many
            }
        }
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
        Lang::Pl => DAYS_PL[w % 7],
        Lang::Zh => DAYS_ZH[w % 7],
        Lang::Auto | Lang::En => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match language() {
        Lang::Pl => SHORT_PL[w % 7],
        Lang::Zh => SHORT_ZH[w % 7],
        Lang::Auto | Lang::En => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match language() {
        Lang::Pl => MONTHS_PL_NOM[i],
        Lang::Zh => MONTHS_ZH[i],
        Lang::Auto | Lang::En => MONTHS[i],
    }
}
/// Month and year for headings: `December 2026`, `Grudzień 2026`, `2026年12月`.
pub fn month_year(y: i32, m: u8) -> String {
    if language() == Lang::Zh {
        format!("{y}年{}", month(m))
    } else {
        format!("{} {y}", month(m))
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `2026年12月24日 星期四`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match language() {
        Lang::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Lang::Zh => format!("{}年{}月{}日 {}", d.y, d.m, d.d, weekday(d.weekday())),
        Lang::Auto | Lang::En => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
    }
}
/// A full date next to a clock time, with the punctuation of the current language.
pub fn date_time(d: crate::date::Date, time: &str) -> String {
    if language() == Lang::Zh {
        format!("{} {time}", long_date(d))
    } else {
        format!("{}, {time}", long_date(d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::Date;

    #[test]
    fn translations_plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p, "个文件");
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_language(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_language(Lang::En);
        assert_eq!(long_date(Date::new(2026, 12, 24)), "Thursday, December 24");
        set_language(Lang::Zh);
        assert_eq!(tr("Copy"), "复制");
        assert_eq!(tr("unknown key"), "unknown key");
        assert!(known("Copy") && !known("unknown key"));
        assert_eq!(language_code(), "zh");
        assert_eq!(plural(1, "file", "files", ["plik", "pliki", "plików"], "个文件"), "1 个文件");
        assert_eq!(plural(5, "file", "files", ["plik", "pliki", "plików"], "个文件"), "5 个文件");
        assert_eq!(long_date(Date::new(2026, 12, 24)), "2026年12月24日 星期四");
        assert_eq!(date_time(Date::new(2026, 12, 24), "14:05"), "2026年12月24日 星期四 14:05");
        assert_eq!(month_year(2026, 12), "2026年12月");
        assert_eq!((0..7).map(|d| weekday_short(d)).collect::<Vec<_>>(), ["周一", "周二", "周三", "周四", "周五", "周六", "周日"]);
        set_language(Lang::En);
    }
}
