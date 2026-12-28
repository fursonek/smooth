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
    /// What the disk island tells: the space that is left, how busy the drive is, or how fast it reads and writes.
    DiskShows { Free, Activity, Speed }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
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
    /// Spread of the shadow around glass, 0.5–2.0.
    pub shadow_size: f32,
    /// 0–1; `None` follows the theme.
    pub shadow_opacity: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    /// Distance of the bar from the screen edge it sits on, in interface units.
    pub edge_distance: f32,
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
    /// Persistent notification icon identities shown outside the tray panel, on the bar. At most three.
    pub tray_pins: Vec<String>,
    /// Persistent notification icon identities kept out of the tray panel.
    pub tray_hidden: Vec<String>,
    /// Show the input method state beside the network and sound icons.
    pub input_method: bool,
}

impl Bar {
    pub const MAX_TRAY_PINS: usize = 3;
    /// Hides an icon from the tray panel and from the bar, or brings it back.
    pub fn toggle_tray_hidden(&mut self, key: &str) {
        if let Some(at) = self.tray_hidden.iter().position(|k| k == key) {
            self.tray_hidden.remove(at);
        } else {
            self.tray_hidden.push(key.to_owned());
            self.tray_pins.retain(|k| k != key);
        }
    }
    pub fn is_tray_hidden(&self, key: &str) -> bool {
        self.tray_hidden.iter().any(|k| k == key)
    }
    /// Pins an icon to the status widget or takes it off. `running` are the icons there now: pins of
    /// apps that are not running do not take one of the three places, and make room when replaced.
    pub fn set_tray_pin(&mut self, key: &str, on: bool, running: &[String]) {
        if !on {
            self.tray_pins.retain(|k| k != key);
            return;
        }
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_hidden.retain(|k| k != key);
            return;
        }
        let mut next: Vec<String> = self.tray_pins.iter().filter(|k| running.contains(k)).cloned().collect();
        if next.len() < Self::MAX_TRAY_PINS {
            next.push(key.to_owned());
            self.tray_pins = next;
            self.tray_hidden.retain(|k| k != key);
        }
    }
    pub fn toggle_tray_pin(&mut self, key: &str, running: &[String]) {
        let on = !self.tray_pins.iter().any(|k| k == key);
        self.set_tray_pin(key, on, running);
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
    pub const EDGE_DISTANCE_MIN: f32 = 0.0;
    pub const EDGE_DISTANCE_MAX: f32 = 160.0;
    pub const EDGE_DISTANCE_DEFAULT: f32 = 8.0;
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
            shadow_size: 1.0,
            shadow_opacity: None,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            edge_distance: Self::EDGE_DISTANCE_DEFAULT,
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
            tray_hidden: vec![],
            input_method: true,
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
    /// Does anything need the notifications of other programs? If not, nobody reads them.
    pub fn reads_notifications(&self) -> bool {
        self.home.notifications || self.alerts.in_pill || self.alerts.codes
    }
    pub fn repair(&mut self) {
        // A language this version does not have, from a newer one or a typo, follows the system.
        if crate::i18n::find(&self.general.language).is_none() {
            self.general.language = crate::i18n::AUTO.into();
        }
        let mut seen = std::collections::HashSet::new();
        // The tray lives in the status island now; old bars may still list its separate one.
        self.bar.order.retain(|i| *i != Island::Tray && seen.insert(*i));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        let mut pins = std::collections::HashSet::new();
        self.bar.tray_pins.retain(|k| !k.is_empty() && pins.insert(k.clone()));
        self.bar.tray_pins.truncate(Bar::MAX_TRAY_PINS);
        let mut hidden = std::collections::HashSet::new();
        self.bar.tray_hidden.retain(|k| !k.is_empty() && !self.bar.tray_pins.contains(k) && hidden.insert(k.clone()));
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.look.shadow_size = if self.look.shadow_size.is_finite() { self.look.shadow_size.clamp(0.5, 2.0) } else { 1.0 };
        self.look.shadow_opacity = self.look.shadow_opacity.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0));
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        self.bar.edge_distance = if self.bar.edge_distance.is_finite() { self.bar.edge_distance.clamp(Bar::EDGE_DISTANCE_MIN, Bar::EDGE_DISTANCE_MAX).round() } else { Bar::EDGE_DISTANCE_DEFAULT };
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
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
    fn bar_edge_distance_is_clamped_and_keeps_its_default() {
        assert_eq!(Config::parse("").bar.edge_distance, Bar::EDGE_DISTANCE_DEFAULT);
        assert_eq!(Config::parse("[bar]\nedge_distance = -4").bar.edge_distance, Bar::EDGE_DISTANCE_MIN);
        assert_eq!(Config::parse("[bar]\nedge_distance = 999").bar.edge_distance, Bar::EDGE_DISTANCE_MAX);
        assert_eq!(Config::parse("[bar]\nedge_distance = 42.6").bar.edge_distance, 43.0);
    }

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
        assert!(!c.bar.order.contains(&Island::ShowDesktop));
        c.bar.order.push(Island::ShowDesktop);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn tray_pins_show_at_most_three_and_stay_out_of_the_order() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"tray\", \"pill\", \"apps\"]");
        assert!(!c.bar.order.contains(&Island::Tray), "the tray lives in the status island");
        let keys = ["app:chat:1", "guid:2222", "app:mail:3", "app:calc:4", "app:note:5"];
        let running: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        c.bar.set_tray_pin("app:chat:1", true, &running);
        c.bar.set_tray_pin("guid:2222", true, &running);
        c.bar.set_tray_pin("app:mail:3", true, &running);
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222", "app:mail:3"]);
        c.bar.set_tray_pin("app:calc:4", true, &running);
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222", "app:mail:3"], "a fourth pin waits");
        // Hiding an icon takes it off the bar, and showing it again does not bring the pin back.
        c.bar.toggle_tray_hidden("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "app:mail:3"]);
        assert_eq!(c.bar.tray_hidden, ["guid:2222"]);
        c.bar.toggle_tray_hidden("guid:2222");
        assert!(c.bar.tray_hidden.is_empty() && !c.bar.tray_pins.contains(&"guid:2222".to_string()));
        // Pinning an icon brings it out of hiding; with three pins already on the bar a fourth waits.
        c.bar.toggle_tray_hidden("app:note:5");
        c.bar.set_tray_pin("app:calc:4", true, &running);
        c.bar.set_tray_pin("app:note:5", true, &running);
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "app:mail:3", "app:calc:4"]);
        assert_eq!(c.bar.tray_hidden, ["app:note:5"]);
        // A pin whose app is not running makes room for a new one instead of blocking it.
        c.bar.set_tray_pin("app:calc:4", false, &running);
        c.bar.set_tray_pin("app:note:5", true, &running);
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "app:mail:3", "app:note:5"]);
        assert!(c.bar.tray_hidden.is_empty());
        let now_running: Vec<String> = ["app:chat:1", "app:note:5", "guid:2222"].iter().map(|k| k.to_string()).collect();
        c.bar.set_tray_pin("guid:2222", true, &now_running);
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "app:note:5", "guid:2222"], "the pin of an app that is gone gave way");
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!((saved.bar.tray_pins, saved.bar.tray_hidden), (c.bar.tray_pins, c.bar.tray_hidden));
        // The old separate island is gone from saved bars.
        let mut old = Config::default();
        old.bar.order.insert(3, Island::Tray);
        old.bar.order.push(Island::Tray);
        let parsed = Config::parse(&toml::to_string_pretty(&old).unwrap());
        assert!(!parsed.bar.order.contains(&Island::Tray));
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
        let c = Config::parse("[look]\nshadow_size = 9.0\nshadow_opacity = -1.0\n");
        assert_eq!((c.look.shadow_size, c.look.shadow_opacity), (2.0, Some(0.0)));
        let c = Config::parse("[look]\nshadow_size = \"wide\"\n");
        assert_eq!((c.look.shadow_size, c.look.shadow_opacity), (1.0, None));
        let c = Config::parse("[look]\nshadow_size = 1.25\nshadow_opacity = 0.4\n");
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
}
