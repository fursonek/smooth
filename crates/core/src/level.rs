//! A volume that is not the one of Windows: the channel of a mixer, a headset, a pair of speakers on the network. The program that
//! turns it says so, and the pill shows it.
use serde_json::Value;

/// Marks the `WM_COPYDATA` that carries one, so that nothing else is taken for it.
pub const MARK: usize = 0x4C45_5645;
/// Nobody has more than this to say about a volume.
const LONGEST: usize = 1024;
const NAME: usize = 40;

#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub name: String,
    /// 0–1.
    pub value: f32,
    pub muted: bool,
}

/// Reads `{"name": "Music", "value": 0.62}`, with `"muted": true` if it is. It comes from another program, so it may be anything.
pub fn parse(bytes: &[u8]) -> Option<Level> {
    if bytes.len() > LONGEST {
        return None;
    }
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let name = v.get("name")?.as_str()?.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(NAME).collect();
    let value = v.get("value")?.as_f64()?.clamp(0.0, 1.0) as f32;
    let muted = v.get("muted").and_then(Value::as_bool).unwrap_or(false);
    (!name.is_empty()).then_some(Level { name, value, muted })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn level(name: &str, value: f32, muted: bool) -> Option<Level> {
        Some(Level { name: name.into(), value, muted })
    }

    #[test]
    fn what_a_program_sends() {
        assert_eq!(parse(br#"{"name":"Music","value":0.5}"#), level("Music", 0.5, false));
        assert_eq!(parse(r#"{"name":"Écouteurs","value":1,"muted":true,"more":[]}"#.as_bytes()), level("Écouteurs", 1.0, true));
    }
    #[test]
    fn too_loud_too_long_and_on_two_lines() {
        assert_eq!(parse(br#"{"name":"a","value":62}"#), level("a", 1.0, false));
        assert_eq!(parse(br#"{"name":"a","value":-3}"#), level("a", 0.0, false));
        assert_eq!(parse(b"{\"name\":\" Line\\n\\tin\\u0000 \",\"value\":0}"), level("Line in", 0.0, false));
        let long = format!(r#"{{"name":"{}","value":0}}"#, "ż".repeat(200));
        assert_eq!(parse(long.as_bytes()).unwrap().name.chars().count(), NAME);
    }
    #[test]
    fn nothing_to_show() {
        for s in ["", "Music", "{}", r#"{"name":"Music"}"#, r#"{"name":" ","value":0.5}"#, r#"{"name":"Music","value":"loud"}"#, r#"{"name":7,"value":0.5}"#] {
            assert_eq!(parse(s.as_bytes()), None, "{s}");
        }
        assert_eq!(parse(&[0xFF, 0xFE, 0]), None);
        assert_eq!(parse(format!(r#"{{"name":"a","value":0{}}}"#, " ".repeat(LONGEST)).as_bytes()), None);
    }
}
