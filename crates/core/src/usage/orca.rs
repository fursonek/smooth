//! The readings Orca keeps of the accounts it knows: series named `host|provider|account|window`, with points of
//! `[seen, used, resets at]`.
use super::{length, moment, num, Plan, Window};
use crate::date::DAY;
use crate::i18n::capital;
use serde_json::Value;

/// How the name of a window ends, and how long it is unless the series says so.
const WORDS: [(&str, i64); 13] = [
    ("weekly", 7 * DAY),
    ("sevenday", 7 * DAY),
    ("seven_day", 7 * DAY),
    ("7d", 7 * DAY),
    ("secondary", 7 * DAY),
    ("fivehour", 5 * 3600),
    ("five_hour", 5 * 3600),
    ("5h", 5 * 3600),
    ("session", 5 * 3600),
    ("primary", 5 * 3600),
    ("daily", DAY),
    ("monthly", 30 * DAY),
    ("overall", 0),
];
/// What a window is on, and its length: `fableWeekly` is a week of Fable, `weekly` one of everything.
fn window(name: &str) -> (String, i64) {
    let name = name.to_ascii_lowercase();
    let (on, long) = WORDS.iter().find_map(|(w, l)| Some((name.strip_suffix(w)?, *l))).unwrap_or((&name, 0));
    (on.trim_end_matches(['-', '_']).to_string(), long)
}

struct Reading<'a> {
    provider: &'a str,
    account: (&'a str, &'a str),
    seen: i64,
    window: Window,
}
fn reading<'a>(key: &'a str, series: &Value) -> Option<Reading<'a>> {
    let [host, provider, account, name] = key.split('|').collect::<Vec<_>>().try_into().ok()?;
    let (label, usual) = window(name);
    let (seen, used, resets_at) = series.get("points")?.as_array()?.iter().rev().find_map(|p| {
        let used = p.get(1)?.as_f64().filter(|n| n.is_finite())?;
        Some((moment(p.get(0)?)?, used.clamp(0.0, 100.0) as f32, p.get(2).and_then(moment).unwrap_or(0)))
    })?;
    let length = num(series, &["windowMinutes"]).map_or(usual, |m| length(Some(m)));
    Some(Reading { provider, account: (host, account), seen, window: Window { label, used, resets_at, length, seen, ..Default::default() } })
}

/// Of each provider only the account that was read last: the others are from before somebody else signed in.
pub fn orca(json: &str) -> Vec<Plan> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    let all: Vec<_> = v.get("series").and_then(Value::as_object).into_iter().flatten().filter_map(|(k, s)| reading(k, s)).collect();
    let mut out: Vec<Plan> = vec![];
    for r in &all {
        let Some(last) = all.iter().filter(|x| x.provider == r.provider).max_by_key(|x| (x.seen, x.account)) else { continue };
        if r.account != last.account {
            continue;
        }
        let maker = match r.provider {
            "opencode" => "OpenCode".into(),
            p => capital(p),
        };
        let mut w = r.window.clone();
        // Antigravity has limits for groups of models, and nothing on everything.
        let (id, name) = match std::mem::take(&mut w.label) {
            pool if r.provider == "antigravity" && !pool.is_empty() => (format!("antigravity:{pool}"), if pool == "3p" { "Claude & GPT".into() } else { capital(&pool) }),
            label => {
                w.label = capital(&label);
                (r.provider.into(), maker.clone())
            }
        };
        match out.iter_mut().find(|p| p.id == id) {
            Some(p) => p.windows.push(w),
            None => out.push(Plan { id, name, maker, windows: vec![w], seen: last.seen, ..Default::default() }),
        }
    }
    out.iter_mut().for_each(|p| super::order_windows(&mut p.windows));
    out
}

#[cfg(test)]
mod tests {
    use super::super::{claude, codex, merge};
    use super::*;

