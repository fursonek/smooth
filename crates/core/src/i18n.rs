//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Locale {
    #[default]
    En = 0,
    Pl = 1,
    Ru = 2,
}

impl Locale {
    pub const TRANSLATED: &'static [Locale] = &[Locale::Pl, Locale::Ru];
    pub const fn code(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Pl => "pl",
            Locale::Ru => "ru",
        }
    }
    pub const fn decimal_comma(self) -> bool {
        matches!(self, Locale::Pl | Locale::Ru)
    }
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Locale::Pl,
            2 => Locale::Ru,
            _ => Locale::En,
        }
    }
}

static LOCALE: AtomicU8 = AtomicU8::new(0);

pub fn set_locale(l: Locale) {
    LOCALE.store(l as u8, Ordering::Relaxed);
}
pub fn locale() -> Locale {
    Locale::from_u8(LOCALE.load(Ordering::Relaxed))
}

fn parse_table(src: &'static str) -> HashMap<&'static str, &'static str> {
    src.lines().filter_map(|l| l.split_once(" = ")).collect()
}

fn table(l: Locale) -> Option<&'static HashMap<&'static str, &'static str>> {
    static PL: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static RU: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    match l {
        Locale::En => None,
        Locale::Pl => Some(PL.get_or_init(|| parse_table(include_str!("pl.txt")))),
        Locale::Ru => Some(RU.get_or_init(|| parse_table(include_str!("ru.txt")))),
    }
}

pub fn tr_in(l: Locale, en: &'static str) -> &'static str {
    table(l).and_then(|t| t.get(en).copied()).unwrap_or(en)
}
pub fn tr(en: &'static str) -> &'static str {
    tr_in(locale(), en)
}
pub fn known_in(l: Locale, en: &str) -> bool {
    table(l).is_none_or(|t| t.contains_key(en))
}
pub fn known(en: &str) -> bool {
    Locale::TRANSLATED.iter().all(|&l| known_in(l, en))
}

/// `n` of something, using `one|many = f0|f1|f2` entries in each locale table.
pub fn plural_in(l: Locale, n: u64, one: &str, many: &str) -> String {
    let fallback = if n == 1 { one } else { many };
    let word = table(l)
        .and_then(|t| t.get(format!("{one}|{many}").as_str()).copied())
        .and_then(|v| {
            let mut forms = v.split('|');
            let f = [forms.next()?, forms.next()?, forms.next()?];
            let idx = match l {
                Locale::Pl => match (n, n % 10, n % 100) {
                    (1, ..) => 0,
                    (_, 2..=4, t) if !(12..=14).contains(&t) => 1,
                    _ => 2,
                },
                Locale::Ru => match (n % 10, n % 100) {
                    (1, t) if t != 11 => 0,
                    (2..=4, t) if !(12..=14).contains(&t) => 1,
                    _ => 2,
                },
                Locale::En => return None,
            };
            Some(f[idx])
        })
        .unwrap_or(fallback);
    format!("{n} {word}")
}
pub fn plural(n: u64, one: &str, many: &str) -> String {
    plural_in(locale(), n, one, many)
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MONTHS_RU_NOM: [&str; 12] = ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const DAYS_RU: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const SHORT_RU: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];

pub fn weekday_in(l: Locale, w: usize) -> &'static str {
    match l {
        Locale::En => DAYS[w % 7],
        Locale::Pl => DAYS_PL[w % 7],
        Locale::Ru => DAYS_RU[w % 7],
    }
}
pub fn weekday(w: usize) -> &'static str {
    weekday_in(locale(), w)
}
pub fn weekday_short_in(l: Locale, w: usize) -> &'static str {
    match l {
        Locale::En => &DAYS[w % 7][..3],
        Locale::Pl => SHORT_PL[w % 7],
        Locale::Ru => SHORT_RU[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    weekday_short_in(locale(), w)
}
pub fn month_in(l: Locale, m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match l {
        Locale::En => MONTHS[i],
        Locale::Pl => MONTHS_PL_NOM[i],
        Locale::Ru => MONTHS_RU_NOM[i],
    }
}
pub fn month(m: u8) -> &'static str {
    month_in(locale(), m)
}
/// Polish and Russian names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `четверг, 24 декабря`.
pub fn long_date_in(l: Locale, d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match l {
        Locale::En => format!("{}, {} {}", weekday_in(l, d.weekday()), MONTHS[i], d.d),
        Locale::Pl => format!("{}, {} {}", weekday_in(l, d.weekday()), d.d, MONTHS_PL[i]),
        Locale::Ru => format!("{}, {} {}", weekday_in(l, d.weekday()), d.d, MONTHS_RU[i]),
    }
}
pub fn long_date(d: crate::date::Date) -> String {
    long_date_in(locale(), d)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let d = crate::date::Date::new(2026, 12, 24);
        assert_eq!((plural_in(Locale::En, 1, "window", "windows"), plural_in(Locale::En, 2, "window", "windows")), ("1 window".into(), "2 windows".into()));
        assert_eq!((0..7).map(|w| capital(weekday_in(Locale::Pl, w))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!((0..7).map(|w| capital(weekday_in(Locale::Ru, w))).collect::<String>(), "ПонедельникВторникСредаЧетвергПятницаСубботаВоскресенье");
        assert_eq!([1, 3, 5, 12, 21, 22].map(|n| plural_in(Locale::Pl, n, "window", "windows")), ["1 okno", "3 okna", "5 okien", "12 okien", "21 okien", "22 okna"].map(String::from));
        assert_eq!(
            [0, 1, 2, 4, 5, 11, 12, 21, 22, 25, 101, 111].map(|n| plural_in(Locale::Ru, n, "window", "windows")),
            ["0 окон", "1 окно", "2 окна", "4 окна", "5 окон", "11 окон", "12 окон", "21 окно", "22 окна", "25 окон", "101 окно", "111 окон"].map(String::from)
        );
        assert_eq!(long_date_in(Locale::En, d), "Thursday, December 24");
        assert_eq!(long_date_in(Locale::Pl, d), "czwartek, 24 grudnia");
        assert_eq!(long_date_in(Locale::Ru, d), "четверг, 24 декабря");
    }

    #[test]
    fn tables_are_well_formed() {
        fn check<'a>(name: &str, src: &'a str) -> std::collections::HashSet<&'a str> {
            let mut keys = std::collections::HashSet::new();
            for (idx, line) in src.lines().enumerate() {
                let (k, v) = line.split_once(" = ").unwrap_or_else(|| panic!("{name}:{}: missing ` = `", idx + 1));
                assert!(!k.is_empty() && !v.is_empty(), "{name}:{}: empty key or value", idx + 1);
                assert!(keys.insert(k), "{name}:{}: duplicate key `{k}`", idx + 1);
                if k.contains('|') {
                    let parts: Vec<_> = v.split('|').collect();
                    assert_eq!(parts.len(), 3, "{name}:{}: plural `{k}` must have 3 forms", idx + 1);
                    assert!(parts.iter().all(|p| !p.is_empty()), "{name}:{}: empty plural form in `{k}`", idx + 1);
                }
            }
            keys
        }
        let pl = check("pl.txt", include_str!("pl.txt"));
        let ru = check("ru.txt", include_str!("ru.txt"));
        let missing_ru: Vec<_> = pl.difference(&ru).collect();
        let extra_ru: Vec<_> = ru.difference(&pl).collect();
        assert!(missing_ru.is_empty(), "missing in ru.txt: {missing_ru:?}");
        assert!(extra_ru.is_empty(), "extra in ru.txt: {extra_ru:?}");
    }
}
