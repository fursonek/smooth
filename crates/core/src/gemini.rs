//! Pure data types and helpers for chatting with the Gemini API.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const MAX_MESSAGES: usize = 100;
pub const KEY_FILE: &str = "gemini.key";
pub const HISTORY_FILE: &str = "gemini.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Model,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub text: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    pub messages: Vec<Message>,
}

impl History {
    pub fn push(&mut self, msg: Message) {
        self.messages.push(msg);
        if self.messages.len() > MAX_MESSAGES {
            let extra = self.messages.len() - MAX_MESSAGES;
            self.messages.drain(..extra);
        }
    }
}

/// A configurable global keyboard shortcut to toggle the Gemini chat panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u16,
}

impl Shortcut {
    pub fn parse(raw: &str) -> Option<Shortcut> {
        let mut s = Shortcut { ctrl: false, alt: false, shift: false, win: false, vk: 0 };
        let mut has_key = false;
        for part in raw.split('+').map(str::trim) {
            if part.is_empty() {
                return None;
            }
            let low = part.to_ascii_lowercase();
            match low.as_str() {
                "ctrl" | "control" => {
                    if s.ctrl {
                        return None;
                    }
                    s.ctrl = true;
                }
                "alt" => {
                    if s.alt {
                        return None;
                    }
                    s.alt = true;
                }
                "shift" => {
                    if s.shift {
                        return None;
                    }
                    s.shift = true;
                }
                "win" | "super" | "meta" => {
                    if s.win {
                        return None;
                    }
                    s.win = true;
                }
                k => {
                    if has_key {
                        return None;
                    }
                    s.vk = parse_vk(k)?;
                    has_key = true;
                }
            }
        }
        let is_fn = (0x70..=0x7B).contains(&s.vk);
        (has_key && (s.ctrl || s.alt || s.win || is_fn)).then_some(s)
    }

    pub fn pack(self) -> u32 {
        (self.vk as u32) | ((self.ctrl as u32) << 16) | ((self.alt as u32) << 17) | ((self.shift as u32) << 18) | ((self.win as u32) << 19)
    }

    pub fn unpack(bits: u32) -> Option<Shortcut> {
        let vk = (bits & 0xFFFF) as u16;
        if vk == 0 {
            return None;
        }
        Some(Shortcut { vk, ctrl: (bits >> 16) & 1 != 0, alt: (bits >> 17) & 1 != 0, shift: (bits >> 18) & 1 != 0, win: (bits >> 19) & 1 != 0 })
    }

    pub fn format(self) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(5);
        if self.ctrl {
            parts.push("Ctrl".into());
        }
        if self.alt {
            parts.push("Alt".into());
        }
        if self.shift {
            parts.push("Shift".into());
        }
        if self.win {
            parts.push("Win".into());
        }
        parts.push(vk_name(self.vk));
        parts.join("+")
    }
}

fn parse_vk(k: &str) -> Option<u16> {
    if k.len() == 1 {
        let b = k.as_bytes()[0];
        if b.is_ascii_alphabetic() {
            return Some(b.to_ascii_uppercase() as u16);
        }
        if b.is_ascii_digit() {
            return Some(b as u16);
        }
        return None;
    }
    if let Some(rest) = k.strip_prefix('f') {
        if let Ok(n) = rest.parse::<u16>() {
            if (1..=12).contains(&n) {
                return Some(0x70 + n - 1);
            }
        }
    }
    Some(match k {
        "space" => 0x20,
        "tab" => 0x09,
        "enter" => 0x0D,
        "esc" | "escape" => 0x1B,
        "insert" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pgup" | "pageup" => 0x21,
        "pgdn" | "pagedown" => 0x22,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        _ => return None,
    })
}

fn vk_name(vk: u16) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
        0x20 => "Space".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x1B => "Esc".into(),
        0x2D => "Insert".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x26 => "Up".into(),
        0x28 => "Down".into(),
        0x25 => "Left".into(),
        0x27 => "Right".into(),
        _ => format!("0x{vk:X}"),
    }
}

/// Validates and trims a Gemini model ID so it is safe to embed in a request path.
pub fn sanitize_model(model: &str) -> Option<&str> {
    let m = model.trim();
    (!m.is_empty() && m.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))).then_some(m)
}

