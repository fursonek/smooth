//! English is the source language; the key is the English text itself.
//!
//! A language is one file in `lang/` plus one line in `LOCALES`. The file holds `@meta = value` lines (how the language
//! names its days and months, which plural rule it follows) and `English = translation` lines. Forms of a number
//! are a line with `one|many` as the key and one form per `|` as the value.
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// What the user's setting says to follow the system.
pub const AUTO: &str = "auto";

/// The one that is always there, and the one every text falls back to.
const SOURCE: usize = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    /// `1` against the rest.
    OneOther,
    /// 1, 2-4, the rest, with the teens as the rest.
    Polish,
    /// 1 and 21, 2-4 and 22-24, the rest, with the teens as the rest.
    EastSlavic,
}
impl Rule {
    fn form(self, n: u64) -> usize {
        match (self, n % 10, n % 100) {
            (Rule::OneOther, ..) => (n != 1) as usize,
            (Rule::Polish, ..) if n == 1 => 0,
            (Rule::EastSlavic, 1, t) if t != 11 => 0,
            (Rule::Polish | Rule::EastSlavic, 2..=4, t) if !(12..=14).contains(&t) => 1,
            (Rule::Polish | Rule::EastSlavic, ..) => 2,
        }
    }
}

struct Catalog {
    name: &'static str,
    /// The primary language id Windows uses for it.
    lcid: Option<u16>,
    rule: Rule,
    decimal_comma: bool,
    /// How a date is written, with `{weekday}`, `{day}` and `{month}`.
    long_date: &'static str,
    months: Vec<&'static str>,
    months_nominative: Vec<&'static str>,
    days: Vec<&'static str>,
    days_short: Vec<&'static str>,
    /// What stands for days, hours, minutes and seconds.
    units: Vec<&'static str>,
    text: HashMap<&'static str, &'static str>,
    forms: HashMap<&'static str, Vec<&'static str>>,
}

fn list(v: &'static str) -> Vec<&'static str> {
    v.split('|').map(str::trim).collect()
}

impl Catalog {
    fn parse(source: &'static str) -> Catalog {
        let mut c = Catalog {
            name: "",
            lcid: None,
            rule: Rule::OneOther,
            decimal_comma: false,
            long_date: "{weekday}, {month} {day}",
            months: vec![],
            months_nominative: vec![],
            days: vec![],
            days_short: vec![],
            units: vec![],
            text: HashMap::new(),
            forms: HashMap::new(),
        };
        for line in source.lines() {
            let Some((key, value)) = line.split_once(" = ") else { continue };
            let value = value.trim();
            match key.strip_prefix('@') {
                Some("name") => c.name = value,
                Some("lcid") => c.lcid = u16::from_str_radix(value.trim_start_matches("0x"), 16).ok(),
                Some("plural") => {
                    c.rule = match value {
                        "polish" => Rule::Polish,
                        "east-slavic" => Rule::EastSlavic,
                        _ => Rule::OneOther,
                    }
                }
                Some("decimal") => c.decimal_comma = value == ",",
                Some("long_date") => c.long_date = value,
                Some("months") => c.months = list(value),
                Some("months_nominative") => c.months_nominative = list(value),
                Some("days") => c.days = list(value),
                Some("days_short") => c.days_short = list(value),
                Some("units") => c.units = list(value),
                Some(_) => {}
                None if key.contains('|') => {
                    c.forms.insert(key, list(value));
                }
                None => {
                    c.text.insert(key, value);
                }
            }
        }
        c
    }
}

pub struct Locale {
    /// What the settings file and `--render` call it, such as `pl`.
    pub code: &'static str,
    source: &'static str,
    catalog: OnceLock<Catalog>,
}
impl Locale {
    const fn new(code: &'static str, source: &'static str) -> Locale {
        Locale { code, source, catalog: OnceLock::new() }
    }
    fn catalog(&self) -> &Catalog {
        self.catalog.get_or_init(|| Catalog::parse(self.source))
    }
    /// In its own language, as the list of languages shows it.
    pub fn name(&self) -> &'static str {
        self.catalog().name
    }
}

/// English first. A new language is added here and gets its file in `lang/`.
static LOCALES: [Locale; 3] = [Locale::new("en", include_str!("lang/en.txt")), Locale::new("pl", include_str!("lang/pl.txt")), Locale::new("ru", include_str!("lang/ru.txt"))];

pub fn locales() -> &'static [Locale] {
    &LOCALES
}
pub fn find(code: &str) -> Option<&'static Locale> {
    LOCALES.iter().find(|l| l.code == code)
}

