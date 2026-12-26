//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(
    /// What the disk island tells: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Lang { Auto, En, Pl });
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    Tray,
}

impl Island {
    pub const ALL: &'static [Island] =
        &[Island::Status, Island::Pill, Island::Apps, Island::Memory, Island::Cpu, Island::Disk, Island::Network, Island::Ai, Island::Github, Island::ScreenTime, Island::Wallpaper, Island::Tray];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Lang,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    pub clock: Clock,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub order: Vec<Island>,
    pub all_screens: bool,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    pub magnify: bool,
    pub middle_click_closes: bool,
    pub labels: bool,
    pub disk: DiskShows,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
}

impl Bar {
    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.tray_pins.push(key.to_owned());
            if !self.order.contains(&Island::Tray) {
                let at = self.order.iter().position(|i| *i == Island::Status).unwrap_or(0);
                self.order.insert(at, Island::Tray);
            }
        }
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
}

const MAX_ENGINE_URL: usize = 2048;
const MAX_ENGINE_NAME: usize = 64;

/// A user-defined web search engine.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomEngine {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineError {
    NotHttps,
    MissingPlaceholder,
    InvalidUrl,
}

fn de_custom_engines<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<CustomEngine>, D::Error> {
    let items: Vec<toml::Value> = Vec::deserialize(d)?;
    Ok(items.into_iter().filter_map(|v| v.try_into::<CustomEngine>().ok()).collect())
}

fn has_non_https_scheme(s: &str) -> bool {
    let head = match s.find(['/', '?', '#', '|']) {
        Some(i) => &s[..i],
        None => s,
    };
    let Some((scheme, rest)) = head.split_once(':') else { return false };
    let mut bytes = scheme.bytes();
    let Some(first) = bytes.next() else { return false };
    if !(first.is_ascii_alphabetic() && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-') && !scheme.eq_ignore_ascii_case("https")) {
        return false;
    }
    // Distinguish `http://…|…` or `javascript:alert(1)` from a named entry like `My:Search | https://…`.
    !rest.chars().any(char::is_whitespace)
}

fn looks_like_scheme(s: &str) -> bool {
    s.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) || has_non_https_scheme(s)
}

fn is_valid_domain_labels(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host.split('.').all(|label| !label.is_empty() && label.len() <= 63 && !label.starts_with('-') && !label.ends_with('-') && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

fn parse_port(p: &str) -> Result<u16, EngineError> {
    if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
        return Err(EngineError::InvalidUrl);
    }
    let n = p.parse::<u16>().map_err(|_| EngineError::InvalidUrl)?;
    if n == 0 {
        return Err(EngineError::InvalidUrl);
    }
    Ok(n)
}

fn parse_canonical_host_port(host_port: &str) -> Result<(String, Option<u16>), EngineError> {
    if let Some(after_open) = host_port.strip_prefix('[') {
        let Some((ip_str, rest)) = after_open.split_once(']') else { return Err(EngineError::InvalidUrl) };
        let ip: std::net::Ipv6Addr = ip_str.parse().map_err(|_| EngineError::InvalidUrl)?;
        let port = match rest {
            "" => None,
            r => Some(parse_port(r.strip_prefix(':').ok_or(EngineError::InvalidUrl)?)?),
        };
        return Ok((format!("[{ip}]"), port));
    }
    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => (h, Some(parse_port(p)?)),
        None => (host_port, None),
    };
    if !is_valid_domain_labels(host) {
        return Err(EngineError::InvalidUrl);
    }
    let host = host.to_ascii_lowercase();
    let last_label = host.rsplit('.').next().unwrap_or("");
    if !last_label.is_empty() && last_label.bytes().all(|b| b.is_ascii_digit()) {
        // Numeric final label must be a strict IPv4 address (rejects 999.999.999.999, 127.1, 01.2.3.4).
        let ip: std::net::Ipv4Addr = host.parse().map_err(|_| EngineError::InvalidUrl)?;
        return Ok((ip.to_string(), port));
    }
    if host != "localhost" && !host.contains('.') {
        return Err(EngineError::InvalidUrl);
    }
    Ok((host, port))
}

