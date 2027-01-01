//! What programs answer when they are asked for their limits.
use super::{length, moment, num, percentage, secs, Money, Plan, Window};
use crate::date::DAY;
use serde_json::Value;
use std::path::{Path, PathBuf};

const MONTH: i64 = 30 * DAY;

/// Where the last direct answer for an account (`"claude"` or `"codex"`) is kept across restarts.
fn asked_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("asked-{id}.json"))
}
fn valid_money(m: &Money) -> bool {
    m.amount.is_finite() && m.amount.abs() < 1e10
}
fn valid_asked(plan: &Plan, id: &str) -> bool {
    plan.id == id
        && plan.seen > 0
        && (!plan.windows.is_empty() || plan.balance.is_some())
        && plan.balance.as_ref().is_none_or(valid_money)
        && plan.windows.iter().all(|w| w.used.is_finite() && (0.0..=100.0).contains(&w.used) && w.resets_at >= 0 && w.length >= 0 && w.worth.as_ref().is_none_or(valid_money))
}
/// Reads the last saved direct reading for `id`, preserving its original `seen` timestamp.
/// Returns `None` if missing, unreadable, or malformed.
pub fn load_asked(dir: &Path, id: &str) -> Option<Plan> {
    let text = std::fs::read_to_string(asked_file(dir, id)).ok()?;
    let plan: Plan = serde_json::from_str(&text).ok()?;
    valid_asked(&plan, id).then_some(plan)
}
/// Persists a direct reading atomically with its original timestamp; holds only limits, no credentials.
pub fn save_asked(dir: &Path, plan: &Plan) -> std::io::Result<()> {
    if !valid_asked(plan, &plan.id) {
        return Ok(());
    }
    crate::store::save(&asked_file(dir, &plan.id), plan)
}
/// Removes any cached direct reading for `id` (e.g. when disabled or after an account switch).
pub fn remove_asked(dir: &Path, id: &str) {
    let _ = std::fs::remove_file(asked_file(dir, id));
}

/// What came of asking.
#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Limits(Plan),
    /// An answer, but with no limits: not signed in with a plan, or too old to give them in this form.
    Nothing,
    /// The question was taken for a conversation, which counts towards the limits. Never ask again.
    Spent,
}
fn report(id: &str, name: &str, windows: Vec<Window>, seen: i64) -> Report {
    match windows.is_empty() {
        true => Report::Nothing,
        false => Report::Limits(Plan { id: id.into(), name: name.into(), maker: name.into(), windows, seen, ..Default::default() }),
    }
}

/// The answer of Claude Code to `/usage`, one JSON object per line. It may have been cut off.
pub fn claude_report(jsonl: &str, seen: i64) -> Report {
    let lines: Vec<Value> = jsonl.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let spent = |v: &Value| {
        let more = |p: &str| v.pointer(p).and_then(Value::as_f64).is_some_and(|n| n > 0.0);
        more("/num_turns") || more("/total_cost_usd") || more("/message/usage/output_tokens")
    };
    if lines.iter().any(spent) {
        return Report::Spent;
    }
    let row = |l: &Value| {
        let label = match l.get("scope").filter(|s| !s.is_null()) {
            None => "",
            // Of a limit on something it does not name, nobody could tell that it is not on everything.
            Some(s) => ["/model/display_name", "/surface/display_name"].iter().find_map(|p| s.pointer(p)?.as_str()).filter(|n| !n.is_empty())?,
        };
        Some(Window {
            label: label.into(),
            used: percentage(l, &["percent"])?.clamp(0.0, 100.0),
            resets_at: l.get("resets_at").and_then(moment).unwrap_or(0),
            length: match l.get("group").and_then(Value::as_str) {
                Some("session") => 5 * 3600,
                Some("weekly") => 7 * DAY,
                Some("monthly") => MONTH,
                _ => 0,
            },
            worth: None,
        })
    };
    let limits = lines.iter().rev().find_map(|v| v.pointer("/usage_report/rate_limits"));
    let mut windows: Vec<_> = limits.and_then(|l| l.get("limits")?.as_array()).into_iter().flatten().filter_map(row).collect();
    if windows.is_empty() {
        windows.extend(limits.and_then(|l| allowance(l.get("extra_usage")?)));
    }
    report("claude", "Claude", windows, seen)
}
/// A seat of Claude Enterprise can have no limits over time, only an amount of money for the month, in cents. When that starts over is not said.
fn allowance(v: &Value) -> Option<Window> {
    if v.get("is_enabled")?.as_bool() != Some(true) {
        return None;
    }
    let most = num(v, &["monthly_limit"]).filter(|m| *m > 0.0);
    let used = most.and_then(|m| Some(num(v, &["used_credits"])? / m * 100.0)).or_else(|| num(v, &["utilization"]))?;
    let worth = most.zip(v.get("currency").and_then(Value::as_str)).and_then(|(m, c)| Money::new(m / 100.0, c));
    Some(Window { used: used.clamp(0.0, 100.0) as f32, length: MONTH, worth, ..Default::default() })
}

