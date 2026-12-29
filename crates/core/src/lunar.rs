//! The lunar calendars of Vietnam and China. The rules are the same, but not the clock they go by: a new moon shortly before midnight
//! in Hanoi is on the next day in Beijing, and now and then that moves a whole month.
//!
//! A month begins on the day of the new moon, and the one with the winter solstice is the 11th. When there are 13 from one 11th to the
//! next, the first of them in which the sun does not pass a multiple of 30° is a leap month. It has the number of the one before it.
//!
//! Where the moon and the sun are follows Meeus, *Astronomical Algorithms*, chapters 49 and 25, without the terms below 20 seconds.
use crate::config::Lunar;
use crate::date::Date;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    pub month: u8,
    pub day: u8,
    pub leap: bool,
    chinese: bool,
}

/// So many days from the first one on; none while the calendar is off.
pub fn days(first: Date, n: usize, which: Lunar) -> Vec<Day> {
    let hours = match which {
        Lunar::Off => return vec![],
        Lunar::Vietnamese => 7.0,
        Lunar::Chinese => 8.0,
    };
    let mut m = Month::of(first.days(), hours);
    (first.days()..)
        .take(n)
        .map(|day| {
            if day >= m.end {
                m = Month::of(day, hours);
            }
            Day { month: m.number, day: (day - m.first + 1) as u8, leap: m.leap, chinese: which == Lunar::Chinese }
        })
        .collect()
}

