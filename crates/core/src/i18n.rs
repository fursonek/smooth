//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiLang {
    En,
    Pl,
    Ja,
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(lang: UiLang) {
    LANG.store(lang as u8, Ordering::Relaxed);
}
pub fn lang() -> UiLang {
    match LANG.load(Ordering::Relaxed) {
        1 => UiLang::Pl,
        2 => UiLang::Ja,
        _ => UiLang::En,
    }
}
pub fn set_polish(on: bool) {
    set_lang(if on { UiLang::Pl } else { UiLang::En });
}
pub fn polish() -> bool {
    lang() == UiLang::Pl
}
pub fn japanese() -> bool {
    lang() == UiLang::Ja
}

fn table_pl() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("pl.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}
fn table_ja() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("ja.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    match lang() {
        UiLang::Pl => table_pl().get(en).copied().unwrap_or(en),
        UiLang::Ja => table_ja().get(en).copied().unwrap_or(en),
        UiLang::En => en,
    }
}
pub fn known(en: &str) -> bool {
    table_pl().contains_key(en)
}
pub fn known_ja(en: &str) -> bool {
    table_ja().contains_key(en)
}

/// `n` of something, with Polish plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
/// Japanese has no plural distinction, so the English "many" form is translated as-is.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    let word = match lang() {
        UiLang::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        UiLang::Ja => table_ja().get(many).copied().unwrap_or(many),
        UiLang::En => {
            if n == 1 {
                one
            } else {
                many
            }
        }
    };
    if japanese() {
        format!("{n}{word}")
    } else {
        format!("{n} {word}")
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_JA: [&str; 12] = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const DAYS_JA: [&str; 7] = ["月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日", "日曜日"];
const SHORT_JA: [&str; 7] = ["月", "火", "水", "木", "金", "土", "日"];

pub fn weekday(w: usize) -> &'static str {
    match lang() {
        UiLang::Pl => DAYS_PL[w % 7],
        UiLang::Ja => DAYS_JA[w % 7],
        UiLang::En => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match lang() {
        UiLang::Pl => SHORT_PL[w % 7],
        UiLang::Ja => SHORT_JA[w % 7],
        UiLang::En => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match lang() {
        UiLang::Pl => MONTHS_PL_NOM[i],
        UiLang::Ja => MONTHS_JA[i],
        UiLang::En => MONTHS[i],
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
    match lang() {
        UiLang::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        UiLang::Ja => format!("{}月{}日 {}", d.m, d.d, weekday(d.weekday())),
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
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_polish(true);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_lang(UiLang::Ja);
        assert_eq!((0..7).map(weekday_short).collect::<String>(), "月火水木金土日");
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "12月24日 木曜日");
        assert_eq!(tr("Settings"), "設定");
        assert_eq!(f(3), "3ファイル");
        set_polish(false);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
    #[test]
    fn ja_covers_pl_keys() {
        for k in table_pl().keys() {
            assert!(known_ja(k), "missing ja: {k}");
        }
        assert!(table_ja().len() >= table_pl().len());
    }
}
