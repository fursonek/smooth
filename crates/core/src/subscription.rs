//! Subscription dates use the local clock. A limit resetting never extends a paid term.
use crate::date::Date;
use crate::i18n::{plural, span, tr};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Expiry {
    pub day: Date,
    minutes: Option<i64>,
}

impl Expiry {
    pub fn parse(text: &str) -> Option<Self> {
        fn number(s: &str, len: usize) -> Option<i32> {
            if s.is_empty() || s.len() > len || !s.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            s.parse().ok()
        }
        let mut parts = text.split_whitespace();
        let mut date = parts.next()?.split(['-', '/', '.']);
        let y = number(date.next()?, 4)?;
        let m = number(date.next()?, 2)? as u8;
        let d = number(date.next()?, 2)? as u8;
        let day = Date::new(y, m, d);
        if date.next().is_some() || y < 1000 || !(1..=12).contains(&m) || d == 0 || d > day.month_len() {
            return None;
        }
        let minutes = if let Some(clock) = parts.next() {
            let (h, m) = clock.split_once([':', '：'])?;
            let h = number(h, 2)?;
            if m.len() != 2 {
                return None;
            }
            let m = number(m, 2)?;
            if h >= 24 || m >= 60 || parts.next().is_some() {
                return None;
            }
            Some(i64::from(h * 60 + m))
        } else {
            None
        };
        Some(Self { day, minutes })
    }

    pub fn key(self) -> String {
        let mut value = self.day.key();
        if let Some(t) = self.minutes {
            value.push_str(&format!(" {:02}:{:02}", t / 60, t % 60));
        }
        value
    }

    pub fn expired(self, now: i64) -> bool {
        now >= self.day.at(self.minutes.unwrap_or(1440))
    }

    pub fn days(self, now: i64) -> i64 {
        self.day.days() - Date::of(now).days()
    }

    pub fn status(self, now: i64) -> String {
        if self.expired(now) {
            return tr("Subscription expired").into();
        }
        match self.days(now) {
            0 => match self.minutes {
                None => tr("Expires today").into(),
                Some(t) => tr("Expires in {}").replace("{}", &span(self.day.at(t) - now)),
            },
            1 => tr("Expires tomorrow").into(),
            days => plural(days as u64, "day left", "days left"),
        }
    }

    pub fn label(self, now: i64) -> String {
        let date = if self.days(now) > 1 { tr("Expires {}").replace("{}", &self.key()) } else { self.key() };
        format!("{date} · {}", self.status(now))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cycle {
    #[default]
    Monthly,
    Yearly,
    Manual,
}

impl Cycle {
    pub fn end(self, day: Date) -> Option<Date> {
        let months = match self {
            Self::Monthly => 1,
            Self::Yearly => 12,
            Self::Manual => 0,
        };
        let end = day.add_months(months);
        (day.y >= 1000 && end.y <= 9999).then_some(end)
    }

    pub fn expiry(self, input: &str) -> Option<Expiry> {
        let mut date = Expiry::parse(input)?;
        date.day = self.end(date.day)?;
        Some(date)
    }
}

/// Switching to a direct expiry must not reinterpret or erase the start date.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Subscription {
    pub cycle: Cycle,
    #[serde(skip_serializing_if = "String::is_empty")]
    start: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    end: String,
}

impl Subscription {
    pub fn input(&self) -> &str {
        if self.cycle == Cycle::Manual {
            &self.end
        } else {
            &self.start
        }
    }

    pub fn expiry(&self) -> Option<Expiry> {
        self.cycle.expiry(self.input())
    }

    pub fn save(&mut self, date: Option<Expiry>) {
        let input = if self.cycle == Cycle::Manual { &mut self.end } else { &mut self.start };
        *input = date.map(Expiry::key).unwrap_or_default();
    }

    pub fn pick(&mut self, day: Option<Date>) {
        let minutes = Expiry::parse(self.input()).and_then(|e| e.minutes);
        self.save(day.map(|day| Expiry { day, minutes }));
    }
}

/// Custom source IDs include the whole file path or URL. Use a stable label
/// so removing a source does not leave its address in the reminders table.
pub fn storage_key(id: &str) -> std::borrow::Cow<'_, str> {
    if !id.contains('#') {
        return std::borrow::Cow::Borrowed(id);
    }
    // Fixed FNV-1a for persistence across Rust versions.
    let key = id.bytes().fold(0xcbf29ce484222325u64, |h, byte| (h ^ u64::from(byte)).wrapping_mul(0x100000001b3));
    std::borrow::Cow::Owned(format!("custom-{key:016x}"))
}

