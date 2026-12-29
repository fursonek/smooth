//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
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
    /// Where on the bar an island is: in the row in the middle of the screen, or in one of those at its ends.
    Zone { Middle, Left, Right }
);
choice!(
    /// Ready-made places for the islands: all in the middle, or Start and the apps on the left and the clock on the right.
    Layout { Middle, Windows }
);
choice!(
    /// Whether the bar lies on one strip of glass from side to side: never, while a window fills the screen, or always.
    Backing { Off, Filled, Always }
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
choice!(
    /// When the status island names the language of the keyboard. `Auto`: when there is something to choose from.
    Shows { Auto, Always, Never }
);
choice!(
    /// What the status island shows, unless it is hidden. The microphone and the camera only while they are in use.
    Symbol { Clock, Weather, Network, Sound, Battery, Microphone, Camera }
);
choice!(
    /// When the battery has its percentage next to it.
    Percentage { Always, Low, Never }
);
choice!(
    /// The date on the bar: `Thu 14`, the short one of Windows, or that one with the day of the week in front.
    DateShows { Day, Windows, Full, Off }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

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
    /// Start and the name of the app in front. Only on the menu bar, and in no list of islands.
    Menu,
}

/// What a bar on a screen is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BarKind {
    /// The one bar with everything on it.
    #[default]
    Bar,
    /// Across the top, as on a Mac.
    Menubar,
    /// The apps at the bottom, as on a Mac.
    Dock,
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
    /// The pill, the apps and the clock are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status | Island::Menu)
    }
}

/// A tile of quick settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tile {
    Network,
    Bluetooth,
    Sound,
    Power,
    Vpn,
    Quiet,
    Focus,
    Theme,
    Screenshot,
    ColourPicker,
    NightLight,
    DarkMode,
    Airplane,
    Hotspot,
    BatterySaver,
    Microphones,
    Cast,
    Accessibility,
}

impl Tile {
    pub const ALL: &'static [Tile] = &[
        Tile::Network,
        Tile::Bluetooth,
        Tile::Sound,
        Tile::Power,
        Tile::Vpn,
        Tile::Quiet,
        Tile::Focus,
        Tile::Theme,
        Tile::Screenshot,
        Tile::ColourPicker,
        Tile::NightLight,
        Tile::DarkMode,
        Tile::Airplane,
        Tile::Hotspot,
        Tile::BatterySaver,
        Tile::Microphones,
        Tile::Cast,
        Tile::Accessibility,
    ];
    /// The wide ones come first, and also say how things stand.
    pub fn wide(self) -> bool {
        matches!(self, Tile::Network | Tile::Bluetooth | Tile::Sound | Tile::Power | Tile::Vpn)
    }
}

/// A list without the names that this version does not know. They come from a newer one, or are typos.
fn known<'a, D: Deserializer<'a>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(Vec::<toml::Value>::deserialize(d)?.into_iter().filter_map(|v| v.try_into().ok()).collect())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub quick: QuickCfg,
    pub status: Status,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
}

/// Up to 0.6 there were four sizes, and they had names.
fn percent<'a, D: serde::Deserializer<'a>>(d: D) -> Result<f32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Size {
        Number(f32),
        Name(String),
    }
    Ok(match Size::deserialize(d)? {
        Size::Number(n) => n,
        Size::Name(n) if n == "small" => 88.0,
        Size::Name(n) if n == "large" => 114.0,
        Size::Name(n) if n == "larger" => 130.0,
        Size::Name(_) => 100.0,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// `auto`, or the code of one of the languages in `i18n`.
    pub language: String,
    pub name: String,
    /// Of everything Smooth shows, in per cent.
    #[serde(deserialize_with = "percent")]
    pub size: f32,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    /// Alt+Tab shows an icon for each app, not a picture of each window.
    pub switcher_icons: bool,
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
    /// The islands in the middle, and those at the two ends of the screen, each from left to right. None is there twice.
    pub order: Vec<Island>,
    pub left: Vec<Island>,
    pub right: Vec<Island>,
    /// Neither islands nor apps can be dragged to another place.
    pub locked: bool,
    pub all_screens: bool,
    /// What is different on single screens, by a name that stays the same when the computer starts again.
    pub screens: BTreeMap<String, OnScreen>,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    pub hide: Hide,
    /// A thin line stays at the edge while the bar is hidden.
    pub line: bool,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// How far the bar is from the edge of the screen, in units of the interface.
    pub distance: f32,
    pub backing: Backing,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    /// How big the icons on a dock are, which makes the dock as high.
    pub dock_size: f32,
    /// The space between the apps on a dock.
    pub dock_gap: f32,
    pub magnify: bool,
    pub middle_click_closes: bool,
    pub labels: bool,
    /// The pill in the middle. Without it the clock is where the home panel opens.
    pub pill: bool,
    /// A menu bar at the top and a dock at the bottom instead of the one bar.
    pub menubar: bool,
    /// An app says on its icon how many of its notifications nobody has seen.
    pub badges: bool,
    /// One click on a tray icon opens its app, as from Start.
    pub tray_opens: bool,
    /// Show a window whole while pointing at its preview.
    pub peek: bool,
    pub disk: DiskShows,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    /// Apps whose windows are shown even if they ask to be left out.
    pub always_show: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
}

/// Where a screen differs from the others. What is not said here follows the settings for all of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnScreen {
    /// There is no bar on it.
    pub off: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide: Option<Hide>,
    /// Islands that are left out there.
    pub without: Vec<Island>,
}