pub fn request_url(model: &str) -> Option<String> {
    sanitize_model(model).map(|m| format!("https://generativelanguage.googleapis.com/v1beta/models/{m}:streamGenerateContent?alt=sse"))
}

/// Builds the JSON request body for `streamGenerateContent`.
/// Skips error entries and empty messages, and merges adjacent turns of the same role.
pub fn request_body(messages: &[Message]) -> String {
    let mut contents: Vec<(&str, String)> = Vec::new();
    for m in messages {
        let role = match m.role {
            Role::User => "user",
            Role::Model => "model",
            Role::Error => continue,
        };
        if m.text.trim().is_empty() {
            continue;
        }
        if let Some((_, last_text)) = contents.last_mut().filter(|(r, _)| *r == role) {
            last_text.push_str("\n\n");
            last_text.push_str(&m.text);
        } else {
            contents.push((role, m.text.clone()));
        }
    }
    let items: Vec<Value> = contents
        .into_iter()
        .map(|(role, text)| {
            json!({
                "role": role,
                "parts": [{ "text": text }]
            })
        })
        .collect();
    json!({ "contents": items }).to_string()
}

/// Incremental SSE line parser tolerant to split UTF-8 byte chunks and CRLF/LF line endings.
#[derive(Default)]
pub struct SseParser {
    buf: Vec<u8>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = self.buf.drain(..=pos).collect();
            if let Some(text) = parse_sse_line(&line_bytes) {
                out.push(text);
            }
        }
        out
    }

    pub fn finish(&mut self) -> Vec<String> {
        if self.buf.is_empty() {
            return Vec::new();
        }
        let line_bytes = std::mem::take(&mut self.buf);
        parse_sse_line(&line_bytes).into_iter().collect()
    }
}

fn parse_sse_line(raw: &[u8]) -> Option<String> {
    let line = String::from_utf8_lossy(raw);
    let line = line.trim_end_matches(['\r', '\n']);
    let data = line.strip_prefix("data:")?.trim();
    if data.is_empty() || data == "[DONE]" {
        return None;
    }
    extract_text(data)
}

