//! Observed quota percentages for the active billing windows, in UTC.
use super::{Plan, Window};
use crate::date::DAY;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Deserialize, Serialize)]
pub struct History {
    series: BTreeMap<u64, Series>,
}

#[derive(Default, Deserialize, Serialize)]
struct Series {
    reset: i64,
    // Keep the boundary even when the next refresh omits the reset, including across restarts.
    #[serde(default)]
    last_reset: i64,
    points: Vec<(i64, f32)>,
}

impl Series {
    fn start(&self, w: &Window, now: i64, reset: i64) -> i64 {
        let reset = if reset > 0 { reset } else { self.reset };
        let mut from = start_at(w, now, reset);
        // Keep a first observation accepted just before a rounded reset boundary.
        // Never extend a new period to include readings with no matching deadline.
        if self.reset > 0 && self.reset.abs_diff(reset) < 60 {
            if let Some(&(first, _)) = self.points.first() {
                from = include_rounded(w, reset, from, first);
            }
        }
        from.max(self.last_reset)
    }
}

// Custom IDs can be full URLs or file paths. Never write those into the history.
fn id(account: &str, window: &Window, sign_in: Option<i64>) -> u64 {
    // Fixed FNV-1a, as in the shell's cache. The key must survive compiler upgrades.
    let login = if account == "codex" { sign_in.unwrap_or_default() } else { 0 };
    let key = format!("{}:{account}/{}/{login}", account.len(), window.key());
    key.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

fn start_at(w: &Window, now: i64, reset: i64) -> i64 {
    let length = if w.length > 0 { w.length } else { DAY };
    let from = if reset > now && (w.length > 0 || reset - now <= length) {
        // The server may round a fresh reset up. Do not look back a full period.
        (reset - length).min(now)
    } else {
        now - length
    };
    from.max(now - 32 * DAY)
}

// Only the live source with a matching deadline can establish an early first
// reading. A known previous reset remains a hard lower bound.
fn include_rounded(w: &Window, reset: i64, from: i64, seen: i64) -> i64 {
    if w.length > 0 && (1..=60).contains(&(reset - w.length - seen)) {
        from.min(seen)
    } else {
        from
    }
}

/// Duration of the close-up on a plan with only a weekly quota.
pub const RECENT: i64 = 5 * 3600;

/// Horizontal extent of a usage graph. Times are UTC seconds; local time is
/// only used for the labels, including across daylight saving changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeline {
    pub start: i64,
    pub end: i64,
    pub break_at: Option<i64>,
}

impl Timeline {
    pub fn new(w: &Window, now: i64, first: i64, last: i64, recent: bool) -> Self {
        if w.resets_at <= now {
            // With no announced reset the only bounds we know are the observations.
            return Self { start: first, end: last, break_at: None };
        }
        let end = w.resets_at;
        let mut start = if w.length > 0 && end - w.length <= first { end - w.length } else { first };
        if recent {
            start = start.max(now - RECENT);
        }
        // Keep the five-hour close-up readable when days remain. Only the empty
        // future can be shortened, and the view marks the break explicitly.
        let break_at = (recent && now > start && end - now > (now - start) / 2).then_some(now);
        Self { start, end, break_at }
    }