impl Bar {
    /// Which of the screens have a bar, by their place in the list; the main one comes first in it. There is always a
    /// bar, for without any nobody could get to the settings, and which screens are connected changes.
    pub fn bars(&self, all: &[&str]) -> Vec<usize> {
        let on = |k: &str| self.all_screens && self.screens.get(k).is_none_or(|s| !s.off);
        let v: Vec<usize> = (0..all.len()).filter(|n| on(all[*n])).collect();
        if v.is_empty() {
            (0..all.len().min(1)).collect()
        } else {
            v
        }
    }
    /// Give a screen a bar or take it away. The last one stays.
    pub fn toggle_screen(&mut self, screen: &str, all: &[&str]) {
        let on = self.bars(all);
        // One that only stood in for the others has a bar of its own from here on.
        for n in &on {
            self.on_screen(all[*n], |s| s.off = false);
        }
        let has = on.iter().any(|n| all[*n] == screen);
        self.on_screen(screen, |s| s.off = has && on.len() > 1);
    }
    /// Change what is different on one screen. Nothing is kept of a screen that is like all the others.
    pub fn on_screen(&mut self, screen: &str, f: impl FnOnce(&mut OnScreen)) {
        let mut s = self.screens.remove(screen).unwrap_or_default();
        f(&mut s);
        if s != OnScreen::default() {
            self.screens.insert(screen.to_owned(), s);
        }
    }
    pub fn hide_on(&self, screen: &str) -> Hide {
        self.screens.get(screen).and_then(|s| s.hide).unwrap_or(self.hide)
    }
    /// Whether an island that is on the bar is on that of this screen too.
    pub fn is_on(&self, i: Island, screen: &str) -> bool {
        self.screens.get(screen).is_none_or(|s| !s.without.contains(&i))
    }
    /// The rows of the bar, in the order in which they are on the screen.
    pub const ZONES: [Zone; 3] = [Zone::Left, Zone::Middle, Zone::Right];
    pub fn row(&self, z: Zone) -> &Vec<Island> {
        match z {
            Zone::Left => &self.left,
            Zone::Middle => &self.order,
            Zone::Right => &self.right,
        }
    }
    fn row_mut(&mut self, z: Zone) -> &mut Vec<Island> {
        match z {
            Zone::Left => &mut self.left,
            Zone::Middle => &mut self.order,
            Zone::Right => &mut self.right,
        }
    }
    /// Every island that is switched on, from left to right.
    pub fn islands(&self) -> impl Iterator<Item = Island> + '_ {
        Self::ZONES.into_iter().flat_map(|z| self.row(z).iter().copied())
    }
    /// The islands of one of the bars of a screen, from left to right.
    pub fn islands_for(&self, role: BarKind, screen: &str) -> Vec<Island> {
        let on = |i: &Island| self.is_on(*i, screen) && (*i != Island::Pill || self.pill);
        let there = |i: Island| self.zone(i).is_some() && on(&i);
        match role {
            BarKind::Bar => self.islands().filter(|i| on(i)).collect(),
            // One piece, which has the button for the desktop in it as well.
            BarKind::Dock => Some(Island::Apps).filter(|i| there(*i)).into_iter().collect(),
            // The places are fixed: Start, the pill, the icons of programs, the figures and the clock at the end.
            BarKind::Menubar => {
                let mine = [Island::Status, Island::Apps, Island::Pill, Island::Tray, Island::ShowDesktop];
                let figures = self.islands().filter(|i| !mine.contains(i) && on(i));
                let pill = Some(Island::Pill).filter(|i| there(*i));
                [Island::Menu].into_iter().chain(pill).chain([Island::Tray]).chain(figures).chain([Island::Status]).collect()
            }
        }
    }
    /// The row an island is in on one of the bars.
    pub fn zone_on(&self, role: BarKind, i: Island) -> Option<Zone> {
        match role {
            BarKind::Bar => self.zone(i),
            BarKind::Dock => Some(Zone::Middle),
            BarKind::Menubar => Some(match i {
                Island::Menu => Zone::Left,
                Island::Pill => Zone::Middle,
                _ => Zone::Right,
            }),
        }
    }
    pub fn edge_of(&self, role: BarKind) -> Edge {
        match role {
            BarKind::Bar => self.edge,
            BarKind::Menubar => Edge::Top,
            BarKind::Dock => Edge::Bottom,
        }
    }
    /// The menu bar lies right against the edge.
    pub fn distance_of(&self, role: BarKind) -> f32 {
        if role == BarKind::Menubar {
            0.0
        } else {
            self.distance
        }
    }
    /// Whether panels open beside their bar instead of growing out of an island.
    pub fn floats(&self, role: BarKind) -> bool {
        self.floating_panels || role != BarKind::Bar
    }
    pub fn backing_of(&self, role: BarKind) -> Backing {
        match role {
            BarKind::Bar => self.backing,
            BarKind::Menubar => Backing::Always,
            BarKind::Dock => Backing::Off,
        }
    }
    /// Which row an island is in, if it is on the bar at all.
    pub fn zone(&self, i: Island) -> Option<Zone> {
        Self::ZONES.into_iter().find(|z| self.row(*z).contains(&i))
    }
    /// Show an island in that row, or take it off the bar. A new one joins on the side of the middle, so that
    /// whatever is in the corner stays there. Only the button for the desktop belongs into the corner itself.
    pub fn put(&mut self, i: Island, to: Option<Zone>) {
        if self.zone(i) == to {
            return;
        }
        for z in Self::ZONES {
            self.row_mut(z).retain(|x| *x != i);
        }
        let Some(z) = to else { return };
        let row = self.row_mut(z);
        row.insert(if z == Zone::Right && i != Island::ShowDesktop { 0 } else { row.len() }, i);
    }
    /// Move an island into a row, behind another one there, or to its beginning.
    pub fn move_to(&mut self, i: Island, to: Zone, after: Option<Island>) {
        for z in Self::ZONES {
            self.row_mut(z).retain(|x| *x != i);
        }
        let row = self.row_mut(to);
        let at = after.and_then(|a| row.iter().position(|x| *x == a)).map_or(0, |n| n + 1);
        row.insert(at, i);
    }
    /// Which of the ready-made layouts this is, in whatever order the islands are.
    pub fn layout(&self) -> Option<Layout> {
        if self.left.is_empty() && self.right.iter().all(|i| *i == Island::ShowDesktop) {
            return Some(Layout::Middle);
        }
        let at = [Island::Apps, Island::Pill, Island::Status].map(|i| self.zone(i));
        (at == [Some(Zone::Left), Some(Zone::Middle), Some(Zone::Right)]).then_some(Layout::Windows)
    }
    /// Put the islands that are there into the places of a ready-made layout. Nothing changes if it is this one already.
    pub fn arrange(&mut self, to: Layout) {
        if self.layout() == Some(to) {
            return;
        }
        use Island::*;
        let is = |i: &Island| self.zone(*i).is_some();
        let widgets = || self.islands().filter(|i| !i.fixed() && !matches!(i, Tray | ShowDesktop));
        let status = [Tray, Status].into_iter().filter(is);
        (self.left, self.order, self.right) = match to {
            Layout::Middle => {
                // As at the beginning: the limits come after the apps, all the others before the clock.
                let row = widgets().filter(|i| *i != Ai).chain(status).chain([Pill, Apps]).chain(widgets().filter(|i| *i == Ai));
                (vec![], row.collect(), [ShowDesktop].into_iter().filter(is).collect())
            }
            Layout::Windows => (vec![Apps], vec![Pill], widgets().chain(status).chain([ShowDesktop]).collect()),
        };
    }
    /// The islands of the beginning in their places. What was pinned to the bar stays pinned.
    pub fn reset_layout(&mut self) {
        let new = Bar::default();
        (self.left, self.order, self.right) = (new.left, new.order, new.right);
        self.place_tray();
        for s in self.screens.values_mut() {
            s.without.clear();
        }
    }
    /// What is pinned needs an island. It starts next to the clock, wherever that is.
    fn place_tray(&mut self) {
        if self.zone(Island::Tray).is_none() && !self.tray_pins.is_empty() {
            let row = self.row_mut(self.zone(Island::Status).unwrap_or_default());
            let at = row.iter().position(|i| *i == Island::Status).unwrap_or(0);
            row.insert(at, Island::Tray);
        }
    }
    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.tray_pins.push(key.to_owned());
            self.place_tray();
        }
    }
    fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        // Who puts an island at one end by hand need not take it out of the middle.
        for z in [Zone::Left, Zone::Right, Zone::Middle] {
            self.row_mut(z).retain(|i| seen.insert(*i));
        }
        for (must, at) in [(Island::Pill, self.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !seen.contains(&must) {
                self.order.insert(at.min(self.order.len()), must);
            }
        }
        for s in self.screens.values_mut() {
            // The pill is what comes out when the rest of the bar is hidden.
            s.without.retain(|i| *i != Island::Pill);
        }
        self.screens.retain(|_, s| *s != OnScreen::default());
        self.distance = if self.distance.is_finite() { self.distance.clamp(0.0, Bar::DISTANCE_MAX).round() } else { 8.0 };
        self.dock_size = if self.dock_size.is_finite() { self.dock_size.clamp(Bar::DOCK_SIZE_MIN, Bar::DOCK_SIZE_MAX).round() } else { 44.0 };
        self.dock_gap = if self.dock_gap.is_finite() { self.dock_gap.clamp(Bar::DOCK_GAP_MIN, Bar::DOCK_GAP_MAX).round() } else { 14.0 };
        self.icon_size = if self.icon_size.is_finite() { self.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
    }
}

