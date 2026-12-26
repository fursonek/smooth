//! "Dentist tomorrow 3pm" / "Dentysta jutro 15:30" → a title, a day and maybe a time. The words come from the files of the
//! languages, see `Words`.
use crate::date::Date;
use crate::i18n::{locales, without_accents, words, Locale, Words};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub day: Date,
    /// Minutes after midnight. `None` means a thing to do, not an appointment.
    pub minutes: Option<i64>,
}

type Say<'a> = &'a [&'static Words];
type Of = fn(&Words) -> &Vec<&'static str>;

fn has(say: Say, of: Of, word: &str) -> bool {
    say.iter().any(|w| of(w).contains(&word))
}
/// How many of the words from `at` on are one of these phrases, the longest one counts.
fn phrase(say: Say, of: Of, low: &[String], at: usize) -> Option<usize> {
    let fits = |p: &str| {
        let n = p.split(' ').count();
        (at + n <= low.len() && p.split(' ').zip(&low[at..]).all(|(p, l)| means(say, l, p))).then_some(n)
    };
    say.iter().flat_map(|w| of(w)).filter_map(|p| fits(p)).max()
}
/// The word itself, or with something short that the language puts behind it.
fn means(say: Say, written: &str, word: &str) -> bool {
    written.strip_prefix(word).is_some_and(|end| end.is_empty() || has(say, |w| &w.particles, end))
}
/// How many of the last words are one of these phrases.
fn ends_with(say: Say, of: Of, low: &[String]) -> usize {
    let fits = |p: &str| {
        let n = p.split(' ').count();
        (n <= low.len() && p.split(' ').eq(low[low.len() - n..].iter().map(String::as_str))).then_some(n)
    };
    say.iter().flat_map(|w| of(w)).filter_map(|p| fits(p)).max().unwrap_or(0)
}

/// `15:30`, `3pm`, `15h30`, `下午3点半`.
struct Time {
    h: i64,
    m: Option<i64>,
    pm: Option<bool>,
    /// Said to be a time by more than its digits.
    sure: bool,
    /// Written like a price.
    dotted: bool,
    /// What follows the hour is a word for it, so minutes may still come.
    open: bool,
}
impl Time {
    fn read(say: Say, tok: &str) -> Option<Time> {
        // Some languages put an ending behind it: 15:30'da.
        let tok = tok.split_once(['\'', '’']).filter(|t| !t.1.is_empty() && t.1.chars().all(char::is_alphabetic)).map_or(tok, |t| t.0);
        let tok = say.iter().flat_map(|w| &w.particles).filter_map(|p| tok.strip_suffix(p)).min_by_key(|t| t.len()).unwrap_or(tok);
        let cut = |of: Of| say.iter().flat_map(|w| of(w)).find_map(|p| tok.strip_suffix(p).or_else(|| tok.strip_prefix(p)));
        let (body, pm) = match (cut(|w| &w.pm), cut(|w| &w.am)) {
            (Some(t), _) => (t.trim(), Some(true)),
            (_, Some(t)) => (t.trim(), Some(false)),
            _ => (tok, None),
        };
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        let (h, rest) = body.split_at(digits);
        let mut t = Time { h: h.parse().ok().filter(|_| digits <= 2)?, m: None, pm, sure: pm.is_some(), dotted: false, open: false };
        if rest.is_empty() {
            return Some(t);
        }
        t.sure = true;
        if let Some(m) = rest.strip_prefix([':', '.']) {
            t.m = Some(m.parse().ok().filter(|_| m.len() == 2)?);
            t.dotted = rest.starts_with('.') && pm.is_none();
            return Some(t);
        }
        let m = say.iter().flat_map(|w| &w.clock).filter_map(|c| rest.strip_prefix(c)).min_by_key(|m| m.len())?;
        t.open = m.is_empty();
        t.m = if m.is_empty() { None } else { Some(minutes(say, m)?) };
        Some(t)
    }
    fn minutes(&self) -> Option<i64> {
        let h = match self.pm {
            Some(p) if self.h <= 12 => self.h % 12 + if p { 12 } else { 0 },
            Some(false) => return None,
            _ => self.h,
        };
        let m = self.m.unwrap_or(0);
        (h < 24 && m < 60).then_some(h * 60 + m)
    }
}
/// The part after the hour: `30`, `30分`, or half of it.
fn minutes(say: Say, m: &str) -> Option<i64> {
    if ["半", "반"].contains(&m) {
        return Some(30);
    }
    let n = m.bytes().take_while(u8::is_ascii_digit).count();
    ((1..=2).contains(&n) && (n == 2 && m.len() == 2 || has(say, |w| &w.minutes, &m[n..]))).then(|| m[..n].parse().ok())?
}

/// A time that begins at this word: minutes after midnight, how many words it takes, and whether it could be a price.
fn time_at(say: Say, low: &[String], at: usize) -> Option<(i64, usize, bool)> {
    // The part of the day and how many words it takes: "pm", "de la tarde".
    let half = |i: usize| {
        let pm = phrase(say, |w| &w.pm, low, i).map(|n| (true, n));
        pm.or_else(|| Some((false, phrase(say, |w| &w.am, low, i)?)))
    };
    let mut i = at;
    let before = half(at);
    i += before.map_or(0, |h| h.1);
    let mut t = Time::read(say, low.get(i)?)?;
    i += 1;
    if low.get(i).is_some_and(|w| say.iter().flat_map(|s| &s.clock).any(|c| means(say, w, c))) {
        // "15 Uhr", or "15.30 Uhr"
        (t.sure, t.open, t.dotted) = (true, t.m.is_none(), false);
        i += 1;
    }
    if t.open {
        if let Some(m) = low.get(i).and_then(|m| minutes(say, m)) {
            t.m = Some(m);
            i += 1;
        }
    }
    let after = half(i).filter(|_| before.is_none() && t.pm.is_none());
    i += after.map_or(0, |h| h.1);
    t.pm = t.pm.or(before.or(after).map(|h| h.0));
    t.dotted &= t.pm.is_none();
    (t.sure || t.pm.is_some()).then_some(())?;
    Some((t.minutes()?, i - at, t.dotted))
}

/// A short form is a day after a joiner ("on sat", "w pt"), or when it is not the first word and nothing but a time follows
/// it ("Dentist sat 3pm"). Never right after "the".
fn means_day(say: Say, low: &[String], at: usize, n: usize) -> bool {
    if ends_with(say, |w| &w.joiners, &low[..at]) > 0 {
        return true;
    }
    let rest = at + n;
    at > 0 && low[at - 1] != "the" && (rest == low.len() || time_at(say, low, rest).is_some_and(|t| rest + t.1 == low.len()))
}
/// A month that is named from `at` on, how many words that takes, and whether nothing else is written like this behind the
/// number of a day. `behind`: one stands in front of it. If not, accents must be right: "Marco 5" is not `março`.
fn month_at(say: Say, low: &[String], at: usize, behind: bool) -> Option<(u8, usize, bool)> {
    // "mar" is March in English, but Tuesday in Spanish.
    if say.iter().flat_map(|w| &w.days).any(|d| d.contains(&low[at].as_str())) {
        return None;
    }
    // There may be a point behind a short form. Turkish puts an ending behind a name: 5 Ocak'ta. English does not.
    let bare = |w: &str| {
        let ending = |end: &str| !["s", "ll", "d", "re", "ve"].contains(&end) && end.chars().all(char::is_alphabetic);
        let w = w.split_once(['\'', '’']).filter(|(_, end)| ending(end)).map_or(w, |w| w.0);
        // The point of a large Turkish `İ` is a sign of its own when it is small.
        w.strip_suffix('.').unwrap_or(w).replace('\u{307}', "")
    };
    let next: Vec<String> = low[at..].iter().take(2).map(|w| bare(w)).collect();
    let next_plain: Vec<String> = next.iter().map(|w| without_accents(w)).collect();
    let fits = |name: &str, next: &[String]| {
        let n = name.split(' ').count();
        (n <= next.len() && name.split(' ').zip(next).all(|(part, w)| means(say, w, part))).then_some(n)
    };
    let months = say.iter().flat_map(|w| w.months.iter().zip(1..).flat_map(move |(names, m)| names.iter().map(move |n| (*w, n, m))));
    let found = months.filter_map(|(w, name, m)| {
        let n = fits(&name.name, &next).or_else(|| fits(&name.without_accents, &next_plain).filter(|_| behind))?;
        // "5 stycznia" is a date, but "5 tháng 2" can be five months, and "10 December songs" are none in English.
        let only = !name.short && !name.name.contains(|c: char| c.is_ascii_digit()) && (name.inflected || !w.month_first);
        Some((m, n, only))
    });
    found.max_by_key(|m| (m.1, m.2))
}
/// `5`, `5.`, `5th`, `5日`: the day of a month, and whether more than its digits says so.
fn day_number(say: Say, word: &str) -> Option<(u8, bool)> {
    let digits = word.bytes().take_while(u8::is_ascii_digit).count();
    let (n, end) = word.split_at(digits);
    let n = n.parse().ok().filter(|n| digits <= 2 && (1..=31).contains(n))?;
    let sure = say.iter().flat_map(|w| &w.ordinals).any(|o| means(say, end, o));
    (sure || end.is_empty() || end == ".").then_some((n, sure))
}
fn valid(y: i32, m: u8, d: u8) -> Option<Date> {
    Some(Date::new(y, m, d)).filter(|x| d <= x.month_len())
}
/// `2027-01-05`, `1月5日`, `2027年1月5日`: a year if there is one, the month and the day.
fn date_in_one(say: Say, word: &str) -> Option<(Option<i32>, u8, u8)> {
    if word.len() == 10 {
        if let Some(d) = Date::parse(word) {
            return Some((Some(d.y), d.m, d.d));
        }
    }
    let (year, rest) = match word.split_once(['年', '년']) {
        Some((y, rest)) => (Some(y.parse().ok().filter(|_| y.len() == 4)?), rest),
        None => (None, word),
    };
    let months = say.iter().flat_map(|w| w.months.iter().zip(1..)).flat_map(|(names, m)| names.iter().map(move |n| (&n.name, m)));
    months.filter(|(name, _)| name.starts_with(|c: char| c.is_ascii_digit())).find_map(|(name, m)| {
        let (d, sure) = day_number(say, rest.strip_prefix(name.as_str())?)?;
        // Without a year it can be one that has a February 29.
        (sure && valid(year.unwrap_or(2028), m, d).is_some()).then_some((year, m, d))
    })
}
/// A date that begins at this word, and how many words it takes: "Jan 5", "the 5th of January 2027", "5. Januar". No day when
/// that one is over: then it is only mentioned, and nobody would find there what is added now. `sure`: what stands in front of
/// it already says that it is one.
fn date_at(say: Say, low: &[String], at: usize, today: Date, sure: bool) -> Option<(Option<Date>, usize)> {
    // Without a year it is the next one, which for February 29 can be some years ahead.
    let when = |y: Option<i32>, m: u8, d: u8| match y {
        Some(y) => valid(y, m, d).map(|x| Some(x).filter(|x| *x >= today)),
        None => (today.y..=today.y + 8).filter_map(|y| valid(y, m, d)).find(|x| *x >= today).map(Some),
    };
    if low.get(at)? == "the" {
        day_number(say, low.get(at + 1)?)?;
        // "The 5 May report" is about something else, as is "the May 5 report" below.
        return date_at(say, low, at + 1, today, sure).filter(|(_, n)| at + 1 + n == low.len() || day_number(say, &low[at + 1]).is_some_and(|d| d.1)).map(|(d, n)| (d, n + 1));
    }
    // Other numbers of four digits are not years: "Jan 5 1500 m".
    let year = |i: usize| {
        let w = low.get(i)?;
        let ends = say.iter().flat_map(|s| &s.year).copied().chain(["年", "년", "."]);
        let w = ends.filter_map(|end| w.strip_suffix(end)).min_by_key(|w| w.len()).unwrap_or(w);
        w.parse::<i32>().ok().filter(|y| w.len() == 4 && (1900..2200).contains(y))
    };
    let of = |i: usize| i + low.get(i).is_some_and(|w| has(say, |s| &s.of, w)) as usize;
    // "2028. január 5."
    let first = year(at);
    let from = at + first.is_some() as usize;
    // A number alone behind the month, and only a joiner of a language that writes it like this makes it a date.
    let mut month_first = false;
    let (y, m, d, mut end, mut sure) = if let Some((y, m, d)) = low.get(from).and_then(|w| date_in_one(say, w)) {
        (first.or(y), m, d, from + 1, true)
    } else if let Some((d, th)) = day_number(say, low.get(from)?) {
        let i = of(from + 1);
        let (m, n, only) = (i < low.len()).then(|| month_at(say, low, i, true))??;
        (first, m, d, i + n, sure || th || i > from + 1 || only)
    } else {
        let (m, n, _) = month_at(say, low, from, false).filter(|_| at == 0 || low[at - 1] != "the")?;
        let word = low.get(from + n)?;
        let (d, th) = day_number(say, word)?;
        let end = from + n + 1;
        // "May 5 pm" is an hour, but "1월 5일 오후 3시" is a day with one behind it.
        let hour = [phrase(say, |w| &w.am, low, end), phrase(say, |w| &w.pm, low, end)].iter().any(Option::is_some);
        if !th && hour && time_at(say, low, end).is_none() {
            return None;
        }
        month_first = true;
        (first, m, d, end, sure || th || word.ends_with('.'))
    };
    let last = year(of(end)).filter(|_| y.is_none());
    if last.is_some() {
        end = of(end) + 1;
        end += low.get(end).is_some_and(|w| has(say, |s| &s.year, w)) as usize;
    }
    let y = y.or(last);
    let day = when(y, m, d)?;
    // "5 Ocak Salı": the name of that same day says nothing new.
    if let Some(n) = day.and_then(|day| weekday_at(say, low, end, day)) {
        (end, sure) = (end + n, true);
    }
    // A month and a number in the middle of a text are not enough: "In May 5 days off".
    let time_before = || (1..=at.min(3)).any(|n| time_at(say, low, at - n).is_some_and(|t| t.1 == n));
    let time_behind = || time_at(say, low, end + phrase(say, |w| &w.at, low, end).unwrap_or(0)).is_some();
    let joined = || {
        let joins = |w: &&'static Words| ends_with(&[*w], |w| &w.joiners, &low[..at]) > 0 && (w.month_first || !month_first);
        ends_with(say, |w| &w.date_joiners, &low[..at]) > 0 || say.iter().any(joins)
    };
    let meant = sure || y.is_some() || at == 0 || end == low.len() || time_behind() || joined() || time_before();
    meant.then_some((day, end - at))
}
/// How many words from `at` on are the name of the weekday that `day` is.
fn weekday_at(say: Say, low: &[String], at: usize, day: Date) -> Option<usize> {
    let names = say.iter().filter_map(|w| w.days.get(day.weekday())).flatten();
    let fits = |p: &str| {
        let n = p.split(' ').count();
        (at + n <= low.len() && p.split(' ').zip(&low[at..]).all(|(p, w)| means(say, w, p))).then_some(n)
    };
    names.filter_map(|p| fits(p)).max()
}
/// A day that begins at this word, how many words it takes, and whether it is a date. No day: see `date_at`.
fn day_at(say: Say, low: &[String], at: usize, today: Date) -> Option<(Option<Date>, usize, bool)> {
    let near: [(Of, i64); 3] = [(|w| &w.today, 0), (|w| &w.tomorrow, 1), (|w| &w.after_tomorrow, 2)];
    let near = near.into_iter().filter_map(|(of, days)| Some((Some(today.add(days)), phrase(say, of, low, at)?, false)));
    let days: [Of; 7] = [|w| &w.days[0], |w| &w.days[1], |w| &w.days[2], |w| &w.days[3], |w| &w.days[4], |w| &w.days[5], |w| &w.days[6]];
    let named = days.into_iter().enumerate().filter_map(|(wd, of)| {
        let n = phrase(say, of, low, at)?;
        let short = has(say, |w| &w.short, &low[at]);
        // "Tuesday, January 5" is one day. A short form can also be a name: "Dinner with Sam Jan 5".
        let next = at + n + phrase(say, |w| &w.date_joiners, low, at + n).unwrap_or(0);
        if let Some((d, more)) = date_at(say, low, next, today, true) {
            if !short || d.is_some_and(|d| d.weekday() == wd) || ends_with(say, |w| &w.joiners, &low[..at]) > 0 {
                return Some((d, next + more - at, true));
            }
        }
        if short && !means_day(say, low, at, n) {
            return None;
        }
        let ahead = (wd as i64 - today.weekday() as i64).rem_euclid(7);
        Some((Some(today.add(if ahead == 0 { 7 } else { ahead })), n, false))
    });
    let date = date_at(say, low, at, today, false).map(|(d, n)| (d, n, true));
    near.chain(named).chain(date).max_by_key(|d| d.1)
}

/// Puts spaces behind a day and a time that some languages write together with the rest: `明日の15時に歯医者`, `明天下午3点看牙医`.
/// Only at the beginning, or it would find some inside of words.
fn apart(w: &'static Words, part: &str) -> String {
    let mut out = String::new();
    let mut rest = part;
    let half = |t: &str| w.am.iter().chain(&w.pm).filter(|h| t.starts_with(**h)).map(|h| h.len()).max();
    loop {
        let days = [&w.today, &w.tomorrow, &w.after_tomorrow].into_iter().chain(&w.days).flatten();
        let day = days.filter(|d| rest.starts_with(**d)).map(|d| d.len()).max();
        // The longest one: `1月5日`, `2027年12月24日`.
        let date = || {
            let ends = rest.char_indices().map(|(i, c)| i + c.len_utf8()).take(11);
            let ends = ends.filter(|end| !w.particles.iter().any(|p| rest[..*end].ends_with(p)));
            ends.filter(|end| date_in_one(&[w], &rest[..*end]).is_some()).last()
        };
        let time = || {
            let from = half(rest).unwrap_or(0);
            let ends = rest.char_indices().map(|(i, c)| i + c.len_utf8()).filter(|end| *end > from).take(9);
            let ends = ends.filter(|end| !w.particles.iter().any(|p| rest[..*end].ends_with(p)));
            ends.filter(|end| Time::read(&[w], &rest[..*end]).is_some_and(|t| t.sure && t.h < 24)).last()
        };
        let Some(end) = day.or_else(date).or_else(time) else { break };
        let goes_on = |t: &str| t.starts_with(|c: char| c.is_ascii_digit()) || half(t).is_some();
        let mut tail = &rest[end..];
        // `明日の15時` is one time, but `明日の会議の資料` is about the meeting.
        if let Some(t) = w.particles.iter().filter_map(|p| tail.strip_prefix(p).filter(|t| *p != "の" || goes_on(t))).min_by_key(|t| t.len()) {
            tail = t;
        }
        // Where there are such particles, a day without one is the beginning of something else: `今日中に`, or a name.
        if !w.particles.is_empty() && tail.len() + end == rest.len() && !tail.is_empty() && !goes_on(tail) {
            break;
        }
        out += &rest[..end];
        out.push(' ');
        rest = tail;
    }
    out + rest
}

/// `page` is the day that is meant when the text names none.
pub fn parse(text: &str, today: Date, page: Date) -> Option<Entry> {
    read(&words(), text, today, page)
}
fn read(say: Say, text: &str, today: Date, page: Date) -> Option<Entry> {
    let mut text = text.to_string();
    if let Some(w) = say.iter().find(|w| w.no_spaces) {
        text = narrow(&text).split_whitespace().map(|p| apart(w, p) + " ").collect();
    }
    let toks: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = toks.iter().map(|t| t.trim_matches([',', ';']).to_lowercase()).collect();
    let mut day = None;
    let mut minutes = None;
    // The places of the words that make the title.
    let mut words: Vec<usize> = Vec::new();
    let drop_joiner = |words: &mut Vec<usize>, date: bool| {
        let last: Vec<String> = words.iter().map(|i| low[*i].clone()).collect();
        let more = if date { ends_with(say, |w| &w.date_joiners, &last) } else { 0 };
        words.truncate(words.len() - ends_with(say, |w| &w.joiners, &last).max(more));
    };
    // "12.50" may be a price. It is a time next to a day or after "at", so until then it stays a word: its place, and the time.
    let mut maybe: Option<(usize, i64)> = None;
    let mut after_day = false;
    let mut i = 0;
    while i < toks.len() {
        let beside_day = std::mem::take(&mut after_day);
        if minutes.is_none() {
            if let Some((m, n, dotted)) = time_at(say, &low, i) {
                if dotted && !beside_day && ends_with(say, |w| &w.at, &low[..i]) == 0 {
                    maybe = Some((words.len(), m));
                    words.push(i);
                    i += 1;
                    continue;
                }
                minutes = Some(m);
                drop_joiner(&mut words, false);
                i += n;
                continue;
            }
        }
        if day.is_none() {
            if let Some((d, n, date)) = day_at(say, &low, i, today) {
                if d.is_none() {
                    words.extend(i..i + n);
                    i += n;
                    continue;
                }
                day = d;
                after_day = true;
                if let Some((_, m)) = maybe.filter(|m| minutes.is_none() && m.0 + 1 == words.len()) {
                    minutes = Some(m);
                    words.pop();
                }
                drop_joiner(&mut words, date);
                i += n;
                continue;
            }
        }
        words.push(i);
        i += 1;
    }
    let title = words.iter().map(|i| toks[*i]).collect::<Vec<_>>().join(" ").trim_matches([',', ' ']).to_string();
    (!title.is_empty()).then_some(Entry { title, day: day.unwrap_or(page), minutes })
}

/// The wide letters and signs of a Chinese or Japanese keyboard as ordinary ones.
fn narrow(text: &str) -> String {
    let one = |c: char| match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '\u{3000}' => ' ',
        c => c,
    };
    text.chars().map(one).collect()
}
/// `timer 25`, `minutnik 1h 30m`, `10分タイマー` → seconds. The word may be of any language, nothing else is written like this.
pub fn timer(text: &str) -> Option<i64> {
    let text = narrow(text.trim()).to_lowercase();
    locales().iter().map(Locale::words).find_map(|w| {
        let long = w.timer.iter().find_map(|t| {
            let behind = text.strip_prefix(t).filter(|r| w.no_spaces || r.starts_with(char::is_whitespace));
            behind.or_else(|| text.strip_suffix(t).filter(|_| w.no_spaces))
        })?;
        length(&[words(), vec![w]].concat(), long)
    })
}
/// `25`, `10m`, `1h 30m`, `90s`, `1:30` → seconds.
pub fn duration(text: &str) -> Option<i64> {
    length(&words(), &narrow(text))
}
fn length(say: Say, text: &str) -> Option<i64> {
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
            u if has(say, |w| &w.hours, u) => 3600,
            u if has(say, |w| &w.minutes, u) => 60,
            u if has(say, |w| &w.seconds, u) => 1,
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
    fn say(codes: &[&str]) -> Vec<&'static Words> {
        codes.iter().map(|c| crate::i18n::find(c).unwrap().words()).collect()
    }
    fn some() -> Vec<&'static Words> {
        say(&["en", "pl", "ru"])
    }
    #[test]
    fn understands() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| read(&some(), s, t, t).map(|e| (e.title, e.day, e.minutes));
        assert_eq!(p("Dentist 3pm"), Some(("Dentist".into(), t, Some(900))));
        assert_eq!(p("Dentist at 3 pm tomorrow"), Some(("Dentist".into(), t.add(1), Some(900))));
        assert_eq!(p("Dentist at 3 pm, room 5"), Some(("Dentist room 5".into(), t, Some(900))), "as with \"3pm,\"");
        assert_eq!(p("Dentysta jutro o 15:30"), Some(("Dentysta".into(), t.add(1), Some(930))));
        assert_eq!(p("Call Sam on Friday"), Some(("Call Sam".into(), t.add(1), None)));
        assert_eq!(p("Obiad w czwartek 12.00"), Some(("Obiad".into(), t.add(7), Some(720))));
        assert_eq!(p("Стоматолог завтра в 15:30"), Some(("Стоматолог".into(), t.add(1), Some(930))));
        assert_eq!(p("Обед сегодня в 13:00"), Some(("Обед".into(), t, Some(780))));
        assert_eq!(p("Звонок послезавтра"), Some(("Звонок".into(), t.add(2), None)));
        assert_eq!(p("Обед в четверг 12:00"), Some(("Обед".into(), t.add(7), Some(720))));
        for (name, ahead) in [("понедельник", 4), ("вторник", 5), ("среду", 6), ("пятницу", 1), ("субботу", 2), ("воскресенье", 3)] {
            assert_eq!(p(&format!("Звонок в {name}")), Some(("Звонок".into(), t.add(ahead), None)));
        }
        assert_eq!(p("Buy 2 tickets"), Some(("Buy 2 tickets".into(), t, None)));
        assert_eq!(p("15:00"), None);
        assert_eq!(p("  "), None);
    }
    #[test]
    fn a_price_is_not_a_time() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| read(&some(), s, t, t).map(|e| (e.title, e.day, e.minutes)).unwrap();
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
        let p = |s: &str| read(&some(), s, t, t).map(|e| (e.title, e.day, e.minutes));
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
    fn other_languages() {
        let t = Date::new(2026, 12, 24); // Thursday
        let all = [
            ("de", "Zahnarzt morgen um 15 Uhr", "Zahnarzt", 1, Some(900)),
            ("de", "Zahnarzt übermorgen 15 Uhr 30", "Zahnarzt", 2, Some(930)),
            ("de", "Essen am Samstag 12.30 Uhr", "Essen", 2, Some(750)),
            ("de", "Kino Sa 20 Uhr", "Kino", 2, Some(1200)),
            ("de", "Was tun", "Was tun", 0, None),
            ("fr", "Dentiste demain à 15h30", "Dentiste", 1, Some(930)),
            ("fr", "déjeuner 13h", "déjeuner", 0, Some(780)),
            ("fr", "Appeler Luc après-demain", "Appeler Luc", 2, None),
            ("fr", "Dîner samedi 20 h", "Dîner", 2, Some(1200)),
            ("es", "Dentista mañana a las 15:30", "Dentista", 1, Some(930)),
            ("es", "Dentista pasado mañana a las 9", "Dentista a las 9", 2, None),
            ("es", "Comer el sábado 14:00", "Comer", 2, Some(840)),
            ("es", "Cena a las 9 de la noche", "Cena", 0, Some(1260)),
            ("it", "Dentista domani alle ore 15:30", "Dentista", 1, Some(930)),
            ("it", "Cena sabato alle 20:00", "Cena", 2, Some(1200)),
            ("pt", "Dentista amanhã às 15h30", "Dentista", 1, Some(930)),
            ("pt", "Ligar depois de amanhã às 9h", "Ligar", 2, Some(540)),
            ("pt", "Jantar no sábado 20:00", "Jantar", 2, Some(1200)),
            ("pt", "A segunda parte", "A segunda parte", 0, None),
            ("pt", "Depois de amanhã, 9h dentista", "dentista", 2, Some(540)),
            ("pt", "Ligar depois de comer", "Ligar depois de comer", 0, None),
            ("pt", "Dentista 9h amanhã", "Dentista", 1, Some(540)),
            ("cs", "Zubař zítra v 15:30", "Zubař", 1, Some(930)),
            ("cs", "Oběd v sobotu 12:00", "Oběd", 2, Some(720)),
            ("hu", "Fogorvos holnap 15 óra", "Fogorvos", 1, Some(900)),
            ("hu", "Ebéd szombaton 12:30", "Ebéd", 2, Some(750)),
            ("hu", "Holnapután hívd Annát", "hívd Annát", 2, None),
            ("tr", "Dişçi yarın 15:30'da", "Dişçi", 1, Some(930)),
            ("tr", "Yemek cumartesi saat 13:00", "Yemek", 2, Some(780)),
            ("tr", "Yemek akşam 8", "Yemek", 0, Some(1200)),
            ("tr", "Annemi ara öbür gün", "Annemi ara", 2, None),
            ("vi", "Nha sĩ ngày mai lúc 15h30", "Nha sĩ", 1, Some(930)),
            ("vi", "Ăn trưa thứ bảy 12 giờ", "Ăn trưa", 2, Some(720)),
            ("vi", "Họp 3 giờ chiều", "Họp", 0, Some(900)),
            ("ko", "내일 오후 3시 치과", "치과", 1, Some(900)),
            ("ko", "토요일 12시 30분 점심", "점심", 2, Some(750)),
            ("ko", "내일 15:30에 치과", "치과", 1, Some(930)),
            ("zh-cn", "明天下午3点看牙医", "看牙医", 1, Some(900)),
            ("zh-cn", "周六12点半午餐", "午餐", 2, Some(750)),
            ("zh-cn", "后天 15：30 开会", "开会", 2, Some(930)),
            ("zh-cn", "买2张票", "买2张票", 0, None),
            ("zh-tw", "明天下午3點30分看牙醫", "看牙醫", 1, Some(930)),
            ("zh-tw", "看牙醫 星期六 15:30", "看牙醫", 2, Some(930)),
            ("ja", "明日の15時に歯医者", "歯医者", 1, Some(900)),
            ("ja", "明後日 15時30分 会議", "会議", 2, Some(930)),
            ("ja", "土曜日に買い物", "買い物", 2, None),
            ("ja", "午後３時に電話", "電話", 0, Some(900)),
            ("ja", "明日の会議の資料", "明日の会議の資料", 0, None),
            ("ja", "今日中に返事", "今日中に返事", 0, None),
        ];
        let wrong = all.iter().filter_map(|(code, text, title, ahead, time)| {
            let e = read(&say(&["en", code]), text, t, t)?;
            let got = (e.title.as_str(), e.day.days() - t.days(), e.minutes);
            (got != (*title, *ahead, *time)).then(|| format!("{code}: {text} -> {got:?}"))
        });
        assert_eq!(wrong.collect::<Vec<_>>(), Vec::<String>::new());
    }
    #[test]
    fn dates() {
        let t = Date::new(2026, 12, 24); // Thursday
        let all = [
            ("en", "Dentist Jan 5 3pm", "Dentist", "2027-01-05", Some(900)),
            ("en", "Dentist 3pm on January 5th", "Dentist", "2027-01-05", Some(900)),
            ("en", "Dentist on the 5th of January at 15:30", "Dentist", "2027-01-05", Some(930)),
            ("en", "Party 31 Dec", "Party", "2026-12-31", None),
            ("en", "Party Dec 24", "Party", "2026-12-24", None),
            ("en", "Party Dec 23", "Party", "2027-12-23", None),
            ("en", "Trip May 5, 2028", "Trip", "2028-05-05", None),
            ("en", "Trip 2027-05-05 9:00", "Trip", "2027-05-05", Some(540)),
            ("en", "Dentist Tuesday, January 5", "Dentist", "2027-01-05", None),
            ("en", "Birthday Feb 29", "Birthday", "2028-02-29", None),
            ("en", "Jan 5 dentist", "dentist", "2027-01-05", None),
            ("en", "Party sat Jan 9 with Sam", "Party with Sam", "2027-01-09", None),
            ("en", "Dentist Jan. 5", "Dentist", "2027-01-05", None),
            ("en", "Dentist Jan 5 3pm with Sam", "Dentist with Sam", "2027-01-05", Some(900)),
            ("en", "Trip Dec 25 2037", "Trip", "2037-12-25", None),
            ("en", "Dentist Jan 5 at 3pm with Sam", "Dentist with Sam", "2027-01-05", Some(900)),
            ("en", "Lunch on Jan 5 with Sam", "Lunch with Sam", "2027-01-05", None),
            ("en", "Dentist Tues Jan 5", "Dentist", "2027-01-05", None),
            ("en", "Dinner with Sam Jan 5", "Dinner with Sam", "2027-01-05", None),
            // Not dates.
            ("en", "Top 10 December songs", "Top 10 December songs", "2026-12-24", None),
            ("en", "Review the 5 May report", "Review the 5 May report", "2026-12-24", None),
            ("de", "Urlaub für Mai 5 Tage", "Urlaub für Mai 5 Tage", "2026-12-24", None),
            ("pt", "Dar ao Marco 20", "Dar ao Marco 20", "2026-12-24", None),
            ("hu", "Fogorvos 2026. január 5.", "Fogorvos 2026. január 5.", "2026-12-24", None),
            ("ko", "2026년 1월 5일 치과", "2026년 1월 5일 치과", "2026-12-24", None),
            ("tr", "Dişçi 2026 5 Ocak", "Dişçi 2026 5 Ocak", "2026-12-24", None),
            ("en", "In May 5 days off", "In May 5 days off", "2026-12-24", None),
            ("en", "Email Jan 3 times", "Email Jan 3 times", "2026-12-24", None),
            ("en", "Top 10 Dec songs", "Top 10 Dec songs", "2026-12-24", None),
            ("en", "Review 2025-01-15 report", "Review 2025-01-15 report", "2026-12-24", None),
            ("en", "Trip Dec 25 2025", "Trip Dec 25 2025", "2026-12-24", None),
            ("en", "Dinner 5 Jan's place", "Dinner 5 Jan's place", "2026-12-24", None),
            ("de", "Im Mai 5 Tage Urlaub", "Im Mai 5 Tage Urlaub", "2026-12-24", None),
            ("vi", "Nghỉ 5 tháng 2 tuần", "Nghỉ 5 tháng 2 tuần", "2026-12-24", None),
            ("vi", "Mỗi ngày 5h tập thể dục", "Mỗi ngày tập thể dục", "2026-12-24", Some(300)),
            ("pt", "Todo dia 8h academia", "Todo dia academia", "2026-12-24", Some(480)),
            ("it", "Visitare il Mar Morto", "Visitare il Mar Morto", "2026-12-24", None),
            ("ja", "2月30日に歯医者", "2月30日に歯医者", "2026-12-24", None),
            ("en", "Call May", "Call May", "2026-12-24", None),
            ("en", "Party Feb 30", "Party Feb 30", "2026-12-24", None),
            ("en", "Call May 5 pm", "Call May", "2026-12-24", Some(1020)),
            ("en", "Read the May 5 report", "Read the May 5 report", "2026-12-24", None),
            ("en", "Trip 2027-13-05", "Trip 2027-13-05", "2026-12-24", None),
            ("de", "Zahnarzt am 5. Januar um 15 Uhr", "Zahnarzt", "2027-01-05", Some(900)),
            ("fr", "Dentiste le 1er février à 15h30", "Dentiste", "2027-02-01", Some(930)),
            ("es", "Dentista el 5 de enero de 2028 a las 15:30", "Dentista", "2028-01-05", Some(930)),
            ("es", "Cena mar 20:00", "Cena", "2026-12-29", Some(1200)),
            ("it", "Dentista il 5 gennaio alle 15:30", "Dentista", "2027-01-05", Some(930)),
            ("pt", "Dentista no dia 5 de março às 9h", "Dentista", "2027-03-05", Some(540)),
            ("pl", "Dentysta 5 stycznia o 15:30", "Dentysta", "2027-01-05", Some(930)),
            ("cs", "Zubař 5. ledna v 15:30", "Zubař", "2027-01-05", Some(930)),
            ("hu", "Fogorvos január 5-én 15:30", "Fogorvos", "2027-01-05", Some(930)),
            ("tr", "Dişçi 5 Ocak'ta 15:30", "Dişçi", "2027-01-05", Some(930)),
            ("ru", "Стоматолог 5 января в 15:30", "Стоматолог", "2027-01-05", Some(930)),
            ("vi", "Nha sĩ vào ngày 5 tháng 12 lúc 15h30", "Nha sĩ", "2027-12-05", Some(930)),
            ("ko", "1월 5일 오후 3시 치과", "치과", "2027-01-05", Some(900)),
            ("ko", "1월5일에 치과", "치과", "2027-01-05", None),
            ("ja", "1月5日15時に歯医者", "歯医者", "2027-01-05", Some(900)),
            ("ja", "12月31日に買い物", "買い物", "2026-12-31", None),
            ("ja", "1月5日中に返事", "1月5日中に返事", "2026-12-24", None),
            ("de", "Zahnarzt Di 5. Okt. 15 Uhr", "Zahnarzt", "2027-10-05", Some(900)),
            ("fr", "Dentiste mar 5 janvier avec Luc", "Dentiste avec Luc", "2027-01-05", None),
            ("fr", "Dentiste 5 fevrier", "Dentiste", "2027-02-05", None),
            ("es", "Dentista el 5 de enero del 2028", "Dentista", "2028-01-05", None),
            ("pl", "Spotkanie 5 stycznia z Anną", "Spotkanie z Anną", "2027-01-05", None),
            ("hu", "Fogorvos 2028. január 5.", "Fogorvos", "2028-01-05", None),
            ("hu", "Fogorvos május 5. Annával", "Fogorvos Annával", "2027-05-05", None),
            ("fr", "Dîner avec Sam 5 janvier", "Dîner avec Sam", "2027-01-05", None),
            ("de", "Zahnarzt 5. Jan um 15 Uhr", "Zahnarzt", "2027-01-05", Some(900)),
            ("ru", "Стоматолог 5 января 2028г.", "Стоматолог", "2028-01-05", None),
            ("vi", "Nha sĩ thứ ba ngày 5 tháng 1", "Nha sĩ", "2027-01-05", None),
            ("zh-cn", "1月5日周二看牙医", "看牙医", "2027-01-05", None),
            ("tr", "Dişçi 5 KASIM", "Dişçi", "2027-11-05", None),
            ("tr", "Dişçi 5 NİSAN", "Dişçi", "2027-04-05", None),
            ("tr", "Dişçi 5 Ocak Salı 15:30", "Dişçi", "2027-01-05", Some(930)),
            ("ru", "Стоматолог 5 января 2028 года", "Стоматолог", "2028-01-05", None),
            ("ru", "Стоматолог 5-го янв", "Стоматолог", "2027-01-05", None),
            ("vi", "Nha sĩ 5 tháng 1 năm 2028", "Nha sĩ", "2028-01-05", None),
            ("ko", "2028년 1월 5일 치과", "치과", "2028-01-05", None),
            ("ja", "2028年 1月5日 歯医者", "歯医者", "2028-01-05", None),
            ("zh-cn", "1月5号下午3点看牙医", "看牙医", "2027-01-05", Some(900)),
            ("zh-tw", "2028年1月5日 看牙醫", "看牙醫", "2028-01-05", None),
        ];
        let wrong = all.iter().filter_map(|(code, text, title, day, time)| {
            let e = read(&say(&["en", code]), text, t, t)?;
            let got = (e.title.as_str(), e.day.key(), e.minutes);
            (got != (*title, day.to_string(), *time)).then(|| format!("{code}: {text} -> {got:?}"))
        });
        assert_eq!(wrong.collect::<Vec<_>>(), Vec::<String>::new());
    }
    #[test]
    fn a_page_of_another_day() {
        let (t, page) = (Date::new(2026, 12, 24), Date::new(2026, 12, 30));
        let p = |s: &str| read(&some(), s, t, page).map(|e| (e.title, e.day));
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
            ("1ч 30м", 5400),
            ("2 часа 5 минут", 7500),
            ("1,5 ч", 5400),
            ("90 сек", 90),
            ("1 минута 30 секунд", 90),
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
            ("1 minute", 60),
            ("30 seconds", 30),
            ("2 hrs 1 second", 7201),
            ("1 godzinę 2 minuty", 3720),
            ("45 sekund", 45),
            ("5/10m", 0),
            ("1 30m", 0),
            ("1h, 30m", 5400),
            ("5 m", 300),
            ("5m!", 300),
        ] {
            assert_eq!(length(&some(), s).unwrap_or(0), v, "{s}");
        }
        for (s, v) in [
            ("Timer 10 Minuten", 600),
            ("minuteur 1h 30min", 5400),
            ("计时10分钟", 600),
            ("10分タイマー", 600),
            ("タイマー １時間３０分", 5400),
            ("타이머 25", 1500),
            ("zamanlayıcı 90 sn", 90),
            ("hẹn giờ 5 phút", 300),
            ("timer", 0),
            ("timers 10", 0),
        ] {
            assert_eq!(timer(s).unwrap_or(0), v, "{s}");
        }
    }
}
