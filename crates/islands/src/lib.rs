//! Clawd on the bar. To the rest of Smooth this is a plugin like any other, only that the program is Smooth itself: `smooth --clawd` prints a line when something has changed, and `smooth --clawd-hook` is what Claude Code runs.
pub mod art;
pub mod clawd;
mod connect;
pub mod hook;
pub mod wt;
use serde_json::{json, Value};
use std::io::Write;

/// Prints only what is new.
#[derive(Default)]
pub struct Voice(String);
impl Voice {
    pub fn say(&mut self, face: &Value) {
        let line = face.to_string();
        if line != self.0 {
            let mut out = std::io::stdout().lock();
            // Smooth is gone when nobody listens.
            if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() {
                std::process::exit(0);
            }
            self.0 = line;
        }
    }
}

pub fn sprite(rows: &[&str], colors: &[(&str, &str)]) -> Value {
    json!({ "rows": rows, "colors": colors.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>() })
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
