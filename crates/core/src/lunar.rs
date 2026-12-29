//! The lunar calendars of East Asia. The rules are the same, but not the clock they go by: a new moon shortly before midnight in Hanoi
//! is on the next day in Beijing, and now and then that moves a whole month.
//!
//! A month begins on the day of the new moon, and the one with the winter solstice is the 11th. When there are 13 from one 11th to the
//! next, the first of them in which the sun does not pass a multiple of 30° is a leap month. It has the number of the one before it.
//!
//! Where the moon and the sun are follows Meeus, *Astronomical Algorithms*, chapters 49 and 25, without the terms below 20 seconds.
use crate::calendars::Month;
use crate::date::Date;

/// The month of a day, counted from 1970, by a clock that is so many hours ahead of UTC.
pub fn month(day: i64, hours: f64) -> Month {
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
    Month { first: new_moon(k, hours), end: new_moon(k + 1, hours), number: ((10 + past) % 12 + 1) as u8, leap: leap == Some(k) }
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
