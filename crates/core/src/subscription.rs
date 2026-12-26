//! Manually entered subscription dates use local calendar time, unlike quota reset timestamps.
use crate::date::{span, Date};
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

#[cfg(test)]
mod tests {
    use super::*;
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
