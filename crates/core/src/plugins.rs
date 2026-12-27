//! Plugins: programs of other people that say what an island shows. They only send words; Smooth paints them.
use crate::i18n::tr;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// The names met so far. An id is a place in this list, so that an island stays as small as a number.
static NAMES: Mutex<Vec<&'static str>> = Mutex::new(vec![]);
/// What it is in the settings: `plugin:name`.
const PREFIX: &str = "plugin:";
const ROWS: usize = 50;
/// Of a chart. A panel is not wide enough to tell more of them apart.
const POINTS: usize = 120;

/// A plugin, by the name of its folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Id(u16);
impl Id {
    /// Only letters, digits, `-` and `_`: the name becomes part of a path.
    pub fn new(folder: &str) -> Option<Id> {
        if !(1..=64).contains(&folder.len()) || !folder.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return None;
        }
        // To Windows it is the same folder either way.
        let name = folder.to_ascii_lowercase();
        let mut all = NAMES.lock().unwrap();
        let n = all.iter().position(|x| **x == name).unwrap_or_else(|| {
            all.push(name.leak());
            all.len() - 1
        });
        Some(Id(n.try_into().ok()?))
    }
    pub fn name(self) -> &'static str {
        NAMES.lock().unwrap()[self.0 as usize]
    }
    pub fn number(self) -> usize {
        self.0 as usize
    }
    pub fn at(number: usize) -> Option<Id> {
        (number < NAMES.lock().unwrap().len()).then_some(Id(number as u16))
    }
}
impl From<Id> for String {
    fn from(i: Id) -> String {
        format!("{PREFIX}{}", i.name())
    }
}
impl TryFrom<String> for Id {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Id, Self::Error> {
        s.strip_prefix(PREFIX).and_then(Id::new).ok_or("not a plugin")
    }
}

/// `plugin.toml`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub about: String,
    /// The program and what it is told.
    #[serde(default)]
    pub command: Vec<String>,
}
/// Or what is wrong with it.
pub fn manifest(id: Id, text: &str) -> Result<Manifest, String> {
    let mut m: Manifest = toml::from_str(text).map_err(|e| format!("plugin.toml: {}", e.message()))?;
    if m.command.first().is_none_or(|c| c.is_empty()) {
        return Err(tr("plugin.toml names no command").into());
    }
    clean(&mut m.name, 40);
    clean(&mut m.about, 120);
    if m.name.trim().is_empty() {
        m.name = id.name().into();
    }
    Ok(m)
}

/// What a plugin wants to be seen. Every message replaces the one before.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Face {
    /// An emoji, or a glyph of Segoe Fluent Icons.
    pub icon: String,
    pub text: String,
    #[serde(rename = "panel")]
    pub rows: Vec<Row>,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Row {
    pub title: String,
    pub sub: String,
    /// From 0 to 1, the oldest first. One number is a bar, more of them are a line.
    pub chart: Vec<f32>,
    /// Opened by a click.
    pub url: String,
    /// Without an address: what the plugin is told when it is clicked.
    pub id: String,
}

/// Reads one line; `None` when it is not a message.
pub fn face(line: &str) -> Option<Face> {
    let mut f: Face = serde_json::from_str(line.trim_start_matches('\u{feff}')).ok()?;
    clean(&mut f.icon, 12);
    clean(&mut f.text, 40);
    f.rows.truncate(ROWS);
    for r in &mut f.rows {
        clean(&mut r.title, 160);
        clean(&mut r.sub, 160);
        r.chart.drain(..r.chart.len().saturating_sub(POINTS));
        r.chart.iter_mut().for_each(|v| *v = v.clamp(0.0, 1.0));
        // Titles and addresses often come from the web, and Windows would start a program as readily as a page.
        if !(r.url.starts_with("https://") || r.url.starts_with("http://")) || r.url.contains(|c: char| c.is_control() || c.is_whitespace()) {
            r.url.clear();
        }
    }
    Some(f)
}
fn clean(s: &mut String, most: usize) {
    *s = s.chars().take(most).map(|c| if c.is_control() { ' ' } else { c }).collect();
}

/// The line that tells a plugin what was clicked.
pub fn click(id: &str) -> String {
    serde_json::json!({ "click": id }).to_string() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_folders_and_nothing_else() {
        let a = Id::new("Builds").unwrap();
        assert_eq!((Id::new("builds"), a.name(), Id::at(a.number())), (Some(a), "builds", Some(a)));
        assert_ne!(Id::new("other"), Some(a));
        for bad in ["", "..", "a/b", "a\\b", "C:", "a b", &"x".repeat(65)] {
            assert_eq!(Id::new(bad), None, "{bad}");
        }
        assert_eq!(Id::at(60_000), None);
    }
    #[test]
    fn a_manifest_needs_a_command() {
        let id = Id::new("builds").unwrap();
        let m = manifest(id, "command = [\"python\", \"main.py\"]").unwrap();
        assert_eq!((m.name.as_str(), m.command.len()), ("builds", 2));
        assert_eq!(manifest(id, "name = \"CI\"\ncommand = [\"x\"]").unwrap().name, "CI");
        for bad in ["", "name = \"x\"", "command = []", "command = [\"\"]", "command = \"x\"", "not toml ["] {
            assert!(manifest(id, bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn a_line_becomes_a_face() {
        let f = face("\u{feff}{\"icon\":\"🔨\",\"text\":\"3\\nbuilds\",\"panel\":[{\"title\":\"main\",\"url\":\"https://x.y/1\"},{\"title\":\"b\",\"id\":\"7\"}],\"new\":1}").unwrap();
        assert_eq!((f.icon.as_str(), f.text.as_str(), f.rows.len()), ("🔨", "3 builds", 2));
        assert_eq!((f.rows[0].url.as_str(), f.rows[1].id.as_str()), ("https://x.y/1", "7"));
        assert_eq!(face("Traceback (most recent call last):"), None);
        assert_eq!(face("{\"text\": 3}"), None);
        assert_eq!(face(&format!("{{\"text\":\"{}\"}}", "ż".repeat(500))).unwrap().text.chars().count(), 40);
    }
    #[test]
    fn a_chart_keeps_its_newest_numbers_between_0_and_1() {
        let chart = |list: &str| Some(face(&format!("{{\"panel\":[{{\"chart\":{list}}}]}}"))?.rows.remove(0).chart);
        assert_eq!(chart("[-3, 0.5, 1, 72, 1e300]"), Some(vec![0.0, 0.5, 1.0, 1.0, 1.0]));
        assert_eq!(chart("[]"), Some(vec![]));
        assert_eq!(chart("[\"a\"]"), None);
        let long = chart(&format!("[{}0.25]", "1,".repeat(500))).unwrap();
        assert_eq!((long.len(), long.last()), (POINTS, Some(&0.25)));
    }
    #[test]
    fn a_click_opens_pages_and_never_programs() {
        for bad in ["C:\\\\Windows\\\\System32\\\\calc.exe", "file:///c:/x.exe", "ms-settings:", "javascript:1", "https://a b"] {
            assert_eq!(face(&format!("{{\"panel\":[{{\"url\":\"{bad}\"}}]}}")).unwrap().rows[0].url, "", "{bad}");
        }
    }
    #[test]
    fn a_click_is_one_line() {
        assert_eq!(click("a\"\nb"), "{\"click\":\"a\\\"\\nb\"}\n");
    }
}
