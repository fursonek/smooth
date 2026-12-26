//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Locale {
    En = 0,
    Pl = 1,
    Cs = 2,
}

impl Locale {
    pub fn from_code(code: &str) -> Self {
        match code {
            "pl" => Self::Pl,
            "cs" => Self::Cs,
            _ => Self::En,
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Pl => "pl",
            Self::Cs => "cs",
        }
    }
    pub fn decimal_comma(self) -> bool {
        !matches!(self, Self::En)
    }
}

static LANG: AtomicU8 = AtomicU8::new(Locale::En as u8);

pub fn set_lang(l: Locale) {
    LANG.store(l as u8, Ordering::Relaxed);
}
pub fn lang() -> Locale {
    match LANG.load(Ordering::Relaxed) {
        1 => Locale::Pl,
        2 => Locale::Cs,
        _ => Locale::En,
    }
}

fn table_pl() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("pl.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}
fn table_cs() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("cs.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    match lang() {
        Locale::En => en,
        Locale::Pl => table_pl().get(en).copied().unwrap_or(en),
        Locale::Cs => table_cs().get(en).copied().unwrap_or(en),
    }
}
pub fn known(en: &str) -> bool {
    known_in(Locale::Pl, en)
}
pub fn known_in(l: Locale, en: &str) -> bool {
    match l {
        Locale::En => true,
        Locale::Pl => table_pl().contains_key(en),
        Locale::Cs => table_cs().contains_key(en),
    }
}

/// `n` of something, with Polish and Czech plural forms:
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], ["aplikace", "aplikace", "aplikací"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], cs: [&str; 3]) -> String {
    let word = match lang() {
        Locale::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        Locale::Cs => match n {
            1 => cs[0],
            2..=4 => cs[1],
            _ => cs[2],
        },
        Locale::En if n == 1 => one,
        Locale::En => many,
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_CS: [&str; 12] = ["ledna", "února", "března", "dubna", "května", "června", "července", "srpna", "září", "října", "listopadu", "prosince"];
const MONTHS_CS_NOM: [&str; 12] = ["Leden", "Únor", "Březen", "Duben", "Květen", "Červen", "Červenec", "Srpen", "Září", "Říjen", "Listopad", "Prosinec"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const DAYS_CS: [&str; 7] = ["pondělí", "úterý", "středa", "čtvrtek", "pátek", "sobota", "neděle"];
const SHORT_CS: [&str; 7] = ["po", "út", "st", "čt", "pá", "so", "ne"];

pub fn weekday(w: usize) -> &'static str {
    match lang() {
        Locale::Pl => DAYS_PL[w % 7],
        Locale::Cs => DAYS_CS[w % 7],
        Locale::En => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match lang() {
        Locale::Pl => SHORT_PL[w % 7],
        Locale::Cs => SHORT_CS[w % 7],
        Locale::En => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match lang() {
        Locale::Pl => MONTHS_PL_NOM[i],
        Locale::Cs => MONTHS_CS_NOM[i],
        Locale::En => MONTHS[i],
    }
}
/// Polish and Czech names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `čtvrtek, 24. prosince`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match lang() {
        Locale::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Locale::Cs => format!("{}, {}. {}", weekday(d.weekday()), d.d, MONTHS_CS[i]),
        Locale::En => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let c = ["soubor", "soubory", "souborů"];
        let f = |n| plural(n, "file", "files", p, c);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_lang(Locale::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_lang(Locale::Cs);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PondělíÚterýStředaČtvrtekPátekSobotaNeděle");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 soubor", "3 soubory", "5 souborů", "12 souborů", "22 souborů"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "čtvrtek, 24. prosince");
        set_lang(Locale::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
}
