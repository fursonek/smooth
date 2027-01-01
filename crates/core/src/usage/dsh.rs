//! The balance of the DeepSeek account signed in to DeepSeek Harness.
//!
//! Harness keeps the grant in its own credentials file. Smooth reads it only long enough to ask the
//! official Platform for the wallet; the token is never copied to a source file or written into a plan.
use super::{num, Money, Plan};
use serde_json::Value;
use std::collections::BTreeMap;

const ORIGIN: &str = "https://platform.deepseek.com";

/// The value of a YAML scalar as Harness writes it. Only the small subset we need is understood.
fn scalar(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.starts_with('"') {
        return serde_json::from_str::<String>(text).ok();
    }
    if text.len() >= 2 && text.starts_with('\'') && text.ends_with('\'') {
        return Some(text[1..text.len() - 1].replace("''", "'"));
    }
    Some(text.to_string())
}

/// A `key: value` line with its indentation. Comments, list items and block markers are not fields we need.
fn field(line: &str) -> Option<(usize, String, String)> {
    let indent = line.bytes().take_while(|b| *b == b' ').count();
    let rest = line.get(indent..)?;
    let (key, value) = rest.split_once(':')?;
    let key = key.trim();
    if key.is_empty() || key.starts_with('#') || key.starts_with('-') || value.starts_with(['|', '>', '[', '{']) {
        return None;
    }
    let key = if (key.starts_with('"') && key.ends_with('"')) || (key.starts_with('\'') && key.ends_with('\'')) { scalar(key)? } else { key.to_string() };
    Some((indent, key, value.trim().to_string()))
}

/// The Harness grant for the official DeepSeek Platform, when the file has a valid one.
///
/// This returns only the token because that is all the caller needs. Treat the result as a secret:
/// never print it or include it in an error or a saved balance.
pub fn dsh_token(yaml: &str) -> Option<String> {
    const RECORD: &str = "deepseek-account-platform/default";
    let lines: Vec<&str> = yaml.lines().collect();
    let (start, record_indent) = lines.iter().enumerate().find_map(|(i, line)| {
        let (indent, key, _) = field(line)?;
        (indent > 0 && key == RECORD).then_some((i, indent))
    })?;
    let (mut grant, mut token, mut issuer) = (false, None, None);
    for line in &lines[start + 1..] {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let Some((indent, key, value)) = field(line) else { continue };
        if indent <= record_indent {
            break;
        }
        match key.as_str() {
            "kind" => grant = value.as_str() == "grant",
            "token" => token = scalar(&value),
            "issuer" => issuer = scalar(&value),
            _ => {}
        }
    }
    if !grant || issuer.as_deref().map(|s| s.trim_end_matches('/')) != Some(ORIGIN) {
        return None;
    }
    let token = token?;
    // It goes into an HTTP header. Refuse whitespace and control bytes rather than risk splitting it.
    (token.bytes().all(|b| (0x21..=0x7e).contains(&b))).then_some(token)
}