fn extract_text(json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json).ok()?;
    let parts = v.get("candidates")?.get(0)?.get("content")?.get("parts")?.as_array()?;
    let mut out = String::new();
    for part in parts {
        if part.get("thought").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        if let Some(t) = part.get("text").and_then(Value::as_str) {
            out.push_str(t);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn truncate_chars(s: &str, max: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{}…", head.trim_end())
    } else {
        head
    }
}

pub fn parse_error(status: u32, body: &[u8]) -> String {
    if let Ok(v) = serde_json::from_slice::<Value>(body) {
        if let Some(msg) = v.get("error").and_then(|e| e.get("message")).and_then(Value::as_str) {
            let trimmed = msg.trim();
            if !trimmed.is_empty() {
                return truncate_chars(trimmed, 240);
            }
        }
    }
    format!("HTTP {status}")
}

/// Compact single-line plain-text preview for toast notifications.
pub fn preview(text: &str) -> String {
    let mut cleaned = Vec::new();
    for raw_line in text.lines() {
        let mut line = raw_line.trim();
        while let Some(rest) = line.strip_prefix('#') {
            line = rest.trim_start();
        }
        if !line.is_empty() {
            cleaned.push(line);
        }
    }
    let joined = cleaned.join(" ").replace("**", "").replace("__", "").replace('`', "");
    let collapsed = joined.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&collapsed, 140)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_parse_format_and_pack_round_trip() {
        let s = Shortcut::parse("ctrl + alt + g").unwrap();
        assert_eq!(s.format(), "Ctrl+Alt+G");
        assert_eq!(Shortcut::unpack(s.pack()), Some(s));

        let w = Shortcut::parse("super+shift+g").unwrap();
        assert_eq!(w.format(), "Shift+Win+G");
        assert_eq!(Shortcut::unpack(w.pack()), Some(w));

        let sp = Shortcut::parse("Alt+Space").unwrap();
        assert_eq!(sp.format(), "Alt+Space");
        assert_eq!(sp.vk, 0x20);

        let f12 = Shortcut::parse("f12").unwrap();
        assert_eq!(f12.format(), "F12");
        assert_eq!(f12.vk, 0x7B);

        assert_eq!(Shortcut::unpack(0), None);
        for bad in ["", "   ", "g", "shift+a", "ctrl+ctrl+a", "ctrl+a+b", "ctrl+unknown", "ctrl+"] {
            assert_eq!(Shortcut::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn sanitize_and_request_url_validate_model_ids() {
        assert_eq!(sanitize_model("  gemini-2.5-flash  "), Some("gemini-2.5-flash"));
        assert_eq!(request_url("gemini-2.5-pro").as_deref(), Some("https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse"));
        assert_eq!(sanitize_model("my_model.v2-preview"), Some("my_model.v2-preview"));
        assert_eq!(sanitize_model(""), None);
        assert_eq!(sanitize_model("   "), None);
        assert_eq!(sanitize_model("gemini flash"), None);
        assert_eq!(request_url("../evil?key=x"), None);
    }

    #[test]
    fn request_body_skips_errors_empties_and_merges_adjacent_roles() {
        let msgs = vec![
            Message { role: Role::User, text: "Hello".into(), at: 1 },
            Message { role: Role::Error, text: "timeout".into(), at: 2 },
            Message { role: Role::User, text: "Are you there?".into(), at: 3 },
            Message { role: Role::Model, text: "   ".into(), at: 4 },
            Message { role: Role::Model, text: "Yes!".into(), at: 5 },
        ];
        let v: Value = serde_json::from_str(&request_body(&msgs)).unwrap();
        let contents = v["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 2);
        assert_eq!(contents[0]["role"], "user");
        assert_eq!(contents[0]["parts"][0]["text"], "Hello\n\nAre you there?");
        assert_eq!(contents[1]["role"], "model");
        assert_eq!(contents[1]["parts"][0]["text"], "Yes!");
    }

    #[test]
    fn sse_parser_handles_split_utf8_crlf_done_and_thoughts() {
        let mut p = SseParser::new();
        let line1 = b"data: {\"candidates\":[{\"content\":{\"parts\":[{\"thought\":true,\"text\":\"hmm\"},{\"text\":\"Caf\xc3\xa9 \"}]}}]}\r\n";
        let mid = line1.len() - 4;
        assert!(p.push(&line1[..mid]).is_empty());
        assert_eq!(p.push(&line1[mid..]), vec!["Café "]);
        // Split right inside the two-byte UTF-8 sequence for 'é'
        let line2 = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"crème\"}]}}]}\n".as_bytes();
        let split = line2.iter().position(|&b| b == 0xc3).unwrap() + 1;
        assert!(p.push(&line2[..split]).is_empty());
        assert_eq!(p.push(&line2[split..]), vec!["crème"]);
        assert!(p.push(b"data: [DONE]\n").is_empty());
        assert!(p.push(b": keepalive\n").is_empty());
        // Trailing line without newline handled by finish()
        assert!(p.push(b"data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"!\"}]}}]}").is_empty());
        assert_eq!(p.finish(), vec!["!"]);
    }

    #[test]
    fn parse_error_reads_json_message_or_falls_back_to_status() {
        let body = br#"{"error":{"code":400,"message":"  API key not valid.  "}}"#;
        assert_eq!(parse_error(400, body), "API key not valid.");
        assert_eq!(parse_error(503, b"service unavailable"), "HTTP 503");
        let long = format!(r#"{{"error":{{"message":"{}"}}}}"#, "a".repeat(300));
        let parsed = parse_error(400, long.as_bytes());
        assert!(parsed.ends_with('…') && parsed.chars().count() == 241);
    }

    #[test]
    fn preview_strips_markdown_and_truncates() {
        assert_eq!(preview("## Title\n\nHere is **bold** and `code`!\n__Next__"), "Title Here is bold and code! Next");
        let long = "word ".repeat(50);
        let p = preview(&long);
        assert!(p.ends_with('…') && p.chars().count() <= 141);
    }

    #[test]
    fn history_caps_at_max_messages() {
        let mut h = History::default();
        for i in 0..(MAX_MESSAGES as i64 + 5) {
            h.push(Message { role: Role::User, text: format!("m{i}"), at: i });
        }
        assert_eq!(h.messages.len(), MAX_MESSAGES);
        assert_eq!(h.messages.first().unwrap().text, "m5");
        assert_eq!(h.messages.last().unwrap().text, format!("m{}", MAX_MESSAGES + 4));
    }
}
