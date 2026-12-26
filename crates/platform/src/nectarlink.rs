//! Client for NectarLink's local authenticated HTTP/JSON API (`127.0.0.1:<port>`).
//! Auto-discovers `<LOCALAPPDATA>\Nectarlink\api-token.json` and the installed NectarLink binary.
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub device_id: String,
    pub device_name: String,
    pub online: bool,
    pub link: String,
    pub battery: Option<u8>,
    pub charging: bool,
    pub ringing: bool,
    pub dnd: Option<bool>,
    pub flashlight: Option<bool>,
    pub ringer: String,
    pub screen: bool,
    pub webcam: bool,
    pub pc_audio: bool,
    pub phone_audio: bool,
    pub private_allowed: bool,
    pub feed: Vec<FeedItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedItem {
    pub app: String,
    pub title: String,
    pub body: String,
    pub timestamp: i64,
    pub unread: u32,
}

#[derive(Clone, Debug)]
pub enum Action {
    Ring(String, bool),
    Session(String, String, bool),
    Camera(String, String),
    Toggle(String, String, bool),
    Ringer(String, String),
    SendFiles(String, Vec<String>),
    SendClipboard(String, String),
}

#[derive(Deserialize)]
struct TokenFile {
    port: u16,
    token: String,
}

fn token_file() -> Option<TokenFile> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    for dir in ["Nectarlink", "NectarLink"] {
        let p = local.join(dir).join("api-token.json");
        if let Ok(text) = std::fs::read_to_string(&p) {
            if let Ok(tf) = serde_json::from_str::<TokenFile>(&text) {
                if tf.port > 0 && !tf.token.is_empty() {
                    return Some(tf);
                }
            }
        }
    }
    None
}

/// Auto-discover the installed NectarLink desktop executable on Windows.
pub fn find_exe() -> Option<String> {
    let mut candidates = vec![];
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        candidates.push(local.join(r"Programs\NectarLink\nectarlink.exe"));
        candidates.push(local.join(r"Programs\Nectarlink\nectarlink.exe"));
    }
    if let Some(pf) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
        candidates.push(pf.join(r"NectarLink\nectarlink.exe"));
    }
    candidates.into_iter().find(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned())
}

