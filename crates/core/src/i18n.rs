//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static POLISH: AtomicBool = AtomicBool::new(false);
static RUSSIAN: AtomicBool = AtomicBool::new(false);

pub fn set_polish(on: bool) {
    POLISH.store(on, Ordering::Relaxed);
}
pub fn polish() -> bool {
    POLISH.load(Ordering::Relaxed)
}
pub fn set_russian(on: bool) {
    RUSSIAN.store(on, Ordering::Relaxed);
}
pub fn russian() -> bool {
    RUSSIAN.load(Ordering::Relaxed)
}

fn table_pl() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("pl.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}
fn table_ru() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("ru.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    if polish() {
        table_pl().get(en).copied().unwrap_or(en)
    } else if russian() {
        table_ru().get(en).copied().unwrap_or(en)
    } else {
        en
    }
}
pub fn known(en: &str) -> bool {
    table_pl().contains_key(en) || table_ru().contains_key(en)
}

/// `n` of something, with Polish and Russian plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], ["приложение", "приложения", "приложений"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], ru: [&str; 3]) -> String {
    let word = if russian() {
        match (n % 10, n % 100) {
            (1, t) if t != 11 => ru[0],
            (2..=4, t) if !(12..=14).contains(&t) => ru[1],
            _ => ru[2],
        }
    } else if polish() {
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
const MONTHS_RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MONTHS_RU_NOM: [&str; 12] = ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const DAYS_RU: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
const SHORT_RU: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];

pub fn weekday(w: usize) -> &'static str {
    if russian() {
        DAYS_RU[w % 7]
    } else if polish() {
        DAYS_PL[w % 7]
    } else {
        DAYS[w % 7]
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    if russian() {
        SHORT_RU[w % 7]
    } else if polish() {
        SHORT_PL[w % 7]
    } else {
        &DAYS[w % 7][..3]
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    if russian() {
        MONTHS_RU_NOM[i]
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
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `четверг, 24 декабря`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    if russian() {
        format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_RU[i])
    } else if polish() {
        format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i])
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
        let r = ["файл", "файла", "файлов"];
        let f = |n| plural(n, "file", "files", p, r);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_polish(true);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_polish(false);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
        set_russian(true);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "ПонедельникВторникСредаЧетвергПятницаСубботаВоскресенье");
        assert_eq!([f(1), f(2), f(5), f(11), f(21), f(22)], ["1 файл", "2 файла", "5 файлов", "11 файлов", "21 файл", "22 файла"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "четверг, 24 декабря");
        assert_eq!(month(12), "Декабрь");
        assert_eq!(tr("Quick settings"), "Быстрые настройки");
        set_russian(false);
        assert_eq!(tr("Quick settings"), "Quick settings");
    }
    #[test]
    fn every_polish_key_has_russian() {
        let missing: Vec<_> = table_pl().keys().filter(|k| !table_ru().contains_key(**k)).collect();
        assert!(missing.is_empty(), "{missing:?}");
        let bad: Vec<_> = table_ru().iter().filter(|(_, v)| v.is_empty()).map(|(k, _)| *k).collect();
        assert!(bad.is_empty(), "{bad:?}");
    }
}
