//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum UiLang {
    En = 0,
    Fr = 1,
    Pl = 2,
}

static LANG: AtomicU8 = AtomicU8::new(UiLang::En as u8);

pub fn set_lang(l: UiLang) {
    LANG.store(l as u8, Ordering::Relaxed);
}
pub fn lang() -> UiLang {
    match LANG.load(Ordering::Relaxed) {
        1 => UiLang::Fr,
        2 => UiLang::Pl,
        _ => UiLang::En,
    }
}
pub fn set_polish(on: bool) {
    set_lang(if on { UiLang::Pl } else { UiLang::En });
}
pub fn polish() -> bool {
    lang() == UiLang::Pl
}
pub fn french() -> bool {
    lang() == UiLang::Fr
}
pub fn uses_comma() -> bool {
    matches!(lang(), UiLang::Fr | UiLang::Pl)
}

fn table_pl() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("pl.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}
fn table_fr() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("fr.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    match lang() {
        UiLang::Fr => table_fr().get(en).copied().unwrap_or(en),
        UiLang::Pl => table_pl().get(en).copied().unwrap_or(en),
        UiLang::En => en,
    }
}
pub fn known(en: &str) -> bool {
    table_pl().contains_key(en) && table_fr().contains_key(en)
}

/// `n` of something, with localized plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
pub fn plural(n: u64, one: &'static str, many: &'static str, pl: [&str; 3]) -> String {
    let word = match lang() {
        UiLang::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        UiLang::Fr => tr(if n <= 1 { one } else { many }),
        UiLang::En => {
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
const MONTHS_FR: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
const MONTHS_FR_CAP: [&str; 12] = ["Janvier", "Février", "Mars", "Avril", "Mai", "Juin", "Juillet", "Août", "Septembre", "Octobre", "Novembre", "Décembre"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_FR: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const SHORT_FR: [&str; 7] = ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];

pub fn weekday(w: usize) -> &'static str {
    match lang() {
        UiLang::Fr => DAYS_FR[w % 7],
        UiLang::Pl => DAYS_PL[w % 7],
        UiLang::En => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match lang() {
        UiLang::Fr => SHORT_FR[w % 7],
        UiLang::Pl => SHORT_PL[w % 7],
        UiLang::En => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match lang() {
        UiLang::Fr => MONTHS_FR_CAP[i],
        UiLang::Pl => MONTHS_PL_NOM[i],
        UiLang::En => MONTHS[i],
    }
}
/// Polish and French names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `jeudi, 24 décembre` / `czwartek, 24 grudnia`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match lang() {
        UiLang::Fr => {
            let day = if d.d == 1 { "1er".into() } else { d.d.to_string() };
            format!("{}, {} {}", weekday(d.weekday()), day, MONTHS_FR[i])
        }
        UiLang::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        UiLang::En => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p);
        set_lang(UiLang::En);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_polish(true);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_lang(UiLang::Fr);
        assert_eq!([f(0), f(1), f(2)], ["0 fichier", "1 fichier", "2 fichiers"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "jeudi, 24 décembre");
        assert_eq!(long_date(crate::date::Date::new(2027, 1, 1)), "vendredi, 1er janvier");
        assert_eq!(month(8), "Août");
        assert_eq!(weekday_short(3), "jeu.");
        set_polish(false);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
    #[test]
    fn fr_covers_all_pl_keys() {
        let pl = table_pl();
        let fr = table_fr();
        let missing: Vec<_> = pl.keys().filter(|k| !fr.contains_key(*k)).collect();
        assert!(missing.is_empty(), "Missing FR keys: {missing:?}");
    }
}
