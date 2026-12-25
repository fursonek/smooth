//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Polish,
    Russian,
}

impl Language {
    pub const ALL: [Language; 3] = [Language::English, Language::Polish, Language::Russian];

    /// The two letters web services know it by.
    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Polish => "pl",
            Language::Russian => "ru",
        }
    }
}

static LANGUAGE: AtomicU8 = AtomicU8::new(Language::English as u8);

pub fn set_language(l: Language) {
    LANGUAGE.store(l as u8, Ordering::Relaxed);
}

pub fn language() -> Language {
    Language::ALL[LANGUAGE.load(Ordering::Relaxed) as usize]
}

/// What Windows is set to: the language of its interface (a `LANGID`), or the locale of the user.
pub fn system_language(ui: u16, locale: &str) -> Language {
    let is = |primary: u16, code: &str| ui & 0x3ff == primary || locale.starts_with(code);
    // Polish is asked first: whoever got it before keeps it.
    if is(0x15, "pl") {
        Language::Polish
    } else if is(0x19, "ru") {
        Language::Russian
    } else {
        Language::English
    }
}

type Table = HashMap<&'static str, &'static str>;

fn parse(file: &'static str) -> Table {
    file.lines().filter_map(|l| l.split_once(" = ")).collect()
}

fn table(l: Language) -> Option<&'static Table> {
    static PL: OnceLock<Table> = OnceLock::new();
    static RU: OnceLock<Table> = OnceLock::new();
    match l {
        Language::English => None,
        Language::Polish => Some(PL.get_or_init(|| parse(include_str!("pl.txt")))),
        Language::Russian => Some(RU.get_or_init(|| parse(include_str!("ru.txt")))),
    }
}

fn lookup(key: &str) -> Option<&'static str> {
    table(language())?.get(key).copied()
}

pub fn tr(en: &'static str) -> &'static str {
    lookup(en).unwrap_or(en)
}

/// For English words with two meanings: the key says which one is meant.
pub fn tr_as(key: &'static str, en: &'static str) -> &'static str {
    lookup(key).unwrap_or(en)
}

pub fn known(l: Language, key: &str) -> bool {
    table(l).is_none_or(|t| t.contains_key(key))
}

/// `n` of something. Polish and Russian have three forms, for one, a few and many:
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], ["приложение", "приложения", "приложений"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], ru: [&str; 3]) -> String {
    plural_in(language(), n, one, many, pl, ru)
}

fn plural_in(l: Language, n: u64, one: &str, many: &str, pl: [&str; 3], ru: [&str; 3]) -> String {
    let few = (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100));
    let word = match l {
        Language::English if n == 1 => one,
        Language::English => many,
        Language::Polish => {
            pl[if n == 1 {
                0
            } else if few {
                1
            } else {
                2
            }]
        }
        // Also 21, 31…, but not 11.
        Language::Russian => {
            ru[if n % 10 == 1 && n % 100 != 11 {
                0
            } else if few {
                1
            } else {
                2
            }]
        }
    };
    format!("{n} {word}")
}

#[derive(Clone, Copy)]
pub(crate) enum Unit {
    Days,
    Hours,
    Minutes,
    Seconds,
}

/// A number with its unit of time: `4h`, in Russian `4 ч`.
pub(crate) fn amount(l: Language, n: i64, unit: Unit) -> String {
    let (short, russian) = match unit {
        Unit::Days => ("d", "д"),
        Unit::Hours => ("h", "ч"),
        Unit::Minutes => ("m", "мин"),
        Unit::Seconds => ("s", "с"),
    };
    match l {
        Language::Russian => format!("{n} {russian}"),
        _ => format!("{n}{short}"),
    }
}

/// A number written with a point, the way the language writes it.
pub fn decimal(number: String) -> String {
    match language() {
        Language::English => number,
        Language::Polish | Language::Russian => number.replace('.', ","),
    }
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
    weekday_in(language(), w)
}

fn weekday_in(l: Language, w: usize) -> &'static str {
    match l {
        Language::English => DAYS[w % 7],
        Language::Polish => DAYS_PL[w % 7],
        Language::Russian => DAYS_RU[w % 7],
    }
}

pub fn weekday_short(w: usize) -> &'static str {
    weekday_short_in(language(), w)
}

fn weekday_short_in(l: Language, w: usize) -> &'static str {
    match l {
        Language::English => &DAYS[w % 7][..3],
        Language::Polish => SHORT_PL[w % 7],
        Language::Russian => SHORT_RU[w % 7],
    }
}

pub fn month(m: u8) -> &'static str {
    month_in(language(), m)
}

fn month_in(l: Language, m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match l {
        Language::English => MONTHS[i],
        Language::Polish => MONTHS_PL_NOM[i],
        Language::Russian => MONTHS_RU_NOM[i],
    }
}

