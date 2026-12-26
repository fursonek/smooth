//! English is the source language; the key is the English text itself.
use crate::config::Lang;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

static LANGUAGE: AtomicU8 = AtomicU8::new(Lang::En as u8);

pub fn system_language(ui: u16, locale: &str) -> Lang {
    match ui & 0x3ff {
        0x12 => Lang::Ko,
        0x15 => Lang::Pl,
        _ if locale.starts_with("ko") => Lang::Ko,
        _ if locale.starts_with("pl") => Lang::Pl,
        _ => Lang::En,
    }
}

pub fn set_language(lang: Lang) {
    LANGUAGE.store(lang as u8, Ordering::Relaxed);
}

pub fn language() -> Lang {
    match LANGUAGE.load(Ordering::Relaxed) {
        n if n == Lang::Pl as u8 => Lang::Pl,
        n if n == Lang::Ko as u8 => Lang::Ko,
        _ => Lang::En,
    }
}

pub fn polish() -> bool {
    language() == Lang::Pl
}

pub fn korean() -> bool {
    language() == Lang::Ko
}

type Table = HashMap<&'static str, &'static str>;

fn table(lang: Lang) -> Option<&'static Table> {
    static PL: OnceLock<Table> = OnceLock::new();
    static KO: OnceLock<Table> = OnceLock::new();
    let (cache, text) = match lang {
        Lang::Pl => (&PL, include_str!("pl.txt")),
        Lang::Ko => (&KO, include_str!("ko.txt")),
        _ => return None,
    };
    Some(cache.get_or_init(|| text.lines().filter_map(|l| l.split_once(" = ")).collect()))
}

pub fn tr(en: &'static str) -> &'static str {
    table(language()).and_then(|t| t.get(en).copied()).unwrap_or(en)
}

pub fn known(en: &str) -> bool {
    [Lang::Pl, Lang::Ko].iter().all(|&lang| table(lang).is_some_and(|t| t.contains_key(en)))
}

pub fn clock(minutes: i64, h24: bool) -> String {
    if korean() && !h24 {
        let h = minutes / 60 % 24;
        let period = if h < 12 { "오전" } else { "오후" };
        let hour = (h + 11) % 12 + 1;
        format!("{period} {hour}:{:02}", minutes % 60)
    } else {
        crate::date::clock(minutes, h24)
    }
}

pub fn minutes(n: i64) -> String {
    if korean() {
        format!("{n}분")
    } else {
        format!("{n} min")
    }
}

pub fn in_minutes(n: i64) -> String {
    if korean() {
        format!("{n}분 {}", tr("in"))
    } else {
        format!("{} {n} min", tr("in"))
    }
}

pub fn span(secs: i64) -> String {
    if !korean() {
        return crate::date::span(secs);
    }
    if (1..60).contains(&secs) {
        return format!("{secs}초");
    }
    let m = (secs.max(0) + 30) / 60;
    match m {
        1440.. => format!("{}일 {}시간", m / 1440, m / 60 % 24),
        60.. => format!("{}시간 {}분", m / 60, m % 60),
        _ => format!("{m}분"),
    }
}

pub fn exact(secs: i64) -> String {
    if korean() && (61..3600).contains(&secs) && secs % 60 != 0 {
        format!("{}분 {}초", secs / 60, secs % 60)
    } else if korean() {
        span(secs)
    } else {
        crate::date::exact(secs)
    }
}

pub fn resets_in(secs: i64) -> String {
    let span = span(secs);
    if korean() {
        format!("{span} {}", tr("resets in"))
    } else {
        format!("{} {span}", tr("resets in"))
    }
}

/// `n` of something, with Polish plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    if korean() {
        return match one {
            "day" => format!("{n}일"),
            "window" => format!("창 {n}개"),
            "item" => format!("{n}개 항목"),
            "character" => format!("{n}자"),
            "account with limits" => format!("한도가 있는 계정 {n}개"),
            "reset left to use" => format!("초기화 {n}회 남음"),
            "agent waits for you" => format!("에이전트 {n}개가 응답 대기 중"),
            "agent at work" => format!("에이전트 {n}개가 작업 중"),
            _ => format!("{n} {many}"),
        };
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

const DAYS_KO: [&str; 7] = ["월요일", "화요일", "수요일", "목요일", "금요일", "토요일", "일요일"];
const SHORT_KO: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
const MONTHS_KO: [&str; 12] = ["1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월"];

pub fn weekday(w: usize) -> &'static str {
    if korean() {
        DAYS_KO[w % 7]
    } else if polish() {
        DAYS_PL[w % 7]
    } else {
        DAYS[w % 7]
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    if korean() {
        SHORT_KO[w % 7]
    } else if polish() {
        SHORT_PL[w % 7]
    } else {
        &DAYS[w % 7][..3]
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    if korean() {
        MONTHS_KO[i]
    } else if polish() {
        MONTHS_PL_NOM[i]
    } else {
        MONTHS[i]
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    if korean() {
        format!("{} {}일 {}", MONTHS_KO[i], d.d, weekday(d.weekday()))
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
    fn automatic_language() {
        assert_eq!(system_language(0x0412, "en-US"), Lang::Ko);
        assert_eq!(system_language(0x0409, "ko-KR"), Lang::Ko);
        assert_eq!(system_language(0x0415, "en-US"), Lang::Pl);
        assert_eq!(system_language(0x0409, "en-US"), Lang::En);
    }

    #[test]
    fn translations_match() {
        let pl = table(Lang::Pl).unwrap();
        let ko = table(Lang::Ko).unwrap();
        assert_eq!(pl.len(), ko.len());
        for (key, value) in pl {
            let translated = ko[key];
            assert!(!translated.is_empty(), "{key}");
            assert_eq!(value.matches("{}").count(), translated.matches("{}").count(), "{key}");
        }
    }

    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_language(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_language(Lang::Ko);
        assert_eq!(tr("Language"), "언어");
        assert_eq!(tr("unknown"), "unknown");
        assert_eq!(weekday_short(3), "목");
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "12월 24일 목요일");
        assert_eq!(in_minutes(5), "5분 후");
        assert_eq!(span(5400), "1시간 30분");
        assert_eq!(exact(90), "1분 30초");
        assert_eq!(resets_in(120), "2분 후 초기화");
        assert_eq!(clock(13 * 60 + 5, false), "오후 1:05");
        assert_eq!(clock(13 * 60 + 5, true), "13:05");
        assert_eq!(plural(2, "window", "windows", p), "창 2개");
        set_language(Lang::En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
}
