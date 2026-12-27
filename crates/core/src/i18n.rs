//! English is the source language; the key is the English text itself.
use crate::config::Lang;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(l: Lang) {
    LANG.store(
        match l {
            Lang::Pl => 1,
            Lang::Zh => 2,
            _ => 0,
        },
        Ordering::Relaxed,
    );
}
pub fn lang() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::Pl,
        2 => Lang::Zh,
        _ => Lang::En,
    }
}
pub fn polish() -> bool {
    lang() == Lang::Pl
}
pub fn chinese() -> bool {
    lang() == Lang::Zh
}

/// The shipped language matching the language Windows itself is set to.
/// `ui_lang` is a Windows LANGID: low 10 bits are the primary language, high bits the sublanguage.
pub fn from_windows(ui_lang: u16, locale: &str) -> Lang {
    let primary = ui_lang & 0x3ff;
    let sub = ui_lang >> 10;
    if primary == 0x15 || locale.starts_with("pl") {
        Lang::Pl
    } else if (primary == 0x04 && matches!(sub, 0x02 | 0x04)) || ["zh-CN", "zh-Hans", "zh-SG"].iter().any(|p| locale.starts_with(p)) {
        Lang::Zh
    } else {
        Lang::En
    }
}

fn table_pl() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("pl.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}
fn table_zh() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("zh.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}
fn table(l: Lang) -> Option<&'static HashMap<&'static str, &'static str>> {
    match l {
        Lang::Pl => Some(table_pl()),
        Lang::Zh => Some(table_zh()),
        _ => None,
    }
}

pub fn tr(en: &'static str) -> &'static str {
    tr_in(lang(), en)
}
pub fn tr_in(l: Lang, en: &'static str) -> &'static str {
    table(l).and_then(|t| t.get(en)).copied().unwrap_or(en)
}
pub fn known(en: &str) -> bool {
    table_pl().contains_key(en) && table_zh().contains_key(en)
}
pub fn known_in(l: Lang, en: &str) -> bool {
    table(l).is_some_and(|t| t.contains_key(en))
}

/// `n` of something: Polish plural forms in `pl`, and the Chinese phrase after the number.
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], "个应用")`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], zh: &str) -> String {
    plural_in(lang(), n, one, many, pl, zh)
}
pub fn plural_in(l: Lang, n: u64, one: &str, many: &str, pl: [&str; 3], zh: &str) -> String {
    match l {
        Lang::Pl => {
            let word = match (n, n % 10, n % 100) {
                (1, ..) => pl[0],
                (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
                _ => pl[2],
            };
            format!("{n} {word}")
        }
        Lang::Zh => format!("{n}{zh}"),
        _ if n == 1 => format!("{n} {one}"),
        _ => format!("{n} {many}"),
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_ZH: [&str; 12] = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const DAYS_ZH: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const SHORT_ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

pub fn weekday(w: usize) -> &'static str {
    weekday_in(lang(), w)
}
pub fn weekday_in(l: Lang, w: usize) -> &'static str {
    match l {
        Lang::Pl => DAYS_PL[w % 7],
        Lang::Zh => DAYS_ZH[w % 7],
        _ => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    weekday_short_in(lang(), w)
}
pub fn weekday_short_in(l: Lang, w: usize) -> &'static str {
    match l {
        Lang::Pl => SHORT_PL[w % 7],
        Lang::Zh => SHORT_ZH[w % 7],
        _ => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    month_in(lang(), m)
}
pub fn month_in(l: Lang, m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match l {
        Lang::Pl => MONTHS_PL_NOM[i],
        Lang::Zh => MONTHS_ZH[i],
        _ => MONTHS[i],
    }
}
/// `December 2026` / `Grudzień 2026` / `2026年12月`.
pub fn month_year(m: u8, y: i32) -> String {
    let i = (m.max(1) as usize - 1) % 12;
    match lang() {
        Lang::Pl => format!("{} {y}", MONTHS_PL_NOM[i]),
        Lang::Zh => format!("{y}年{}月", i + 1),
        _ => format!("{} {y}", MONTHS[i]),
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `12月24日 星期四`.
pub fn long_date(d: crate::date::Date) -> String {
    long_date_in(lang(), d)
}
pub fn long_date_in(l: Lang, d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match l {
        Lang::Pl => format!("{}, {} {}", weekday_in(l, d.weekday()), d.d, MONTHS_PL[i]),
        Lang::Zh => format!("{}月{}日 {}", d.m, d.d, weekday_in(l, d.weekday())),
        _ => format!("{}, {} {}", weekday_in(l, d.weekday()), MONTHS[i], d.d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |l, n| plural_in(l, n, "file", "files", p, "个文件");
        assert_eq!((f(Lang::En, 1), f(Lang::En, 2)), ("1 file".into(), "2 files".into()));
        assert_eq!([f(Lang::Pl, 1), f(Lang::Pl, 3), f(Lang::Pl, 5), f(Lang::Pl, 12), f(Lang::Pl, 22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!((f(Lang::Zh, 1), f(Lang::Zh, 5)), ("1个文件".into(), "5个文件".into()));
        assert_eq!((0..7).map(|d| capital(weekday_in(Lang::Pl, d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!((0..7).map(|d| weekday_in(Lang::Zh, d)).collect::<String>(), "星期一星期二星期三星期四星期五星期六星期日");
        assert_eq!((0..7).map(|d| weekday_short_in(Lang::Zh, d)).collect::<String>(), "周一周二周三周四周五周六周日");
        assert_eq!(long_date_in(Lang::Pl, crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        assert_eq!(long_date_in(Lang::Zh, crate::date::Date::new(2026, 12, 24)), "12月24日 星期四");
        assert_eq!(long_date_in(Lang::En, crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
    #[test]
    fn windows_languages() {
        assert_eq!(from_windows(0x0804, "zh-CN"), Lang::Zh);
        assert_eq!(from_windows(0x1004, "zh-SG"), Lang::Zh);
        assert_eq!(from_windows(0x0404, "zh-TW"), Lang::En);
        assert_eq!(from_windows(0x0415, "pl-PL"), Lang::Pl);
        assert_eq!(from_windows(0x0409, "en-US"), Lang::En);
    }
    #[test]
    fn every_language_covers_the_same_texts() {
        let (pl, zh) = (table_pl(), table_zh());
        assert_eq!(pl.len(), zh.len());
        let missing: Vec<_> = pl.keys().filter(|k| !zh.contains_key(*k)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