static LANGUAGE: AtomicUsize = AtomicUsize::new(SOURCE);

fn current() -> &'static Catalog {
    LOCALES[LANGUAGE.load(Ordering::Relaxed).min(LOCALES.len() - 1)].catalog()
}

/// An unknown code leaves the language English.
pub fn set_language(code: &str) {
    LANGUAGE.store(LOCALES.iter().position(|l| l.code == code).unwrap_or(SOURCE), Ordering::Relaxed);
}
pub fn language_code() -> &'static str {
    LOCALES[LANGUAGE.load(Ordering::Relaxed).min(LOCALES.len() - 1)].code
}
/// The language Windows is in: first by its language id, then by the name of the region settings, such as `pl-PL`.
pub fn detect(lcid: u16, locale: &str) -> &'static str {
    let region = locale.split(['-', '_']).next().unwrap_or_default();
    let by_id = LOCALES.iter().find(|l| l.catalog().lcid == Some(lcid));
    by_id.or_else(|| LOCALES.iter().find(|l| l.code == region)).map_or(LOCALES[SOURCE].code, |l| l.code)
}
/// What the user chose, or the language of the system for `auto` and for what is no longer known.
pub fn resolve(setting: &str, system: &str) -> &'static str {
    find(setting).or_else(|| find(system)).unwrap_or(&LOCALES[SOURCE]).code
}
pub fn decimal_comma() -> bool {
    current().decimal_comma
}