fn request(tf: &TokenFile, method: &str, path: &str, body: Option<&str>) -> Option<Value> {
    let addr = SocketAddr::from(([127, 0, 0, 1], tf.port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(600)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let payload = body.unwrap_or("");
    let req = if body.is_some() {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            tf.port,
            tf.token,
            payload.len()
        )
    } else {
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n", tf.port, tf.token)
    };
    stream.write_all(req.as_bytes()).ok()?;
    let mut buf = Vec::with_capacity(4096);
    stream.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let (_, json_part) = text.split_once("\r\n\r\n")?;
    let json_part = json_part.trim();
    // Handle chunked transfer encoding if present.
    let body_str = if !json_part.starts_with('{') && !json_part.starts_with('[') { decode_chunked(json_part).unwrap_or_else(|| json_part.to_string()) } else { json_part.to_string() };
    serde_json::from_str(&body_str).ok()
}

fn decode_chunked(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = s;
    loop {
        let (hex, after) = rest.split_once("\r\n")?;
        let n = usize::from_str_radix(hex.trim(), 16).ok()?;
        if n == 0 {
            break;
        }
        if after.len() < n {
            return None;
        }
        out.push_str(&after[..n]);
        rest = after[n..].strip_prefix("\r\n").unwrap_or(&after[n..]);
    }
    Some(out)
}

/// Poll NectarLink's local API for the active paired phone, sessions, toggles, and feed.
pub fn poll() -> Option<Snapshot> {
    let tf = token_file()?;
    let devs = request(&tf, "GET", "/v1/devices", None)?;
    if !devs.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let list = devs.get("devices").and_then(Value::as_array)?;
    let Some(d) = list.iter().find(|d| d.get("online").and_then(Value::as_bool).unwrap_or(false)).or_else(|| list.first()) else {
        return Some(Snapshot { device_name: "NectarLink".into(), online: false, ..Default::default() });
    };
    let id = d.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let nickname = d.get("nickname").and_then(Value::as_str).unwrap_or("").trim();
    let name = if !nickname.is_empty() { nickname.to_string() } else { d.get("name").and_then(Value::as_str).unwrap_or("Phone").to_string() };
    let online = d.get("online").and_then(Value::as_bool).unwrap_or(false);
    let link = d.get("link").and_then(Value::as_str).unwrap_or("").to_string();
    let battery = d.get("battery").and_then(|b| b.get("level")).and_then(Value::as_u64).map(|v| v.min(100) as u8);
    let charging = d.get("battery").and_then(|b| b.get("charging")).and_then(Value::as_bool).unwrap_or(false);
    let ringing = d.get("ringing").and_then(Value::as_bool).unwrap_or(false);
    let ctrl_state = d.get("controls").and_then(|c| c.get("state"));
    let dnd = ctrl_state.and_then(|s| s.get("dnd")).and_then(Value::as_bool);
    let flashlight = ctrl_state.and_then(|s| s.get("flashlight")).and_then(Value::as_bool);
    let ringer = ctrl_state.and_then(|s| s.get("ringer")).and_then(Value::as_str).unwrap_or("").to_string();
    let private_allowed = devs.get("privateMessages").and_then(Value::as_bool).unwrap_or(false);

    let (mut screen, mut webcam, mut pc_audio, mut phone_audio) = (false, false, false, false);
    if let Some(sess) = request(&tf, "GET", "/v1/sessions", None) {
        if let Some(sd) = sess.get("devices").and_then(Value::as_array).and_then(|a| a.iter().find(|x| x.get("id").and_then(Value::as_str) == Some(id.as_str()))) {
            let active = |k: &str| matches!(sd.get(k).and_then(Value::as_str), Some("showing" | "streaming" | "enabled" | "asking"));
            screen = active("screen");
            webcam = active("webcam");
            pc_audio = active("pc_audio");
            phone_audio = active("phone_audio");
        }
    }

    let mut feed = vec![];
    if private_allowed && !id.is_empty() {
        if let Some(notes) = request(&tf, "GET", &format!("/v1/notifications?device={id}&limit=12"), None) {
            for n in notes.get("notifications").and_then(Value::as_array).into_iter().flatten() {
                feed.push(FeedItem {
                    app: n.get("appName").and_then(Value::as_str).unwrap_or("Phone").to_string(),
                    title: n.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
                    body: n.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
                    timestamp: n.get("timestamp").and_then(Value::as_i64).unwrap_or(0),
                    unread: 0,
                });
            }
        }
        if let Some(msgs) = request(&tf, "GET", &format!("/v1/messages?device={id}"), None) {
            for t in msgs.get("threads").and_then(Value::as_array).into_iter().flatten().take(8) {
                let unread = t.get("unread").and_then(Value::as_u64).unwrap_or(0) as u32;
                feed.push(FeedItem {
                    app: t.get("appName").and_then(Value::as_str).unwrap_or("SMS").to_string(),
                    title: t.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
                    body: t.get("lastMessage").and_then(Value::as_str).unwrap_or("").to_string(),
                    timestamp: t.get("timestamp").and_then(Value::as_i64).unwrap_or(0),
                    unread,
                });
            }
        }
        feed.sort_by_key(|a| std::cmp::Reverse(a.timestamp));
    }

    Some(Snapshot { device_id: id, device_name: name, online, link, battery, charging, ringing, dnd, flashlight, ringer, screen, webcam, pc_audio, phone_audio, private_allowed, feed })
}

/// Send an action to NectarLink's local API. Returns `true` on HTTP 200 `{ "ok": true }`.
pub fn act(action: Action) -> bool {
    let Some(tf) = token_file() else { return false };
    let (path, body) = match action {
        Action::Ring(device, on) => ("/v1/ring", json!({ "device": device, "on": on })),
        Action::Session(device, kind, on) => ("/v1/session", json!({ "device": device, "kind": kind, "on": on })),
        Action::Camera(device, mode) => ("/v1/camera", json!({ "device": device, "mode": mode })),
        Action::Toggle(device, id, on) => ("/v1/phone-toggle", json!({ "device": device, "id": id, "on": on })),
        Action::Ringer(device, mode) => ("/v1/phone-toggle", json!({ "device": device, "id": "ringer", "mode": mode })),
        Action::SendFiles(device, paths) => ("/v1/send", json!({ "device": device, "paths": paths })),
        Action::SendClipboard(device, text) => ("/v1/clipboard", json!({ "device": device, "text": text })),
    };
    request(&tf, "POST", path, Some(&body.to_string())).and_then(|v| v.get("ok").and_then(Value::as_bool)).unwrap_or(false)
}
