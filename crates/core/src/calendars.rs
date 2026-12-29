//! Other calendars, whose days can stand below those of the month. One more needs its name in `SecondCalendar` and in the list of the
//! settings, a line in `days` that finds the month of a day, and the way its days are written.
use crate::config::SecondCalendar;
use crate::date::Date;
use crate::lunar;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    pub month: u8,
    pub day: u8,
    /// The month has the number of the one before it.
    pub leap: bool,
    of: SecondCalendar,
}

/// Days are counted from 1970, as in `Date::days`, and `end` is the first one of the next month.
pub struct Month {
    pub first: i64,
    pub end: i64,
    pub number: u8,
    pub leap: bool,
}

/// So many days from the first one on; none without a second calendar.
pub fn days(first: Date, n: usize, of: SecondCalendar) -> Vec<Day> {
    let month = |day: i64| match of {
        SecondCalendar::Off => None,
        SecondCalendar::Vietnamese => Some(lunar::month(day, 7.0)),
        SecondCalendar::Chinese => Some(lunar::month(day, 8.0)),
        SecondCalendar::Korean => Some(lunar::month(day, 9.0)),
        SecondCalendar::Persian => Some(persian(day)),
    };
    let mut all = Vec::with_capacity(n);
    let mut day = first.days();
    let end = day + n as i64;
    while let Some(m) = (day < end).then(|| month(day)).flatten() {
        let until = m.end.min(end);
        all.extend((day..until).map(|d| Day { month: m.number, day: (d - m.first + 1) as u8, leap: m.leap, of }));
        day = until;
    }
    all
}