pub fn tr(en: &'static str) -> &'static str {
    current().text.get(en).copied().unwrap_or(en)
}
/// Whether every language other than English has this text.
pub fn known(en: &str) -> bool {
    LOCALES.iter().skip(1).all(|l| l.catalog().text.contains_key(en))
}

/// `1 file`, `2 files`: the forms of the language are under `one|many` in its file, English is used without them.
pub fn plural(n: u64, one: &str, many: &str) -> String {
    let c = current();
    let form = c.forms.get(format!("{one}|{many}").as_str()).and_then(|f| f.get(c.rule.form(n)).copied());
    format!("{n} {}", form.unwrap_or(if n == 1 { one } else { many }))
}

/// A name from the list of the language, or from English where it has none.
fn name(of: fn(&Catalog) -> &Vec<&'static str>, i: usize) -> &'static str {
    of(current()).get(i).or_else(|| of(LOCALES[SOURCE].catalog()).get(i)).copied().unwrap_or_default()
}
pub fn weekday(w: usize) -> &'static str {
    name(|c| &c.days, w % 7)
}
pub fn weekday_short(w: usize) -> &'static str {
    name(|c| &c.days_short, w % 7)
}
pub fn month(m: u8) -> &'static str {
    name(|c| &c.months_nominative, (m.max(1) as usize - 1) % 12)
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia`.
pub fn long_date(d: crate::date::Date) -> String {
    let month = name(|c| &c.months, (d.m.max(1) as usize - 1) % 12);
    current().long_date.replace("{weekday}", weekday(d.weekday())).replace("{day}", &d.d.to_string()).replace("{month}", month)
}

pub fn span(secs: i64) -> String {
    duration_units(crate::date::span(secs))
}
pub fn exact(secs: i64) -> String {
    duration_units(crate::date::exact(secs))
}
fn duration_units(s: String) -> String {
    let units = &current().units;
    s.chars().map(|c| ["d", "h", "m", "s"].iter().position(|u| u.starts_with(c)).and_then(|i| units.get(i)).map_or(c.to_string(), |u| u.to_string())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    // The language is one for the whole program, so the tests that change it take turns.
    fn alone() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn plurals_and_dates() {
        let _g = alone();
        let f = |n| plural(n, "window", "windows");
        set_language("en");
        assert_eq!((f(1), f(2)), ("1 window".into(), "2 windows".into()));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
        assert_eq!(tr("Settings"), "Settings");
        assert_eq!((weekday_short(0), weekday_short(7), month(12)), ("Mon", "Mon", "December"));
        assert_eq!(language_code(), "en");
        assert!(!decimal_comma());
        assert_eq!(exact(90), "1m 30s");

        set_language("pl");
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 okno", "3 okna", "5 okien", "12 okien", "22 okna"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        assert_eq!(tr("Settings"), "Ustawienia");
        assert_eq!(language_code(), "pl");
        assert!(decimal_comma());
        assert_eq!(exact(90), "1m 30s");

        set_language("ru");
        assert_eq!(tr("Settings"), "Настройки");
        assert_eq!(tr("A missing translation"), "A missing translation");
        assert_eq!(language_code(), "ru");
        assert!(decimal_comma());
        assert_eq!(capital(weekday(3)), "Четверг");
        assert_eq!((weekday_short(0), weekday_short(6), weekday_short(7)), ("пн", "вс", "пн"));
        assert_eq!((month(1), month(12)), ("Январь", "Декабрь"));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "четверг, 24 декабря");
        assert_eq!(long_date(crate::date::Date::new(2026, 1, 1)), "четверг, 1 января");
        assert_eq!(
            [f(0), f(1), f(2), f(5), f(11), f(12), f(14), f(21), f(22), f(101), f(111)],
            ["0 окон", "1 окно", "2 окна", "5 окон", "11 окон", "12 окон", "14 окон", "21 окно", "22 окна", "101 окно", "111 окон"].map(String::from)
        );
        assert_eq!(plural(2, "agent at work", "agents at work"), "2 агента работают");
        assert_eq!(plural(5, "account with limits", "accounts with limits"), "5 аккаунтов с лимитами");
        assert_eq!(plural(3, "a thing", "things"), "3 things");
        assert_eq!((span(4 * 3600 + 13 * 60), exact(90)), ("4ч 13м".into(), "1м 30с".into()));

        set_language("klingon");
        assert_eq!(language_code(), "en");
    }
    #[test]
    fn the_system_language_and_the_choice() {
        assert_eq!([detect(0x19, "en-US"), detect(0x15, "ru-RU"), detect(0x09, "pl-PL"), detect(0x09, "ru_RU"), detect(0x07, "de-DE"), detect(0, "")], ["ru", "pl", "pl", "ru", "en", "en"]);
        assert_eq!([resolve("auto", "pl"), resolve("ru", "pl"), resolve("klingon", "pl"), resolve("klingon", "klingon"), resolve("en", "pl")], ["pl", "ru", "pl", "en", "en"]);
    }
    #[test]
    fn catalogs_are_whole() {
        let source = LOCALES[SOURCE].catalog();
        assert_eq!(LOCALES[SOURCE].code, "en");
        assert!(source.text.is_empty());
        let codes: HashSet<_> = LOCALES.iter().map(|l| l.code).collect();
        assert_eq!(codes.len(), LOCALES.len(), "a code is used twice");
        let mut ids = HashSet::new();
        for l in &LOCALES {
            let c = l.catalog();
            assert!(!c.name.is_empty(), "{}: no name", l.code);
            assert!(c.lcid.is_none_or(|id| ids.insert(id)), "{}: the language id is used twice", l.code);
            for (what, n, v) in [("months", 12, &c.months), ("months_nominative", 12, &c.months_nominative), ("days", 7, &c.days), ("days_short", 7, &c.days_short), ("units", 4, &c.units)] {
                assert_eq!(v.len(), n, "{}: {what}", l.code);
                assert!(v.iter().all(|x| !x.is_empty()), "{}: {what} has an empty one", l.code);
            }
            assert!(["{weekday}", "{day}", "{month}"].iter().all(|p| c.long_date.contains(p)), "{}: long_date", l.code);
        }
        let others: Vec<_> = LOCALES.iter().skip(1).collect();
        let first = others[0].catalog();
        for l in &others {
            let c = l.catalog();
            let mut lines = HashSet::new();
            for line in l.source.lines().filter(|l| !l.starts_with('@')) {
                let (key, value) = line.split_once(" = ").expect("invalid translation entry");
                assert!(lines.insert(key), "{}: duplicate key: {key}", l.code);
                assert!(!value.trim().is_empty(), "{}: empty translation: {key}", l.code);
                if key.contains('|') {
                    let want = if c.rule == Rule::OneOther { 2 } else { 3 };
                    assert_eq!(c.forms[key].len(), want, "{}: forms of {key}", l.code);
                    assert!(c.forms[key].iter().all(|f| !f.is_empty()), "{}: empty form of {key}", l.code);
                } else {
                    assert_eq!(key.matches("{}").count(), value.matches("{}").count(), "{}: placeholders: {key}", l.code);
                }
            }
            let (a, b): (HashSet<_>, HashSet<_>) = (c.text.keys().collect(), first.text.keys().collect());
            assert_eq!(a, b, "{}: not the same texts as {}", l.code, others[0].code);
            let (a, b): (HashSet<_>, HashSet<_>) = (c.forms.keys().collect(), first.forms.keys().collect());
            assert_eq!(a, b, "{}: not the same forms as {}", l.code, others[0].code);
        }
    }
}
