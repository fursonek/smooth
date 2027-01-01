//! The state machine has one owner. No control in the shell gets a writable
//! reference to settings, or to another application's window or clipboard.
use crate::{scene::Scene, state::*, storage as db, util::*, *};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use smooth_core::{
    color::{self, Color},
    config::{Bar, General, Hide, Island, Shows, Theme},
    edit::TextBox,
    i18n, quickadd,
    start::Tile,
    stash::{Sort, StashKind},
    store::{OwnEvent, Todo},
    tasks,
};
use std::{
    env, io,
    time::{Duration, Instant},
};

pub struct Engine {
    pub st: State,
    pub scene: Scene,
    fonts: Shared,
    stats: metrics::Sampler,
    pub jobs: Vec<(String, String)>,
    offered: smooth_core::stash::ShotOffers,
    effects: Vec<Value>,
    last_focus: Instant,
    awake: bool,
}
fn string<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn num(v: &Value, k: &str) -> i64 {
    v[k].as_i64().unwrap_or(0)
}
fn flag(v: &Value, k: &str) -> bool {
    v[k].as_bool().unwrap_or(false)
}
fn field(name: &str) -> Option<Field> {
    use Field::*;
    [Search, Todo, Agenda, Timer, WifiPassword, Town, Github, Calendar, Limits, Name, Words, FolderName, Engine, Find, Filter, Clips].into_iter().find(|f| format!("{f:?}") == name)
}
fn panel(name: &str) -> Option<What> {
    Some(match name {
        "start" => What::Start,
        "month-panel" | "calendar" => What::Calendar,
        "music" => What::Player,
        "vpn" => What::Quick(Quick::Vpn),
        "tools" => What::Menu(Menu::System),
        "home" | "notes" | "todo" | "month" => What::Home,
        "quick" => What::Quick(Quick::Main),
        "wifi" => What::Quick(Quick::Wifi),
        "sound" => What::Quick(Quick::Sound),
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "power" => What::Quick(Quick::Power),
        "tray" => What::Quick(Quick::Tray),
        "switcher" => What::Switcher,
        "clips" | "clips-pictures" => What::Clips,
        "weather" => What::Weather,
        "shot" => What::Shot,
        "update" => What::Update,
        "code" => What::Code,
        s if s.starts_with("settings") => What::Settings(Page::ALL.into_iter().find(|p| format!("settings-{p:?}").eq_ignore_ascii_case(s)).unwrap_or(Page::General)),
        s if s.starts_with("widget-") => What::Widget(*Island::ALL.iter().find(|p| format!("widget-{p:?}").eq_ignore_ascii_case(s))?),
        _ => return None,
    })
}
impl Engine {
    pub fn new() -> io::Result<Self> {
        let cfg = db::config(&db::config_file())?;
        let lang = env::var("LANG").unwrap_or_default();
        let look = util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: i18n::detect(lang.split('.').next().unwrap_or("")), accent: None };
        let mut st = State::new(cfg, look);
        db::load(&mut st)?;
        st.user = env::var("USER").unwrap_or_default();
        for (f, s) in [(Field::Name, &st.cfg.general.name), (Field::Words, &st.cfg.pill.words), (Field::Engine, &st.cfg.search.own), (Field::Github, &st.cfg.feeds.github)] {
            st.drafts.insert(f, TextBox::new(s));
        }
        let mut engine = Self {
            fonts: Shared::new(&st.cfg.look.font),
            scene: Scene::default(),
            st,
            jobs: vec![],
            stats: Default::default(),
            offered: Default::default(),
            effects: vec![],
            last_focus: Instant::now(),
            awake: true,
        };
        engine.style();
        Ok(engine)
    }
    fn style(&mut self) {
        let st = &mut self.st;
        let look = &st.cfg.look;
        let dark = match look.theme {
            Theme::Auto => st.look.dark,
            Theme::Light => false,
            Theme::Dark => true,
        };
        let accent = if look.accent == "windows" { st.look.accent.map(color::rgb) } else { Color::parse(&look.accent) };
        st.colour(dark, accent.unwrap_or(st.accent));
        // Small secondary labels must remain legible on a live, moving backdrop.
        st.pal.faint.a = if dark { 0.56 } else { 0.55 };
        st.pal.dim.a = if dark { 0.72 } else { 0.68 };
        i18n::set_language(i18n::resolve(&st.cfg.general.language, st.look.language));
        st.rtl = i18n::rtl();
        // GNOME source indices aren't Windows language IDs. Keep all sources
        // available so a settings change can restore the indicator immediately.
        st.keyboard.visible = match st.cfg.status.keyboard {
            Shows::Never => false,
            Shows::Auto => st.keyboard.layouts.len() > 1,
            Shows::Always => true,
        };
        if !st.keyboard.visible || !st.cfg.status.keyboard_pill {
            st.keyboard_until = None;
        }
        let family = family_name(&st.cfg.look.font);
        if family != self.fonts.family {
            self.fonts = Shared::new(family)
        }
        self.fonts.scale = density(st.cfg.general.size);
    }
    fn arrange(&mut self) {
        let st = &mut self.st;
        let wins: Vec<_> = st.wins.iter().map(|w| (w.hwnd, w.aumid.clone())).collect();
        st.owner = wins.iter().cloned().collect();
        let pins = st.pins().to_vec();
        let mut arranged = tasks::arrange(&mut st.order, &pins, &wins, &st.cfg.bar.hidden_apps);
        for old in st.tasks.iter().filter(|t| !t.windows.is_empty() && !arranged.iter().any(|a| a.id == t.id && !a.windows.is_empty())) {
            st.closed.retain(|id| id != &old.id);
            st.closed.insert(0, old.id.clone());
        }
        st.closed.truncate(40);
        let lately = st.closed.iter().map(String::as_str).chain(st.screen.lately()).filter(|id| st.app(id).is_some() && !st.cfg.bar.hidden_apps.iter().any(|app| app == *id));
        arranged.extend(tasks::recent(&arranged, lately, st.cfg.bar.recent.into()));
        st.tasks = arranged;
        let keys = st.displays.iter().map(|d| d.key.as_str()).collect::<Vec<_>>();
        st.bars = st.cfg.bar.bars(&keys).into_iter().map(|i| st.displays[i].monitor).collect();
        if !st.bars.contains(&st.monitor) {
            st.monitor = st.bars.first().copied().unwrap_or(st.main)
        }
        st.opened = st.wins.iter().map(|w| w.hwnd).collect();
        st.opened.sort_unstable();
        if self.scene.panel == Some(What::Switcher) {
            st.switch.retain(|h| st.owner.contains_key(h));
            st.selected = st.selected.min(st.switch.len().saturating_sub(1));
        }
        if self.scene.panel == Some(What::Start) {
            st.results = search::refresh(st, st.draft(Field::Search), &st.results);
        }
    }
    fn account(&mut self) -> io::Result<()> {
        let elapsed = self.last_focus.elapsed().as_secs();
        if elapsed == 0 {
            return Ok(());
        }
        let st = &mut self.st;
        self.last_focus += Duration::from_secs(elapsed);
        if self.awake {
            if let Some(id) = st.owner.get(&st.active) {
                st.screen.add(st.today(), id, elapsed as i64);
                db::save("screen.json", &st.screen)?;
            }
        }
        Ok(())
    }
    fn update(&mut self, v: &Value) -> io::Result<()> {
        if v.get("active").is_some() || v.get("awake").is_some() {
            self.account()?;
        }
        if let Some(a) = v["awake"].as_bool() {
            self.awake = a;
        }
        let st = &mut self.st;
        macro_rules! read {
            ($name:literal,$target:expr) => {
                if let Some(x) = v.get($name) {
                    $target = serde_json::from_value(x.clone())?;
                }
            };
        }
        read!("screens", self.scene.screens);
        read!("panelFocusTransfer", self.scene.panel_focus_transfer);
        read!("dragFocusTransfer", self.scene.drag_focus_transfer);
        if v.get("main").is_some() {
            st.main = num(v, "main") as isize;
            st.monitor = st.main;
        }
        if v.get("screens").is_some() {
            st.displays = self
                .scene
                .screens
                .iter()
                .map(|&(monitor, _, _)| {
                    let key = v["connectors"][monitor as usize].as_str().map(String::from).unwrap_or_else(|| format!("Display {}", monitor + 1));
                    Display { monitor, name: key.clone(), key }
                })
                .collect();
            st.displays.sort_by_key(|d| d.monitor != st.main);
        }
        read!("fonts", st.fonts);
        if v.get("gpus").is_some() {
            read!("gpus", st.stats.gpus);
            st.gpu.next(st.stats.gpus.iter().map(|g| (g.id, g.load)), 90);
        }
        read!("desks", st.desks);
        read!("name", st.user);
        read!("dark", st.look.dark);
        read!("transparency", st.look.transparency);
        read!("animations", st.look.animations);
        read!("h24", st.look.h24);
        read!("accent", st.look.accent);
        if let Some(lang) = v["language"].as_str() {
            st.look.language = i18n::detect(lang);
        }
        if let Some(names) = v.get("typed") {
            i18n::set_typed(&serde_json::from_value::<Vec<String>>(names.clone())?);
        }
        if let Some(s) = v["wallpaper"].as_str() {
            let rgba = STANDARD.decode(s).unwrap_or_default();
            if let Some(accent) = color::accent(&rgba) {
                st.accent = accent
            }
        }
        read!("wallpapers", st.wallpapers);
        read!("recent", st.recent);
        if v.get("apps").is_some() {
            read!("apps", st.apps);
            let mut games = std::collections::HashSet::new();
            st.apps.retain_mut(|a| {
                a.remove = if let Some(id) = a.id.strip_prefix("steam://rungameid/") {
                    if !games.insert(id.to_string()) {
                        return false;
                    }
                    smooth_core::removal::Remove::Steam(id.into())
                } else {
                    smooth_core::removal::Remove::Package(a.id.clone())
                };
                true
            });
            st.apps.sort_by_cached_key(|a| a.name.to_lowercase());
        }
        read!("wins", st.wins);
        read!("snapshots", st.snapshots);
        read!("active", st.active);
        read!("attention", st.attention);
        read!("pins", st.taskbar_pins);
        read!("net", st.net);
        read!("sound", st.sound);
        read!("night", st.night);
        read!("layouts", st.keyboard.layouts);
        let prior = st.keyboard.id;
        read!("layout", st.keyboard.id);
        if prior != st.keyboard.id && st.cfg.status.keyboard_pill {
            st.keyboard_until = Some(Instant::now() + Duration::from_millis(1400));
        }
        if let Some(sign) = v["lockKey"].as_str() {
            st.keyboard.sign = match sign {
                "Caps Lock" => Some("Caps Lock"),
                "Num Lock" => Some("Num Lock"),
                _ => None,
            };
            if st.cfg.pill.keys && st.keyboard.sign.is_some() {
                st.hint =
                    Some(Hint { glyph: ui::g::KEYBOARD, what: sign.into(), how: if flag(v, "on") { i18n::tr("On") } else { i18n::tr("Off") }, until: Instant::now() + Duration::from_millis(1400) });
            }
        }
        read!("battery", st.battery);
        read!("saver", st.saver);
        read!("mode", st.mode);
        read!("plans", st.plans);
        read!("brightness", st.screens);
        read!("privacy", st.in_use);
        if v.get("tray").is_some() {
            self.scene.reset();
        }
        read!("tray", st.tray);
        read!("autostart", st.autostart);
        if st.cfg.home.media {
            let old = st.track.as_ref().map(|t| t.title.clone());
            read!("track", st.track);
            if st.cfg.home.new_songs && st.track.as_ref().is_some_and(|t| t.playing && old.as_ref() != Some(&t.title)) {
                st.song_until = Some(Instant::now() + Duration::from_secs(4));
            }
            read!("players", st.players);
            if let Some(c) = v.get("cover") {
                st.cover = c.as_str().filter(|u| !u.is_empty()).map(|u| (Default::default(), Bitmap::named(u, 256, 256), None));
            }
            if let (Some(cover), Some(s)) = (st.cover.as_mut(), v["album"].as_str()) {
                cover.2 = color::accent(&STANDARD.decode(s).unwrap_or_default())
            }
        }
        if v.get("notes").is_some() && st.cfg.reads_notifications() {
            read!("notes", st.notes);
            let id = num(v, "new") as u32;
            if st.toast.as_ref().is_some_and(|t| matches!(t.to, To::Sender) && !st.notes.iter().any(|n| n.id == t.note.id)) {
                st.toast = None;
            }
            if let Some(n) = st.notes.iter().find(|n| n.id == id && id != 0 && !st.cfg.alerts.muted.contains(&st.sender(n))).cloned() {
                use smooth_core::config::TellOn;
                st.told_on = match st.cfg.alerts.screen {
                    TellOn::All => None,
                    TellOn::Main => st.bars.first().copied(),
                    TellOn::Used => v["used"].as_i64().map(|x| x as isize).filter(|x| st.bars.contains(x)).or(Some(st.monitor)),
                };
                let code = smooth_core::codes::find(&format!("{} {}", n.title, n.body)).filter(|_| st.cfg.alerts.codes);
                if let Some(digits) = code {
                    st.code = Some(Code { digits: digits.clone(), from: n.app.clone(), copied: false, until: Instant::now() + Duration::from_secs(45) });
                    if st.cfg.feeds.clipboard {
                        st.stash.push(StashKind::Code { code: digits, from: n.app }, now(), None);
                    }
                } else if st.cfg.alerts.in_pill && !st.cfg.alerts.do_not_disturb && !st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none()) {
                    st.toast = Some(Toast { note: n, until: Instant::now() + Duration::from_secs(st.cfg.alerts.seconds as u64), to: To::Sender });
                }
            }
        }
        if flag(v, "osd") && st.cfg.general.media_keys {
            st.volume_until = Some(Instant::now() + Duration::from_millis(1750));
            if let Some(n) = v["level"].as_f64() {
                st.light = Some((n as f32, Instant::now() + Duration::from_millis(1500)));
                st.volume_until = None;
            }
        }
        if ["apps", "wins", "pins", "screens"].iter().any(|k| v.get(k).is_some()) {
            self.arrange()
        }
        self.style();
        Ok(())
    }
    fn clip(&mut self, v: &Value) -> io::Result<()> {
        let st = &mut self.st;
        let types = serde_json::from_value::<Vec<String>>(v["types"].clone()).unwrap_or_default();
        if !st.cfg.feeds.clipboard || db::private(&types) {
            return Ok(());
        }
        if let Some(b) = v["png"].as_str() {
            let bytes = STANDARD.decode(b).map_err(io::Error::other)?;
            let shot = flag(v, "shot");
            let (id, path) = db::picture(st, bytes, shot, v["replace"].as_u64())?;
            if shot && st.cfg.alerts.shots && v["replace"].is_null() && self.offered.accept(id, Instant::now()) {
                st.shot = Some(Shot { id, until: Instant::now() + Duration::from_secs(8), away: false });
                if st.cfg.bar.hide != Hide::Always {
                    self.effects.push(json!(["flight", id, path]))
                }
            }
        } else {
            let kind = if let Some(files) = v.get("files") {
                StashKind::Files(serde_json::from_value(files.clone())?)
            } else {
                let t = string(v, "text");
                if t.is_empty() || (st.cfg.feeds.skip_secrets && smooth_core::secrets::looks_secret(t)) || st.code.as_ref().is_some_and(|c| c.digits == t) {
                    return Ok(());
                }
                if let Some(code) = smooth_core::codes::find(t) {
                    StashKind::Code { code, from: String::new() }
                } else {
                    StashKind::Text(t.into())
                }
            };
            let gone = st.stash.push(kind, now(), None);
            db::stash(st, gone)?;
        }
        Ok(())
    }
    fn edited(&mut self, f: Field, text: &str) {
        let st = &mut self.st;
        st.drafts.insert(f, TextBox::new(text));
        st.field = Some(f);
        match f {
            Field::Search => {
                st.results = search::results(st, text);
                st.selected = 0;
                if st.cfg.search.files && text.chars().count() > 1 {
                    self.effects.push(json!(["files", text]))
                }
            }
            Field::Clips => {
                st.clips = st.stash.find(text, st.sort);
                st.selected = st.newest();
                self.scene.scroll.clear()
            }
            Field::Filter => {
                st.switch = st
                    .wins
                    .iter()
                    .filter(|w| !st.cfg.switcher.this_screen || w.monitor == st.monitor)
                    .filter(|w| text.is_empty() || smooth_core::search::score(text, &format!("{} {}", w.title, st.app_name(&w.aumid))).is_some())
                    .map(|w| w.hwnd)
                    .collect();
                st.selected = 0
            }
            Field::Find => self.scene.scroll.clear(),
            Field::Town => self.effects.push(json!(["towns", text])),
            _ => {}
        }
    }
    fn submit(&mut self, f: Field) -> io::Result<()> {
        let st = &mut self.st;
        let text = st.draft(f).trim().to_owned();
        match f {
            Field::Search => {
                let index = st.selected;
                return self.act(Act::Result(index), 0.);
            }
            Field::Filter | Field::Clips => return self.key("enter", false),
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    st.drafts.remove(&f);
                    return self.act(Act::Timer(s), 0.);
                }
            }
            Field::Todo | Field::Agenda => {
                if let Some(s) = quickadd::timer(&text) {
                    st.drafts.remove(&f);
                    return self.act(Act::Timer(s), 0.);
                }
                let Some(e) = quickadd::parse(&text, st.today(), if f == Field::Agenda { st.day } else { st.today() }) else { return Ok(()) };
                if f == Field::Todo && e.minutes.is_none() {
                    st.todos.push(Todo { text: e.title, done: false, day: e.day });
                    db::save("todos.json", &st.todos)?;
                } else {
                    st.day = e.day;
                    st.own.push(OwnEvent { title: e.title, start: e.day.at(e.minutes.unwrap_or(0)) });
                    db::save("events.json", &st.own)?;
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = st.wifi_ask.take() {
                    self.effects.push(json!(["connect", ssid, st.draft(f)]))
                }
            }
            Field::Town => {
                if let Some(t) = st.towns.first() {
                    st.cfg.weather.town = Some(t.clone())
                }
            }
            Field::Find => return Ok(()),
            Field::FolderName => {
                if let Some(id) = st.start_folder {
                    let mut pins = st.start_pins();
                    pins.rename(id, &text);
                    st.cfg.bar.start_pins = Some(pins)
                }
            }
            Field::Engine => st.cfg.search.own = if text.is_empty() || text.contains("://") { text } else { format!("https://{text}") },
            Field::Name => st.cfg.general.name = text,
            Field::Words => st.cfg.pill.words = text,
            Field::Github => st.cfg.feeds.github = text.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or_default().into(),
            Field::Calendar | Field::Limits => {
                let text = if let Some(s) = text.strip_prefix("~/") { home().join(s).to_string_lossy().into_owned() } else { text };
                let url = text.replacen("webcal://", "https://", 1);
                let list = if f == Field::Calendar { &mut st.cfg.feeds.calendars } else { &mut st.cfg.ai.sources };
                if !url.starts_with("https://") && !std::path::Path::new(&url).is_file() {
                    return Ok(());
                }
                if !list.contains(&url) {
                    list.push(url)
                }
            }
        }
        if !matches!(f, Field::Name | Field::Words | Field::Engine | Field::Github) {
            st.drafts.remove(&f);
        }
        st.field = None;
        Ok(())
    }
    fn key(&mut self, key: &str, ctrl: bool) -> io::Result<()> {
        let st = &mut self.st;
        let panel = self.scene.panel.as_ref();
        let count = match panel {
            Some(What::Clips) => st.clips.len(),
            Some(What::Start) => st.results.len().min(views::start::ROWS),
            Some(What::Switcher) => st.switch.len(),
            _ => 0,
        };
        let mut delta = match key {
            "up" | "left" | "previous" => -1,
            "down" | "right" | "next" => 1,
            "pageup" => -6,
            "pagedown" => 6,
            _ => 0,
        };
        if panel == Some(&What::Clips) && st.sort == Sort::Pictures && matches!(key, "up" | "down") {
            delta *= 4
        }
        if delta != 0 && count != 0 {
            st.selected = (st.selected as i64 + delta).rem_euclid(count as i64) as usize;
            if panel == Some(&What::Clips) {
                let y = if st.sort == Sort::Pictures { (st.selected / 4) as f32 * 138. } else { st.selected as f32 * 56. };
                let slot = if st.cfg.bar.floats() { "Panel" } else { "Pill" };
                let offset = self.scene.scroll.entry(format!("{}/{slot}", st.monitor)).or_default();
                *offset = offset.clamp((y - 280.).max(0.), y);
            }
        }
        let a = match panel {
            Some(What::Clips) if key == "sort" => Act::Sort(Sort::ALL[(st.sort as usize + 1) % 4]),
            Some(What::Clips) => match (key, st.clips.get(st.selected)) {
                ("enter", Some(&id)) if ctrl => Act::StashCopy(id),
                ("enter", Some(&id)) => Act::Paste(id),
                ("pin", Some(&id)) => Act::StashPin(id),
                ("delete", Some(&id)) => Act::StashDelete(id),
                _ => Act::None,
            },
            Some(What::Start) if ctrl && key == "enter" => match st.results.get(st.selected).map(|h| &h.act) {
                Some(Act::Launch(id) | Act::App(id)) => Act::Admin(id.clone()),
                _ => Act::Result(st.selected),
            },
            Some(What::Start) if key == "enter" => Act::Result(st.selected),
            Some(What::Switcher) => match (key, st.switch.get(st.selected)) {
                ("enter", Some(&id)) => Act::Window(id),
                ("delete", Some(&id)) => Act::CloseWindow(id),
                _ => key.parse::<usize>().ok().and_then(|n| st.switch.get(n.checked_sub(1)?)).map_or(Act::None, |&id| Act::Window(id)),
            },
            _ => Act::None,
        };
        self.act(a, 0.)
    }
    fn act(&mut self, a: Act, value: f32) -> io::Result<()> {
        let st = &mut self.st;
        let scene = &mut self.scene;
        macro_rules! send {($($part:expr),*)=>{self.effects.push(json!([$($part),*]))}}
        macro_rules! leave {($($part:expr),*)=>{{scene.close(st);send!($($part),*)}}}
        match a {
            Act::None => {}
            Act::Open(w) => scene.open(st, w),
            Act::Toggle(w) => {
                if scene.panel.as_ref() == Some(&w) {
                    scene.close(st)
                } else {
                    scene.open(st, w)
                }
            }
            Act::Close => scene.close(st),
            Act::Set(f) => f(&mut st.cfg),
            Act::App(id) => {
                let wins = st.windows_on(&id, st.monitor);
                if wins.len() > 1 && st.cfg.bar.several == smooth_core::config::Several::Show && scene.panel != Some(What::Home) {
                    scene.open(st, What::Windows(id));
                    return Ok(());
                }
                let front = wins.iter().any(|w| w.hwnd == st.active && !w.minimized);
                if wins.is_empty() {
                    leave!("launch", id)
                } else {
                    let h = if front && scene.panel != Some(What::Home) { wins.last().unwrap().hwnd } else { wins[0].hwnd };
                    let minimize = front && wins.len() == 1 && scene.panel != Some(What::Home);
                    leave!(if minimize { "minimize" } else { "activate" }, h)
                }
            }
            Act::Windows(id) => scene.open(st, What::Windows(id)),
            Act::Launch(id) => leave!("launch", id),
            Act::NewWindow(id) => leave!("new", id),
            Act::Admin(id) => leave!("admin", id),
            Act::Pin(id) => {
                let mut pins = st.pins().to_vec();
                if !pins.contains(&id) {
                    pins.push(id)
                }
                st.cfg.bar.pins = Some(pins)
            }
            Act::Unpin(id) => st.cfg.bar.pins = Some(st.pins().iter().filter(|i| **i != id).cloned().collect()),
            Act::Seek(to) => {
                if let Some(t) = st.track.as_mut().filter(|t| t.can_seek) {
                    t.position = to;
                    t.at = Instant::now();
                    send!("media", media::Cmd::Seek(to))
                }
            }
            Act::Playing(id) => {
                let own = st.wins.iter().filter(|w| st.owner.get(&w.hwnd) == Some(&id)).map(|w| (w.hwnd, w.title.as_str())).collect::<Vec<_>>();
                if let Some(h) = smooth_core::tasks::playing(st.track.as_ref().map_or("", |t| &t.title), &own, st.active) {
                    leave!("activate", h)
                } else {
                    leave!("launch", id)
                }
            }
            Act::One(_, w) => leave!(if w == st.active { "minimize" } else { "activate" }, w),
            Act::Jump(id, action) => leave!("jump", id, action),
            Act::Document(id, path) => leave!("document", id, path),
            Act::StartTile(Tile::App(id)) => leave!("launch", id),
            Act::StartTile(Tile::Folder(id)) | Act::EditFolder(id) => {
                st.start_folder = Some(id);
                let name = st.start_folder().map(|f| f.name.clone()).unwrap_or_default();
                scene.open(st, What::StartFolder(id));
                st.drafts.insert(Field::FolderName, TextBox::new(&name));
                st.field = Some(Field::FolderName);
            }
            Act::Ungroup(id) => {
                let mut p = st.start_pins();
                p.ungroup(id);
                st.cfg.bar.start_pins = Some(p);
                st.start_folder = None;
                scene.open(st, What::Start)
            }
            Act::Group(id, with) => {
                let mut p = st.start_pins();
                p.group(&Tile::App(id), &with, i18n::tr("New folder"));
                st.cfg.bar.start_pins = Some(p)
            }
            Act::MoveOut(id, app) => {
                let mut p = st.start_pins();
                p.move_out(id, &app);
                st.cfg.bar.start_pins = Some(p);
                scene.open(st, What::Start)
            }
            Act::TakePins => st.cfg.bar.start_pins = Some(smooth_core::start::StartPins::from_bar(&st.taskbar_pins)),
            Act::AppFolder(n) => {
                if !st.open_folders.remove(&n) {
                    st.open_folders.insert(n);
                }
            }
            Act::Letter(l) => {
                scene.menu = None;
                if let Some((_, y)) = views::start::letters(st).into_iter().find(|(c, _)| *c == l) {
                    for k in ["Pill", "Panel"] {
                        scene.scroll.insert(format!("{}/{k}", st.monitor), y);
                    }
                }
            }
            Act::EndProgram(p) => {
                for instance in p.all {
                    metrics::terminate(instance)
                }
            }
            Act::Desktop(n) => leave!("desktopAt", n),
            Act::NewDesktop => leave!("newDesktop"),
            Act::CloseDesktop => leave!("closeDesktop"),
            Act::TaskView => leave!("overview"),
            Act::EmptyRecycleBin => leave!("emptyBin"),
            Act::Hush(id, flash) => {
                if st.toast.as_ref().is_some_and(|t| st.sender(&t.note) == id) {
                    st.toast = None
                }
                let list = if flash { &mut st.cfg.alerts.no_flash } else { &mut st.cfg.alerts.muted };
                if list.contains(&id) {
                    list.retain(|i| *i != id)
                } else {
                    list.push(id)
                }
            }
            Act::Eject(n) => send!("eject", n),
            Act::Stopwatch => {
                st.timer = Some(Timer::up(Duration::ZERO));
                db::timer(st)?
            }
            Act::Snooze => {
                if let Some(Toast { to: To::Timer(focus), .. }) = st.toast {
                    st.toast = None;
                    st.timer = Some(Timer::new(300, focus));
                    db::timer(st)?
                }
            }
            Act::Join(link) => {
                st.toast = None;
                leave!("open", link)
            }
            Act::Only(key) => st.only = key,
            Act::Words(path) => leave!("ocr", path),
            Act::Peek => st.peek = !st.peek && !st.clips.is_empty(),
            Act::NotesDismiss(ids) => {
                for id in ids {
                    st.notes.retain(|n| n.id != id);
                    send!("dismiss", id)
                }
            }
            Act::Unfold(from) => st.unfolded = Some(from).filter(|f| st.unfolded.as_ref() != Some(f)),
            Act::Forecast(i) => st.forecast = i,
            Act::Airplane(on) => send!("airplane", on),
            Act::Hotspot(on) => send!("hotspot", on),
            Act::Vpn(name, on) => send!("vpn", name, on),
            Act::Night(on) => send!("night", on),
            Act::AllDark(on) => send!("dark", on),
            Act::Device(id, on) => send!("device", id, on),
            Act::Network(ssid) => {
                st.wifi_open = (st.wifi_open.as_ref() != Some(&ssid)).then_some(ssid);
                st.wifi_ask = None;
                st.wifi_show = false;
                st.field = None;
                st.drafts.remove(&Field::WifiPassword);
            }
            Act::ShowPassword => st.wifi_show ^= true,
            Act::AskForget(ssid) => st.wifi_forget = ssid,
            Act::Forget(ssid) => {
                st.wifi_forget = None;
                st.wifi_open = None;
                send!("forget", ssid)
            }
            Act::Quiet(on) => send!("quietMic", on),
            Act::Keyboard(id) => send!("keyboard", id),
            Act::RunDialog => leave!("runDialog"),
            Act::Terminal(admin) => leave!("terminal", admin),
            Act::Unlist(path) => {
                st.recent.retain(|r| r.1 != path);
                send!("unlist", path)
            }
            Act::Here => send!("here"),
            Act::Install => send!("install"),
            Act::ChooseTool(tool) => send!("chooseTool", format!("{tool:?}")),
            Act::KeepSettings => leave!("exportSettings"),
            Act::LoadSettings => leave!("importSettings"),
            Act::StartPin(id, on) => {
                let mut pins = st.start_pins();
                pins.set_pin(&id, on);
                st.cfg.bar.start_pins = Some(pins)
            }
            Act::HideApp(id) => st.cfg.bar.hidden_apps.push(id),
            Act::ChooseIcon(id) => send!("chooseIcon", id),
            Act::ResetIcon(id) => {
                st.cfg.bar.icons.remove(&id);
            }
            Act::Uninstall(id) => leave!("remove", id),
            Act::CloseApp(id) => send!("closeApp", id),
            Act::EndTask(id) => send!("killApp", id),
            Act::EndProcess(pid) => send!("killTray", pid),
            Act::Window(h) => leave!("activate", h),
            Act::ShowDesktop => leave!("desktop"),
            Act::CloseWindow(h) => {
                st.switch.retain(|id| *id != h);
                st.selected = st.selected.min(st.switch.len().saturating_sub(1));
                send!("closeWindow", h)
            }
            Act::Media(c) => send!("media", c),
            Act::Timer(_) | Act::Focus | Act::TimerPause | Act::TimerStop => {
                match a {
                    Act::TimerPause => {
                        if let Some(t) = &mut st.timer {
                            if t.paused.is_some() {
                                t.go_on()
                            } else {
                                t.paused = Some(t.left())
                            }
                        }
                    }
                    Act::TimerStop => st.timer = None,
                    _ => {
                        let focus = matches!(a, Act::Focus);
                        let total = if let Act::Timer(s) = a { s } else { st.cfg.home.focus_minutes * 60 };
                        if let Some(ends) = Instant::now().checked_add(Duration::from_secs(total.max(1) as u64)) {
                            st.timer = Some(Timer { total, ends, paused: None, focus })
                        }
                        if scene.panel == Some(What::Start) {
                            scene.close(st)
                        }
                    }
                }
                db::timer(st)?;
            }
            Act::Tab(t) => {
                st.tab = t;
                st.field = None;
                scene.scroll.clear()
            }
            Act::Paste(id) | Act::StashCopy(id) => {
                let paste = matches!(a, Act::Paste(_));
                if let Some(item) = st.stash.get(id).cloned() {
                    if paste || scene.panel == Some(What::Clips) {
                        scene.close(st)
                    }
                    send!("copy", item.kind, paste)
                }
            }
            Act::StashPin(id) => {
                if let Some(i) = st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true
                }
                db::stash(st, vec![])?
            }
            Act::StashDelete(id) => {
                let gone = st.stash.remove(id);
                if st.shot.is_some_and(|s| s.id == id) {
                    st.shot = None;
                    if scene.panel == Some(What::Shot) {
                        scene.close(st)
                    }
                }
                db::stash(st, gone)?;
            }
            Act::StashClear => {
                let gone = st.stash.clear();
                st.shot = None;
                db::stash(st, gone)?;
            }
            Act::Sort(sort) => {
                st.sort = sort;
                st.clips = st.stash.find(st.draft(Field::Clips), sort);
                st.selected = st.newest();
                scene.scroll.clear()
            }
            Act::Edit(p) => {
                let id = st.stash.items.iter().find(|i| i.face() == Some(&p)).map(|i| i.id);
                leave!("edit", p, id)
            }
            Act::TodoDone(i) => {
                if let Some(t) = st.todos.get_mut(i) {
                    t.done ^= true
                }
                db::save("todos.json", &st.todos)?
            }
            Act::TodoDelete(i) => {
                if i < st.todos.len() {
                    st.todos.remove(i);
                }
                db::save("todos.json", &st.todos)?
            }
            Act::NoteOpen(id) => {
                if id == 0 {
                    if let Some(t) = st.toast.take() {
                        match t.to {
                            To::Event(_) => scene.open(st, What::Calendar),
                            To::Timer(_) => scene.open(st, What::Home),
                            _ => scene.close(st),
                        }
                    }
                } else {
                    st.toast = None;
                    leave!("notification", id)
                }
            }
            Act::Agent(id) => {
                st.toast = None;
                if let Some(uri) = background::agent_url(&id) {
                    leave!("open", uri)
                }
            }
            Act::NoteDismiss(id) => {
                st.notes.retain(|n| n.id != id);
                st.toast = None;
                send!("dismiss", id)
            }
            Act::NotesClear => {
                st.notes.clear();
                st.toast = None;
                send!("clearNotes")
            }
            Act::CopyCode => {
                if let Some(c) = &mut st.code {
                    c.copied = true;
                    c.until = Instant::now() + Duration::from_secs(2);
                    send!("copy", json!({"Code":{"code":c.digits}}), false)
                }
            }
            Act::Day(d) => st.day = d,
            Act::Month => st.month ^= true,
            Act::EventDelete(i) => {
                if i < st.own.len() {
                    st.own.remove(i);
                }
                db::save("events.json", &st.own)?
            }
            Act::Field(f) => st.field = Some(f),
            Act::Submit(f) => return self.submit(f),
            Act::Slide(slide) => match slide {
                Slide::Volume => send!("volume", value),
                Slide::App(id) => send!("mixer", id, value),
                Slide::Brightness(m) if !st.cfg.quick.all_screens => send!("brightness", m, value),
                Slide::Brightness(_) => {
                    for screen in &st.screens {
                        send!("brightness", screen.monitor, value)
                    }
                }
                Slide::Seek => {
                    if let Some(t) = &st.track {
                        send!("seek", t.duration * value as f64)
                    }
                }
                Slide::Tint => st.cfg.look.tint = 0.3 + value * 0.65,
                Slide::IconSize => st.cfg.bar.icon_size = (Bar::ICON_SIZE_MIN + (Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN) * value).round(),
                Slide::Growth => st.cfg.bar.growth = ((Bar::GROWTH_MIN + (Bar::GROWTH_MAX - Bar::GROWTH_MIN) * value) * 20.).round() / 20.,
                Slide::Shadows => st.cfg.look.shadows = (value * 20.).round() * 5.,
                Slide::Corners => st.cfg.look.corners = (value * 20.).round() * 5.,
                Slide::Distance => st.cfg.bar.distance = (Bar::DISTANCE_MAX * value).round(),
                Slide::Recent => st.cfg.bar.recent = (Bar::RECENT_MAX as f32 * value).round() as u8,
                Slide::Size => st.cfg.general.size = General::size_at(value),
            },
            Act::Result(i) => {
                if let Some(h) = st.results.get(i).cloned() {
                    if let Some(target) = search::habit(&h) {
                        let q = st.draft(Field::Search).to_owned();
                        st.habits.learn(&q, target, now());
                        db::save("habits.json", &st.habits)?;
                    }
                    return self.act(h.act, value);
                }
            }
            Act::Session(action) => leave!("session", format!("{action:?}")),
            Act::Wifi(on) => send!("wifi", on),
            Act::RefreshWifi => send!("scan"),
            Act::Bluetooth(on) => send!("bluetooth", on),
            Act::Connect(ssid, ask) => {
                if ask {
                    st.wifi_ask = Some(ssid);
                    st.field = Some(Field::WifiPassword)
                } else {
                    send!("connect", ssid)
                }
            }
            Act::Disconnect => send!("disconnect"),
            Act::Output(id) => send!("output", id),
            Act::Mixer => st.mixer ^= true,
            Act::Mute => send!("mute"),
            Act::MuteApp(id, on) => send!("muteApp", id, on),
            Act::Mode(m) => send!("mode", format!("{m:?}")),
            Act::Plan(id) => send!("plan", id),
            Act::Tray(i) => send!("tray", i),
            Act::TrayMenu(i) => send!("trayMenu", i),
            Act::Wallpaper(path) => send!("wallpaper", path),
            Act::ScreenDay(d) => st.screen_day = d,
            Act::Url(url) => {
                use smooth_core::config::Tool;
                let tool = if url.ends_with("/gnome-system-monitor") || url == "taskmgr.exe" {
                    Some(Tool::TaskManager)
                } else if url.ends_with("/nautilus") || std::path::Path::new(&url).is_dir() {
                    Some(Tool::Files)
                } else if url.starts_with("ms-settings:") {
                    Some(Tool::Settings)
                } else {
                    None
                };
                if let Some(path) = tool.and_then(|t| st.cfg.tools.chosen(t)).map(String::from) {
                    let arg = if url.starts_with("ms-settings:") || std::path::Path::new(&url).is_dir() { url } else { String::new() };
                    leave!("customTool", path, arg)
                } else {
                    leave!("open", url)
                }
            }
            Act::Reveal(path) => leave!("reveal", path),
            Act::Copy(text) => leave!("copy", StashKind::Text(text), false),
            Act::Town(t) => {
                st.cfg.weather.town = Some(t);
                st.towns.clear();
                st.drafts.remove(&Field::Town);
            }
            Act::Autostart(on) => send!("autostart", on),
            Act::Claude(c) => {
                st.cfg.ai.claude = c != Claude::Off;
                send!("claude", c == Claude::Code)
            }
            Act::LookForUpdate => {
                st.update.stage = Stage::Looking;
                self.jobs.push(("update".into(), String::new()))
            }
            Act::Update => {
                if let Some(r) = &st.update.release {
                    send!("open", r.page)
                }
            }
            Act::ColorPicker => leave!("pick"),
            Act::Quit => send!("quit"),
            Act::RestartExplorer => send!("restore"),
        }
        Ok(())
    }
    fn input(&mut self, v: &Value) -> io::Result<()> {
        let op = string(v, "op");
        let k = string(v, "key");
        if let Some(m) = v["monitor"].as_i64() {
            self.st.monitor = if self.st.bars.contains(&(m as isize)) { m as isize } else { self.st.bars.first().copied().unwrap_or(self.st.main) };
        }
        if let (Some(x), Some(y)) = (v["x"].as_f64(), v["y"].as_f64()) {
            let k = self.fonts.scale;
            self.scene.point = (x as f32 / k, y as f32 / k);
        }
        match op {
            "state" => self.update(v)?,
            "job" if matches!(k, "towns" | "agents" | "limits" | "github" | "calendar" | "update" | "weather" | "games") => self.jobs.push((k.into(), string(v, "query").into())),
            "clip" => self.clip(v)?,
            "key" => self.key(k, flag(v, "ctrl"))?,
            "close" => self.scene.close(&mut self.st),
            "escape" => {
                if self.scene.menu.take().is_none() && self.scene.preview.take().is_none() {
                    self.scene.close(&mut self.st)
                }
            }
            "open" => {
                if let Some(p) = panel(k) {
                    if flag(v, "toggle") && self.scene.panel.as_ref() == Some(&p) {
                        self.scene.close(&mut self.st)
                    } else {
                        match k {
                            "notes" => self.st.tab = Tab::Notes,
                            "todo" => self.st.tab = Tab::Todo,
                            "month" => self.st.month = true,
                            "clips-pictures" => self.st.sort = Sort::Pictures,
                            _ => {}
                        }
                        self.scene.open(&mut self.st, p);
                        if k == "switcher" && flag(v, "backward") {
                            self.st.selected = self.st.switch.len().saturating_sub(1);
                        }
                    }
                }
            }
            "preview" => {
                self.scene.preview = if k.is_empty() {
                    None
                } else if k == "shot:" {
                    Some(What::Shot)
                } else if !self.st.windows_on(k, self.st.monitor).is_empty() {
                    Some(What::Windows(k.into()))
                } else {
                    None
                };
            }
            "menu" => self.scene.menu = Some(Menu::Bar),
            "focus" => self.st.field = field(k),
            "edit" => {
                if let Some(f) = field(k) {
                    self.edited(f, string(v, "text"))
                }
            }
            "submit" => {
                if let Some(f) = field(k) {
                    self.submit(f)?
                }
            }
            "files" if self.st.draft(Field::Search) == k => {
                let files: Vec<files::Hit> = serde_json::from_value(v["files"].clone())?;
                self.st.results = search::results(&self.st, k);
                self.st.results.extend(files.iter().map(search::file_hit));
                search::sort(&mut self.st.results);
            }
            "scroll" => {
                *self.scene.scroll.entry(k.into()).or_default() += v["delta"].as_f64().unwrap_or(0.) as f32;
            }
            "dragData" => {
                if let Some(item) = self.st.stash.get(num(v, "id") as u64) {
                    self.effects.push(json!(["dragData", num(v, "request"), item.kind]))
                }
            }
            "pinTray" => {
                if let Some(icon) = self.st.tray.get(num(v, "id") as usize) {
                    self.st.cfg.bar.toggle_tray_pin(&icon.pin_key)
                }
            }
            "trayOptions" => {
                if let Some(i) = self.st.tray.get(num(v, "id") as usize) {
                    self.scene.menu = Some(Menu::Tray((i.uid > 0).then_some(i.uid), i.pin_key.clone()))
                }
            }
            "icon" => {
                self.st.cfg.bar.icons.insert(k.into(), string(v, "path").into());
            }
            "app" => self.act(if flag(v, "new") { Act::NewWindow(k.into()) } else { Act::App(k.into()) }, 0.)?,
            "shortcut" => {
                if let Some(t) = self.st.tasks_on(self.st.monitor).get(num(v, "id") as usize) {
                    self.act(if flag(v, "new") { Act::NewWindow(t.id.clone()) } else { Act::App(t.id.clone()) }, 0.)?
                }
            }
            "hit" => {
                if let Some(s) = self.scene.hits.get(k).and_then(|list| list.get(num(v, "id") as usize)).cloned() {
                    let a = match num(v, "button") {
                        3 => {
                            self.st.jumps.clear();
                            if let Act::App(ref id) | Act::One(ref id, _) = s.act {
                                let actions = serde_json::from_value::<Vec<(String, String)>>(v["jumps"].clone()).unwrap_or_default();
                                let jumps = actions.into_iter().map(|(args, label)| smooth_core::jumps::Jump { args, label, exe: id.clone() }).collect();
                                self.st.jumps.push(smooth_core::jumps::Group { title: String::new(), jumps });
                            }
                            s.alt
                        }
                        2 => match s.drag {
                            Some(id) if self.st.cfg.bar.middle_click_closes => Act::CloseApp(id),
                            Some(id) => Act::NewWindow(id),
                            None => s.act,
                        },
                        _ => s.act,
                    };
                    self.scene.menu = None;
                    self.act(a, v["value"].as_f64().unwrap_or(0.).clamp(0., 1.) as f32)?;
                }
            }
            "leaf" => {
                let st = &mut self.st;
                if let Some(delta) = v["delta"].as_f64() {
                    st.day = st.leaf(if delta > 0. { 1 } else { -1 }, st.month || self.scene.panel == Some(What::Calendar));
                }
            }
            "download" if self.st.cfg.alerts.downloads && !self.st.cfg.alerts.do_not_disturb => {
                let path = string(v, "path");
                if smooth_core::downloads::complete(k, path) && std::path::Path::new(path).is_file() {
                    let title = std::path::Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
                    self.st.toast = Some(Toast {
                        note: crate::notify::Note { app: i18n::tr("Downloads").into(), title, at: now(), ..Default::default() },
                        to: To::File(path.into()),
                        until: Instant::now() + Duration::from_secs(self.st.cfg.alerts.seconds as u64),
                    });
                }
            }
            "badge" => {
                let st = &mut self.st;
                if let Some(count) = v["count"].as_i64() {
                    if count <= 0 {
                        st.numbers.remove(&k.to_lowercase());
                    } else {
                        st.numbers.insert(k.to_lowercase(), count.to_string());
                    }
                }
                if let Some(amount) = v["progress"].as_f64() {
                    for w in st.wins.iter().filter(|w| w.aumid == k) {
                        if amount < 0. {
                            st.progress.remove(&w.hwnd);
                        } else {
                            st.progress.insert(w.hwnd, tray::Progress { percent: (amount.min(1.) * 100.).round() as u8, pace: tray::Pace::Going });
                        }
                    }
                }
            }
            "zone" if !self.st.cfg.bar.locked => {
                use smooth_core::config::Zone;
                let zone = match string(v, "to") {
                    "left" => Zone::Left,
                    "right" => Zone::Right,
                    _ => Zone::Middle,
                };
                if let Some(&island) = Island::ALL.iter().find(|i| format!("{i:?}") == k) {
                    self.st.cfg.bar.put(island, Some(zone))
                }
            }
            "startDrop" => {
                let tile = |id: usize| self.scene.hits.get(k)?.get(id).and_then(|s| if let Act::StartTile(t) = &s.act { Some(t.clone()) } else { None });
                let mut pins = self.st.start_pins();
                let folder = if let Some(What::StartFolder(n)) = self.scene.panel { Some(n) } else { None };
                if let Some(from) = tile(num(v, "id") as usize) {
                    let changed = if let Some(step) = v["step"].as_i64() {
                        pins.shift(folder, &from, step as isize)
                    } else if let Some(to) = tile(num(v, "target") as usize) {
                        if from == to {
                            false
                        } else if flag(v, "group") && folder.is_none() {
                            pins.group(&from, &to, i18n::tr("New folder"))
                        } else {
                            let tiles = pins.tiles(folder).unwrap_or_default();
                            let at = |t: &Tile| tiles.iter().position(|x| x == t).map(|n| n as isize);
                            at(&from).zip(at(&to)).is_some_and(|(a, b)| pins.shift(folder, &from, b - a))
                        }
                    } else {
                        false
                    };
                    if changed {
                        self.st.cfg.bar.start_pins = Some(pins);
                    }
                }
            }
            "reorder" if !self.st.cfg.bar.locked => {
                let to = string(v, "to");
                if flag(v, "apps") {
                    let order = &mut self.st.order;
                    if let (Some(a), Some(b)) = (order.iter().position(|id| id == k), order.iter().position(|id| id == to)) {
                        smooth_core::layout::move_item(order, a, b);
                        self.st.cfg.bar.pins = Some(self.st.order.iter().filter(|id| self.st.pins().contains(id)).cloned().collect());
                        self.arrange()
                    }
                } else {
                    let bar = &mut self.st.cfg.bar;
                    let which = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}") == s);
                    if let (Some(a), Some(b)) = (which(k), which(to)) {
                        if a != b {
                            if let Some(z) = bar.zone(b) {
                                let row = bar.row(z);
                                let before = row.iter().take_while(|&&i| i != b);
                                let after = if before.clone().any(|&i| i == a) { Some(b) } else { before.last().copied() };
                                bar.move_to(a, z, after);
                            }
                        }
                    }
                }
            }
            "stats" => {
                let visible: Vec<String> = serde_json::from_value(v["visible"].clone())?;
                let top = matches!(self.scene.panel, Some(What::Widget(Island::Memory | Island::Cpu)));
                self.stats.sample(&mut self.st, &visible, top);
                if self.scene.panel == Some(What::Widget(Island::Memory)) {
                    self.st.top.sort_by_key(|p| std::cmp::Reverse(p.memory))
                } else {
                    self.st.top.sort_by(|a, b| b.cpu.total_cmp(&a.cpu))
                }
            }
            "tick" => {
                if flag(v, "minute") {
                    db::tidy(&mut self.st)?;
                    self.account()?;
                }
            }
            "exportSettings" => {
                let dst = std::path::Path::new(string(v, "path"));
                let msg = if dst.extension().is_some_and(|e| e == "toml") && db::save_config(dst, &self.st.cfg).is_ok() { "Settings saved" } else { "Choose a writable .toml file" };
                self.effects.push(json!(["feedback", msg]));
            }
            "importSettings" => {
                let src = std::path::Path::new(string(v, "path"));
                let cfg = std::fs::metadata(src)
                    .ok()
                    .filter(|m| m.is_file() && m.len() < 4_000_000)
                    .and_then(|_| std::fs::read_to_string(src).ok())
                    .and_then(|s| toml::from_str::<smooth_core::config::Config>(&s).ok());
                if let Some(mut c) = cfg {
                    // Imported profiles cannot choose local executables.
                    c.tools = self.st.cfg.tools.clone();
                    db::save_config(&db::config_file().with_extension("before-import.toml"), &self.st.cfg)?;
                    self.st.cfg = c;
                    self.effects.push(json!(["feedback", "Settings loaded. Local tool paths kept."]));
                } else {
                    self.effects.push(json!(["feedback", "Cannot load these settings"]));
                }
            }
            "chooseTool" => {
                let path = std::path::Path::new(string(v, "path"));
                use std::os::unix::fs::PermissionsExt;
                if path.is_absolute() && path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) {
                    use smooth_core::config::Tool;
                    let t = match k {
                        "TaskManager" => Tool::TaskManager,
                        "Files" => Tool::Files,
                        _ => Tool::Settings,
                    };
                    *self.st.cfg.tools.slot(t) = path.to_string_lossy().into_owned();
                }
            }
            "reload" => {
                self.st.cfg = db::config(&db::config_file())?;
                self.scene.reset()
            }
            "reset" => self.scene.reset(),
            _ => {}
        }
        Ok(())
    }
    pub fn handle(&mut self, msg: &Value) -> io::Result<Value> {
        let cfg = self.st.cfg.clone();
        let last = self.st.now;
        self.st.now = local_now();
        if self.awake && last / 60 != self.st.now / 60 && self.st.cfg.home.remind_minutes > 0 && !self.st.cfg.alerts.do_not_disturb {
            let st = &mut self.st;
            let day = st.today();
            let due =
                st.agenda(day).into_iter().chain(st.agenda(day.add(1))).find(|e| smooth_core::date::minutes(e.0) != 0 && smooth_core::date::soon(e.0, st.cfg.home.remind_minutes * 60, last, st.now));
            if let Some((start, _, title, place, _, link)) = due {
                let body = format!("{}  {}", st.clock(smooth_core::date::minutes(start)), place);
                st.toast = Some(Toast {
                    note: crate::notify::Note { app: i18n::tr("Calendar").into(), title, body, at: now(), ..Default::default() },
                    to: To::Event(link),
                    until: Instant::now() + Duration::from_secs(20),
                });
            }
        }
        if let Some(events) = msg.as_array() {
            for e in events {
                self.input(e)?
            }
        } else {
            self.input(msg)?
        }
        if cfg != self.st.cfg {
            db::repair(&mut self.st.cfg);
            db::tidy(&mut self.st)?;
            let new = &self.st.cfg;
            for (changed, key) in
                [(cfg.feeds.calendars != new.feeds.calendars, "calendar"), (cfg.feeds.github != new.feeds.github, "github"), (cfg.ai != new.ai, "limits"), (cfg.weather != new.weather, "weather")]
            {
                if changed {
                    self.jobs.push((key.into(), String::new()))
                }
            }
            db::save_config(&db::config_file(), &self.st.cfg)?;
            if !self.st.cfg.home.media {
                self.st.track = None;
                self.st.players.clear();
            }
            if cfg.bar.icons != self.st.cfg.bar.icons {
                self.st.icons.borrow_mut().clear();
            }
            self.arrange();
            self.style();
            self.scene.reset()
        }
        let st = &mut self.st;
        let at = Instant::now();
        if st.timer.as_ref().is_some_and(|t| t.over()) {
            let focus = st.timer.take().is_some_and(|t| t.focus);
            if focus && st.cfg.home.break_minutes > 0 {
                st.timer = Some(Timer::new(st.cfg.home.break_minutes * 60, false));
            }
            st.toast = Some(Toast {
                note: crate::notify::Note { app: "Smooth".into(), title: i18n::tr("Timer").into(), at: now(), ..Default::default() },
                to: To::Timer(focus),
                until: at + Duration::from_secs(30),
            });
            db::timer(st)?;
            self.effects.push(json!(["timerDone", i18n::tr("Timer")]));
        }
        if st.shot.is_some_and(|s| s.until <= at) && self.scene.preview != Some(What::Shot) && self.scene.panel != Some(What::Shot) {
            st.shot = None;
        }
        let next = [
            st.code.as_ref().map(|s| s.until),
            st.toast.as_ref().map(|s| s.until),
            st.shot.map(|s| s.until),
            st.volume_until,
            st.light.map(|l| l.1),
            st.hint.as_ref().map(|h| h.until),
            st.keyboard_until,
            st.song_until,
        ]
        .into_iter()
        .flatten()
        .filter(|t| *t > at)
        .min();
        let mut reply = self.scene.draw(st, &self.fonts);
        reply["effects"] = json!(std::mem::take(&mut self.effects));
        reply["expire"] = json!(next.map(|t| (t - at).as_millis() + 1));
        Ok(reply)
    }
}