    fn win(label: &str, used: f32, resets_at: i64, length: i64, seen: i64) -> Window {
        Window { label: label.into(), used, resets_at, length, seen, ..Default::default() }
    }
    #[test]
    fn reads_what_orca_keeps() {
        let p = orca(
            r#"{"version":1,"series":{
            "local|claude|old|weekly":{"windowMinutes":10080,"points":[[5,90,900]]},
            "local|claude|me|fableWeekly":{"windowMinutes":10080,"points":[[10,1,900]]},
            "local|claude|me|weekly":{"points":[[1,10,900],[20,41,900]]},
            "local|claude|me|session":{"points":[[20,7,800]]},
            "local|codex|default|weekly":{"windowMinutes":10080,"points":[]},
            "local|antigravity|default|gemini-weekly":{"windowMinutes":10080,"points":[[100,12,8000]]},
            "local|antigravity|default|gemini-5h":{"windowMinutes":300,"points":[[120,34.5,2000]]},
            "local|antigravity|default|3p-5h":{"windowMinutes":300,"points":[[50,0,null]]}
        }}"#,
        );
        let told: Vec<_> = p.iter().map(|p| (p.id.as_str(), p.name.as_str(), p.maker.as_str(), p.seen)).collect();
        assert_eq!(told, [("claude", "Claude", "Claude", 20), ("antigravity:gemini", "Gemini", "Antigravity", 120), ("antigravity:3p", "Claude & GPT", "Antigravity", 120)]);
        assert_eq!(p[0].windows, [win("", 7.0, 800, 5 * 3600, 20), win("", 41.0, 900, 7 * DAY, 20), win("Fable", 1.0, 900, 7 * DAY, 10)]);
        assert_eq!(p[1].windows, [win("", 34.5, 2000, 5 * 3600, 120), win("", 12.0, 8000, 7 * DAY, 100)]);
        for bad in ["", "{}", r#"{"series":[]}"#, r#"{"series":{"too|few|parts":{"points":[[1,2,3]]}}}"#, r#"{"series":{"local|claude|a|weekly":{"points":[[1,"NaN",900],[]]}}}"#] {
            assert!(orca(bad).is_empty(), "{bad}");
        }
    }
    #[test]
    fn it_is_the_same_account_as_elsewhere() {
        // Orca has only the weekly window; a live 5h window from Codex stays until it starts over.
        let here = orca(r#"{"series":{"local|codex|default|weekly":{"windowMinutes":10080,"points":[[200,25,9000]]}}}"#);
        let session = |resets| {
            codex(&format!(r#"{{"timestamp":100,"payload":{{"type":"token_count","rate_limits":{{"primary":{{"used_percent":40,"resets_at":{resets}}},"secondary":{{"used_percent":10,"resets_at":9000}}}}}}}}"#), 100).unwrap()
        };
        for both in [vec![session(500), here[0].clone()], vec![here[0].clone(), session(500)]] {
            let all = merge(both);
            assert_eq!((all.len(), all[0].seen, &all[0].windows[..]), (1, 200, &[win("", 40.0, 500, 5 * 3600, 100), win("", 25.0, 9000, 7 * DAY, 200)][..]));
        }
        assert_eq!(merge(vec![session(150), here[0].clone()])[0].windows, [win("", 25.0, 9000, 7 * DAY, 200)]);

        // A stale weekly series in Orca does not beat a fresher weekly reading just because 5h is new.
        let orca_claude = orca(r#"{"series":{"local|claude|me|5h":{"points":[[1000,30,5000]]},"local|claude|me|weekly":{"points":[[100,10,90000]]}}}"#);
        let code_claude = claude(r#"{"rate_limits":{"five_hour":{"used_percentage":20,"resets_at":5000},"seven_day":{"used_percentage":55,"resets_at":90000}}}"#, 800).unwrap();
        for both in [vec![code_claude.clone(), orca_claude[0].clone()], vec![orca_claude[0].clone(), code_claude]] {
            assert_eq!(merge(both)[0].windows, [win("", 30.0, 5000, 5 * 3600, 1000), win("", 55.0, 90000, 7 * DAY, 800)]);
        }
    }
}
