//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::agents::Phase;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Ai, Bar, Count, Detail, DiskShows, Edge, Island, Zone};
use smooth_core::date::{countdown, minutes, span, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, tr};
use smooth_core::{rect, Rect};

pub const H: f32 = Bar::ISLAND;
/// How high the highlight of an island is on a bar in one piece.
const CHIP: f32 = 34.0;
pub const PILL_H: f32 = 46.0;
const TOAST_H: f32 = 62.0;
/// Lower than this there is no room for two lines.
const TWO: f32 = 39.0;
/// As wide as a song may be when only its name is wanted.
const SHORT: f32 = 120.0;
pub const SLOT: f32 = 42.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = 10.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
    /// What the gaps are multiplied by.
    k: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w * self.k;
    }
    /// Something behind what comes next, `w` wide.
    fn behind(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        self.add(w, f);
        self.x -= w;
    }
    /// A number: it gets the room of its digits at their widest, and more only when there are more of them.
    fn number(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, &s.replace(|c: char| c.is_ascii_digit(), "8"), size, weight, col);
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0.max(self.sh.measure(like, size, weight, None).0).ceil() + 1.0;
        self.add(w, |ui, r| ui.text(s, r, size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r, size, col));
    }
}

/// As many icons of the notification area as fit without taking over the bar.
const TRAY: usize = 8;
/// One of them, and the arrow they go behind.
const TRAY_ICON: f32 = 17.0;
const ARROW: f32 = 20.0;
/// The corners of what holds several things together on a bar in one piece.
const BOX: f32 = 9.0;

/// Whether an island lies on a bar in one piece, without glass of its own.
fn bare(st: &State, i: Island) -> bool {
    st.cfg.bar.top_one && st.cfg.bar.edge_of(i) == Some(Edge::Top)
}
fn gaps(st: &State, i: Island) -> f32 {
    match i {
        Island::Apps => 1.0,
        // Those are seldom there, and have pictures and places that count on their size.
        Island::Pill if matches!(st.pill(), Pill::Toast | Pill::Shot | Pill::Code) => 1.0,
        _ => st.cfg.bar.gaps(i),
    }
}
/// Between the content of an island and its ends. Glass is round there.
fn side(st: &State, i: Island) -> f32 {
    let k = gaps(st, i);
    if bare(st, i) {
        // There are two of them between things that lie next to each other.
        (7.0 * k).max(3.0)
    } else {
        (11.0 * k).max(9.0)
    }
}

/// How large an island is drawn, by the bar it is on.
pub fn zoom(st: &State, i: Island) -> f32 {
    st.cfg.bar.zoom(i)
}
/// The size it takes on a bar, before that of the whole bar counts.
pub fn fitted(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let (k, s) = (rel(st, i), natural(st, sh, ctx, i));
    (s.0 * k, s.1 * k)
}
/// How much larger than its bar an island is.
pub fn rel(st: &State, i: Island) -> f32 {
    zoom(st, i) / st.cfg.bar.size(st.cfg.bar.edge_of(i).unwrap_or(Edge::Top))
}
/// How high it is while nothing has come out of it. On a bar in one piece never higher than that.
pub fn rest(st: &State, i: Island) -> f32 {
    let (b, h) = (&st.cfg.bar, if i == Island::Pill { PILL_H } else { H });
    if b.top_one && b.edge_of(i) == Some(Edge::Top) {
        h.min(b.top_height / zoom(st, i))
    } else {
        h
    }
}
/// The size at that zoom, in units of the interface.
pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let (z, s) = (zoom(st, i), natural(st, sh, ctx, i));
    ((s.0 * z).ceil(), s.1 * z)
}
/// The size before that.
pub fn natural(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let h = if i == Island::Pill && st.pill() == Pill::Toast { TOAST_H } else { rest(st, i) };
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h, k: gaps(st, i) };
    island(&mut f, st, ctx, i);
    (f.x.ceil(), h)
}
/// How much higher than usual the pill is while it shows a notification, in units of the interface.
pub fn toast_more(st: &State) -> f32 {
    if st.pill() == Pill::Toast {
        (TOAST_H - rest(st, Island::Pill)).max(0.0) * zoom(st, Island::Pill)
    } else {
        0.0
    }
}
/// Whether an island has anything to show. While the bars are being arranged all of them do.
pub fn present(st: &State, i: Island) -> bool {
    st.arranging
        || match i {
            Island::Weather => st.weather.is_some() || st.cfg.weather.town.is_some(),
            Island::Tray => !super::quick::tray(st).is_empty(),
            _ => true,
        }
}

