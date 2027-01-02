//! CC Switch exports only display fields. No credential files are read.
use super::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Managed {
    pub plan: String,
    pub primary: bool,
    pub status: String,
}

/// Keep failed accounts in the same position and never pass stale limits
/// through Window::current (which would look like a full refill).
pub fn cc_accounts(json: &str, now: i64) -> Option<Vec<Plan>> {
    let root: Value = serde_json::from_str(json).ok()?;
    if root["version"] != 1 || root["app"] != "codex" {
        return None;
    }
    let mut accounts = Vec::new();
    for row in root["accounts"].as_array()?.iter().take(256) {
        let Some(key) = row["id"].as_str().filter(|s| s.len() == 24 && s.bytes().all(|b| b.is_ascii_hexdigit())) else { continue };
        let text = |k: &str| row[k].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(256).collect::<String>();
        let id = format!("cc:codex:{key}");
        let mut name = text("name");
        let workspace = text("workspace");
        if !workspace.is_empty() {
            name.push_str(" · ");
            name.push_str(&workspace);
        }
        if name.is_empty() || accounts.iter().any(|p: &Plan| p.id == id) {
            continue;
        }
        let mut status = text("status");
        let seen = row["seen"].as_i64().unwrap_or(0);
        let mut p = Plan { id, name, maker: "Codex".into(), seen: now, ..Default::default() };
        if status == "ok" {
            if (-30..=900).contains(&now.saturating_sub(seen)) {
                p.seen = seen;
                for w in row["windows"].as_array().into_iter().flatten().take(32) {
                    let Some(used) = percentage(w, &["used"]).filter(|v| (0.0..=100.0).contains(v)) else { continue };
                    let resets_at = match &w["resets_at"] {
                        Value::Null => 0,
                        v => match moment(v) {
                            Some(t) => t,
                            None => continue,
                        },
                    };
                    if resets_at != 0 && resets_at <= now {
                        continue;
                    }
                    p.windows.push(Window { label: w["label"].as_str().unwrap_or_default().chars().take(40).collect(), used, resets_at, length: length(num(w, &["minutes"])), worth: None });
                }
                p.balance = row["credits"].as_f64().and_then(|n| Money::new(n, "credits"));
                p.spare = row["spare"].as_u64().and_then(|n| n.try_into().ok()).unwrap_or(0);
            }
            if p.windows.is_empty() {
                status = "stale".into();
            }
        }
        p.cc = Some(Managed { plan: text("plan"), primary: row["default"] == true, status });
        accounts.push(p);
    }
    Some(accounts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn three_seats_and_no_false_full_circle() {
        let mut data = serde_json::json!({"version":1,"app":"codex","accounts":[
            {"name":"a","id":"aaaaaaaaaaaaaaaaaaaaaaaa","status":"ok","seen":1000,"plan":"Plus","default":true,
             "windows":[{"used":22.0,"minutes":300,"resets_at":2000},{"used":64.0,"minutes":10080}]},
            {"name":"a","id":"bbbbbbbbbbbbbbbbbbbbbbbb","status":"login"},
            {"name":"c","id":"cccccccccccccccccccccccc","status":"ok","seen":1000,"windows":[{"used":100.0,"minutes":300}]}
        ]});
        let all = cc_accounts(&data.to_string(), 1200).unwrap();
        assert_eq!(seats(&Ai::default(), &all), vec![Showing::Bar; 3]);
        assert_eq!(all[0].main(Number::Fullest, 1200).unwrap().used, 64.);
        assert_eq!(all[0].main(Number::Session, 1200).unwrap().length, 18000);
        assert!(all[0].cc.as_ref().unwrap().primary);
        assert!(all[1].windows.is_empty());
        assert!(all[0].main(Number::Session, 2001).is_none());
        assert_eq!(all[2].windows[0].used, 100.);
        assert!(cc_accounts(&data.to_string(), 2100).unwrap().iter().all(|p| p.windows.is_empty()));
        data["app"] = Value::from("other");
        assert!(cc_accounts(&data.to_string(), 1200).is_none());
        assert!(cc_accounts("{}", 1200).is_none());
    }
    #[test]
    fn ignores_duplicates_and_invalid_or_reset_windows() {
        let sample = serde_json::json!({"version":1,"app":"codex","accounts":[
            {"name":"Demo A","id":"aaaaaaaaaaaaaaaaaaaaaaaa","status":"ok","seen":1000,
             "windows":[{"used":101,"minutes":300},{"used":40,"minutes":300,"resets_at":1100},
                        {"used":28,"minutes":300,"resets_at":"bad date"}]},
            {"name":"Demo B","id":"aaaaaaaaaaaaaaaaaaaaaaaa","status":"login"},
            {"name":"Demo C","id":"invalid","status":"manual"},
            {"name":"Demo D","id":"dddddddddddddddddddddddd","status":"manual"}
        ]});
        let plans = cc_accounts(&sample.to_string(), 1200).unwrap();
        assert_eq!(plans.len(), 2);
        assert_eq!(plans[0].cc.as_ref().unwrap().status, "stale");
        assert!(plans[0].windows.is_empty());
        assert_eq!(plans[1].cc.as_ref().unwrap().status, "manual");
        assert!(plans[1].main(Number::Week, 1200).is_none());
    }
}
