//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    En,
    Pl,
    Ja,
}

#[cfg(not(test))]
static LANGUAGE: AtomicU8 = AtomicU8::new(0);
// One test's language must not get in the way of another's.
#[cfg(test)]
thread_local!(static LANGUAGE: AtomicU8 = const { AtomicU8::new(0) });

pub fn set_language(lang: Language) {
    #[cfg(not(test))]
    LANGUAGE.store(lang as u8, Ordering::Relaxed);
    #[cfg(test)]
    LANGUAGE.with(|l| l.store(lang as u8, Ordering::Relaxed));
}
pub fn language() -> Language {
    #[cfg(not(test))]
    let n = LANGUAGE.load(Ordering::Relaxed);
    #[cfg(test)]
    let n = LANGUAGE.with(|l| l.load(Ordering::Relaxed));
    match n {
        1 => Language::Pl,
        2 => Language::Ja,
        _ => Language::En,
    }
}
pub fn polish() -> bool {
    language() == Language::Pl
}
pub fn japanese() -> bool {
    language() == Language::Ja
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("pl.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}
fn table_ja() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("ja.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    match language() {
        Language::Pl => table().get(en).copied().unwrap_or(en),
        Language::Ja => table_ja().get(en).copied().unwrap_or(en),
        Language::En => en,
    }
}
pub fn known(en: &str) -> bool {
    table().contains_key(en) && table_ja().contains_key(en)
}

/// A text and what comes after it: `resets in` + `3h`. A language that says it the other way round has a `{}` in its text.
pub fn before(text: &str, what: &str) -> String {
    if text.contains("{}") {
        text.replace("{}", what)
    } else {
        format!("{text} {what}")
    }
}
/// The same for a text that comes last: `3h` + `left`.
pub fn after(what: &str, text: &str) -> String {
    if text.contains("{}") {
        text.replace("{}", what)
    } else {
        format!("{what} {text}")
    }
}

/// `n` of something, with Polish plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
/// Japanese has one form, in its file under the English singular.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    if let Some(t) = table_ja().get(one).filter(|_| japanese()) {
        return before(t, &n.to_string());
    }
    let word = if polish() {
        match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        }
    } else if n == 1 {
        one
    } else {
        many
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const MONTHS_JA: [&str; 12] = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];
const DAYS_JA: [&str; 7] = ["月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日", "日曜日"];
const SHORT_JA: [&str; 7] = ["月", "火", "水", "木", "金", "土", "日"];

pub fn weekday(w: usize) -> &'static str {
    match language() {
        Language::Pl => DAYS_PL[w % 7],
        Language::Ja => DAYS_JA[w % 7],
        Language::En => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match language() {
        Language::Pl => SHORT_PL[w % 7],
        Language::Ja => SHORT_JA[w % 7],
        Language::En => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match language() {
        Language::Pl => MONTHS_PL_NOM[i],
        Language::Ja => MONTHS_JA[i],
        Language::En => MONTHS[i],
    }
}
/// `December 2026`, `2026年12月`.
pub fn month_year(d: crate::date::Date) -> String {
    if japanese() {
        format!("{}年{}", d.y, month(d.m))
    } else {
        format!("{} {}", month(d.m), d.y)
    }
}
/// `Thu 24`, `24日(木)`.
pub fn short_date(d: crate::date::Date) -> String {
    let day = weekday_short(d.weekday());
    if japanese() {
        format!("{}日({day})", d.d)
    } else {
        format!("{day} {}", d.d)
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `12月24日 木曜日`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match language() {
        Language::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Language::Ja => format!("{}{}日 {}", MONTHS_JA[i], d.d, weekday(d.weekday())),
        Language::En => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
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
        set_language(Language::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_language(Language::Ja);
        assert_eq!((0..7).map(weekday_short).collect::<String>(), "月火水木金土日");
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "12月24日 木曜日");
        set_language(Language::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
    #[test]
    fn japanese_has_its_own_order() {
        let d = crate::date::Date::new(2026, 12, 24);
        assert_eq!((before(tr("resets in"), "3h"), after("3h", tr("left"))), ("resets in 3h".into(), "3h left".into()));
        assert_eq!((short_date(d), month_year(d)), ("Thu 24".into(), "December 2026".into()));
        set_language(Language::Ja);
        assert_eq!((before(tr("resets in"), "3時間"), after("3時間", tr("left"))), ("3時間後にリセット".into(), "残り3時間".into()));
        assert_eq!((short_date(d), month_year(d)), ("24日(木)".into(), "2026年12月".into()));
        assert_eq!(plural(2, "window", "windows", ["okno", "okna", "okien"]), "2 個のウィンドウ");
    }
    #[test]
    fn japanese_is_complete() {
        assert_eq!(table_ja().len(), include_str!("ja.txt").lines().count(), "a line without ` = `, or a text that is there twice");
        for (en, t) in table_ja() {
            assert!(!t.is_empty() && en.matches("{}").count() <= t.matches("{}").count(), "{en}");
        }
        let missing: Vec<_> = table().keys().filter(|k| !table_ja().contains_key(*k)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
