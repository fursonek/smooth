//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// What the interface speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tongue {
    En,
    Pl,
    Ru,
}
#[cfg(not(test))]
static TONGUE: AtomicU8 = AtomicU8::new(0);
#[cfg(test)]
thread_local! {
    // Tests run side by side, and one that changes the language must not disturb the others.
    static TONGUE: AtomicU8 = const { AtomicU8::new(0) };
}

pub fn set(t: Tongue) {
    #[cfg(not(test))]
    TONGUE.store(t as u8, Ordering::Relaxed);
    #[cfg(test)]
    TONGUE.with(|x| x.store(t as u8, Ordering::Relaxed));
}
pub fn tongue() -> Tongue {
    #[cfg(not(test))]
    let now = TONGUE.load(Ordering::Relaxed);
    #[cfg(test)]
    let now = TONGUE.with(|x| x.load(Ordering::Relaxed));
    match now {
        1 => Tongue::Pl,
        2 => Tongue::Ru,
        _ => Tongue::En,
    }
}
/// Polish and Russian write `1,5`.
pub fn decimal(s: String) -> String {
    if tongue() == Tongue::En {
        s
    } else {
        s.replace('.', ",")
    }
}
/// A short unit: `unit("GB", "ГБ")`. Polish has the same ones as English.
pub fn unit(en: &'static str, ru: &'static str) -> &'static str {
    if tongue() == Tongue::Ru {
        ru
    } else {
        en
    }
}

type Table = HashMap<&'static str, &'static str>;
fn read(text: &'static str) -> Table {
    text.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn polish() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| read(include_str!("pl.txt")))
}
fn russian() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| read(include_str!("ru.txt")))
}

pub fn tr(en: &'static str) -> &'static str {
    let t = match tongue() {
        Tongue::En => return en,
        Tongue::Pl => polish(),
        Tongue::Ru => russian(),
    };
    t.get(en).copied().unwrap_or(en)
}
/// Whether every language has it.
pub fn known(en: &str) -> bool {
    polish().contains_key(en) && russian().contains_key(en)
}

/// `n` of something, with the three forms of Polish and Russian:
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], ["приложение", "приложения", "приложений"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], ru: [&str; 3]) -> String {
    let few = (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100));
    let word = match tongue() {
        Tongue::En if n == 1 => one,
        Tongue::En => many,
        Tongue::Pl if n == 1 => pl[0],
        Tongue::Pl => pl[if few { 1 } else { 2 }],
        // 21 is "one" again, 11 is not.
        Tongue::Ru if n % 10 == 1 && n % 100 != 11 => ru[0],
        Tongue::Ru => ru[if few { 1 } else { 2 }],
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
    match tongue() {
        Tongue::En => DAYS[w % 7],
        Tongue::Pl => DAYS_PL[w % 7],
        Tongue::Ru => DAYS_RU[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match tongue() {
        Tongue::En => &DAYS[w % 7][..3],
        Tongue::Pl => SHORT_PL[w % 7],
        Tongue::Ru => SHORT_RU[w % 7],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match tongue() {
        Tongue::En => MONTHS[i],
        Tongue::Pl => MONTHS_PL_NOM[i],
        Tongue::Ru => MONTHS_RU_NOM[i],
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
    match tongue() {
        Tongue::En => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
        Tongue::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Tongue::Ru => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_RU[i]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The same texts in every language, and the same places to fill in.
    #[test]
    fn languages_agree() {
        for (en, ru) in russian() {
            assert!(polish().contains_key(en), "not in pl.txt: {en}");
            assert_eq!(en.matches("{}").count(), ru.matches("{}").count(), "{en}");
        }
        let missing: Vec<_> = polish().keys().filter(|k| !russian().contains_key(*k)).collect();
        assert!(missing.is_empty(), "not in ru.txt: {missing:?}");
    }
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let r = ["файл", "файла", "файлов"];
        let f = |n| plural(n, "file", "files", p, r);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set(Tongue::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set(Tongue::Ru);
        assert_eq!([f(1), f(3), f(5), f(11), f(12), f(21), f(22), f(111)], ["1 файл", "3 файла", "5 файлов", "11 файлов", "12 файлов", "21 файл", "22 файла", "111 файлов"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "четверг, 24 декабря");
        assert_eq!((tr("Settings"), unit("GB", "ГБ"), decimal("1.5".into())), ("Настройки", "ГБ", "1,5".into()));
        assert_eq!((crate::date::span(4 * 3600 + 13 * 60), crate::date::exact(90)), ("4ч 13м".into(), "1м 30с".into()));
        set(Tongue::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
}
