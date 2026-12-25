//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    En,
    Pl,
    Ru,
}
impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Pl => "pl",
            Language::Ru => "ru",
        }
    }
}

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set_language(lang: Language) {
    LANGUAGE.store(lang as u8, Ordering::Relaxed);
}
pub fn language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Language::Pl,
        2 => Language::Ru,
        _ => Language::En,
    }
}
/// Polish and Russian write `1,5`, not `1.5`.
pub fn decimal_comma() -> bool {
    language() != Language::En
}

fn table(lang: Language) -> &'static HashMap<&'static str, &'static str> {
    static PL: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static RU: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static EN: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let (cell, text) = match lang {
        Language::En => (&EN, ""),
        Language::Pl => (&PL, include_str!("pl.txt")),
        Language::Ru => (&RU, include_str!("ru.txt")),
    };
    cell.get_or_init(|| text.lines().filter_map(|l| l.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    match language() {
        Language::En => en,
        lang => table(lang).get(en).copied().unwrap_or(en),
    }
}
/// Whether every translation has this key, so no text is forgotten in one of them.
pub fn known(en: &str) -> bool {
    table(Language::Pl).contains_key(en) && table(Language::Ru).contains_key(en)
}

/// `n` of something, with Polish and Russian plural forms, which follow the same rule:
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], ["приложение", "приложения", "приложений"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], ru: [&str; 3]) -> String {
    let word = match language() {
        Language::En => {
            if n == 1 {
                one
            } else {
                many
            }
        }
        lang => {
            let forms = if lang == Language::Pl { pl } else { ru };
            match (n, n % 10, n % 100) {
                (1, ..) => forms[0],
                (_, 2..=4, t) if !(12..=14).contains(&t) => forms[1],
                _ => forms[2],
            }
        }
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
        Language::En => DAYS[w % 7],
        Language::Pl => DAYS_PL[w % 7],
        Language::Ru => DAYS_RU[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match language() {
        Language::En => &DAYS[w % 7][..3],
        Language::Pl => SHORT_PL[w % 7],
        Language::Ru => SHORT_RU[w % 7],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match language() {
        Language::En => MONTHS[i],
        Language::Pl => MONTHS_PL_NOM[i],
        Language::Ru => MONTHS_RU_NOM[i],
    }
}
/// Polish and Russian names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `четверг, 24 декабря`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match language() {
        Language::En => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
        Language::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Language::Ru => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_RU[i]),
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
        set_language(Language::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_language(Language::Ru);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "ПонедельникВторникСредаЧетвергПятницаСубботаВоскресенье");
        assert_eq!((0..7).map(weekday_short).collect::<Vec<_>>(), ["пн", "вт", "ср", "чт", "пт", "сб", "вс"]);
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 файл", "3 файла", "5 файлов", "12 файлов", "22 файла"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "четверг, 24 декабря");
        assert_eq!(month(12), "Декабрь");
        assert_eq!(tr("Settings"), "Настройки");
        set_language(Language::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
}