fn valid_percent_escapes(tail: &str) -> bool {
    let b = tail.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if i + 1 < b.len() && b[i + 1] == b's' {
                i += 2;
                continue;
            }
            if i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
                i += 3;
                continue;
            }
            return false;
        }
        i += 1;
    }
    true
}

/// Validates and normalizes an `https://` search URL template containing exactly one `{q}` or `%s` after the host.
pub fn validate_engine_url(raw: &str) -> Result<String, EngineError> {
    let s = raw.trim();
    if s.is_empty() || s.len() > MAX_ENGINE_URL || s.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '\\') {
        return Err(EngineError::InvalidUrl);
    }
    let rest = if let Some(after) = s.get(..8).filter(|p| p.eq_ignore_ascii_case("https://")).and_then(|_| s.get(8..)) {
        after
    } else if has_non_https_scheme(s) {
        return Err(EngineError::NotHttps);
    } else {
        return Err(EngineError::InvalidUrl);
    };
    let (host_port, tail) = match rest.find(['/', '?', '#']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let (host, port) = parse_canonical_host_port(host_port)?;
    let placeholders = tail.matches("{q}").count() + tail.matches("%s").count();
    if placeholders == 0 {
        return Err(EngineError::MissingPlaceholder);
    }
    if placeholders > 1 || !valid_percent_escapes(tail) {
        return Err(EngineError::InvalidUrl);
    }
    Ok(match port {
        Some(p) if p != 443 => format!("https://{host}:{p}{tail}"),
        _ => format!("https://{host}{tail}"),
    })
}

fn is_hidden_or_bidi(c: char) -> bool {
    c.is_control() || matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn clean_name(raw: &str) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for c in raw.trim().chars().filter(|c| !is_hidden_or_bidi(*c)) {
        if out.is_empty() && c.is_whitespace() {
            continue;
        }
        if count >= MAX_ENGINE_NAME {
            break;
        }
        out.push(c);
        count += 1;
    }
    while out.ends_with(char::is_whitespace) {
        out.pop();
    }
    out
}

/// Extracts a clean display domain from a search URL template (stripping port and leading `www.`).
pub fn engine_name_from_url(url: &str) -> String {
    let trimmed = url.trim();
    let rest = trimmed.get(..8).filter(|p| p.eq_ignore_ascii_case("https://")).and_then(|_| trimmed.get(8..)).unwrap_or(trimmed);
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = if let Some(after) = host_port.strip_prefix('[') {
        match after.split_once(']') {
            Some((ip, _)) => format!("[{}]", ip.to_ascii_lowercase()),
            None => host_port.to_ascii_lowercase(),
        }
    } else {
        host_port.split(':').next().unwrap_or("").to_ascii_lowercase()
    };
    clean_name(host.strip_prefix("www.").unwrap_or(&host))
}

fn sanitize_engine_name(raw: &str, url: &str) -> String {
    let clean = clean_name(raw);
    if clean.is_empty() {
        engine_name_from_url(url)
    } else {
        clean
    }
}

/// Parses either a bare template URL (`https://www.qwant.com/?q={q}`) or `Name | https://…`.
/// If the trimmed input already begins with a scheme, it is parsed exclusively as a bare URL.
/// Returns `(entry, explicit_name)`.
pub fn parse_custom_engine_input(raw: &str) -> Result<(CustomEngine, bool), EngineError> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(EngineError::InvalidUrl);
    }
    let (raw_name, raw_url) = if looks_like_scheme(s) {
        ("", s)
    } else if let Some((n, u)) = s.split_once('|') {
        let (n, u) = (n.trim(), u.trim());
        if looks_like_scheme(u) {
            (n, u)
        } else {
            ("", s)
        }
    } else {
        ("", s)
    };
    let url = validate_engine_url(raw_url)?;
    let explicit = clean_name(raw_name);
    let has_explicit = !explicit.is_empty();
    let name = if has_explicit { explicit } else { engine_name_from_url(&url) };
    Ok((CustomEngine { name, url }, has_explicit))
}

