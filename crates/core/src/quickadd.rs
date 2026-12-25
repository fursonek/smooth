//! "Dentist tomorrow 3pm" / "Dentysta jutro 15:30" / "Dentista amanhã 15:30" → a title, a day and maybe a time.
use crate::date::Date;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub day: Date,
    /// Minutes after midnight. `None` means a thing to do, not an appointment.
    pub minutes: Option<i64>,
}

const DAYS: [&[&str]; 7] = [
    &["monday", "mon", "poniedziałek", "poniedzialek", "pon", "segunda", "segunda-feira"],
    &["tuesday", "tue", "wtorek", "wt", "terça", "terca", "terça-feira"],
    &["wednesday", "wed", "środa", "środę", "sroda", "srode", "śr", "quarta", "quarta-feira"],
    &["thursday", "thu", "czwartek", "czw", "quinta", "quinta-feira"],
    &["friday", "fri", "piątek", "piatek", "pt", "sexta", "sexta-feira"],
    &["saturday", "sat", "sobota", "sobotę", "sobote", "sob", "sábado", "sabado"],
    &["sunday", "sun", "niedziela", "niedzielę", "niedziele", "nd", "domingo"],
];

/// Short forms that are also ordinary words ("sun", "sat", "wed", "pt"). They count only where a day is meant, see `means_day`.
const SHORT: &[&str] = &["mon", "pon", "tue", "wt", "wed", "śr", "thu", "czw", "fri", "pt", "sat", "sob", "sun", "nd"];

/// A short form at `at` is a day after a joiner ("on sat", "w pt"), or when it is not the first word and nothing but a time
/// follows it ("Dentist sat 3pm"). Never right after "the".
fn means_day(toks: &[&str], at: usize) -> bool {
    let low = |t: &str| t.trim_matches([',', ';']).to_lowercase();
    let Some(before) = at.checked_sub(1).map(|b| low(toks[b])) else { return false };
    if joiner(&before) {
        return true;
    }
    if before == "the" {
        return false;
    }
    match &toks[at + 1..] {
        [] => true,
        [t] => time(&low(t)).is_some(),
        [n, ap] => {
            let ap = low(ap);
            (ap == "am" || ap == "pm") && time(&format!("{}{ap}", low(n))).is_some()
        }
        _ => false,
    }
}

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
        None if pm.is_none() && body.contains('h') => {
            // "15h", "15h30"
            let (h, m) = body.split_once('h')?;
            let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
            if !matches!(h.len(), 1 | 2) || !digits(h) || !digits(m) || !matches!(m.len(), 0 | 2) {
                return None;
            }
            (h.parse::<i64>().ok()?, if m.is_empty() { 0 } else { m.parse().ok()? })
        }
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

/// `page` is the day that is meant when the text names none.
pub fn parse(text: &str, today: Date, page: Date) -> Option<Entry> {
    let mut day = None;
    let mut minutes = None;
    let mut words: Vec<&str> = Vec::new();
    // "2h" may be how long something takes. It is treated the same, but nobody means that with "15h".
    // "12.50" may be a price. It is a time next to a day or after "at", so until then it stays a word: its place, and the time.
    let mut maybe: Option<(usize, i64)> = None;
    let mut after_day = false;
    let toks: Vec<&str> = text.split_whitespace().collect();
    let mut i = 0;
    while i < toks.len() {
        let raw = toks[i];
        let low = raw.trim_matches([',', ';']).to_lowercase();
        i += 1;
        let beside_day = std::mem::take(&mut after_day);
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
                let hours = low.contains('h');
                // Typed without its accent "às" is an English word, so it counts only right before "15h".
                let bare = hours && words.last().is_some_and(|w| w.to_lowercase() == "as");
                let doubt = if hours { m < 13 * 60 } else { low.contains('.') && !low.ends_with('m') };
                if doubt && !beside_day && !bare && !words.last().is_some_and(|w| ["at", "o", "às", "@"].contains(&w.to_lowercase().as_str())) {
                    maybe = Some((words.len(), m));
                    words.push(raw);
                    continue;
                }
                minutes = Some(m);
                if bare {
                    words.pop();
                }
                drop_joiner(&mut words);
                continue;
            }
        }
        if day.is_none() {
            let hit = match low.as_str() {
                "today" | "dzisiaj" | "dziś" | "dzis" | "hoje" => Some(today),
                "tomorrow" | "jutro" | "amanhã" | "amanha" => Some(today.add(1)),
                "pojutrze" => Some(today.add(2)),
                "depois"
                    if toks.get(i).is_some_and(|t| t.to_lowercase() == "de") && toks.get(i + 1).is_some_and(|t| ["amanhã", "amanha"].contains(&t.trim_matches([',', ';']).to_lowercase().as_str())) =>
                {
                    i += 2;
                    Some(today.add(2))
                }
                _ => DAYS.iter().position(|n| n.contains(&low.as_str())).filter(|_| !SHORT.contains(&low.as_str()) || means_day(&toks, i - 1)).map(|wd| {
                    let ahead = (wd as i64 - today.weekday() as i64).rem_euclid(7);
                    today.add(if ahead == 0 { 7 } else { ahead })
                }),
            };
            if hit.is_some() {
                day = hit;
                after_day = true;
                if let Some((_, m)) = maybe.filter(|m| minutes.is_none() && m.0 + 1 == words.len()) {
                    minutes = Some(m);
                    words.pop();
                }
                drop_joiner(&mut words);
                continue;
            }
        }
        words.push(raw);
    }
    let title = words.join(" ").trim_matches([',', ' ']).to_string();
    (!title.is_empty()).then_some(Entry { title, day: day.unwrap_or(page), minutes })
}

