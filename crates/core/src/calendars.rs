//! A second calendar, whose days stand below those of the month. One more needs its name in `SecondCalendar` and in the settings, a way to
//! find the month of a day, and the way its days are written.
//!
//! The lunar ones of East Asia share their rules, but each goes by its own clock: a new moon shortly before midnight in Hanoi is on the next
//! day in Beijing, and now and then that moves a whole month. A month begins on the day of the new moon, and the one with the winter
//! solstice is the 11th. When there are 13 from one 11th to the next, the first in which the sun does not pass a multiple of 30° is a leap
//! month, with the number of the one before. Where moon and sun are follows Meeus, *Astronomical Algorithms*, chapters 49 and 25.
use crate::config::SecondCalendar::{self, *};
use crate::date::Date;

#[derive(Clone, Copy, Debug)]
pub struct Day {
    of: SecondCalendar,
    month: usize,
    leap: bool,
    day: usize,
}

/// Days are counted from 1970, and `end` is the first one of the next month.
struct Month {
    first: i64,
    end: i64,
    number: i64,
    leap: bool,
}

/// So many days from the first one on; none without a second calendar.
pub fn days(first: Date, n: usize, of: SecondCalendar) -> Vec<Day> {
    let month = match of {
        Off => return Vec::new(),
        Vietnamese => |day| lunar(day, 7.0),
        Chinese => |day| lunar(day, 8.0),
        Korean => |day| lunar(day, 9.0),
        Persian => persian,
    };
    let first = first.days();
    let mut m = month(first);
    let day = |d| {
        if d == m.end {
            m = month(d);
        }
        Day { of, month: m.number as usize, leap: m.leap, day: (d - m.first + 1) as usize }
    };
    (first..first + n as i64).map(day).collect()
}