/// The answer of the server in Codex to `account/rateLimits/read`.
pub fn codex_report(answer: &Value, seen: i64) -> Report {
    // Limits of a single model have names of their own.
    let plan = |l: &&Value| l.get("limitId").and_then(Value::as_str).is_none_or(|id| id.is_empty() || id == "codex");
    let Some(limits) = [answer.pointer("/rateLimitsByLimitId/codex"), answer.get("rateLimits")].into_iter().flatten().filter(|l| l.is_object()).find(plan) else { return Report::Nothing };
    let window = |k: &str, usual: i64| {
        let w = limits.get(k)?;
        Some(Window {
            used: percentage(w, &["usedPercent"])?.clamp(0.0, 100.0),
            resets_at: num(w, &["resetsAt"]).map_or(0, secs),
            length: num(w, &["windowDurationMins"]).filter(|m| *m > 0.0).map_or(usual, |m| length(Some(m))),
            ..Default::default()
        })
    };
    let spending = || {
        let l = limits.get("individualLimit")?;
        // The most can also be the word `unlimited`, and then there is no share.
        let most = num(l, &["limit"])?;
        let used = if most > 0.0 { num(l, &["used"])? / most * 100.0 } else { 100.0 };
        let unit = if l.get("unit").and_then(Value::as_str) == Some("usd") { "USD" } else { "credits" };
        Some(Window { used: used.clamp(0.0, 100.0) as f32, resets_at: num(l, &["resetsAt"]).map_or(0, secs), length: MONTH, worth: Money::new(most, unit), ..Default::default() })
    };
    let windows = [window("primary", 5 * 3600), window("secondary", 7 * DAY), spending()];
    report("codex", "Codex", windows.into_iter().flatten().collect(), seen)
}

#[cfg(test)]
mod tests {
    use super::super::merge;
    use super::*;