/// Polish and Russian names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// `Thursday, December 24` / `czwartek, 24 grudnia` / `четверг, 24 декабря`.
pub fn long_date(d: crate::date::Date) -> String {
    long_date_in(language(), d)
}

fn long_date_in(l: Language, d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    let day = weekday_in(l, d.weekday());
    match l {
        Language::English => format!("{day}, {} {}", MONTHS[i], d.d),
        Language::Polish => format!("{day}, {} {}", d.d, MONTHS_PL[i]),
        Language::Russian => format!("{day}, {} {}", d.d, MONTHS_RU[i]),
    }
}

// The tests leave the language of the program alone: others run beside them and expect English.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::Date;
    use std::collections::HashSet;

    const TABLES: [(&str, &str); 2] = [("pl", include_str!("pl.txt")), ("ru", include_str!("ru.txt"))];

    #[test]
    fn plurals_and_dates() {
        use Language::*;
        let f = |l, n| plural_in(l, n, "file", "files", ["plik", "pliki", "plików"], ["файл", "файла", "файлов"]);
        assert_eq!([1, 2].map(|n| f(English, n)), ["1 file", "2 files"]);
        assert_eq!([1, 3, 5, 12, 21, 22].map(|n| f(Polish, n)), ["1 plik", "3 pliki", "5 plików", "12 plików", "21 plików", "22 pliki"]);
        assert_eq!([0, 1, 2, 5, 11].map(|n| f(Russian, n)), ["0 файлов", "1 файл", "2 файла", "5 файлов", "11 файлов"]);
        assert_eq!([12, 14, 21, 22, 25].map(|n| f(Russian, n)), ["12 файлов", "14 файлов", "21 файл", "22 файла", "25 файлов"]);
        assert_eq!([101, 111, 112, 121].map(|n| f(Russian, n)), ["101 файл", "111 файлов", "112 файлов", "121 файл"]);

        assert_eq!((0..7).map(|d| capital(weekday_in(Polish, d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!((0..7).map(|d| capital(weekday_in(Russian, d))).collect::<String>(), "ПонедельникВторникСредаЧетвергПятницаСубботаВоскресенье");
        assert_eq!((0..7).map(|d| weekday_short_in(Russian, d)).collect::<Vec<_>>(), ["пн", "вт", "ср", "чт", "пт", "сб", "вс"]);
        assert_eq!((month_in(Russian, 1), month_in(Russian, 12)), ("Январь", "Декабрь"));
        let day = Date::new(2026, 12, 24);
        assert_eq!(Language::ALL.map(|l| long_date_in(l, day)), ["Thursday, December 24", "czwartek, 24 grudnia", "четверг, 24 декабря"]);
    }

    #[test]
    fn the_language_of_windows() {
        use Language::*;
        assert_eq!(system_language(0x0409, "en-US"), English);
        assert_eq!(system_language(0x0415, "en-US"), Polish);
        assert_eq!(system_language(0x0409, "pl-PL"), Polish);
        assert_eq!(system_language(0x0419, "en-US"), Russian);
        assert_eq!(system_language(0x0409, "ru-RU"), Russian);
        assert_eq!(system_language(0x0419, "pl-PL"), Polish);
        assert_eq!(system_language(0x0407, "de-DE"), English);
    }

    #[test]
    fn tables_are_well_formed() {
        let [pl, ru] = TABLES.map(|(name, file)| {
            let mut keys = HashSet::new();
            for line in file.lines() {
                let (en, t) = line.split_once(" = ").unwrap_or_else(|| panic!("{name}: {line}"));
                assert!(keys.insert(en), "{name}, twice: {en}");
                assert!(!t.is_empty() && t == t.trim(), "{name}: {line}");
                assert_eq!(t.matches("{}").count(), en.matches("{}").count(), "{name}: {line}");
            }
            keys
        });
        let apart: Vec<_> = pl.symmetric_difference(&ru).collect();
        assert!(apart.is_empty(), "only in one of the tables: {apart:?}");
    }

    #[test]
    fn russian_is_written_in_cyrillic() {
        let cyrillic = |c: char| ('\u{400}'..='\u{4ff}').contains(&c);
        for (en, ru) in parse(include_str!("ru.txt")) {
            assert!(en == "Wi-Fi" || ru.chars().any(cyrillic), "not translated: {en}");
            // Latin letters that look like Cyrillic ones are easy to type by mistake.
            let mixed = ru.split(|c: char| !c.is_alphabetic()).find(|w| w.chars().any(cyrillic) && w.chars().any(|c| c.is_ascii_alphabetic()));
            assert_eq!(mixed, None, "two alphabets in one word: {ru}");
        }
    }
}
