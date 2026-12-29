//! Pure parsing and merging for Windows RAS phonebook (`rasphone.pbk`) VPN profiles.
use std::collections::HashSet;

/// Extracts VPN profile names from the contents of a `rasphone.pbk` INI file.
/// Only entries with `Type=2` (`RASET_Vpn`), or without `Type` and a non-zero `VpnStrategy`,
/// are returned; dial-up (`Type=1`) and broadband/PPPoE (`Type=5`) entries are skipped.
pub fn parse_phonebook(text: &str) -> Vec<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut current: Option<String> = None;
    let mut kind: Option<u32> = None;
    let mut strategy: Option<u32> = None;

    let flush = |name: Option<String>, kind: Option<u32>, strategy: Option<u32>, out: &mut Vec<String>, seen: &mut HashSet<String>| {
        let is_vpn = kind == Some(2) || (kind.is_none() && strategy.is_some_and(|v| v != 0));
        if is_vpn {
            if let Some(n) = name.filter(|n| !n.is_empty()) {
                if seen.insert(n.to_lowercase()) {
                    out.push(n);
                }
            }
        }
    };

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            flush(current.take(), kind.take(), strategy.take(), &mut out, &mut seen);
            let name = name.trim();
            if !name.is_empty() {
                current = Some(name.to_string());
            }
            continue;
        }
        if current.is_none() {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        match k.trim() {
            k if k.eq_ignore_ascii_case("Type") => kind = v.trim().parse().ok(),
            k if k.eq_ignore_ascii_case("VpnStrategy") => strategy = v.trim().parse().ok(),
            _ => {}
        }
    }
    flush(current, kind, strategy, &mut out, &mut seen);
    out
}

/// Merges WinRT VPN profiles with phonebook fallback names without duplicating entries
/// (case-insensitive). WinRT entries take precedence; phonebook-only entries get their
/// connected flag from `active` (lowercased adapter aliases that are currently up).
pub fn merge(winrt: Vec<(String, bool)>, pbk: &[String], active: &HashSet<String>) -> Vec<(String, bool)> {
    let mut out = Vec::with_capacity(winrt.len() + pbk.len());
    let mut seen = HashSet::new();
    for (name, connected) in winrt {
        if seen.insert(name.to_lowercase()) {
            out.push((name, connected));
        }
    }
    for name in pbk {
        let key = name.to_lowercase();
        if seen.insert(key.clone()) {
            out.push((name.clone(), active.contains(&key)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vpn_entries_and_skips_dialup_and_pppoe() {
        let text = "\u{feff}[Office L2TP]\r\nEncoding=1\r\nType=2\r\nVpnStrategy=3\r\n\r\n[Dialup]\r\nType=1\r\n\r\n[Fiber PPPoE]\r\nType=5\r\n\r\n[office l2tp]\r\nType=2\r\n\r\n[Home SSTP]\r\nVpnStrategy=5\r\n\r\n[Café VPN]\r\nType=2\r\n\r\n[No Strategy]\r\nVpnStrategy=0\r\n";
        assert_eq!(parse_phonebook(text), vec!["Office L2TP", "Home SSTP", "Café VPN"]);
        assert!(parse_phonebook("").is_empty());
        assert!(parse_phonebook("[]\nType=2\n").is_empty());
    }

    #[test]
    fn merges_phonebook_profiles_without_duplicating_winrt() {
        let winrt = vec![("Office L2TP".into(), true), ("Work IKEv2".into(), false)];
        let pbk = vec!["office l2tp".into(), "Home SSTP".into(), "Branch".into()];
        let active: HashSet<String> = ["home sstp".into()].into_iter().collect();
        assert_eq!(merge(winrt, &pbk, &active), vec![("Office L2TP".into(), true), ("Work IKEv2".into(), false), ("Home SSTP".into(), true), ("Branch".into(), false)]);
    }
}
