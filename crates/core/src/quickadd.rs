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
    &["monday", "mon", "poniedziałek", "poniedzialek", "pon", "понедельник", "пн"],
    &["tuesday", "tue", "wtorek", "wt", "вторник", "вт"],
    &["wednesday", "wed", "środa", "środę", "sroda", "srode", "śr", "среда", "среду", "ср"],
    &["thursday", "thu", "czwartek", "czw", "четверг", "чт"],
    &["friday", "fri", "piątek", "piatek", "pt", "пятница", "пятницу", "пт"],
    &["saturday", "sat", "sobota", "sobotę", "sobote", "sob", "суббота", "субботу", "сб"],
    &["sunday", "sun", "niedziela", "niedzielę", "niedziele", "nd", "воскресенье", "вс"],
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
            // "3 pm"
            if let Some(next) = toks.get(i).map(|t| t.to_lowercase()).filter(|t| t == "pm" || t == "am") {
                if let Some(m) = time(&format!("{low}{next}")) {
                    minutes = Some(m);
                    i += 1;
                    drop_joiner(&mut words);
                    continue;
                }
            }
            // "в 3 часа дня", "в 15"
            if let Some((m, used)) = russian_hour(&words, &low, &toks[i..]) {
                minutes = Some(m);
                i += used;
                drop_joiner(&mut words);
                continue;
            }
            if let Some(m) = time(&low) {
                minutes = Some(m);
                drop_joiner(&mut words);
                continue;
            }
        }
        if day == today {
            let hit = match low.as_str() {
                "today" | "dzisiaj" | "dziś" | "dzis" | "сегодня" => Some(today),
                "tomorrow" | "jutro" | "завтра" => Some(today.add(1)),
                "pojutrze" | "послезавтра" => Some(today.add(2)),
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

/// An hour without minutes after "в" or "к": only at the end or before a word about time, so that
/// "зайти в 5 магазинов" stays what it is. Also says how many of the next words belong to it.
fn russian_hour(words: &[&str], tok: &str, next: &[&str]) -> Option<(i64, usize)> {
    let before = words.last()?.to_lowercase();
    if before != "в" && before != "к" {
        return None;
    }
    let h: i64 = tok.parse().ok().filter(|h| (0..24).contains(h))?;
    let word = |i: usize| next.get(i).map(|w| w.trim_matches([',', ';', '.']).to_lowercase()).unwrap_or_default();
    let hours = usize::from(["час", "часа", "часов", "ч"].contains(&word(0).as_str()));
    let (h, part) = match word(hours).as_str() {
        "утра" | "ночи" if h <= 12 => (h % 12, 1),
        "дня" | "вечера" if h <= 12 => (h % 12 + 12, 1),
        _ => (h, 0),
    };
    let used = hours + part;
    (used > 0 || next.is_empty()).then_some((h * 60, used))
}

fn drop_joiner(words: &mut Vec<&str>) {
    if words.last().is_some_and(|w| ["at", "on", "o", "w", "we", "na", "@", "в", "во", "на", "к"].contains(&w.to_lowercase().as_str())) {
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
            "h" | "hr" | "hour" | "hours" | "godz" | "g" | "ч" | "час" | "часа" | "часов" => 3600,
            "m" | "min" | "mins" | "minutes" | "minut" | "м" | "мин" | "минута" | "минуту" | "минуты" | "минут" => 60,
            "s" | "sec" | "secs" | "sek" | "с" | "сек" | "секунда" | "секунду" | "секунды" | "секунд" => 1,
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
    #[test]
    fn russian() {
        let today = Date::new(2026, 12, 24); // Thursday
        let p = |t: &str| parse(t, today).map(|e| (e.title, e.day.days() - today.days(), e.minutes)).unwrap();
        assert_eq!(p("Стоматолог завтра в 15:30"), ("Стоматолог".into(), 1, Some(930)));
        assert_eq!(p("Созвон в пятницу в 3 часа дня"), ("Созвон".into(), 1, Some(900)));
        assert_eq!(p("Послезавтра к 9 утра в банк"), ("в банк".into(), 2, Some(540)));
        assert_eq!(p("Ужин в 19"), ("Ужин".into(), 0, Some(1140)));
        assert_eq!(p("Зайти в 5 магазинов"), ("Зайти в 5 магазинов".into(), 0, None));
        assert_eq!([duration("10 минут"), duration("1ч 30м"), duration("2 часа"), duration("90 сек")], [Some(600), Some(5400), Some(7200), Some(90)]);
    }
}
