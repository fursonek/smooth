//! What Phone Link's Start menu companion card says, read without Windows.
//!
//! Phone Link keeps an Adaptive Card in its package folder for the Windows 11
//! Start menu. It is not a documented API, so everything here is strict: only
//! `ms-phone:` actions are kept, texts are shortened, and anything unexpected
//! simply leaves the phone disconnected and the panel hidden. The card is
//! never logged or sent anywhere.

use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecentKind {
    Message,
    Call,
    Photo,
    #[default]
    Other,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recent {
    pub kind: RecentKind,
    pub title: String,
    pub sub: String,
    pub tip: String,
    pub url: String,
    pub round: bool,
    /// A `data:image/…;base64,…` picture from the card, still encoded.
    pub thumb: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PhoneLink {
    pub device_name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub bluetooth: bool,
    pub screen_url: Option<String>,
    pub screen_thumb: Option<String>,
    pub calls_url: String,
    pub messages_url: String,
    pub photos_url: String,
    pub files_url: String,
    pub open_url: String,
    pub settings_url: String,
    pub recent: Vec<Recent>,
}

impl Default for PhoneLink {
    fn default() -> Self {
        Self {
            device_name: String::new(),
            connected: false,
            battery: None,
            bluetooth: false,
            screen_url: None,
            screen_thumb: None,
            calls_url: "ms-phone:calling".into(),
            messages_url: "ms-phone:messages".into(),
            photos_url: "ms-phone:photos".into(),
            files_url: "ms-phone:filetransfer".into(),
            open_url: "ms-phone:".into(),
            settings_url: "ms-phone:settings?target=StartMenu".into(),
            recent: vec![],
        }
    }
}

/// Only Phone Link's own scheme may ever be opened from the card. A damaged or
/// hostile file must not turn a click in Start into an arbitrary program.
fn phone_url(url: &str) -> Option<&str> {
    let url = url.trim();
    (url.len() <= 512 && url.to_ascii_lowercase().starts_with("ms-phone:") && !url.chars().any(|c| c.is_control() || c.is_whitespace())).then_some(url)
}

fn short(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

fn thumb(node: &Value) -> Option<(String, bool)> {
    match node {
        Value::Array(items) => items.iter().find_map(thumb),
        Value::Object(map) => {
            if map.get("type").and_then(|t| t.as_str()) == Some("Image") {
                if let Some(url) = map.get("url").and_then(|u| u.as_str()).filter(|u| u.starts_with("data:image/") && u.len() <= 512 * 1024) {
                    let person = map.get("style").and_then(|s| s.as_str()).is_some_and(|s| s.eq_ignore_ascii_case("person"));
                    return Some((url.to_string(), person));
                }
            }
            ["columns", "items", "images"].into_iter().find_map(|key| map.get(key).and_then(thumb))
        }
        _ => None,
    }
}

fn percent(text: &str) -> Option<u8> {
    let before = text.split('%').next()?;
    let digits: String = before.trim_end().chars().rev().take_while(|c| c.is_ascii_digit()).collect();
    let value: String = digits.chars().rev().collect();
    value.parse::<u8>().ok().filter(|n| *n <= 100)
}

fn texts(node: &Value, out: &mut Vec<String>) {
    match node {
        Value::Array(items) => items.iter().for_each(|item| texts(item, out)),
        Value::Object(map) => {
            if map.get("type").and_then(|t| t.as_str()) == Some("TextBlock") {
                if let Some(text) = map.get("text").and_then(|s| s.as_str()).map(|s| short(s, 120)).filter(|s| !s.is_empty()) {
                    out.push(text);
                }
            }
            for key in ["columns", "items"] {
                if let Some(child) = map.get(key) {
                    texts(child, out);
                }
            }
        }
        _ => {}
    }
}

fn recent(node: &Value, url: &str, action_title: &str) -> Option<Recent> {
    let mut found = vec![];
    texts(node, &mut found);
    let title = found.first().cloned().filter(|s| !s.is_empty()).or_else(|| action_title.lines().next().map(|s| short(s, 120)).filter(|s| !s.is_empty()))?;
    let kind = if url.starts_with("ms-phone:messages") {
        RecentKind::Message
    } else if url.starts_with("ms-phone:calling") {
        RecentKind::Call
    } else if url.starts_with("ms-phone:photos") {
        RecentKind::Photo
    } else {
        RecentKind::Other
    };
    let (thumb, round) = match thumb(node) {
        Some((url, person)) => (Some(url), person || matches!(kind, RecentKind::Message | RecentKind::Call)),
        None => (None, kind != RecentKind::Photo),
    };
    Some(Recent { kind, title, sub: found.get(1).cloned().unwrap_or_default(), tip: short(&action_title.replace(['\r', '\n'], " "), 160), url: url.to_string(), round, thumb })
}

fn walk(node: &Value, out: &mut PhoneLink, depth: usize) {
    if depth > 24 {
        return;
    }
    match node {
        Value::Array(items) => items.iter().for_each(|item| walk(item, out, depth + 1)),
        Value::Object(map) => {
            if let Some(tip) = map.get("tooltip").and_then(|s| s.as_str()) {
                let low = tip.to_lowercase();
                if low.contains("bluetooth") && (low.contains("włącz") || low.contains("включ") || low.contains(" on") || low.contains("connected")) {
                    out.bluetooth = true;
                }
                if out.battery.is_none() && low.contains('%') && ["battery", "baterii", "bateria", "батар", "заряд"].iter().any(|w| low.contains(w)) {
                    out.battery = percent(tip);
                }
            }
            if map.get("type").and_then(|t| t.as_str()) == Some("TextBlock") {
                if let Some(text) = map.get("text").and_then(|s| s.as_str()).map(str::trim) {
                    if out.battery.is_none() && text.ends_with('%') && text.len() <= 6 {
                        out.battery = percent(text);
                    }
                    if out.device_name.is_empty() && map.get("weight").and_then(|w| w.as_str()).is_some_and(|w| w.eq_ignore_ascii_case("bolder")) && !text.is_empty() {
                        out.device_name = short(text, 80);
                    }
                }
            }
            if let Some(action) = map.get("selectAction").and_then(|a| a.as_object()) {
                if let Some(url) = action.get("url").and_then(|u| u.as_str()).and_then(phone_url) {
                    let title = action.get("title").and_then(|t| t.as_str()).unwrap_or("");
                    if url.starts_with("ms-phone:remoting") {
                        out.screen_url = Some(url.to_string());
                        if out.screen_thumb.is_none() {
                            out.screen_thumb = thumb(node).map(|(url, _)| url);
                        }
                    } else if url.contains("scenarioId=feature_calling") || (url.starts_with("ms-phone:calling") && !url.contains("recent_")) {
                        out.calls_url = url.to_string();
                    } else if url.contains("scenarioId=feature_messages") || (url.starts_with("ms-phone:messages") && !url.contains("recent_")) {
                        out.messages_url = url.to_string();
                    } else if url.contains("scenarioId=feature_photos") || (url.starts_with("ms-phone:photos") && !url.contains("recent_")) {
                        out.photos_url = url.to_string();
                    } else if url.starts_with("ms-phone:filetransfer") {
                        out.files_url = url.to_string();
                    } else if url.contains("recent_") {
                        if out.recent.len() < 4 && !out.recent.iter().any(|item| item.url == url) {
                            if let Some(item) = recent(node, url, title) {
                                out.recent.push(item);
                            }
                        }
                        return;
                    }
                }
            }
            for key in ["body", "columns", "items", "images"] {
                if let Some(child) = map.get(key) {
                    walk(child, out, depth + 1);
                }
            }
        }
        _ => {}
    }
}

/// Read the companion card. `None` for text that is not the card at all.
pub fn companion(text: &str) -> Option<PhoneLink> {
    let value: Value = serde_json::from_str(text).ok()?;
    let mut out = PhoneLink::default();
    let mut status = String::new();
    if let Some(speak) = value.get("speak").and_then(|s| s.as_str()) {
        if let Some((name, rest)) = speak.split_once(" - ") {
            out.device_name = short(name, 80);
            status = short(rest, 160);
        } else {
            out.device_name = short(speak, 80);
        }
    }
    if let Some(body) = value.get("body") {
        walk(body, &mut out, 0);
    }
    if let Some(actions) = value.get("companionActions").and_then(|a| a.as_array()) {
        for action in actions {
            let Some(url) = action.get("url").and_then(|s| s.as_str()).and_then(phone_url) else { continue };
            if url.starts_with("ms-phone:remoting") && out.screen_url.is_none() {
                out.screen_url = Some(url.to_string());
            } else if url.starts_with("ms-phone:settings") {
                out.settings_url = url.to_string();
            } else if url.starts_with("ms-phone:?") || url == "ms-phone:" {
                out.open_url = url.to_string();
            }
        }
    }
    let low = status.to_lowercase();
    let away = [
        "offline",
        "disconnect",
        "unavailable",
        "not connected",
        "sign in",
        "link your",
        "pause",
        "rozłącz",
        "niepołącz",
        "brak połączenia",
        "niedostęp",
        "отключ",
        "не подключ",
        "нет подключ",
        "недоступ",
        "подключите",
        "войдите",
        "приостанов",
    ]
    .iter()
    .any(|word| low.contains(word));
    // A battery reading alone is not proof: a stale card keeps one. The
    // status itself has to say the phone is here.
    let here = ["connected", "połączono", "połączony", "подключ", "connecté", "conectado", "verbunden", "connesso", "متصل"].iter().any(|word| low.contains(word));
    out.connected = !out.device_name.is_empty() && !away && here;
    if !out.connected {
        out.recent.clear();
    }
    Some(out)
}

/// The linked phone's name from Phone Link's device metadata, when the card
/// itself did not carry one.
pub fn device_name(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    let map = value.get("DeviceMetadatas")?.as_object()?;
    for list in map.values() {
        for entry in list.as_array().into_iter().flatten() {
            if entry.get("IsLinked").and_then(|b| b.as_bool()) != Some(true) {
                continue;
            }
            let Some(meta) = entry.pointer("/Metadata/Metadata") else { continue };
            if meta.get("OsName").and_then(|s| s.as_str()).is_some_and(|os| os.eq_ignore_ascii_case("Windows")) {
                continue;
            }
            if let Some(name) = meta.get("DisplayName").and_then(|s| s.as_str()).map(|s| short(s, 80)).filter(|s| !s.is_empty()) {
                return Some(name);
            }
        }
    }
    None
}

/// The bytes inside a `data:image/…;base64,…` picture from the card.
pub fn picture(url: &str) -> Option<Vec<u8>> {
    let (_, encoded) = url.split_once("base64,")?;
    if encoded.len() > 512 * 1024 {
        return None;
    }
    let mut out = Vec::with_capacity(encoded.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0u32);
    for byte in encoded.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(speak: &str) -> String {
        serde_json::json!({
            "speak": speak,
            "body": [
                { "type": "TextBlock", "text": "Galaxy S23 FE", "weight": "Bolder" },
                { "type": "Column", "tooltip": "Bluetooth is on" },
                { "type": "TextBlock", "text": "73 %" },
                { "type": "Column", "selectAction": { "title": "Calls", "url": "ms-phone:calling?scenarioId=feature_calling" } },
                { "type": "Column", "selectAction": { "title": "Messages", "url": "ms-phone:messages?scenarioId=feature_messages" } },
                { "type": "Column", "selectAction": { "title": "Photos", "url": "ms-phone:photos?scenarioId=feature_photos" } },
                { "type": "Column", "selectAction": { "title": "Send files", "url": "ms-phone:filetransfer?ref=StartMenu" } },
                {
                    "type": "Container",
                    "items": [
                        { "type": "TextBlock", "text": "Mum" },
                        { "type": "TextBlock", "text": "See you at six" }
                    ],
                    "selectAction": { "title": "Message from Mum", "url": "ms-phone:messages?scenarioId=recent_message" }
                }
            ],
            "companionActions": [{ "title": "Open", "url": "ms-phone:?ref=StartMenu" }]
        })
        .to_string()
    }

    #[test]
    fn a_connected_card_gives_the_panel_what_it_shows() {
        let phone = companion(&card("Galaxy S23 FE - Connected to this computer")).unwrap();
        assert_eq!(phone.device_name, "Galaxy S23 FE");
        assert!(phone.connected);
        assert_eq!(phone.battery, Some(73));
        assert!(phone.bluetooth);
        assert!(phone.calls_url.starts_with("ms-phone:calling"));
        assert!(phone.messages_url.starts_with("ms-phone:messages"));
        assert!(phone.photos_url.starts_with("ms-phone:photos"));
        assert!(phone.files_url.starts_with("ms-phone:filetransfer"));
        assert_eq!(phone.recent.len(), 1);
        assert_eq!(phone.recent[0].kind, RecentKind::Message);
        assert_eq!(phone.recent[0].title, "Mum");
    }

    #[test]
    fn a_phone_that_is_away_stays_hidden() {
        for speak in ["Galaxy S23 FE - Disconnected", "Galaxy S23 FE - Offline", "Galaxy S23 FE - Rozłączono", ""] {
            let phone = companion(&card(speak)).unwrap();
            assert!(!phone.connected, "expected disconnected for {speak:?}");
            assert!(phone.recent.is_empty());
        }
        assert!(companion("not json").is_none());
        assert!(companion("{}").is_some_and(|phone| !phone.connected));
    }

    #[test]
    fn only_phone_link_actions_survive_the_card() {
        let hostile = serde_json::json!({
            "speak": "Galaxy S23 FE - Connected",
            "body": [
                { "type": "Column", "selectAction": { "title": "Calls", "url": "file:///C:/Windows/System32/calc.exe" } },
                {
                    "type": "Container",
                    "items": [{ "type": "TextBlock", "text": "Tap me" }],
                    "selectAction": { "title": "Tap", "url": "https://example.com/?scenarioId=recent_message" }
                }
            ]
        })
        .to_string();
        let phone = companion(&hostile).unwrap();
        assert_eq!(phone.calls_url, "ms-phone:calling");
        assert!(phone.recent.is_empty());
    }

    #[test]
    fn pictures_decode_and_bad_ones_do_not() {
        assert_eq!(picture("data:image/png;base64,SGVsbG8=").as_deref(), Some(b"Hello".as_slice()));
        assert_eq!(picture("data:image/png;base64,***"), None);
        assert_eq!(picture("https://example.com/x.png"), None);
    }
}
