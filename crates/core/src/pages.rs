//! What the extension in the browser says about the tabs that play. `extension/background.js` is the other end.
use serde::Deserialize;

/// One tab with something to play.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Page {
    pub tab: u32,
    pub title: String,
    pub artist: String,
    pub host: String,
    pub playing: bool,
    /// Seconds.
    pub position: f64,
    pub duration: f64,
    pub rate: f64,
    pub next: bool,
    pub prev: bool,
    pub seek: bool,
    /// Keys of pictures that came before.
    pub cover: Option<String>,
    pub icon: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Message {
    /// Which browser, by the name of its program.
    Hello {
        browser: String,
    },
    Players {
        players: Vec<Page>,
    },
    /// In base64.
    Picture {
        key: String,
        data: String,
    },
}

/// Larger than any picture the extension makes.
const LONGEST: usize = 4 << 20;
/// More tabs than anybody could choose from.
const MOST: usize = 24;

/// What comes from a web page is not to be trusted with more than a line of text and sensible numbers.
pub fn read(json: &[u8]) -> Option<Message> {
    let mut m = serde_json::from_slice(json).ok()?;
    if let Message::Players { players } = &mut m {
        players.truncate(MOST);
        for p in players {
            for s in [&mut p.title, &mut p.artist, &mut p.host] {
                *s = s.chars().filter(|c| !c.is_control()).take(300).collect::<String>().trim().to_string();
            }
            let sane = |v: f64| if v.is_finite() { v.clamp(0.0, 1e7) } else { 0.0 };
            (p.position, p.duration) = (sane(p.position), sane(p.duration));
            p.rate = if p.rate.is_finite() && p.rate > 0.0 { p.rate.min(16.0) } else { 1.0 };
        }
    }
    Some(m)
}

/// Something else is speaking.
#[derive(Debug, PartialEq)]
pub struct Stranger;

/// Browsers put the length in front of each message, in four bytes. Takes the next one if all of it is there.
pub fn next(buf: &mut Vec<u8>) -> Result<Option<Vec<u8>>, Stranger> {
    let Some(head) = buf.first_chunk::<4>() else { return Ok(None) };
    let n = u32::from_le_bytes(*head) as usize;
    if n > LONGEST {
        return Err(Stranger);
    }
    if buf.len() < 4 + n {
        return Ok(None);
    }
    let rest = buf.split_off(4 + n);
    let mut one = std::mem::replace(buf, rest);
    one.drain(..4);
    Ok(Some(one))
}

/// Something to do in a tab, the way browsers want it.
pub fn command(tab: u32, action: &str, value: f64) -> Vec<u8> {
    let text = serde_json::json!({ "tab": tab, "action": action, "value": value }).to_string();
    let mut out = (text.len() as u32).to_le_bytes().to_vec();
    out.extend(text.as_bytes());
    out
}

pub fn base64(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    for four in s.chunks(4) {
        let mut v = 0u32;
        for c in four {
            let six = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            };
            v = v << 6 | six as u32;
        }
        if four.len() == 1 {
            return None;
        }
        v <<= 6 * (4 - four.len());
        out.extend(&v.to_be_bytes()[1..four.len()]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages() {
        let m = read(br#"{"type":"players","players":[{"tab":7,"title":"  Rain\n ","host":"youtube.com","playing":true,"position":3.5,"rate":0,"cover":"p1","icon":null}]}"#);
        let Some(Message::Players { players }) = m else { panic!() };
        let p = &players[0];
        assert_eq!((p.tab, p.title.as_str(), p.rate, p.cover.as_deref(), p.icon.as_deref()), (7, "Rain", 1.0, Some("p1"), None));
        assert_eq!(read(br#"{"type":"hello","browser":"brave"}"#), Some(Message::Hello { browser: "brave".into() }));
        for wrong in ["", "{}", r#"{"type":"other"}"#, r#"{"type":"players","players":[{"tab":-1}]}"#] {
            assert_eq!(read(wrong.as_bytes()), None);
        }
    }
    #[test]
    fn pieces_become_messages() {
        let whole = [command(1, "play", 0.0), command(2, "seek", 1.5)].concat();
        let (mut buf, mut got) = (vec![], vec![]);
        for b in whole {
            buf.push(b);
            while let Ok(Some(m)) = next(&mut buf) {
                got.push(serde_json::from_slice::<serde_json::Value>(&m).unwrap());
            }
        }
        assert_eq!((got.len(), got[1]["tab"].as_u64(), got[1]["value"].as_f64()), (2, Some(2), Some(1.5)));
        assert_eq!(next(&mut b"GET / HTTP/1.1".to_vec()), Err(Stranger));
    }
    #[test]
    fn base64_with_and_without_padding() {
        for (s, v) in [("", ""), ("Zg==", "f"), ("Zm8=", "fo"), ("Zm8", "fo"), ("Zm9v", "foo"), ("Zm9vYmFy", "foobar")] {
            assert_eq!(base64(s).unwrap(), v.as_bytes());
        }
        assert_eq!((base64("Z"), base64("Zm 9")), (None, None));
    }
}
