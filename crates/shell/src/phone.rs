//! Reads Windows Phone Link's live Start Menu companion data (`StartMenuCompanion.json` and
//! `DeviceMetadataStorage.json`) so Smooth's Start menu can show phone status, battery,
//! quick actions (Calls, Messages, Photos, Send files, Phone screen) and recent activity.
use serde_json::Value;
use smooth_platform::image::{self, Pixels};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecentKind {
    Message,
    Call,
    Photo,
    Other,
}

#[derive(Clone, Debug)]
pub struct RecentItem {
    pub kind: RecentKind,
    pub title: String,
    pub sub: String,
    pub tip: String,
    pub url: String,
    pub round: bool,
    pub thumb: Option<Pixels>,
}

#[derive(Clone, Debug)]
pub struct RawPhone {
    pub device_name: String,
    pub status: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub bluetooth: bool,
    pub screen_url: Option<String>,
    pub screen_thumb: Option<Pixels>,
    pub calls_url: String,
    pub messages_url: String,
    pub photos_url: String,
    pub files_url: String,
    pub open_url: String,
    pub settings_url: String,
    pub recent: Vec<RecentItem>,
}

impl Default for RawPhone {
    fn default() -> Self {
        Self {
            device_name: String::new(),
            status: String::new(),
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

fn package_dir() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages");
    let exact = base.join("Microsoft.YourPhone_8wekyb3d8bbwe");
    if exact.is_dir() {
        return Some(exact);
    }
    std::fs::read_dir(&base).ok()?.flatten().map(|e| e.path()).find(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Microsoft.YourPhone_")))
}

/// Check whether Windows Phone Link (`PhoneExperienceHost.exe`) is actively running.
fn phone_host_running() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if name.eq_ignore_ascii_case("PhoneExperienceHost.exe") {
                    found = true;
                    break;
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Read the latest Phone Link companion state from disk. Safe to call on a worker thread.
pub fn read() -> RawPhone {
    let mut out = RawPhone::default();
    let Some(pkg) = package_dir() else {
        return out;
    };
    let companion = pkg.join(r"LocalState\StartMenu\StartMenuCompanion.json");
    if let Ok(text) = std::fs::read_to_string(&companion) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            parse_companion(&v, &mut out);
        }
    }
    if out.device_name.is_empty() {
        let meta = pkg.join(r"LocalCache\DeviceMetadataStorage.json");
        if let Ok(text) = std::fs::read_to_string(&meta) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                parse_metadata(&v, &mut out);
            }
        }
    }
    // If Phone Link isn't running, there is no live phone connection.
    if !phone_host_running() {
        out.connected = false;
    }
    out
}

fn parse_metadata(v: &Value, out: &mut RawPhone) {
    let Some(map) = v.get("DeviceMetadatas").and_then(|d| d.as_object()) else { return };
    for list in map.values() {
        let Some(arr) = list.as_array() else { continue };
        for entry in arr {
            let linked = entry.get("IsLinked").and_then(|b| b.as_bool()).unwrap_or(false);
            if !linked {
                continue;
            }
            let Some(m) = entry.pointer("/Metadata/Metadata") else { continue };
            let os = m.get("OsName").and_then(|s| s.as_str()).unwrap_or("");
            if os.eq_ignore_ascii_case("Windows") {
                continue;
            }
            if let Some(name) = m.get("DisplayName").and_then(|s| s.as_str()).filter(|s| !s.is_empty()) {
                out.device_name = name.to_string();
                return;
            }
        }
    }
}

fn parse_companion(v: &Value, out: &mut RawPhone) {
    if let Some(speak) = v.get("speak").and_then(|s| s.as_str()) {
        if let Some((name, status)) = speak.split_once(" - ") {
            if !name.trim().is_empty() {
                out.device_name = name.trim().to_string();
            }
            if !status.trim().is_empty() {
                out.status = status.trim().to_string();
            }
        } else if !speak.trim().is_empty() {
            out.device_name = speak.trim().to_string();
        }
    }
    if let Some(body) = v.get("body") {
        walk_body(body, out);
    }
    if let Some(actions) = v.get("companionActions").and_then(|a| a.as_array()) {
        for a in actions {
            let Some(url) = a.get("url").and_then(|s| s.as_str()) else { continue };
            if url.starts_with("ms-phone:remoting") && out.screen_url.is_none() {
                out.screen_url = Some(url.to_string());
            } else if url.starts_with("ms-phone:settings") {
                out.settings_url = url.to_string();
            } else if url.starts_with("ms-phone:?") || url == "ms-phone:" {
                out.open_url = url.to_string();
            }
        }
    }
    let low = out.status.to_lowercase();
    let negative = ["offline", "disconnect", "unavailable", "not connected", "sign in", "link your", "pause", "отключ", "не подключ", "нет подключ", "недоступ", "подключите", "войдите", "приостанов"]
        .iter()
        .any(|w| low.contains(w));
    let positive = low.contains("подключ") || low.contains("connected") || out.battery.is_some();
    out.connected = !out.device_name.is_empty() && !negative && positive;
    out.recent.truncate(4);
}