    /// UTC positions for axis labels and whether to show seconds.
    pub fn ticks(self, h24: bool, local: impl Fn(i64) -> i64) -> impl Iterator<Item = (i64, bool)> {
        let span = self.end - self.start;
        // A newly reset week can have only seconds of history before the axis break.
        let precise = self.break_at.unwrap_or(self.end) - self.start < 240;
        let ticks = match self.break_at {
            Some(_) if precise => 2,
            Some(_) => 3,
            None if precise => 1,
            // Hourly labels would repeat when the local clock goes back.
            None if span == RECENT && h24 && local(self.end) - local(self.start) >= span => 5,
            None if (DAY..3 * DAY).contains(&span) => 2,
            None => 3,
        };
        // Compare at the displayed precision. Keep the reset label even when the
        // repeated hour would put a middle label at or past the right edge.
        let unit = if precise {
            1
        } else if self.break_at.is_none() && span >= 3 * DAY {
            DAY
        } else {
            60
        };
        let end = local(self.end).div_euclid(unit);
        let mut previous = None;
        (0..=ticks).filter_map(move |i| {
            let at = match self.break_at {
                Some(t) if i < ticks => self.start + (t - self.start) * i / (ticks - 1),
                _ => self.start + span * i / ticks,
            };
            if i < ticks {
                let label = local(at).div_euclid(unit);
                if label >= end || previous.is_some_and(|prev| prev >= label) {
                    return None;
                }
                previous = Some(label);
            }
            Some((at, precise && (self.break_at.is_none() || i < ticks)))
        })
    }

    pub fn fraction(self, at: i64) -> f32 {
        let part = |from: i64, to: i64| ((at - from) as f32 / (to - from) as f32).clamp(0., 1.);
        match self.break_at {
            Some(t) if at <= t => part(self.start, t) * (2. / 3.),
            Some(t) => (2. + part(t, self.end)) / 3.,
            None if self.start == self.end => 1.,
            None => part(self.start, self.end),
        }
    }
}

impl History {
    /// Recover a missing deadline for this chart only. A late refresh must not
    /// replace the deadline for a fresher reading from the same account.
    pub fn deadline(&self, plan: &Plan, w: &Window, sign_in: Option<i64>, now: i64) -> i64 {
        let Some(s) = self.series.get(&id(&plan.id, w, sign_in)) else { return w.resets_at };
        let stale = plan.seen > 0 && s.points.last().is_some_and(|p| p.0 > plan.seen);
        if stale || (w.resets_at == 0 && s.reset > now) {
            s.reset
        } else {
            w.resets_at
        }
    }

    /// Record the observations from one refresh.
    /// No interpolated or future values are stored.
    pub fn record(&mut self, now: i64, current: &[Plan], sign_in: Option<i64>) -> bool {
        let mut changed = false;
        self.series.retain(|_, s| {
            if s.reset > 0 && s.reset <= now {
                s.last_reset = s.reset;
                s.reset = 0;
                s.points.clear();
                changed = true;
            }
            let cutoff = now - 32 * DAY;
            let expired = s.points.partition_point(|p| p.0 < cutoff);
            if expired > 0 {
                s.points.drain(..expired);
                changed = true;
            }
            let keep = (s.last_reset > 0 && s.last_reset >= cutoff) || !s.points.is_empty();
            changed |= !keep;
            keep
        });
        for plan in current {
            let seen = if plan.seen > 0 { plan.seen.min(now) } else { now };
            for w in &plan.windows {
                let key = id(&plan.id, w, sign_in);
                let latest = self.series.get(&key).and_then(|s| s.points.last()).map_or(seen, |p| p.0.max(seen));
                if (w.resets_at > 0 && w.resets_at < now - 32 * DAY) || (w.resets_at == 0 && latest <= start_at(w, now, 0)) {
                    continue;
                }
                let s = self.series.entry(key).or_default();
                if w.resets_at > 0 && w.resets_at <= now {
                    // Smooth may have been closed for the entire previous period.
                    if s.reset == 0 && w.resets_at > s.last_reset {
                        s.last_reset = w.resets_at;
                        s.points.retain(|p| p.0 >= w.resets_at);
                        changed = true;
                    }
                    continue;
                }
                // A late response cannot replace a newer point or deadline, but it can
                // still supply a missing deadline.
                if latest < s.last_reset {
                    continue;
                }
                let stale = seen < latest;
                let reset = if stale && (s.reset > 0 || w.resets_at <= latest || seen < s.last_reset) { s.reset } else { w.resets_at };
                let mut from = s.start(w, now, reset);
                if !stale && reset > now {
                    from = include_rounded(w, reset, from, seen);
                }
                if reset > 0 && s.reset != reset {
                    if s.reset > 0 && s.reset.abs_diff(reset) >= 60 {
                        s.points.clear();
                    }
                    s.reset = reset;
                    changed = true;
                }
                let keep = s.points.partition_point(|p| p.0 < from);
                if keep > 0 {
                    s.points.drain(..keep);
                    changed = true;
                }
                let valid = |time: i64, used: f32| (from..=now).contains(&time) && used.is_finite();
                if !stale && valid(seen, w.used) {
                    changed |= append(&mut s.points, seen, w.used.clamp(0., 100.), w.length);
                }
            }
        }
        changed
    }