impl Bar {
    pub const DISTANCE_MAX: f32 = 24.0;
    pub const DOCK_SIZE_MIN: f32 = 20.0;
    pub const DOCK_SIZE_MAX: f32 = 80.0;
    pub const DOCK_GAP_MIN: f32 = 4.0;
    pub const DOCK_GAP_MAX: f32 = 32.0;
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
}

/// What the island with the clock shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub seconds: bool,
    pub date: DateShows,
    /// The date goes below the time.
    pub two_lines: bool,
    pub hidden: Vec<Symbol>,
    pub battery_percent: Percentage,
    /// A ring for the battery of each Bluetooth device that is connected.
    pub devices: bool,
    pub keyboard: Shows,
    /// The pill names the new language when it changes.
    pub keyboard_pill: bool,
}
impl Status {
    /// With so much left a battery is low.
    pub const LOW: u8 = 20;
    pub fn shows(&self, s: Symbol) -> bool {
        !self.hidden.contains(&s)
    }
    pub fn show(&mut self, s: Symbol, on: bool) {
        self.hidden.retain(|x| *x != s);
        if !on {
            self.hidden.push(s);
        }
    }
    /// Is the language of the keyboard worth a place, with these layouts to choose from? One that writes in two ways is
    /// enough.
    pub fn names_keyboard(&self, layouts: &[isize]) -> bool {
        match self.keyboard {
            Shows::Auto => layouts.len() > 1 || layouts.iter().any(|l| crate::keyboard::writes_two_ways(*l)),
            Shows::Always => true,
            Shows::Never => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickCfg {
    /// Those that are shown, in their order.
    #[serde(deserialize_with = "known")]
    pub tiles: Vec<Tile>,
    /// Write on the sliders how far they are.
    pub percent: bool,
    /// The brightness slider sets every screen, and not only the one it is on.
    pub all_screens: bool,
    /// Play the sound of Windows when the volume slider is let go.
    pub chime: bool,
}

impl QuickCfg {
    pub fn toggle(&mut self, t: Tile) {
        if self.tiles.contains(&t) {
            self.tiles.retain(|x| *x != t);
        } else {
            self.tiles.push(t);
        }
    }
    /// Change places with the one before or after it. Wide ones and small ones stand apart.
    pub fn step(&mut self, t: Tile, back: bool) {
        let alike: Vec<usize> = (0..self.tiles.len()).filter(|i| self.tiles[*i].wide() == t.wide()).collect();
        let Some(n) = alike.iter().position(|i| self.tiles[*i] == t) else { return };
        if let Some(to) = if back { n.checked_sub(1) } else { Some(n + 1) }.and_then(|m| alike.get(m)) {
            self.tiles.swap(alike[n], *to);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    /// The pill shows a new song for a moment, whatever else it has to say.
    pub new_songs: bool,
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

impl General {
    pub const SIZE_MIN: f32 = 70.0;
    pub const SIZE_MAX: f32 = 150.0;
    /// The size for a place on the slider. It moves in steps, so that a whole number is easy to hit.
    pub fn size_at(v: f32) -> f32 {
        ((Self::SIZE_MIN + (Self::SIZE_MAX - Self::SIZE_MIN) * v) / 5.0).round() * 5.0
    }
}
impl Default for General {
    fn default() -> Self {
        Self {
            language: crate::i18n::AUTO.into(),
            name: String::new(),
            size: 100.0,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            switcher_icons: false,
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
            left: vec![],
            right: vec![],
            locked: false,
            all_screens: true,
            screens: BTreeMap::new(),
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Never,
            line: false,
            reserve_space: true,
            distance: 8.0,
            backing: Backing::Off,
            icon_size: 26.0,
            dock_size: 44.0,
            dock_gap: 14.0,
            magnify: true,
            middle_click_closes: false,
            labels: true,
            pill: true,
            menubar: false,
            badges: false,
            tray_opens: false,
            peek: false,
            disk: DiskShows::Free,
            pins: None,
            hidden_apps: vec![],
            always_show: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
            tray_pins: vec![],
        }
    }
}
impl Default for QuickCfg {
    fn default() -> Self {
        use Tile::*;
        Self { tiles: vec![Network, Bluetooth, Sound, Power, Quiet, Focus, Theme, Screenshot, ColourPicker, NightLight, Cast, Accessibility], percent: false, all_screens: false, chime: false }
    }
}
impl Default for Status {
    fn default() -> Self {
        Self { seconds: false, date: DateShows::Day, two_lines: false, hidden: vec![], battery_percent: Percentage::Always, devices: false, keyboard: Shows::Auto, keyboard_pill: true }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, new_songs: false, timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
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
            // Drop the keys that do not parse, keep the rest. A list only loses the entries that do not.
            let one = |k: &str, v: &toml::Value| toml::Value::Table(toml::Table::from_iter([(k.to_string(), v.clone())]));
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let fits = |v: &toml::Value| one(key, v).try_into::<T>().is_ok();
                let mut val = val.clone();
                if !fits(&val) {
                    match &mut val {
                        toml::Value::Array(a) => a.retain(|x| fits(&toml::Value::Array(vec![x.clone()]))),
                        toml::Value::Table(t) => t.retain(|k, x| fits(&one(k, x))),
                        _ => continue,
                    }
                    // With nothing left it says nothing.
                    if val.as_array().is_some_and(|a| a.is_empty()) || !fits(&val) {
                        continue;
                    }
                }
                good.insert(key.clone(), val);
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            quick: section(&t, "quick"),
            status: section(&t, "status"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
        };
        // Up to 0.6 there was one row, and at its end the button for the desktop went to the corner by itself.
        if t.get("bar").is_some_and(|b| b.get("right").is_none()) && c.bar.order.last() == Some(&Island::ShowDesktop) {
            c.bar.put(Island::ShowDesktop, Some(Zone::Right));
        }
        c.repair();
        c
    }
    /// Does anything need the notifications of other programs? If not, nobody reads them.
    pub fn reads_notifications(&self) -> bool {
        self.home.notifications || self.alerts.in_pill || self.alerts.codes || self.bar.badges
    }
    pub fn repair(&mut self) {
        // A language this version does not have, from a newer one or a typo, follows the system.
        if crate::i18n::find(&self.general.language).is_none() {
            self.general.language = crate::i18n::AUTO.into();
        }
        let size = &mut self.general.size;
        *size = if size.is_finite() { size.clamp(General::SIZE_MIN, General::SIZE_MAX).round() } else { 100.0 };
        self.bar.repair();
        let mut seen = std::collections::HashSet::new();
        self.quick.tiles.retain(|t| seen.insert(*t));
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
    }
    /// The settings after somebody else changed the file. `None` while it is not whole: an editor may be halfway through, and a slip
    /// must not throw away what is in use.
    pub fn changed(text: &str) -> Option<Config> {
        let t = text.trim_start_matches('\u{feff}');
        (!t.trim().is_empty() && t.parse::<toml::Table>().is_ok()).then(|| Config::parse(t))
    }
    /// Settings from a file that the user picked. `None` if there are none in it, so that a wrong file does not reset everything.
    pub fn given(text: &str) -> Option<Config> {
        let t: toml::Table = text.trim_start_matches('\u{feff}').parse().ok()?;
        let ours = toml::Table::try_from(Config::default()).ok()?;
        t.iter().any(|(k, v)| v.is_table() && ours.contains_key(k)).then(|| Config::parse(text.trim_start_matches('\u{feff}')))
    }
    /// The same with one thing changed, written like `status.date="full"`.
    pub fn with(&self, change: &str) -> Option<Config> {
        let mut t = toml::Table::try_from(self).ok()?;
        let new = change.parse::<toml::Table>().ok()?;
        for (section, keys) in new {
            t.get_mut(&section)?.as_table_mut()?.extend(keys.try_into::<toml::Table>().ok()?);
        }
        Some(Config::parse(&t.to_string()))
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    /// What the settings file says.
    pub fn text(&self) -> std::io::Result<String> {
        toml::to_string_pretty(self).map_err(std::io::Error::other)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        crate::store::write_atomic(path, self.text()?.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tiles_from_another_version_do_not_take_the_others_along() {
        use Tile::*;
        let c = Config::parse("[quick]\ntiles = [\"sound\", \"teleport\", \"night-light\", 7, \"sound\"]");
        assert_eq!(c.quick.tiles, [Sound, NightLight]);
        assert_eq!(Config::parse("[quick]\ntiles = []").quick.tiles, []);
        assert_eq!(Config::parse("[quick]\ntiles = 3").quick, QuickCfg::default());
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn a_tile_changes_places_only_with_its_like() {
        use Tile::*;
        let mut q = QuickCfg { tiles: vec![Network, Quiet, Sound, Focus], ..Default::default() };
        q.step(Sound, true);
        assert_eq!(q.tiles, [Sound, Quiet, Network, Focus]);
        q.step(Quiet, false);
        assert_eq!(q.tiles, [Sound, Focus, Network, Quiet]);
        // The first and the last have nobody there, and one that is not shown has no place.
        for (t, back) in [(Sound, true), (Network, false), (Quiet, false), (Cast, true)] {
            q.step(t, back);
            assert_eq!(q.tiles, [Sound, Focus, Network, Quiet]);
        }
        q.toggle(Focus);
        q.toggle(Cast);
        assert_eq!(q.tiles, [Sound, Network, Quiet, Cast]);
    }
    #[test]
    fn one_thing_is_changed_and_the_rest_stays() {
        let c = Config::default().with("status.date = \"full\"").unwrap();
        assert_eq!(c.status, Status { date: DateShows::Full, ..Default::default() });
        assert_eq!((c.bar, c.general), Default::default());
        assert!(Config::default().with("nothing.date = 1").is_none() && Config::default().with("full").is_none());
    }
    #[test]
    fn symbols_stay_until_they_are_hidden() {
        let mut c = Config::parse("[status]\nseconds = true");
        assert!(Symbol::ALL.iter().all(|s| c.status.shows(*s)));
        c.status.show(Symbol::Sound, false);
        c.status.show(Symbol::Clock, false);
        c.status.show(Symbol::Clock, true);
        let c = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!((c.status.hidden, c.status.seconds), (vec![Symbol::Sound], true));
        assert_eq!(Config::parse("[status]\nhidden = [\"toaster\"]\nseconds = true").status, Status { seconds: true, ..Default::default() });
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
    fn a_file_that_is_not_whole_changes_nothing() {
        for t in ["", " \n", "[bar", "[bar]\nhide = "] {
            assert_eq!(Config::changed(t), None, "{t:?}");
        }
        assert_eq!(Config::changed("\u{feff}[bar]\nhide = \"always\"").unwrap().bar.hide, Hide::Always);
        let c = Config::default();
        assert_eq!(Config::changed(&toml::to_string_pretty(&c).unwrap()), Some(c));
    }

    #[test]
    fn a_file_of_another_program_holds_no_settings() {
        for t in ["", "[package]\nname = \"smooth\"", "bar = 3", "[bar"] {
            assert_eq!(Config::given(t), None, "{t:?}");
        }
        assert_eq!(Config::given("[bar]\nhide = \"always\"").unwrap().bar.hide, Hide::Always);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        c.bar.always_show.push("chat".into());
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert!(!c.bar.order.contains(&Island::ShowDesktop));
        c.bar.order.push(Island::ShowDesktop);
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
    fn an_island_is_in_one_row_only() {
        use Island::*;
        let mut c = Config::parse("[bar]\nleft = ['disk', 'disk', 'tray']\nright = ['tray', 'status']\norder = ['disk', 'pill', 'status', 'apps', 'cpu']").bar;
        assert_eq!((&c.left[..], &c.order[..], &c.right[..]), (&[Disk, Tray][..], &[Pill, Apps, Cpu][..], &[Status][..]));
        assert_eq!(c.islands().collect::<Vec<_>>(), [Disk, Tray, Pill, Apps, Cpu, Status]);
        c.put(Github, Some(Zone::Right));
        c.put(ShowDesktop, Some(Zone::Right));
        c.put(Memory, Some(Zone::Right));
        assert_eq!(c.right, [Memory, Github, Status, ShowDesktop], "the corner keeps what is in it");
        c.put(Disk, Some(Zone::Middle));
        c.put(Disk, Some(Zone::Middle));
        c.put(Cpu, None);
        assert_eq!((&c.left[..], &c.order[..], c.zone(Cpu)), (&[Tray][..], &[Pill, Apps, Disk][..], None));
        c.move_to(Pill, Zone::Left, None);
        c.move_to(Apps, Zone::Left, Some(Tray));
        assert_eq!((&c.left[..], &c.order[..]), (&[Pill, Tray, Apps][..], &[Disk][..]));
        // What the bar cannot do without comes back into the middle.
        c.left.clear();
        c.repair();
        assert_eq!(c.order, [Pill, Disk, Apps]);
        let all = Config { bar: c, ..Default::default() };
        assert_eq!(Config::parse(&toml::to_string_pretty(&all).unwrap()), all);
    }
    #[test]
    fn the_button_for_the_desktop_keeps_its_corner() {
        use Island::*;
        let old = Config::parse("[bar]\norder = ['status', 'pill', 'apps', 'show-desktop']").bar;
        assert_eq!((&old.order[..], &old.right[..]), (&[Status, Pill, Apps][..], &[ShowDesktop][..]));
        // Elsewhere it was one of the row, and so it is wherever somebody has put it since.
        let old = Config::parse("[bar]\norder = ['show-desktop', 'status', 'pill', 'apps']").bar;
        assert_eq!((old.order[0], old.right.len()), (ShowDesktop, 0));
        assert_eq!(Config::parse("[bar]\nright = []\norder = ['status', 'pill', 'apps', 'show-desktop']").bar.order[3], ShowDesktop);
    }
    #[test]
    fn a_ready_made_layout_moves_what_is_there() {
        use Island::*;
        let mut b = Bar::default();
        assert_eq!(b.layout(), Some(Layout::Middle));
        b.put(Github, Some(Zone::Middle));
        b.toggle_tray_pin("app:chat:1");
        b.arrange(Layout::Windows);
        assert_eq!((&b.left[..], &b.order[..], &b.right[..]), (&[Apps][..], &[Pill][..], &[Disk, Memory, Cpu, Ai, Github, Tray, Status, ShowDesktop][..]));
        // Choosing it again leaves alone what was moved since.
        b.right.swap(0, 1);
        b.arrange(Layout::Windows);
        assert_eq!((b.layout(), b.right[0]), (Some(Layout::Windows), Memory));
        b.arrange(Layout::Middle);
        assert_eq!((&b.left[..], &b.order[..], &b.right[..]), (&[][..], &[Memory, Disk, Cpu, Github, Tray, Status, Pill, Apps, Ai][..], &[ShowDesktop][..]));
        b.put(Status, Some(Zone::Right));
        assert_eq!(b.layout(), None);
        b.reset_layout();
        assert_eq!((&b.left[..], &b.order[..], &b.right[..]), (&[][..], &[Disk, Memory, Cpu, Tray, Status, Pill, Apps, Ai][..], &[][..]));
    }
    #[test]
    fn a_bar_on_some_screens() {
        let all = ["main", "left", "strip"];
        let mut b = Config::parse("[bar]\nmagnify = false").bar;
        assert_eq!(b.bars(&all), [0, 1, 2], "as before there was a choice");
        b.toggle_screen("strip", &all);
        assert_eq!((b.bars(&all), b.bars(&["main", "strip", "new"])), (vec![0, 1], vec![0, 2]));
        b.toggle_screen("main", &all);
        b.toggle_screen("left", &all);
        assert_eq!(b.bars(&all), [1], "the last one stays");
        // The only one with a bar is unplugged, so the main one stands in, until another is chosen beside it.
        assert_eq!(b.bars(&["main", "strip"]), [0]);
        b.toggle_screen("strip", &["main", "strip"]);
        assert_eq!((b.bars(&["main", "strip"]), b.screens.len()), (vec![0, 1], 0));
        b.all_screens = false;
        assert_eq!(b.bars(&all), [0]);
        assert!(b.bars(&[]).is_empty());
    }
    #[test]
    fn a_screen_differs_only_where_it_was_told_to() {
        let mut c = Config::parse("[bar]\nhide = 'covered'");
        c.bar.on_screen("tv", |s| s.hide = Some(Hide::Always));
        c.bar.on_screen("desk", |s| s.without = vec![Island::Disk, Island::Pill]);
        c.repair();
        let mut c = Config::parse(&toml::to_string_pretty(&c).unwrap());
        c.bar.hide = Hide::Never;
        assert_eq!((c.bar.hide_on("tv"), c.bar.hide_on("desk"), c.bar.hide_on("new")), (Hide::Always, Hide::Never, Hide::Never));
        assert_eq!((c.bar.is_on(Island::Disk, "desk"), c.bar.is_on(Island::Pill, "desk"), c.bar.is_on(Island::Disk, "tv")), (false, true, true));
        c.bar.on_screen("tv", |s| s.hide = None);
        assert!(!c.bar.screens.contains_key("tv"));
        c.bar.reset_layout();
        c.repair();
        assert!(c.bar.screens.is_empty());
        // One value of a newer version does not lose the others.
        assert!(Config::parse("[bar]\nedge = 'top'\n[bar.screens.tv]\nhide = 'later'").bar.edge == Edge::Top);
    }
    #[test]
    fn a_size_with_a_name_is_understood() {
        for (raw, is) in
            [("'small'", 88.0), ("'normal'", 100.0), ("'large'", 114.0), ("'larger'", 130.0), ("'huge'", 100.0), ("85", 85.0), ("92.4", 92.0), ("7", 70.0), ("900", 150.0), ("true", 100.0)]
        {
            assert_eq!(Config::parse(&format!("[general]\nsize = {raw}")).general.size, is, "size = {raw}");
        }
        assert_eq!([0.0, 0.374, 0.38, 1.0].map(General::size_at), [70.0, 100.0, 100.0, 150.0]);
    }
    #[test]
    fn the_distance_stays_sane() {
        for (raw, is) in [("20", 20.0), ("-4.0", 0.0), ("90.0", 24.0), ("7.6", 8.0), ("nan", 8.0), ("'lots'", 8.0)] {
            assert_eq!(Config::parse(&format!("[bar]\ndistance = {raw}")).bar.distance, is, "distance = {raw}");
        }
    }
    #[test]
    fn the_tray_starts_next_to_the_clock() {
        use Island::*;
        let mut b = Config::parse("[bar]\nright = ['cpu', 'status', 'show-desktop']").bar;
        b.toggle_tray_pin("app:chat:1");
        assert_eq!(b.right, [Cpu, Tray, Status, ShowDesktop]);
        b.put(Tray, Some(Zone::Left));
        b.toggle_tray_pin("app:mail:1");
        assert_eq!(b.zone(Tray), Some(Zone::Left), "moved away later, it stays there");
    }
    #[test]
    fn the_language_of_the_keyboard_is_named_when_there_is_a_choice() {
        let status = |s: &str| Config::parse(s).status;
        let (pl, en, zh) = (0x0415_0415, 0x0409_0409, 0x0804_0804);
        let auto = status("");
        assert_eq!([auto.names_keyboard(&[pl]), auto.names_keyboard(&[pl, en]), auto.names_keyboard(&[zh])], [false, true, true]);
        assert!(status("[status]\nkeyboard = \"always\"").names_keyboard(&[pl]));
        let never = status("[status]\nkeyboard = \"never\"\nkeyboard_pill = 7");
        assert!(!never.names_keyboard(&[pl, en]) && never.keyboard_pill);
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
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", 100.0));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn one_unknown_entry_does_not_cost_the_list() {
        // An island of a newer version, after going back to this one.
        let c = Config::parse("[bar]\norder = [\"tray\", \"status\", \"from-tomorrow\", \"apps\", \"pill\"]\npins = [\"a\", 7, \"b\"]\n");
        assert_eq!(c.bar.order, [Island::Tray, Island::Status, Island::Apps, Island::Pill]);
        assert_eq!(c.bar.pins, Some(vec!["a".into(), "b".into()]));
        let c = Config::parse("[ai.accounts]\nclaude = \"hidden\"\ncodex = \"somewhere\"\n");
        assert_eq!(c.ai.accounts, BTreeMap::from([("claude".into(), Seat::Hidden)]));
        // Nothing in it makes sense, or it is only whole with all its parts.
        assert_eq!(Config::parse("[bar]\norder = [\"x\", 1]\n").bar.order, Bar::default().order);
        assert_eq!(Config::parse("[weather.town]\nname = \"Rome\"\nregion = \"\"\nlat = \"x\"\nlon = 1.0\n").weather.town, None);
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
    fn a_menu_bar_and_a_dock_share_the_islands() {
        let mut bar = Bar::default();
        bar.tray_pins.clear();
        let menu = bar.islands_for(BarKind::Menubar, "");
        assert_eq!((menu.first(), menu.last()), (Some(&Island::Menu), Some(&Island::Status)));
        assert!(menu.contains(&Island::Tray) && menu.contains(&Island::Pill) && !menu.contains(&Island::Apps));
        assert_eq!(bar.islands_for(BarKind::Dock, ""), [Island::Apps]);
        bar.pill = false;
        assert!(!bar.islands_for(BarKind::Menubar, "").contains(&Island::Pill));
        assert!(!bar.islands_for(BarKind::Bar, "").contains(&Island::Menu));
        assert_eq!((bar.edge_of(BarKind::Menubar), bar.edge_of(BarKind::Dock), bar.distance_of(BarKind::Menubar)), (Edge::Top, Edge::Bottom, 0.0));
    }
    #[test]
    fn values_are_clamped() {
        let size = |s: &str| Config::parse(&format!("[bar]\ndock_size = {s}\n")).bar.dock_size;
        assert_eq!((size("1.0"), size("36.0"), size("900.0"), size("nan")), (20.0, 36.0, 80.0, 44.0));
        let gap = |s: &str| Config::parse(&format!("[bar]\ndock_gap = {s}\n")).bar.dock_gap;
        assert_eq!((gap("0.0"), gap("20.0"), gap("900.0"), gap("nan")), (4.0, 20.0, 32.0, 14.0));
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
}
