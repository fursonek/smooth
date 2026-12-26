//! Civil dates. Times are "local seconds": seconds since 1970-01-01 on the user's own clock.
use serde::{Deserialize, Serialize};

pub const DAY: i64 = 86_400;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Date {
    pub y: i32,
    pub m: u8,
    pub d: u8,
}

impl Date {
    pub fn new(y: i32, m: u8, d: u8) -> Self {
        Self { y, m, d }
    }
    /// Days since 1970-01-01.
    pub fn days(&self) -> i64 {
        let y = self.y as i64 - (self.m <= 2) as i64;
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (self.m as i64 + 9) % 12;
        let doy = (153 * mp + 2) / 5 + self.d as i64 - 1;
        era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
    }
    pub fn from_days(z: i64) -> Self {
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
        Self { y: (yoe + era * 400 + (m <= 2) as i64) as i32, m, d }
    }
    pub fn add(&self, days: i64) -> Self {
        Self::from_days(self.days() + days)
    }
    /// 0 = Monday … 6 = Sunday.
    pub fn weekday(&self) -> usize {
        (self.days() + 3).rem_euclid(7) as usize
    }
    pub fn month_len(&self) -> u8 {
        match self.m {
            2 => 28 + ((self.y % 4 == 0 && self.y % 100 != 0) || self.y % 400 == 0) as u8,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
    pub fn add_months(&self, n: i32) -> Self {
        let t = self.y * 12 + self.m as i32 - 1 + n;
        let mut r = Self { y: t.div_euclid(12), m: (t.rem_euclid(12) + 1) as u8, d: 1 };
        r.d = self.d.min(r.month_len());
        r
    }
    pub fn week_start(&self, monday: bool) -> Self {
        self.add(-(if monday { self.weekday() } else { (self.weekday() + 1) % 7 } as i64))
    }
    /// First day of the week containing `self`, where `start` is 0 = Monday … 5 = Saturday, 6 = Sunday.
    pub fn week_start_day(&self, start: usize) -> Self {
        let offset = (self.weekday() + 7 - (start % 7)) % 7;
        self.add(-(offset as i64))
    }
    pub fn to_jalali(&self) -> JalaliDate {
        JalaliDate::from_gregorian(*self)
    }
    pub fn at(&self, minutes: i64) -> i64 {
        self.days() * DAY + minutes * 60
    }
    pub fn of(secs: i64) -> Self {
        Self::from_days(secs.div_euclid(DAY))
    }
    pub fn key(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
    pub fn parse(s: &str) -> Option<Self> {
        let mut p = s.splitn(3, '-');
        let d = Self { y: p.next()?.parse().ok()?, m: p.next()?.parse().ok()?, d: p.next()?.get(..2)?.parse().ok()? };
        (1..=12).contains(&d.m).then_some(d).filter(|d| d.d >= 1 && d.d <= d.month_len())
    }
}

/// Minutes after midnight.
pub fn minutes(secs: i64) -> i64 {
    secs.rem_euclid(DAY) / 60
}

/// `2026-12-25 140322`, for the names of files.
pub fn stamp(secs: i64) -> String {
    let s = secs.rem_euclid(DAY);
    format!("{} {:02}{:02}{:02}", Date::of(secs).key(), s / 3600, s / 60 % 60, s % 60)
}

pub fn clock(minutes: i64, h24: bool) -> String {
    let (h, m) = (minutes / 60 % 24, minutes % 60);
    if h24 {
        format!("{h}:{m:02}")
    } else {
        format!("{}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
    }
}

/// `1:05`, `1:02:03`.
pub fn countdown(secs: i64) -> String {
    let s = secs.max(0);
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// `4h 13m`, `8m`, `20s`.
pub fn span(secs: i64) -> String {
    if (1..60).contains(&secs) {
        return format!("{secs}s");
    }
    let m = (secs.max(0) + 30) / 60;
    if m >= 1440 {
        format!("{}d {}h", m / 1440, m / 60 % 24)
    } else if m >= 60 {
        format!("{}h {}m", m / 60, m % 60)
    } else {
        format!("{m}m")
    }
}

/// The same without rounding, for what somebody has asked for: `1m 30s`.
pub fn exact(secs: i64) -> String {
    match secs {
        61..3600 if secs % 60 != 0 => format!("{}m {}s", secs / 60, secs % 60),
        _ => span(secs),
    }
}

/// Solar Hijri (Jalali / Persian) civil date.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct JalaliDate {
    pub y: i32,
    pub m: u8,
    pub d: u8,
}

/// Breaks table for the standard Iranian Solar Hijri calendar (Kazimierz M. Borkowski).
const JALALI_BREAKS: [i32; 20] = [-61, 9, 38, 199, 426, 686, 756, 818, 1111, 1181, 1210, 1635, 2060, 2097, 2192, 2262, 2324, 2394, 2456, 3178];

/// Returns `(leap, gy, march)` where `leap == 0` means `jy` is a leap year, `gy` is the Gregorian
/// year in which Farvardin 1 falls, and `march` is the day of March when Farvardin 1 occurs.
fn jalali_cal(jy: i32) -> (i32, i32, i32) {
    let gy = jy + 621;
    let mut leap_j = -14;
    let mut jp = JALALI_BREAKS[0];
    let mut jump = 0;
    for &jm in &JALALI_BREAKS[1..] {
        jump = jm - jp;
        if jy < jm {
            break;
        }
        leap_j += (jump / 33) * 8 + (jump % 33) / 4;
        jp = jm;
    }
    let mut n = jy - jp;
    leap_j += (n / 33) * 8 + (n % 33 + 3) / 4;
    if jump % 33 == 4 && jump - n == 4 {
        leap_j += 1;
    }
    let leap_g = gy / 4 - ((gy / 100 + 1) * 3) / 4 - 150;
    let march = 20 + leap_j - leap_g;
    if jump - n < 6 {
        n = n - jump + ((jump + 4) / 33) * 33;
    }
    let mut leap = ((n + 1).rem_euclid(33) - 1).rem_euclid(4);
    if leap == -1 {
        leap = 4;
    }
    (leap, gy, march)
}

impl JalaliDate {
    pub fn new(y: i32, m: u8, d: u8) -> Self {
        Self { y, m, d }
    }
    pub fn is_leap(y: i32) -> bool {
        jalali_cal(y).0 == 0
    }
    pub fn month_len(&self) -> u8 {
        match self.m {
            1..=6 => 31,
            7..=11 => 30,
            12 => 29 + Self::is_leap(self.y) as u8,
            _ => 30,
        }
    }
    pub fn to_gregorian(&self) -> Date {
        let (_, gy, march) = jalali_cal(self.y);
        let farvardin1 = Date::new(gy, 3, march as u8).days();
        let doy = if self.m <= 6 { (self.m as i64 - 1) * 31 + (self.d as i64 - 1) } else { 186 + (self.m as i64 - 7) * 30 + (self.d as i64 - 1) };
        Date::from_days(farvardin1 + doy)
    }
    pub fn from_gregorian(g: Date) -> Self {
        let days = g.days();
        let mut jy = g.y - 621;
        let (_, gy, march) = jalali_cal(jy);
        let mut farvardin1 = Date::new(gy, 3, march as u8).days();
        let mut k = days - farvardin1;
        if k < 0 {
            jy -= 1;
            let (_, prev_gy, prev_march) = jalali_cal(jy);
            farvardin1 = Date::new(prev_gy, 3, prev_march as u8).days();
            k = days - farvardin1;
        }
        let (m, d) = if k < 186 {
            ((k / 31 + 1) as u8, (k % 31 + 1) as u8)
        } else {
            let r = k - 186;
            ((r / 30 + 7) as u8, (r % 30 + 1) as u8)
        };
        Self { y: jy, m, d }
    }
    pub fn add_months(&self, n: i32) -> Self {
        let t = self.y * 12 + self.m as i32 - 1 + n;
        let mut r = Self { y: t.div_euclid(12), m: (t.rem_euclid(12) + 1) as u8, d: 1 };
        r.d = self.d.min(r.month_len());
        r
    }
}

/// Replace ASCII digits `0`–`9` with Persian digits `۰`–`۹`.
pub fn persian_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32(0x06F0 + (c as u32 - '0' as u32)).unwrap_or(c),
            _ => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trips_and_weekdays() {
        for z in -200_000..200_000 {
            assert_eq!(Date::from_days(z).days(), z);
        }
        assert_eq!(Date::new(2026, 12, 24).weekday(), 3); // Thursday
        assert_eq!(Date::new(2026, 12, 24).week_start(true), Date::new(2026, 12, 21));
        assert_eq!(Date::new(2026, 12, 24).week_start(false), Date::new(2026, 12, 20));
        assert_eq!(Date::new(2026, 12, 25).week_start_day(5), Date::new(2026, 12, 19)); // Saturday
        assert_eq!(Date::new(2026, 1, 31).add_months(1), Date::new(2026, 2, 28));
        assert_eq!(Date::new(2026, 1, 15).add_months(-1), Date::new(2025, 12, 15));
    }
    #[test]
    fn jalali_conversion_and_round_trip() {
        let known = [
            (Date::new(2026, 12, 25), JalaliDate::new(1405, 10, 4)),
            (Date::new(2026, 3, 21), JalaliDate::new(1405, 1, 1)),
            (Date::new(2026, 3, 20), JalaliDate::new(1404, 12, 29)),
            (Date::new(2025, 3, 21), JalaliDate::new(1404, 1, 1)),
            (Date::new(2025, 3, 20), JalaliDate::new(1403, 12, 30)),
            (Date::new(2024, 3, 20), JalaliDate::new(1403, 1, 1)),
            (Date::new(2000, 3, 20), JalaliDate::new(1379, 1, 1)),
            (Date::new(1979, 2, 11), JalaliDate::new(1357, 11, 22)),
        ];
        for (g, j) in known {
            assert_eq!(JalaliDate::from_gregorian(g), j, "g->j {g:?}");
            assert_eq!(j.to_gregorian(), g, "j->g {j:?}");
        }
        assert!(JalaliDate::is_leap(1403));
        assert!(!JalaliDate::is_leap(1404));
        assert!(!JalaliDate::is_leap(1405));
        assert!(JalaliDate::is_leap(1408));
        assert_eq!(JalaliDate::new(1405, 1, 31).add_months(6), JalaliDate::new(1405, 7, 30));
        assert_eq!(JalaliDate::new(1405, 1, 15).add_months(-1), JalaliDate::new(1404, 12, 15));
        assert_eq!(persian_digits("1405-10-04"), "۱۴۰۵-۱۰-۰۴");
        let start = Date::new(1900, 1, 1).days();
        let end = Date::new(2150, 12, 31).days();
        for z in start..=end {
            let g = Date::from_days(z);
            let j = JalaliDate::from_gregorian(g);
            assert_eq!(j.to_gregorian(), g);
        }
    }
    #[test]
    fn formats() {
        assert_eq!(stamp(Date::new(2026, 12, 25).at(14 * 60 + 3) + 7), "2026-12-25 140307");
        assert_eq!(clock(0, false), "12:00 AM");
        assert_eq!(clock(13 * 60 + 5, false), "1:05 PM");
        assert_eq!(clock(13 * 60 + 5, true), "13:05");
        assert_eq!(countdown(3723), "1:02:03");
        assert_eq!(span(4 * 3600 + 13 * 60), "4h 13m");
        assert_eq!((span(0), span(4), span(59), span(61), exact(90)), ("0m".into(), "4s".into(), "59s".into(), "1m".into(), "1m 30s".into()));
        assert!(Date::parse("2026-02-30").is_none());
    }
}