    pub fn points(&self, plan: &Plan, window: &Window, sign_in: Option<i64>, now: i64) -> &[(i64, f32)] {
        if window.resets_at > 0 && window.resets_at <= now {
            return &[];
        }
        let Some(s) = self.series.get(&id(&plan.id, window, sign_in)) else { return &[] };
        if s.reset > 0 && (s.reset <= now || (window.resets_at > 0 && s.reset.abs_diff(window.resets_at) >= 60)) {
            return &[];
        }
        let from = s.start(window, now, window.resets_at);
        let lo = s.points.partition_point(|p| p.0 < from);
        let hi = s.points.partition_point(|p| p.0 <= now);
        s.points.get(lo..hi).unwrap_or_default()
    }
}

// Preserve the first and last reading. Keep regular hover targets across flat
// stretches, and finer detail while usage changes.
fn append(points: &mut Vec<(i64, f32)>, at: i64, used: f32, length: i64) -> bool {
    let step = (length / 2048).max(10);
    let flat_step = (length / 672).max(300);
    if let Some(&(last, value)) = points.last() {
        if at < last || (at == last && value == used) {
            return false;
        }
        let flat = points.len() > 1 && value == used && points[points.len() - 2].1 == used && last / flat_step == at / flat_step;
        if at == last || flat || (points.len() > 1 && last / step == at / step) {
            points.pop();
        }
    }
    points.push((at, used));
    true
}

/// Lower bound and span, in percentage points. A partial week's readings can be
/// close together near 100%. Keep rounded axis labels and at least 20 points
/// of context in that case, without cropping any observed value.
pub fn scale(points: &[(i64, f32)]) -> (f32, f32) {
    let (min, max) = points.iter().fold((100_f32, 0_f32), |(lo, hi), &(_, v)| (lo.min(v), hi.max(v)));
    if max <= 10. {
        return (0., 10.);
    }
    for span in [20., 40.] {
        let step = span / 4.;
        let first = ((max - span) / step).ceil().max(0.);
        let last = (min / step).floor().min((100. - span) / step);
        if first <= last {
            let middle = ((min + max - span) / (2. * step)).round();
            return (middle.clamp(first, last) * step, span);
        }
    }
    (0., 100.)
}

