//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

const EN: u8 = 0;
const PL: u8 = 1;
const RU: u8 = 2;

static LANG: AtomicU8 = AtomicU8::new(EN);

/// Sets the interface language from its short code: `"en"`, `"pl"` or `"ru"`.
pub fn set_language(code: &str) {
    LANG.store(
        match code {
            "pl" => PL,
            "ru" => RU,
            _ => EN,
        },
        Ordering::Relaxed,
    );
}
/// Short code of the interface language: `"en"`, `"pl"` or `"ru"`.
pub fn language() -> &'static str {
    match LANG.load(Ordering::Relaxed) {
        PL => "pl",
        RU => "ru",
        _ => "en",
    }
}
pub fn polish() -> bool {
    LANG.load(Ordering::Relaxed) == PL
}
pub fn russian() -> bool {
    LANG.load(Ordering::Relaxed) == RU
}
/// Polish and Russian write a comma before the decimal part: `1,5 GB`.
pub fn comma() -> bool {
    !matches!(LANG.load(Ordering::Relaxed), EN)
}

fn load(text: &'static str) -> HashMap<&'static str, &'static str> {
    text.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn polish_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| load(include_str!("pl.txt")))
}
fn russian_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| load(include_str!("ru.txt")))
}

pub fn tr(en: &'static str) -> &'static str {
    match LANG.load(Ordering::Relaxed) {
        PL => polish_table().get(en).copied().unwrap_or(en),
        RU => russian_table().get(en).copied().unwrap_or(en),
        _ => en,
    }
}
/// Whether every language the program carries has a translation for this text.
pub fn known(en: &str) -> bool {
    polish_table().contains_key(en) && russian_table().contains_key(en)
}

/// Shared by Polish and Russian: `1`, `2..4` (but not `12..14`), everything else.
fn form(n: u64) -> usize {
    match (n, n % 10, n % 100) {
        (1, ..) => 0,
        (_, 2..=4, t) if !(12..=14).contains(&t) => 1,
        _ => 2,
    }
}

/// `n` of something, with Polish and Russian plural forms:
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], ["приложение", "приложения", "приложений"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], ru: [&str; 3]) -> String {
    let word = match LANG.load(Ordering::Relaxed) {
        PL => pl[form(n)],
        RU => ru[form(n)],
        _ => {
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
const MONTHS_RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MONTHS_RU_NOM: [&str; 12] = ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const DAYS_RU: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
const SHORT_RU: [&str; 7] = ["пн.", "вт.", "ср.", "чт.", "пт.", "сб.", "вс."];

pub fn weekday(w: usize) -> &'static str {
    match LANG.load(Ordering::Relaxed) {
        PL => DAYS_PL[w % 7],
        RU => DAYS_RU[w % 7],
        _ => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match LANG.load(Ordering::Relaxed) {
        PL => SHORT_PL[w % 7],
        RU => SHORT_RU[w % 7],
        _ => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match LANG.load(Ordering::Relaxed) {
        PL => MONTHS_PL_NOM[i],
        RU => MONTHS_RU_NOM[i],
        _ => MONTHS[i],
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
    match LANG.load(Ordering::Relaxed) {
        PL => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        RU => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_RU[i]),
        _ => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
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
        set_language("pl");
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_language("ru");
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "ПонедельникВторникСредаЧетвергПятницаСубботаВоскресенье");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 файл", "3 файла", "5 файлов", "12 файлов", "22 файла"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "четверг, 24 декабря");
        set_language("en");
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
}
