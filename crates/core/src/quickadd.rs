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
    &["monday", "mon", "poniedziałek", "poniedzialek", "pon", "周一", "星期一", "礼拜一"],
    &["tuesday", "tue", "wtorek", "wt", "周二", "星期二", "礼拜二"],
    &["wednesday", "wed", "środa", "środę", "sroda", "srode", "śr", "周三", "星期三", "礼拜三"],
    &["thursday", "thu", "czwartek", "czw", "周四", "星期四", "礼拜四"],
    &["friday", "fri", "piątek", "piatek", "pt", "周五", "星期五", "礼拜五"],
    &["saturday", "sat", "sobota", "sobotę", "sobote", "sob", "周六", "星期六", "礼拜六"],
    &["sunday", "sun", "niedziela", "niedzielę", "niedziele", "nd", "周日", "周天", "星期日", "星期天", "礼拜日", "礼拜天"],
];

const ZH_DAY_WORDS: &[&str] = &[
    "今天",
    "今日",
    "明天",
    "明日",
    "后天",
    "後天",
    "周一",
    "周天",
    "周二",
    "周三",
    "周四",
    "周五",
    "周六",
    "周日",
    "星期一",
    "星期二",
    "星期三",
    "星期四",
    "星期五",
    "星期六",
    "星期日",
    "星期天",
    "礼拜一",
    "礼拜二",
    "礼拜三",
    "礼拜四",
    "礼拜五",
    "礼拜六",
    "礼拜日",
    "礼拜天",
];