pub fn nearest(points: &[(i64, f32)], time: i64) -> Option<(i64, f32)> {
    let i = points.partition_point(|p| p.0 < time);
    points[i.saturating_sub(1)..(i + 1).min(points.len())].iter().copied().min_by_key(|p| p.0.abs_diff(time))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan(id: &str, t: i64, used: f32, reset: i64) -> Plan {
        Plan { id: id.into(), seen: t, windows: vec![Window { length: 18000, used, resets_at: reset, label: String::new(), worth: None }], ..Default::default() }
    }
    #[test]
    fn the_time_axis_is_fixed_until_reset_even_with_partial_history() {
        let w = &plan("a", 22000, 50., 38000).windows[0];
        let axis = Timeline::new(w, 22000, 21000, 22000, false);
        assert_eq!((axis.start, axis.end), (20000, 38000));
        assert_eq!(axis.fraction(20000), 0.);
        assert_eq!(axis.fraction(29000), 0.5);
        assert_eq!(axis.fraction(38000), 1.);
        assert_eq!(axis, Timeline::new(w, 37000, 21000, 36000, false));
        assert_eq!(axis, Timeline::new(w, 22000, 22000, 22000, false));
        assert!(axis.fraction(22000) < 0.12);
    }
    #[test]
    fn a_week_ends_at_reset_even_when_zoomed_in_on_recent_usage() {
        let w = Window { label: String::new(), used: 50., length: 7 * DAY, resets_at: 10 * DAY, worth: None };
        let now = 4 * DAY;
        let full = Timeline::new(&w, now, now - 3600, now, false);
        assert_eq!(full.start, 3 * DAY);
        assert_eq!(full.fraction(now), 1. / 7.);
        let zoom = Timeline::new(&w, now, now - 3600, now, true);
        assert_eq!(zoom.start, now - 18000);
        assert_eq!(zoom.break_at, Some(now));
        assert_eq!(zoom.fraction(now), 2. / 3.);
        assert_eq!(zoom.fraction(w.resets_at), 1.);
        let near = Timeline::new(&w, w.resets_at - 3600, w.resets_at - 7200, w.resets_at - 3600, true);
        assert_eq!(near.break_at, None);
        assert_eq!(near.fraction(w.resets_at - 3600), 5. / 6.);
    }
    #[test]
    fn a_fresh_week_uses_distinct_labels_in_the_close_up() {
        for elapsed in [1, 34, 59, 120, 239, 240, 18000] {
            let axis = Timeline { start: 0, end: 7 * DAY, break_at: Some(elapsed) };
            let ticks: Vec<_> = axis.ticks(false, |t| t).collect();
            let labels: Vec<_> = ticks.iter().map(|&(t, precise)| if precise { t } else { t / 60 * 60 }).collect();
            assert!(labels.windows(2).all(|pair| pair[0] < pair[1]), "{elapsed}s: {labels:?}");
            assert_eq!(ticks[ticks.len() - 2].0, elapsed);
            assert_eq!(ticks.last().unwrap().0, axis.end);
        }
    }
    #[test]
    fn session_ticks_do_not_repeat_the_hour_when_clocks_go_back() {
        let axis = Timeline { start: 0, end: RECENT, break_at: None };
        assert_eq!(axis.ticks(true, |t| t).count(), 6);
        for shift in [-3600, 3600] {
            let local = |t| if t < 7200 { t } else { t + shift };
            let times: Vec<_> = axis.ticks(true, local).map(|(t, _)| local(t)).collect();
            assert!(times.windows(2).all(|pair| pair[0] < pair[1]), "{times:?}");
            assert_eq!(times.last(), Some(&local(RECENT)));
        }
    }
    #[test]
    fn an_unknown_reset_or_length_does_not_invent_a_period() {
        let mut w = plan("a", 22000, 50., 0).windows.remove(0);
        let axis = Timeline::new(&w, 22000, 21000, 21900, false);
        assert_eq!((axis.start, axis.end), (21000, 21900));
        assert_eq!(Timeline::new(&w, 22000, 21900, 21900, false).fraction(21900), 1.);
        w.resets_at = 25000;
        w.length = 0;
        let axis = Timeline::new(&w, 22000, 21000, 21900, false);
        assert_eq!((axis.start, axis.end), (21000, 25000));
    }
    #[test]
    fn axes_keep_every_percentage_and_make_partial_weeks_readable() {
        assert_eq!(scale(&[(0, 75.), (1, 81.)]), (70., 20.));
        assert_eq!(scale(&[(0, 100.), (1, 100.)]), (80., 20.));
        assert_eq!(scale(&[(0, 0.), (1, 8.)]), (0., 10.));
        for lo in 0..=100 {
            for hi in lo..=100 {
                let (min, range) = scale(&[(0, hi as f32), (1, lo as f32)]);
                assert!(min >= 0. && min <= lo as f32 && min + range >= hi as f32 && min + range <= 100.);
            }
        }
    }
    #[test]
    fn only_observed_points_in_this_period_and_account() {
        let mut h = History::default();
        let id = "https://example.test/limits?account=demo";
        // The last sample belongs to the preceding window, even one second before reset.
        h.record(19999, &[plan(id, 19999, 99., 20000)], None);
        for (t, used) in [(20600, 20.), (21000, 40.), (22000, 50.)] {
            h.record(t, &[plan(id, t, used, 38000), plan("other", t, 3., 38000)], None);
        }
        let p = plan(id, 22000, 50., 38000);
        assert!(!h.record(22000, std::slice::from_ref(&p), None));
        let saved = serde_json::to_string(&h).unwrap();
        assert!(!saved.contains("example.test"));
        let h: History = serde_json::from_str(&saved).unwrap();
        let pts = h.points(&p, &p.windows[0], None, 22000);
        assert_eq!(pts, [(20600, 20.), (21000, 40.), (22000, 50.)]);
        assert_eq!(nearest(pts, 20999), Some((21000, 40.)));
        assert_eq!(nearest(&[], 1), None);
        assert!(h.points(&p, &p.windows[0], None, 38000).is_empty());
    }
    #[test]
    fn stored_keys_are_stable_across_builds() {
        let p = plan("codex", 22000, 50., 38000);
        assert_eq!(id(&p.id, &p.windows[0], Some(42)), 0xd5c1_46c7_65c8_a457);
    }
    #[test]
    fn a_new_reset_or_login_never_inherits_a_curve() {
        let mut h = History::default();
        let p = plan("codex", 22000, 50., 38000);
        h.record(22000, std::slice::from_ref(&p), Some(12));
        assert!(h.points(&p, &p.windows[0], Some(13), 22000).is_empty());
        let next = plan("codex", 23000, 4., 39000);
        h.record(23000, std::slice::from_ref(&next), Some(12));
        assert_eq!(h.points(&next, &next.windows[0], Some(12), 23000), [(23000, 4.)]);
    }
    #[test]
    fn a_delayed_refresh_cannot_erase_an_accepted_reset() {
        let mut h = History::default();
        let latest = plan("a", 23000, 4., 39000);
        let old = plan("a", 22000, 91., 38000);
        h.record(22000, std::slice::from_ref(&old), None);
        h.record(23000, std::slice::from_ref(&latest), None);
        h.record(23010, std::slice::from_ref(&old), None);
        assert_eq!(h.points(&latest, &latest.windows[0], None, 23010), [(23000, 4.)]);
        assert!(h.points(&old, &old.windows[0], None, 23010).is_empty());
    }
    #[test]
    fn after_restart_a_stale_source_cannot_move_the_graph_back() {
        let mut h = History::default();
        h.record(23000, &[plan("a", 23000, 4., 39000)], None);
        let mut h: History = serde_json::from_slice(&serde_json::to_vec(&h).unwrap()).unwrap();
        let stale = plan("a", 22000, 91., 38000);
        assert!(!h.record(23010, std::slice::from_ref(&stale), None));
        let mut selected = stale.windows[0].clone();
        selected.resets_at = h.deadline(&stale, &selected, None, 23010);
        assert_eq!(selected.resets_at, 39000);
        assert_eq!(h.points(&stale, &selected, None, 23010), [(23000, 4.)]);
    }
    #[test]
    fn even_a_first_read_after_expiry_rules_out_older_readings() {
        let mut h = History::default();
        h.record(38000, &[plan("a", 37000, 99., 38000)], None);
        let next = plan("a", 38100, 2., 0);
        h.record(38100, std::slice::from_ref(&next), None);
        assert_eq!(h.points(&next, &next.windows[0], None, 38100), [(38100, 2.)]);
        h.record(38100 + 33 * DAY, &[], None);
        assert!(h.series.is_empty());
    }
    #[test]
    fn an_omitted_reset_does_not_widen_a_known_active_period() {
        let mut h = History::default();
        h.record(22000, &[plan("a", 22000, 50., 38000)], None);
        let missing = plan("a", 23000, 53., 0);
        h.record(23000, std::slice::from_ref(&missing), None);
        assert_eq!(h.points(&missing, &missing.windows[0], None, 23000), [(22000, 50.), (23000, 53.)]);
    }
    #[test]
    fn lost_reset_metadata_cannot_bring_the_previous_period_back() {
        let mut h = History::default();
        let old = plan("a", 37000, 99., 38000);
        h.record(37000, std::slice::from_ref(&old), None);
        let missing = plan("a", 37000, 99., 0);
        h.record(38100, std::slice::from_ref(&missing), None);
        assert!(h.points(&missing, &missing.windows[0], None, 38100).is_empty());
        let mut h: History = serde_json::from_slice(&serde_json::to_vec(&h).unwrap()).unwrap();
        let next = plan("a", 38300, 2., 0);
        h.record(38300, std::slice::from_ref(&next), None);
        assert_eq!(h.points(&next, &next.windows[0], None, 38300), [(38300, 2.)]);
    }
    #[test]
    fn a_missing_deadline_is_only_restored_for_the_same_login_and_window() {
        let mut h = History::default();
        h.record(22000, &[plan("codex", 22000, 50., 38000)], Some(11));
        let p = plan("codex", 23000, 60., 0);
        let weekly = Window { length: 7 * DAY, ..p.windows[0].clone() };
        assert_eq!(h.deadline(&p, &p.windows[0], Some(12), 23000), 0);
        assert_eq!(h.deadline(&p, &p.windows[0], Some(11), 23000), 38000);
        assert_eq!(h.deadline(&p, &weekly, Some(11), 23000), 0);
        assert_eq!(h.deadline(&p, &p.windows[0], Some(11), 38000), 0);
    }
    #[test]
    fn old_sources_without_a_deadline_do_not_trigger_writes_on_every_refresh() {
        let mut h = History::default();
        let expired = plan("claude", 19000, 0., 0);
        h.record(39000, std::slice::from_ref(&expired), None);
        assert!(!h.record(39030, &[expired], None));
    }
    #[test]
    fn an_older_source_can_supply_a_missing_reset_without_replacing_newer_usage() {
        let mut h = History::default();
        let latest = plan("a", 22000, 50., 0);
        h.record(22000, std::slice::from_ref(&latest), None);
        h.record(23000, &[plan("a", 21000, 40., 38000)], None);
        assert_eq!(h.deadline(&latest, &latest.windows[0], None, 23000), 38000);
        assert_eq!(h.points(&latest, &latest.windows[0], None, 23000), [(22000, 50.)]);
    }
    #[test]
    fn clock_rounding_keeps_the_first_point() {
        for skew in [1, 15, 59, 60] {
            let mut h = History::default();
            let current = [plan("claude", 100000, 2., 118000 + skew)];
            let w = &current[0].windows[0];
            h.record(100000, &current, None);
            assert_eq!(h.points(&current[0], w, None, 100000), [(100000, 2.)]);
            let mut h: History = serde_json::from_slice(&serde_json::to_vec(&h).unwrap()).unwrap();
            h.record(100000 + skew + 5, &current, None);
            assert_eq!(h.points(&current[0], w, None, 100000 + skew + 5), [(100000, 2.)]);
            let next = [plan("claude", 100180, 5., w.resets_at)];
            h.record(100180, &next, None);
            assert_eq!(h.points(&current[0], w, None, 100180), [(100000, 2.), (100180, 5.)]);
        }
    }
    #[test]
    fn rounding_stops_at_one_minute_and_never_crosses_a_known_reset() {
        let mut h = History::default();
        let p = plan("a", 19939, 98., 38000);
        h.record(19939, std::slice::from_ref(&p), None);
        let fresh = plan("a", 20100, 1., 38000);
        h.record(20100, std::slice::from_ref(&fresh), None);
        assert_eq!(h.points(&fresh, &fresh.windows[0], None, 20100), [(20100, 1.)]);
        let mut h = History::default();
        h.record(19990, &[plan("a", 19990, 99., 20000)], None);
        h.record(20001, &[plan("a", 19999, 99., 38000)], None);
        h.record(20100, std::slice::from_ref(&fresh), None);
        assert_eq!(h.points(&fresh, &fresh.windows[0], None, 20100), [(20100, 1.)]);
    }
    #[test]
    fn a_rounded_period_still_accepts_a_reading_after_the_first_poll_delay() {
        let mut h = History::default();
        let fresh = [plan("claude", 100000, 2., 118015)];
        for now in [100005, 100020, 101000] {
            h.record(now, &fresh, None);
            assert_eq!(h.points(&fresh[0], &fresh[0].windows[0], None, now), [(100000, 2.)]);
        }
    }
    #[test]
    fn longer_quotas_keep_the_last_month_of_readings() {
        let mut h = History::default();
        let mut p = plan("a", 10 * DAY, 10., 90 * DAY);
        p.windows[0].length = 90 * DAY;
        h.record(10 * DAY, std::slice::from_ref(&p), None);
        p.seen += DAY;
        h.record(11 * DAY, std::slice::from_ref(&p), None);
        assert_eq!(h.points(&p, &p.windows[0], None, 11 * DAY).len(), 2);
        h.record(43 * DAY, &[], None);
        assert_eq!(h.series.values().next().unwrap().points, [(11 * DAY, 10.)]);
        h.record(44 * DAY, &[], None);
        assert!(h.series.is_empty());
    }
    #[test]
    fn a_deadline_from_before_the_last_reset_cannot_fill_a_new_session() {
        let mut h = History::default();
        h.record(37000, &[plan("a", 37000, 98., 38000)], None);
        let fresh = plan("a", 38200, 2., 0);
        h.record(38200, std::slice::from_ref(&fresh), None);
        h.record(38300, &[plan("a", 37900, 99., 39000)], None);
        assert_eq!(h.deadline(&fresh, &fresh.windows[0], None, 38300), 0);
        assert_eq!(h.points(&fresh, &fresh.windows[0], None, 38300), [(38200, 2.)]);
    }
    #[test]
    fn fall_back_labels_stay_ordered_for_short_sessions_zoom_and_partial_weeks() {
        for (span, break_at) in [(10800, None), (7200, None), (7 * DAY, Some(7200)), (3 * DAY, None)] {
            let axis = Timeline { start: 0, end: span, break_at };
            let local = |t| t + 900 - if t >= 3600 { 3600 } else { 0 };
            for h24 in [true, false] {
                let times: Vec<_> = axis.ticks(h24, local).map(|(t, _)| t).collect();
                assert_eq!(times.last(), Some(&axis.end));
                let unit = if span == 3 * DAY { DAY } else { 60 };
                let labels: Vec<_> = times.iter().map(|&t| local(t).div_euclid(unit)).collect();
                assert!(labels.windows(2).all(|p| p[0] < p[1]), "{axis:?}: {labels:?}");
                assert!(labels.len() >= 2);
            }
        }
    }
    #[test]
    fn a_flat_period_keeps_its_endpoints_and_ignores_stale_data() {
        let mut h = History::default();
        for t in 100..500 {
            h.record(t, &[plan("a", t, 8., 0)], None);
        }
        let p = plan("a", 490, 7., 0);
        h.record(500, std::slice::from_ref(&p), None);
        assert_eq!(h.points(&p, &p.windows[0], None, 500), [(100, 8.), (299, 8.), (499, 8.)]);
    }
}