/// The wallet of the DeepSeek Platform account, as Harness receives it from `/api/v0/users/get_user_summary`.
///
/// Both recharge and bonus wallets count towards what is left, so they are added for each currency.
/// Currencies whose balance is zero are left out while another one has money; if all are empty, the
/// zero balances are still shown instead of making the account look absent.
pub fn dsh_balance(json: &str, seen: i64) -> Vec<Plan> {
    let Ok(root) = serde_json::from_str::<Value>(json) else { return vec![] };
    if root.get("code").and_then(Value::as_i64) != Some(0) {
        return vec![];
    }
    let Some(data) = root.get("data") else { return vec![] };
    if data.get("biz_code").and_then(Value::as_i64) != Some(0) {
        return vec![];
    }
    let Some(summary) = data.get("biz_data") else { return vec![] };
    let mut totals: BTreeMap<String, f64> = BTreeMap::new();
    for key in ["normal_wallets", "bonus_wallets"] {
        let Some(wallets) = summary.get(key).and_then(Value::as_array) else { return vec![] };
        for wallet in wallets {
            let Some(currency) = wallet.get("currency").and_then(Value::as_str).filter(|c| matches!(*c, "CNY" | "USD")) else { continue };
            let Some(amount) = num(wallet, &["balance"]) else { continue };
            *totals.entry(currency.to_string()).or_insert(0.0) += amount;
        }
    }
    let plans: Vec<Plan> = totals
        .into_iter()
        .filter_map(|(currency, amount)| {
            let balance = Money::new(amount, &currency)?;
            Some(Plan { id: format!("dsh:deepseek:{currency}"), name: format!("DeepSeek API · {currency}"), maker: "DeepSeek".into(), balance: Some(balance), seen, ..Default::default() })
        })
        .collect();
    if plans.iter().any(|p| p.balance.as_ref().is_some_and(|b| b.amount != 0.0)) {
        plans.into_iter().filter(|p| p.balance.as_ref().is_some_and(|b| b.amount != 0.0)).collect()
    } else {
        plans
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRANT: &str = "version: 1\nrecords:\n  client-connection/browser-session:\n    kind: secret\n    payload:\n      secret: not-this-one\n  deepseek-account-platform/default:\n    kind: grant\n    payload:\n      version: 1\n      token: abc.DEF_123-xyz\n      issuer: https://platform.deepseek.com/\n";

    #[test]
    fn reads_only_the_harness_account_grant() {
        assert_eq!(dsh_token(GRANT).as_deref(), Some("abc.DEF_123-xyz"));
        let quoted = GRANT.replace("token: abc.DEF_123-xyz", "token: 'abc.DEF_123-xyz'");
        assert_eq!(dsh_token(&quoted).as_deref(), Some("abc.DEF_123-xyz"));
        let double = GRANT.replace("abc.DEF_123-xyz", "\"abc.DEF_123-xyz\"");
        assert_eq!(dsh_token(&double).as_deref(), Some("abc.DEF_123-xyz"));
    }

    #[test]
    fn refuses_another_origin_or_unusable_token() {
        assert_eq!(dsh_token(&GRANT.replace("platform.deepseek.com", "example.com")), None);
        assert_eq!(dsh_token(&GRANT.replace("kind: grant", "kind: secret")), None);
        assert_eq!(dsh_token(&GRANT.replace("abc.DEF_123-xyz", "abc\r\nX-Evil: 1")), None);
        assert_eq!(dsh_token(&GRANT.replace("abc.DEF_123-xyz", "")), None);
        assert_eq!(dsh_token("records:\n  something-else:\n    token: nope\n"), None);
    }

    #[test]
    fn adds_the_platform_wallets_and_skips_empty_purses() {
        let reply = r#"{"code":0,"data":{"biz_code":0,"biz_data":{
            "normal_wallets":[{"currency":"USD","balance":"0E-16"},{"currency":"CNY","balance":"16.7064486300000000"}],
            "bonus_wallets":[{"currency":"USD","balance":"0"},{"currency":"CNY","balance":"2.2935513700000000"}],"total_costs":"0"}}}"#;
        let plans = dsh_balance(reply, 42);
        assert_eq!(plans.len(), 1);
        let p = &plans[0];
        assert_eq!((p.id.as_str(), p.name.as_str(), p.maker.as_str(), p.seen), ("dsh:deepseek:CNY", "DeepSeek API · CNY", "DeepSeek", 42));
        assert_eq!(p.balance, Money::new(19.0, "CNY"));
        assert_eq!((p.windows.len(), p.spare), (0, 0));
    }

    #[test]
    fn shows_each_currency_and_keeps_zero_when_there_is_nothing_else() {
        let both = r#"{"code":0,"data":{"biz_code":0,"biz_data":{"normal_wallets":[{"currency":"USD","balance":"1.25"},{"currency":"CNY","balance":"3"}],"bonus_wallets":[]}}}"#;
        let plans = dsh_balance(both, 0);
        assert_eq!(plans.iter().map(|p| (p.id.as_str(), p.balance.as_ref().unwrap().amount)).collect::<Vec<_>>(), [("dsh:deepseek:CNY", 3.0), ("dsh:deepseek:USD", 1.25)]);
        let zero = r#"{"code":0,"data":{"biz_code":0,"biz_data":{"normal_wallets":[{"currency":"USD","balance":"0"},{"currency":"CNY","balance":"0E-16"}],"bonus_wallets":[]}}}"#;
        assert_eq!(dsh_balance(zero, 0).iter().map(|p| p.balance.as_ref().unwrap().amount).collect::<Vec<_>>(), [0.0, 0.0]);
    }

    #[test]
    fn rejects_broken_or_unsuccessful_answers() {
        let good = r#"{"code":0,"data":{"biz_code":0,"biz_data":{"normal_wallets":[],"bonus_wallets":[]}}}"#;
        assert!(dsh_balance(good, 0).is_empty());
        assert!(dsh_balance("", 0).is_empty());
        assert!(dsh_balance(&good.replace("\"code\":0", "\"code\":1"), 0).is_empty());
        assert!(dsh_balance(&good.replace("\"biz_code\":0", "\"biz_code\":1"), 0).is_empty());
        assert!(dsh_balance(r#"{"code":0,"data":{"biz_code":0,"biz_data":{"normal_wallets":[]}}}"#, 0).is_empty());
        let junk = r#"{"code":0,"data":{"biz_code":0,"biz_data":{"normal_wallets":[{"currency":"USD","balance":"NaN"},{"currency":"XYZ","balance":"5"},{"currency":"CNY","balance":"2"}],"bonus_wallets":[]}}}"#;
        assert_eq!(dsh_balance(junk, 0).len(), 1);
    }
}
