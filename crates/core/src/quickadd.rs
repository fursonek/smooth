//! "Dentist tomorrow 3pm" / "Dentysta jutro 15:30" / "明日15時 歯医者" → a title, a day and maybe a time.
use crate::date::Date;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub day: Date,
    /// Minutes after midnight. `None` means a thing to do, not an appointment.
    pub minutes: Option<i64>,
}

const DAYS: [&[&str]; 7] = [
    &["monday", "月曜日", "月曜", "mon", "poniedziałek", "poniedzialek", "pon"],
    &["tuesday", "火曜日", "火曜", "tue", "wtorek", "wt"],
    &["wednesday", "水曜日", "水曜", "wed", "środa", "środę", "sroda", "srode", "śr"],
    &["thursday", "木曜日", "木曜", "thu", "czwartek", "czw"],
    &["friday", "金曜日", "金曜", "fri", "piątek", "piatek", "pt"],
    &["saturday", "土曜日", "土曜", "sat", "sobota", "sobotę", "sobote", "sob"],
    &["sunday", "日曜日", "日曜", "sun", "niedziela", "niedzielę", "niedziele", "nd"],
];

/// Puts spaces around days and times that Japanese writes together: `明日の15時に歯医者` → `明日 15時 歯医者`.
/// Only at the beginning, or it would find some inside of words.
fn apart(text: &str) -> String {
    const DAYS_JA: [&str; 19] =
        ["明後日", "あさって", "明日", "あした", "今日", "月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日", "日曜日", "土曜", "日曜", "月曜", "火曜", "水曜", "木曜", "金曜"];
    // What a keyboard set to Japanese writes.
    let mut rest: String = text
        .chars()
        .map(|c| match c {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            '\u{3000}' => ' ',
            c => c,
        })
        .collect();
    let mut out = String::new();
    loop {
        rest = rest.trim_start().into();
        let day = DAYS_JA.iter().find(|d| rest.starts_with(**d)).map(|d| d.len());
        let at = day.or_else(|| {
            let end = rest.char_indices().find(|(_, c)| !(c.is_ascii_digit() || "午前後時分半:".contains(*c))).map_or(rest.len(), |x| x.0);
            time(&rest[..end]).map(|_| end)
        });
        let Some(at) = at else { break };
        let mut tail = &rest[at..];
        for p in ["から", "に", "は", "、"] {
            if let Some(t) = tail.strip_prefix(p) {
                tail = t;
                break;
            }
        }
        // `明日の15時` is one time, but `明日の会議の資料` is about the meeting.
        if let Some(t) = tail.strip_prefix('の').filter(|t| t.starts_with(|c: char| c == '午' || c.is_ascii_digit())) {
            tail = t;
        }
        // `今日中に` is not a day, and neither is the beginning of a name.
        let clean = tail.len() < rest.len() - at || tail.is_empty() || tail.starts_with(|c: char| c == ' ' || c == '午' || c.is_ascii_digit());
        if !clean {
            break;
        }
        out += &rest[..at];
        out.push(' ');
        rest = tail.into();
    }
    out + &rest
}
/// `15時`, `15時30分`, `午後3時半`.
fn time_ja(t: &str) -> Option<i64> {
    let (t, pm) = match (t.strip_prefix("午前"), t.strip_prefix("午後")) {
        (Some(t), _) => (t, Some(0)),
        (_, Some(t)) => (t, Some(12)),
        _ => (t, None),
    };
    let (h, m) = if let Some((h, m)) = t.split_once('時') {
        let m = match m {
            "" => 0,
            "半" => 30,
            m => m.strip_suffix('分')?.parse().ok()?,
        };
        (h.parse::<i64>().ok()?, m)
    } else if pm.is_some() {
        let (h, m) = t.split_once(':')?;
        (h.parse().ok()?, m.parse().ok()?)
    } else {
        return None;
    };
    let h = match pm {
        Some(add) if (0..=12).contains(&h) => h % 12 + add,
        Some(_) => return None,
        None => h,
    };
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

fn time(tok: &str) -> Option<i64> {
    if let Some(m) = time_ja(tok) {
        return Some(m);
    }
    let t = tok.to_lowercase();
    let (body, pm) = if let Some(b) = t.strip_suffix("pm") {
        (b.to_string(), Some(true))
    } else if let Some(b) = t.strip_suffix("am") {
        (b.to_string(), Some(false))
    } else {
        (t, None)
    };
    let (h, m) = match body.split_once([':', '.']) {
        Some((h, m)) if m.len() == 2 => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
        Some(_) => return None,
        None if pm.is_some() => (body.parse().ok()?, 0),
        None => return None,
    };
    let h = match pm {
        Some(p) if (1..=12).contains(&h) => h % 12 + if p { 12 } else { 0 },
        Some(_) => return None,
        None => h,
    };
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

pub fn parse(text: &str, today: Date) -> Option<Entry> {
    let text = &apart(text);
    let mut day = today;
    let mut minutes = None;
    let mut words: Vec<&str> = Vec::new();
    let toks: Vec<&str> = text.split_whitespace().collect();
    let mut i = 0;
    while i < toks.len() {
        let raw = toks[i];
        let low = raw.trim_matches([',', ';']).to_lowercase();
        i += 1;
        if minutes.is_none() {
            // "3 pm"
            if let Some(next) = toks.get(i).map(|t| t.to_lowercase()).filter(|t| t == "pm" || t == "am") {
                if let Some(m) = time(&format!("{low}{next}")) {
                    minutes = Some(m);
                    i += 1;
                    drop_joiner(&mut words);
                    continue;
                }
            }
            if let Some(m) = time(&low) {
                minutes = Some(m);
                drop_joiner(&mut words);
                continue;
            }
        }
        if day == today {
            let hit = match low.as_str() {
                "today" | "dzisiaj" | "dziś" | "dzis" | "今日" => Some(today),
                "tomorrow" | "jutro" | "明日" | "あした" => Some(today.add(1)),
                "pojutrze" | "明後日" | "あさって" => Some(today.add(2)),
                _ => DAYS.iter().position(|n| n.contains(&low.as_str())).map(|wd| {
                    let ahead = (wd as i64 - today.weekday() as i64).rem_euclid(7);
                    today.add(if ahead == 0 { 7 } else { ahead })
                }),
            };
            if let Some(d) = hit {
                day = d;
                drop_joiner(&mut words);
                continue;
            }
        }
        words.push(raw);
    }
    let title = words.join(" ").trim_matches([',', ' ']).to_string();
    (!title.is_empty()).then_some(Entry { title, day, minutes })
}

fn drop_joiner(words: &mut Vec<&str>) {
    if words.last().is_some_and(|w| ["at", "on", "o", "w", "we", "na", "@"].contains(&w.to_lowercase().as_str())) {
        words.pop();
    }
}

/// `25`, `10m`, `1h 30m`, `90s`, `1:30` → seconds.
pub fn duration(text: &str) -> Option<i64> {
    let t = text.trim().to_lowercase();
    if let Ok(m) = t.parse::<i64>() {
        return (1..=1440).contains(&m).then(|| m * 60);
    }
    if let Some((m, s)) = t.split_once(':') {
        let v = m.trim().parse::<i64>().ok()?.checked_mul(60)?.checked_add(s.trim().parse().ok()?)?;
        return (v > 0 && v <= DAY_MAX).then_some(v);
    }
    let (mut total, mut num) = (0i64, String::new());
    let mut unit = String::new();
    let mut flush = |num: &mut String, unit: &mut String| -> Option<()> {
        if num.is_empty() && unit.is_empty() {
            return Some(());
        }
        let k = match unit.as_str() {
            "h" | "hr" | "hour" | "hours" | "godz" | "g" | "時間" => 3600,
            "m" | "min" | "mins" | "minutes" | "minut" | "分" => 60,
            "s" | "sec" | "secs" | "sek" | "秒" => 1,
            _ => return None,
        };
        let secs = (num.replace(',', ".").parse::<f64>().ok()? * k as f64).round();
        if !(0.0..=DAY_MAX as f64).contains(&secs) {
            return None;
        }
        total = total.checked_add(secs as i64)?;
        num.clear();
        unit.clear();
        Some(())
    };
    for c in t.chars() {
        if c.is_ascii_digit() {
            if !unit.is_empty() {
                flush(&mut num, &mut unit)?;
            }
            num.push(c);
        } else if matches!(c, '.' | ',') && !num.is_empty() && unit.is_empty() {
            // "1.5h", or "2,5 min" the way it is written in Polish.
            num.push(c);
        } else if c.is_alphabetic() {
            unit.push(c);
        }
    }
    flush(&mut num, &mut unit)?;
    (total > 0 && total <= DAY_MAX).then_some(total)
}
const DAY_MAX: i64 = 86_400;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn understands() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| parse(s, t).map(|e| (e.title, e.day, e.minutes));
        assert_eq!(p("Dentist 3pm"), Some(("Dentist".into(), t, Some(900))));
        assert_eq!(p("Dentist at 3 pm tomorrow"), Some(("Dentist".into(), t.add(1), Some(900))));
        assert_eq!(p("Dentysta jutro o 15:30"), Some(("Dentysta".into(), t.add(1), Some(930))));
        assert_eq!(p("Call Sam on Friday"), Some(("Call Sam".into(), t.add(1), None)));
        assert_eq!(p("Obiad w czwartek 12.00"), Some(("Obiad".into(), t.add(7), Some(720))));
        assert_eq!(p("Buy 2 tickets"), Some(("Buy 2 tickets".into(), t, None)));
        assert_eq!(p("15:00"), None);
        assert_eq!(p("  "), None);
    }
    #[test]
    fn understands_japanese() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| parse(s, t).map(|e| (e.title, e.day, e.minutes));
        for s in ["明日15時 歯医者", "明日の１５時に歯医者", "歯医者 明日 15:00", "明日　午後3時　歯医者", "明日 午後3:00 歯医者"] {
            assert_eq!(p(s), Some(("歯医者".into(), t.add(1), Some(900))), "{s}");
        }
        assert_eq!(p("金曜日に電話 サムさん"), Some(("電話 サムさん".into(), t.add(1), None)));
        assert_eq!(p("明後日 10時半から会議"), Some(("会議".into(), t.add(2), Some(630))));
        assert_eq!(p("牛乳を買う"), Some(("牛乳を買う".into(), t, None)));
        for s in ["今日中に提出", "明日香に連絡", "3時のおやつ係を決める会", "明日の会議の資料を作る", "25時 映画"] {
            assert_eq!(p(s), Some((s.into(), t, None)), "{s}");
        }
        for (s, days) in [("土曜に電話", 2), ("日曜に電話", 3), ("月曜に電話", 4)] {
            assert_eq!(p(s), Some(("電話".into(), t.add(days), None)), "{s}");
        }
        assert_eq!(["10分", "1時間30分", "90秒"].map(duration), [Some(600), Some(5400), Some(90)]);
    }
    #[test]
    fn durations() {
        for (s, v) in [
            ("25", 1500),
            ("10m", 600),
            ("1h 30m", 5400),
            ("1h30", 0),
            ("90s", 90),
            ("1:30", 90),
            ("5 min", 300),
            ("0", 0),
            ("abc", 0),
            ("99999999999999999999h", 0),
            ("1.5h", 5400),
            ("2,5 min", 150),
            ("0.5 h 10m", 2400),
            ("1..5h", 0),
            ("1.5", 0),
        ] {
            assert_eq!(duration(s).unwrap_or(0), v, "{s}");
        }
    }
}