pub fn draw(ui: &mut Ui, i: Island) {
    ui.zoomed(zoom(ui.st, i), |ui| draw_natural(ui, i));
}
fn draw_natural(ui: &mut Ui, i: Island) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let mut a = ui.p.area();
    if bare(st, i) && h <= PILL_H {
        a = a.inset(0.0, ((h - CHIP) / 2.0).max(1.0));
    }
    if st.arranging {
        ui.p.stroke(a, (a.h / 2.0).min(24.0), 1.5, c.accent);
    }
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, i) {
        let boxed = i == Island::Pill && st.pill() == Pill::Media && bare(st, i);
        let s = ui.spot(a, &whole.0, if boxed { BOX } else { a.h / 2.0 }, whole.1);
        s.alt = Act::Open(What::Menu(Menu::Bar));
        s.detail = detail(st, i);
        s.take = st.shot.map(|s| s.id).filter(|_| i == Island::Pill && st.pill() == Pill::Shot);
        // Without words on it, it says them when pointed at.
        s.tip = (i == Island::Ai && st.cfg.ai.detail == Detail::Rings).then(|| s.detail.clone());
    }
    island(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h, k: gaps(st, i) }, st, ctx, i);
}

/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Disk => s.disks.first().map_or(String::new(), |d| match st.cfg.bar.disk {
            DiskShows::Free => format!("{}: {} {}", d.letter, bytes(d.free), tr("free")),
            DiskShows::Activity => format!("{}: {} {}", d.letter, percent(d.busy), tr("active")),
        }),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}", p.name, percent(st.cfg.ai.shown(w.used / 100.0)))).collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { format!("{} ", tr("Left:")) } else { String::new() };
            what + &all.join(", ")
        }
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        Island::Weather => st.weather.as_ref().map_or(String::new(), |w| degrees_in(st, w.temp)),
        Island::Clock => smooth_core::i18n::long_date(Date::of(st.now)) + ", " + &st.clock(minutes(st.now)),
        Island::Quick => {
            let net = if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name };
            let power = st.battery.as_ref().map_or(String::new(), |b| format!(", {} {}%", tr("Battery"), b.percent));
            format!("{net}, {}{power}", percent(st.sound.volume))
        }
        _ => String::new(),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => Some(match st.pill() {
            Pill::Toast => {
                let t = st.toast.as_ref()?;
                (
                    format!("{}: {}. {}", t.note.app, t.note.title, t.note.body),
                    match &t.to {
                        To::Sender => Act::NoteOpen(t.note.id),
                        To::Thread(id) => Act::Agent(id.clone()),
                        To::Update => Act::Open(What::Update),
                    },
                )
            }
            Pill::Agents => match st.busy_agents()[..] {
                [a] => (format!("{}: {}", a.title, doing(a.phase)), Act::Agent(a.id.clone())),
                _ => ("T3 Code".into(), st.t3().map_or(Act::Toggle(What::Home), |a| Act::App(a.id.clone()))),
            },
            Pill::Shot => (tr("Screenshot").into(), Act::Open(What::Shot)),
            Pill::Code => (format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode),
            Pill::Media => (st.track.as_ref().map(|t| format!("{} – {}", t.title, t.artist))?, Act::Toggle(What::Home)),
            Pill::Timer | Pill::Next(_) if st.cfg.bar.edge_of(Island::Clock).is_some() => (tr("Time and calendar").to_string(), Act::Toggle(What::Day)),
            _ => (tr("Home").to_string(), Act::Toggle(What::Home)),
        }),
        Island::Memory => w("Memory"),
        Island::Cpu => w("Processor"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Wallpaper => w("Wallpaper"),
        Island::Weather => Some((tr("Weather").into(), Act::Toggle(What::Weather))),
        Island::Clock => Some((tr("Time and calendar").into(), Act::Toggle(What::Day))),
        Island::Quick => Some((tr("Quick settings").into(), Act::Toggle(What::Quick(Quick::Main)))),
        Island::Tray | Island::Apps => None,
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == smooth_core::config::Seat::Bar).filter_map(|(p, _)| Some((p, p.main(st.cfg.ai.number, utc(st))?)))
}

