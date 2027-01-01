//! What a service says about an account, saved by a script just as it came.
use super::{moment, num, percentage, Money, Plan, Window};
use crate::date::DAY;
use serde_json::Value;

/// Nothing if it is none of those that are known.
pub(super) fn plans(v: &Value, from: &str, seen: i64) -> Vec<Plan> {
    let account = |maker: &str, balance: Option<Money>| {
        let balance = balance?;
        Some(Plan { id: format!("{from}#{maker} {}", balance.unit), name: maker.into(), maker: maker.into(), balance: Some(balance), seen, ..Default::default() })
    };
    // Deepseek has a purse for each currency. What was given for free is part of the total.
    if let Some(purses) = v.get("balance_infos").and_then(Value::as_array) {
        let purse = |b: &Value| account("DeepSeek", Money::new(num(b, &["total_balance"])?, b.get("currency")?.as_str()?));
        return purses.iter().filter_map(purse).collect();
    }
    if let Some(groups) = v.pointer("/command/data/groups").and_then(Value::as_array) {
        return groups.iter().filter_map(|g| antigravity(g, from, seen)).collect();
    }
    if let Some(data) = v.get("data") {
        if let Some(go) = data.get("go").filter(|g| g.is_object()) {
            return opencode_go(data, go, from, seen).into_iter().collect();
        }
        let router = |d: &Value| account("OpenRouter", Money::new(num(d, &["total_credits"])? - num(d, &["total_usage"])?, "USD"));
        return router(data).into_iter().collect();
    }
    vec![]
}
/// Limits of OpenCode Go, as `opencode-cli api GET /api/experimental/usage/limits` prints them.
fn opencode_go(data: &Value, go: &Value, from: &str, seen: i64) -> Option<Plan> {
    let window = |key: &str, length: i64| {
        let w = go.get(key)?;
        let used = percentage(w, &["percent"]).or_else(|| (w.get("limited").and_then(Value::as_bool) == Some(true)).then_some(100.0))?.clamp(0.0, 100.0);
        Some(Window { used, resets_at: w.get("resetsAt").and_then(moment).unwrap_or(0), length, ..Default::default() })
    };
    let windows: Vec<_> = [("rolling", 5 * 3600), ("weekly", 7 * DAY), ("monthly", 30 * DAY)].into_iter().filter_map(|(k, l)| window(k, l)).collect();
    if windows.is_empty() {
        return None;
    }
    let ws = data.get("workspace");
    let name = ws.and_then(|w| w.get("name")).and_then(Value::as_str).filter(|n| !n.is_empty()).unwrap_or("OpenCode Go");
    let key = ws.and_then(|w| w.get("id")).and_then(Value::as_str).filter(|id| !id.is_empty()).unwrap_or(name);
    Some(Plan { id: format!("{from}#opencode-go:{key}"), name: name.into(), maker: "OpenCode".into(), windows, seen, ..Default::default() })
}
/// One of the groups of models Antigravity has limits for, as `agy usage --json` prints them.
fn antigravity(group: &Value, from: &str, seen: i64) -> Option<Plan> {
    let name = group.get("name")?.as_str().filter(|n| !n.is_empty())?;
    let window = |b: &Value| {
        let length = match b.get("window").and_then(Value::as_str) {
            Some("5h") => 5 * 3600,
            Some("weekly") => 7 * DAY,
            _ => 0,
        };
        let used = (100.0 - num(b, &["remaining_fraction"])? * 100.0).clamp(0.0, 100.0) as f32;
        Some(Window { used, resets_at: b.get("reset_time").and_then(moment).unwrap_or(0), length, ..Default::default() })
    };
    let mut windows: Vec<_> = group.get("buckets")?.as_array()?.iter().filter_map(window).collect();
    windows.sort_by_key(|w| w.length);
    (!windows.is_empty()).then(|| Plan { id: format!("{from}#{name}"), name: name.into(), maker: "Antigravity".into(), windows, seen, ..Default::default() })
}