    fn win(used: f32, resets_at: i64, length: i64) -> Window {
        Window { used, resets_at, length, ..Default::default() }
    }
    /// One object is one line; here they are broken up to be read.
    fn told() -> String {
        r#"{"type":"system","subtype":"init"}
{"type":"assistant","message":{"model":"<synthetic>","usage":{"input_tokens":0,"output_tokens":0}},"usage_report":{"rate_limits":{"limits":[
{"kind":"session","group":"session","percent":32,"resets_at":"1970-01-02T04:30:00+00:00","scope":null},
{"kind":"weekly_all","group":"weekly","percent":41.5,"resets_at":"1970-01-05T07:00:00+00:00","scope":null},
{"kind":"weekly_scoped","group":"weekly","percent":7,"resets_at":null,"scope":{"model":{"id":null,"display_name":"Opus"},"surface":null}},
{"kind":"weekly_scoped","group":"weekly","percent":99,"resets_at":null,"scope":{"model":null}},
{"kind":"new","percent":null}],"extra_usage":{"is_enabled":true,"utilization":50}}}}
{"type":"result","subtype":"success","num_turns":0,"total_cost_usd":0,"result":"Current session: 32% used"}"#
            .replace("[\n", "[")
            .replace(",\n", ",")
    }
    #[test]
    fn reads_what_claude_code_reports() {
        let Report::Limits(p) = claude_report(&told(), 9) else { panic!() };
        assert_eq!((p.id.as_str(), p.maker.as_str(), p.seen), ("claude", "Claude", 9));
        assert_eq!(p.windows[..2], [win(32.0, DAY + 16200, 5 * 3600), win(41.5, 4 * DAY + 25200, 7 * DAY)]);
        assert_eq!((p.windows.len(), p.windows[2].label.as_str(), p.windows[2].used, p.windows[2].resets_at), (3, "Opus", 7.0, 0), "a limit on something without a name is left out");
        // It is the account the status line tells about, and the newer of the two counts.
        let line = super::super::claude(r#"{"rate_limits":{"five_hour":{"used_percentage":1,"resets_at":1}}}"#, 8).unwrap();
        assert_eq!(merge(vec![line, p.clone()]), [p]);
    }
    #[test]
    fn a_report_without_limits_is_nothing() {
        for t in ["", "error: unknown option", r#"{"type":"result","num_turns":0,"total_cost_usd":0}"#, r#"{"usage_report":{"rate_limits":null}}"#, r#"{"usage_report":{"rate_limits":{"limits":[]}}}"#]
        {
            assert_eq!(claude_report(t, 0), Report::Nothing, "{t}");
        }
    }
    #[test]
    fn notices_when_asking_was_not_free() {
        for (was, is) in [("\"num_turns\":0", "\"num_turns\":1"), ("0,\"result\"", "0.02,\"result\""), ("\"output_tokens\":0", "\"output_tokens\":3")] {
            assert!(told().contains(was));
            assert_eq!(claude_report(&told().replace(was, is), 0), Report::Spent, "{is}");
        }
        // Even if it was stopped before the end.
        assert_eq!(claude_report("{\"type\":\"assistant\",\"message\":{\"usage\":{\"output_tokens\":3}}}\n{\"type\":\"res", 0), Report::Spent);
    }
    #[test]
    fn a_seat_without_limits_over_time_has_money_for_the_month() {
        let of = |extra: &str| claude_report(&format!(r#"{{"usage_report":{{"rate_limits":{{"limits":[],"extra_usage":{extra}}}}}}}"#), 0);
        let on = r#"{"is_enabled":true,"monthly_limit":100000,"used_credits":25000,"utilization":25.0,"currency":"USD"}"#;
        let Report::Limits(p) = of(on) else { panic!() };
        assert_eq!(p.windows, [Window { worth: Money::new(1000.0, "USD"), ..win(25.0, 0, MONTH) }]);
        let Report::Limits(p) = of(r#"{"is_enabled":true,"utilization":104.2}"#) else { panic!() };
        assert_eq!(p.windows, [win(100.0, 0, MONTH)], "without the amounts only the share is known");
        for none in [&on.replace("true", "false"), r#"{"is_enabled":true,"monthly_limit":null,"utilization":null}"#, "null"] {
            assert_eq!(of(none), Report::Nothing, "{none}");
        }
    }
    #[test]
    fn reads_what_codex_answers() {
        let of = |t: &str| codex_report(&serde_json::from_str(t).unwrap(), 9);
        let limits =
            r#"{"limitId":"codex","primary":{"usedPercent":19,"windowDurationMins":300,"resetsAt":700},"secondary":{"usedPercent":3,"windowDurationMins":null,"resetsAt":null},"credits":null}"#;
        let model = r#"{"limitId":"codex_other","primary":{"usedPercent":99}}"#;
        let Report::Limits(p) = of(&format!(r#"{{"rateLimits":{model},"rateLimitsByLimitId":{{"codex":{limits},"codex_other":{model}}}}}"#)) else { panic!() };
        assert_eq!((p.id.as_str(), p.seen, &p.windows[..]), ("codex", 9, &[win(19.0, 700, 18000), win(3.0, 0, 7 * DAY)][..]));
        // Older versions only have the one.
        assert_eq!(of(&format!(r#"{{"rateLimits":{limits}}}"#)), Report::Limits(p));
        for none in ["null", "{}", r#"{"rateLimits":{"primary":null,"secondary":null}}"#, &format!(r#"{{"rateLimits":{model}}}"#)] {
            assert_eq!(of(none), Report::Nothing, "{none}");
        }
    }
    #[test]
    fn codex_can_have_a_limit_on_spending() {
        let of = |l: &str| codex_report(&serde_json::from_str(&format!(r#"{{"rateLimits":{{"primary":null,"individualLimit":{l}}}}}"#)).unwrap(), 0);
        let Report::Limits(p) = of(r#"{"unit":"usd","used":"12.50","limit":"50","remainingPercent":75,"resetsAt":900}"#) else { panic!() };
        assert_eq!(p.windows, [Window { worth: Money::new(50.0, "USD"), ..win(25.0, 900, MONTH) }]);
        assert_eq!(of(r#"{"unit":"usd","used":"12.50","limit":"unlimited","remainingPercent":100}"#), Report::Nothing);
        let Report::Limits(p) = of(r#"{"used":"1","limit":"0"}"#) else { panic!() };
        assert_eq!(p.windows[0].used, 100.0, "none at all is none left");
    }
    #[test]
    fn cached_direct_reading_round_trips_and_beats_older_session_data() {
        let dir = std::env::temp_dir().join(format!("smooth-asked-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let limits =
            r#"{"rateLimits":{"limitId":"codex","primary":{"usedPercent":16,"windowDurationMins":300,"resetsAt":5000},"secondary":{"usedPercent":3,"windowDurationMins":10080,"resetsAt":90000}}}"#;
        let Report::Limits(direct) = codex_report(&serde_json::from_str(limits).unwrap(), 2000) else { panic!() };
        save_asked(&dir, &direct).unwrap();

        let restored = load_asked(&dir, "codex").expect("restored cached codex plan");
        assert_eq!(restored, direct);
        assert_eq!(restored.seen, 2000, "preserves original timestamp so stale checks stay accurate");

        // Older session data does not overwrite the restored direct reading.
        let older_session = Plan { id: "codex".into(), name: "Codex".into(), maker: "Codex".into(), windows: vec![win(0.0, 1000, 18000)], seen: 500, ..Default::default() };
        assert_eq!(merge(vec![older_session, restored.clone()]), std::slice::from_ref(&restored));

        // A newer session reading written while Smooth was closed wins over the older cache.
        let newer_session = Plan { id: "codex".into(), name: "Codex".into(), maker: "Codex".into(), windows: vec![win(42.0, 6000, 18000)], seen: 2500, ..Default::default() };
        assert_eq!(merge(vec![newer_session.clone(), restored]), [newer_session]);

        // Removing the cache clears it from disk.
        remove_asked(&dir, "codex");
        assert_eq!(load_asked(&dir, "codex"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn malformed_or_mismatched_cached_readings_are_ignored() {
        let dir = std::env::temp_dir().join(format!("smooth-asked-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = asked_file(&dir, "codex");
        for bad in [
            "{not json",
            r#"{"id":"claude","name":"Claude","maker":"Claude","windows":[{"used":10}],"seen":100}"#,
            r#"{"id":"codex","name":"Codex","maker":"Codex","windows":[],"seen":100}"#,
            r#"{"id":"codex","name":"Codex","maker":"Codex","windows":[{"used":10}],"seen":0}"#,
            r#"{"id":"codex","name":"Codex","maker":"Codex","windows":[{"used":120}],"seen":100}"#,
            r#"{"id":"codex","name":"Codex","maker":"Codex","windows":[{"used":-1}],"seen":100}"#,
        ] {
            std::fs::write(&file, bad).unwrap();
            assert_eq!(load_asked(&dir, "codex"), None, "{bad}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
