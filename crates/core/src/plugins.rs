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
        Self::intern(folder.to_ascii_lowercase())
    }
    /// A member is only a configuration key. Only its owner may be used as a path.
    pub fn member(self, key: &str) -> Option<Id> {
        let folder = self.name();
        if folder.contains(':') || !(1..=32).contains(&key.len()) || !key.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_') {
            return None;
        }
        Self::intern(format!("{folder}:{key}"))
    }
    fn intern(name: String) -> Option<Id> {
        let mut all = NAMES.lock().unwrap();
        if let Some(n) = all.iter().position(|x| **x == name) {
            return Some(Id(n as u16));
        }
        let id = Id(all.len().try_into().ok()?);
        all.push(name.leak());
        Some(id)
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
        let name = s.strip_prefix(PREFIX).ok_or("not a plugin")?;
        match name.split_once(':') {
            Some((folder, key)) => Id::new(folder).and_then(|id| id.member(key)),
            None => Id::new(name),
        }
        .ok_or("not a plugin")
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
    /// Omitted: a persistent stream. Zero: once and on clicks. Otherwise the delay after a successful snapshot.
    pub refresh_seconds: Option<u32>,
    /// Streams can opt into visibility changes without changing the input of older plugins.
    #[serde(default)]
    pub visibility: bool,
    /// Optional members of one shared stream. Expanded when discovering plugins.
    #[serde(default)]
    pub islands: Option<Vec<Member>>,
    #[serde(skip)]
    pub shared: Option<(Id, Member)>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Member {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub every: u32,
}

impl Manifest {
    pub fn expand(mut self, owner: Id) -> Vec<(Id, Manifest)> {
        let Some(members) = self.islands.take() else { return vec![(owner, self)] };
        members
            .into_iter()
            .filter_map(|m| {
                let id = owner.member(&m.id)?;
                Some((id, Manifest { name: m.name.clone(), shared: Some((owner, m)), ..self.clone() }))
            })
            .collect()
    }
}
/// Or what is wrong with it.
pub fn manifest(id: Id, text: &str) -> Result<Manifest, String> {
    let mut m: Manifest = toml::from_str(text).map_err(|e| format!("plugin.toml: {}", e.message()))?;
    if m.command.first().is_none_or(|c| c.is_empty()) {
        return Err(tr("plugin.toml names no command").into());
    }
    if !matches!(m.refresh_seconds, None | Some(0 | 30..=86400)) {
        return Err("plugin.toml: refresh_seconds = 0 | 30..86400".into());
    }
    if m.visibility && m.refresh_seconds.is_some() {
        return Err("plugin.toml: visibility requires a stream".into());
    }
    if let Some(members) = &mut m.islands {
        if !(1..=16).contains(&members.len()) || m.refresh_seconds.is_some() || m.visibility {
            return Err("plugin.toml: expected 1–16 islands without refresh_seconds or visibility".into());
        }
        let mut seen = std::collections::HashSet::new();
        for item in members {
            clean(&mut item.name, 40);
            if item.name.trim().is_empty() || item.every > 86400 || !seen.insert(&item.id) || id.member(&item.id).is_none() {
                return Err("plugin.toml: invalid or duplicate island (id, name, every)".into());
            }
        }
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
    /// Optional short label on upright bars, and a native progress ring.
    pub compact: String,
    pub ring: Option<f32>,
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
    Some(normalize(serde_json::from_str(line.trim_start_matches('\u{feff}')).ok()?))
}
/// Only return updates for enabled members of this process. Never intern names from stdout.
pub fn replies(line: &str, allowed: &[(Id, Member)]) -> Vec<(Id, Face)> {
    let Ok(mut root) = serde_json::from_str::<serde_json::Value>(line) else { return vec![] };
    let Some(updates) = root.get_mut("updates").and_then(|u| u.as_object_mut()) else { return vec![] };
    allowed
        .iter()
        .filter_map(|(id, m)| {
            let value = updates.remove(&m.id)?;
            if !value.is_object() {
                return None;
            }
            Some((*id, normalize(serde_json::from_value(value).ok()?)))
        })
        .collect()
}
fn normalize(mut f: Face) -> Face {
    clean(&mut f.icon, 12);
    clean(&mut f.text, 40);
    clean(&mut f.compact, 8);
    f.ring = f.ring.map(|v| v.clamp(0.0, 1.0));
    f.rows.truncate(ROWS);
    if f.rows.capacity() > ROWS * 2 {
        f.rows.shrink_to_fit();
    }
    for r in &mut f.rows {
        clean(&mut r.title, 160);
        clean(&mut r.sub, 160);
        if r.id.len() > 512 {
            r.id = String::new();
        }
        r.chart.drain(..r.chart.len().saturating_sub(POINTS));
        if r.chart.capacity() > POINTS * 2 {
            r.chart.shrink_to_fit();
        }
        r.chart.iter_mut().for_each(|v| *v = v.clamp(0.0, 1.0));
        // Titles and addresses often come from the web, and Windows would start a program as readily as a page.
        let host = r.url.strip_prefix("https://").or_else(|| r.url.strip_prefix("http://"));
        if host.is_none_or(|s| s.is_empty() || s.starts_with(['/', '?', '#'])) || r.url.contains(['\\', '"']) || r.url.contains(|c: char| c.is_control() || c.is_whitespace()) {
            r.url = String::new();
        }
    }
    f
}
fn clean(s: &mut String, most: usize) {
    if s.len() > most || s.chars().any(char::is_control) {
        *s = s.chars().take(most).map(|c| if c.is_control() { ' ' } else { c }).collect();
    }
}

/// The line that tells a plugin what was clicked.
pub fn click(id: &str) -> String {
    serde_json::json!({ "click": id }).to_string() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_ids_are_scoped_and_untrusted_replies_cannot_add_members() {
        let owner = Id::new("bundle").unwrap();
        let parse = |rest: &str| manifest(owner, &format!("command = ['main.exe']\n{rest}"));
        let item = "[[islands]]\nid='ram'\nname='RAM'\nevery=2\n";
        let expanded = parse(item).unwrap().expand(owner);
        let (id, m) = &expanded[0];
        assert_eq!(String::from(*id), "plugin:bundle:ram");
        assert_eq!(Id::try_from(String::from(*id)), Ok(*id));
        assert!(id.member("nested").is_none());
        assert_ne!(Some(*id), Id::new("other").unwrap().member("ram"));
        for bad in ["islands = []", &item.repeat(2), &item.replace("ram", "../x"), &format!("refresh_seconds=0\n{item}")] {
            assert!(parse(bad).is_err());
        }
        let allowed = [(*id, m.shared.clone().unwrap().1)];
        let out = replies(r#"{"updates":{"ram":{"ring":10},"unknown":{"text":"wrong"}}}"#, &allowed);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].0, out[0].1.ring), (*id, Some(1.0)));
        assert!(replies(r#"{"updates":{"ram":{"text":123}}}"#, &allowed).is_empty());
    }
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
    fn snapshots_are_opt_in_and_not_a_fast_polling_loop() {
        let id = Id::new("demo").unwrap();
        let parse = |setting: &str| manifest(id, &format!("command = ['demo.exe']\n{setting}"));
        assert_eq!(parse("").unwrap().refresh_seconds, None);
        assert!(!parse("").unwrap().visibility);
        assert!(parse("visibility = true").unwrap().visibility);
        assert!(parse("visibility = true\nrefresh_seconds = 0").is_err());
        for n in [0, 30, 300, 86400] {
            assert_eq!(parse(&format!("refresh_seconds = {n}")).unwrap().refresh_seconds, Some(n));
        }
        for n in [-1, 1, 29, 86401] {
            assert!(parse(&format!("refresh_seconds = {n}")).is_err());
        }
    }
    #[test]
    fn small_bar_fields_and_ids_are_bounded() {
        let data = serde_json::json!({"text":"Build", "compact":"123456789", "ring":1.5, "panel":[{"id":"я".repeat(257)}]});
        let f = face(&data.to_string()).unwrap();
        assert_eq!((f.compact.as_str(), f.ring, f.rows[0].id.as_str()), ("12345678", Some(1.0), ""));
        assert_eq!(face("{}").unwrap().ring, None);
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