impl Day {
    /// The days people look for: the first of a month, and the full moon where a month follows the moon.
    pub fn marked(&self) -> bool {
        self.day == 1 || self.day == 15 && self.of != SecondCalendar::Persian
    }
    /// For little room: the month is only named on its first day.
    pub fn short(&self) -> String {
        match (self.of, self.day) {
            (SecondCalendar::Chinese, 1) => self.chinese_month(),
            (SecondCalendar::Chinese, _) => self.chinese_day(),
            (SecondCalendar::Persian, 1) => self.persian_month().into(),
            (SecondCalendar::Persian, _) => self.persian_day(),
            (_, 1) => self.long(),
            (_, d) => d.to_string(),
        }
    }
    /// With its month, the way it is written where the calendar is used: `15/8`, `八月十五`, `8.15`, `۱۵ آبان`.
    pub fn long(&self) -> String {
        match self.of {
            SecondCalendar::Chinese => self.chinese_month() + &self.chinese_day(),
            SecondCalendar::Korean => format!("{}{}.{}", if self.leap { "윤" } else { "" }, self.month, self.day),
            SecondCalendar::Persian => format!("{} {}", self.persian_day(), self.persian_month()),
            _ => format!("{}/{}{}", self.day, self.month, if self.leap { "N" } else { "" }),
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
    fn persian_month(&self) -> &'static str {
        ["فروردین", "اردیبهشت", "خرداد", "تیر", "مرداد", "شهریور", "مهر", "آبان", "آذر", "دی", "بهمن", "اسفند"][(self.month as usize - 1) % 12]
    }
    fn persian_day(&self) -> String {
        self.day.to_string().chars().map(|c| c.to_digit(10).and_then(|d| char::from_u32('۰' as u32 + d)).unwrap_or(c)).collect()
    }
}

/// The year begins with spring. Six months have 31 days, five have 30 and the last has what is left. Leap years follow the cycle of 33
/// years, which is right for this century and the two before it.
fn persian(day: i64) -> Month {
    let new_year = |y: i64| -492_268 + 365 * (y - 1) + (8 * y + 21).div_euclid(33);
    let mut y = Date::from_days(day).y as i64 - 621;
    if new_year(y) > day {
        y -= 1;
    }
    let start = new_year(y);
    let n = day - start;
    let (i, first, long) = if n < 186 { (n / 31, start + n / 31 * 31, 31) } else { (6 + (n - 186) / 30, start + 186 + (n - 186) / 30 * 30, 30) };
    Month { first, end: (first + long).min(new_year(y + 1)), number: i as u8 + 1, leap: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SecondCalendar::*;

    fn on(y: i32, m: u8, d: u8, of: SecondCalendar) -> (u8, u8, bool) {
        let x = days(Date::new(y, m, d), 1, of)[0];
        (x.day, x.month, x.leap)
    }

    #[test]
    fn new_years() {
        for (y, m, d) in [(1968, 1, 29), (1985, 1, 21), (2007, 2, 17), (2024, 2, 10), (2025, 1, 29), (2026, 2, 17), (2027, 2, 6), (2030, 2, 2), (2053, 2, 18)] {
            assert_eq!(on(y, m, d, Vietnamese), (1, 1, false), "Vietnam {y}");
        }
        // From the tables of the Hong Kong Observatory.
        for (y, m, d) in [(1985, 2, 20), (2007, 2, 18), (2024, 2, 10), (2025, 1, 29), (2026, 2, 17), (2027, 2, 6), (2030, 2, 3), (2053, 2, 19)] {
            assert_eq!(on(y, m, d, Chinese), (1, 1, false), "China {y}");
        }
        for (y, m, d) in [(1997, 2, 8), (2024, 2, 10), (2025, 1, 29), (2026, 2, 17), (2027, 2, 7), (2028, 1, 27)] {
            assert_eq!(on(y, m, d, Korean), (1, 1, false), "Korea {y}");
        }
        for (y, d) in [(2020, 20), (2021, 21), (2024, 20), (2025, 21), (2026, 21), (2029, 20)] {
            assert_eq!(on(y, 3, d, Persian), (1, 1, false), "Iran {y}");
            assert_eq!(on(y, 3, d - 1, Persian).1, 12, "Iran {y}");
        }
    }
    #[test]
    fn leap_months() {
        assert_eq!(on(2025, 7, 24, Vietnamese), (30, 6, false));
        assert_eq!(on(2025, 7, 25, Vietnamese), (1, 6, true));
        assert_eq!(on(2025, 8, 23, Vietnamese), (1, 7, false));
        // The year in which many programs were wrong: three months without a sign, and only the first is one.
        assert_eq!(on(2033, 12, 22, Chinese), (1, 11, true));
        assert_eq!(on(2034, 1, 20, Chinese), (1, 12, false));
        assert_eq!(on(2034, 2, 19, Chinese), (1, 1, false));
    }
    #[test]
    fn no_day_is_left_out() {
        for of in SecondCalendar::ALL.iter().copied().filter(|c| *c != Off) {
            let all = days(Date::new(1950, 1, 1), 150 * 366, of);
            assert_eq!(all.len(), 150 * 366);
            for w in all.windows(2) {
                if w[1].day == 1 {
                    assert!((29..=31).contains(&w[0].day) && (w[0].day < 31 || of == Persian), "{w:?}");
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
        for of in SecondCalendar::ALL.iter().copied().filter(|c| *c != Off) {
            let all = days(first, 42, of);
            assert!((0..42).all(|i| days(first.add(i as i64), 1, of)[0] == all[i]));
        }
        assert!(days(first, 42, Off).is_empty());
    }
    #[test]
    fn how_they_are_written() {
        let day = |day, month, leap, of| Day { month, day, leap, of };
        let both = |d: Day| (d.short(), d.long());
        assert_eq!(both(day(15, 8, false, Vietnamese)), ("15".into(), "15/8".into()));
        assert_eq!(both(day(1, 6, true, Vietnamese)), ("1/6N".into(), "1/6N".into()));
        assert_eq!(both(day(1, 1, false, Chinese)), ("正月".into(), "正月初一".into()));
        assert_eq!(both(day(15, 8, false, Chinese)), ("十五".into(), "八月十五".into()));
        assert_eq!(both(day(1, 6, true, Korean)), ("윤6.1".into(), "윤6.1".into()));
        assert_eq!(both(day(1, 10, false, Persian)), ("دی".into(), "۱ دی".into()));
        assert_eq!(both(day(29, 12, false, Persian)), ("۲۹".into(), "۲۹ اسفند".into()));
        let names = [2, 10, 11, 20, 21, 30].map(|d| day(d, 2, false, Chinese).short());
        assert_eq!(names, ["初二", "初十", "十一", "二十", "廿一", "三十"]);
        assert!(day(15, 8, false, Korean).marked() && !day(15, 8, false, Persian).marked());
    }
}
