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
// Where a window goes when it is minimised, and where it comes back from. `Icon`: to and from its own
// app cell on the bar of the same monitor. `Center`: the earlier behaviour, the middle of the screen.
choice!(MinimizeAnim { Icon, Center });
// Smooth's bar as a floating layer over ordinary windows (`Floating`), or the earlier behaviour: a strip
// reserved out of the work area, so maximised windows end above it (`Reserved`).
choice!(BarLayer { Floating, Reserved });
// Where a notification lands: the right lower corner of the monitor itself (`Corner`), or the earlier
// behaviour, above the Windows taskbar: the bottom of the work area (`WorkArea`).
choice!(NoticePlace { Corner, WorkArea });
// Panel behaviour in Peek mode: Normal always shows the full bar; Auto hides it to the pill after idle; Peek keeps only the pill until the pointer returns.
choice!(PeekMode { Normal, Auto, Peek });
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Lang { Auto, En, Ru });

/// Smooth used to offer Polish. A saved `language = "pl"` now falls back to `Auto`, or to `En` when the main
/// value has to fail, and the rest of the file is kept either way.
fn lang_of(v: &toml::Value, fallback: Lang) -> Lang {
    match v.as_str() {
        Some("en") => Lang::En,
        Some("ru") => Lang::Ru,
        Some("auto") => Lang::Auto,
        _ => fallback,
    }
}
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
    /// One small tile that hides every window on the screen, and brings them back.
    Desktop,
    Tray,
    /// The panel on the left where tray icons can be dropped.
    TrayDock,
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
        Island::Desktop,
        Island::Tray,
        Island::TrayDock,
    ];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status | Island::TrayDock)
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
    pub files: FilesCfg,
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
    /// Where a minimised window flies, and where a restored one comes back from.
    pub minimize_anim: MinimizeAnim,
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
    /// Title bars of other windows, and the dark mode of Explorer and Settings, follow Smooth.
    pub all_windows: bool,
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
    /// Smooth's bar as a floating layer over ordinary windows, or a strip reserved out of the work area.
    pub layer: BarLayer,
    /// Peek behaviour of the bar: always full, auto-hide to the pill, or pill only.
    pub peek: PeekMode,
    /// Hide the bar and the pill over a full-screen window.
    pub hide_in_fullscreen: bool,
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
    /// Tray icons in the panel on the left of the status island, in the order they were put there.
    pub tray_dock: Vec<String>,
}

