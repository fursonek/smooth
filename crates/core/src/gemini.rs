//! Pure data types and helpers for chatting with the Gemini API.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const DEFAULT_MODEL: &str = "gemini-flash-latest";
pub const MODELS_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models?pageSize=200";
pub const MODELS: &[(&str, &str)] = &[
    ("gemini-flash-latest", "Gemini Flash (Latest)"),
    ("gemini-pro-latest", "Gemini Pro (Latest)"),
    ("gemini-3.8-flash", "Gemini 3.8 Flash"),
    ("gemini-3.5-flash", "Gemini 3.5 Flash"),
    ("gemini-3.5-flash-lite", "Gemini 3.5 Flash-Lite"),
    ("gemini-3.1-pro-preview", "Gemini 3.1 Pro Preview"),
    ("gemini-4-neon", "Gemini 4 Neon"),
    ("gemini-4-carbon", "Gemini 4 Carbon"),
    ("gemini-helium", "Gemini Helium"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
}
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

pub fn model_label<'a>(id: &'a str, fetched: &'a [ModelInfo]) -> &'a str {
    let trimmed = id.trim();
    if let Some(m) = fetched.iter().find(|m| m.id == trimmed) {
        return m.name.as_str();
    }
    model_name(trimmed)
}

pub fn short_model_label<'a>(id: &'a str, fetched: &'a [ModelInfo]) -> &'a str {
    let name = model_label(id, fetched);
    name.strip_prefix("Gemini ").unwrap_or(name)
}

fn is_non_chat_model(id: &str) -> bool {
    ["embedding", "imagen", "veo", "tts", "image", "audio", "robotics", "computer-use", "live", "decision", "aqa", "customtools"]
        .iter()
        .any(|kw| id.contains(kw))
}

fn is_legacy_or_snapshot(id: &str) -> bool {
    if id.starts_with("gemini-1.") || id.starts_with("gemini-2.0") {
        return true;
    }
    // Pinned numeric revisions such as -001, -002, -003.
    if let Some((_, tail)) = id.rsplit_once('-') {
        if tail.len() == 3 && tail.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
    }
    // Date-pinned snapshots such as -09-2025, -2025-05, -05-20.
    let parts: Vec<&str> = id.split('-').collect();
    if parts.len() >= 2 {
        let last = parts[parts.len() - 1];
        let prev = parts[parts.len() - 2];
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if (last.len() == 4 && digits(last) && prev.len() == 2 && digits(prev))
            || (last.len() == 2 && digits(last) && prev.len() == 4 && digits(prev))
            || (last.len() == 2 && digits(last) && prev.len() == 2 && digits(prev))
        {
            return true;
        }
    }
    false
}

/// Extracts a sortable leading version number (major, minor) from `gemini-<ver>-...`.
fn model_version(id: &str) -> (u32, u32) {
    let rest = id.strip_prefix("gemini-").unwrap_or("");
    let tok = rest.split('-').next().unwrap_or("");
    let mut nums = tok.split('.');
    let major = nums.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let minor = nums.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    (major, minor)
}

fn model_sort_key(m: &ModelInfo) -> (u8, std::cmp::Reverse<(u32, u32)>, &str) {
    let tier = match m.id.as_str() {
        "gemini-flash-latest" => 0,
        "gemini-pro-latest" => 1,
        id if id.ends_with("-latest") => 2,
        _ => 3,
    };
    (tier, std::cmp::Reverse(model_version(&m.id)), m.id.as_str())
}

/// Parses the response from `GET /v1beta/models` into active chat-capable Gemini models.
pub fn parse_models(body: &[u8]) -> Vec<ModelInfo> {
    let Ok(v) = serde_json::from_slice::<Value>(body) else {
        return Vec::new();
    };
    let Some(list) = v.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut all_chat = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in list {
        let Some(raw_name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let id = raw_name.strip_prefix("models/").unwrap_or(raw_name).trim();
        let id_low = id.to_ascii_lowercase();
        if !id_low.starts_with("gemini-") || is_non_chat_model(&id_low) {
            continue;
        }
        let supports_gen = item
            .get("supportedGenerationMethods")
            .and_then(Value::as_array)
            .is_some_and(|arr| arr.iter().any(|m| m.as_str() == Some("generateContent")));
        if !supports_gen || !seen.insert(id.to_string()) {
            continue;
        }
        let name = item
            .get("displayName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_string();
        all_chat.push(ModelInfo { id: id.to_string(), name });
    }
    let mut filtered: Vec<ModelInfo> = all_chat.iter().filter(|m| !is_legacy_or_snapshot(&m.id.to_ascii_lowercase())).cloned().collect();
    let mut out = if filtered.is_empty() { all_chat } else { std::mem::take(&mut filtered) };
    out.sort_by(|a, b| model_sort_key(a).cmp(&model_sort_key(b)));
    out
}

pub fn preferred_model(models: &[ModelInfo]) -> Option<&str> {
    if let Some(m) = models.iter().find(|m| m.id == "gemini-flash-latest") {
        return Some(m.id.as_str());
    }
    if let Some(m) = models.iter().find(|m| {
        let low = m.id.to_ascii_lowercase();
        low.contains("flash") && !low.contains("lite")
    }) {
        return Some(m.id.as_str());
    }
    models.first().map(|m| m.id.as_str())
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
        assert_eq!(request_url("gemini-3.8-flash"), "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.8-flash:streamGenerateContent?alt=sse");
        assert_eq!(request_url("  gemini-3.5-flash-lite  "), "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:streamGenerateContent?alt=sse");
        assert_eq!(request_url(""), "https://generativelanguage.googleapis.com/v1beta/models/gemini-flash-latest:streamGenerateContent?alt=sse");
        assert_eq!(request_url("../evil?key=x"), "https://generativelanguage.googleapis.com/v1beta/models/gemini-flash-latest:streamGenerateContent?alt=sse");
        assert_eq!(short_model_name("gemini-flash-latest"), "Flash (Latest)");
        assert_eq!(model_name("custom-model"), "custom-model");
        assert_eq!(model_name(""), "Gemini Flash (Latest)");
    }

    #[test]
    fn parse_models_filters_and_sorts_newest_first() {
        let payload = serde_json::json!({
            "models": [
                { "name": "models/gemini-2.0-flash", "displayName": "Gemini 2.0 Flash", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-1.5-pro", "displayName": "Gemini 1.5 Pro", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-2.5-flash-001", "displayName": "Gemini 2.5 Flash 001", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-2.5-flash-preview-09-2025", "displayName": "Gemini 2.5 Flash Sep", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-embedding-001", "displayName": "Embedding", "supportedGenerationMethods": ["embedContent"] },
                { "name": "models/gemini-2.5-flash-tts", "displayName": "TTS", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-3.5-flash-lite", "displayName": "Gemini 3.5 Flash-Lite", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-3.8-flash", "displayName": "Gemini 3.8 Flash", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-4-neon", "displayName": "Gemini 4 Neon", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-pro-latest", "displayName": "Gemini Pro Latest", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-flash-latest", "displayName": "Gemini Flash Latest", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-2.5-pro", "displayName": "Gemini 2.5 Pro", "supportedGenerationMethods": ["generateContent"] }
            ]
        });
        let got = parse_models(payload.to_string().as_bytes());
        let ids: Vec<&str> = got.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "gemini-flash-latest",
                "gemini-pro-latest",
                "gemini-4-neon",
                "gemini-3.8-flash",
                "gemini-3.5-flash-lite",
                "gemini-2.5-pro"
            ]
        );
        assert_eq!(preferred_model(&got), Some("gemini-flash-latest"));
        assert_eq!(short_model_label("gemini-3.8-flash", &got), "3.8 Flash");
        assert_eq!(model_label("gemini-4-neon", &got), "Gemini 4 Neon");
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