pub fn percent(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
/// Of something that may be more than all of it.
pub fn percent_of(v: f32) -> String {
    format!("{}%", (v * 100.0).round() as u32)
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.accent
    }
}
/// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
pub fn load_track(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        load_color(c, v).alpha(0.3)
    } else {
        c.track
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let p = percent(ai.shown(used / 100.0));
    match ai.count {
        Count::Left => tr("{} left").replace("{}", &p),
        Count::Used => p,
    }
}
pub fn speed(v: f64) -> String {
    format!("{}/s", bytes(v as u64))
}

fn gauge(f: &mut Flow, v: f32, glyph: char) {
    let c = f.c;
    f.add(24.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, load_color(&c, v), c.track);
        ui.p.icon(glyph, r, 10.0, c.dim);
    });
}

pub fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy => "☁️",
        Sky::Fog => "🌫️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
/// The same with the letter of the scale.
pub fn degrees_in(st: &State, t: f32) -> String {
    degrees(st, t) + if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { "F" } else { "C" }
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    let s = &st.sound;
    match (s.volume * 100.0) as u32 {
        _ if s.muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_glyph(b: &smooth_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.plugged {
        g::CHARGING[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st),
        Island::Apps => return apps(f, st, ctx),
        Island::Tray => return tray(f, st),
        _ => {}
    }
    let side = side(st, i);
    f.x += side;
    match i {
        Island::Weather => match &st.weather {
            Some(w) => {
                f.text(sky_glyph(w.sky, w.day), 14.0, 400, c.text);
                f.gap(6.0);
                f.number(&degrees_in(st, w.temp), 13.0, 600, c.text);
            }
            None => f.text(tr("Weather"), 12.5, 400, c.dim),
        },
        Island::Clock => {
            let (g, time) = (&st.cfg.general, st.clock(minutes(st.now)));
            let date = smooth_core::i18n::date(day, g.date);
            if g.time_first || date.is_empty() {
                f.number(&time, 13.5, 600, c.text);
            }
            if !date.is_empty() {
                f.gap(if g.time_first { 9.0 } else { 0.0 });
                f.text(&date, 13.0, 400, c.dim);
                f.gap(if g.time_first { 0.0 } else { 9.0 });
                if !g.time_first {
                    f.number(&time, 13.5, 600, c.text);
                }
            }
        }
        Island::Quick => {
            if !st.in_use.microphone.is_empty() {
                f.icon(g::MIC, 13.0, c.warn);
                f.gap(7.0);
            }
            if !st.in_use.camera.is_empty() {
                f.icon(g::CAMERA, 13.0, c.good);
                f.gap(7.0);
            }
            // Each opens its own part. Everything else on the island opens all of it.
            let own = |f: &mut Flow, glyph: char, col: Color, name: &str, q: Quick| {
                let more = 4.0 * f.k;
                f.behind(17.0, |ui, r| {
                    let s = ui.spot(rect(r.x - more, r.y, r.w + more * 2.0, r.h), name, 9.0, Act::Toggle(What::Quick(q)));
                    s.alt = Act::Open(What::Menu(Menu::Bar));
                    s.tip = Some(name.into());
                });
                f.icon(glyph, 15.0, col);
                f.gap(8.0);
            };
            // Without Wi-Fi there is nothing to choose from.
            let (name, q) = if st.net.wifi.is_some() { ("Wi-Fi", Quick::Wifi) } else { (tr("Quick settings"), Quick::Main) };
            own(f, net_glyph(st), if st.net.online { c.text } else { c.dim }, name, q);
            if let Some(on) = st.net.bluetooth {
                own(f, g::BLUETOOTH, if on { c.text } else { c.faint }, "Bluetooth", Quick::Bluetooth);
            }
            own(f, volume_glyph(st), if st.sound.muted { c.dim } else { c.text }, tr("Sound"), Quick::Sound);
            if st.battery.is_none() {
                f.icon(g::SETTINGS, 14.0, c.text);
            }
            if let Some(b) = &st.battery {
                f.icon(battery_glyph(b), 17.0, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                f.gap(3.0);
                f.number(&format!("{}%", b.percent), 12.5, 400, c.dim);
            }
        }
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            gauge(f, v, g::MEMORY);
            f.gap(8.0);
            f.number(&percent(v), 13.0, 600, c.text);
            f.gap(6.0);
            f.number(&bytes(s.mem_used), 12.5, 400, c.dim);
        }
        Island::Cpu => {
            let v = st.stats.cpu;
            f.icon(g::CPU, 15.0, c.dim);
            f.gap(7.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(8.0);
            f.add(52.0, |ui, r| {
                let mut h: Vec<f32> = st.cpu.iter().copied().collect();
                while h.len() < 30 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(r.inset(0.0, r.h * 0.275), &h[h.len() - 30..], 1.6, load_color(&c, v), true);
            });
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            match st.cfg.bar.disk {
                DiskShows::Free => {
                    let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
                    gauge(f, v, g::DISK);
                    f.gap(8.0);
                    f.text(&bytes(d.free), 13.0, 600, c.text);
                    f.gap(5.0);
                    f.text(tr("free"), 12.5, 400, c.dim);
                }
                DiskShows::Activity => {
                    gauge(f, d.busy, g::DISK);
                    f.gap(8.0);
                    f.sized(&percent(d.busy), "88%", 13.0, 600, c.text);
                }
            }
        }
        Island::Network => {
            for (glyph, v) in [('↓', st.stats.down), ('↑', st.stats.up)] {
                f.text(&glyph.to_string(), 13.0, 600, c.accent);
                f.gap(3.0);
                f.number(&speed(v), 12.5, 400, c.text);
                f.gap(if glyph == '↓' { 10.0 } else { 0.0 });
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            if cfg.detail == Detail::Rings && on_bar(st).next().is_some() {
                // One small thing, quiet until a limit is nearly used up. The rest is a click away.
                let side = ((f.h - 24.0) / 2.0).max(4.0);
                f.x = side;
                f.add(24.0, |ui, r| {
                    for (i, (_, w)) in on_bar(st).take(3).enumerate() {
                        let v = w.used / 100.0;
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, cfg.shown(v), if v > 0.8 { load_color(&c, v) } else { c.dim }, load_track(&c, v));
                    }
                });
                f.x += side;
                return;
            }
            for (p, w) in on_bar(st) {
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                if cfg.detail == Detail::Names {
                    f.text(&p.name, 12.5, 400, c.dim);
                    f.gap(7.0);
                }
                f.add(26.0, |ui, r| {
                    ui.p.ring(r.cx(), r.cy(), 11.8, 2.2, shown, load_color(&c, v), load_track(&c, v));
                    // The ring says already that it is a part of something.
                    let n = percent(shown).replace('%', "");
                    ui.center(&n, r.center(26.0, 20.0), if n.len() > 2 { 9.0 } else { 11.5 }, 700, c.text);
                });
            }
            if !any {
                f.icon(g::BOLT, 14.0, c.dim);
                f.gap(7.0);
                f.text(tr("AI limits"), 12.5, 400, c.dim);
            }
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 14.0, c.dim);
            f.gap(8.0);
            f.text(&today.to_string(), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("today"), 12.5, 400, c.dim);
            f.gap(9.0);
            for i in (0..7).rev() {
                let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                f.add(10.0, |ui, r| ui.p.fill(r.center(10.0, 10.0), 3.0, level_color(&c, level)));
                f.gap(if i > 0 { 3.0 } else { 0.0 });
            }
        }
        Island::ScreenTime => {
            for (id, _) in st.screen.top(day, 3) {
                f.add(20.0, |ui, r| ui.picture(&IconRef::App(id), r.center(20.0, 20.0)));
                f.gap(3.0);
            }
            f.gap(5.0);
            f.text(&span(st.screen.total(day)), 13.0, 600, c.text);
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, r.h * 0.125);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, r.h / 2.0, 1.0),
                    None => ui.p.fill(r, r.h / 2.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        _ => {}
    }
    f.x += side;
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

/// The icons of programs in the background, as Windows shows them next to its clock.
fn tray(f: &mut Flow, st: &State) {
    let c = f.c;
    // The pinned ones come first, and stay while the others are behind the arrow.
    let (all, pins) = super::quick::tray_in_order(st);
    if all.is_empty() {
        f.x += side(st, Island::Tray);
        f.text(tr("Tray icons"), 12.5, 400, c.dim);
        f.x += side(st, Island::Tray);
        return;
    }
    let open = st.cfg.bar.tray_open;
    let all = &all[..if open { all.len() } else { pins }];
    let shown = if all.len() > TRAY { TRAY - 1 } else { all.len() };
    let more = shown < all.len();
    let slot = TRAY_ICON + (13.0 * f.k).max(5.0);
    // The arrow stands where the island begins or ends on the screen, so that it stays under the pointer.
    let first = st.cfg.bar.zone_of(Island::Tray) == Some(Zone::Left);
    let bare = bare(st, Island::Tray);
    let (out, pad) = (if bare { 3.0 } else { 0.0 }, if bare { 2.0 } else { 6.0 });
    f.x += out;
    if bare {
        let w = pad * 2.0 + ARROW + slot * (shown + more as usize) as f32;
        f.behind(w, |ui, r| boxed(ui, r));
    }
    f.x += pad;
    let arrow = |f: &mut Flow| {
        f.add(ARROW, |ui, r| {
            // It points to where they will go.
            ui.p.icon(if open == first { g::LEFT } else { g::RIGHT }, r, 10.0, c.dim);
            let label = if open { tr("Hide the tray icons") } else { tr("Show the tray icons") };
            let s = ui.spot(r.center(ARROW, 30f32.min(r.h - 5.0)), label, 8.0, Act::Set(std::rc::Rc::new(|c| c.bar.tray_open ^= true)));
            s.alt = Act::Open(What::Menu(Menu::Bar));
            (s.role, s.tip) = (Role::Toggle(open), Some(label.into()));
        });
    };
    if first {
        arrow(f);
    }
    for &i in &all[..shown] {
        f.add(slot, |ui, r| super::quick::tray_icon(ui, i, r.center(slot, 30f32.min(r.h - 5.0)), TRAY_ICON));
    }
    if more {
        f.add(slot, |ui, r| {
            ui.p.icon(g::MORE, r, 14.0, c.dim);
            ui.spot(r.center(slot, 30f32.min(r.h - 5.0)), tr("All tray icons"), 8.0, Act::Toggle(What::Quick(Quick::Main)));
        });
    }
    if !first {
        arrow(f);
    }
    f.x += pad + out;
}
/// What holds several things together where there is no glass of their own.
fn boxed(ui: &mut Ui, r: Rect) {
    ui.p.fill(r.inset(0.0, ((r.h - CHIP) / 2.0).max(1.5)), BOX, ui.c.card);
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let icon = st.cfg.bar.icon_size;
    f.gap(5.0);
    f.add(SLOT, |ui, r| {
        let a = r.center(36.0, 32.0);
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(icon, icon), draw: Drawn::Mark, magnify: true });
        let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Power));
        s.pic = Some(START.into());
    });
    let tasks = st.tasks_on(ctx.monitor);
    let n = tasks.len().min(ctx.apps);
    for t in &tasks[..n] {
        f.add(SLOT, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows", ["okno", "okna", "okien"])) };
            let s = ui.spot(r.center(38.0, 34.0), &format!("{name}{open}"), 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = Some(name.clone());
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let icon = rect(r.cx() - icon / 2.0, r.cy() - icon / 2.0 - 1.0, icon, icon);
            let key = st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id);
            let draw = match ui.st.icon(key) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: true });
            if !t.windows.is_empty() {
                let w = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: rect(r.cx() - w / 2.0, r.bottom() - 6.0, w, 3.4), draw: Drawn::Dot(col), magnify: false });
            }
        });
    }
    if n < tasks.len() {
        f.add(SLOT, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(r.center(36.0, 32.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(5.0);
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => tr("Waiting for your answer"),
        Phase::Approval => tr("Waiting for your permission"),
        Phase::Failed => tr("Stopped by an error"),
        Phase::Done => tr("Finished"),
        Phase::Working | Phase::Idle => tr("At work"),
    }
}
pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        18..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State, c: &Palette) -> Color {
    // On a painted bar it may be the very colour of that.
    let seen = |k: &Color| c.tint.0.a < 1.0 || k.contrast(c.tint.0) > 2.0;
    st.cover.as_ref().and_then(|c| c.tint).filter(|_| st.cfg.look.album_colour).filter(seen).unwrap_or(c.accent)
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let all = rest(st, Island::Pill);
    let h = SHOT_H.min(all - 4.0);
    let w = (h * p.w as f32 / p.h.max(1) as f32).clamp(h, 64.0).round();
    Some(rect(SHOT_GAP, (all - h) / 2.0, w, h))
}

fn pill(f: &mut Flow, st: &State) {
    let c = f.c;
    let (low, side) = (f.h < TWO, (f.h - 4.0).min(30.0));
    match st.pill() {
        Pill::Idle => {
            f.gap(18.0);
            f.add(8.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent));
            f.gap(9.0);
            f.text(&greeting(st), 13.5, 600, c.text);
            f.gap(20.0);
        }
        Pill::Agents => {
            let list = st.busy_agents();
            let Some(a) = list.first() else { return };
            let waits = a.phase.waits();
            f.gap(11.0);
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(side.min(26.0), side.min(26.0))),
                None => ui.p.icon(g::CODE, r, 16.0, c.dim),
            });
            f.gap(10.0);
            let n = list.len() as u64;
            let title = match n {
                1 => a.title.clone(),
                _ if waits => plural(n, "agent waits for you", "agents wait for you", ["agent czeka na Ciebie", "agenci czekają na Ciebie", "agentów czeka na Ciebie"]),
                _ => plural(n, "agent at work", "agents at work", ["agent pracuje", "agenci pracują", "agentów pracuje"]),
            };
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                if n > 1 || low {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                ui.text(&title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(doing(a.phase), rect(r.x, 23.0, r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(18.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            let brief = st.cfg.bar.short_song;
            let name = if brief { smooth_core::song::short(&t.title, &t.artist) } else { &t.title };
            // Only the name, or both of them on two lines.
            let one = brief || low || t.artist.is_empty();
            let w = f.sh.measure(name, 13.0, 600, None).0.max(if one { 0.0 } else { f.sh.measure(&t.artist, 11.5, 400, None).0 }).ceil() + 2.0;
            let shown = w.min(if brief { SHORT } else { 210.0 });
            let (bare, key) = (bare(st, Island::Pill), side.min(26.0));
            let (out, start, near, end) = if bare { (3.0, 2.0, 3.0, 11.0 * f.k) } else { (0.0, (f.h - side) / 2.0, 5.0, (14.0 * f.k).max(12.0)) };
            let side = if bare { side.min(f.h - 6.0) } else { side };
            f.x += out;
            if bare {
                f.behind(start + side + near + key + near + shown + end, |ui, r| boxed(ui, r));
            }
            f.x += start;
            f.add(side, |ui, r| {
                let r = r.center(side, side);
                let round = side * 0.28;
                match &st.cover {
                    Some(k) => ui.p.image(if t.playing { &k.soft } else { &k.image }, r, round, 1.0),
                    None => ui.picture(&IconRef::App(t.app.clone()), r),
                }
                // While it plays, the picture is the stage for the sound.
                if t.playing {
                    ui.p.fill(r, round, Color::BLACK.alpha(0.34));
                    ui.out.wave = Some((r.center(side * 0.62, side * 0.56), Color::WHITE));
                }
            });
            f.x += near;
            f.add(key, |ui, r| {
                let r = r.center(key, key);
                let (gl, l) = if t.playing { (g::PAUSE, tr("Pause")) } else { (g::PLAY, tr("Play")) };
                ui.p.icon(gl, r, 13.0, c.text);
                ui.spot(r, l, key / 2.0, Act::Media(smooth_platform::media::Cmd::Toggle));
            });
            f.x += near;
            f.add(shown, |ui, r| {
                let full = ui.p.measure(name, 13.0, 600);
                let (title, artist) = if one { (r, None) } else { (rect(r.x, 6.0, r.w, 18.0), Some(rect(r.x, 23.0, r.w, 16.0))) };
                let style = Ui::style(13.0, 600, c.text, Align::Left);
                if full > r.w && !brief && st.cfg.look.marquee && st.look.animations {
                    ui.out.marquee = Some((title, name.to_string(), style));
                } else {
                    ui.p.text(name, title, style);
                }
                if let Some(a) = artist {
                    ui.text(&t.artist, a, 11.5, 400, c.dim);
                }
            });
            f.x += end + out;
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), side.min(24.0) / 2.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0, 600, c.text);
            f.gap(8.0);
            f.text(
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else {
                    tr("Timer")
                },
                12.5,
                400,
                c.dim,
            );
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, side);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
        }
        Pill::Toast => {
            let Some(Toast { note: n, .. }) = &st.toast else { return };
            f.gap(16.0);
            f.add(32.0, |ui, r| match smooth_core::color::Color::parse(&n.body) {
                _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
                Some(picked) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
                None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
                None => ui.p.icon(g::BELL, r, 20.0, c.dim),
            });
            f.gap(13.0);
            let body = n.body.replace('\n', " · ");
            let w = f.sh.measure(&n.title, 13.5, 600, None).0.max(f.sh.measure(&body, 12.5, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
                ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
            });
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                ui.icon_button(r.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
            });
            f.gap(12.0);
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                let round = SHOT_ROUND.min(r.h / 3.0);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, round, 1.0);
                        ui.p.stroke(r, round, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, round, c.track),
                }
            });
            f.gap(11.0);
            let (title, sub) = (tr("Screenshot"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0, 600, None).0.max(if low { 0.0 } else { f.sh.measure(sub, 11.5, 400, None).0 }).ceil() + 2.0;
            f.add(w, |ui, r| {
                if low {
                    return ui.text(title, r, 13.0, 600, c.text);
                }
                ui.text(title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, 23.0, r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(20.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Volume => {
            let v = if st.sound.muted { 0.0 } else { st.sound.volume };
            f.gap(16.0);
            f.icon(volume_glyph(st), 16.0, c.text);
            f.gap(12.0);
            f.add(130.0, |ui, r| {
                let b = rect(r.x, r.cy() - 3.0, r.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(if v > 0.0 { 6.0 } else { 0.0 }), b.h), 3.0, c.accent);
            });
            f.gap(12.0);
            f.sized(&percent(v), "100%", 13.0, 600, c.text);
            f.gap(16.0);
        }
        Pill::Next(i) => {
            let e = &st.events[i];
            let min = (e.start - st.now + 59) / 60;
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&e.title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&e.title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { format!("{} {min} min", tr("in")) } else { tr("now").to_string() }, 12.5, 400, c.dim);
            f.gap(18.0);
        }
    }
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&format!("{} {}", tr("Code from"), k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.p.fill(r, 13.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
