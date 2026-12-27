//! World time and timezone conversion inside search: `time tokyo`, `18:00 utc`, `9am est to berlin`.
use crate::date::{clock, Date, DAY};
use crate::search::fold;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// Formatted time at the target, e.g. `21:00` or `9:00 PM`.
    pub clock: String,
    /// Relative to the user's local date: `-1` yesterday, `0` same day, `+1` tomorrow.
    pub day_shift: i8,
    /// Target name (`Tokyo`, `UTC+3`, or empty when converting to the user's local time).
    pub target: String,
    /// Target UTC offset in minutes.
    pub target_offset: i32,
    pub detail: Detail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detail {
    /// `time tokyo`: difference in minutes against the user's local clock.
    Current { diff_min: i32 },
    /// `18:00 utc` or `18:00 utc to tokyo`.
    Converted { from_clock: String, from_label: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dst {
    None,
    Us,
    Eu,
    Au,
    Nz,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Zone {
    label: String,
    std_min: i32,
    dst: Dst,
}

struct Entry {
    label: &'static str,
    std_min: i32,
    dst: Dst,
    names: &'static [&'static str],
}

const ZONES: &[Entry] = &[
    // Fixed abbreviations.
    Entry { label: "UTC", std_min: 0, dst: Dst::None, names: &["utc", "gmt", "z"] },
    Entry { label: "EST", std_min: -300, dst: Dst::None, names: &["est"] },
    Entry { label: "EDT", std_min: -240, dst: Dst::None, names: &["edt"] },
    Entry { label: "ET", std_min: -300, dst: Dst::Us, names: &["et"] },
    Entry { label: "CST", std_min: -360, dst: Dst::None, names: &["cst"] },
    Entry { label: "CDT", std_min: -300, dst: Dst::None, names: &["cdt"] },
    Entry { label: "CT", std_min: -360, dst: Dst::Us, names: &["ct"] },
    Entry { label: "MST", std_min: -420, dst: Dst::None, names: &["mst"] },
    Entry { label: "MDT", std_min: -360, dst: Dst::None, names: &["mdt"] },
    Entry { label: "MT", std_min: -420, dst: Dst::Us, names: &["mt"] },
    Entry { label: "PST", std_min: -480, dst: Dst::None, names: &["pst"] },
    Entry { label: "PDT", std_min: -420, dst: Dst::None, names: &["pdt"] },
    Entry { label: "PT", std_min: -480, dst: Dst::Us, names: &["pt"] },
    Entry { label: "AKST", std_min: -540, dst: Dst::None, names: &["akst"] },
    Entry { label: "AKDT", std_min: -480, dst: Dst::None, names: &["akdt"] },
    Entry { label: "HST", std_min: -600, dst: Dst::None, names: &["hst"] },
    Entry { label: "BST", std_min: 60, dst: Dst::None, names: &["bst"] },
    Entry { label: "WET", std_min: 0, dst: Dst::None, names: &["wet"] },
    Entry { label: "WEST", std_min: 60, dst: Dst::None, names: &["west"] },
    Entry { label: "CET", std_min: 60, dst: Dst::None, names: &["cet"] },
    Entry { label: "CEST", std_min: 120, dst: Dst::None, names: &["cest"] },
    Entry { label: "EET", std_min: 120, dst: Dst::None, names: &["eet"] },
    Entry { label: "EEST", std_min: 180, dst: Dst::None, names: &["eest"] },
    Entry { label: "MSK", std_min: 180, dst: Dst::None, names: &["msk", "мск"] },
    Entry { label: "TRT", std_min: 180, dst: Dst::None, names: &["trt"] },
    Entry { label: "GST", std_min: 240, dst: Dst::None, names: &["gst"] },
    Entry { label: "IST", std_min: 330, dst: Dst::None, names: &["ist"] },
    Entry { label: "ICT", std_min: 420, dst: Dst::None, names: &["ict"] },
    Entry { label: "SGT", std_min: 480, dst: Dst::None, names: &["sgt"] },
    Entry { label: "HKT", std_min: 480, dst: Dst::None, names: &["hkt"] },
    Entry { label: "JST", std_min: 540, dst: Dst::None, names: &["jst"] },
    Entry { label: "KST", std_min: 540, dst: Dst::None, names: &["kst"] },
    Entry { label: "AEST", std_min: 600, dst: Dst::None, names: &["aest"] },
    Entry { label: "AEDT", std_min: 660, dst: Dst::None, names: &["aedt"] },
    Entry { label: "NZST", std_min: 720, dst: Dst::None, names: &["nzst"] },
    Entry { label: "NZDT", std_min: 780, dst: Dst::None, names: &["nzdt"] },
    Entry { label: "BRT", std_min: -180, dst: Dst::None, names: &["brt"] },
    Entry { label: "ART", std_min: -180, dst: Dst::None, names: &["art"] },
    // Americas.
    Entry { label: "New York", std_min: -300, dst: Dst::Us, names: &["new york", "nyc", "нью-йорк", "нью йорк", "нью-йорке", "нью йорке", "nowy jork"] },
    Entry { label: "Los Angeles", std_min: -480, dst: Dst::Us, names: &["los angeles", "la", "лос-анджелес", "лос анджелес", "лос-анджелесе"] },
    Entry { label: "San Francisco", std_min: -480, dst: Dst::Us, names: &["san francisco", "sf", "сан-франциско", "сан франциско"] },
    Entry { label: "Seattle", std_min: -480, dst: Dst::Us, names: &["seattle", "сиэтл", "сиэтле"] },
    Entry { label: "Chicago", std_min: -360, dst: Dst::Us, names: &["chicago", "чикаго"] },
    Entry { label: "Denver", std_min: -420, dst: Dst::Us, names: &["denver", "денвер", "денвере"] },
    Entry { label: "Phoenix", std_min: -420, dst: Dst::None, names: &["phoenix", "финикс"] },
    Entry { label: "Miami", std_min: -300, dst: Dst::Us, names: &["miami", "майами"] },
    Entry { label: "Boston", std_min: -300, dst: Dst::Us, names: &["boston", "бостон", "бостоне"] },
    Entry { label: "Austin", std_min: -360, dst: Dst::Us, names: &["austin", "остин"] },
    Entry { label: "Toronto", std_min: -300, dst: Dst::Us, names: &["toronto", "торонто"] },
    Entry { label: "Vancouver", std_min: -480, dst: Dst::Us, names: &["vancouver", "ванкувер", "ванкувере"] },
    Entry { label: "Mexico City", std_min: -360, dst: Dst::None, names: &["mexico city", "мехико"] },
    Entry { label: "São Paulo", std_min: -180, dst: Dst::None, names: &["sao paulo", "сан-паулу", "сан паулу"] },
    Entry { label: "Buenos Aires", std_min: -180, dst: Dst::None, names: &["buenos aires", "буэнос-айрес", "буэнос айрес"] },
    Entry { label: "Honolulu", std_min: -600, dst: Dst::None, names: &["honolulu", "гонолулу"] },
    Entry { label: "Anchorage", std_min: -540, dst: Dst::Us, names: &["anchorage", "анкоридж"] },
    // Europe.
    Entry { label: "London", std_min: 0, dst: Dst::Eu, names: &["london", "лондон", "лондоне", "londyn", "londres"] },
    Entry { label: "Dublin", std_min: 0, dst: Dst::Eu, names: &["dublin", "дублин", "дублине"] },
    Entry { label: "Lisbon", std_min: 0, dst: Dst::Eu, names: &["lisbon", "lisboa", "лиссабон", "лиссабоне"] },
    Entry { label: "Paris", std_min: 60, dst: Dst::Eu, names: &["paris", "париж", "париже", "paryz"] },
    Entry { label: "Berlin", std_min: 60, dst: Dst::Eu, names: &["berlin", "берлин", "берлине"] },
    Entry { label: "Warsaw", std_min: 60, dst: Dst::Eu, names: &["warsaw", "warszawa", "варшава", "варшаве"] },
    Entry { label: "Madrid", std_min: 60, dst: Dst::Eu, names: &["madrid", "мадрид", "мадриде"] },
    Entry { label: "Rome", std_min: 60, dst: Dst::Eu, names: &["rome", "roma", "рим", "риме", "rzym"] },
    Entry { label: "Amsterdam", std_min: 60, dst: Dst::Eu, names: &["amsterdam", "амстердам", "амстердаме"] },
    Entry { label: "Brussels", std_min: 60, dst: Dst::Eu, names: &["brussels", "bruxelles", "брюссель", "брюсселе"] },
    Entry { label: "Prague", std_min: 60, dst: Dst::Eu, names: &["prague", "praha", "прага", "праге", "praga"] },
    Entry { label: "Vienna", std_min: 60, dst: Dst::Eu, names: &["vienna", "wien", "вена", "вене", "wieden"] },
    Entry { label: "Zurich", std_min: 60, dst: Dst::Eu, names: &["zurich", "цюрих", "цюрихе"] },
    Entry { label: "Stockholm", std_min: 60, dst: Dst::Eu, names: &["stockholm", "стокгольм", "стокгольме"] },
    Entry { label: "Oslo", std_min: 60, dst: Dst::Eu, names: &["oslo", "осло"] },
    Entry { label: "Copenhagen", std_min: 60, dst: Dst::Eu, names: &["copenhagen", "копенгаген", "копенгагене"] },
    Entry { label: "Budapest", std_min: 60, dst: Dst::Eu, names: &["budapest", "будапешт", "будапеште"] },
    Entry { label: "Athens", std_min: 120, dst: Dst::Eu, names: &["athens", "афины", "афинах"] },
    Entry { label: "Helsinki", std_min: 120, dst: Dst::Eu, names: &["helsinki", "хельсинки"] },
    Entry { label: "Bucharest", std_min: 120, dst: Dst::Eu, names: &["bucharest", "бухарест"] },
    Entry { label: "Sofia", std_min: 120, dst: Dst::Eu, names: &["sofia", "софия"] },
    Entry { label: "Kyiv", std_min: 120, dst: Dst::Eu, names: &["kyiv", "kiev", "киев", "киеве", "київ", "kijow"] },
    Entry { label: "Kaliningrad", std_min: 120, dst: Dst::None, names: &["kaliningrad", "калининград", "калининграде"] },
    Entry { label: "Moscow", std_min: 180, dst: Dst::None, names: &["moscow", "москва", "москве", "moskwa"] },
    Entry { label: "Saint Petersburg", std_min: 180, dst: Dst::None, names: &["saint petersburg", "st petersburg", "spb", "санкт-петербург", "питер", "питере"] },
    Entry { label: "Minsk", std_min: 180, dst: Dst::None, names: &["minsk", "минск", "минске"] },
    Entry { label: "Istanbul", std_min: 180, dst: Dst::None, names: &["istanbul", "стамбул", "стамбуле"] },
    Entry { label: "Samara", std_min: 240, dst: Dst::None, names: &["samara", "самара", "самаре"] },
    Entry { label: "Yekaterinburg", std_min: 300, dst: Dst::None, names: &["yekaterinburg", "ekaterinburg", "екатеринбург", "екатеринбурге", "екб"] },
    Entry { label: "Novosibirsk", std_min: 420, dst: Dst::None, names: &["novosibirsk", "новосибирск", "новосибирске", "нск"] },
    Entry { label: "Vladivostok", std_min: 600, dst: Dst::None, names: &["vladivostok", "владивосток", "владивостоке"] },
    // Middle East, Africa & Central Asia.
    Entry { label: "Cairo", std_min: 120, dst: Dst::None, names: &["cairo", "каир", "каире"] },
    Entry { label: "Johannesburg", std_min: 120, dst: Dst::None, names: &["johannesburg", "йоханнесбург"] },
    Entry { label: "Riyadh", std_min: 180, dst: Dst::None, names: &["riyadh", "эр-рияд"] },
    Entry { label: "Dubai", std_min: 240, dst: Dst::None, names: &["dubai", "дубай", "дубае", "dubaj"] },
    Entry { label: "Tbilisi", std_min: 240, dst: Dst::None, names: &["tbilisi", "тбилиси"] },
    Entry { label: "Yerevan", std_min: 240, dst: Dst::None, names: &["yerevan", "ереван", "ереване"] },
    Entry { label: "Baku", std_min: 240, dst: Dst::None, names: &["baku", "баку"] },
    Entry { label: "Almaty", std_min: 300, dst: Dst::None, names: &["almaty", "алматы", "алма-ата"] },
    Entry { label: "Astana", std_min: 300, dst: Dst::None, names: &["astana", "астана", "астане"] },
    Entry { label: "Tashkent", std_min: 300, dst: Dst::None, names: &["tashkent", "ташкент", "ташкенте"] },
    // Asia & Oceania.
    Entry { label: "Mumbai", std_min: 330, dst: Dst::None, names: &["mumbai", "мумбаи"] },
    Entry { label: "Delhi", std_min: 330, dst: Dst::None, names: &["delhi", "new delhi", "дели"] },
    Entry { label: "Bangalore", std_min: 330, dst: Dst::None, names: &["bangalore", "bengaluru", "бангалор"] },
    Entry { label: "Bangkok", std_min: 420, dst: Dst::None, names: &["bangkok", "бангкок", "бангкоке"] },
    Entry { label: "Jakarta", std_min: 420, dst: Dst::None, names: &["jakarta", "джакарта"] },
    Entry { label: "Hanoi", std_min: 420, dst: Dst::None, names: &["hanoi", "ханой"] },
    Entry { label: "Ho Chi Minh", std_min: 420, dst: Dst::None, names: &["ho chi minh", "saigon", "хошимин"] },
    Entry { label: "Beijing", std_min: 480, dst: Dst::None, names: &["beijing", "пекин", "пекине", "pekin", "北京"] },
    Entry { label: "Shanghai", std_min: 480, dst: Dst::None, names: &["shanghai", "шанхай", "шанхае", "szanghaj", "上海"] },
    Entry { label: "Hong Kong", std_min: 480, dst: Dst::None, names: &["hong kong", "hk", "гонконг", "гонконге", "香港"] },
    Entry { label: "Taipei", std_min: 480, dst: Dst::None, names: &["taipei", "тайбэй", "台北"] },
    Entry { label: "Singapore", std_min: 480, dst: Dst::None, names: &["singapore", "сингапур", "сингапуре", "singapur"] },
    Entry { label: "Manila", std_min: 480, dst: Dst::None, names: &["manila", "манила"] },
    Entry { label: "Tokyo", std_min: 540, dst: Dst::None, names: &["tokyo", "токио", "tokio", "東京"] },
    Entry { label: "Seoul", std_min: 540, dst: Dst::None, names: &["seoul", "сеул", "сеуле", "seul", "서울"] },
    Entry { label: "Sydney", std_min: 600, dst: Dst::Au, names: &["sydney", "сидней", "сиднее"] },
    Entry { label: "Melbourne", std_min: 600, dst: Dst::Au, names: &["melbourne", "мельбурн", "мельбурне"] },
    Entry { label: "Auckland", std_min: 720, dst: Dst::Nz, names: &["auckland", "окленд", "окленде"] },
];

const TIME_PREFIXES: &[&str] = &["time", "время", "час", "czas", "zeit", "heure", "hora", "ora", "saat", "ido", "gio", "時間", "时间", "시간"];
const IN_WORDS: &[&str] = &["in", "в", "во", "w", "at"];
const TO_WORDS: &[&str] = &["to", "in", "в", "na", "->", "→"];
const LOCAL_WORDS: &[&str] = &["local", "here", "местное", "локальное", "tutaj"];

/// Evaluates `time <place>`, `<clock> <zone>`, or `<clock> <zone> to <zone>`.
pub fn eval(query: &str, utc_now: i64, local_offset_min: i32, h24: bool) -> Option<Answer> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    if let Some(rest) = strip_time_prefix(q) {
        let z = parse_zone(rest, true)?;
        let off = offset_at(&z, utc_now);
        let local_day = Date::of(utc_now + local_offset_min as i64 * 60);
        let target_secs = utc_now + off as i64 * 60;
        let target_day = Date::of(target_secs);
        let shift = (target_day.days() - local_day.days()).clamp(-1, 1) as i8;
        let mins = target_secs.rem_euclid(DAY) / 60;
        return Some(Answer { clock: clock(mins, h24), day_shift: shift, target: z.label, target_offset: off, detail: Detail::Current { diff_min: off - local_offset_min } });
    }
    eval_convert(q, utc_now, local_offset_min, h24)
}

/// Formats a UTC offset in minutes as `UTC`, `UTC+9`, `UTC-5`, `UTC+5:30`.
pub fn format_offset(mins: i32) -> String {
    if mins == 0 {
        return "UTC".into();
    }
    let sign = if mins > 0 { '+' } else { '-' };
    let a = mins.abs();
    let (h, m) = (a / 60, a % 60);
    if m == 0 {
        format!("UTC{sign}{h}")
    } else {
        format!("UTC{sign}{h}:{m:02}")
    }
}

/// Formats a relative offset difference like `+6h`, `-8h`, `+5h 30m`, or `0h`.
pub fn format_diff(diff_min: i32, h_unit: &str, m_unit: &str) -> String {
    if diff_min == 0 {
        return format!("0{h_unit}");
    }
    let sign = if diff_min > 0 { '+' } else { '-' };
    let a = diff_min.abs();
    let (h, m) = (a / 60, a % 60);
    match (h, m) {
        (0, m) => format!("{sign}{m}{m_unit}"),
        (h, 0) => format!("{sign}{h}{h_unit}"),
        (h, m) => format!("{sign}{h}{h_unit} {m}{m_unit}"),
    }
}

fn eval_convert(q: &str, utc_now: i64, local_offset_min: i32, h24: bool) -> Option<Answer> {
    let (from_min, rest) = parse_leading_clock(q)?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (src_str, dst_str) = split_target(rest);
    let src = parse_zone(src_str, false)?;
    let local_day = Date::of(utc_now + local_offset_min as i64 * 60);
    let src_off = offset_at(&src, utc_now);
    let src_day = Date::of(utc_now + src_off as i64 * 60);
    let utc_moment = src_day.at(from_min) - src_off as i64 * 60;

    let (target_label, dst_off) = match dst_str {
        Some(d) => {
            if is_local(d) {
                (String::new(), local_offset_min)
            } else {
                let z = parse_zone(d, false)?;
                let off = offset_at(&z, utc_moment);
                (z.label, off)
            }
        }
        None => (String::new(), local_offset_min),
    };

    let dst_secs = utc_moment + dst_off as i64 * 60;
    let dst_day = Date::of(dst_secs);
    let base_day = if dst_str.is_some() && !target_label.is_empty() { src_day } else { local_day };
    let shift = (dst_day.days() - base_day.days()).clamp(-1, 1) as i8;
    let dst_min = dst_secs.rem_euclid(DAY) / 60;
    Some(Answer { clock: clock(dst_min, h24), day_shift: shift, target: target_label, target_offset: dst_off, detail: Detail::Converted { from_clock: clock(from_min, h24), from_label: src.label } })
}

fn fold_str(s: &str) -> String {
    s.chars().map(fold).collect()
}

fn strip_time_prefix(q: &str) -> Option<&str> {
    let (first, rest) = q.split_once(char::is_whitespace)?;
    let first = fold_str(first);
    if !TIME_PREFIXES.contains(&first.as_str()) {
        return None;
    }
    let rest = rest.trim();
    if let Some((w, after)) = rest.split_once(char::is_whitespace) {
        if IN_WORDS.contains(&fold_str(w).as_str()) {
            return Some(after.trim()).filter(|s| !s.is_empty());
        }
    }
    (!rest.is_empty()).then_some(rest)
}

/// Splits `<source> to <target>` / `<source> -> <target>` when a separator is present.
fn split_target(s: &str) -> (&str, Option<&str>) {
    for sep in [" -> ", " → "] {
        if let Some((a, b)) = s.split_once(sep) {
            if !a.trim().is_empty() && !b.trim().is_empty() {
                return (a.trim(), Some(b.trim()));
            }
        }
    }
    let tokens: Vec<(usize, usize, &str)> = word_spans(s);
    for i in 1..tokens.len().saturating_sub(1) {
        let w = fold_str(tokens[i].2);
        if TO_WORDS.contains(&w.as_str()) {
            let a = s[..tokens[i].0].trim();
            let b = s[tokens[i].1..].trim();
            if !a.is_empty() && !b.is_empty() {
                return (a, Some(b));
            }
        }
    }
    (s.trim(), None)
}

fn word_spans(s: &str) -> Vec<(usize, usize, &str)> {
    let mut out = vec![];
    let mut start = None;
    for (i, c) in s.char_indices() {
        if c.is_whitespace() {
            if let Some(st) = start.take() {
                out.push((st, i, &s[st..i]));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(st) = start {
        out.push((st, s.len(), &s[st..]));
    }
    out
}

fn is_local(s: &str) -> bool {
    let k = fold_str(s.trim());
    LOCAL_WORDS.contains(&k.as_str())
}

/// Parses a leading clock time (`18:00`, `9am`, `9:30 pm`, `3 pm`) and returns `(minutes, rest)`.
fn parse_leading_clock(s: &str) -> Option<(i64, &str)> {
    let bytes = s.as_bytes();
    let d1 = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if d1 == 0 || d1 > 2 {
        return None;
    }
    let h: i64 = s[..d1].parse().ok()?;
    let mut i = d1;
    let mut has_colon = false;
    let m: i64 = if s.as_bytes().get(i) == Some(&b':') {
        has_colon = true;
        i += 1;
        let d2 = s.as_bytes()[i..].iter().take_while(|b| b.is_ascii_digit()).count();
        if d2 != 2 {
            return None;
        }
        let m: i64 = s[i..i + 2].parse().ok()?;
        i += 2;
        m
    } else {
        0
    };
    let after_digits = &s[i..];
    let trimmed = after_digits.trim_start();
    let (pm, rest) = if let Some(r) = strip_meridiem(trimmed, "am") {
        (Some(false), r)
    } else if let Some(r) = strip_meridiem(trimmed, "pm") {
        (Some(true), r)
    } else if has_colon {
        (None, after_digits)
    } else {
        return None;
    };
    // Require whitespace before the zone so `18:00x` is rejected.
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let hour = match pm {
        Some(is_pm) => {
            if !(1..=12).contains(&h) {
                return None;
            }
            h % 12 + if is_pm { 12 } else { 0 }
        }
        None => {
            if !(0..=23).contains(&h) {
                return None;
            }
            h
        }
    };
    if !(0..=59).contains(&m) {
        return None;
    }
    Some((hour * 60 + m, rest))
}

fn strip_meridiem<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
    let head = s.get(..tag.len())?;
    if !head.eq_ignore_ascii_case(tag) {
        return None;
    }
    let rest = &s[tag.len()..];
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then_some(rest)
}

fn parse_zone(raw: &str, allow_bare_offset: bool) -> Option<Zone> {
    let clean = raw.trim().trim_matches([',', '.', '?']);
    if clean.is_empty() {
        return None;
    }
    if let Some(off) = parse_numeric_offset(clean, allow_bare_offset) {
        return Some(Zone { label: format_offset(off), std_min: off, dst: Dst::None });
    }
    let key = fold_str(clean);
    let compact = key.split_whitespace().collect::<Vec<_>>().join(" ");
    for e in ZONES {
        if e.names.contains(&compact.as_str()) {
            return Some(Zone { label: e.label.into(), std_min: e.std_min, dst: e.dst });
        }
    }
    None
}

fn parse_numeric_offset(s: &str, allow_bare: bool) -> Option<i32> {
    let up = s.to_ascii_uppercase();
    let rest = if let Some(r) = up.strip_prefix("UTC") {
        r
    } else if let Some(r) = up.strip_prefix("GMT") {
        r
    } else if allow_bare && (up.starts_with('+') || up.starts_with('-')) {
        up.as_str()
    } else {
        return None;
    };
    if rest.is_empty() {
        return Some(0);
    }
    let (sign, rest) = match rest.as_bytes().first()? {
        b'+' => (1, &rest[1..]),
        b'-' => (-1, &rest[1..]),
        _ => return None,
    };
    let (h, m): (i32, i32) = if let Some((hs, ms)) = rest.split_once(':') {
        if ms.len() != 2 {
            return None;
        }
        (hs.parse().ok()?, ms.parse().ok()?)
    } else {
        (rest.parse().ok()?, 0)
    };
    let total = sign * (h * 60 + m);
    (m < 60 && (-720..=840).contains(&total)).then_some(total)
}

fn offset_at(z: &Zone, utc: i64) -> i32 {
    if is_dst(z.dst, z.std_min, utc) {
        z.std_min + 60
    } else {
        z.std_min
    }
}

fn is_dst(rule: Dst, std_min: i32, utc: i64) -> bool {
    let y = Date::of(utc + std_min as i64 * 60).y;
    match rule {
        Dst::None => false,
        Dst::Us => {
            let start = nth_sunday(y, 3, 2).at(2 * 60) - std_min as i64 * 60;
            let end = nth_sunday(y, 11, 1).at(2 * 60) - (std_min as i64 + 60) * 60;
            utc >= start && utc < end
        }
        Dst::Eu => {
            let start = last_sunday(y, 3).at(60);
            let end = last_sunday(y, 10).at(60);
            utc >= start && utc < end
        }
        Dst::Au => {
            let end = nth_sunday(y, 4, 1).at(3 * 60) - (std_min as i64 + 60) * 60;
            let start = nth_sunday(y, 10, 1).at(2 * 60) - std_min as i64 * 60;
            utc < end || utc >= start
        }
        Dst::Nz => {
            let end = nth_sunday(y, 4, 1).at(3 * 60) - (std_min as i64 + 60) * 60;
            let start = last_sunday(y, 9).at(2 * 60) - std_min as i64 * 60;
            utc < end || utc >= start
        }
    }
}

fn nth_sunday(y: i32, m: u8, n: u8) -> Date {
    let first = Date::new(y, m, 1);
    let ahead = (6 - first.weekday() as i64).rem_euclid(7);
    first.add(ahead + (n as i64 - 1) * 7)
}

fn last_sunday(y: i32, m: u8) -> Date {
    let last = Date::new(y, m, Date::new(y, m, 1).month_len());
    let back = (last.weekday() as i64 + 1) % 7;
    last.add(-back)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(y: i32, m: u8, d: u8, h: i64, min: i64) -> i64 {
        Date::new(y, m, d).at(h * 60 + min)
    }

    #[test]
    fn current_time_in_cities_and_zones() {
        // 2026-12-27 12:00 UTC; user in Moscow (UTC+3 -> 15:00 local).
        let now = utc(2026, 12, 27, 12, 0);
        let tokyo = eval("time tokyo", now, 180, true).unwrap();
        assert_eq!(tokyo.clock, "21:00");
        assert_eq!(tokyo.day_shift, 0);
        assert_eq!(tokyo.target, "Tokyo");
        assert_eq!(tokyo.target_offset, 540);
        assert_eq!(tokyo.detail, Detail::Current { diff_min: 360 });

        let tokyo_ru = eval("время токио", now, 180, true).unwrap();
        assert_eq!(tokyo_ru, tokyo);

        let ny_ru = eval("время в нью-йорке", now, 180, false).unwrap();
        assert_eq!(ny_ru.clock, "7:00 AM");
        assert_eq!(ny_ru.target, "New York");
        assert_eq!(ny_ru.target_offset, -300);
        assert_eq!(ny_ru.detail, Detail::Current { diff_min: -480 });

        let india = eval("time +5:30", now, 180, true).unwrap();
        assert_eq!(india.clock, "17:30");
        assert_eq!(india.target, "UTC+5:30");
        assert_eq!(india.detail, Detail::Current { diff_min: 150 });
    }

    #[test]
    fn day_rollover_tomorrow_and_yesterday() {
        // 2026-12-27 18:00 UTC; user in UTC+3 (21:00 local).
        let now = utc(2026, 12, 27, 18, 0);
        let tokyo = eval("time tokyo", now, 180, true).unwrap();
        assert_eq!(tokyo.clock, "3:00");
        assert_eq!(tokyo.day_shift, 1);

        // 2026-12-27 02:00 UTC; user in UTC+3 (05:00 local).
        let early = utc(2026, 12, 27, 2, 0);
        let la = eval("time la", early, 180, true).unwrap();
        assert_eq!(la.clock, "18:00");
        assert_eq!(la.day_shift, -1);
    }

    #[test]
    fn converts_to_local_and_between_zones() {
        let winter = utc(2026, 12, 27, 12, 0);
        let a = eval("18:00 utc", winter, 180, true).unwrap();
        assert_eq!(a.clock, "21:00");
        assert_eq!(a.day_shift, 0);
        assert_eq!(a.target, "");
        assert_eq!(a.detail, Detail::Converted { from_clock: "18:00".into(), from_label: "UTC".into() });

        let b = eval("9am est", winter, 180, true).unwrap();
        assert_eq!(b.clock, "17:00");
        assert_eq!(b.detail, Detail::Converted { from_clock: "9:00".into(), from_label: "EST".into() });

        let c = eval("18:00 utc to tokyo", winter, 180, true).unwrap();
        assert_eq!(c.clock, "3:00");
        assert_eq!(c.day_shift, 1);
        assert_eq!(c.target, "Tokyo");

        let d = eval("10:30 pm pst в мск", winter, 180, true).unwrap();
        assert_eq!(d.clock, "9:30");
        assert_eq!(d.day_shift, 1);
        assert_eq!(d.target, "MSK");

        let e = eval("14:00 jst -> local", winter, 180, true).unwrap();
        assert_eq!(e.clock, "8:00");
        assert_eq!(e.target, "");
    }

    #[test]
    fn daylight_saving_rules_follow_the_date() {
        let winter = utc(2026, 1, 15, 12, 0);
        let summer = utc(2026, 7, 15, 12, 0);

        assert_eq!(eval("time london", winter, 0, true).unwrap().target_offset, 0);
        assert_eq!(eval("time london", summer, 0, true).unwrap().target_offset, 60);

        assert_eq!(eval("time new york", winter, 0, true).unwrap().target_offset, -300);
        assert_eq!(eval("time new york", summer, 0, true).unwrap().target_offset, -240);

        // Australia is southern hemisphere: DST in Jan, standard in Jul.
        assert_eq!(eval("time sydney", winter, 0, true).unwrap().target_offset, 660);
        assert_eq!(eval("time sydney", summer, 0, true).unwrap().target_offset, 600);

        // Fixed abbreviations never shift.
        assert_eq!(eval("time est", summer, 0, true).unwrap().target_offset, -300);
        assert_eq!(eval("time edt", winter, 0, true).unwrap().target_offset, -240);
        assert_eq!(eval("time tokyo", summer, 0, true).unwrap().target_offset, 540);
    }

    #[test]
    fn formatting_helpers() {
        assert_eq!(format_offset(0), "UTC");
        assert_eq!(format_offset(180), "UTC+3");
        assert_eq!(format_offset(-300), "UTC-5");
        assert_eq!(format_offset(330), "UTC+5:30");
        assert_eq!(format_diff(0, "h", "m"), "0h");
        assert_eq!(format_diff(360, "ч", "м"), "+6ч");
        assert_eq!(format_diff(-480, "h", "m"), "-8h");
        assert_eq!(format_diff(150, "h", "m"), "+2h 30m");
    }

    #[test]
    fn ignores_non_timezone_queries() {
        let now = utc(2026, 12, 27, 12, 0);
        for q in [
            "",
            "tokyo",
            "london",
            "est",
            "utc",
            "18",
            "18:00",
            "18:00x utc",
            "25:00 utc",
            "18:60 utc",
            "13pm est",
            "0am est",
            "timer 10",
            "2+2*3",
            "time",
            "time nowhere",
            "time utc+20",
            "18:00 nowhere",
            "18:00 utc to nowhere",
        ] {
            assert_eq!(eval(q, now, 180, true), None, "{q}");
        }
    }
}