/// Splits a Chinese sentence without spaces into words, a day and a time: `明天下午3点看牙医`.
fn split_part(part: &str, out: &mut Vec<String>) {
    let mut start = 0;
    let mut i = 0;
    while i < part.len() {
        let rest = &part[i..];
        let hit = ZH_DAY_WORDS.iter().find(|w| rest.starts_with(**w)).map(|w| w.len()).or_else(|| zh_time_prefix(rest));
        if let Some(n) = hit {
            if i > start {
                out.push(part[start..i].to_string());
            }
            out.push(part[i..i + n].to_string());
            i += n;
            start = i;
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    if start < part.len() {
        out.push(part[start..].to_string());
    }
}
fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in text.split_whitespace() {
        split_part(part, &mut out);
    }
    out
}
/// The length of a time of day at the start of `s`: `下午3点半`, `15:30`, `3点`.
fn zh_time_prefix(s: &str) -> Option<usize> {
    let mut at = 0;
    for p in ["上午", "早上", "凌晨", "中午", "下午", "晚上", "傍晚"] {
        if s.starts_with(p) {
            at = p.len();
            break;
        }
    }
    let rest = &s[at..];
    let digits: usize = rest.chars().take_while(|c| c.is_ascii_digit()).map(char::len_utf8).sum();
    if digits == 0 || digits > 2 {
        return None;
    }
    let after = &rest[digits..];
    let sep = after.chars().next()?;
    let mut len = at + digits;
    if matches!(sep, '点' | '时' | '時') {
        len += sep.len_utf8();
        let tail = &s[len..];
        if tail.starts_with('半') {
            return Some(len + '半'.len_utf8());
        }
        let mins: usize = tail.chars().take_while(|c| c.is_ascii_digit()).map(char::len_utf8).sum();
        if mins > 0 && mins <= 2 {
            len += mins;
            if s[len..].starts_with('分') {
                len += '分'.len_utf8();
            }
        }
        Some(len)
    } else if matches!(sep, ':' | '：') {
        len += sep.len_utf8();
        let mins: usize = s[len..].chars().take_while(|c| c.is_ascii_digit()).map(char::len_utf8).sum();
        (1..=2).contains(&mins).then_some(len + mins)
    } else {
        None
    }
}

fn chinese_time(t: &str) -> Option<i64> {
    let (period, body) = if let Some(b) = t.strip_prefix("下午").or_else(|| t.strip_prefix("晚上")).or_else(|| t.strip_prefix("傍晚")) {
        (Some(true), b)
    } else if let Some(b) = t.strip_prefix("上午").or_else(|| t.strip_prefix("早上")).or_else(|| t.strip_prefix("凌晨")) {
        (Some(false), b)
    } else if let Some(b) = t.strip_prefix("中午") {
        (Some(true), b)
    } else {
        (None, t)
    };
    let body = body.trim_end_matches('整');
    let sep = body.find([':', '：', '点', '时', '時'])?;
    let (h, rest) = (&body[..sep], &body[sep..]);
    let c = rest.chars().next()?;
    let rest = &rest[c.len_utf8()..];
    let h: i64 = h.trim().parse().ok()?;
    let rest = rest.trim();
    let m: i64 = if rest.is_empty() {
        0
    } else if rest == "半" {
        30
    } else {
        rest.strip_suffix('分').unwrap_or(rest).parse().ok()?
    };
    if !(0..60).contains(&m) {
        return None;
    }
    let h = match period {
        Some(true) if (1..=11).contains(&h) => h + 12,
        Some(true) if h == 12 || (13..=23).contains(&h) => h,
        Some(false) if h == 12 => 0,
        Some(false) if (1..=11).contains(&h) || (13..=23).contains(&h) => h,
        Some(_) => return None,
        None if (0..24).contains(&h) => h,
        None => return None,
    };
    Some(h * 60 + m)
}

fn time(tok: &str) -> Option<i64> {
    let t = tok.to_lowercase();
    if let Some(m) = chinese_time(&t) {
        return Some(m);
    }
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
    let mut day = today;
    let mut minutes = None;
    let mut words: Vec<String> = Vec::new();
    let toks = tokens(text);
    let mut i = 0;
    while i < toks.len() {
        let raw = toks[i].as_str();
        let low = raw.trim_matches([',', ';', '，', '；']).to_lowercase();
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
                "today" | "dzisiaj" | "dziś" | "dzis" | "今天" | "今日" => Some(today),
                "tomorrow" | "jutro" | "明天" | "明日" => Some(today.add(1)),
                "pojutrze" | "后天" | "後天" => Some(today.add(2)),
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
        words.push(raw.to_string());
    }
    let title = words.join(" ").trim_matches([',', ' ', '，']).to_string();
    (!title.is_empty()).then_some(Entry { title, day, minutes })
}

fn drop_joiner(words: &mut Vec<String>) {
    if words.last().is_some_and(|w| ["at", "on", "o", "w", "we", "na", "@"].contains(&w.to_lowercase().as_str())) {
        words.pop();
    }
}

/// `25`, `10m`, `1h 30m`, `90s`, `1:30` → seconds.
pub fn duration(text: &str) -> Option<i64> {
    let t = text.trim().to_lowercase();
    if t == "半小时" || t == "半小時" {
        return Some(1800);
    }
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
            "h" | "hr" | "hour" | "hours" | "godz" | "g" | "小时" | "小時" | "个小时" | "个小時" | "时" | "時" => 3600,
            "m" | "min" | "mins" | "minutes" | "minut" | "分钟" | "分鐘" | "分" => 60,
            "s" | "sec" | "secs" | "sek" | "秒" | "秒钟" | "秒鐘" => 1,
            "d" | "day" | "days" | "天" => DAY_MAX,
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
        assert_eq!(p("明天下午3点看牙医"), Some(("看牙医".into(), t.add(1), Some(900))));
        assert_eq!(p("周五 15:30 开会"), Some(("开会".into(), t.add(1), Some(930))));
        assert_eq!(p("周三下午3点半 复盘"), Some(("复盘".into(), t.add(6), Some(930))));
        assert_eq!(p("后天中午12点 午餐"), Some(("午餐".into(), t.add(2), Some(720))));
        assert_eq!(p("今天 买牛奶"), Some(("买牛奶".into(), t, None)));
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
            ("10分钟", 600),
            ("1小时30分钟", 5400),
            ("1小时", 3600),
            ("1个半小时", 0),
            ("半小时", 1800),
            ("90秒", 90),
            ("1天", 86400),
        ] {
            assert_eq!(duration(s).unwrap_or(0), v, "{s}");
        }
    }
}
