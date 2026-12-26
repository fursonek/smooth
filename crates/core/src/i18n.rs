//! English is the source language. The key is the English text itself.
use crate::config::{Lang, Plural};
use crate::date::Date;
#[cfg(not(test))]
use std::sync::atomic::{AtomicU8, Ordering};

include!(concat!(env!("OUT_DIR"), "/keys.rs"));
include!("../bucket.rs");

pub struct Locale {
    pub tag: &'static str,
    pub name: &'static str,
    pub auto: &'static str,
    pub(crate) plural: Plural,
    pub(crate) text: &'static str,
    pub(crate) offsets: &'static [Offset],
}

impl Lang {
    pub fn resolve(self, system: Self) -> Self {
        if self == Self::Auto {
            system
        } else {
            self
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|lang| *lang != Self::Auto && lang.locale().tag.eq_ignore_ascii_case(tag))
    }
}

/// Prefer the Windows display language, even when regional formats differ.
pub fn system_language(display: &str, region: &str) -> Lang {
    fn resolve(tag: &str) -> Option<Lang> {
        if let Some(lang) = Lang::from_tag(tag) {
            return Some(lang);
        }
        let mut parts = tag.split('-');
        let primary = parts.next()?;
        if primary.eq_ignore_ascii_case("zh") {
            return match parts.next()?.to_ascii_lowercase().as_str() {
                "hant" | "tw" | "hk" | "mo" => Some(Lang::ZhTw),
                "hans" | "cn" | "sg" => Some(Lang::ZhCn),
                _ => None,
            };
        }
        Lang::from_tag(primary)
    }
    resolve(display).or_else(|| resolve(region)).unwrap_or(Lang::En)
}

#[cfg(not(test))]
static LANGUAGE: AtomicU8 = AtomicU8::new(Lang::En as u8);
// Locale-specific tests run concurrently with tests that expect English.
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

pub fn tr(en: &'static str) -> &'static str {
    let locale = language().locale();
    if locale.text.is_empty() {
        return en;
    }
    let b = bucket(en);
    let start = STARTS[b] as usize;
    let Some(slot) = KEYS[start..STARTS[b + 1] as usize].iter().position(|&key| key == en) else {
        #[cfg(debug_assertions)]
        eprintln!("Missing translation for {}: {en}", locale.tag);
        return en;
    };
    let i = start + slot;
    &locale.text[locale.offsets[i] as usize..locale.offsets[i + 1] as usize]
}

/// The catalogue gives whole phrases, so the number can go anywhere.
pub fn plural(n: u64, forms: &str) -> String {
    let index = match language().locale().plural {
        Plural::Polish => match (n, n % 10, n % 100) {
            (1, ..) => 0,
            (_, 2..=4, t) if !(12..=14).contains(&t) => 1,
            _ => 2,
        },
        Plural::OneOther => usize::from(n != 1),
        Plural::Invariant => 0,
    };
    forms.split('|').nth(index).unwrap_or(forms).replace("{}", &n.to_string())
}

pub fn decimal(s: String) -> String {
    if language() == Lang::Pl {
        s.replace('.', ",")
    } else {
        s
    }
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

pub fn weekday(w: usize) -> &'static str {
    tr(DAYS[w % 7])
}
pub fn weekday_short(w: usize) -> &'static str {
    tr(SHORT[w % 7])
}
pub fn month(m: u8) -> &'static str {
    tr(MONTHS[(m.max(1) as usize - 1) % 12])
}

pub fn month_title(d: Date) -> String {
    tr("{month} {year}").replace("{month}", month(d.m)).replace("{year}", &d.y.to_string())
}

pub fn short_date(d: Date) -> String {
    tr("{weekday} {day}").replace("{weekday}", weekday_short(d.weekday())).replace("{day}", &d.d.to_string())
}

pub fn long_date(d: Date) -> String {
    let name = if language() == Lang::Pl {
        const GENITIVE: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
        GENITIVE[(d.m.max(1) as usize - 1) % 12]
    } else {
        month(d.m)
    };
    tr("{weekday}, {month} {day}").replace("{weekday}", weekday(d.weekday())).replace("{month}", name).replace("{day}", &d.d.to_string())
}

pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogues() {
        for &lang in &Lang::ALL[1..] {
            let locale = lang.locale();
            assert_eq!(Lang::from_tag(locale.tag), Some(lang));
            assert_eq!(serde_json::to_value(lang).unwrap(), locale.tag);
            set_language(lang);
            if lang != Lang::En {
                assert_eq!(locale.offsets.len(), KEYS.len() + 1);
                let path = format!("{}/src/{}.txt", env!("CARGO_MANIFEST_DIR"), locale.tag);
                let source = std::fs::read_to_string(path).unwrap();
                for line in source.lines() {
                    let (key, value) = line.split_once(" = ").unwrap();
                    let &source_key = KEYS.iter().find(|&&k| k == key).unwrap();
                    assert_eq!(tr(source_key), value, "{}: {key}", locale.tag);
                }
            }
        }
    }

    #[test]
    fn a_bucket_match_is_not_a_translation() {
        set_language(Lang::Pl);
        assert_eq!(bucket("Settings"), bucket("Sxttings"));
        assert_ne!(tr("Settings"), "Settings");
        assert_eq!(tr("Sxttings"), "Sxttings");
        assert_eq!(tr(""), "");
    }

    #[test]
    fn detection() {
        assert_eq!(Lang::Auto.resolve(Lang::Ja), Lang::Ja);
        assert_eq!(Lang::Ko.resolve(Lang::Ja), Lang::Ko);
        assert_eq!(system_language("zh-TW", "zh-CN"), Lang::ZhTw);
        assert_eq!(system_language("zh-CN", "zh-TW"), Lang::ZhCn);
        assert_eq!(system_language("pl-PL", "ja-JP"), Lang::Pl);
        assert_eq!(system_language("de-DE", "zh-Hant-HK"), Lang::ZhTw);
        assert_eq!(system_language("", "zh-Hans-SG"), Lang::ZhCn);
        assert_eq!(system_language("ja-JP", "ko-KR"), Lang::Ja);
        assert_eq!(system_language("ko-KR", "en-US"), Lang::Ko);
        assert_eq!(system_language("en-US", "zh-TW"), Lang::En);
    }

    #[test]
    fn durations() {
        for (lang, hours, exact) in [
            (Lang::En, "2h 0m", "1m 30s"),
            (Lang::Pl, "2h 0m", "1m 30s"),
            (Lang::ZhTw, "2小時", "1分 30秒"),
            (Lang::ZhCn, "2小时", "1分 30秒"),
            (Lang::Ja, "2時間", "1分 30秒"),
            (Lang::Ko, "2시간", "1분 30초"),
        ] {
            set_language(lang);
            assert_eq!(crate::date::span(7200), hours);
            assert_eq!(crate::date::exact(90), exact);
        }
    }

    #[test]
    fn plurals_and_dates() {
        let f = |n| plural(n, tr("{} window|{} windows"));
        let date = Date::new(2026, 12, 24);
        assert_eq!([f(1), f(2)], ["1 window", "2 windows"]);
        assert_eq!(long_date(date), "Thursday, December 24");
        set_language(Lang::Pl);
        assert_eq!([f(1), f(3), f(5), f(12), f(21), f(22)], ["1 okno", "3 okna", "5 okien", "12 okien", "21 okien", "22 okna"]);
        assert_eq!(long_date(date), "czwartek, 24 grudnia");
        for (lang, day, title, num, clock) in [
            (Lang::ZhTw, "12月24日 星期四", "2026年12月", "2 個視窗", "下午 1:05"),
            (Lang::ZhCn, "12月24日 星期四", "2026年12月", "2 个窗口", "下午 1:05"),
            (Lang::Ja, "12月24日 木曜日", "2026年12月", "2 個のウィンドウ", "午後1:05"),
            (Lang::Ko, "12월 24일 목요일", "2026년 12월", "창 2개", "오후 1:05"),
        ] {
            set_language(lang);
            assert_eq!(long_date(date), day);
            assert_eq!(month_title(date), title);
            assert_eq!(f(2), num);
            assert_eq!(crate::date::clock(785, false), clock);
            let missing = "Missing translation";
            assert_eq!(tr(missing), missing);
            assert!(!short_date(date).contains('{'));
        }
    }
}
