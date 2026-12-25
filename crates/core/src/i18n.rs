//! English is the source language; the key is the English text itself.
use crate::config::Lang;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set_language(lang: Lang) {
    LANGUAGE.store(
        match lang {
            Lang::Pl => 1,
            Lang::Ru => 2,
            _ => 0,
        },
        Ordering::Relaxed,
    );
}
pub fn language() -> Lang {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Lang::Pl,
        2 => Lang::Ru,
        _ => Lang::En,
    }
}
pub fn language_code() -> &'static str {
    match language() {
        Lang::Pl => "pl",
        Lang::Ru => "ru",
        _ => "en",
    }
}
pub fn decimal_comma() -> bool {
    matches!(language(), Lang::Pl | Lang::Ru)
}

pub fn set_polish(on: bool) {
    set_language(if on { Lang::Pl } else { Lang::En });
}
pub fn polish() -> bool {
    language() == Lang::Pl
}

fn table(lang: Lang) -> &'static HashMap<&'static str, &'static str> {
    static PL: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static RU: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let (t, text) = if lang == Lang::Ru { (&RU, include_str!("ru.txt")) } else { (&PL, include_str!("pl.txt")) };
    t.get_or_init(|| text.lines().filter_map(|l| l.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    let lang = language();
    if matches!(lang, Lang::Pl | Lang::Ru) {
        table(lang).get(en).copied().unwrap_or(en)
    } else {
        en
    }
}
pub fn known(en: &str) -> bool {
    table(Lang::Pl).contains_key(en) && table(Lang::Ru).contains_key(en)
}

/// Формы числа для выбранного языка, польские формы передаются вызывающим кодом
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    let ru = match one {
        "file" => ["файл", "файла", "файлов"],
        "day" => ["день", "дня", "дней"],
        "item" => ["элемент", "элемента", "элементов"],
        "character" => ["символ", "символа", "символов"],
        "window" => ["окно", "окна", "окон"],
        "agent waits for you" => ["агент ждёт вас", "агента ждут вас", "агентов ждут вас"],
        "agent at work" => ["агент работает", "агента работают", "агентов работают"],
        "account with limits" => ["аккаунт с лимитами", "аккаунта с лимитами", "аккаунтов с лимитами"],
        "reset left to use" => ["сброс в запасе", "сброса в запасе", "сбросов в запасе"],
        _ => [if n == 1 { one } else { many }; 3],
    };
    let lang = language();
    let word = if lang == Lang::Ru {
        match (n % 10, n % 100) {
            (1, t) if t != 11 => ru[0],
            (2..=4, t) if !(12..=14).contains(&t) => ru[1],
            _ => ru[2],
        }
    } else if lang == Lang::Pl {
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
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const MONTHS_RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MONTHS_RU_NOM: [&str; 12] = ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
const DAYS_RU: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
const SHORT_RU: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];

pub fn weekday(w: usize) -> &'static str {
    if language() == Lang::Ru {
        DAYS_RU[w % 7]
    } else if polish() {
        DAYS_PL[w % 7]
    } else {
        DAYS[w % 7]
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    if language() == Lang::Ru {
        SHORT_RU[w % 7]
    } else if polish() {
        SHORT_PL[w % 7]
    } else {
        &DAYS[w % 7][..3]
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    if language() == Lang::Ru {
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
/// `Thursday, December 24` / `czwartek, 24 grudnia`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    if language() == Lang::Ru {
        format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_RU[i])
    } else if polish() {
        format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i])
    } else {
        format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d)
    }
}

pub fn span(secs: i64) -> String {
    duration_units(crate::date::span(secs))
}
pub fn exact(secs: i64) -> String {
    duration_units(crate::date::exact(secs))
}
fn duration_units(s: String) -> String {
    if language() == Lang::Ru {
        s.replace('d', "д").replace('h', "ч").replace('m', "м").replace('s', "с")
    } else {
        s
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
        set_polish(true);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        assert_eq!(tr("Settings"), "Ustawienia");
        assert_eq!(language_code(), "pl");
        assert!(decimal_comma());
        set_language(Lang::Ru);
        assert_eq!(tr("Settings"), "Настройки");
        assert_eq!(tr("A missing translation"), "A missing translation");
        assert_eq!(language_code(), "ru");
        assert!(decimal_comma());
        assert!(!polish());
        assert_eq!(capital(weekday(3)), "Четверг");
        assert_eq!((weekday_short(0), weekday_short(6), weekday_short(7)), ("пн", "вс", "пн"));
        assert_eq!((month(1), month(12)), ("Январь", "Декабрь"));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "четверг, 24 декабря");
        assert_eq!(long_date(crate::date::Date::new(2026, 1, 1)), "четверг, 1 января");
        assert_eq!(
            [f(0), f(1), f(2), f(5), f(11), f(12), f(14), f(21), f(22), f(101), f(111)],
            ["0 файлов", "1 файл", "2 файла", "5 файлов", "11 файлов", "12 файлов", "14 файлов", "21 файл", "22 файла", "101 файл", "111 файлов"].map(String::from)
        );
        assert_eq!(plural(21, "window", "windows", ["okno", "okna", "okien"]), "21 окно");
        assert_eq!(plural(2, "agent at work", "agents at work", ["", "", ""]), "2 агента работают");
        assert_eq!(plural(5, "account with limits", "accounts with limits", ["", "", ""]), "5 аккаунтов с лимитами");
        assert_eq!((span(4 * 3600 + 13 * 60), exact(90)), ("4ч 13м".into(), "1м 30с".into()));
        set_polish(false);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
        assert_eq!(tr("Settings"), "Settings");
        assert_eq!(language_code(), "en");
        assert!(!decimal_comma());
        assert_eq!(exact(90), "1m 30s");
    }
    #[test]
    fn catalogs_have_matching_keys_and_placeholders() {
        let pl = table(Lang::Pl);
        let ru = table(Lang::Ru);
        assert_eq!(pl.len(), ru.len());
        for text in [include_str!("pl.txt"), include_str!("ru.txt")] {
            let mut keys = std::collections::HashSet::new();
            for line in text.lines() {
                let (key, value) = line.split_once(" = ").expect("invalid translation entry");
                assert!(keys.insert(key), "duplicate key: {key}");
                assert!(!value.trim().is_empty(), "empty translation: {key}");
                assert_eq!(key.matches("{}").count(), value.matches("{}").count(), "placeholders: {key}");
                assert!(pl.contains_key(key) && ru.contains_key(key), "missing translation: {key}");
            }
        }
    }
}
