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

choice!(
    /// Which bar: the dock at the bottom of the screen, or the one at the top.
    Edge { Bottom, Top }
);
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
choice!(
    /// The last one goes without AM and PM.
    Clock { Auto, H24, H12, Bare }
);
choice!(
    /// How the bar writes a date.
    DateStyle { Weekday, DayMonth, Words, WordsDay, Dmy, DmyShort, DayDmy, Slashes, Mdy, Iso, Off }
);
choice!(
    /// How much room there is around and between what the islands show. By itself, there is less the larger they are.
    Spacing { Auto, Small, Normal, Wide }
);
choice!(Units { Celsius, Fahrenheit });
choice!(Lang { Auto, En, Pl });
choice!(Size { Normal, Small, Large, Larger });
choice!(
    /// Where the top bar is when it is one piece: a little below the edge, hanging from it, or all along it.
    Fit { Float, Edge, Full }
);
choice!(
    /// What the top bar is made of: the glass of everything else, nothing at all, or a colour.
    Skin { Glass, Clear, Black, Graphite, Midnight, Ocean, Forest, Plum, Sunset, Rose, Sky, Paper }
);
choice!(
    /// One of the small tiles in quick settings.
    Tile {
        Quiet,
        Focus,
        Dark,
        Screenshot,
        Picker,
        Night,
        Cast,
        Access,
        WindowsDark,
        Awake,
        Tasks,
        Calculator,
        Terminal,
        Files,
        Clipboard,
        Wallpaper,
        Hotspot,
        Vpn,
        Display,
        Keyboard,
        Windows,
        Lock,
        Sleep
    }
);
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

impl Skin {
    /// Dark or light; `None` if it follows the theme.
    pub fn dark(self) -> Option<bool> {
        self.colours().map(|_| !matches!(self, Skin::Rose | Skin::Sky | Skin::Paper))
    }
    /// The colour at the top, the one at the bottom, and the one that stands out from both.
    pub fn colours(self) -> Option<[u32; 3]> {
        Some(match self {
            Skin::Glass | Skin::Clear => return None,
            Skin::Black => [0x000000, 0x000000, 0x8ab4ff],
            Skin::Graphite => [0x2b2d31, 0x1f2124, 0xa9b4c8],
            Skin::Midnight => [0x141b34, 0x0c1124, 0x7aa2f7],
            Skin::Ocean => [0x0b3a53, 0x072a3e, 0x4cc9f0],
            Skin::Forest => [0x12372a, 0x0b261d, 0x6ee7a8],
            Skin::Plum => [0x35184a, 0x240f35, 0xd29bff],
            Skin::Sunset => [0x5b2148, 0x7a2e2e, 0xffb36b],
            Skin::Rose => [0xffdfe8, 0xffd0dd, 0xc2255c],
            Skin::Sky => [0xd9ecff, 0xc6e1ff, 0x1864ab],
            Skin::Paper => [0xfbfaf7, 0xf1efe9, 0x3b5bdb],
        })
    }
}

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
    Pill,
    Apps,
    /// Network, sound and battery.
    Quick,
    Clock,
    Weather,
    /// The icons of programs in the background.
    Tray,
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
}

impl Island {
    /// The most important ones first: on a narrow screen the last of them give way.
    pub const ALL: &'static [Island] = &[
        Island::Pill,
        Island::Apps,
        Island::Quick,
        Island::Clock,
        Island::Weather,
        Island::Tray,
        Island::Ai,
        Island::Memory,
        Island::Cpu,
        Island::Disk,
        Island::Network,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
    ];
    /// Nothing else leads to what these do; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Quick)
    }
    /// Where it goes at the top when nobody said where.
    pub fn usual(self) -> Zone {
        match self {
            Island::Pill => Zone::Left,
            Island::Clock | Island::Weather => Zone::Middle,
            _ => Zone::Right,
        }
    }
    /// The apps are the dock.
    pub fn may_go(self, e: Edge) -> bool {
        self != Island::Apps || e == Edge::Bottom
    }
}

