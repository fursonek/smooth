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
    &["週一", "周一", "月曜日", "월요일", "星期一", "monday", "mon", "poniedziałek", "poniedzialek", "pon"],
    &["週二", "周二", "火曜日", "화요일", "星期二", "tuesday", "tue", "wtorek", "wt"],
    &["週三", "周三", "水曜日", "수요일", "星期三", "wednesday", "wed", "środa", "środę", "sroda", "srode", "śr"],
    &["週四", "周四", "木曜日", "목요일", "星期四", "thursday", "thu", "czwartek", "czw"],
    &["週五", "周五", "金曜日", "금요일", "星期五", "friday", "fri", "piątek", "piatek", "pt"],
    &["週六", "周六", "土曜日", "토요일", "星期六", "saturday", "sat", "sobota", "sobotę", "sobote", "sob"],
    &["週日", "周日", "日曜日", "일요일", "星期日", "sunday", "sun", "niedziela", "niedzielę", "niedziele", "nd"],
];

const PERIODS: [(&str, bool); 6] = [("上午", false), ("下午", true), ("午前", false), ("午後", true), ("오전", false), ("오후", true)];

fn hour(s: &str) -> Option<i64> {
    if let Ok(h) = s.parse() {
        return Some(h);
    }
    let digit = |c| "零一二三四五六七八九".chars().position(|d| d == c).map(|n| n as i64);
    let mut chars = s.chars();
    let h = match chars.next()? {
        '兩' | '两' => 2,
        '十' => {
            10 + match chars.next() {
                Some(c) => digit(c)?,
                None => 0,
            }
        }
        c => digit(c)?,
    };
    chars.next().is_none().then_some(h)
}

