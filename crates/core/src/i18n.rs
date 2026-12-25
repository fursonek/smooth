//! English is the source language; the key is the English text itself.
use crate::config::Lang;
use crate::date::Date;
use std::collections::HashMap;
use std::sync::OnceLock;

#[cfg(not(test))]
use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(test))]
static LANGUAGE: AtomicU8 = AtomicU8::new(Lang::En as u8);

// A language change in one unit test must not affect other tests running in parallel.
#[cfg(test)]
thread_local! {
    static LANGUAGE: std::cell::Cell<Lang> = const { std::cell::Cell::new(Lang::En) };
}

pub fn set_language(lang: Lang) {
    #[cfg(test)]
    LANGUAGE.set(lang);
    #[cfg(not(test))]
    LANGUAGE.store(lang as u8, Ordering::Relaxed);
}
pub fn language() -> Lang {
    #[cfg(test)]
    return LANGUAGE.get();
    #[cfg(not(test))]
    Lang::ALL[LANGUAGE.load(Ordering::Relaxed) as usize]
}
pub fn polish() -> bool {
    language() == Lang::Pl
}
pub fn chinese() -> bool {
    language() == Lang::ZhCn
}

type Translations = HashMap<&'static str, &'static str>;
fn parse(source: &'static str) -> Translations {
    source.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn pl() -> &'static Translations {
    static TABLE: OnceLock<Translations> = OnceLock::new();
    TABLE.get_or_init(|| parse(include_str!("pl.txt")))
}
fn zh() -> &'static Translations {
    static TABLE: OnceLock<Translations> = OnceLock::new();
    TABLE.get_or_init(|| parse(include_str!("zh-CN.txt")))
}
pub fn tr(en: &'static str) -> &'static str {
    let table = match language() {
        Lang::ZhCn => zh(),
        Lang::Pl => pl(),
        _ => return en,
    };
    table.get(en).copied().unwrap_or(en)
}
pub fn known(en: &str) -> bool {
    pl().contains_key(en) && zh().contains_key(en)
}

/// `n` of something, with Polish plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    if chinese() {
        if let Some(word) = zh().get(one) {
            return format!("{n} {word}");
        }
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
const DAYS_ZH: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const SHORT_ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
const MONTHS_ZH: [&str; 12] = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];

pub fn weekday(w: usize) -> &'static str {
    if chinese() {
        DAYS_ZH[w % 7]
    } else if polish() {
        DAYS_PL[w % 7]
    } else {
        DAYS[w % 7]
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    if chinese() {
        SHORT_ZH[w % 7]
    } else if polish() {
        SHORT_PL[w % 7]
    } else {
        &DAYS[w % 7][..3]
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    if chinese() {
        MONTHS_ZH[i]
    } else if polish() {
        MONTHS_PL_NOM[i]
    } else {
        MONTHS[i]
    }
}
pub fn short_date(d: Date) -> String {
    let day = weekday_short(d.weekday());
    if chinese() {
        format!("{}{}日 {day}", month(d.m), d.d)
    } else {
        format!("{day} {}", d.d)
    }
}
pub fn month_year(d: Date) -> String {
    if chinese() {
        format!("{}年{}", d.y, month(d.m))
    } else {
        format!("{} {}", month(d.m), d.y)
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia`.
pub fn long_date(d: Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    if chinese() {
        format!("{}{}日 {}", month(d.m), d.d, weekday(d.weekday()))
    } else if polish() {
        format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i])
    } else {
        format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d)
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
        set_language(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_language(Lang::ZhCn);
        assert_eq!(f(2), "2 个文件");
        assert_eq!(tr("Settings"), "设置");
        assert_eq!(crate::date::span(7200), "2小时");
        assert_eq!(crate::date::span(4200), "1小时10分");
        assert_eq!(crate::date::clock(785, false), "下午1:05");
        assert_eq!(weekday_short(6), "周日");
        let date = Date::new(2026, 12, 24);
        assert_eq!(short_date(date), "12月24日 周四");
        assert_eq!(month_year(date), "2026年12月");
        assert_eq!(long_date(date), "12月24日 星期四");
        set_language(Lang::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
    #[test]
    fn chinese_translations_preserve_placeholders() {
        assert_eq!(zh().len(), include_str!("zh-CN.txt").lines().count());
        for (key, value) in zh() {
            assert!(!value.is_empty(), "{key}");
            for token in ["{}", "{greeting}", "{name}"] {
                assert_eq!(key.matches(token).count(), value.matches(token).count(), "{key}");
            }
        }
        for key in pl().keys() {
            assert!(zh().contains_key(key), "{key}");
        }
    }
}
