//! English is the source language; the key is the English text itself.
use crate::config::Lang;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

// The UI and background workers (including town search) share the active language.
static LANGUAGE: AtomicU8 = AtomicU8::new(Lang::En as u8);

pub fn set_language(lang: Lang) {
    LANGUAGE.store(lang as u8, Ordering::Relaxed);
}

pub fn language() -> Lang {
    Lang::ALL[LANGUAGE.load(Ordering::Relaxed) as usize]
}

pub fn decimal_comma() -> bool {
    matches!(language(), Lang::Pl | Lang::Ru)
}

type Table = HashMap<&'static str, &'static str>;

fn table(lang: Lang) -> Option<&'static Table> {
    static POLISH: OnceLock<Table> = OnceLock::new();
    static RUSSIAN: OnceLock<Table> = OnceLock::new();
    let (cache, source) = match lang {
        Lang::Pl => (&POLISH, include_str!("pl.txt")),
        Lang::Ru => (&RUSSIAN, include_str!("ru.txt")),
        Lang::Auto | Lang::En => return None,
    };
    Some(cache.get_or_init(|| source.lines().filter_map(|l| l.split_once(" = ")).collect()))
}

pub fn tr(en: &'static str) -> &'static str {
    table(language()).and_then(|t| t.get(en)).copied().unwrap_or(en)
}

/// The source scan in the shell checks every translated language.
pub fn known(en: &str) -> bool {
    Lang::ALL.iter().copied().filter_map(table).all(|t| t.contains_key(en))
}

/// The singular key in each dictionary holds three forms separated by '|'.
/// Russian uses the first form for 21, 31, … too, except for 11, 111, …
pub fn plural(n: u64, one: &str, many: &str) -> String {
    let lang = language();
    let form = match (n, n % 10, n % 100) {
        (1, ..) => 0,
        (_, 1, t) if lang == Lang::Ru && t != 11 => 0,
        (_, 2..=4, t) if !(12..=14).contains(&t) => 1,
        _ => 2,
    };
    let word = table(lang).and_then(|t| t.get(one)).and_then(|s| s.split('|').nth(form)).unwrap_or(if n == 1 { one } else { many });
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
/// Polish and Russian weekdays start with a capital only at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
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
    fn dictionaries_match() {
        let pl = table(Lang::Pl).unwrap();
        let ru = table(Lang::Ru).unwrap();
        assert_eq!(pl.len(), include_str!("pl.txt").lines().count());
        assert_eq!(ru.len(), include_str!("ru.txt").lines().count());
        assert_eq!(pl.len(), ru.len());
        for (en, polish) in pl {
            let russian = ru[en];
            for text in [*polish, russian] {
                assert!(text.split('|').all(|part| !part.trim().is_empty()), "{en}");
                assert_eq!(en.matches("{}").count(), text.matches("{}").count(), "{en}");
                assert_eq!(text.split('|').count(), if polish.contains('|') { 3 } else { 1 }, "{en}");
            }
        }
    }
}