impl Day {
    /// The days people look for: the first of a month, and the full moon of a lunar one.
    pub fn marked(&self) -> bool {
        self.day == 1 || self.day == 15 && self.of != Persian
    }
    /// The way it is written where the calendar is used: for little room, where only the first of a month names it, and in full.
    pub fn texts(&self) -> (String, String) {
        let Day { month, leap, day, .. } = *self;
        let (name, number, full) = match self.of {
            Chinese => {
                let leap = ["", if crate::i18n::language_code() == "zh-tw" { "閏" } else { "闰" }][leap as usize];
                let name = format!("{leap}{}月", ["正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "十一", "十二"][month - 1]);
                let tens = ["初", "十", "廿", "三"][if day == 10 { 0 } else { day / 10 }];
                let ones = ["十", "一", "二", "三", "四", "五", "六", "七", "八", "九"][day % 10];
                let number = if day == 20 { "二十".into() } else { format!("{tens}{ones}") };
                let full = format!("{name}{number}");
                (name, number, full)
            }
            Persian => {
                let name = ["فروردین", "اردیبهشت", "خرداد", "تیر", "مرداد", "شهریور", "مهر", "آبان", "آذر", "دی", "بهمن", "اسفند"][month - 1];
                let number: String = day.to_string().chars().filter_map(|c| "۰۱۲۳۴۵۶۷۸۹".chars().nth(c as usize - '0' as usize)).collect();
                let full = format!("{number} {name}");
                (name.into(), number, full)
            }
            of => {
                let full = if of == Korean { format!("{}{month}.{day}", ["", "윤"][leap as usize]) } else { format!("{day}/{month}{}", ["", "N"][leap as usize]) };
                (full.clone(), day.to_string(), full)
            }
        };
        (if day == 1 { name } else { number }, full)
    }
}

/// Six months of 31 days from spring on, five of 30, and one with what is left. The cycle of 33 years is right from 1800 to 2100.
fn persian(day: i64) -> Month {
    let new_year = |y: i64| 365 * y + (8 * y + 21).div_euclid(33) - 492_633;
    let y = Date::from_days(day).y as i64 - 621;
    let y = y - (new_year(y) > day) as i64;
    let n = day - new_year(y);
    let m = if n < 186 { n / 31 } else { (n - 6) / 30 };
    let first = |m: i64| new_year(y) + 30 * m + m.min(6);
    Month { first: first(m), end: first(m + 1).min(new_year(y + 1)), number: m + 1, leap: false }
}

/// By a clock that is so many hours ahead of UTC.
fn lunar(day: i64, hours: f64) -> Month {
    let moon = |k| new_moon(k, hours);
    // The last new moon up to the end of a day.
    let last = |day: i64| {
        let mut k = ((day - 10_962) as f64 / 29.530588861).floor() as i64 - 1;
        while moon(k + 1) <= day {
            k += 1;
        }
        k
    };
    let eleventh = |y: i32| {
        let mut day = Date::new(y, 12, 19).days();
        while sign(day + 1, hours) < 9 {
            day += 1;
        }
        last(day)
    };
    let (y, k) = (Date::from_days(day).y, last(day));
    let (from, to) = match eleventh(y) {
        next if k < next => (eleventh(y - 1), next),
        before => (before, eleventh(y + 1)),
    };
    let leap = (from + 1..=k).find(|&k| to - from == 13 && sign(moon(k), hours) == sign(moon(k + 1), hours));
    Month { first: moon(k), end: moon(k + 1), number: (10 + k - from - leap.is_some() as i64) % 12 + 1, leap: leap == Some(k) }
}

/// 1970 as a Julian date. Astronomers do not follow the rotation of the earth, which is behind by a little more than a minute.
const EPOCH: f64 = 2_440_587.5 + 70.0 / 86_400.0;

/// The day of a new moon. Number 0 is that of 6 January 2000.
fn new_moon(k: i64, hours: f64) -> i64 {
    let k = k as f64;
    let t = k / 1236.85;
    let e = 1.0 - 0.002516 * t - 0.0000074 * t * t;
    let sun = 2.5534 + 29.1053567 * k - 0.0000014 * t * t;
    let moon = 201.5643 + 385.81693528 * k + 0.0107582 * t * t + 0.00001238 * t.powi(3);
    let node = 2.0 * (160.7108 + 390.67050284 * k - 0.0016118 * t * t - 0.00000227 * t.powi(3));
    // Without the terms below 20 seconds.
    let terms = [
        (-0.40720, moon),
        (0.17241 * e, sun),
        (0.01608, 2.0 * moon),
        (0.01039, node),
        (0.00739 * e, moon - sun),
        (-0.00514 * e, moon + sun),
        (0.00208 * e * e, 2.0 * sun),
        (-0.00111, moon - node),
        (-0.00057, moon + node),
        (0.00056 * e, 2.0 * moon + sun),
        (-0.00042, 3.0 * moon),
        (0.00042 * e, sun + node),
        (0.00038 * e, sun - node),
        (-0.00024 * e, 2.0 * moon - sun),
        (0.000325, 299.77 + 0.107408 * k - 0.009173 * t * t),
        (-0.00017, 124.7746 - 1.56375588 * k),
    ];
    let mean = 2451550.09766 + 29.530588861 * k + 0.00015437 * t * t - 0.00000015 * t.powi(3);
    (mean + terms.iter().map(|(size, at)| size * sin(*at)).sum::<f64>() - EPOCH + hours / 24.0).floor() as i64
}
/// In which twelfth of its way, from the spring equinox on, the sun is when a day begins.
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

    fn on(y: i32, m: u8, d: u8, of: SecondCalendar) -> String {
        days(Date::new(y, m, d), 1, of)[0].texts().1
    }

    #[test]
    fn new_years() {
        for (y, m, d) in [(1968, 1, 29), (1985, 1, 21), (2007, 2, 17), (2025, 1, 29), (2026, 2, 17), (2030, 2, 2), (2053, 2, 18)] {
            assert_eq!(on(y, m, d, Vietnamese), "1/1", "{y}");
        }
        // From the tables of the Hong Kong Observatory.
        for (y, m, d) in [(1985, 2, 20), (2007, 2, 18), (2025, 1, 29), (2026, 2, 17), (2030, 2, 3), (2053, 2, 19)] {
            assert_eq!(on(y, m, d, Chinese), "正月初一", "{y}");
        }
        for (y, m, d) in [(1997, 2, 8), (2025, 1, 29), (2026, 2, 17), (2027, 2, 7), (2028, 1, 27)] {
            assert_eq!(on(y, m, d, Korean), "1.1", "{y}");
        }
        for (y, d) in [(2020, 20), (2021, 21), (2024, 20), (2025, 21), (2026, 21), (2029, 20)] {
            assert_eq!(on(y, 3, d, Persian), "۱ فروردین", "{y}");
        }
        assert_eq!(on(2025, 3, 20, Persian), "۳۰ اسفند");
    }
    #[test]
    fn leap_months() {
        let days = [(2025, 7, 24), (2025, 7, 25), (2025, 8, 23)].map(|(y, m, d)| on(y, m, d, Vietnamese));
        assert_eq!(days, ["30/6", "1/6N", "1/7"]);
        // Three months of this winter are without a multiple of 30°, and only the first is a leap month. Many programs had that wrong.
        let days = [(2033, 12, 22), (2034, 1, 20), (2034, 2, 19)].map(|(y, m, d)| on(y, m, d, Chinese));
        assert_eq!(days, ["闰十一月初一", "十二月初一", "正月初一"]);
        assert_eq!(on(2017, 6, 24, Korean), "윤5.1");
    }
    #[test]
    fn months_follow_each_other() {
        for of in [Vietnamese, Chinese, Korean, Persian] {
            let all = days(Date::new(1950, 1, 1), 150 * 366, of);
            for w in all.windows(2) {
                let (a, b) = (w[0], w[1]);
                let same = b.day == a.day + 1 && (b.month, b.leap) == (a.month, a.leap);
                let next = b.day == 1 && (29..=if of == Persian { 31 } else { 30 }).contains(&a.day);
                let number = if b.leap { b.month == a.month && !a.leap } else { b.month == a.month % 12 + 1 };
                assert!(same || next && number, "{w:?}");
            }
        }
        assert!(days(Date::new(2026, 1, 1), 42, Off).is_empty());
    }
    #[test]
    fn short_texts() {
        let page = |of| days(Date::new(2026, 5, 7), 16, of).iter().map(|d| d.texts().0).collect::<Vec<_>>().join(" ");
        assert_eq!(page(Vietnamese), "21 22 23 24 25 26 27 28 29 30 1/4 2 3 4 5 6");
        assert_eq!(page(Chinese), "廿一 廿二 廿三 廿四 廿五 廿六 廿七 廿八 廿九 三十 四月 初二 初三 初四 初五 初六");
        assert_eq!(page(Persian), "۱۷ ۱۸ ۱۹ ۲۰ ۲۱ ۲۲ ۲۳ ۲۴ ۲۵ ۲۶ ۲۷ ۲۸ ۲۹ ۳۰ ۳۱ خرداد");
        let tens = days(Date::new(2026, 5, 26), 11, Chinese);
        assert_eq!([0, 1, 10].map(|i| tens[i].texts().0), ["初十", "十一", "二十"]);
    }
}