fn time(t: &str) -> Option<i64> {
    let period = PERIODS.iter().find_map(|(label, pm)| t.strip_prefix(label).map(|body| (body, Some(*pm))));
    let (body, pm) = if let Some(period) = period {
        period
    } else if let Some(b) = t.strip_suffix("pm") {
        (b, Some(true))
    } else if let Some(b) = t.strip_suffix("am") {
        (b, Some(false))
    } else {
        (t, None)
    };
    let (h, m) = if let Some((h, rest)) = body.split_once(['點', '点', '時', '시']) {
        let m = match rest {
            "" => 0,
            "半" | "반" => 30,
            _ => rest.strip_suffix(['分', '분'])?.parse().ok()?,
        };
        (hour(h)?, m)
    } else {
        match body.split_once([':', '：', '.']) {
            Some((h, m)) if m.len() == 2 => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
            Some(_) => return None,
            None if pm.is_some() => (body.parse().ok()?, 0),
            None => return None,
        }
    };
    let h = match pm {
        Some(p) if (1..=12).contains(&h) => h % 12 + if p { 12 } else { 0 },
        Some(_) => return None,
        None => h,
    };
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

fn date(word: &str, today: Date) -> Option<Date> {
    match word {
        "今日" | "오늘" | "今天" | "today" | "dzisiaj" | "dziś" | "dzis" => Some(today),
        "明日" | "내일" | "明天" | "tomorrow" | "jutro" => Some(today.add(1)),
        "明後日" | "모레" | "后天" | "後天" | "pojutrze" => Some(today.add(2)),
        _ => DAYS.iter().position(|n| n.contains(&word)).map(|wd| {
            let ahead = (wd as i64 - today.weekday() as i64).rem_euclid(7);
            today.add(if ahead == 0 { 7 } else { ahead })
        }),
    }
}

// A complete clock separates a date from its title even without spaces.
// Do not split on a date alone: 明日香 is also a name.
fn compact_clock(word: &str, today: Date) -> Option<(Date, i64, &str)> {
    if word.is_ascii() {
        return None;
    }
    let start = word.find(|c: char| c.is_ascii_digit() || "上下午오".contains(c))?;
    let (prefix, rest) = word.split_at(start);
    let day = if prefix.is_empty() { today } else { date(prefix, today)? };
    let body = PERIODS.iter().find_map(|(p, _)| rest.strip_prefix(p)).unwrap_or(rest);
    let title = body.trim_start_matches(|c: char| c.is_ascii_digit() || "零一二三四五六七八九十兩两:：點点時시半반分분".contains(c));
    let clock = &rest[..rest.len() - title.len()];
    if !clock.contains([':', '：', '點', '点', '時', '시']) {
        return None;
    }
    Some((day, time(clock)?, title))
}

pub fn parse(text: &str, today: Date) -> Option<Entry> {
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
            // A period may precede or follow the time: "오후 1:00", "3 pm".
            if let Some((when, clock, title)) = compact_clock(raw, today) {
                if day == today {
                    day = when;
                }
                minutes = Some(clock);
                drop_joiner(&mut words);
                if !title.is_empty() {
                    words.push(title);
                }
                continue;
            }
            let prefix = PERIODS.iter().any(|(p, _)| *p == low);
            if let Some(next) = toks.get(i).filter(|t| prefix || t.eq_ignore_ascii_case("pm") || t.eq_ignore_ascii_case("am")) {
                if let Some(m) = time(&format!("{low}{next}").to_ascii_lowercase()) {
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
            let hit = date(&low, today);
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

/// Commands work independently of the selected display language.
pub fn timer_command(query: &str) -> Option<i64> {
    let query = query.trim();
    for prefix in ["計時器", "计时器", "計時", "计时", "タイマー", "타이머"] {
        if let Some(rest) = query.strip_prefix(prefix) {
            return duration(rest);
        }
    }
    let (command, rest) = query.split_once(char::is_whitespace)?;
    if command.eq_ignore_ascii_case("timer") || command.eq_ignore_ascii_case("minutnik") {
        duration(rest)
    } else {
        None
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
            "h" | "小时" | "時間" | "시간" | "小時" | "hr" | "hour" | "hours" | "godz" | "g" => 3600,
            "m" | "min" | "分" | "分钟" | "분" | "分鐘" | "mins" | "minutes" | "minut" => 60,
            "s" | "sec" | "秒" | "秒钟" | "초" | "秒鐘" | "secs" | "sek" => 1,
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
        assert_eq!(p("明天 午餐 13:00"), Some(("午餐".into(), t.add(1), Some(780))));
        assert_eq!(p("明日 昼食 午後1：00"), Some(("昼食".into(), t.add(1), Some(780))));
        assert_eq!(p("내일 점심 오후 1:00"), Some(("점심".into(), t.add(1), Some(780))));
        assert_eq!(p("周五 午餐 下午1:00"), Some(("午餐".into(), t.add(1), Some(780))));
        assert_eq!(p("週五 開會"), Some(("開會".into(), t.add(1), None)));
        assert_eq!(p("15:00"), None);
        assert_eq!(p("  "), None);
    }
    #[test]
    fn compact_dates_and_clocks() {
        let today = Date::new(2026, 12, 24);
        for (text, title) in [("明天下午三點開會", "開會"), ("明天下午3点开会", "开会"), ("明日午後3時会議", "会議"), ("내일오후3시회의", "회의"), ("明天15:00開會", "開會")]
        {
            assert_eq!(parse(text, today), Some(Entry { title: title.into(), day: today.add(1), minutes: Some(900) }));
        }
        assert_eq!(parse("下午兩點半喝茶", today).unwrap().minutes, Some(870));
        for text in ["明日香", "專案2026", "明天25:00會議", "下午3D電影", "專案3:15版本"] {
            assert_eq!(parse(text, today).unwrap().title, text);
        }
    }
    #[test]
    fn durations() {
        for text in ["1小時30分鐘5秒", "1小时30分钟5秒", "1時間30分5秒", "1시간 30분 5초"] {
            assert_eq!(duration(text), Some(5405), "{text}");
        }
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
