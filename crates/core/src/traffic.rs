//! Network usage kept on this computer, by adapter and local day.
use crate::date::Date;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const RETAIN_DAYS: i64 = 30;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrafficDay {
    pub date: Date,
    pub down: u64,
    pub up: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrafficHistory {
    adapters: BTreeMap<String, Vec<TrafficDay>>,
}

impl TrafficHistory {
    /// Add byte-counter deltas to the selected adapter's local-day total.
    pub fn record(&mut self, adapter: &str, date: Date, down: u64, up: u64) {
        let days = self.adapters.entry(adapter.to_owned()).or_default();
        if let Some(day) = days.iter_mut().find(|day| day.date == date) {
            day.down = day.down.saturating_add(down);
            day.up = day.up.saturating_add(up);
        } else {
            days.push(TrafficDay { date, down, up });
            days.sort_by_key(|day| day.date);
        }
        let latest = days.iter().map(|day| day.date).max().unwrap_or(date);
        let first = latest.add(-(RETAIN_DAYS - 1));
        days.retain(|day| day.date >= first);
    }

    pub fn day(&self, adapter: &str, date: Date) -> TrafficDay {
        self.adapters.get(adapter).and_then(|days| days.iter().find(|day| day.date == date)).cloned().unwrap_or(TrafficDay { date, ..Default::default() })
    }

    /// The most recent seven local days, oldest first, including days with no traffic.
    pub fn week(&self, adapter: &str, date: Date) -> Vec<TrafficDay> {
        (0..7).rev().map(|days_ago| self.day(adapter, date.add(-days_ago))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(day: u8) -> Date {
        Date::new(2026, 12, day)
    }

    #[test]
    fn records_totals_separately_per_adapter_and_day() {
        let mut history = TrafficHistory::default();
        history.record("wifi", date(28), 100, 25);
        history.record("wifi", date(28), 50, 5);
        history.record("ethernet", date(28), 7, 3);
        history.record("wifi", date(29), 20, 10);

        assert_eq!(history.day("wifi", date(28)), TrafficDay { date: date(28), down: 150, up: 30 });
        assert_eq!(history.day("ethernet", date(28)), TrafficDay { date: date(28), down: 7, up: 3 });
        assert_eq!(history.day("wifi", date(29)), TrafficDay { date: date(29), down: 20, up: 10 });
    }

    #[test]
    fn week_fills_missing_days_and_keeps_chronological_order() {
        let mut history = TrafficHistory::default();
        history.record("wifi", date(28), 100, 25);

        let week = history.week("wifi", date(29));
        assert_eq!(week.len(), 7);
        assert_eq!(week[5], TrafficDay { date: date(28), down: 100, up: 25 });
        assert_eq!(week[6], TrafficDay { date: date(29), down: 0, up: 0 });
    }

    #[test]
    fn retains_thirty_days() {
        let mut history = TrafficHistory::default();
        let start = Date::new(2026, 1, 1);
        for offset in 0..31 {
            let day = start.add(offset);
            history.record("wifi", day, 1, 1);
        }

        assert_eq!(history.adapters["wifi"].len(), 30);
        assert_eq!(history.adapters["wifi"][0].date, start.add(1));
    }

    #[test]
    fn history_survives_serialization() {
        let mut history = TrafficHistory::default();
        history.record("wifi", date(28), 100, 25);

        let saved = serde_json::to_string(&history).unwrap();
        let loaded: TrafficHistory = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded, history);
    }
}
