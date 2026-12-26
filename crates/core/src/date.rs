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
    clock_in(minutes, h24, crate::i18n::chinese())
}
pub(crate) fn clock_in(minutes: i64, h24: bool, chinese: bool) -> String {
    let (h, m) = (minutes / 60 % 24, minutes % 60);
    if h24 {
        format!("{h}:{m:02}")
    } else if chinese {
        format!("{} {}:{m:02}", if h < 12 { "上午" } else { "下午" }, if h % 12 == 0 { 12 } else { h % 12 })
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
    span_in(secs, crate::i18n::chinese())
}
pub(crate) fn span_in(secs: i64, chinese: bool) -> String {
    if chinese {
        if (1..60).contains(&secs) {
            return format!("{secs} 秒");
        }
        let m = (secs.max(0) + 30) / 60;
        if m >= 1440 {
            let (d, h) = (m / 1440, m / 60 % 24);
            return if h == 0 { format!("{d} 天") } else { format!("{d} 天 {h} 小时") };
        }
        if m >= 60 {
            let (h, mm) = (m / 60, m % 60);
            return if mm == 0 { format!("{h} 小时") } else { format!("{h} 小时 {mm} 分钟") };
        }
        return format!("{m} 分钟");
    }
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
    exact_in(secs, crate::i18n::chinese())
}
pub(crate) fn exact_in(secs: i64, chinese: bool) -> String {
    if chinese {
        return match secs {
            61..3600 if secs % 60 != 0 => format!("{} 分 {} 秒", secs / 60, secs % 60),
            _ => span_in(secs, true),
        };
    }
    match secs {
        61..3600 if secs % 60 != 0 => format!("{}m {}s", secs / 60, secs % 60),
        _ => span_in(secs, false),
    }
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
        assert_eq!(Date::new(2026, 1, 31).add_months(1), Date::new(2026, 2, 28));
        assert_eq!(Date::new(2026, 1, 15).add_months(-1), Date::new(2025, 12, 15));
    }
    #[test]
    fn formats() {
        assert_eq!(stamp(Date::new(2026, 12, 25).at(14 * 60 + 3) + 7), "2026-12-25 140307");
        assert_eq!(clock_in(0, false, false), "12:00 AM");
        assert_eq!(clock_in(13 * 60 + 5, false, false), "1:05 PM");
        assert_eq!(clock_in(13 * 60 + 5, true, false), "13:05");
        assert_eq!(clock_in(13 * 60 + 5, false, true), "下午 1:05");
        assert_eq!(countdown(3723), "1:02:03");
        assert_eq!(span_in(4 * 3600 + 13 * 60, false), "4h 13m");
        assert_eq!((span_in(0, false), span_in(4, false), span_in(59, false), span_in(61, false), exact_in(90, false)), ("0m".into(), "4s".into(), "59s".into(), "1m".into(), "1m 30s".into()));
        assert_eq!((span_in(4 * 3600 + 13 * 60, true), span_in(5 * 86400 + 2 * 3600, true), exact_in(90, true)), ("4 小时 13 分钟".into(), "5 天 2 小时".into(), "1 分 30 秒".into()));
        assert!(Date::parse("2026-02-30").is_none());
    }
}
