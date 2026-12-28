//! Manually entered subscription dates use local calendar time, unlike quota reset timestamps.
use crate::date::Date;
use crate::i18n::span;
use crate::i18n::tr;

pub const TRIPO: &str = "tripo-studio-cn";
pub const AGY: &str = "antigravity";

pub fn account(id: &str) -> &str {
    if id.starts_with("agy-") {
        AGY
    } else {
        id
    }
}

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
            days => tr("{} days left").replace("{}", &days.to_string()),
        }
    }
}

/// A single paid term. Do not assume the provider auto-renewed an expired subscription.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cycle {
    #[default]
    Monthly,
    Yearly,
    Manual,
}

impl Cycle {
    pub fn expiry(self, input: &str) -> Option<Expiry> {
        let mut expiry = Expiry::parse(input)?;
        let months = match self {
            Self::Monthly => 1,
            Self::Yearly => 12,
            Self::Manual => 0,
        };
        expiry.day = expiry.day.add_months(months);
        (expiry.day.y <= 9999).then_some(expiry)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Billing {
    pub cycle: Cycle,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub start: String,
}

impl crate::config::Ai {
    // An expiry saved by an earlier build is never interpreted as a subscription start.
    pub fn cycle(&self, id: &str) -> Cycle {
        match self.billing.get(id) {
            Some(entry) => entry.cycle,
            None if self.expires.contains_key(id) => Cycle::Manual,
            None => Cycle::Monthly,
        }
    }

    pub fn subscription_input(&self, id: &str) -> &str {
        match self.cycle(id) {
            Cycle::Manual => self.expires.get(id).map_or("", String::as_str),
            _ => self.billing.get(id).map_or("", |term| term.start.as_str()),
        }
    }

    pub fn expiry(&self, id: &str) -> Option<Expiry> {
        let id = account(id);
        self.cycle(id).expiry(self.subscription_input(id))
    }

    pub fn pick_start(&mut self, id: &str, day: Option<Date>) {
        if self.cycle(id) == Cycle::Manual {
            return;
        }
        let minutes = Expiry::parse(self.subscription_input(id)).and_then(|e| e.minutes);
        self.save_subscription(id, day.map(|day| Expiry { day, minutes }));
    }

    pub fn set_cycle(&mut self, id: &str, cycle: Cycle) {
        self.billing.entry(id.to_string()).or_default().cycle = cycle;
    }

    // Keep both inputs so switching modes never repurposes or destroys a previously saved date.
    pub fn save_subscription(&mut self, id: &str, date: Option<Expiry>) {
        let cycle = self.cycle(id);
        let term = self.billing.entry(id.to_string()).or_default();
        term.cycle = cycle;
        if cycle != Cycle::Manual {
            term.start = date.map(Expiry::key).unwrap_or_default();
        } else if let Some(d) = date {
            self.expires.insert(id.into(), d.key());
        } else {
            self.expires.remove(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picking_a_start_keeps_the_time_and_the_separate_manual_expiry() {
        let mut ai = crate::config::Ai::default();
        ai.pick_start("one", Some(Date::new(2028, 1, 31)));
        assert_eq!(ai.expiry("one").unwrap().key(), "2028-02-29");
        ai.set_cycle("one", Cycle::Yearly);
        ai.save_subscription("one", Expiry::parse("2027-06-01 17:30"));
        ai.pick_start("one", Some(Date::new(2028, 2, 29)));
        assert_eq!(ai.expiry("one").unwrap().key(), "2029-02-28 17:30");
        ai.set_cycle("one", Cycle::Manual);
        ai.save_subscription("one", Expiry::parse("2030-04-01"));
        ai.pick_start("one", None);
        assert_eq!(ai.subscription_input("one"), "2030-04-01");
        ai.set_cycle("one", Cycle::Monthly);
        assert_eq!(ai.subscription_input("one"), "2028-02-29 17:30");
        ai.pick_start("one", None);
        assert!(ai.expiry("one").is_none());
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
    fn legacy_dates_and_start_dates_survive_switching_and_reloading() {
        let mut cfg: crate::config::Config = toml::from_str("[ai.expires]\ntripo-studio-cn = \"2028-01-31\"").unwrap();
        let ai = &mut cfg.ai;
        assert_eq!(ai.cycle(TRIPO), Cycle::Manual);
        assert_eq!(ai.expiry(TRIPO).unwrap().key(), "2028-01-31");
        ai.set_cycle(TRIPO, Cycle::Monthly);
        assert_eq!(ai.subscription_input(TRIPO), "");
        ai.save_subscription(TRIPO, Expiry::parse("2028-03-31 07:20"));
        assert_eq!(ai.expiry(TRIPO).unwrap().key(), "2028-04-30 07:20");
        ai.set_cycle(TRIPO, Cycle::Yearly);
        ai.save_subscription(AGY, Expiry::parse("2026-12-31"));
        assert_eq!(ai.expiry("agy-Gemini"), ai.expiry("agy-Claude/GPT"));
        assert_eq!(ai.expiry(AGY).unwrap().key(), "2027-01-31");
        let mut copy: crate::config::Config = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(copy.ai.expiry(TRIPO).unwrap().key(), "2029-03-31 07:20");
        copy.ai.set_cycle(TRIPO, Cycle::Manual);
        assert_eq!(copy.ai.subscription_input(TRIPO), "2028-01-31");
        copy.ai.save_subscription(TRIPO, None);
        assert_eq!(copy.ai.expiry(TRIPO), None);
        copy.ai.set_cycle(TRIPO, Cycle::Monthly);
        assert_eq!(copy.ai.subscription_input(TRIPO), "2028-03-31 07:20");
        copy.ai.save_subscription(TRIPO, None);
        assert_eq!(copy.ai.expiry(TRIPO), None);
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

    #[test]
    fn settings_survive_roundtrip_and_do_not_alias_codex_accounts() {
        use crate::config::{Config, Seat};
        assert_eq!(account("agy-Gemini"), account("agy-Claude/GPT"));
        let mut cfg = Config::default();
        assert_eq!(cfg.ai.tripo, Seat::Hidden);
        cfg.ai.tripo = Seat::Bar;
        cfg.ai.expires.insert("magpie-Codex-first".into(), "2027-03-31".into());
        cfg.ai.expires.insert("magpie-Codex-second".into(), "2027-04-20 13:00".into());
        let again: Config = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(cfg.ai, again.ai);
        assert_ne!(again.ai.expires[account("magpie-Codex-second")], again.ai.expires[account("magpie-Codex-first")]);
    }
}