impl Day {
    /// For little room: the month is only named on its first day.
    pub fn short(&self) -> String {
        match (self.chinese, self.day) {
            (true, 1) => self.chinese_month(),
            (true, _) => self.chinese_day(),
            (false, 1) => self.long(),
            (false, d) => d.to_string(),
        }
    }
    /// `15/8`, `1/6N` in a leap month, `八月十五`.
    pub fn long(&self) -> String {
        if self.chinese {
            self.chinese_month() + &self.chinese_day()
        } else {
            format!("{}/{}{}", self.day, self.month, if self.leap { "N" } else { "" })
        }
    }
    fn chinese_month(&self) -> String {
        let leap = match self.leap {
            true if crate::i18n::language_code() == "zh-tw" => "閏",
            true => "闰",
            false => "",
        };
        let names = ["正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "十一", "十二"];
        format!("{leap}{}月", names[(self.month as usize - 1) % 12])
    }
    fn chinese_day(&self) -> String {
        let ones = ["十", "一", "二", "三", "四", "五", "六", "七", "八", "九"][self.day as usize % 10];
        let tens = match self.day {
            ..=10 => "初",
            11..=19 => "十",
            20 => "二",
            21..=29 => "廿",
            _ => "三",
        };
        format!("{tens}{ones}")
    }
}

/// Days are counted from 1970, as in `Date::days`, and `end` is the first one of the next month.
struct Month {
    first: i64,
    end: i64,
    number: u8,
    leap: bool,
}
impl Month {
    fn of(day: i64, hours: f64) -> Self {
        let k = moon_of(day, hours);
        let y = Date::from_days(day).y;
        let mut from = eleventh(y, hours);
        let mut to = eleventh(y + 1, hours);
        if k < from {
            (from, to) = (eleventh(y - 1, hours), from);
        }
        let without = |k: i64| sign(new_moon(k, hours), hours) == sign(new_moon(k + 1, hours), hours);
        let leap = if to - from == 13 { (from + 1..to).find(|k| without(*k)) } else { None };
        let past = k - from - leap.is_some_and(|l| k >= l) as i64;
        Self { first: new_moon(k, hours), end: new_moon(k + 1, hours), number: ((10 + past) % 12 + 1) as u8, leap: leap == Some(k) }
    }
}
/// The moon of the 11th month that begins in that year.
fn eleventh(y: i32, hours: f64) -> i64 {
    let mut day = Date::new(y, 12, 19).days();
    while sign(day + 1, hours) < 9 {
        day += 1;
    }
    moon_of(day, hours)
}
/// The last new moon up to the end of that day.
fn moon_of(day: i64, hours: f64) -> i64 {
    let mut k = ((day - Date::new(2000, 1, 6).days()) as f64 / 29.530588861).floor() as i64 - 1;
    while new_moon(k + 1, hours) <= day {
        k += 1;
    }
    k
}

/// 1970 as a Julian date. Astronomers do not follow the rotation of the earth, which is behind by a little more than a minute.
const EPOCH: f64 = 2_440_587.5 + 70.0 / 86_400.0;

/// The size of a term, how often it has the anomaly of the sun, that of the moon and the distance to the node in it, and the power
/// of the eccentricity.
const TERMS: [(f64, f64, f64, f64, i32); 14] = [
    (-0.40720, 0.0, 1.0, 0.0, 0),
    (0.17241, 1.0, 0.0, 0.0, 1),
    (0.01608, 0.0, 2.0, 0.0, 0),
    (0.01039, 0.0, 0.0, 2.0, 0),
    (0.00739, -1.0, 1.0, 0.0, 1),
    (-0.00514, 1.0, 1.0, 0.0, 1),
    (0.00208, 2.0, 0.0, 0.0, 2),
    (-0.00111, 0.0, 1.0, -2.0, 0),
    (-0.00057, 0.0, 1.0, 2.0, 0),
    (0.00056, 1.0, 2.0, 0.0, 1),
    (-0.00042, 0.0, 3.0, 0.0, 0),
    (0.00042, 1.0, 0.0, 2.0, 1),
    (0.00038, 1.0, 0.0, -2.0, 1),
    (-0.00024, -1.0, 2.0, 0.0, 1),
];

/// The day of a new moon. Number 0 is that of 6 January 2000.
fn new_moon(k: i64, hours: f64) -> i64 {
    let k = k as f64;
    let t = k / 1236.85;
    let e = 1.0 - 0.002516 * t - 0.0000074 * t * t;
    let sun = 2.5534 + 29.1053567 * k - 0.0000014 * t * t;
    let moon = 201.5643 + 385.81693528 * k + 0.0107582 * t * t + 0.00001238 * t.powi(3);
    let node = 160.7108 + 390.67050284 * k - 0.0016118 * t * t - 0.00000227 * t.powi(3);
    let mut at = 2451550.09766 + 29.530588861 * k + 0.00015437 * t * t - 0.00000015 * t.powi(3);
    for (size, s, m, n, p) in TERMS {
        at += size * e.powi(p) * sin(s * sun + m * moon + n * node);
    }
    at += 0.000325 * sin(299.77 + 0.107408 * k - 0.009173 * t * t) - 0.00017 * sin(124.7746 - 1.56375588 * k);
    (at - EPOCH + hours / 24.0).floor() as i64
}
/// In which twelfth of its way, from the spring equinox on, the sun is when that day begins.
fn sign(day: i64, hours: f64) -> i64 {
    let t = (day as f64 - hours / 24.0 + EPOCH - 2_451_545.0) / 36_525.0;
    let anomaly = 357.52911 + 35999.05029 * t - 0.0001537 * t * t;
    let centre = (1.914602 - 0.004817 * t) * sin(anomaly) + (0.019993 - 0.000101 * t) * sin(2.0 * anomaly) + 0.000289 * sin(3.0 * anomaly);
    let place = 280.46646 + 36000.76983 * t + 0.0003032 * t * t + centre - 0.00569 - 0.00478 * sin(125.04 - 1934.136 * t);
    (place.rem_euclid(360.0) / 30.0) as i64
}
fn sin(degrees: f64) -> f64 {
    degrees.to_radians().sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(y: i32, m: u8, d: u8, which: Lunar) -> (u8, u8, bool) {
        let x = days(Date::new(y, m, d), 1, which)[0];
        (x.day, x.month, x.leap)
    }

    #[test]
    fn new_years() {
        for (y, m, d) in [(1968, 1, 29), (1985, 1, 21), (2007, 2, 17), (2024, 2, 10), (2025, 1, 29), (2026, 2, 17), (2027, 2, 6), (2030, 2, 2), (2053, 2, 18)] {
            assert_eq!(on(y, m, d, Lunar::Vietnamese), (1, 1, false), "Vietnam {y}");
        }
        // From the tables of the Hong Kong Observatory.
        for (y, m, d) in [(1985, 2, 20), (2007, 2, 18), (2024, 2, 10), (2025, 1, 29), (2026, 2, 17), (2027, 2, 6), (2030, 2, 3), (2053, 2, 19)] {
            assert_eq!(on(y, m, d, Lunar::Chinese), (1, 1, false), "China {y}");
        }
    }
    #[test]
    fn leap_months() {
        assert_eq!(on(2025, 7, 24, Lunar::Vietnamese), (30, 6, false));
        assert_eq!(on(2025, 7, 25, Lunar::Vietnamese), (1, 6, true));
        assert_eq!(on(2025, 8, 23, Lunar::Vietnamese), (1, 7, false));
        // The year in which many programs were wrong: three months without a sign, and only the first is one.
        assert_eq!(on(2033, 12, 22, Lunar::Chinese), (1, 11, true));
        assert_eq!(on(2034, 1, 20, Lunar::Chinese), (1, 12, false));
        assert_eq!(on(2034, 2, 19, Lunar::Chinese), (1, 1, false));
    }
    #[test]
    fn no_day_is_left_out() {
        for which in [Lunar::Vietnamese, Lunar::Chinese] {
            let all = days(Date::new(1950, 1, 1), 150 * 366, which);
            for w in all.windows(2) {
                if w[1].day == 1 {
                    assert!(w[0].day == 29 || w[0].day == 30, "{w:?}");
                    let next = w[0].month % 12 + 1;
                    assert!(w[1].month == next && !w[1].leap || w[1].month == w[0].month && w[1].leap && !w[0].leap, "{w:?}");
                } else {
                    assert!(w[1].day == w[0].day + 1 && (w[1].month, w[1].leap) == (w[0].month, w[0].leap), "{w:?}");
                }
            }
        }
    }
    #[test]
    fn one_at_a_time_is_the_same() {
        let first = Date::new(2025, 6, 30);
        let all = days(first, 42, Lunar::Vietnamese);
        assert!((0..42).all(|i| days(first.add(i as i64), 1, Lunar::Vietnamese)[0] == all[i]));
        assert!(days(first, 42, Lunar::Off).is_empty());
    }
    #[test]
    fn how_they_are_written() {
        let day = |day, month, leap, chinese| Day { month, day, leap, chinese };
        assert_eq!((day(15, 8, false, false).short(), day(15, 8, false, false).long()), ("15".into(), "15/8".into()));
        assert_eq!((day(1, 12, false, false).short(), day(1, 6, true, false).short()), ("1/12".into(), "1/6N".into()));
        assert_eq!((day(1, 1, false, true).short(), day(15, 8, false, true).long()), ("正月".into(), "八月十五".into()));
        let names = [2, 10, 11, 20, 21, 30].map(|d| day(d, 2, false, true).short());
        assert_eq!(names, ["初二", "初十", "十一", "二十", "廿一", "三十"]);
    }
}
