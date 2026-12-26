//! English is the source language; the key is the English text itself.
//! Polish and Simplified Chinese live in `pl.txt` and `zh.txt`.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    En,
    Pl,
    Zh,
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(l: Lang) {
    LANG.store(
        match l {
            Lang::En => 0,
            Lang::Pl => 1,
            Lang::Zh => 2,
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
/// What the settings call `Auto`: Chinese Windows first, then Polish, otherwise English.
pub fn auto_lang(chinese: bool, polish: bool) -> Lang {
    if chinese {
        Lang::Zh
    } else if polish {
        Lang::Pl
    } else {
        Lang::En
    }
}
pub fn polish() -> bool {
    lang() == Lang::Pl
}
pub fn chinese() -> bool {
    lang() == Lang::Zh
}

fn load(src: &'static str) -> HashMap<&'static str, &'static str> {
    src.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn pl_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| load(include_str!("pl.txt")))
}
fn zh_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| load(include_str!("zh.txt")))
}
/// The words of the language in use. English has no table: its keys are English already.
fn table() -> &'static HashMap<&'static str, &'static str> {
    match lang() {
        Lang::Zh => zh_table(),
        _ => pl_table(),
    }
}

pub fn tr(en: &'static str) -> &'static str {
    match lang() {
        Lang::En => en,
        _ => table().get(en).copied().unwrap_or(en),
    }
}
pub fn known(en: &str) -> bool {
    match lang() {
        Lang::Zh => zh_table().contains_key(en),
        _ => pl_table().contains_key(en),
    }
}

/// `n` of something: Polish has three plural forms, Chinese has none, English two.
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])` gives `5 个应用` in Chinese,
/// whose noun (`app = 个应用`) sits in `zh.txt` beside the other words.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    if chinese() {
        if let Some(w) = zh_table().get(one).or_else(|| zh_table().get(many)) {
            return format!("{n} {w}");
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
const MONTHS_ZH: [&str; 12] = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const DAYS_ZH: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const SHORT_ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

pub fn weekday(w: usize) -> &'static str {
    match lang() {
        Lang::Zh => DAYS_ZH[w % 7],
        Lang::Pl => DAYS_PL[w % 7],
        Lang::En => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match lang() {
        Lang::Zh => SHORT_ZH[w % 7],
        Lang::Pl => SHORT_PL[w % 7],
        Lang::En => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match lang() {
        Lang::Zh => MONTHS_ZH[i],
        Lang::Pl => MONTHS_PL_NOM[i],
        Lang::En => MONTHS[i],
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
    match lang() {
        Lang::Zh => format!("{}年{}月{}日 {}", d.y, d.m, d.d, weekday(d.weekday())),
        Lang::Pl => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        Lang::En => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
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
        set_lang(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_lang(Lang::Zh);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "星期一星期二星期三星期四星期五星期六星期日");
        assert_eq!([f(1), f(5)].map(|s| s), ["1 个文件".to_string(), "5 个文件".to_string()]);
        assert_eq!(plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"]), "5 个应用");
        assert_eq!((0..7).map(weekday_short).collect::<Vec<_>>(), ["周一", "周二", "周三", "周四", "周五", "周六", "周日"]);
        assert_eq!([month(1), month(12)], ["1月", "12月"]);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 26)), "2026年12月26日 星期六");
        assert_eq!(tr("Settings"), "设置");
        assert_eq!(tr("English only"), "English only");
        set_lang(Lang::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
}