/// The parts of the top bar, and the dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Left,
    Middle,
    Right,
    Dock,
}
impl Zone {
    pub const ALL: [Zone; 4] = [Zone::Left, Zone::Middle, Zone::Right, Zone::Dock];
    pub fn edge(self) -> Edge {
        if self == Zone::Dock {
            Edge::Bottom
        } else {
            Edge::Top
        }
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
    pub quick: QuickCfg,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickCfg {
    /// The small tiles, in order.
    pub tiles: Vec<Tile>,
}
impl Default for QuickCfg {
    fn default() -> Self {
        Self { tiles: Tile::ALL[..8].to_vec() }
    }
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
    pub date: DateStyle,
    /// On the bar the time comes before the date.
    pub time_first: bool,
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
    /// The bar at the top of the screen, in three parts.
    pub left: Vec<Island>,
    pub middle: Vec<Island>,
    pub right: Vec<Island>,
    /// The one at the bottom.
    pub dock: Vec<Island>,
    /// On top of the size of everything.
    pub top_size: f32,
    pub dock_size: f32,
    /// The islands at the top lie on one piece of glass, `top_length` of the screen long and
    /// `top_height` units high.
    pub top_one: bool,
    pub top_fit: Fit,
    pub top_length: f32,
    pub top_height: f32,
    /// What is left free above and below it where it floats.
    pub top_gap: f32,
    pub top_skin: Skin,
    /// The one it had when the theme was the other way round.
    pub other_skin: Skin,
    pub top_shadow: bool,
    /// How much of its colour each bar gives up: 0 as it is, 1 only blurred glass.
    pub top_clear: f32,
    pub dock_clear: f32,
    /// Islands that are larger or smaller than the bar they are on, by how much.
    pub sizes: BTreeMap<Island, f32>,
    /// The pill tells only what the song is called, and that in short.
    pub short_song: bool,
    pub spacing: Spacing,
    /// The icons of programs in the background are out, not behind their arrow.
    pub tray_open: bool,
    pub top_hide: Hide,
    pub dock_hide: Hide,
    /// Only while that bar never hides.
    pub top_reserve: bool,
    pub dock_reserve: bool,
    pub all_screens: bool,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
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
            if self.zone_of(Island::Tray).is_none() {
                self.send(Island::Tray, Some(Edge::Top));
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
            date: DateStyle::Weekday,
            time_first: false,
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
            left: vec![Pill],
            middle: vec![Weather, Clock],
            right: vec![Ai, Tray, Quick],
            dock: vec![Apps],
            top_size: 0.85,
            dock_size: 1.0,
            top_one: false,
            top_fit: Fit::Float,
            top_length: 0.7,
            top_height: 40.0,
            top_gap: 6.0,
            top_skin: Skin::Glass,
            other_skin: Skin::Glass,
            top_shadow: true,
            top_clear: 0.0,
            dock_clear: 0.0,
            sizes: BTreeMap::new(),
            short_song: false,
            spacing: Spacing::Auto,
            tray_open: true,
            top_hide: Hide::Never,
            dock_hide: Hide::Never,
            top_reserve: true,
            dock_reserve: true,
            all_screens: true,
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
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

impl Bar {
    /// How small and how large a bar can be made.
    pub const SIZES: (f32, f32) = (0.6, 1.6);
    /// The same for the bar in one piece: its share of the screen, and its height.
    pub const LENGTHS: (f32, f32) = (0.3, 1.0);
    pub const HEIGHTS: (f32, f32) = (24.0, 72.0);
    pub const GAPS: (f32, f32) = (0.0, 20.0);
    /// How high an island is at its natural size.
    pub const ISLAND: f32 = 40.0;
    /// What it needs of that on a bar in one piece, where there is no glass of its own around it.
    pub const TIGHT: f32 = 26.0;

    pub fn clear(&self, e: Edge) -> f32 {
        match e {
            Edge::Top => self.top_clear,
            Edge::Bottom => self.dock_clear,
        }
    }
    /// What the usual gaps of an island are multiplied by.
    pub fn gaps(&self, i: Island) -> f32 {
        // Without glass of its own it needs less around it.
        let one = self.top_one && self.edge_of(i) == Some(Edge::Top);
        match self.spacing {
            Spacing::Auto => (if one { 0.36 } else { 0.55 } / self.zoom(i)).clamp(0.3, 0.7),
            Spacing::Small => 0.3,
            Spacing::Normal => 1.0,
            Spacing::Wide => 1.5,
        }
    }

    /// How large an island is drawn: as its bar, and then as it was told itself.
    pub fn zoom(&self, i: Island) -> f32 {
        let e = self.edge_of(i).unwrap_or(Edge::Top);
        let z = self.size(e) * self.own(i);
        if e == Edge::Top && self.top_one {
            z.min(self.top_height / Self::TIGHT)
        } else {
            z
        }
    }
    /// How much larger than its bar an island was made.
    pub fn own(&self, i: Island) -> f32 {
        self.sizes.get(&i).copied().unwrap_or(1.0)
    }
    pub fn set_own(&mut self, i: Island, v: f32) {
        if v == 1.0 {
            self.sizes.remove(&i);
        } else {
            self.sizes.insert(i, v);
        }
    }

    /// The bar in one piece is never lower than what is on it, so one makes room for the other.
    pub fn resize(&mut self, e: Edge, size: f32) {
        match e {
            Edge::Bottom => self.dock_size = size,
            Edge::Top => {
                self.top_size = size;
                self.top_height = self.top_height.max((size * Self::TIGHT).round());
            }
        }
    }
    pub fn set_height(&mut self, h: f32) {
        self.top_height = h;
        self.top_size = self.top_size.min(h / Self::TIGHT).max(Self::SIZES.0);
    }

    pub fn zone(&self, z: Zone) -> &Vec<Island> {
        match z {
            Zone::Left => &self.left,
            Zone::Middle => &self.middle,
            Zone::Right => &self.right,
            Zone::Dock => &self.dock,
        }
    }
    fn zone_mut(&mut self, z: Zone) -> &mut Vec<Island> {
        match z {
            Zone::Left => &mut self.left,
            Zone::Middle => &mut self.middle,
            Zone::Right => &mut self.right,
            Zone::Dock => &mut self.dock,
        }
    }
    /// Everything on both bars.
    pub fn islands(&self) -> impl Iterator<Item = Island> + '_ {
        Zone::ALL.into_iter().flat_map(|z| self.zone(z).iter().copied())
    }
    pub fn zone_of(&self, i: Island) -> Option<Zone> {
        Zone::ALL.into_iter().find(|z| self.zone(*z).contains(&i))
    }
    /// The bar an island is on, if it is on one.
    pub fn edge_of(&self, i: Island) -> Option<Edge> {
        self.zone_of(i).map(Zone::edge)
    }
    pub fn empty(&self, e: Edge) -> bool {
        Zone::ALL.into_iter().filter(|z| z.edge() == e).all(|z| self.zone(z).is_empty())
    }
    pub fn remove(&mut self, i: Island) {
        for z in Zone::ALL {
            self.zone_mut(z).retain(|x| *x != i);
        }
    }
    /// Put an island before the one that has this place among the others of the zone.
    pub fn place(&mut self, i: Island, z: Zone, at: usize) {
        if !i.may_go(z.edge()) {
            return;
        }
        self.remove(i);
        let v = self.zone_mut(z);
        v.insert(at.min(v.len()), i);
    }
    /// Put an island on a bar, or on none, without saying where on it.
    pub fn send(&mut self, i: Island, to: Option<Edge>) {
        match to {
            _ if self.edge_of(i) == to => {}
            None if !i.fixed() => self.remove(i),
            None => {}
            Some(Edge::Bottom) => self.place(i, Zone::Dock, usize::MAX),
            // The corner belongs to what is there already.
            Some(Edge::Top) => self.place(i, i.usual(), if i.usual() == Zone::Right { 0 } else { usize::MAX }),
        }
    }
    pub fn size(&self, e: Edge) -> f32 {
        match e {
            Edge::Bottom => self.dock_size,
            Edge::Top => self.top_size,
        }
    }
    pub fn hide(&self, e: Edge) -> Hide {
        match e {
            Edge::Bottom => self.dock_hide,
            Edge::Top => self.top_hide,
        }
    }
    /// Whether windows are kept off that bar.
    pub fn reserves(&self, e: Edge) -> bool {
        let on = match e {
            Edge::Bottom => self.dock_reserve,
            Edge::Top => self.top_reserve,
        };
        on && self.hide(e) == Hide::Never && !self.empty(e)
    }
    /// Back to where everything was in the beginning.
    pub fn tidy(&mut self) {
        let d = Bar::default();
        (self.left, self.middle, self.right, self.dock) = (d.left, d.middle, d.right, d.dock);
        (self.top_size, self.dock_size) = (d.top_size, d.dock_size);
        (self.top_length, self.top_height) = (d.top_length, d.top_height);
        self.sizes.clear();
    }
    /// There used to be a single bar, with one list of islands. Its apps stay where they
    /// are, everything else that was on it goes to the top.
    fn split_up(&mut self, old: &toml::Table) {
        let Some(order) = old.get("order").and_then(|o| o.as_array()) else { return };
        if ["left", "middle", "right", "dock"].iter().any(|k| old.contains_key(*k)) {
            return;
        }
        let was: Vec<Island> = order.iter().filter_map(|i| i.clone().try_into().ok()).collect();
        if !was.contains(&Island::Ai) {
            self.remove(Island::Ai);
        }
        for i in was.into_iter().rev() {
            self.send(i, Some(self.edge_of(i).unwrap_or(Edge::Top)));
        }
        if let Some(h) = old.get("hide").and_then(|h| h.clone().try_into().ok()) {
            self.dock_hide = h;
        }
        if let Some(r) = old.get("reserve_space").and_then(|r| r.as_bool()) {
            self.dock_reserve = r;
        }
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
            quick: section(&t, "quick"),
        };
        if let Some(old) = t.get("bar").and_then(|b| b.as_table()) {
            c.bar.split_up(old);
        }
        c.repair();
        c
    }
    /// Everything dark or everything light. A colour of the top bar gives way to the one it had on the other side.
    pub fn darken(&mut self, dark: bool) {
        self.look.theme = if dark { Theme::Dark } else { Theme::Light };
        let b = &mut self.bar;
        if b.top_skin.dark().is_some_and(|d| d != dark) {
            std::mem::swap(&mut b.top_skin, &mut b.other_skin);
            if b.top_skin.dark() != Some(dark) {
                b.top_skin = if dark { Skin::Black } else { Skin::Paper };
            }
        }
    }
    pub fn repair(&mut self) {
        let mut tiles = vec![];
        self.quick.tiles.retain(|t| {
            !tiles.contains(t) && {
                tiles.push(*t);
                true
            }
        });
        let mut seen = std::collections::HashSet::new();
        for z in Zone::ALL {
            self.bar.zone_mut(z).retain(|i| i.may_go(z.edge()) && seen.insert(*i));
        }
        for (must, z, at) in [(Island::Pill, Zone::Left, 0), (Island::Quick, Zone::Right, usize::MAX), (Island::Apps, Zone::Dock, usize::MAX)] {
            if self.bar.zone_of(must).is_none() {
                self.bar.place(must, z, at);
            }
        }
        let d = Bar::default();
        let b = &mut self.bar;
        for (v, (least, most), usual) in [
            (&mut b.top_clear, (0.0, 1.0), 0.0),
            (&mut b.dock_clear, (0.0, 1.0), 0.0),
            (&mut b.top_size, Bar::SIZES, d.top_size),
            (&mut b.dock_size, Bar::SIZES, d.dock_size),
            (&mut b.top_length, Bar::LENGTHS, d.top_length),
            (&mut b.top_height, Bar::HEIGHTS, d.top_height),
            (&mut b.top_gap, Bar::GAPS, d.top_gap),
        ] {
            *v = if v.is_finite() { v.clamp(least, most) } else { usual };
        }
        b.sizes.retain(|_, v| v.is_finite() && *v != 1.0);
        b.sizes.values_mut().for_each(|v| *v = v.clamp(Bar::SIZES.0, Bar::SIZES.1));
        b.resize(Edge::Top, b.top_size);
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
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
    fn dark_and_light_take_the_bar_along() {
        let mut c = Config::default();
        c.bar.top_skin = Skin::Midnight;
        c.darken(false);
        assert_eq!((c.look.theme, c.bar.top_skin), (Theme::Light, Skin::Paper));
        c.bar.top_skin = Skin::Sky;
        c.darken(true);
        assert_eq!((c.look.theme, c.bar.top_skin), (Theme::Dark, Skin::Midnight));
        c.darken(false);
        assert_eq!(c.bar.top_skin, Skin::Sky);
        // What follows the theme is left alone.
        c.bar.top_skin = Skin::Glass;
        c.darken(true);
        assert_eq!(c.bar.top_skin, Skin::Glass);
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
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        let mut c = Config::parse("[bar]\nright = [\"cpu\", \"quick\"]");
        assert!(c.bar.tray_pins.is_empty() && c.bar.zone_of(Island::Tray).is_none());
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert_eq!(c.bar.right, [Island::Tray, Island::Cpu, Island::Quick]);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        c.bar.place(Island::Tray, Zone::Dock, 0);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.zone_of(Island::Tray), Some(Zone::Dock));
        assert_eq!(c.bar.islands().filter(|i| *i == Island::Tray).count(), 1);
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse(
            "[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\nright = [\"cpu\", \"cpu\", \"apps\"]\ntop_size = \"huge\"\ndock_size = 9.0\n",
        );
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for one in [Island::Pill, Island::Apps, Island::Quick, Island::Cpu] {
            assert_eq!(c.bar.islands().filter(|i| *i == one).count(), 1, "{one:?}");
        }
        assert_eq!((c.bar.edge_of(Island::Apps), c.bar.top_size, c.bar.dock_size), (Some(Edge::Bottom), 0.85, 1.6));
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn a_single_bar_becomes_two() {
        use Island::*;
        let c = Config::parse("[bar]\nedge = \"bottom\"\norder = [\"disk\", \"status\", \"pill\", \"apps\", \"cpu\"]\nhide = \"always\"\nreserve_space = false\nmagnify = false\n");
        let b = &c.bar;
        assert_eq!((&b.left[..], &b.middle[..], &b.right[..], &b.dock[..]), (&[Pill][..], &[Weather, Clock][..], &[Disk, Cpu, Tray, Quick][..], &[Apps][..]));
        assert_eq!((b.dock_hide, b.top_hide, b.dock_reserve, b.top_reserve, b.magnify), (Hide::Always, Hide::Never, false, true, false));
        // Once written it is no longer an old one.
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn islands_move_between_the_bars() {
        use Island::*;
        let mut b = Bar::default();
        b.send(Memory, Some(Edge::Top));
        b.send(Github, Some(Edge::Bottom));
        assert_eq!((&b.right[..], &b.dock[..]), (&[Memory, Ai, Tray, Quick][..], &[Apps, Github][..]));
        b.place(Clock, Zone::Left, 0);
        b.place(Quick, Zone::Dock, 1);
        assert_eq!((&b.left[..], &b.middle[..], &b.dock[..]), (&[Clock, Pill][..], &[Weather][..], &[Apps, Quick, Github][..]));
        // Within one zone the place is counted without the island itself.
        b.place(Memory, Zone::Right, 2);
        assert_eq!(b.right, [Ai, Tray, Memory]);
        // What nothing else can replace stays, and so do the apps in the dock.
        b.send(Quick, None);
        b.place(Apps, Zone::Middle, 0);
        b.send(Github, None);
        assert_eq!(b.dock, [Apps, Quick]);
        b.tidy();
        assert_eq!(b, Bar::default());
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
    fn a_bar_in_one_piece_holds_what_is_on_it() {
        let mut b = Bar::default();
        b.set_height(26.0);
        assert_eq!((b.top_size, b.top_height), (0.85, 26.0));
        b.resize(Edge::Top, 1.5);
        assert_eq!((b.top_size, b.top_height), (1.5, 39.0));
        b.set_height(26.0);
        assert_eq!((b.top_size, b.top_height), (1.0, 26.0));
        b.set_height(72.0);
        assert_eq!((b.top_size, b.top_height), (1.0, 72.0));
        let c = Config::parse("[bar]\ntop_one = true\ntop_fit = \"edge\"\ntop_length = 7.0\ntop_height = nan\ntop_size = 1.6\n");
        assert_eq!((c.bar.top_one, c.bar.top_fit, c.bar.top_length, c.bar.top_height), (true, Fit::Edge, 1.0, 42.0));
    }
    #[test]
    fn an_island_has_a_size_of_its_own() {
        let mut c = Config::parse("[bar]\ntop_size = 0.8\n[bar.sizes]\nclock = 1.5\nquick = 9.0\nai = 1.0\ntray = nan\n");
        assert_eq!((c.bar.sizes.len(), c.bar.own(Island::Quick), c.bar.own(Island::Ai)), (2, 1.6, 1.0));
        assert!((c.bar.zoom(Island::Clock) - 1.2).abs() < 1e-6 && c.bar.zoom(Island::Ai) == 0.8 && c.bar.zoom(Island::Apps) == 1.0);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        // On a bar in one piece only as far as that is high.
        c.bar.top_one = true;
        c.bar.set_height(26.0);
        assert_eq!((c.bar.zoom(Island::Clock), c.bar.zoom(Island::Ai)), (1.0, 0.8));
        c.bar.set_own(Island::Clock, 1.0);
        assert_eq!((c.bar.zoom(Island::Clock), c.bar.sizes.len()), (0.8, 1));
    }
    #[test]
    fn every_colour_can_be_read_on() {
        use crate::color::{rgb, Palette};
        for s in Skin::ALL {
            let Some([a, b, accent]) = s.colours().map(|c| c.map(rgb)) else { continue };
            let p = Palette::painted(a, b, accent);
            for ground in [a, b] {
                assert!(p.text.contrast(ground) > 7.0, "{s:?}: text {}", p.text.contrast(ground));
                assert!(p.accent.contrast(ground) > 3.5, "{s:?}: accent {}", p.accent.contrast(ground));
            }
        }
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
}