/// Parses either a bare template URL (`https://www.qwant.com/?q={q}`) or `Name | https://…`.
pub fn parse_custom_engine(raw: &str) -> Result<CustomEngine, EngineError> {
    parse_custom_engine_input(raw).map(|(e, _)| e)
}

/// Substitutes a percent-encoded query into the single supported placeholder (`{q}` or `%s`).
pub fn format_engine_url(template: &str, query: &str) -> String {
    let enc = crate::search::encode(query);
    if template.contains("{q}") {
        template.replacen("{q}", &enc, 1)
    } else {
        template.replacen("%s", &enc, 1)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    #[serde(default, deserialize_with = "de_custom_engines")]
    pub custom_engines: Vec<CustomEngine>,
    /// Active custom engine (matched by URL or name); empty uses `engine`.
    pub custom_engine: String,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
}

impl SearchCfg {
    pub fn active_custom(&self) -> Option<&CustomEngine> {
        if self.custom_engine.is_empty() {
            return None;
        }
        if let Ok(canon) = validate_engine_url(&self.custom_engine) {
            return self.custom_engines.iter().find(|e| validate_engine_url(&e.url).ok().as_deref() == Some(canon.as_str()));
        }
        let target = self.custom_engine.trim().to_lowercase();
        if target.is_empty() {
            return None;
        }
        self.custom_engines.iter().find(|e| validate_engine_url(&e.url).is_ok() && e.name.to_lowercase() == target)
    }
    pub fn active_name(&self) -> &str {
        match self.active_custom() {
            Some(e) if !e.name.is_empty() => &e.name,
            Some(e) => &e.url,
            None => self.engine.name(),
        }
    }
    pub fn active_url(&self, q: &str) -> String {
        match self.active_custom() {
            Some(e) => format_engine_url(&e.url, q),
            None => self.engine.url(q),
        }
    }
    pub fn add_custom(&mut self, entry: CustomEngine) {
        let explicit = !clean_name(&entry.name).is_empty();
        self.add_custom_with_name(entry, explicit);
    }
    pub fn add_custom_with_name(&mut self, entry: CustomEngine, explicit_name: bool) {
        let Ok(url) = validate_engine_url(&entry.url) else { return };
        let name = sanitize_engine_name(&entry.name, &url);
        if let Some(existing) = self.custom_engines.iter_mut().find(|e| validate_engine_url(&e.url).ok().as_deref() == Some(url.as_str())) {
            existing.url = url.clone();
            if explicit_name {
                existing.name = name;
            }
        } else {
            self.custom_engines.push(CustomEngine { name, url: url.clone() });
        }
        self.custom_engine = url;
    }
    pub fn remove_custom(&mut self, url: &str) {
        let target = validate_engine_url(url).unwrap_or_else(|_| url.trim().to_string());
        let active_key = self.active_custom().map(|e| validate_engine_url(&e.url).unwrap_or_else(|_| e.url.trim().to_string()));
        let before = self.custom_engines.len();
        self.custom_engines.retain(|e| validate_engine_url(&e.url).unwrap_or_else(|_| e.url.trim().to_string()) != target);
        if (self.custom_engines.len() != before && active_key.as_deref() == Some(target.as_str())) || (!self.custom_engine.is_empty() && self.active_custom().is_none()) {
            self.custom_engine.clear();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    pub codex: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: Lang::Auto,
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            clock: Clock::Auto,
            week_starts_monday: true,
            welcomed: false,
            updates: true,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Live,
            tint: 0.62,
            accent: String::new(),
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            marquee: true,
            album_colour: true,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Disk, Memory, Cpu, Status, Pill, Apps, Ai],
            all_screens: true,
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Never,
            reserve_space: true,
            icon_size: 26.0,
            magnify: true,
            middle_click_closes: false,
            labels: true,
            disk: DiskShows::Free,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
            tray_pins: vec![],
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, custom_engines: vec![], custom_engine: String::new(), files: true, recent: true, all_apps: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, in_pill: true, codes: true, seconds: 6, agents: Agents::Off, shots: true, muted: vec![] }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, codex: true, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
        };
        c.repair();
        c
    }
    pub fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(*i));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
        // Validate and sanitize every entry first, resolving a name-based `custom_engine`
        // before deduplicating so an alias on a duplicate URL still binds to its canonical URL.
        let mut active_canon = if self.search.custom_engine.is_empty() { None } else { validate_engine_url(&self.search.custom_engine).ok() };
        let target_name = if !self.search.custom_engine.is_empty() && active_canon.is_none() { Some(clean_name(&self.search.custom_engine).to_lowercase()) } else { None };
        let mut seen_urls = std::collections::HashSet::new();
        self.search.custom_engines.retain_mut(|e| {
            let Ok(url) = validate_engine_url(&e.url) else { return false };
            let name = sanitize_engine_name(&e.name, &url);
            if active_canon.is_none() && target_name.as_deref().is_some_and(|t| !t.is_empty() && name.to_lowercase() == t) {
                active_canon = Some(url.clone());
            }
            if !seen_urls.insert(url.clone()) {
                return false;
            }
            e.url = url;
            e.name = name;
            true
        });
        self.search.custom_engine = active_canon.filter(|u| seen_urls.contains(u)).unwrap_or_default();
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn middle_click_keeps_the_old_default_and_remembers_the_choice() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        c.bar.middle_click_closes = true;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(c.bar.tray_pins.is_empty() && !c.bar.order.contains(&Island::Tray));
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert!(c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        c.bar.order.rotate_left(1);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.order.last(), Some(&Island::Tray));
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
    #[test]
    fn search_backwards_compatible_and_round_trip() {
        let old = Config::parse("[search]\nengine = \"duck-duck-go\"\n");
        assert_eq!(old.search.engine, Engine::DuckDuckGo);
        assert!(old.search.custom_engines.is_empty());
        assert!(old.search.custom_engine.is_empty());
        assert_eq!(old.search.active_name(), "DuckDuckGo");
        assert_eq!(old.search.active_url("rust lang"), "https://duckduckgo.com/?q=rust%20lang");

        let mut c = Config::default();
        c.search.add_custom(parse_custom_engine("Qwant | https://www.qwant.com/?q={q}").unwrap());
        c.search.custom_engines.push(parse_custom_engine("https://kagi.com/search?q=%s").unwrap());
        let parsed = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(parsed.search, c.search);
        assert_eq!(parsed.search.active_name(), "Qwant");
        assert_eq!(parsed.search.active_url("a&b"), "https://www.qwant.com/?q=a%26b");
    }
    #[test]
    fn validates_engine_urls_strictly() {
        assert_eq!(validate_engine_url("  https://www.qwant.com/?q={q}  "), Ok("https://www.qwant.com/?q={q}".into()));
        assert_eq!(validate_engine_url("  https://www.qwant.com/?q={q}\n"), Ok("https://www.qwant.com/?q={q}".into()));
        assert_eq!(validate_engine_url("HTTPS://KAGI.COM:443/search?q=%s"), Ok("https://kagi.com/search?q=%s".into()));
        assert_eq!(validate_engine_url("https://searx.example.org:8443/search?q={q}&lang=en%2DUS"), Ok("https://searx.example.org:8443/search?q={q}&lang=en%2DUS".into()));
        assert_eq!(validate_engine_url("https://localhost:8443/search?q={q}"), Ok("https://localhost:8443/search?q={q}".into()));
        assert_eq!(validate_engine_url("https://127.0.0.1:8443/search?q={q}"), Ok("https://127.0.0.1:8443/search?q={q}".into()));
        assert_eq!(validate_engine_url("https://[0:0:0:0:0:0:0:1]:443/search?q={q}"), Ok("https://[::1]/search?q={q}".into()));
        assert_eq!(validate_engine_url("https://[::1]:8443/search?q=%s"), Ok("https://[::1]:8443/search?q=%s".into()));

        for bad_scheme in [
            "http://www.qwant.com/?q={q}",
            "javascript:alert({q})",
            "file:///C:/index.html?q={q}",
            "data:text/html,{q}",
            "ms-settings:display?q={q}",
            "ftp://example.com/?q={q}",
            "http://first.example/?q={q}|https://second.example/?q={q}",
        ] {
            assert_eq!(validate_engine_url(bad_scheme), Err(EngineError::NotHttps), "{bad_scheme}");
        }
        for missing in ["https://www.qwant.com/", "https://www.qwant.com", "https://example.com/search?lang=en"] {
            assert_eq!(validate_engine_url(missing), Err(EngineError::MissingPlaceholder), "{missing}");
        }
        let too_long = format!("https://example.com/?q={{q}}&p={}", "a".repeat(MAX_ENGINE_URL));
        let long_label = format!("https://{}.example.com/?q={{q}}", "a".repeat(64));
        let long_host = format!("https://{}.com/?q={{q}}", vec!["a".repeat(60); 5].join("."));
        for invalid in [
            "",
            "   ",
            "https://google.com@evil.com/?q={q}",
            "https://{q}.evil.com/",
            "https://%s.evil.com/",
            "https:///?q={q}",
            "https://.example.com/?q={q}",
            "https://example.com./?q={q}",
            "https://example..com/?q={q}",
            "https://-bad.com/?q={q}",
            "https://example.com:0/?q={q}",
            "https://example.com:65536/?q={q}",
            "https://example.com:80:80/?q={q}",
            "https://example.com/?q={q} extra",
            "https://example.com/?q={q}\nx",
            "https://example.com/?q={q}\rx",
            "https://example.com/?q={q}\u{0}",
            "https://example.com/?q=\"{q}\"",
            "https://example.com/?q={q}&a=b\\c",
            "https://example.com/?q={q}&bad=%2",
            "https://example.com/?q={q}&bad=%ZZ",
            "https://example.com/?q={q}%",
            "https://example.com/?q={q}&b={q}",
            "https://example.com/?q=%s&b=%s",
            "https://example.com/?q={q}&s=%s",
            "https://999.999.999.999/?q={q}",
            "https://127.1/?q={q}",
            "https://01.2.3.4/?q={q}",
            "https://[not-ipv6]/?q={q}",
            "https://[::1/?q={q}",
            "https://intranet/?q={q}",
            "not-a-url",
            "://example.com/?q={q}",
            "https://example.com\\@evil.com/?q={q}",
            &too_long,
            &long_label,
            &long_host,
        ] {
            assert_eq!(validate_engine_url(invalid), Err(EngineError::InvalidUrl), "{invalid:?}");
        }
    }
    #[test]
    fn parses_custom_engine_formats_and_names() {
        assert_eq!(parse_custom_engine_input("https://www.qwant.com/?q={q}"), Ok((CustomEngine { name: "qwant.com".into(), url: "https://www.qwant.com/?q={q}".into() }, false)));
        assert_eq!(parse_custom_engine_input("  Qwant  |  https://www.qwant.com/?q={q}  "), Ok((CustomEngine { name: "Qwant".into(), url: "https://www.qwant.com/?q={q}".into() }, true)));
        assert_eq!(
            parse_custom_engine_input(" | https://search.brave.com:8443/search?q=%s"),
            Ok((CustomEngine { name: "search.brave.com".into(), url: "https://search.brave.com:8443/search?q=%s".into() }, false))
        );
        assert_eq!(
            parse_custom_engine_input("https://example.com/search?q={q}|lang:en"),
            Ok((CustomEngine { name: "example.com".into(), url: "https://example.com/search?q={q}|lang:en".into() }, false))
        );
        assert_eq!(parse_custom_engine_input("https://first.example/search?q={q}|https://second.example/?q={q}"), Err(EngineError::InvalidUrl));
        assert_eq!(parse_custom_engine_input("http://first.example/search?q={q}|https://second.example/?q={q}"), Err(EngineError::NotHttps));
        assert_eq!(parse_custom_engine_input("My:Search | https://kagi.com/search?q=%s").unwrap().0.name, "My:Search");
        assert_eq!(parse_custom_engine("Evil | http://evil.com/?q={q}"), Err(EngineError::NotHttps));
        assert_eq!(engine_name_from_url("https://[::1]:8443/search?q={q}"), "[::1]");

        let clean = parse_custom_engine("My\0\n\u{202E}\u{2066}Engine\u{2069} | https://kagi.com/search?q=%s").unwrap();
        assert_eq!(clean.name, "MyEngine");
        let all_hidden = parse_custom_engine_input("\u{202E}\u{200F}\u{061C}\0 | https://kagi.com/search?q=%s").unwrap();
        assert_eq!(all_hidden, (CustomEngine { name: "kagi.com".into(), url: "https://kagi.com/search?q=%s".into() }, false));
        let long = parse_custom_engine(&format!("{} | https://kagi.com/search?q=%s", "ą".repeat(100))).unwrap();
        assert_eq!(long.name.chars().count(), MAX_ENGINE_NAME);
        let long_domain = format!("https://{}.{}.com/?q={{q}}", "a".repeat(50), "b".repeat(50));
        assert_eq!(engine_name_from_url(&long_domain).chars().count(), MAX_ENGINE_NAME);
    }
    #[test]
    fn formats_urls_without_double_substitution() {
        assert_eq!(format_engine_url("https://www.qwant.com/?q={q}", "Łódź a&b=c"), "https://www.qwant.com/?q=%C5%81%C3%B3d%C5%BA%20a%26b%3Dc");
        assert_eq!(format_engine_url("https://www.qwant.com/?q={q}", "%s and {q}"), "https://www.qwant.com/?q=%25s%20and%20%7Bq%7D");
        assert_eq!(format_engine_url("https://kagi.com/search?q=%s", "{q} %s"), "https://kagi.com/search?q=%7Bq%7D%20%25s");
    }
    #[test]
    fn active_selection_dedup_remove_and_repair() {
        let mut s = SearchCfg::default();
        let (qwant, ex) = parse_custom_engine_input("Qwant | https://www.qwant.com/?q={q}").unwrap();
        s.add_custom_with_name(qwant, ex);
        // Re-adding bare URL preserves the custom name.
        let (bare, ex) = parse_custom_engine_input("https://WWW.QWANT.COM:443/?q={q}").unwrap();
        s.add_custom_with_name(bare, ex);
        assert_eq!(s.custom_engines.len(), 1);
        assert_eq!(s.active_name(), "Qwant");

        // Re-adding with an explicit name updates it.
        let (renamed, ex) = parse_custom_engine_input("Qwant Web | https://WWW.QWANT.COM/?q={q}").unwrap();
        s.add_custom_with_name(renamed, ex);
        assert_eq!(s.active_name(), "Qwant Web");

        // Name match still works for hand-edited config.toml.
        s.custom_engine = "qwant web".into();
        assert_eq!(s.active_name(), "Qwant Web");

        // Adding another engine with the same name keeps distinct URLs and selects the right one.
        let (kagi, ex) = parse_custom_engine_input("Qwant Web | https://kagi.com/search?q=%s").unwrap();
        s.add_custom_with_name(kagi, ex);
        let (c, ex) = parse_custom_engine_input("Mojeek | https://www.mojeek.com/search?q={q}").unwrap();
        s.add_custom_with_name(c, ex);
        assert_eq!(s.custom_engines.len(), 3);

        // Removing by URL is idempotent and never deletes the next engine.
        s.remove_custom("https://kagi.com:443/search?q=%s");
        s.remove_custom("https://kagi.com/search?q=%s");
        assert_eq!(s.custom_engines.len(), 2);
        assert_eq!(s.custom_engines[1].name, "Mojeek");
        assert_eq!(s.active_url("test"), "https://www.mojeek.com/search?q=test");

        // Removing the active engine falls back to the built-in engine.
        s.remove_custom("https://www.mojeek.com/search?q={q}");
        assert!(s.custom_engine.is_empty());
        assert_eq!(s.active_name(), "Google");
        assert_eq!(s.active_url("test"), Engine::Google.url("test"));

        // Repair preserves active engine across case, whitespace, and :443 normalization.
        let norm = Config::parse(
            r#"[search]
custom_engine = "  HTTPS://KAGI.COM:443/search?q=%s  "
custom_engines = [{ name = "Kagi", url = "HTTPS://KAGI.COM/search?q=%s" }]
"#,
        );
        assert_eq!(norm.search.custom_engine, "https://kagi.com/search?q=%s");
        assert_eq!(norm.search.active_name(), "Kagi");

        // Repair preserves active engine when selected by name in hand-edited TOML.
        let by_name = Config::parse(
            r#"[search]
custom_engine = " kagi "
custom_engines = [{ name = "Kagi", url = "https://kagi.com/search?q=%s" }]
"#,
        );
        assert_eq!(by_name.search.custom_engine, "https://kagi.com/search?q=%s");
        assert_eq!(by_name.search.active_name(), "Kagi");

        // Repair preserves active engine when an alias name sits on a deduplicated URL.
        let by_dup_alias = Config::parse(
            r#"[search]
custom_engine = "Alias"
custom_engines = [
    { name = "Original", url = "https://example.com/?q={q}" },
    { name = "Alias", url = "https://EXAMPLE.COM:443/?q={q}" },
]
"#,
        );
        assert_eq!(by_dup_alias.search.custom_engines, vec![CustomEngine { name: "Original".into(), url: "https://example.com/?q={q}".into() }]);
        assert_eq!(by_dup_alias.search.custom_engine, "https://example.com/?q={q}");
        assert_eq!(by_dup_alias.search.active_name(), "Original");

        // Repair drops invalid/duplicate URLs, fills blank names, clears dangling active.
        let repaired = Config::parse(
            r#"[search]
engine = "bing"
custom_engine = "missing"
custom_engines = [
    { name = "", url = "https://www.qwant.com/?q={q}" },
    { url = "https://kagi.com/search?q=%s" },
    { name = "Dup", url = "https://WWW.QWANT.COM:443/?q={q}" },
    { name = "Evil", url = "http://evil.com/?q={q}" },
    { name = "Bad", url = "https://{q}.evil.com/" },
    { name = "BadType", url = 123 },
    "stray-string",
]
"#,
        );
        assert_eq!(repaired.search.engine, Engine::Bing);
        assert_eq!(
            repaired.search.custom_engines,
            vec![CustomEngine { name: "qwant.com".into(), url: "https://www.qwant.com/?q={q}".into() }, CustomEngine { name: "kagi.com".into(), url: "https://kagi.com/search?q=%s".into() },]
        );
        assert!(repaired.search.custom_engine.is_empty());
        assert_eq!(repaired.search.active_name(), "Bing");
    }
    #[test]
    fn bad_custom_engines_type_preserves_other_search_fields() {
        let c = Config::parse("[search]\nengine = \"brave\"\nfiles = false\nrecent = false\nall_apps = false\ncustom_engines = \"nope\"\n");
        assert_eq!(c.search.engine, Engine::Brave);
        assert!(!c.search.files && !c.search.recent && !c.search.all_apps);
        assert!(c.search.custom_engines.is_empty());
    }
}