impl crate::config::Ai {
    pub fn cycle(&self, id: &str) -> Cycle {
        self.subscriptions.get(storage_key(id).as_ref()).map(|s| s.cycle).unwrap_or_default()
    }

    pub fn subscription_input(&self, id: &str) -> &str {
        self.subscriptions.get(storage_key(id).as_ref()).map_or("", Subscription::input)
    }

    pub fn expiry(&self, id: &str) -> Option<Expiry> {
        self.subscriptions.get(storage_key(id).as_ref())?.expiry()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_reminders_do_not_copy_source_addresses() {
        let mut cfg = crate::config::Config::default();
        let source = "https://example.org/plans?user=demo#Work";
        let date = Date::new(2028, 1, 31);
        cfg.ai.subscriptions.entry(storage_key(source).into_owned()).or_default().pick(Some(date));
        assert_eq!(cfg.ai.expiry(source).unwrap().key(), "2028-02-29");
        assert!(cfg.ai.expiry("https://example.org/plans?user=demo#Home").is_none());
        assert!(!toml::to_string(&cfg.ai.subscriptions).unwrap().contains("example.org"));
        assert_eq!(storage_key("codex"), "codex");
    }

    #[test]
    fn dates_survive_switching_cycles_and_reloading_per_account() {
        use crate::config::Config;
        let mut cfg = Config::default();
        let sub = cfg.ai.subscriptions.entry("one".into()).or_default();
        sub.save(Expiry::parse("2028-01-31 17:30"));
        assert_eq!(sub.expiry().unwrap().key(), "2028-02-29 17:30");
        sub.cycle = Cycle::Yearly;
        sub.pick(Some(Date::new(2028, 2, 29)));
        assert_eq!(sub.expiry().unwrap().key(), "2029-02-28 17:30");
        sub.cycle = Cycle::Manual;
        assert!(sub.expiry().is_none());
        sub.save(Expiry::parse("2030-04-01"));
        cfg.ai.subscriptions.entry("two".into()).or_default().pick(Some(Date::new(2026, 1, 1)));
        let mut copy = Config::parse(&toml::to_string(&cfg).unwrap());
        assert_eq!(cfg.ai, copy.ai);
        let sub = copy.ai.subscriptions.get_mut("one").unwrap();
        assert_eq!(sub.expiry().unwrap().key(), "2030-04-01");
        sub.pick(None);
        assert!(sub.expiry().is_none());
        sub.cycle = Cycle::Monthly;
        assert_eq!(sub.input(), "2028-02-29 17:30");
        assert_eq!(copy.ai.subscriptions["two"].expiry().unwrap().key(), "2026-02-01");
    }

    #[test]
    fn calendar_billing_clamps_short_months_and_keeps_local_time() {
        for (cycle, input, expected) in [
            (Cycle::Monthly, "2026-01-31", "2026-02-28"),
            (Cycle::Monthly, "2028-01-31 06:25", "2028-02-29 06:25"),
            (Cycle::Monthly, "2027-12-31", "2028-01-31"),
            (Cycle::Monthly, "2026-08-31", "2026-09-30"),
            (Cycle::Yearly, "2028-02-29 23:59", "2029-02-28 23:59"),
            (Cycle::Yearly, "2026-12-05", "2027-12-05"),
            (Cycle::Manual, "2028-02-29", "2028-02-29"),
        ] {
            assert_eq!(cycle.expiry(input).unwrap().key(), expected);
        }
        assert!(Cycle::Yearly.expiry("9999-03-02").is_none());
        assert!(Cycle::Monthly.expiry("2026-02-29").is_none());
        assert!(Cycle::Monthly.expiry("2024-02-03").unwrap().expired(Date::new(2026, 1, 1).at(0)));
    }

    #[test]
    fn dates_are_validated_in_full() {
        for date in ["2025-02-29", "2028-02-30", "2026-14-01", "2026-11-00", "2026-1-1x", "2026-11-05 24:00", "2026-11-05 7:60", "2027-01-01 09:01 xyz", ""] {
            assert!(Expiry::parse(date).is_none(), "{date}");
        }
        assert_eq!(Expiry::parse(" 2028/2/29 8：05 ").unwrap().key(), "2028-02-29 08:05");
    }

    #[test]
    fn date_covers_the_day_but_clock_is_an_exact_cutoff() {
        let d = Date::new(2027, 1, 1);
        let end = Expiry::parse("2027-01-01").unwrap();
        assert_eq!(end.days(d.at(0) - 1), 1);
        assert!(!end.expired(d.at(1440) - 1));
        assert!(end.expired(d.at(1440)));
        let timed = Expiry::parse("2027-01-01 09:00").unwrap();
        assert!(!timed.expired(d.at(540) - 1));
        assert!(timed.expired(d.at(540)));
    }
}