fn walk_body(node: &Value, out: &mut RawPhone) {
    match node {
        Value::Array(arr) => {
            for item in arr {
                walk_body(item, out);
            }
        }
        Value::Object(map) => {
            if let Some(tip) = map.get("tooltip").and_then(|s| s.as_str()) {
                let low = tip.to_lowercase();
                if low.contains("bluetooth") && (low.contains("включ") || low.contains("on") || low.contains("connected")) {
                    out.bluetooth = true;
                }
                if out.battery.is_none() && (low.contains('%') && (low.contains("батар") || low.contains("заряд") || low.contains("battery"))) {
                    out.battery = parse_percent(tip);
                }
            }
            if map.get("type").and_then(|t| t.as_str()) == Some("TextBlock") {
                if let Some(text) = map.get("text").and_then(|s| s.as_str()) {
                    let t = text.trim();
                    if out.battery.is_none() && t.ends_with('%') && t.len() <= 6 {
                        out.battery = parse_percent(t);
                    }
                    if out.device_name.is_empty() && map.get("weight").and_then(|w| w.as_str()).is_some_and(|w| w.eq_ignore_ascii_case("bolder")) && !t.is_empty() {
                        out.device_name = t.to_string();
                    }
                }
            }
            if let Some(act) = map.get("selectAction").and_then(|a| a.as_object()) {
                if let Some(url) = act.get("url").and_then(|u| u.as_str()) {
                    let title = act.get("title").and_then(|t| t.as_str()).unwrap_or("").trim();
                    if url.starts_with("ms-phone:remoting") {
                        out.screen_url = Some(url.to_string());
                        if out.screen_thumb.is_none() {
                            if let Some((data_url, _)) = first_image(node) {
                                out.screen_thumb = decode_data_url(&data_url, 96);
                            }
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
                        if let Some(item) = extract_recent(node, url, title) {
                            if !out.recent.iter().any(|r| r.url == item.url) {
                                out.recent.push(item);
                            }
                        }
                        return;
                    }
                }
            }
            for key in ["body", "columns", "items", "images"] {
                if let Some(child) = map.get(key) {
                    walk_body(child, out);
                }
            }
        }
        _ => {}
    }
}

fn extract_recent(node: &Value, url: &str, action_title: &str) -> Option<RecentItem> {
    let mut texts = vec![];
    collect_texts(node, &mut texts);
    let title = texts.first().cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| action_title.lines().next().unwrap_or("").trim().to_string());
    if title.is_empty() {
        return None;
    }
    let sub = texts.get(1).cloned().unwrap_or_default();
    let kind = if url.starts_with("ms-phone:messages") {
        RecentKind::Message
    } else if url.starts_with("ms-phone:calling") {
        RecentKind::Call
    } else if url.starts_with("ms-phone:photos") {
        RecentKind::Photo
    } else {
        RecentKind::Other
    };
    let (thumb, round) = match first_image(node) {
        Some((data_url, is_person)) => (decode_data_url(&data_url, 64), is_person || kind == RecentKind::Message || kind == RecentKind::Call),
        None => (None, kind != RecentKind::Photo),
    };
    Some(RecentItem { kind, title, sub, tip: action_title.replace("\r\n", " ").replace('\n', " ").trim().to_string(), url: url.to_string(), round, thumb })
}

fn collect_texts(node: &Value, out: &mut Vec<String>) {
    match node {
        Value::Array(arr) => arr.iter().for_each(|x| collect_texts(x, out)),
        Value::Object(map) => {
            if map.get("type").and_then(|t| t.as_str()) == Some("TextBlock") {
                if let Some(t) = map.get("text").and_then(|s| s.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                    out.push(t.to_string());
                }
            }
            for key in ["columns", "items"] {
                if let Some(child) = map.get(key) {
                    collect_texts(child, out);
                }
            }
        }
        _ => {}
    }
}

