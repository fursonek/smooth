//! English is the source language; the key is the English text itself.
use crate::config::Lang;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set_language(lang: Lang) {
    let n = match lang {
        Lang::Pl => 1,
        Lang::Tr => 2,
        Lang::En | Lang::Auto => 0,
    };
    LANGUAGE.store(n, Ordering::Relaxed);
}
pub fn language() -> Lang {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Lang::Pl,
        2 => Lang::Tr,
        _ => Lang::En,
    }
}
/// The language tag to hand to services that ask for one.
pub fn code() -> &'static str {
    match language() {
        Lang::Pl => "pl",
        Lang::Tr => "tr",
        _ => "en",
    }
}
/// Polish and Turkish write decimals with a comma.
pub fn decimal_comma() -> bool {
    matches!(language(), Lang::Pl | Lang::Tr)
}

fn parse(s: &'static str) -> HashMap<&'static str, &'static str> {
    s.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn table(lang: Lang) -> &'static HashMap<&'static str, &'static str> {
    static PL: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static TR: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    match lang {
        Lang::Pl => PL.get_or_init(|| parse(include_str!("pl.txt"))),
        Lang::Tr => TR.get_or_init(|| parse(include_str!("tr.txt"))),
        _ => unreachable!(),
    }
}

pub fn tr(en: &'static str) -> &'static str {
    match language() {
        Lang::Pl => table(Lang::Pl).get(en).copied().unwrap_or(en),
        Lang::Tr => table(Lang::Tr).get(en).copied().unwrap_or(en),
        _ => en,
    }
}
pub fn known(en: &str) -> bool {
    table(Lang::Pl).contains_key(en) && table(Lang::Tr).contains_key(en)
}

/// `n` of something, with Polish plural forms and the Turkish singular: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], "uygulama")`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], tr_word: &str) -> String {
    let word = match language() {
        Lang::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        Lang::Tr => tr_word,
        _ if n == 1 => one,
        _ => many,
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_TR: [&str; 12] = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const DAYS_TR: [&str; 7] = ["pazartesi", "salı", "çarşamba", "perşembe", "cuma", "cumartesi", "pazar"];
const SHORT_TR: [&str; 7] = ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"];

pub fn weekday(w: usize) -> &'static str {
    match language() {
        Lang::Pl => DAYS_PL[w % 7],
        Lang::Tr => DAYS_TR[w % 7],
        _ => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match language() {
        Lang::Pl => SHORT_PL[w % 7],
        Lang::Tr => SHORT_TR[w % 7],
        _ => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match language() {
        Lang::Pl => MONTHS_PL_NOM[i],
        Lang::Tr => MONTHS_TR[i],
        _ => MONTHS[i],
    }
}
/// Polish and Turkish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `24 Aralık Perşembe`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match language() {
        Lang::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Lang::Tr => format!("{} {} {}", d.d, MONTHS_TR[i], capital(weekday(d.weekday()))),
        _ => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p, "dosya");
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_language(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_language(Lang::Tr);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PazartesiSalıÇarşambaPerşembeCumaCumartesiPazar");
        assert_eq!([f(1), f(3), f(5)], ["1 dosya", "3 dosya", "5 dosya"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "24 Aralık Perşembe");
        assert_eq!((month(12), weekday_short(3)), ("Aralık", "Per"));
        assert_eq!(code(), "tr");
        assert!(decimal_comma());
        set_language(Lang::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
        assert_eq!(code(), "en");
    }
    #[test]
    fn tables_are_complete_and_unique() {
        for (lang, src) in [(Lang::Pl, include_str!("pl.txt")), (Lang::Tr, include_str!("tr.txt"))] {
            let lines: Vec<_> = src.lines().filter(|l| !l.is_empty()).collect();
            assert!(lines.iter().all(|l| l.contains(" = ")));
            assert_eq!(lines.len(), table(lang).len(), "a line is repeated or malformed");
        }
        let pl: HashSet<_> = table(Lang::Pl).keys().copied().collect();
        let tr: HashSet<_> = table(Lang::Tr).keys().copied().collect();
        assert_eq!(pl, tr);
    }
}
