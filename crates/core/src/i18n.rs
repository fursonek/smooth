//! English is the source language; the key is the English text itself.
use crate::config::Lang;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

static LANGUAGE: AtomicU8 = AtomicU8::new(Lang::En as u8);

pub fn set_language(lang: Lang) {
    LANGUAGE.store(lang as u8, Ordering::Relaxed);
}
pub fn language() -> Lang {
    match LANGUAGE.load(Ordering::Relaxed) {
        n if n == Lang::Pl as u8 => Lang::Pl,
        n if n == Lang::Ru as u8 => Lang::Ru,
        _ => Lang::En,
    }
}
pub fn decimal_comma() -> bool {
    matches!(language(), Lang::Pl | Lang::Ru)
}
pub fn language_tag() -> &'static str {
    match language() {
        Lang::Pl => "pl",
        Lang::Ru => "ru",
        _ => "en",
    }
}

type Table = HashMap<&'static str, &'static str>;
fn table(lang: Lang) -> &'static Table {
    static PL: OnceLock<Table> = OnceLock::new();
    static RU: OnceLock<Table> = OnceLock::new();
    let (cache, data) = if lang == Lang::Ru { (&RU, include_str!("ru.txt")) } else { (&PL, include_str!("pl.txt")) };
    cache.get_or_init(|| data.lines().filter_map(|l| l.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    match language() {
        lang @ (Lang::Pl | Lang::Ru) => table(lang).get(en).copied().unwrap_or(en),
        _ => en,
    }
}
pub fn known(en: &str) -> bool {
    table(Lang::Pl).contains_key(en) && table(Lang::Ru).contains_key(en)
}

/// The singular, few and many forms are supplied in that order for Polish and Russian.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], ru: [&str; 3]) -> String {
    let word = match language() {
        Lang::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        Lang::Ru => match (n % 10, n % 100) {
            (1, t) if t != 11 => ru[0],
            (2..=4, t) if !(12..=14).contains(&t) => ru[1],
            _ => ru[2],
        },
        _ if n == 1 => one,
        _ => many,
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MONTHS_RU_NOM: [&str; 12] = ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];

const DAYS_RU: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
const SHORT_RU: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];

pub fn weekday(w: usize) -> &'static str {
    match language() {
        Lang::Pl => DAYS_PL[w % 7],
        Lang::Ru => DAYS_RU[w % 7],
        _ => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match language() {
        Lang::Pl => SHORT_PL[w % 7],
        Lang::Ru => SHORT_RU[w % 7],
        _ => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match language() {
        Lang::Pl => MONTHS_PL_NOM[i],
        Lang::Ru => MONTHS_RU_NOM[i],
        _ => MONTHS[i],
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match language() {
        Lang::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Lang::Ru => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_RU[i]),
        _ => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translations_cover_the_same_keys() {
        let pl = table(Lang::Pl);
        let ru = table(Lang::Ru);
        assert_eq!(pl.len(), ru.len());
        assert_eq!(ru.len(), include_str!("ru.txt").lines().count());
        for key in pl.keys() {
            let value = ru.get(key).unwrap();
            assert!(!value.is_empty());
            assert_eq!(key.matches("{}").count(), value.matches("{}").count());
        }
    }
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p, ["файл", "файла", "файлов"]);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_language(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_language(Lang::Ru);
        assert_eq!(tr("Language"), "Язык");
        assert_eq!(tr("no such key"), "no such key");
        assert_eq!([f(0), f(11), f(12), f(21), f(22), f(25), f(101)], ["0 файлов", "11 файлов", "12 файлов", "21 файл", "22 файла", "25 файлов", "101 файл"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "четверг, 24 декабря");
        assert_eq!((month(12), weekday_short(3), language_tag(), decimal_comma()), ("Декабрь", "чт", "ru", true));
        set_language(Lang::En);
        assert_eq!(tr("Language"), "Language");
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
}
