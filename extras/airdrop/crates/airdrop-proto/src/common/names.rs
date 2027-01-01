// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Turning sender-controlled text into safe Windows file-name components.

use regex::Regex;
use std::sync::OnceLock;

pub const MAX_NAME_UNITS: usize = 255;
pub const MAX_NAME_ATTEMPTS: u32 = 10_000;

fn unsafe_char() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            "[/\\\\\\x00<>:\"|?*]|[\u{202A}-\u{202E}\u{2066}-\u{2069}\u{200B}-\u{200F}\u{FEFF}]|[\\x01-\\x1f\\x7f-\\u{9f}]",
        )
        .unwrap()
    })
}

fn device_name() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³])$").unwrap())
}

pub fn has_unsafe_char(text: &str) -> bool {
    unsafe_char().is_match(text)
}

pub fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if name[..i].chars().any(|c| c != '.') => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn finish_leaf(cleaned: &str) -> String {
    let cleaned = cleaned
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' ']);
    let first = cleaned.split('.').next().unwrap_or("");
    if device_name().is_match(first) {
        format!("_{cleaned}")
    } else {
        cleaned.to_owned()
    }
}

pub fn safe_name(name: &str, fallback: &str) -> String {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned = finish_leaf(&unsafe_char().replace_all(leaf, ""));
    let (stem, ext) = split_ext(&cleaned);
    let mut stem = stem.to_string();
    while utf16_len(&stem) + utf16_len(ext) > MAX_NAME_UNITS && !stem.is_empty() {
        stem.pop();
    }
    let out = format!("{stem}{ext}");
    if out.is_empty() {
        fallback.to_string()
    } else {
        out
    }
}

pub fn numbered(name: &str, number: u32) -> String {
    if number == 0 {
        return name.to_string();
    }
    let suffix = format!("-{number}");
    let budget = MAX_NAME_UNITS - suffix.len();
    let (stem, ext) = split_ext(name);
    if utf16_len(name) <= budget {
        return format!("{stem}{suffix}{ext}");
    }
    let ext_units = utf16_len(ext);
    let (stem, ext, left) = if ext_units >= budget {
        (name, "", budget)
    } else {
        (stem, ext, budget - ext_units)
    };
    format!("{}{suffix}{ext}", fit_stem(stem, left))
}

pub fn fit_stem(stem: &str, left: usize) -> &str {
    if utf16_len(stem) <= left {
        return stem;
    }
    let mut end = 0;
    let mut units = 0;
    for (i, ch) in stem.char_indices() {
        let u = ch.len_utf16();
        if units + u > left {
            break;
        }
        units += u;
        end = i + ch.len_utf8();
    }
    &stem[..end]
}

pub fn casefold(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

pub fn is_sendable_url(s: &str) -> bool {
    if s.is_empty() || s.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty()
}

pub(crate) fn shortcut_name(label: &str) -> String {
    let budget = MAX_NAME_UNITS - format!("-{}.url", MAX_NAME_ATTEMPTS - 1).len();
    let cleaned = finish_leaf(&unsafe_char().replace_all(&label.replace(['/', '\\'], "-"), ""));
    let stem = fit_stem(&cleaned, budget).trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        "link.url".into()
    } else {
        format!("{stem}.url")
    }
}
