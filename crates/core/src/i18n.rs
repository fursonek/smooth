//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    En,
    Pl,
    Fr,
}

impl Language {
    /// The code other services know this language by.
    pub fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Pl => "pl",
            Language::Fr => "fr",
        }
    }
    /// Polish and French write decimals with a comma.
    pub fn decimal_comma(self) -> bool {
        matches!(self, Language::Pl | Language::Fr)
    }
}

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set_language(language: Language) {
    LANGUAGE.store(language as u8, Ordering::Relaxed);
}
pub fn language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Language::Pl,
        2 => Language::Fr,
        _ => Language::En,
    }
}

fn table(text: &'static str) -> HashMap<&'static str, &'static str> {
    text.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn polish() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| table(include_str!("pl.txt")))
}
fn french() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| table(include_str!("fr.txt")))
}

pub fn tr(en: &'static str) -> &'static str {
    match language() {
        Language::En => en,
        Language::Pl => polish().get(en).copied().unwrap_or(en),
        Language::Fr => french().get(en).copied().unwrap_or(en),
    }
}
/// Whether every translation has this text. The search test uses it to catch
/// interface texts that were never given to the translators.
pub fn known(en: &str) -> bool {
    polish().contains_key(en) && french().contains_key(en)
}

/// `n` of something, in each language's plural forms:
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], ["application", "applications"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], fr: [&str; 2]) -> String {
    let word = match language() {
        Language::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        // In French, 0 and 1 take the singular.
        Language::Fr => fr[usize::from(n > 1)],
        Language::En if n == 1 => one,
        Language::En => many,
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_FR: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
const MONTHS_FR_NOM: [&str; 12] = ["Janvier", "Février", "Mars", "Avril", "Mai", "Juin", "Juillet", "Août", "Septembre", "Octobre", "Novembre", "Décembre"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const DAYS_FR: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const SHORT_FR: [&str; 7] = ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];

pub fn weekday(w: usize) -> &'static str {
    match language() {
        Language::Pl => DAYS_PL[w % 7],
        Language::Fr => DAYS_FR[w % 7],
        Language::En => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match language() {
        Language::Pl => SHORT_PL[w % 7],
        Language::Fr => SHORT_FR[w % 7],
        Language::En => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match language() {
        Language::Pl => MONTHS_PL_NOM[i],
        Language::Fr => MONTHS_FR_NOM[i],
        Language::En => MONTHS[i],
    }
}
/// Polish and French names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `jeudi 24 décembre`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match language() {
        Language::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Language::Fr => format!("{} {} {}", weekday(d.weekday()), d.d, MONTHS_FR[i]),
        Language::En => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = ["fichier", "fichiers"];
        let files = |n| plural(n, "file", "files", p, f);
        set_language(Language::En);
        assert_eq!((files(1), files(2)), ("1 file".into(), "2 files".into()));
        assert_eq!(tr("Settings"), "Settings");
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");

        set_language(Language::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([files(1), files(3), files(5), files(12), files(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");

        set_language(Language::Fr);
        assert_eq!(tr("Settings"), "Paramètres");
        assert_eq!(tr("Taskbar"), "Barre des tâches");
        assert_eq!([files(0), files(1), files(2)], ["0 fichier", "1 fichier", "2 fichiers"].map(String::from));
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "LundiMardiMercrediJeudiVendrediSamediDimanche");
        assert_eq!((0..7).map(weekday_short).collect::<Vec<_>>(), ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."]);
        assert_eq!(month(12), "Décembre");
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "jeudi 24 décembre");
        assert!(known("Settings"));
        assert!(!known("A text nobody translated"));
        set_language(Language::En);
    }
}
