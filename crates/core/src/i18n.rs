//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// What the interface is written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Polish,
    Portuguese,
}

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set(l: Language) {
    LANGUAGE.store(l as u8, Ordering::Relaxed);
}
pub fn language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Language::Polish,
        2 => Language::Portuguese,
        _ => Language::English,
    }
}
pub fn polish() -> bool {
    language() == Language::Polish
}
/// The two letters services on the web know the language by.
pub fn code() -> &'static str {
    match language() {
        Language::English => "en",
        Language::Polish => "pl",
        Language::Portuguese => "pt",
    }
}
/// Whether the part of a number below one is written after a comma.
pub fn comma() -> bool {
    language() != Language::English
}

type Table = HashMap<&'static str, &'static str>;
fn read(text: &'static str) -> Table {
    text.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn table(l: Language) -> Option<&'static Table> {
    static PL: OnceLock<Table> = OnceLock::new();
    static PT: OnceLock<Table> = OnceLock::new();
    match l {
        Language::English => None,
        Language::Polish => Some(PL.get_or_init(|| read(include_str!("pl.txt")))),
        Language::Portuguese => Some(PT.get_or_init(|| read(include_str!("pt.txt")))),
    }
}

pub fn tr(en: &'static str) -> &'static str {
    table(language()).and_then(|t| t.get(en).copied()).unwrap_or(en)
}
/// Whether every language has a text for it.
pub fn known(en: &str) -> bool {
    [Language::Polish, Language::Portuguese].iter().all(|l| table(*l).is_some_and(|t| t.contains_key(en)))
}

/// `n` of something: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`. Polish has three forms, which are given here;
/// other languages have a text for each of the two English ones.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    let en = if n == 1 { one } else { many };
    let word = match language() {
        Language::English => en,
        Language::Polish => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        l => table(l).and_then(|t| t.get(en).copied()).unwrap_or(en),
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const MONTHS_PT: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
const DAYS_PT: [&str; 7] = ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];
const SHORT_PT: [&str; 7] = ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."];

pub fn weekday(w: usize) -> &'static str {
    match language() {
        Language::English => DAYS[w % 7],
        Language::Polish => DAYS_PL[w % 7],
        Language::Portuguese => DAYS_PT[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match language() {
        Language::English => &DAYS[w % 7][..3],
        Language::Polish => SHORT_PL[w % 7],
        Language::Portuguese => SHORT_PT[w % 7],
    }
}
/// The month by itself, as above a calendar. Where months are written small, the caller makes it [`capital`].
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match language() {
        Language::English => MONTHS[i],
        Language::Polish => MONTHS_PL_NOM[i],
        Language::Portuguese => MONTHS_PT[i],
    }
}
/// Polish and Portuguese names of days and months are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `quinta-feira, 24 de dezembro`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match language() {
        Language::English => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
        Language::Polish => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Language::Portuguese => format!("{}, {} de {}", weekday(d.weekday()), d.d, MONTHS_PT[i]),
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
        set(Language::Polish);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set(Language::Portuguese);
        let w = |n| plural(n, "window", "windows", ["okno", "okna", "okien"]);
        assert_eq!([w(1), w(2), w(21), f(2)], ["1 janela", "2 janelas", "21 janelas", "2 files"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "quinta-feira, 24 de dezembro");
        assert_eq!((weekday_short(2), capital(month(3)), tr("Settings")), ("qua.", "Março".into(), "Configurações"));
        set(Language::English);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
    /// A text that one language has and another lacks would show up in English there.
    #[test]
    fn every_language_has_every_text() {
        let (pl, pt) = (table(Language::Polish).unwrap(), table(Language::Portuguese).unwrap());
        let mut missing: Vec<_> = pl.keys().filter(|k| !pt.contains_key(*k)).collect();
        missing.sort();
        assert!(missing.is_empty(), "not in pt.txt: {missing:?}");
        // Where a text has a place for a name or a number, the translation needs it too.
        let lost: Vec<_> = pl.iter().chain(pt).filter(|(k, v)| k.matches("{}").count() != v.matches("{}").count()).collect();
        assert!(lost.is_empty(), "{lost:?}");
        assert!(read(include_str!("pt.txt")).len() == include_str!("pt.txt").lines().count(), "a line of pt.txt is said twice or has no \" = \"");
    }
}
