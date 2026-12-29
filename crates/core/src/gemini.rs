//! Pure data types and helpers for chatting with the Gemini API.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const DEFAULT_MODEL: &str = "gemini-2.5-flash";
pub const MODELS: &[(&str, &str)] = &[
    ("gemini-2.5-flash", "Gemini 2.5 Flash"),
    ("gemini-2.5-pro", "Gemini 2.5 Pro"),
    ("gemini-2.5-flash-lite", "Gemini 2.5 Flash-Lite"),
    ("gemini-2.0-flash", "Gemini 2.0 Flash"),
];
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

pub fn model_name(id: &str) -> &str {
    let id = id.trim();
    if let Some((_, name)) = MODELS.iter().find(|(m, _)| *m == id) {
        name
    } else if !id.is_empty() {
        id
    } else {
        MODELS[0].1
    }
}

pub fn short_model_name(id: &str) -> &str {
    let name = model_name(id);
    name.strip_prefix("Gemini ").unwrap_or(name)
}

pub fn sanitize_model(model: &str) -> &str {
    let m = model.trim();
    if !m.is_empty() && m.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_')) {
        m
    } else {
        DEFAULT_MODEL
    }
}

pub fn request_url(model: &str) -> String {
    format!("https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse", sanitize_model(model))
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
    fn url_sanitizes_model_name() {
        assert_eq!(request_url("gemini-2.5-pro"), "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse");
        assert_eq!(request_url("  gemini-2.5-flash-lite  "), "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash-lite:streamGenerateContent?alt=sse");
        assert_eq!(request_url(""), "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse");
        assert_eq!(request_url("../evil?key=x"), "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse");
        assert_eq!(short_model_name("gemini-2.5-flash"), "2.5 Flash");
        assert_eq!(model_name("custom-model"), "custom-model");
        assert_eq!(model_name(""), "Gemini 2.5 Flash");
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