fn joiner(w: &str) -> bool {
    ["at", "on", "o", "w", "we", "na", "às", "@"].contains(&w.to_lowercase().as_str())
}

fn drop_joiner(words: &mut Vec<&str>) {
    if words.last().is_some_and(|w| joiner(w)) {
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
            "h" | "hr" | "hour" | "hours" | "godz" | "g" => 3600,
            "m" | "min" | "mins" | "minutes" | "minut" => 60,
            "s" | "sec" | "secs" | "sek" => 1,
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
    let mut last = ' ';
    for c in t.chars() {
        let before = std::mem::replace(&mut last, c);
        if c.is_ascii_digit() {
            if !unit.is_empty() {
                flush(&mut num, &mut unit)?;
            } else if !num.is_empty() && before.is_whitespace() {
                return None;
            }
            num.push(c);
        } else if matches!(c, '.' | ',') && !num.is_empty() && unit.is_empty() {
            // "1.5h", or "2,5 min" the way it is written in Polish.
            num.push(c);
        } else if c.is_alphabetic() {
            unit.push(c);
        } else if !c.is_whitespace() && !num.is_empty() && unit.is_empty() {
            // "5-10 min" is not 510 of them.
            return None;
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
        let p = |s: &str| parse(s, t, t).map(|e| (e.title, e.day, e.minutes));
        assert_eq!(p("Dentist 3pm"), Some(("Dentist".into(), t, Some(900))));
        assert_eq!(p("Dentist at 3 pm tomorrow"), Some(("Dentist".into(), t.add(1), Some(900))));
        assert_eq!(p("Dentysta jutro o 15:30"), Some(("Dentysta".into(), t.add(1), Some(930))));
        assert_eq!(p("Call Sam on Friday"), Some(("Call Sam".into(), t.add(1), None)));
        assert_eq!(p("Obiad w czwartek 12.00"), Some(("Obiad".into(), t.add(7), Some(720))));
        assert_eq!(p("Dentista amanhã às 15:30"), Some(("Dentista".into(), t.add(1), Some(930))));
        assert_eq!(p("Almoço na quinta-feira 12:00"), Some(("Almoço".into(), t.add(7), Some(720))));
        assert_eq!(p("Buy 2 tickets"), Some(("Buy 2 tickets".into(), t, None)));
        assert_eq!(p("15:00"), None);
        assert_eq!(p("  "), None);
    }
    #[test]
    fn the_day_after_tomorrow_and_hours_in_portuguese() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| parse(s, t, t).map(|e| (e.title, e.day, e.minutes)).unwrap();
        assert_eq!(p("Dentista depois de amanhã às 15h30"), ("Dentista".into(), t.add(2), Some(930)));
        assert_eq!(p("Depois de amanha, 9h dentista"), ("dentista".into(), t.add(2), Some(540)));
        assert_eq!(p("Dentista 15h"), ("Dentista".into(), t, Some(900)));
        assert_eq!(p("Dentista as 9h"), ("Dentista".into(), t, Some(540)));
        assert_eq!(p("Dentista 9h amanhã"), ("Dentista".into(), t.add(1), Some(540)));
        // How long, or no time at all.
        assert_eq!(p("Estudar 2h"), ("Estudar 2h".into(), t, None));
        assert_eq!(p("Filme 1h30"), ("Filme 1h30".into(), t, None));
        assert_eq!(p("Ligar depois de comer"), ("Ligar depois de comer".into(), t, None));
        for s in ["Sala 25h 15h7", "Sala 9223372036854775807h", "Sala 15h99", "Oh h h30"] {
            assert_eq!(p(s), (s.into(), t, None));
        }
    }
    #[test]
    fn a_price_is_not_a_time() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| parse(s, t, t).map(|e| (e.title, e.day, e.minutes)).unwrap();
        assert_eq!(p("Pay 12.50"), ("Pay 12.50".into(), t, None));
        assert_eq!(p("Pay 12.50 on Friday"), ("Pay 12.50".into(), t.add(1), None));
        assert_eq!(p("Pay 12.50 at 15:00"), ("Pay 12.50".into(), t, Some(900)));
        assert_eq!(p("Spend it on 12.50"), ("Spend it on 12.50".into(), t, None));
        assert_eq!(p("Obiad o 12.30"), ("Obiad".into(), t, Some(750)));
        assert_eq!(p("Lunch at 12.30"), ("Lunch".into(), t, Some(750)));
        assert_eq!(p("Lunch tomorrow at 12.30"), ("Lunch".into(), t.add(1), Some(750)));
        assert_eq!(p("Lunch tomorrow 12.30"), ("Lunch".into(), t.add(1), Some(750)));
        assert_eq!(p("Lunch 12.30 tomorrow"), ("Lunch".into(), t.add(1), Some(750)));
        assert_eq!(p("Lunch 3.30pm"), ("Lunch".into(), t, Some(930)));
        assert_eq!(p("Lunch 3.30 pm"), ("Lunch".into(), t, Some(930)));
    }
    #[test]
    fn short_day_names_only_where_a_day_is_meant() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| parse(s, t, t).map(|e| (e.title, e.day, e.minutes));
        // After a joiner.
        assert_eq!(p("Call Sam on fri"), Some(("Call Sam".into(), t.add(1), None)));
        assert_eq!(p("Kino w pt"), Some(("Kino".into(), t.add(1), None)));
        // Not the first word, and nothing but a time after it.
        assert_eq!(p("Dentist sat 3pm"), Some(("Dentist".into(), t.add(2), Some(900))));
        assert_eq!(p("Dentist sat 3 pm"), Some(("Dentist".into(), t.add(2), Some(900))));
        assert_eq!(p("Dentysta sob 15:30"), Some(("Dentysta".into(), t.add(2), Some(930))));
        assert_eq!(p("Dentist sat"), Some(("Dentist".into(), t.add(2), None)));
        // Ordinary words.
        assert_eq!(p("Watch the sun rise"), Some(("Watch the sun rise".into(), t, None)));
        assert_eq!(p("Watch the sun"), Some(("Watch the sun".into(), t, None)));
        assert_eq!(p("Get wed in Vegas"), Some(("Get wed in Vegas".into(), t, None)));
        assert_eq!(p("Sat exam"), Some(("Sat exam".into(), t, None)));
        // Full names keep working anywhere.
        assert_eq!(p("Saturday brunch"), Some(("brunch".into(), t.add(2), None)));
        assert_eq!(p("Brunch the saturday"), Some(("Brunch the".into(), t.add(2), None)));
    }
    #[test]
    fn a_page_of_another_day() {
        let (t, page) = (Date::new(2026, 12, 24), Date::new(2026, 12, 30));
        let p = |s: &str| parse(s, t, page).map(|e| (e.title, e.day));
        assert_eq!(p("Lunch 13:00"), Some(("Lunch".into(), page)), "no day is named");
        assert_eq!(p("Lunch today 13:00"), Some(("Lunch".into(), t)));
        assert_eq!(p("Obiad dzisiaj"), Some(("Obiad".into(), t)));
        assert_eq!(p("Lunch tomorrow"), Some(("Lunch".into(), t.add(1))));
        // Only the first day counts, also when it is today.
        assert_eq!(p("Today read the Monday report"), Some(("read the Monday report".into(), t)));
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
            ("5-10 min", 0),
            ("5/10m", 0),
            ("1 30m", 0),
            ("1h, 30m", 5400),
            ("5 m", 300),
            ("5m!", 300),
        ] {
            assert_eq!(duration(s).unwrap_or(0), v, "{s}");
        }
    }
}
