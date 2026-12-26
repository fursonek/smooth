//! English is the source language; the key is the English text itself.
use crate::config::Lang;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

/// `Auto` has to be decided by the caller; here it means English.
pub fn set_language(l: Lang) {
    LANGUAGE.store(l as u8, Ordering::Relaxed);
}
pub fn language() -> Lang {
    match LANGUAGE.load(Ordering::Relaxed) {
        l if l == Lang::Pl as u8 => Lang::Pl,
        l if l == Lang::Ru as u8 => Lang::Ru,
        _ => Lang::En,
    }
}
/// `1,5` instead of `1.5`.
pub fn decimal(s: String) -> String {
    if language() == Lang::En {
        s
    } else {
        s.replace('.', ",")
    }
}

type Table = HashMap<&'static str, &'static str>;
fn table(l: Lang) -> Option<&'static Table> {
    static PL: OnceLock<Table> = OnceLock::new();
    static RU: OnceLock<Table> = OnceLock::new();
    let read = |t: &'static str| t.lines().filter_map(|l| l.split_once(" = ")).collect();
    match l {
        Lang::Pl => Some(PL.get_or_init(|| read(include_str!("pl.txt")))),
        Lang::Ru => Some(RU.get_or_init(|| read(include_str!("ru.txt")))),
        _ => None,
    }
}
fn find(l: Lang, en: &str) -> Option<&'static str> {
    table(l)?.get(en).copied()
}

pub fn tr(en: &'static str) -> &'static str {
    find(language(), en).unwrap_or(en)
}
/// Whether every language has it.
pub fn known(en: &str) -> bool {
    [Lang::Pl, Lang::Ru].iter().all(|l| find(*l, en).is_some())
}

/// `GB`, `min`, `km/h`: what stands after a number.
pub fn unit(en: &'static str) -> &'static str {
    unit_in(language(), en)
}
fn unit_in(l: Lang, en: &'static str) -> &'static str {
    match (l, en) {
        (Lang::Ru, "KB") => "КБ",
        (Lang::Ru, "MB") => "МБ",
        (Lang::Ru, "GB") => "ГБ",
        (Lang::Ru, "TB") => "ТБ",
        (Lang::Ru, "/s") => "/с",
        (Lang::Ru, "min") => "мин",
        (Lang::Ru, "h") => "ч",
        (Lang::Ru, "km/h") => "км/ч",
        _ => en,
    }
}
/// The letters of `2d 4h`, `4h 13m`, `1m 30s`.
pub fn lengths(s: String) -> String {
    lengths_in(language(), s)
}
fn lengths_in(l: Lang, s: String) -> String {
    if l != Lang::Ru {
        return s;
    }
    let letter = |c| match c {
        'd' => 'д',
        'h' => 'ч',
        'm' => 'м',
        's' => 'с',
        c => c,
    };
    s.chars().map(letter).collect()
}

/// `n` of something, with Polish plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
/// The Russian ones are in `ru.txt` under the English word: `app = приложение|приложения|приложений`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    plural_in(language(), n, one, many, pl)
}
fn plural_in(l: Lang, n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    let few = matches!(n % 10, 2..=4) && !matches!(n % 100, 12..=14);
    let russian = || find(l, one).and_then(|w| w.split('|').nth(if n % 10 == 1 && n % 100 != 11 { 0 } else { 2 - few as usize }));
    let word = match l {
        Lang::Pl if n == 1 => pl[0],
        Lang::Pl => pl[2 - few as usize],
        Lang::Ru => russian().unwrap_or(many),
        _ if n == 1 => one,
        _ => many,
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
/// Polish and Russian names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    let day = weekday(d.weekday());
    match language() {
        Lang::Pl => format!("{day}, {} {}", d.d, MONTHS_PL[i]),
        Lang::Ru => format!("{day}, {} {}", d.d, MONTHS_RU[i]),
        _ => format!("{day}, {} {}", MONTHS[i], d.d),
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
        set_language(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_language(Lang::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
    /// Asks for the language by name: the other tests run at the same time and count on English.
    #[test]
    fn russian() {
        let w = |n| plural_in(Lang::Ru, n, "window", "windows", [""; 3]);
        assert_eq!([w(0), w(1), w(2), w(5), w(11), w(12), w(21), w(24), w(111)], ["0 окон", "1 окно", "2 окна", "5 окон", "11 окон", "12 окон", "21 окно", "24 окна", "111 окон"].map(String::from));
        assert_eq!((lengths_in(Lang::Ru, "2d 4h".into()), lengths_in(Lang::Ru, "1m 30s".into()), unit_in(Lang::Ru, "GB")), ("2д 4ч".into(), "1м 30с".into(), "ГБ"));
    }
    #[test]
    fn languages_have_the_same_texts() {
        let (pl, ru) = (table(Lang::Pl).unwrap(), table(Lang::Ru).unwrap());
        for (en, t) in pl {
            let r = ru.get(en).unwrap_or_else(|| panic!("not in ru.txt: {en}"));
            assert_eq!(t.contains("{}"), r.contains("{}"), "{en}");
        }
        for (en, r) in ru.iter().filter(|(en, _)| !pl.contains_key(*en)) {
            assert_eq!(r.split('|').count(), 3, "neither in pl.txt nor a plural: {en}");
        }
    }
}