impl Bar {
    /// Put a tray icon into the left panel.
    pub fn dock_tray(&mut self, key: &str) {
        if !self.tray_dock.iter().any(|k| k == key) {
            self.tray_dock.push(key.to_owned());
        }
    }
    pub fn undock_tray(&mut self, key: &str) {
        self.tray_dock.retain(|k| k != key);
    }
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub codes: bool,
    pub seconds: u32,
    /// Where they land: the corner of the monitor, or above the Windows taskbar as before.
    pub place: NoticePlace,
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

/// What the file panel remembers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilesCfg {
    /// Folders in the quick access list, full paths.
    pub pins: Vec<String>,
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
            minimize_anim: MinimizeAnim::Icon,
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
            all_windows: true,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Disk, Memory, Cpu, TrayDock, Status, Pill, Apps, Desktop, Ai],
            all_screens: true,
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            layer: BarLayer::Floating,
            peek: PeekMode::Normal,
            hide_in_fullscreen: false,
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
            tray_dock: vec![],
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
        Self { engine: Engine::Google, files: true, recent: true, all_apps: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, in_pill: true, codes: true, seconds: 6, place: NoticePlace::Corner, agents: Agents::Off, shots: true, muted: vec![] }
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
            files: section(&t, "files"),
        };
        // Older files had `[bar] reserve_space`. Read once: it says which layer the bar stands in.
        if let Some(v) = t.get("bar").and_then(|v| v.as_table()).and_then(|b| b.get("reserve_space")).and_then(|v| v.as_bool()) {
            c.migrate_reserve_space(v);
        }
        // Older files had `[bar] hide`: it becomes the new peek mode unless a mode is already saved.
        // `never` was the plain full bar; `covered` and `always` hid it by themselves, which is `Auto`.
        if let Some(bar) = t.get("bar").and_then(|v| v.as_table()) {
            if !bar.contains_key("peek") {
                if let Some(h) = bar.get("hide").and_then(|v| v.as_str()) {
                    c.bar.peek = match h {
                        "never" => PeekMode::Normal,
                        "covered" | "always" => PeekMode::Auto,
                        _ => c.bar.peek,
                    };
                }
            }
        }
        // A removed language in [general] must not cost the other keys of the section.
        if let Some(general) = t.get("general").and_then(|v| v.as_table()) {
            if let Some(v) = general.get("language") {
                if v.as_str().is_some_and(|s| !matches!(s, "auto" | "en" | "ru")) {
                    c.general.language = lang_of(v, c.general.language);
                }
            }
        }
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
        // The tray panel sits just left of the clock. Bar files from before it get it too.
        if !self.bar.order.contains(&Island::TrayDock) {
            let at = self.bar.order.iter().position(|i| *i == Island::Status).unwrap_or(0);
            self.bar.order.insert(at, Island::TrayDock);
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        let mut seen = std::collections::HashSet::new();
        self.files.pins.retain(|p| !p.is_empty() && seen.insert(p.to_lowercase()));
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
    }
    /// The earlier behaviour of the two groups in Settings: "Back to how it was". A window goes back to the
    /// middle of the screen, the bar reserves its strip again, and notifications sit above the Windows
    /// taskbar. Nothing else is touched: pins, tint, language, the app list and every other setting stay.
    pub fn restore_like_before(&mut self) {
        self.general.minimize_anim = MinimizeAnim::Center;
        self.bar.layer = BarLayer::Reserved;
        self.bar.peek = PeekMode::Normal;
        self.bar.hide_in_fullscreen = false;
        self.alerts.place = NoticePlace::WorkArea;
    }
    /// Whether the two groups still hold what "how it was" would set.
    pub fn like_before(&self) -> bool {
        self.general.minimize_anim == MinimizeAnim::Center
            && self.bar.layer == BarLayer::Reserved
            && self.bar.peek == PeekMode::Normal
            && !self.bar.hide_in_fullscreen
            && self.alerts.place == NoticePlace::WorkArea
    }
    /// Older files knew `reserve_space`: it is read once and becomes the layer the bar stands in.
    pub fn migrate_reserve_space(&mut self, reserve: bool) {
        if reserve {
            self.bar.layer = BarLayer::Reserved;
        }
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
        assert!(c.bar.order.contains(&Island::Tray), "it keeps the place it was dragged to");
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
        // The tray panel sits left of the clock and takes icons once each.
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::TrayDock).count(), 1);
        assert!(Config::default().bar.order.windows(2).any(|p| p == [Island::TrayDock, Island::Status]));
        c.bar.dock_tray("guid:2222");
        c.bar.dock_tray("guid:2222");
        assert_eq!(c.bar.tray_dock, ["guid:2222"]);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.undock_tray("guid:2222");
        assert!(c.bar.tray_dock.is_empty());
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
    /// `language = "pl"` from an older Smooth: no crash, other settings intact, language falls back to Auto.
    #[test]
    fn a_saved_polish_language_falls_back_and_keeps_the_rest() {
        let c = Config::parse("[general]\nlanguage = \"pl\"\nname = \"Ola\"\nsize = \"large\"\nweek_starts_monday = false\n[look]\ntint = 0.5\n");
        assert_eq!(c.general.language, Lang::Auto);
        assert_eq!((c.general.name.as_str(), c.general.size, c.general.week_starts_monday), ("Ola", Size::Large, false));
        assert_eq!(c.look.tint, 0.5);
        assert!(!toml::to_string_pretty(&c).unwrap().contains("\"pl\""));
        assert_eq!(Config::parse("[general]\nlanguage = \"ru\"\n").general.language, Lang::Ru);
        assert_eq!(Config::parse("[general]\nlanguage = \"en\"\n").general.language, Lang::En);
        assert_eq!(Config::parse("[general]\nlanguage = \"polski\"\nname = \"Ola\"\n").general.name, "Ola");
        assert_eq!(Config::parse("[general]\nlanguage = \"pl\"\n").general.language, Lang::Auto);
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(saved, c);
    }
    /// 0.6.4 files carry no new keys: they load as the desired behaviour, keeping every other setting.
    #[test]
    fn old_files_get_the_new_defaults_and_keep_their_settings() {
        let c = Config::parse("[general]\nname = \"Ola\"\n[look]\ntint = 0.5\n[bar]\nicon_size = 30.0\n[alerts]\nseconds = 10\n");
        assert_eq!((c.general.minimize_anim, c.bar.layer, c.alerts.place), (MinimizeAnim::Icon, BarLayer::Floating, NoticePlace::Corner));
        assert_eq!((c.general.name.as_str(), c.look.tint, c.bar.icon_size, c.alerts.seconds), ("Ola", 0.5, 30.0, 10));
    }
    /// A file that still says `reserve_space = true` gets the reserved strip back; `false` stays floating.
    #[test]
    fn reserve_space_becomes_the_layer() {
        assert_eq!(Config::parse("[bar]\nreserve_space = true\n").bar.layer, BarLayer::Reserved);
        assert_eq!(Config::parse("[bar]\nreserve_space = false\n").bar.layer, BarLayer::Floating);
        assert_eq!(Config::parse("[bar]\nlayer = \"reserved\"\n").bar.layer, BarLayer::Reserved);
        assert_eq!(Config::parse("[bar]\nlayer = \"floating\"\n").bar.layer, BarLayer::Floating);
        assert_eq!(Config::parse("[bar]\nlayer = \"nonsense\"\n").bar.layer, BarLayer::Floating);
    }
    /// "Back to how it was" touches the two groups only; everything else stays as the user left it.
    #[test]
    fn back_to_how_it_was_changes_only_the_two_groups() {
        let mut c = Config::default();
        c.general.name = "Ola".into();
        c.look.tint = 0.5;
        c.bar.layer = BarLayer::Floating;
        c.alerts.place = NoticePlace::Corner;
        c.general.minimize_anim = MinimizeAnim::Icon;
        c.bar.peek = PeekMode::Auto;
        c.bar.hide_in_fullscreen = true;
        c.bar.pins = Some(vec!["steam:1".into()]);
        c.alerts.muted = vec!["app:x".into()];
        let before = c.clone();
        assert!(!c.like_before());
        c.restore_like_before();
        assert!(c.like_before());
        let mut back = before;
        back.general.minimize_anim = MinimizeAnim::Center;
        back.bar.layer = BarLayer::Reserved;
        back.bar.peek = PeekMode::Normal;
        back.bar.hide_in_fullscreen = false;
        back.alerts.place = NoticePlace::WorkArea;
        assert_eq!(c, back, "nothing but the two groups moved");
        // And the round trip through the file keeps it.
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(saved, c);
        // The desired behaviour is one choice each, still selectable.
        let mut want = Config::default();
        want.restore_like_before();
        want.general.minimize_anim = MinimizeAnim::Icon;
        want.bar.layer = BarLayer::Floating;
        want.alerts.place = NoticePlace::Corner;
        assert!(!want.like_before());
        assert_eq!((want.general.minimize_anim, want.bar.layer, want.alerts.place), (MinimizeAnim::Icon, BarLayer::Floating, NoticePlace::Corner));
    }

    /// The removed `[bar] hide` key becomes the Peek mode without touching any other setting, and a
    /// saved `peek` always wins over it.
    #[test]
    fn old_hide_becomes_peek_mode_and_keeps_the_rest() {
        let never = Config::parse("[bar]\nhide = \"never\"\nicon_size = 30.0\n[general]\nname = \"Ola\"\n");
        assert_eq!((never.bar.peek, never.bar.icon_size, never.general.name.as_str()), (PeekMode::Normal, 30.0, "Ola"));
        assert_eq!(Config::parse("[bar]\nhide = \"covered\"\n").bar.peek, PeekMode::Auto);
        assert_eq!(Config::parse("[bar]\nhide = \"always\"\n").bar.peek, PeekMode::Auto);
        let both = Config::parse("[bar]\nhide = \"always\"\npeek = \"peek\"\n");
        assert_eq!(both.bar.peek, PeekMode::Peek);
        for m in PeekMode::ALL {
            let mut c = Config::default();
            c.bar.peek = *m;
            c.bar.hide_in_fullscreen = true;
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
            assert!(!toml::to_string_pretty(&c).unwrap().contains("hide = "));
        }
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
}
