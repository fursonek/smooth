//! Local data providers. Credentials never belong in the settings file.
use crate::color::{Color, Palette};
use crate::config::{Island, Theme};
use crate::release::{Release, Version};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub fn valid_digest(expected: &str, actual: &str) -> bool {
    expected.len() == 64 && expected.bytes().all(|b| b.is_ascii_hexdigit()) && expected.eq_ignore_ascii_case(actual)
}

pub fn valid_id(s: &str) -> bool {
    !matches!(s, "con" | "nul" | "aux" | "prn")
        && !((s.starts_with("com") || s.starts_with("lpt")) && s.len() == 4 && s.as_bytes()[3].is_ascii_digit())
        && (1..=40).contains(&s.len())
        && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
}

pub fn credential_target(id: &str) -> Option<String> {
    valid_id(id).then(|| format!("Smooth/Addons/{id}"))
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    // Read older profiles without restoring the standalone notch.
    #[serde(rename = "notch", skip_serializing)]
    _old_notch: bool,
    #[serde(rename = "theme", skip_serializing)]
    _old_theme: Theme,
    pub items: BTreeMap<String, Preferences>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PillMode {
    #[default]
    Off,
    Automatic,
    Pinned,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ActionRequest {
    pub key: String,
    pub target: String,
    pub request: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, u8>,
}

pub const PANEL_SLOTS: &[Island] = &[Island::Pill, Island::Ai, Island::Network, Island::Disk, Island::Memory, Island::Cpu, Island::Gpu, Island::Github, Island::ScreenTime, Island::Wallpaper];

impl Settings {
    /// Pick one destination first. The independent Pill and window controls can add mirrors afterwards.
    pub fn move_panel(&mut self, id: &str, position: Option<Island>) {
        if position.is_some_and(|i| !PANEL_SLOTS.contains(&i)) {
            return;
        }
        self.set_pill(id, if position == Some(Island::Pill) { PillMode::Pinned } else { PillMode::Off });
        let p = self.items.get_mut(id).unwrap();
        p.panel = true;
        p.position = Some(position.unwrap_or(Island::Pill));
        p.window = position.is_none();
    }

    pub fn set_pill(&mut self, id: &str, mode: PillMode) {
        if mode == PillMode::Pinned {
            for other in self.items.values_mut().filter(|p| p.pill == PillMode::Pinned) {
                other.pill = PillMode::Off;
            }
        }
        self.items.entry(id.into()).or_default().pill = mode;
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub enabled: bool,
    pub pill: PillMode,
    pub window: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub panel: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<Island>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub block_actions: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sender: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<ActionRequest>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pending: Vec<ActionRequest>,
    #[serde(skip)]
    pub completed: Option<ActionRequest>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<(i64, Problem)>,
    pub notifications: bool,
    pub custom_style: bool,
    pub options: BTreeMap<String, u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub accounts: Vec<Account>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub key: String,
    pub url: String,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub request: String,
    #[serde(default)]
    pub options: BTreeMap<String, u8>,
    #[serde(default)]
    pub calendars: Vec<Collection>,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Collection {
    pub id: String,
    pub url: String,
    pub name: String,
    pub enabled: bool,
    pub color: String,
    #[serde(default)]
    pub local_color: String,
}

impl Collection {
    pub fn display_color(&self) -> Option<Color> {
        color(&self.local_color).or_else(|| color(&self.color))
    }
}

pub const MAX_PENDING: usize = 16;

fn request_id() -> String {
    // Two clicks may arrive in the same Windows clock tick.
    static LAST: std::sync::Mutex<u128> = std::sync::Mutex::new(0);
    let mut last = LAST.lock().unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    *last = now.max(*last + 1);
    last.to_string()
}

impl Account {
    pub fn request_sync(&mut self) {
        self.request = request_id();
    }
    pub fn refresh(&mut self, mut calendars: Vec<Collection>) {
        for c in &mut calendars {
            if let Some(old) = self.calendars.iter().find(|old| old.url == c.url) {
                c.id.clone_from(&old.id);
                c.enabled = old.enabled;
                c.local_color.clone_from(&old.local_color);
            } else {
                c.enabled = false;
                c.local_color.clear();
            }
        }
        self.calendars = calendars;
    }
}

pub type Collections = BTreeMap<String, Vec<Collection>>;
pub fn collections(bytes: &[u8]) -> Option<Collections> {
    let accounts: Collections = serde_json::from_slice(bytes).ok()?;
    let mut ids = BTreeSet::new();
    for (key, calendars) in &accounts {
        if account_target("calendar", key).is_none()
            || calendars.len() > 1024
            || calendars
                .iter()
                .any(|c| account_target("calendar", &c.id).is_none() || !ids.insert(&c.id) || !valid_endpoint(&c.url) || !label(&c.name, 128) || (!c.color.is_empty() && color(&c.color).is_none()))
        {
            return None;
        }
    }
    Some(accounts)
}

impl Preferences {
    pub fn slot(&self, default: Island) -> Island {
        self.position.filter(|i| PANEL_SLOTS.contains(i)).unwrap_or(default)
    }

    pub fn accepts_actions(&self) -> bool {
        self.enabled && !self.block_actions && self.pending.len() < MAX_PENDING
    }

    pub fn record_error(&mut self, now: i64, issue: Problem) {
        self.errors.insert(0, (now, issue));
        self.errors.truncate(5);
    }

    pub fn clear_actions(&mut self) {
        self.action = None;
        self.pending.clear();
        self.completed = None;
    }
    pub fn collection(&self, source: &str) -> Option<&Collection> {
        self.accounts.iter().filter(|a| !a.paused).flat_map(|a| &a.calendars).find(|c| c.enabled && c.id == source)
    }
}

pub fn account_target(id: &str, key: &str) -> Option<String> {
    let base = credential_target(id)?;
    (key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("{base}/{key}"))
}

/// A public server address. Authentication belongs in Windows Credential Manager.
pub fn valid_endpoint(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("https://") else { return false };
    if !label(text, 2048) || text.len() > 2048 || text.contains(['?', '#', '\\']) || text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let authority = rest.split('/').next().unwrap_or_default();
    if let Ok(addr) = authority.parse::<std::net::SocketAddr>() {
        return addr.port() != 0;
    }
    if let Some(ip) = authority.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return ip.parse::<std::net::Ipv6Addr>().is_ok();
    }
    let host = match authority.split_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok_and(|p| p > 0) => host,
        Some(_) => return false,
        None => authority,
    };
    host.split('.').all(|label| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-') && label.chars().all(|c| c.is_alphanumeric() || c == '-'))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tab {
    Clock,
    Music,
    Weather,
    Calendar,
    System,
    Network,
    Battery,
    Widgets,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(default = "current_api")]
    pub api: u16,
    pub min_smooth: Option<String>,
    pub name: String,
    pub repository: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub accent: Option<String>,
    pub style: Option<Style>,
    #[serde(default)]
    pub island: Vec<Tab>,
    #[serde(default)]
    pub standalone: bool,
    /// Optional panel attached by the user to an existing surface.
    pub panel: Option<Island>,
    #[serde(default)]
    pub queued_actions: bool,
    #[serde(default)]
    pub i18n: BTreeMap<String, Translation>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub screenshots: Vec<String>,
    #[serde(default)]
    pub calendar: bool,
    #[serde(default)]
    pub inbox: bool,
    #[serde(default)]
    pub caldav: bool,
    #[serde(default)]
    pub credentials: bool,
    #[serde(default)]
    pub options: Vec<OptionSpec>,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Translation {
    name: Option<String>,
    description: Option<String>,
    #[serde(default)]
    options: BTreeMap<String, OptionText>,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct OptionText {
    label: String,
    choices: Option<Vec<String>>,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Style {
    pub name: String,
    background: String,
    text: String,
    border: String,
}

fn color(s: &str) -> Option<Color> {
    (s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())).then(|| Color::parse(s)).flatten()
}

impl Manifest {
    pub fn provides_card(&self) -> bool {
        !self.standalone && self.island.is_empty()
    }

    pub fn needs_endpoint(&self) -> bool {
        self.caldav
    }
    pub fn palette(&self, base: Palette, custom: bool) -> Palette {
        if !custom || base.edge.is_some() {
            return base;
        }
        let mut pal = base;
        if let Some(style) = &self.style {
            let (Some(bg), Some(text), Some(line)) = (color(&style.background), color(&style.text), color(&style.border)) else { return base };
            if bg.contrast(text) < 4.5 {
                return base;
            }
            pal = Palette::new(bg.luminance() < text.luminance(), base.accent, 0.7);
            pal.solid = bg;
            pal.tint = (bg, bg);
            pal.rim = (line, line);
            pal.text = text;
            pal.dim = bg.mix(text, 0.8);
            if pal.dim.contrast(bg) < 4.5 {
                pal.dim = text;
            }
            pal.line = line;
            pal.well = bg.mix(text, 0.065);
            if pal.well.contrast(pal.dim) < 4.5 {
                pal.well = bg;
            }
            pal.faint = bg.mix(text, 0.45);
        }
        let accent = self.accent.as_deref().and_then(color).unwrap_or(pal.accent);
        pal.accent = if accent.contrast(pal.solid) >= 3.0 { accent } else { pal.text };
        pal.on_accent = if pal.accent.contrast(Color::BLACK) > pal.accent.contrast(Color::WHITE) { Color::BLACK } else { Color::WHITE };
        pal
    }
    pub fn name(&self) -> &str {
        self.name_in(crate::i18n::language_code())
    }
    fn name_in(&self, lang: &str) -> &str {
        self.i18n.get(lang).and_then(|t| t.name.as_deref()).unwrap_or(&self.name)
    }
    pub fn description(&self) -> &str {
        self.i18n.get(crate::i18n::language_code()).and_then(|t| t.description.as_deref()).unwrap_or(&self.description)
    }
    pub fn option<'a>(&'a self, option: &'a OptionSpec, lang: &str) -> (&'a str, &'a [String]) {
        let local = self.i18n.get(lang).and_then(|t| t.options.get(&option.key));
        (local.map_or(&option.label, |t| &t.label), local.and_then(|t| t.choices.as_deref()).unwrap_or(&option.choices))
    }
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct OptionSpec {
    pub key: String,
    pub label: String,
    /// No choices means a switch. Zero is off or the first choice.
    #[serde(default)]
    pub choices: Vec<String>,
    /// Numeric value from zero to max, instead of a switch or segmented choice.
    pub max: Option<u8>,
    #[serde(default)]
    pub inline: bool,
}

impl OptionSpec {
    pub fn value(&self, prefs: &Preferences) -> u8 {
        let max = self.max.unwrap_or_else(|| self.choices.len().saturating_sub(1).max(1) as u8);
        prefs.options.get(&self.key).copied().filter(|v| *v <= max).unwrap_or_default()
    }
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PanelRow {
    pub title: String,
    #[serde(default)]
    pub detail: String,
    pub percent: Option<u8>,
    pub button: Option<Button>,
    #[serde(default)]
    i18n: BTreeMap<String, RowText>,
}
#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct RowText {
    title: Option<String>,
    detail: Option<String>,
}
impl PanelRow {
    pub fn text(&self, lang: &str) -> (&str, &str) {
        let t = self.i18n.get(lang);
        (t.and_then(|s| s.title.as_deref()).unwrap_or(&self.title), t.and_then(|s| s.detail.as_deref()).unwrap_or(&self.detail))
    }
}

#[derive(Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Widget {
    pub summary: String,
    pub unread: Option<u32>,
    #[serde(default)]
    pub actions: Vec<Button>,
    #[serde(default)]
    pub rows: Vec<PanelRow>,
    reply: Option<Reply>,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub detail: String,
    pub percent: Option<u8>,
    pub download: Option<Download>,
    #[serde(default)]
    pub notice: String,
    #[serde(default)]
    i18n: BTreeMap<String, WidgetText>,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Button {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub i18n: BTreeMap<String, String>,
}
impl Button {
    pub fn text(&self) -> &str {
        self.i18n.get(crate::i18n::language_code()).unwrap_or(&self.label)
    }
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct WidgetText {
    summary: Option<String>,
    detail: Option<String>,
    notice: Option<String>,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Reply {
    request: String,
    ok: bool,
    message: String,
    #[serde(default)]
    i18n: BTreeMap<String, String>,
}

impl Widget {
    pub fn reply(&self, p: &Preferences, lang: &str) -> Option<(bool, &str)> {
        let reply = self.reply.as_ref()?;
        let action = p.completed.as_ref().or(p.action.as_ref())?;
        (p.enabled && p.panel && !p.block_actions && action.target == self.target && action.request == reply.request).then(|| (reply.ok, reply.i18n.get(lang).unwrap_or(&reply.message).as_str()))
    }

    pub fn text(&self, lang: &str) -> (&str, &str, &str) {
        let t = self.i18n.get(lang);
        (t.and_then(|s| s.summary.as_deref()).unwrap_or(&self.summary), t.and_then(|s| s.detail.as_deref()).unwrap_or(&self.detail), t.and_then(|s| s.notice.as_deref()).unwrap_or(&self.notice))
    }
}

fn language(code: &str) -> bool {
    code != "en" && (2..=15).contains(&code.len()) && code.split('-').all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase()))
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Download {
    pub received: u64,
    pub total: u64,
}

fn repository(s: &str) -> bool {
    let Some((owner, repo)) = s.split_once('/') else { return false };
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    (1..=39).contains(&owner.len()) && owner.bytes().all(allowed) && (1..=100).contains(&repo.len()) && !matches!(repo, "." | "..") && repo.bytes().all(|b| allowed(b) || matches!(b, b'_' | b'.'))
}

pub fn github(url: &str) -> Option<&str> {
    let path = url.trim().strip_prefix("https://github.com/")?;
    let path = path.strip_suffix('/').unwrap_or(path);
    let repo = path.strip_suffix(".git").unwrap_or(path);
    repository(repo).then_some(repo)
}

#[derive(Clone)]
pub enum Update {
    Checking,
    Current,
    Available(Release),
    Installing,
    Failed,
}

pub fn release(repo: &str, json: &str) -> Option<(String, Release)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let mut files = v.get("assets")?.as_array()?.iter().filter_map(|a| a.get("name")?.as_str()?.strip_suffix(".toml"));
    let id = files.next()?;
    if !repository(repo) || !valid_id(id) || files.next().is_some() {
        return None;
    }
    let file = format!("{id}.toml");
    let r = crate::release::asset(&v, repo, &file)?;
    let tag = v.get("tag_name")?.as_str()?;
    if r.size > 16384 || tag.strip_prefix('v').unwrap_or(tag) != r.version.to_string() || r.url != format!("https://github.com/{repo}/releases/download/{tag}/{file}") {
        return None;
    }
    Some((id.into(), r))
}

pub fn check(id: &str, m: &Manifest, json: &str) -> Option<Update> {
    let (found, r) = release(&m.repository, json)?;
    if found != id {
        return None;
    }
    Some(if r.version > Version::parse(&m.version)? { Update::Available(r) } else { Update::Current })
}

pub fn replacement(old: &Manifest, version: Version, bytes: &[u8]) -> bool {
    let Some(m) = std::str::from_utf8(bytes).ok().and_then(manifest) else { return false };
    m.name == old.name
        && m.repository == old.repository
        && m.credentials == old.credentials
        && m.inbox == old.inbox
        && m.caldav == old.caldav
        && m.calendar == old.calendar
        && m.island == old.island
        && m.standalone == old.standalone
        && m.panel == old.panel
        && m.queued_actions == old.queued_actions
        && old.options.iter().all(|before| {
            m.options
                .iter()
                .find(|after| after.key == before.key)
                .is_some_and(|after| before.max == after.max && before.inline == after.inline && before.choices.is_empty() == after.choices.is_empty() && after.choices.starts_with(&before.choices))
        })
        && Version::parse(&m.version) == Some(version)
        && Version::parse(&old.version).is_some_and(|v| v < version)
}

fn label(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

const fn current_api() -> u16 {
    1
}
pub fn manifest(text: &str) -> Option<Manifest> {
    parse_manifest(text).ok()
}

pub fn parse_manifest(text: &str) -> Result<Manifest, &'static str> {
    let m: Manifest = toml::from_str(text).map_err(|_| "TOML")?;
    if m.api != current_api() {
        return Err("API");
    }
    if let Some(min) = &m.min_smooth {
        let version = Version::parse(min).ok_or("min_smooth")?;
        if version.to_string() != *min {
            return Err("min_smooth");
        }
        if version > Version::own() {
            return Err("Smooth < min_smooth");
        }
    }
    let mut keys = BTreeSet::new();
    if !m.island.is_empty() && (m.calendar || m.credentials || !m.island.contains(&Tab::Clock) || m.island.iter().collect::<BTreeSet<_>>().len() != m.island.len()) {
        return Err("TOML");
    }
    if !repository(&m.repository)
        || m.queued_actions && (!m.provides_card() || m.inbox || m.calendar)
        || m.panel.is_some_and(|i| !m.provides_card() || m.inbox || m.calendar || m.credentials || !PANEL_SLOTS.contains(&i))
        || m.options.iter().any(|o| o.inline && m.panel.is_none() || o.max.is_some_and(|n| n < 2 || !o.choices.is_empty() || m.caldav))
        || m.standalone && (!m.island.is_empty() || m.inbox || m.calendar || m.credentials || m.style.is_some())
        || m.inbox && (m.calendar || m.credentials || !m.island.is_empty())
        || (m.caldav && !(m.calendar && m.credentials))
        || Version::parse(&m.version).is_none_or(|v| v.to_string() != m.version)
        || !label(&m.name, 48)
        || !(m.description.is_empty() || label(&m.description, 320))
        || m.accent.as_deref().is_some_and(|s| color(s).is_none())
        || m.style.as_ref().is_some_and(|s| !label(&s.name, 16) || [&s.background, &s.text, &s.border].iter().any(|v| color(v).is_none()))
        || m.tags.len() > 10
        || !m.tags.iter().all(|s| label(s, 24))
        || m.screenshots.len() > 6
        || !m.screenshots.iter().all(|s| s.strip_suffix(".png").is_some_and(valid_id))
        || !m.i18n.iter().all(|(code, t)| {
            language(code)
                && t.name.as_deref().is_none_or(|s| label(s, 48))
                && t.description.as_deref().is_none_or(|s| label(s, 320))
                && t.options.iter().all(|(key, txt)| {
                    m.options
                        .iter()
                        .any(|o| o.key == *key && label(&txt.label, 48) && txt.choices.as_ref().is_none_or(|choices| choices.len() == o.choices.len() && choices.iter().all(|s| label(s, 12))))
                })
        })
        || m.options.len() > 8
        || !m.options.iter().all(|o| valid_id(&o.key) && keys.insert(&o.key) && label(&o.label, 48) && matches!(o.choices.len(), 0 | 2..=4) && o.choices.iter().all(|s| label(s, 12)))
    {
        return Err("TOML");
    }
    Ok(m)
}

pub fn widget(text: &str) -> Option<Widget> {
    let mut w: Widget = serde_json::from_str(text).ok()?;
    let mut keys = BTreeSet::new();
    if w.actions.len() > 2
        || (!w.target.is_empty() && !valid_id(&w.target))
        || w.reply.as_ref().is_some_and(|r| {
            !(1..=39).contains(&r.request.len()) || !r.request.bytes().all(|c| c.is_ascii_digit()) || !label(&r.message, 120) || r.i18n.iter().any(|(lang, text)| !language(lang) || !label(text, 120))
        })
        || w.rows.len() > 24
        || w.rows.iter().any(|r| {
            !label(&r.title, 64)
                || !r.detail.is_empty() && !label(&r.detail, 120)
                || r.percent.is_some_and(|n| n > 100)
                || r.i18n.iter().any(|(code, t)| !language(code) || t.title.as_ref().is_some_and(|s| !label(s, 64)) || t.detail.as_ref().is_some_and(|s| !label(s, 120)))
        })
        || w.actions
            .iter()
            .chain(w.rows.iter().filter_map(|r| r.button.as_ref()))
            .any(|b| !valid_id(&b.key) || !keys.insert(&b.key) || !label(&b.label, 16) || b.i18n.iter().any(|(lang, text)| !language(lang) || !label(text, 16)))
    {
        return None;
    }
    if let Some(d) = &w.download {
        if d.total == 0 || d.received > d.total || w.percent.is_some() {
            return None;
        }
        w.percent = Some((d.received as u128 * 100 / d.total as u128) as u8);
    }
    if !w.i18n.iter().all(|(code, t)| {
        language(code)
            && t.summary.as_deref().is_none_or(|s| label(s, 64))
            && t.detail.as_deref().is_none_or(|s| label(s, 120))
            && t.notice.as_deref().is_none_or(|s| !w.notice.is_empty() && label(s, 120))
    }) {
        return None;
    }
    (label(&w.summary, 64) && [&w.detail, &w.notice].iter().all(|s| s.is_empty() || label(s, 120)) && w.percent.is_none_or(|v| v <= 100)).then_some(w)
}

#[derive(Deserialize, PartialEq)]
pub struct SyncStatus {
    pub request: String,
    pub success: String,
    pub attempt: String,
    pub state: String,
    pub events: usize,
}

pub type SyncReports = BTreeMap<String, SyncStatus>;
pub fn reports(bytes: &[u8]) -> Option<SyncReports> {
    let reports: SyncReports = serde_json::from_slice(bytes).ok()?;
    let stamp = |s: &str| s.len() <= 19 && s.bytes().all(|c| c.is_ascii_digit() || b" :-".contains(&c));
    reports.iter().all(|(k, r)| account_target("calendar", k).is_some() && stamp(&r.success) && stamp(&r.attempt)).then_some(reports)
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Problem {
    Data,
    Connection,
    Action,
    Update,
    Sync,
    Unresponsive,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Connection {
    Connected,
    Connecting,
    Offline,
    Error,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Heartbeat {
    pub state: Connection,
    pub pid: Option<u32>,
}

#[derive(Default, PartialEq)]
pub struct Activity {
    pub data: Option<i64>,
    pub heartbeat: Option<(i64, Connection)>,
    pub running: Option<bool>,
    pub problem: Option<Problem>,
}

impl Activity {
    pub fn connection(&self, now: i64) -> Option<Connection> {
        self.heartbeat.filter(|(at, _)| self.running != Some(false) && (0..=120).contains(&now.saturating_sub(*at))).map(|(_, state)| state)
    }
}

#[derive(Default, PartialEq)]
pub struct Catalog {
    pub activity: BTreeMap<String, Activity>,
    pub items: BTreeMap<String, (Manifest, Option<Widget>)>,
    pub previous: BTreeMap<String, String>,
    pub invalid: Vec<String>,
    pub conflicts: Vec<(String, String)>,
    pub calendars: BTreeMap<String, std::sync::Arc<Calendar>>,
    pub collections: BTreeMap<String, Collections>,
    pub sync: BTreeMap<String, SyncReports>,
}

#[derive(PartialEq)]
pub struct Calendar {
    pub digest: String,
    pub day: crate::date::Date,
    pub events: Vec<crate::ics::Event>,
}

impl Catalog {
    /// One stable winner, even if several downloads update at the same time.
    pub fn pill<'a>(&'a self, settings: &Settings) -> Option<&'a str> {
        let mut active = None;
        for (id, (manifest, widget)) in &self.items {
            let Some(p) = settings.items.get(id).filter(|p| p.enabled && manifest.provides_card()) else { continue };
            match p.pill {
                PillMode::Pinned if widget.is_some() || manifest.calendar || manifest.inbox && !p.sender.is_empty() => return Some(id),
                PillMode::Automatic if active.is_none() && widget.as_ref().is_some_and(|w| w.percent.is_some_and(|v| v < 100) || w.unread.unwrap_or(0) > 0) => active = Some(id.as_str()),
                _ => {}
            }
        }
        active
    }

    pub fn record_errors(&self, previous: &Self, settings: &mut Settings, now: i64) -> bool {
        let mut changed = false;
        for (id, activity) in &self.activity {
            let Some(p) = settings.items.get_mut(id).filter(|p| p.enabled) else { continue };
            if let Some(issue) = activity.problem.filter(|issue| previous.activity.get(id).and_then(|a| a.problem) != Some(*issue)) {
                p.record_error(now, issue);
                changed = true;
            }
            let failed = |catalog: &Self| catalog.items.get(id).and_then(|(_, w)| w.as_ref()).is_some_and(|w| matches!(w.reply(p, "en"), Some((false, _))));
            if failed(self) && !failed(previous) {
                p.record_error(now, Problem::Action);
                changed = true;
            }
        }
        changed
    }

    /// Only a verified reply for the head advances a provider's queue.
    pub fn acknowledge(&self, settings: &mut Settings) -> bool {
        let mut changed = false;
        for (id, (m, widget)) in &self.items {
            let Some(p) = settings.items.get_mut(id) else { continue };
            if !p.enabled || p.block_actions || m.queued_actions && p.action.is_some() || !m.queued_actions && !p.pending.is_empty() {
                changed |= p.action.is_some() || !p.pending.is_empty();
                p.clear_actions();
                continue;
            }
            let Some(w) = widget else { continue };
            let Some(head) = p.pending.first() else { continue };
            if head.target != w.target || p.pending.len() > MAX_PENDING {
                p.clear_actions();
                changed = true;
            } else if w.reply.as_ref().is_some_and(|r| r.request == head.request) {
                p.completed = Some(p.pending.remove(0));
                changed = true;
            }
        }
        changed
    }

    /// A click may outlive the snapshot that supplied its button.
    pub fn press(&self, settings: &mut Settings, id: &str, target: &str, key: &str) -> bool {
        let Some((m, Some(w))) = self.items.get(id) else { return false };
        if !m.provides_card() || m.inbox || w.target != target {
            return false;
        }
        let Some(p) = settings.items.get_mut(id).filter(|p| p.enabled) else { return false };
        let panel = p.panel && m.panel.is_some();
        let row = panel && w.rows.iter().filter_map(|r| r.button.as_ref()).any(|b| b.key == key);
        if !p.accepts_actions() || !row && !w.actions.iter().any(|a| a.key == key) {
            return false;
        }
        let values = m.options.iter().filter(|o| panel && o.inline).map(|o| (o.key.clone(), o.value(p))).collect();
        let request = ActionRequest { key: key.into(), target: target.into(), request: request_id(), values };
        p.completed = None;
        if m.queued_actions {
            p.pending.push(request);
        } else {
            p.action = Some(request);
        }
        true
    }

    pub fn panel<'a>(&'a self, settings: &'a Settings, id: &str) -> Option<(&'a Manifest, &'a Widget, &'a Preferences)> {
        let (m, w) = self.items.get(id)?;
        let p = settings.items.get(id)?;
        (m.panel.is_some() && p.enabled && p.panel).then_some((m, w.as_ref()?, p))
    }

    pub fn attached<'a>(&'a self, settings: &'a Settings, slot: Island) -> impl Iterator<Item = &'a str> {
        self.items.iter().filter_map(move |(id, (m, w))| {
            let default = m.panel?;
            let p = settings.items.get(id)?;
            (w.is_some() && p.enabled && p.panel && p.slot(default) == slot).then_some(id.as_str())
        })
    }

    pub fn island<'a>(&'a self, settings: &'a Settings) -> Option<(&'a Manifest, &'a Preferences)> {
        self.items.iter().find_map(|(id, (m, _))| {
            let prefs = settings.items.get(id)?;
            (prefs.enabled && !m.island.is_empty()).then_some((m, prefs))
        })
    }

    pub fn conflict(&self, id: &str, m: &Manifest) -> Option<&str> {
        self.items.iter().find_map(|(key, (other, _))| {
            let same_name = |code: &str| m.name_in(code).trim().to_lowercase() == other.name_in(code).trim().to_lowercase();
            (key == id
                || (!m.island.is_empty() && !other.island.is_empty())
                || m.repository.eq_ignore_ascii_case(&other.repository)
                || same_name("en")
                || m.i18n.keys().chain(other.i18n.keys()).any(|lang| same_name(lang)))
            .then_some(key.as_str())
        })
    }

    /// Changes to an existing provider only. Startup and enabling must not replay old alerts.
    pub fn notice<'a>(&'a self, old: &Self, settings: &Settings) -> Option<(&'a str, &'a str)> {
        self.items.iter().find_map(|(id, (_, widget))| {
            let pref = settings.items.get(id)?;
            let lang = crate::i18n::language_code();
            let text = widget.as_ref()?.text(lang).2;
            let previous = old.items.get(id)?.1.as_ref()?.text(lang).2;
            (pref.enabled && pref.notifications && !text.is_empty() && text != previous).then_some((id.as_str(), text))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = "repository='demo/calendar'\nversion='1.0.0'\nname='Calendar'";

    #[test]
    fn standalone_does_not_claim_a_card_or_change_mode_on_update() {
        let text = format!("{BASE}\nstandalone=true");
        let m = manifest(&text).unwrap();
        assert!(!m.provides_card());
        for extra in ["calendar=true", "inbox=true", "credentials=true", "island=['clock']"] {
            assert!(manifest(&format!("{text}\n{extra}")).is_none());
        }
        let next = BASE.replace("1.0.0", "1.1.0");
        assert!(!replacement(&m, Version::parse("1.1.0").unwrap(), next.as_bytes()));
        let mut c = Catalog::default();
        c.items.insert("test".into(), (m, widget(r#"{"summary":"old"}"#)));
        let s = serde_json::from_str(r#"{"items":{"test":{"enabled":true,"pill":"pinned","window":true}}}"#).unwrap();
        assert_eq!(c.pill(&s), None);
        assert!(c.island(&s).is_none());
    }

    #[test]
    fn pill_is_opt_in_and_returns_to_active_progress_after_unpinning() {
        let mut s: Settings = serde_json::from_str(r#"{"items":{"a":{"enabled":true},"b":{"enabled":true}}}"#).unwrap();
        let mut c = Catalog::default();
        c.items.insert("a".into(), (manifest(BASE).unwrap(), widget(r#"{"summary":"file","percent":0}"#)));
        c.items.insert("b".into(), (manifest(BASE).unwrap(), widget(r#"{"summary":"chat","unread":2}"#)));
        assert_eq!(c.pill(&s), None);
        s.set_pill("a", PillMode::Automatic);
        s.set_pill("b", PillMode::Pinned);
        assert_eq!(c.pill(&s), Some("b"));
        s.items.get_mut("b").unwrap().enabled = false;
        assert_eq!(c.pill(&s), Some("a"));
        c.items.get_mut("a").unwrap().1.as_mut().unwrap().percent = Some(100);
        assert_eq!(c.pill(&s), None);
        s.set_pill("a", PillMode::Pinned);
        assert_eq!(s.items["b"].pill, PillMode::Off);
        assert_eq!(c.pill(&s), Some("a"));
        s.items.get_mut("b").unwrap().enabled = true;
        s.set_pill("a", PillMode::Off);
        s.set_pill("b", PillMode::Automatic);
        assert_eq!(c.pill(&s), Some("b"));
    }

    #[test]
    fn only_a_current_button_on_an_enabled_provider_can_request_work() {
        let mut c = Catalog::default();
        let w = widget(r#"{"summary":"file","target":"file-7","actions":[{"key":"pause","label":"Pause","i18n":{"pl":"Wstrzymaj"}}]}"#);
        c.items.insert("files".into(), (manifest(BASE).unwrap(), w));
        let mut s = Settings::default();
        s.items.entry("files".into()).or_default().enabled = true;
        assert!(!c.press(&mut s, "files", "file-6", "pause"));
        assert!(!c.press(&mut s, "files", "file-7", "remove"));
        assert!(c.press(&mut s, "files", "file-7", "pause"));
        let saved: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        let a = saved.items["files"].action.as_ref().unwrap();
        assert_eq!((&*a.key, &*a.target), ("pause", "file-7"));
        assert!(!a.request.is_empty());
        s.items.get_mut("files").unwrap().enabled = false;
        assert!(!c.press(&mut s, "files", "file-7", "pause"));
    }

    #[test]
    fn panel_actions_require_permission_and_only_forward_declared_values() {
        let mut c = Catalog::default();
        let m = manifest(include_str!("../../../examples/addons/queue/manifest.toml")).unwrap();
        let w = widget(include_str!("../../../examples/addons/queue/data/queue.json")).unwrap();
        c.items.insert("queue".into(), (m, Some(w)));
        let mut s = Settings::default();
        s.items.entry("queue".into()).or_default().enabled = true;
        let press = |s: &mut Settings| c.press(s, "queue", "queue-42", "pause-video");
        assert!(!press(&mut s));
        let p = s.items.get_mut("queue").unwrap();
        p.panel = true;
        p.options = BTreeMap::from([("limit".into(), 50), ("mode".into(), 255), ("other".into(), 20)]);
        assert_eq!(c.attached(&s, Island::Network).next(), Some("queue"));
        assert!(!c.press(&mut s, "queue", "old", "pause-video"));
        assert!(press(&mut s));
        let p = s.items.get_mut("queue").unwrap();
        assert_eq!(p.action.as_ref().unwrap().values, BTreeMap::from([("mode".into(), 0), ("limit".into(), 50)]));
        p.block_actions = true;
        assert!(!press(&mut s));
        assert!(!c.press(&mut s, "queue", "queue-42", "apply"));
    }
    #[test]
    fn provider_history_is_bounded_and_contains_no_raw_messages() {
        let mut s = Settings::default();
        let p = s.items.entry("test".into()).or_default();
        p.enabled = true;
        for i in 0..8 {
            p.record_error(i, Problem::Update);
        }
        assert_eq!(p.errors.len(), 5);
        assert_eq!(p.errors[0].0, 7);
        let mut c = Catalog::default();
        c.activity.insert("test".into(), Activity { problem: Some(Problem::Connection), ..Default::default() });
        assert!(c.record_errors(&Catalog::default(), &mut s, 9));
        assert!(!c.record_errors(&c, &mut s, 10));
        assert!(s.items["test"].errors[0] == (9, Problem::Connection));
        s.items.get_mut("test").unwrap().errors.clear();
        assert!(!serde_json::to_string(&s).unwrap().contains("errors"));
    }

    #[test]
    fn queued_clicks_survive_reload_and_only_the_head_can_finish() {
        let mut c = Catalog::default();
        let m = manifest(&format!("{BASE}\nqueued_actions=true\npanel='network'")).unwrap();
        let w = widget(include_str!("../../../examples/addons/queue/data/queue.json"));
        c.items.insert("test".into(), (m, w));
        let mut s = Settings::default();
        let p = s.items.entry("test".into()).or_default();
        p.enabled = true;
        p.panel = true;
        for key in ["pause-video", "pause-assets"] {
            assert!(c.press(&mut s, "test", "queue-42", key));
        }
        let mut s: Settings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        let p = &s.items["test"];
        assert!(p.action.is_none());
        let first = p.pending[0].request.clone();
        let second = p.pending[1].request.clone();
        assert_ne!(first, second);
        let mut reply = |request: &str, ok| {
            let w = c.items.get_mut("test").unwrap().1.as_mut().unwrap();
            w.reply = Some(Reply { request: request.into(), ok, message: "Result".into(), i18n: BTreeMap::new() });
            c.acknowledge(&mut s)
        };
        assert!(!reply(&second, true));
        assert!(reply(&first, false));
        assert!(!reply(&first, false));
        assert!(reply(&second, true));
        let (_, w, p) = c.panel(&s, "test").unwrap();
        assert!(p.pending.is_empty());
        assert_eq!(w.reply(p, "en"), Some((true, "Result")));
        assert!(!c.acknowledge(&mut s));
    }

    #[test]
    fn full_queues_apply_backpressure_and_invalidated_jobs_cannot_replay() {
        let mut c = Catalog::default();
        let m = manifest(&format!("{BASE}\nqueued_actions=true")).unwrap();
        assert!(!replacement(&m, Version(1, 1, 0), BASE.replace("1.0.0", "1.1.0").as_bytes()));
        assert!(manifest(&format!("{BASE}\nqueued_actions=true\ninbox=true")).is_none());
        let w = widget(r#"{"summary":"file","target":"file-7","actions":[{"key":"pause","label":"Pause"}]}"#);
        c.items.insert("test".into(), (m, w));
        let mut s = Settings::default();
        s.items.entry("test".into()).or_default().enabled = true;
        for _ in 0..MAX_PENDING {
            assert!(c.press(&mut s, "test", "file-7", "pause"));
        }
        assert!(!c.press(&mut s, "test", "file-7", "pause"));
        let pending = &s.items["test"].pending;
        assert_eq!(pending.iter().map(|a| &a.request).collect::<BTreeSet<_>>().len(), MAX_PENDING);
        c.items.get_mut("test").unwrap().1.as_mut().unwrap().target = "file-8".into();
        assert!(c.acknowledge(&mut s));
        assert!(s.items["test"].pending.is_empty());
        assert!(c.press(&mut s, "test", "file-8", "pause"));
        s.items.get_mut("test").unwrap().block_actions = true;
        assert!(c.acknowledge(&mut s));
        assert!(s.items["test"].pending.is_empty());
    }

    #[test]
    fn panel_replies_match_only_the_current_permitted_request_and_target() {
        let json = r#"{"summary":"file","target":"file-7","reply":{"request":"123","ok":false,"message":"File moved","i18n":{"pl":"Przeniesiono plik"}}}"#;
        let w = widget(json).unwrap();
        let mut p = Preferences { enabled: true, panel: true, ..Default::default() };
        assert_eq!(w.reply(&p, "pl"), None);
        p.action = Some(ActionRequest { key: "pause".into(), target: "file-7".into(), request: "123".into(), values: BTreeMap::new() });
        assert_eq!(w.reply(&p, "pl"), Some((false, "Przeniesiono plik")));
        assert_eq!(w.reply(&p, "de"), Some((false, "File moved")));
        for change in [json.replace("file-7", "file-8"), json.replace("123", "124")] {
            assert_eq!(widget(&change).unwrap().reply(&p, "pl"), None);
        }
        p.block_actions = true;
        assert_eq!(w.reply(&p, "pl"), None);
        for bad in [json.replace("123", "x"), json.replace("File moved", ""), json.replace("Przeniesiono plik", &"x".repeat(121))] {
            assert!(widget(&bad).is_none());
        }
    }
    #[test]
    fn legacy_manifest_defaults_to_api_one_and_new_requirements_fail_closed() {
        assert_eq!(manifest(BASE).unwrap().api, 1);
        assert!(matches!(parse_manifest(&format!("{BASE}\napi=2")), Err("API")));
        assert!(matches!(parse_manifest(&format!("{BASE}\nmin_smooth='999.0.0'")), Err("Smooth < min_smooth")));
        assert!(manifest(&format!("{BASE}\nmin_smooth='v0.7.0'")).is_none());
        assert!(manifest(&format!("{BASE}\napi=1\nmin_smooth='0.7.0'")).is_some());
    }

    #[test]
    fn attachments_share_an_island_and_skip_unavailable_panels() {
        let mut c = Catalog::default();
        let mut s = Settings::default();
        for id in ["first", "second"] {
            let m = manifest(&format!("name='{id}'\nversion='1.0.0'\nrepository='demo/{id}'\npanel='network'")).unwrap();
            c.items.insert(id.into(), (m, widget(r#"{"summary":"online"}"#)));
            let p = s.items.entry(id.into()).or_default();
            p.enabled = true;
            p.panel = true;
        }
        assert_eq!(c.attached(&s, Island::Network).collect::<Vec<_>>(), ["first", "second"]);
        assert!(c.attached(&s, Island::Disk).next().is_none());
        assert!(c.panel(&s, "second").is_some());
        s.move_panel("first", Some(Island::Disk));
        assert_eq!(c.attached(&s, Island::Disk).next(), Some("first"));
        assert_eq!(c.attached(&s, Island::Network).next(), Some("second"));
        s.move_panel("first", Some(Island::Pill));
        assert_eq!(c.pill(&s), Some("first"));
        s.move_panel("first", None);
        assert!(s.items["first"].window);
        assert!(c.pill(&s).is_none());
        s.move_panel("first", Some(Island::Network));
        assert!(!s.items["first"].window);
        c.items.get_mut("first").unwrap().1 = None;
        assert_eq!(c.attached(&s, Island::Network).collect::<Vec<_>>(), ["second"]);
        s.items.get_mut("second").unwrap().enabled = false;
        assert!(c.attached(&s, Island::Network).next().is_none());
    }

    #[test]
    fn invalid_panel_contracts_are_rejected() {
        for fields in ["panel='apps'", "panel='ai'\nstandalone=true", "panel='disk'\ncalendar=true", "[[options]]\nkey='x'\nlabel='X'\ninline=true", "[[options]]\nkey='x'\nlabel='X'\nmax=0"] {
            assert!(manifest(&format!("{BASE}\n{fields}")).is_none());
        }
        let src = include_str!("../../../examples/addons/queue/data/queue.json");
        for bad in [src.replace("pause-video", "apply"), src.replace("72,", "101,"), src.replace("Workshop.mp4", r"bad\nvalue")] {
            assert!(widget(&bad).is_none());
        }
        let raw = include_str!("../../../examples/addons/queue/manifest.toml");
        let m = manifest(raw).unwrap();
        let next = raw.replace("1.0.0", "1.1.0");
        for change in [next.replace("network", "ai"), next.replace("Normal", "Other"), next.replace("max = 100", "max = 50")] {
            assert!(!replacement(&m, Version(1, 1, 0), change.as_bytes()));
        }
        assert!(replacement(&m, Version(1, 1, 0), next.as_bytes()));
    }

    #[test]
    fn actions_accept_short_labels_and_ids_only() {
        for bad in [
            r#"{"summary":"x","actions":[{"key":"a","label":"A","url":"https://example.test"}]}"#,
            r#"{"summary":"x","actions":[{"key":"a","label":"A"},{"key":"a","label":"B"}]}"#,
            r#"{"summary":"x","actions":[{"key":"a","label":"A"},{"key":"b","label":"B"},{"key":"c","label":"C"}]}"#,
            r#"{"summary":"x","actions":[{"key":"a","label":"A","i18n":{"pl":"\n"}}]}"#,
            r#"{"summary":"x","target":"../file"}"#,
            r#"{"summary":"x","unread":-1}"#,
        ] {
            assert!(widget(bad).is_none());
        }
        assert!(manifest(&format!("{BASE}\ninbox=true\ncredentials=true")).is_none());
        assert!(!replacement(&manifest(BASE).unwrap(), Version(1, 1, 0), format!("{}\ninbox=true", BASE.replace("1.0.0", "1.1.0")).as_bytes()));
    }

    #[test]
    fn styles_are_scoped_and_high_contrast_wins() {
        let data = format!("{BASE}\naccent='#59c8ed'\n[style]\nname='Lagoon'\nbackground='#101c28'\ntext='#e1ecfd'\nborder='#29455a'");
        let m = manifest(&data).unwrap();
        let base = Palette::new(false, Color::BLACK, 0.7);
        assert_eq!(m.palette(base, false), base);
        let styled = m.palette(base, true);
        assert_eq!(styled.solid.hex(), "#101c28");
        assert_eq!(styled.tint, (styled.solid, styled.solid));
        assert_eq!(styled.rim, (styled.line, styled.line));
        assert_eq!(styled.accent.hex(), "#59c8ed");
        assert!(styled.on_accent.contrast(styled.accent) >= 4.5);
        let contrast = Palette { edge: Some(Color::WHITE), ..base };
        assert_eq!(m.palette(contrast, true), contrast);
        assert_eq!(manifest(&data.replace("#e1ecfd", "#101c28")).unwrap().palette(base, true), base);
        assert!(manifest(&data.replace("#29455a", "url(x)")).is_none());
    }

    #[test]
    fn localized_strings_cannot_change_the_option_contract() {
        let s = format!("{BASE}\n[[options]]\nkey='open'\nlabel='Open'\nchoices=['Hover','Click']\n[i18n.pl.options.open]\nlabel='Otwórz'\nchoices=['Najazd','Klik']");
        let m = manifest(&s).unwrap();
        let o = &m.options[0];
        assert_eq!(m.option(o, "pl").1[0], "Najazd");
        assert_eq!(m.option(o, "de").1[1], "Click");
        assert!(manifest(&s.replace("'Najazd','Klik'", "'Najazd'")).is_none());
        assert!(manifest(&s.replace("options.open", "options.other")).is_none());
        let w = widget(r#"{"summary":"File","notice":"Done","i18n":{"pl":{"notice":"Gotowe"}}}"#).unwrap();
        assert_eq!(w.text("pl"), ("File", "", "Gotowe"));
        assert_eq!(w.text("de").2, "Done");
    }

    #[test]
    fn only_one_island_can_own_the_surface() {
        let mut c = Catalog::default();
        for tabs in ["'files'", "'music'", "'clock','clock'", "'clock','run'"] {
            assert!(manifest(&format!("{BASE}\nisland=[{tabs}]")).is_none());
        }
        let profile = format!("{BASE}\nisland=['clock','system','widgets']");
        c.items.insert("orbit".into(), (manifest(&profile).unwrap(), None));
        let next = profile.replace("demo/calendar", "author/new").replace("Calendar", "Other");
        assert_eq!(c.conflict("another", &manifest(&next).unwrap()), Some("orbit"));
        let mut s = Settings::default();
        assert!(c.island(&s).is_none());
        s.items.entry("orbit".into()).or_default().enabled = true;
        assert!(c.island(&s).is_some());
        assert!(!replacement(&manifest(BASE).unwrap(), Version(1, 1, 0), profile.replace("1.0.0", "1.1.0").as_bytes()));
    }

    #[test]
    fn credentials_have_a_fixed_target_and_no_value_in_settings() {
        assert_eq!(credential_target("caldav-1").as_deref(), Some("Smooth/Addons/caldav-1"));
        for bad in ["", "CalDAV", "a/b", "..", "a\\b", "a\0b", "a:b"] {
            assert!(credential_target(bad).is_none());
        }
        let m = format!("{BASE}\ncredentials = true");
        assert!(manifest(&m).unwrap().credentials);
        assert!(manifest(&format!("{m}\ncaldav=true")).is_none());
        assert!(!manifest(&format!("{m}\ncalendar=true")).unwrap().needs_endpoint());
        assert!(manifest(&format!("{m}\ncalendar=true\ncaldav=true")).unwrap().needs_endpoint());
        for bad in ["password = 'secret'", "command = 'tool.exe'", "target = 'other'"] {
            assert!(manifest(&format!("{m}\n{bad}")).is_none());
        }
        assert!(serde_json::from_str::<Settings>(r#"{"items":{"a":{"password":"secret"}}}"#).is_err());
        assert!(serde_json::from_str::<Settings>(r#"{"items":{"a":{"options":{"value":"secret"}}}}"#).is_err());
    }

    #[test]
    fn calendar_endpoints_are_public_https_addresses_and_legacy_notch_is_ignored() {
        for url in ["https://example.test/dav/", "https://[::1]:8443/cal/", "https://localhost:443/cals/me@example.org/"] {
            assert!(valid_endpoint(url));
        }
        for url in ["http://example.test", "https://", "https://a:b@host/", "https://a@host", "https://host?key=s", "https://host#s", "https://a\\@b", "https://a:70000", "https://x/\ny"] {
            assert!(!valid_endpoint(url));
        }
        let old: Settings = serde_json::from_str(r#"{"notch":true,"theme":"dark","items":{"a":{"enabled":true}}}"#).unwrap();
        assert!(old.items["a"].enabled && old.items["a"].accounts.is_empty());
        assert!(!serde_json::to_string(&old).unwrap().contains("notch"));
        assert_ne!(account_target("caldav", &"1".repeat(32)), account_target("caldav", &"2".repeat(32)));
        assert!(account_target("caldav", "../other").is_none());
    }

    #[test]
    fn missing_or_incomplete_digest_is_never_valid() {
        let hash = "a".repeat(64);
        assert!(valid_digest(&hash, &hash.to_uppercase()));
        assert!(!valid_digest("", ""));
        assert!(!valid_digest(&hash[..63], &hash[..63]));
        assert!(!valid_digest(&"z".repeat(64), &"z".repeat(64)));
        assert!(!valid_digest(&hash, &"b".repeat(64)));
    }

    #[test]
    fn download_counters_cannot_overflow() {
        let w = widget(r#"{"summary":"file","download":{"received":18446744073709551615,"total":18446744073709551615}}"#).unwrap();
        assert_eq!(w.percent, Some(100));
        assert!(widget(r#"{"summary":"file","download":{"received":0,"total":0}}"#).is_none());
        assert!(widget(r#"{"summary":"file","download":{"received":21,"total":20}}"#).is_none());
    }

    #[test]
    fn github_links_and_store_metadata_are_data_only() {
        for suffix in ["", "/", ".git"] {
            assert_eq!(github(&format!("https://github.com/demo/work{suffix}")), Some("demo/work"));
        }
        for bad in [
            "demo/work",
            "http://github.com/demo/work",
            "https://github.com/a/../work",
            "https://github.com.evil/a/work",
            "https://github.com/a/work?token=hi",
            "https://github.com/a/work%00",
            "https://github.com/a/work/issues",
        ] {
            assert!(github(bad).is_none());
        }
        for bad in ["nul", "con", "com1", "lpt9"] {
            assert!(!valid_id(bad));
        }
        let info = format!("{BASE}\ndescription='A calendar'\ntags=['work']\nscreenshots=['week.png']");
        assert!(manifest(&format!("{info}\naccent='#ff007f'")).is_some());
        assert!(manifest(&format!("{info}\naccent='blue'")).is_none());
        assert!(manifest(&info.replace("week.png", "../week.png")).is_none());
        let mut c = Catalog::default();
        c.items.insert("work".into(), (manifest(BASE).unwrap(), None));
        let other = BASE.replace("demo/calendar", "author/other").replace("Calendar", "Other");
        assert_eq!(c.conflict("work", &manifest(&other).unwrap()), Some("work"));
        assert_eq!(c.conflict("new", &manifest(&other.replace("Other", "calendar")).unwrap()), Some("work"));
        assert_eq!(c.conflict("new", &manifest(&other.replace("author/other", "Demo/Calendar")).unwrap()), Some("work"));
        assert_eq!(c.conflict("new", &manifest(&other).unwrap()), None);
        let translated = manifest(&format!("{other}\n[i18n.pl]\nname='Calendar'")).unwrap();
        assert_eq!(c.conflict("new", &translated), Some("work"));
    }

    #[test]
    fn update_belongs_to_the_declared_repository_and_cannot_add_credentials() {
        let m = manifest(BASE).unwrap();
        let data = serde_json::json!({
            "tag_name":"v1.1.0", "html_url":"https://github.com/demo/calendar/releases/tag/v1.1.0",
            "assets":[{"name":"work.toml","digest":format!("sha256:{}","a".repeat(64)),"size":128,
              "browser_download_url":"https://github.com/demo/calendar/releases/download/v1.1.0/work.toml"}]
        })
        .to_string();
        assert!(matches!(check("work", &m, &data), Some(Update::Available(_))));
        assert_eq!(release("demo/calendar", &data).unwrap().0, "work");
        assert!(release("demo/calendar", &data.replace("\"assets\":[", "\"assets\":[{\"name\":\"other.toml\"},")).is_none());
        for invalid in [data.replace("demo/calendar", "other/calendar"), data.replace("work.toml", "work.exe"), data.replace("sha256:", "other:"), data.replace("v1.1.0/work.toml", "v1.0.0/work.toml")]
        {
            assert!(check("work", &m, &invalid).is_none());
        }
        let next = BASE.replace("1.0.0", "1.1.0");
        assert!(replacement(&m, Version(1, 1, 0), next.as_bytes()));
        assert!(!replacement(&m, Version(1, 1, 0), format!("{next}\ncredentials=true").as_bytes()));
        assert!(!replacement(&m, Version(1, 0, 0), BASE.as_bytes()));
        assert!(manifest(&BASE.replace("demo/calendar", "../x")).is_none());
    }

    #[test]
    fn choices_and_cards_are_bounded() {
        let o = "\n[[options]]\nkey = 'view'\nlabel = 'View'\nchoices = ['Day','Week']";
        assert!(manifest(&format!("{BASE}{o}")).is_some());
        assert!(manifest(&format!("{BASE}{o}{o}")).is_none());
        assert!(widget(r#"{"summary":"Test","percent":101}"#).is_none());
        assert!(widget(r#"{"summary":"Test","action":"run"}"#).is_none());
        assert!(widget(r#"{"summary":"a\nb"}"#).is_none());
    }

    #[test]
    fn only_a_new_notice_from_an_enabled_provider_is_shown() {
        let mut settings = Settings::default();
        let data = |text: &str| {
            let mut c = Catalog::default();
            c.items.insert("test".into(), (manifest(BASE).unwrap(), Some(Widget { notice: text.into(), ..Default::default() })));
            c
        };
        let latest = data("Done");
        let old = data("");
        assert_eq!(latest.notice(&old, &settings), None);
        settings.items.insert("test".into(), Preferences { enabled: true, notifications: true, ..Default::default() });
        assert_eq!(latest.notice(&Catalog::default(), &settings), None);
        assert_eq!(latest.notice(&latest, &settings), None);
        assert_eq!(latest.notice(&old, &settings), Some(("test", "Done")));
    }
}
