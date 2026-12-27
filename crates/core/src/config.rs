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
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });
choice!(AppLayout { Tiles, List, Details });
choice!(AppScope { Apps, Desktop, Store, System });
choice!(TouchMode { Auto, On, Off });
choice!(ClipRetention { UntilDeleted, Day, Week });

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
    ShowDesktop,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Tray,
        Island::ShowDesktop,
    ];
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
    pub profiles: Profiles,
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
    /// `auto`, or the code of one of the languages in `i18n`.
    pub language: String,
    pub name: String,
    pub size: Size,
    pub touch: TouchMode,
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
    /// Per-display settings keyed by the Windows display device name.
    pub monitors: BTreeMap<String, MonitorBar>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorBar {
    pub edge: Edge,
    pub order: Vec<Island>,
    pub apps_on: AppsOn,
    pub hide: Hide,
    pub reserve_space: bool,
}

impl MonitorBar {
    pub fn capture(bar: &Bar) -> MonitorBar {
        Self { edge: bar.edge, order: bar.order.clone(), apps_on: bar.apps_on, hide: bar.hide, reserve_space: bar.reserve_space }
    }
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
    pub app_layout: AppLayout,
    pub app_scope: AppScope,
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
    pub clip_retention: ClipRetention,
    pub clip_excluded_apps: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profiles {
    pub selected: String,
    pub active: String,
    pub automatic: bool,
    pub items: Vec<Profile>,
    pub schedule: ScheduleRule,
    pub foreground_app: AppRule,
    pub calendar: CalendarRule,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub edge: Edge,
    pub order: Vec<Island>,
    pub apps_on: AppsOn,
    pub hide: Hide,
    pub reserve_space: bool,
    pub do_not_disturb: bool,
    pub theme: Theme,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduleRule {
    pub enabled: bool,
    pub from: u16,
    pub until: u16,
    pub profile: String,
}

impl Default for ScheduleRule {
    fn default() -> Self {
        Self { enabled: false, from: 9 * 60, until: 17 * 60, profile: String::new() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppRule {
    pub enabled: bool,
    pub executable: String,
    pub profile: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarRule {
    pub enabled: bool,
    pub title: String,
    pub profile: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    /// Read what the Claude app and Claude Code tell.
    pub claude: bool,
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
            language: crate::i18n::AUTO.into(),
            name: String::new(),
            size: Size::Normal,
            touch: TouchMode::Auto,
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
            monitors: BTreeMap::new(),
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
        Self { engine: Engine::Google, files: true, recent: true, all_apps: true, app_layout: AppLayout::Tiles, app_scope: AppScope::Apps }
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
        Self { github: String::new(), calendars: vec![], clipboard: true, clip_retention: ClipRetention::UntilDeleted, clip_excluded_apps: vec![] }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, claude: true, codex: true, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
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
    pub fn interface_scale(&self, touchscreen: bool) -> f32 {
        let touch = match self.general.touch {
            TouchMode::Auto => touchscreen,
            TouchMode::On => true,
            TouchMode::Off => false,
        };
        self.general.size.factor() * if touch { 1.12 } else { 1.0 }
    }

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
            profiles: section(&t, "profiles"),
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
    /// Does anything need the notifications of other programs? If not, nobody reads them.
    pub fn reads_notifications(&self) -> bool {
        self.home.notifications || self.alerts.in_pill || self.alerts.codes
    }
    pub fn repair(&mut self) {
        fn repair_order(order: &mut Vec<Island>) {
            let mut seen = std::collections::HashSet::new();
            order.retain(|i| seen.insert(*i));
            for (must, at) in [(Island::Pill, order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
                if !order.contains(&must) {
                    order.insert(at.min(order.len()), must);
                }
            }
        }
        // A language this version does not have, from a newer one or a typo, follows the system.
        if crate::i18n::find(&self.general.language).is_none() {
            self.general.language = crate::i18n::AUTO.into();
        }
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
        self.profiles.items.retain(|p| !p.id.is_empty() && !p.name.trim().is_empty() && p.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        for monitor in self.bar.monitors.values_mut() {
            repair_order(&mut monitor.order);
        }
        let mut profiles = std::collections::HashSet::new();
        self.profiles.items.retain(|p| profiles.insert(p.id.clone()));
        for profile in &mut self.profiles.items {
            repair_order(&mut profile.order);
        }
        for id in [&mut self.profiles.selected, &mut self.profiles.active] {
            if !self.profiles.items.iter().any(|p| p.id == **id) {
                id.clear();
            }
        }
        for target in [&mut self.profiles.schedule.profile, &mut self.profiles.foreground_app.profile, &mut self.profiles.calendar.profile] {
            if !self.profiles.items.iter().any(|p| p.id == **target) {
                target.clear();
            }
        }
        self.profiles.schedule.from = self.profiles.schedule.from.min(1439);
        self.profiles.schedule.until = self.profiles.schedule.until.min(1439);
        self.profiles.foreground_app.executable = self.profiles.foreground_app.executable.trim().to_string();
        self.profiles.calendar.title = self.profiles.calendar.title.trim().to_string();
        let mut exclusions = std::collections::HashSet::new();
        self.feeds.clip_excluded_apps = self.feeds.clip_excluded_apps.iter().filter_map(|app| normalize_executable(app)).filter(|app| exclusions.insert(app.to_ascii_lowercase())).collect();
    }
    pub fn add_profile(&mut self, name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let mut suffix = self.profiles.items.len() + 1;
        let mut id = format!("profile-{suffix}");
        while self.profiles.items.iter().any(|p| p.id == id) {
            suffix += 1;
            id = format!("profile-{suffix}");
        }
        let profile = Profile {
            id: id.clone(),
            name: name.to_owned(),
            edge: self.bar.edge,
            order: self.bar.order.clone(),
            apps_on: self.bar.apps_on,
            hide: self.bar.hide,
            reserve_space: self.bar.reserve_space,
            do_not_disturb: self.alerts.do_not_disturb,
            theme: self.look.theme,
        };
        self.profiles.items.push(profile);
        self.profiles.selected = id.clone();
        self.profiles.active = id.clone();
        Some(id)
    }
    pub fn select_profile(&mut self, id: &str, manual: bool) -> bool {
        let Some(profile) = self.profiles.items.iter().find(|p| p.id == id).cloned() else { return false };
        self.bar.edge = profile.edge;
        self.bar.order = profile.order;
        self.bar.apps_on = profile.apps_on;
        self.bar.hide = profile.hide;
        self.bar.reserve_space = profile.reserve_space;
        self.alerts.do_not_disturb = profile.do_not_disturb;
        self.look.theme = profile.theme;
        self.profiles.active = id.to_owned();
        if manual {
            self.profiles.selected = id.to_owned();
        }
        true
    }
    pub fn sync_active_profile(&mut self) {
        let id = self.profiles.active.clone();
        if let Some(profile) = self.profiles.items.iter_mut().find(|p| p.id == id) {
            profile.edge = self.bar.edge;
            profile.order = self.bar.order.clone();
            profile.apps_on = self.bar.apps_on;
            profile.hide = self.bar.hide;
            profile.reserve_space = self.bar.reserve_space;
            profile.do_not_disturb = self.alerts.do_not_disturb;
            profile.theme = self.look.theme;
        }
    }
    /// Rules take precedence by foreground app, active calendar event, then local schedule.
    pub fn automatic_profile(&self, minute: u16, executable: &str, event_title: Option<&str>) -> Option<&str> {
        if !self.profiles.automatic {
            return None;
        }
        let p = &self.profiles;
        let app = normalize_executable(&p.foreground_app.executable);
        if p.foreground_app.enabled && app.as_deref().is_some_and(|app| app.eq_ignore_ascii_case(&normalize_executable(executable).unwrap_or_default())) {
            return nonempty(&p.foreground_app.profile);
        }
        if p.calendar.enabled && event_title.is_some_and(|title| !p.calendar.title.is_empty() && title.to_lowercase().contains(&p.calendar.title.to_lowercase())) {
            return nonempty(&p.calendar.profile);
        }
        if p.schedule.enabled {
            let from = p.schedule.from;
            let until = p.schedule.until;
            let in_range = if from <= until { (from..until).contains(&minute) } else { minute >= from || minute < until };
            if in_range {
                return nonempty(&p.schedule.profile);
            }
        }
        nonempty(&p.selected)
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

fn nonempty(s: &str) -> Option<&str> {
    (!s.is_empty()).then_some(s)
}

pub fn normalize_executable(path: &str) -> Option<String> {
    let name = Path::new(path.trim()).file_name()?.to_string_lossy();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_ascii_lowercase())
}

pub fn clip_excludes(exclusions: &[String], owner_path: &str) -> bool {
    normalize_executable(owner_path).is_some_and(|owner| exclusions.iter().any(|app| app.eq_ignore_ascii_case(&owner)))
}

pub fn parse_clock_minute(text: &str) -> Option<u16> {
    let (hour, minute) = text.trim().split_once(':')?;
    let hour: u16 = hour.parse().ok()?;
    let minute: u16 = minute.parse().ok()?;
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

pub fn format_clock_minute(minute: u16) -> String {
    format!("{:02}:{:02}", (minute / 60) % 24, minute % 60)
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
        c.search.app_layout = AppLayout::Details;
        c.search.app_scope = AppScope::System;
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert!(!c.bar.order.contains(&Island::ShowDesktop));
        c.bar.order.push(Island::ShowDesktop);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn app_library_options_default_for_existing_configs() {
        let c = Config::parse("[search]\nall_apps = true");
        assert_eq!((c.search.app_layout, c.search.app_scope), (AppLayout::Tiles, AppScope::Apps));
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
    fn languages_round_trip() {
        for lang in ["auto", "en", "pl", "ru"] {
            let c = Config::parse(&format!("[general]\nlanguage = \"{lang}\"\n"));
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
            assert_eq!(c.general.language, lang);
        }
        assert_eq!(Config::parse("[general]\nlanguage = \"unknown\"\n").general.language, "auto");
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
    fn profiles_capture_settings_and_rules_follow_a_fixed_priority() {
        let mut c = Config::default();
        let work = c.add_profile("Work").unwrap();
        c.bar.hide = Hide::Always;
        c.sync_active_profile();
        let game = c.add_profile("Gaming").unwrap();
        c.profiles.schedule = ScheduleRule { enabled: true, from: 22 * 60, until: 6 * 60, profile: work.clone() };
        c.profiles.foreground_app = AppRule { enabled: true, executable: "game.exe".into(), profile: game.clone() };
        c.profiles.calendar = CalendarRule { enabled: true, title: "meeting".into(), profile: work.clone() };
        c.profiles.automatic = true;

        assert_eq!(c.automatic_profile(23 * 60, r"C:\Games\GAME.EXE", Some("meeting")), Some(game.as_str()));
        assert_eq!(c.automatic_profile(23 * 60, "editor.exe", None), Some(work.as_str()));
        assert_eq!(c.automatic_profile(8 * 60, "editor.exe", Some("Weekly MEETING")), Some(work.as_str()));
        assert_eq!(c.automatic_profile(8 * 60, "editor.exe", None), Some(game.as_str()));
        assert!(c.select_profile(&work, true));
        assert_eq!(c.bar.hide, Hide::Always);
        assert_eq!(c.profiles.selected, work);
    }

    #[test]
    fn parses_local_schedule_times_and_normalizes_executable_names() {
        assert_eq!(parse_clock_minute("09:05"), Some(545));
        assert_eq!(parse_clock_minute("24:00"), None);
        assert_eq!(parse_clock_minute("12:60"), None);
        assert_eq!(format_clock_minute(545), "09:05");
        assert_eq!(normalize_executable(r"C:\Apps\Browser.EXE").as_deref(), Some("browser.exe"));
    }

    #[test]
    fn monitor_settings_round_trip_and_keep_the_global_fallback() {
        let mut c = Config::default();
        let global = c.bar.order.clone();
        let mut screen = MonitorBar::capture(&c.bar);
        screen.edge = Edge::Top;
        screen.hide = Hide::Always;
        screen.order = vec![Island::Status, Island::Pill, Island::Apps];
        c.bar.monitors.insert(r"\\.\DISPLAY2".into(), screen);

        let parsed = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(parsed, c);
        assert_eq!(parsed.bar.order, global);
        assert_eq!(parsed.bar.monitors[r"\\.\DISPLAY2"].edge, Edge::Top);
    }

    #[test]
    fn touch_scale_obeys_automatic_and_manual_modes() {
        let mut c = Config::default();
        assert_eq!((c.interface_scale(false), c.interface_scale(true)), (1.0, 1.12));
        c.general.touch = TouchMode::On;
        assert_eq!(c.interface_scale(false), 1.12);
        c.general.touch = TouchMode::Off;
        assert_eq!(c.interface_scale(true), 1.0);
    }

    #[test]
    fn clipboard_exclusions_match_the_owner_executable_only() {
        let exclusions = vec!["password-manager.exe".into()];
        assert!(clip_excludes(&exclusions, r"C:\Program Files\Vault\PASSWORD-MANAGER.EXE"));
        assert!(!clip_excludes(&exclusions, r"C:\Program Files\Vault\password-manager-helper.exe"));
        assert!(!clip_excludes(&exclusions, ""));
    }
}