fn first_image(node: &Value) -> Option<(String, bool)> {
    match node {
        Value::Array(arr) => arr.iter().find_map(first_image),
        Value::Object(map) => {
            if map.get("type").and_then(|t| t.as_str()) == Some("Image") {
                if let Some(url) = map.get("url").and_then(|u| u.as_str()).filter(|u| u.starts_with("data:image/")) {
                    let person = map.get("style").and_then(|s| s.as_str()).is_some_and(|s| s.eq_ignore_ascii_case("person"));
                    return Some((url.to_string(), person));
                }
            }
            for key in ["columns", "items", "images"] {
                if let Some(child) = map.get(key) {
                    if let Some(found) = first_image(child) {
                        return Some(found);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn parse_percent(s: &str) -> Option<u8> {
    let before = s.split('%').next()?;
    let digits: String = before.trim_end().chars().rev().take_while(|c| c.is_ascii_digit()).collect();
    let rev: String = digits.chars().rev().collect();
    rev.parse::<u8>().ok().filter(|n| *n <= 100)
}

fn decode_data_url(url: &str, max_px: u32) -> Option<Pixels> {
    let (_, b64) = url.split_once("base64,")?;
    let raw = decode_base64(b64)?;
    image::decode(&raw, max_px).ok()
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | val as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Used in tests or diagnostics to ensure path helpers compile cleanly.
#[allow(dead_code)]
fn _exists(p: &Path) -> bool {
    p.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_companion_json_fields_and_actions() {
        let sample = serde_json::json!({
            "speak": "Xiaomi 14 Ultra - Установлено подключение к компьютеру",
            "body": [
                {
                    "type": "ColumnSet",
                    "columns": [{
                        "type": "Column",
                        "selectAction": { "type": "Action.OpenUrl", "title": "Открыть экран телефона", "url": "ms-phone:remoting?deviceid=abc" }
                    }]
                },
                { "type": "TextBlock", "text": "Xiaomi 14 Ultra", "weight": "Bolder" },
                { "type": "Column", "tooltip": "Bluetooth на мобильном устройстве включен" },
                { "type": "TextBlock", "text": "26 %" },
                { "type": "Column", "selectAction": { "type": "Action.OpenUrl", "title": "Вызовы", "url": "ms-phone:calling?scenarioId=feature_calling" } },
                { "type": "Column", "selectAction": { "type": "Action.OpenUrl", "title": "Сообщения", "url": "ms-phone:messages?scenarioId=feature_messages" } },
                { "type": "Column", "selectAction": { "type": "Action.OpenUrl", "title": "Фотографии", "url": "ms-phone:photos?scenarioId=feature_photos" } },
                { "type": "Column", "selectAction": { "type": "Action.OpenUrl", "title": "Отправить файлы", "url": "ms-phone:filetransfer?ref=StartMenu" } },
                {
                    "type": "Container",
                    "items": [
                        { "type": "TextBlock", "text": "112" },
                        { "type": "TextBlock", "text": "Новых сообщений: 24" }
                    ],
                    "selectAction": {
                        "type": "Action.OpenUrl",
                        "title": "Новое сообщение от 112",
                        "url": "ms-phone:messages?targetnumber=%2b7112&scenarioId=recent_message"
                    }
                }
            ],
            "companionActions": [
                { "type": "Action.OpenUrl", "title": "Открыть", "url": "ms-phone:?ref=StartMenu" }
            ]
        });
        let mut p = RawPhone::default();
        parse_companion(&sample, &mut p);
        assert_eq!(p.device_name, "Xiaomi 14 Ultra");
        assert!(p.connected);
        assert_eq!(p.battery, Some(26));
        assert!(p.bluetooth);
        assert_eq!(p.screen_url.as_deref(), Some("ms-phone:remoting?deviceid=abc"));
        assert!(p.calls_url.starts_with("ms-phone:calling"));
        assert!(p.messages_url.starts_with("ms-phone:messages"));
        assert!(p.photos_url.starts_with("ms-phone:photos"));
        assert!(p.files_url.starts_with("ms-phone:filetransfer"));
        assert_eq!(p.recent.len(), 1);
        assert_eq!(p.recent[0].kind, RecentKind::Message);
        assert_eq!(p.recent[0].title, "112");
        assert_eq!(p.recent[0].sub, "Новых сообщений: 24");
    }

    #[test]
    fn disconnected_companion_marks_connected_false() {
        for speak in ["Xiaomi 14 Ultra - Отключено", "Xiaomi 14 Ultra - Нет подключения к компьютеру", "Xiaomi 14 Ultra - Offline", "Xiaomi 14 Ultra - Disconnected", ""]
        {
            let sample = serde_json::json!({ "speak": speak, "body": [] });
            let mut p = RawPhone::default();
            parse_companion(&sample, &mut p);
            assert!(!p.connected, "expected disconnected for {speak:?}");
        }
    }

    #[test]
    fn base64_decodes_cleanly() {
        assert_eq!(decode_base64("SGVsbG8=").as_deref(), Some(b"Hello".as_slice()));
        assert_eq!(decode_base64("YWJj").as_deref(), Some(b"abc".as_slice()));
    }
}
