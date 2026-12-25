//! "Dentist tomorrow 3pm" / "Dentysta jutro 15:30" → a title, a day and maybe a time.
use crate::date::Date;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub day: Date,
    /// Minutes after midnight. `None` means a thing to do, not an appointment.
    pub minutes: Option<i64>,
}

const DAYS: [&[&str]; 7] = [
    &["monday", "mon", "poniedziałek", "poniedzialek", "pon"],
    &["tuesday", "tue", "wtorek", "wt"],
    &["wednesday", "wed", "środa", "środę", "sroda", "srode", "śr"],
    &["thursday", "thu", "czwartek", "czw"],
    &["friday", "fri", "piątek", "piatek", "pt"],
    &["saturday", "sat", "sobota", "sobotę", "sobote", "sob"],
    &["sunday", "sun", "niedziela", "niedzielę", "niedziele", "nd"],
];

fn time(tok: &str) -> Option<i64> {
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

/// Chinese dates and times can run straight into the title, e.g. 明天下午三点半开会.
fn chinese_day(text: &str, today: Date) -> (Date, &str) {
    for (name, offset) in [("今天", 0), ("明天", 1), ("后天", 2)] {
        if let Some(rest) = text.strip_prefix(name) {
            return (today.add(offset), rest.trim_start());
        }
    }
    if let Some(s) = text.strip_prefix('周').or_else(|| text.strip_prefix("星期")) {
        if let Some(c) = s.chars().next() {
            if let Some(w) = "一二三四五六日".chars().position(|d| d == c || (d == '日' && c == '天')) {
                let ahead = (w as i64 - today.weekday() as i64 - 1).rem_euclid(7) + 1;
                return (today.add(ahead), s[c.len_utf8()..].trim_start());
            }
        }
    }
    (today, text)
}

fn chinese_time(text: &str) -> Option<(i64, &str)> {
    let (period, body) = ["凌晨", "早上", "上午", "中午", "下午", "晚上"].into_iter().find_map(|p| text.strip_prefix(p).map(|s| (p, s.trim_start()))).unwrap_or(("", text));
    let pos = body.find(['点', '时', ':', '：'])?;
    let hour = &body[..pos];
    let mut h = match hour {
        "两" => 2,
        "十一" => 11,
        "十二" => 12,
        _ if hour.chars().count() == 1 && !hour.is_ascii() => "零一二三四五六七八九十".chars().position(|c| hour.starts_with(c))? as i64,
        _ if hour.len() <= 2 => hour.parse::<i64>().ok()?,
        _ => return None,
    };
    let sep = body[pos..].chars().next()?;
    let rest = &body[pos + sep.len_utf8()..];
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (m, tail) = match sep {
        ':' | '：' if digits == 2 => (rest[..2].parse::<i64>().ok()?, &rest[2..]),
        ':' | '：' => return None,
        _ if rest.starts_with('半') => (30, rest.strip_prefix('半')?),
        _ if digits == 0 => (0, rest),
        _ if digits <= 2 => (rest[..digits].parse().ok()?, rest[digits..].strip_prefix('分')?),
        _ => return None,
    };
    // Leave ordinary space-separated times (including "3:00 pm") to the existing parser.
    if sep == ':' && period.is_empty() && tail.starts_with(|c: char| c.is_ascii()) {
        return None;
    }
    if !(0..24).contains(&h) || m >= 60 {
        return None;
    }
    match period {
        "下午" | "晚上" if h < 12 => h += 12,
        "中午" if (1..=5).contains(&h) => h += 12,
        "凌晨" | "上午" if h == 12 => h = 0,
        _ => {}
    }
    Some((h * 60 + m, tail.trim_start_matches(['，', ',', ' '])))
}

pub fn parse(text: &str, today: Date) -> Option<Entry> {
    let (mut day, text) = chinese_day(text.trim(), today);
    let (mut minutes, text) = chinese_time(text).map_or((None, text), |(m, rest)| (Some(m), rest));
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
                "today" | "dzisiaj" | "dziś" | "dzis" => Some(today),
                "tomorrow" | "jutro" => Some(today.add(1)),
                "pojutrze" => Some(today.add(2)),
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
            "h" | "hr" | "hour" | "hours" | "godz" | "g" | "小时" | "时" => 3600,
            "m" | "min" | "mins" | "minutes" | "minut" | "分钟" | "分" => 60,
            "s" | "sec" | "secs" | "sek" | "秒钟" | "秒" => 1,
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
    fn chinese_entries() {
        let t = Date::new(2026, 12, 24);
        let p = |s: &str| parse(s, t).map(|e| (e.title, e.day, e.minutes));
        assert_eq!(p("明天下午三点半开会"), Some(("开会".into(), t.add(1), Some(930))));
        assert_eq!(p("周五 14：30 复盘"), Some(("复盘".into(), t.add(1), Some(870))));
        assert_eq!(p("星期日早上8点15分跑步"), Some(("跑步".into(), t.add(3), Some(495))));
        assert_eq!(p("后天买牛奶"), Some(("买牛奶".into(), t.add(2), None)));
        assert_eq!(p("13:00午餐"), Some(("午餐".into(), t, Some(780))));
        assert_eq!(p("买2张车票"), Some(("买2张车票".into(), t, None)));
        assert_eq!(p("25:61开会"), Some(("25:61开会".into(), t, None)));
        assert_eq!(p("明天15点"), None);
    }
    #[test]
    fn durations() {
        assert_eq!(duration("1小时30分20秒"), Some(5420));
        assert_eq!(duration("25 分钟"), Some(1500));
        assert_eq!(duration("25小时"), None);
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
            ("1.5小时", 5400),
            ("2,5 min", 150),
            ("0.5 h 10m", 2400),
            ("1..5h", 0),
            ("1.5", 0),
        ] {
            assert_eq!(duration(s).unwrap_or(0), v, "{s}");
        }
    }
}
