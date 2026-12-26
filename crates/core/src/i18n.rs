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
            Lang::En | Lang::Auto => 0,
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

pub fn set_polish(on: bool) {
    set_lang(if on { Lang::Pl } else { Lang::En });
}
pub fn polish() -> bool {
    lang() == Lang::Pl
}
pub fn chinese() -> bool {
    lang() == Lang::Zh
}

fn table(src: &'static str) -> HashMap<&'static str, &'static str> {
    src.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn table_pl() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| table(include_str!("pl.txt")))
}
fn table_zh() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| table(include_str!("zh.txt")))
}

pub fn tr(en: &'static str) -> &'static str {
    match lang() {
        Lang::Pl => table_pl().get(en).copied().unwrap_or(en),
        Lang::Zh => table_zh().get(en).copied().unwrap_or(en),
        _ => en,
    }
}
/// True when every language has a translation for `en`.
pub fn known(en: &str) -> bool {
    table_pl().contains_key(en) && table_zh().contains_key(en)
}

/// `2h 30m` → `resets in 2h 30m` / `2h 30m 后重置`.
pub fn resets_in(s: &str) -> String {
    if chinese() {
        format!("{s} 后重置")
    } else {
        format!("{} {s}", tr("resets in"))
    }
}
/// `2h` → `2h left` / `剩余 2h`.
pub fn time_left(s: &str) -> String {
    if chinese() {
        format!("剩余 {s}")
    } else {
        format!("{s} {}", tr("left"))
    }
}
/// `5 min` / `5 分钟`.
pub fn minutes(n: u64) -> String {
    if chinese() {
        format!("{n} 分钟")
    } else {
        format!("{n} min")
    }
}
/// `2 h` / `2 小时`.
pub fn hours(n: u64) -> String {
    if chinese() {
        format!("{n} 小时")
    } else {
        format!("{n} h")
    }
}

/// `n` of something, with plural forms for Polish and a measure word for Chinese:
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], "个应用")`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], zh: &str) -> String {
    if chinese() {
        return format!("{n} {zh}");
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
const MONTHS_ZH: [&str; 12] = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const DAYS_ZH: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const SHORT_ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

pub fn weekday(w: usize) -> &'static str {
    if polish() {
        DAYS_PL[w % 7]
    } else if chinese() {
        DAYS_ZH[w % 7]
    } else {
        DAYS[w % 7]
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    if polish() {
        SHORT_PL[w % 7]
    } else if chinese() {
        SHORT_ZH[w % 7]
    } else {
        &DAYS[w % 7][..3]
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    if polish() {
        MONTHS_PL_NOM[i]
    } else if chinese() {
        MONTHS_ZH[i]
    } else {
        MONTHS[i]
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `2026年12月24日 星期四`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    if polish() {
        format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i])
    } else if chinese() {
        format!("{}年{}月{}日 {}", d.y, d.m, d.d, weekday(d.weekday()))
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
        let f = |n| plural(n, "file", "files", p, "个文件");
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_polish(true);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_lang(Lang::Zh);
        assert_eq!([f(1), f(5)], ["1 个文件", "5 个文件"].map(String::from));
        assert_eq!(weekday(3), "星期四");
        assert_eq!(weekday_short(3), "周四");
        assert_eq!(month(12), "12月");
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "2026年12月24日 星期四");
        assert_eq!(tr("Settings"), "设置");
        set_polish(false);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
}
