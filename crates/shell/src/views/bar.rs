//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::agents::Phase;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Ai, Count, Detail, DiskShows, Edge, Island};
use smooth_core::date::{countdown, minutes, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, span, tr, weekday_short};
use smooth_core::{rect, Rect};

pub const H: f32 = 40.0;
pub const PILL_H: f32 = 46.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = 10.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);

/// A 720p display with large text can have only 240 units left above the Windows taskbar.
fn tight_column(edge: Edge, ctx: Ctx) -> bool {
    edge.vertical() && ctx.work.h < 288.0
}

pub fn app_slot(edge: Edge, ctx: Ctx) -> f32 {
    if tight_column(edge, ctx) {
        32.0
    } else {
        42.0
    }
}

/// Measure and paint with the same cursor along the edge. Hand upright boxes to each control.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    edge: Edge,
    x: f32,
    h: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = self.edge.project(rect(self.x, 0.0, w, self.h));
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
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
    /// One short line in a column. The full value is also on the button and in its tip.
    fn line(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.add(size + 4.0, |ui, r| {
            let r = r.inset(1.0, 0.0);
            let width = ui.p.measure(s, size, weight);
            let size = if width > r.w { (size * r.w / width).max(10.0) } else { size };
            ui.center(s, r, size, weight, col);
        });
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let edge = st.cfg.bar.edge;
    let h = if i == Island::Pill { pill_thickness(st, ctx) } else { H };
    let mut f = Flow { ui: None, sh, c: st.pal, edge, x: 0.0, h };
    island(&mut f, st, ctx, i);
    edge.axes(f.x.ceil(), h)
}
pub fn pill_thickness(st: &State, ctx: Ctx) -> f32 {
    match st.pill() {
        Pill::Toast if ctx.compact_toast => PILL_H,
        Pill::Toast if st.cfg.bar.edge.vertical() => (ctx.w - 24.0).clamp(PILL_H, 336.0),
        Pill::Toast => 62.0,
        _ => PILL_H,
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, a) = (ui.st, ui.ctx, ui.c, ui.p.area());
    let edge = st.cfg.bar.edge;
    let h = edge.project(a).h;
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, i) {
        let s = ui.spot(a, &whole.0, a.w.min(a.h) / 2.0, whole.1);
        s.alt = Act::Open(What::Menu(Menu::Bar));
        s.detail = detail(st, i);
        s.take = st.shot.map(|s| s.id).filter(|_| i == Island::Pill && st.pill() == Pill::Shot);
        // Without words on it, it says them when pointed at.
        s.tip = match i {
            _ if edge.vertical() => Some(if s.detail.is_empty() { s.label.clone() } else { format!("{} · {}", s.label, s.detail) }),
            Island::Ai if st.cfg.ai.detail == Detail::Rings => Some(s.detail.clone()),
            Island::ShowDesktop => Some(s.label.clone()),
            _ => None,
        };
    }
    island(&mut Flow { ui: Some(ui), sh, c, edge, x: 0.0, h }, st, ctx, i);
}

/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Pill if st.cfg.bar.edge.vertical() => match st.pill() {
            Pill::Idle => greeting(st),
            Pill::Timer => st.timer.as_ref().map_or_else(String::new, |t| format!("{} {}", timer_label(t), countdown(t.left().as_secs_f32().ceil() as i64))),
            Pill::Next(_, title) => title,
            Pill::Volume => percent(if st.sound.muted { 0.0 } else { st.sound.volume }),
            Pill::Shot => tr("Drag it anywhere").into(),
            _ => String::new(),
        },
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Disk => s.disks.first().map_or(String::new(), |d| match st.cfg.bar.disk {
            DiskShows::Free => format!("{}: {}", d.letter, tr("{} free").replace("{}", &bytes(d.free))),
            DiskShows::Activity => format!("{}: {}", d.letter, tr("{} active").replace("{}", &percent(d.busy))),
        }),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}", p.name, percent(st.cfg.ai.shown(w.used / 100.0)))).collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { format!("{} ", tr("Left:")) } else { String::new() };
            what + &all.join(", ")
        }
        Island::Github => format!("{} {}", st.github.iter().find(|d| d.0 == Date::of(st.now)).map_or(0, |d| d.2), tr("today")),
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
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
            Pill::Agents => {
                let list = st.busy_agents();
                let first = list.first()?;
                if list.len() == 1 {
                    (format!("{}: {}", first.title, doing(first.phase)), Act::Agent(first.id.clone()))
                } else {
                    let label = agent_summary(list.len() as u64, first.phase.waits());
                    (format!("T3 Code · {label}"), st.t3().map_or(Act::Toggle(What::Home), |a| Act::App(a.id.clone())))
                }
            }
            Pill::Shot => (tr("Screenshot").into(), Act::Open(What::Shot)),
            Pill::Code => (format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode),
            Pill::Media => (st.track.as_ref().map(|t| format!("{} – {}", t.title, t.artist))?, Act::Toggle(What::Home)),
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
        Island::ShowDesktop => Some((super::settings::island_name(i).into(), Act::ShowDesktop)),
        Island::Status | Island::Apps | Island::Tray => None,
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == smooth_core::config::Seat::Bar).filter_map(|(p, _)| Some((p, p.main(st.cfg.ai.number, utc(st))?)))
}

pub fn percent(v: f32) -> String {
    smooth_core::i18n::percent((v.clamp(0.0, 1.0) * 100.0).round() as u32)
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
    format!("{}{}", bytes(v as u64), tr("/s"))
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

fn pinned_tray(st: &State) -> impl Iterator<Item = usize> + '_ {
    st.cfg.bar.tray_pins.iter().filter_map(|key| st.tray.iter().position(|t| t.available() && t.pin_key == *key))
}

fn tray(f: &mut Flow, st: &State, ctx: Ctx) {
    let pins: Vec<_> = pinned_tray(st).collect();
    if pins.is_empty() {
        return;
    }
    let slots = ((f.edge.project(ctx.work).w * 0.18 / 32.0) as usize).max(2);
    let visible = if pins.len() > slots { slots - 1 } else { pins.len() };
    f.gap(5.0);
    for &i in &pins[..visible] {
        f.add(32.0, |ui, r| super::quick::tray_icon(ui, i, r.center(32.0, 32.0)));
    }
    if visible < pins.len() {
        f.add(36.0, |ui, r| {
            let q = r.center(36.0, 32.0);
            ui.center(&format!("+{}", pins.len() - visible), q, 12.0, 600, ui.c.dim);
            ui.spot(q, tr("In the background"), 11.0, Act::Open(What::Quick(Quick::Main)));
        });
    }
    f.gap(5.0);
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st, ctx),
        Island::Apps => return apps(f, st, ctx),
        Island::Tray => return tray(f, st, ctx),
        Island::ShowDesktop => return f.add(H, |ui, r| ui.p.icon(g::SCREEN, r, 18.0, c.text)),
        Island::Status => {
            let vertical = f.edge.vertical();
            // Preserve a slot for Start and one for overflow even with weather and a running timer.
            let short = vertical && ctx.work.h < 456.0;
            let tiny = vertical && ctx.work.h < 360.0;
            let (ends, pad) = if tight_column(f.edge, ctx) {
                (2.0, 0.0)
            } else if short {
                (6.0, 3.0)
            } else if vertical {
                (6.0, 5.0)
            } else {
                (6.0, 9.0)
            };
            f.gap(ends);
            let chunk = |f: &mut Flow, label: &str, detail: String, act: Act, draw: &mut dyn FnMut(&mut Flow)| {
                let from = f.x;
                f.gap(pad);
                draw(f);
                f.gap(pad);
                let r = f.edge.project(rect(from, 4.0, f.x - from, f.h - 8.0));
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 16.0, act);
                    s.alt = Act::Open(What::Menu(Menu::Bar));
                    s.tip = vertical.then(|| format!("{label} · {detail}"));
                    s.detail = detail;
                }
            };
            if let Some(w) = &st.weather {
                chunk(f, tr("Weather"), degrees(st, w.temp), Act::Toggle(What::Weather), &mut |f| {
                    if vertical {
                        f.line(sky_glyph(w.sky, w.day), 15.0, 400, c.text);
                        if !short {
                            f.line(&degrees(st, w.temp), 11.5, 600, c.text);
                        }
                        return;
                    }
                    f.text(sky_glyph(w.sky, w.day), 14.0, 400, c.text);
                    f.gap(5.0);
                    f.text(&degrees(st, w.temp), 13.0, 600, c.text);
                });
            }
            let volume = if st.sound.muted { tr("Muted").into() } else { percent(st.sound.volume) };
            let mut now = format!("{}, {volume}", if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name });
            if let Some(b) = &st.battery {
                now.push_str(&format!(", {} {}", tr("Battery"), smooth_core::i18n::percent(b.percent)));
            }
            chunk(f, tr("Quick settings"), now, Act::Toggle(What::Quick(Quick::Main)), &mut |f| {
                if vertical {
                    let mic = !st.in_use.microphone.is_empty();
                    let camera = !st.in_use.camera.is_empty();
                    if mic || camera {
                        f.add(18.0, |ui, r| {
                            if mic {
                                ui.p.icon(g::MIC, r.offset(if camera { -8.0 } else { 0.0 }, 0.0), 12.0, c.warn);
                            }
                            if camera {
                                ui.p.icon(g::CAMERA, r.offset(if mic { 8.0 } else { 0.0 }, 0.0), 12.0, c.good);
                            }
                        });
                        if tiny {
                            return;
                        }
                    }
                    f.add(if short { 18.0 } else { 40.0 }, |ui, mut r| {
                        let net = if short { r.cut_left(r.w / 2.0) } else { r.cut_top(r.h / 2.0) };
                        ui.p.icon(net_glyph(st), net, 14.0, if st.net.online { c.text } else { c.dim });
                        ui.p.icon(volume_glyph(st), r, 14.0, if st.sound.muted { c.dim } else { c.text });
                    });
                    if let Some(b) = st.battery.as_ref().filter(|_| !tiny) {
                        f.icon(battery_glyph(b), 16.0, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                        if !short {
                            f.line(&smooth_core::i18n::percent(b.percent), 11.0, 400, c.dim);
                        }
                    }
                    return;
                }
                if !st.in_use.microphone.is_empty() {
                    f.icon(g::MIC, 13.0, c.warn);
                    f.gap(7.0);
                }
                if !st.in_use.camera.is_empty() {
                    f.icon(g::CAMERA, 13.0, c.good);
                    f.gap(7.0);
                }
                f.icon(net_glyph(st), 15.0, if st.net.online { c.text } else { c.dim });
                f.gap(8.0);
                f.icon(volume_glyph(st), 15.0, if st.sound.muted { c.dim } else { c.text });
                if let Some(b) = &st.battery {
                    f.gap(8.0);
                    f.icon(battery_glyph(b), 17.0, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                    f.gap(3.0);
                    f.sized(&smooth_core::i18n::percent(b.percent), "88%", 12.5, 400, c.dim);
                }
            });
            let now = smooth_core::i18n::long_date(day) + ", " + &st.clock(minutes(st.now));
            chunk(f, tr("Home"), now, Act::Toggle(What::Home), &mut |f| {
                if vertical {
                    let clock = st.clock(minutes(st.now));
                    let (time, suffix) = clock.split_once(' ').unwrap_or((&clock, ""));
                    if !short {
                        f.line(&format!("{} {}", weekday_short(day.weekday()), day.d), 10.5, 400, c.dim);
                    }
                    f.line(time, 12.5, 600, c.text);
                    if !tiny && !suffix.is_empty() {
                        f.line(suffix, 10.0, 400, c.dim);
                    }
                    return;
                }
                f.text(&format!("{} {}", weekday_short(day.weekday()), day.d), 13.0, 400, c.dim);
                f.gap(7.0);
                f.sized(&st.clock(minutes(st.now)), &st.clock(20 * 60), 13.5, 600, c.text);
            });
            f.gap(ends);
            return;
        }
        _ => {}
    }
    // The concentric rings already fit a square in either orientation.
    if i == Island::Ai && st.cfg.ai.detail == Detail::Rings && on_bar(st).next().is_some() {
        let pad = (f.h - 24.0) / 2.0;
        f.gap(pad);
        f.add(24.0, |ui, r| {
            for (i, (_, w)) in on_bar(st).take(3).enumerate() {
                let v = w.used / 100.0;
                ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, st.cfg.ai.shown(v), if v > 0.8 { load_color(&c, v) } else { c.dim }, load_track(&c, v));
            }
        });
        return f.gap(pad);
    }
    if f.edge.vertical() {
        return column_widget(f, st, i);
    }
    f.gap(10.0);
    match i {
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            gauge(f, v, g::MEMORY);
            f.gap(8.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(6.0);
            f.sized(&bytes(s.mem_used), &bytes(s.mem_total), 12.5, 400, c.dim);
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
                ui.p.chart(rect(r.x, 11.0, r.w, r.h - 22.0), &h[h.len() - 30..], 1.6, load_color(&c, v), true);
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
                f.gap(4.0);
                f.sized(&speed(v), "88.8 MB/s", 12.5, 400, c.text);
                f.gap(if glyph == '↓' { 8.0 } else { 0.0 });
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            for (p, w) in on_bar(st) {
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, load_color(&c, v), load_track(&c, v)));
                f.gap(7.0);
                if cfg.detail == Detail::Names {
                    f.text(&p.name, 12.5, 400, c.dim);
                    f.gap(5.0);
                }
                f.sized(&percent(shown), "88%", 13.0, 600, c.text);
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
                let r = r.inset(0.0, 5.0);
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
    f.gap(14.0);
}

/// A glyph and a short reading. Details and charts live in the same panels as in a row.
fn column_widget(f: &mut Flow, st: &State, i: Island) {
    let (c, s, day) = (f.c, &st.stats, Date::of(st.now));
    let amount = |v| bytes(v).replace(' ', "").trim_end_matches('B').to_owned();
    f.gap(8.0);
    match i {
        Island::Memory | Island::Cpu | Island::Disk => {
            let (glyph, v, value) = match i {
                Island::Memory => {
                    let v = s.mem_used as f32 / s.mem_total.max(1) as f32;
                    (g::MEMORY, v, percent(v))
                }
                Island::Disk => {
                    let d = s.disks.first().cloned().unwrap_or_default();
                    match st.cfg.bar.disk {
                        DiskShows::Free => (g::DISK, 1.0 - d.free as f32 / d.total.max(1) as f32, amount(d.free)),
                        DiskShows::Activity => (g::DISK, d.busy, percent(d.busy)),
                    }
                }
                _ => (g::CPU, s.cpu, percent(s.cpu)),
            };
            gauge(f, v, glyph);
            f.gap(2.0);
            f.line(&value, 11.0, 600, c.text);
        }
        Island::Network => {
            for (arrow, v) in [("↓", s.down), ("↑", s.up)] {
                f.line(arrow, 12.0, 600, c.accent);
                f.line(&amount(v as u64), 11.0, 600, c.text);
            }
        }
        Island::Ai => {
            let mut plans = on_bar(st).peekable();
            if plans.peek().is_none() {
                f.icon(g::BOLT, 18.0, c.dim);
            }
            for (k, (p, w)) in plans.take(3).enumerate() {
                if k > 0 {
                    f.gap(6.0);
                }
                let v = w.used / 100.0;
                let shown = st.cfg.ai.shown(v);
                f.add(22.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, load_color(&c, v), load_track(&c, v)));
                if st.cfg.ai.detail == Detail::Names {
                    f.line(&p.name, 10.5, 400, c.dim);
                }
                f.line(&percent(shown), 11.0, 600, c.text);
            }
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 16.0, c.dim);
            f.line(&today.to_string(), 12.0, 600, c.text);
        }
        Island::ScreenTime => {
            f.icon(g::CLOCK, 16.0, c.dim);
            for part in span(st.screen.total(day)).split_whitespace() {
                f.line(part, 11.0, 600, c.text);
            }
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(48.0, |ui, r| match &st.wallpaper {
                Some(b) => ui.p.image(b, r.inset(5.0, 0.0), 15.0, 1.0),
                None => ui.p.icon(g::BRUSH, r, 16.0, c.dim),
            });
            f.gap(5.0);
            return;
        }
        _ => {}
    }
    f.gap(9.0);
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

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let edge = f.edge;
    let slot = app_slot(edge, ctx);
    let button = |r: Rect, w: f32, h| {
        let (w, h) = edge.axes(w.min(slot), h);
        r.center(w, h)
    };
    let icon = st.cfg.bar.icon_size;
    f.gap(5.0);
    f.add(slot, |ui, r| {
        let a = button(r, 36.0, 32.0);
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(icon, icon), draw: Drawn::Mark, magnify: true });
        let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Power));
        s.pic = Some(START.into());
    });
    let tasks = st.tasks_on(ctx.monitor);
    let n = tasks.len().min(ctx.apps);
    for t in &tasks[..n] {
        f.add(slot, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows")) };
            let s = ui.spot(button(r, 38.0, 34.0), &format!("{name}{open}"), 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = Some(name.clone());
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let icon = if edge.vertical() { r.center(icon, icon).offset(edge.inward(), 0.0) } else { r.center(icon, icon).offset(0.0, -1.0) };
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
                let dot = if edge.vertical() { edge.dock(r, r.cy() - w / 2.0, w, 2.6, 3.4) } else { rect(r.cx() - w / 2.0, r.bottom() - 6.0, w, 3.4) };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: dot, draw: Drawn::Dot(col), magnify: false });
            }
        });
    }
    if n < tasks.len() {
        f.add(slot, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(button(r, 36.0, 32.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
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
pub fn music_color(st: &State) -> Color {
    st.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour).unwrap_or(st.pal.accent)
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    if st.cfg.bar.edge.vertical() {
        return Some(rect(SHOT_GAP, SHOT_GAP, SHOT_H, SHOT_H));
    }
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 64.0).round();
    Some(rect(SHOT_GAP, (PILL_H - SHOT_H) / 2.0, w, SHOT_H))
}

fn timer_label(t: &Timer) -> &'static str {
    if t.paused.is_some() {
        tr("Paused")
    } else if t.focus {
        tr("Focus")
    } else {
        tr("Timer")
    }
}

fn agent_summary(n: u64, waits: bool) -> String {
    if waits {
        plural(n, "agent waits for you", "agents wait for you")
    } else {
        plural(n, "agent at work", "agents at work")
    }
}

fn pill(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let vertical = f.edge.vertical();
    match st.pill() {
        Pill::Idle => {
            if vertical {
                return f.add(PILL_H, |ui, r| ui.p.icon(g::HOME, r, 18.0, c.accent));
            }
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
            f.gap(if vertical { 9.0 } else { 11.0 });
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(26.0, 26.0)),
                None => ui.p.icon(g::CODE, r, 16.0, c.dim),
            });
            let n = list.len() as u64;
            if vertical {
                f.gap(2.0);
                f.line(&if waits { format!("{n} !") } else { n.to_string() }, 12.0, 600, if waits { c.warn } else { c.text });
                return f.gap(9.0);
            }
            f.gap(10.0);
            let title = if n == 1 { a.title.clone() } else { agent_summary(n, waits) };
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                if n > 1 {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                ui.text(&title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(doing(a.phase), rect(r.x, 23.0, r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(18.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                match &st.cover {
                    Some(k) => ui.p.image(&k.1, r, 9.0, 1.0),
                    None => ui.picture(&IconRef::App(t.app.clone()), r),
                }
            });
            if vertical {
                f.gap(6.0);
                f.add(20.0, |ui, r| ui.out.wave = Some((r.center(26.0, 20.0), music_color(st))));
                return f.gap(11.0);
            }
            f.gap(10.0);
            let w = f.sh.measure(&t.title, 13.0, 600, None).0.max(f.sh.measure(&t.artist, 11.5, 400, None).0).ceil() + 2.0;
            let shown = w.clamp(60.0, 210.0);
            f.add(shown, |ui, r| {
                let full = ui.p.measure(&t.title, 13.0, 600);
                let (title, artist) = if t.artist.is_empty() { (r, None) } else { (rect(r.x, 6.0, r.w, 18.0), Some(rect(r.x, 23.0, r.w, 16.0))) };
                let style = Ui::style(13.0, 600, c.text, Align::Left);
                if full > r.w && st.cfg.look.marquee && st.look.animations {
                    ui.out.marquee = Some((title, t.title.clone(), style));
                } else {
                    ui.p.text(&t.title, title, style);
                }
                if let Some(a) = artist {
                    ui.text(&t.artist, a, 11.5, 400, c.dim);
                }
            });
            f.gap(14.0);
            f.add(26.0, |ui, r| ui.out.wave = Some((r.center(26.0, 20.0), music_color(st))));
            f.gap(16.0);
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            let tiny = vertical && ctx.work.h < 360.0;
            let (gl, label) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                if tiny {
                    ui.icon_button(r.center(28.0, 28.0), gl, label, Act::TimerPause);
                } else {
                    ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
                }
            });
            let time = countdown(left.ceil() as i64);
            if vertical {
                f.gap(2.0);
                f.line(&time, if t.total >= 3600 { 10.0 } else { 12.5 }, 600, c.text);
                f.gap(2.0);
            } else {
                f.gap(10.0);
                f.sized(&time, &countdown(t.total), 15.0, 600, c.text);
                f.gap(8.0);
                f.text(timer_label(t), 12.5, 400, c.dim);
                f.gap(10.0);
            }
            if !tiny {
                f.add(30.0, |ui, r| {
                    ui.icon_button(r.center(30.0, 30.0), gl, label, Act::TimerPause);
                });
            }
            f.gap(8.0);
        }
        Pill::Toast => {
            let Some(Toast { note: n, .. }) = &st.toast else { return };
            if vertical && ctx.compact_toast {
                f.gap(5.0);
                f.add(26.0, |ui, r| ui.sender(n, r.center(24.0, 24.0)));
                f.add(26.0, |ui, r| {
                    ui.icon_button(r.center(24.0, 24.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
                });
                return f.gap(5.0);
            }
            let body = n.body.replace('\n', " · ");
            // A notification opens sideways to keep both lines and the dismiss button.
            let length = if vertical { 62.0 } else { f.sh.measure(&n.title, 13.5, 600, None).0.max(f.sh.measure(&body, 12.5, 400, None).0).clamp(150.0, 330.0).ceil() + 113.0 };
            f.add(length, |ui, mut r| {
                r.cut_left(16.0);
                let face = r.cut_left(32.0);
                match Color::parse(&n.body) {
                    _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, face.center(34.0, 34.0)),
                    Some(picked) => ui.p.fill(face.center(30.0, 30.0), 9.0, picked),
                    None if n.app == smooth_core::APP => super::welcome::mark(ui, face.center(26.0, 26.0)),
                    None => ui.p.icon(g::BELL, face, 20.0, c.dim),
                }
                r.cut_left(13.0);
                r.cut_right(12.0);
                let close = r.cut_right(30.0);
                r.cut_right(8.0);
                ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
                ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
                ui.icon_button(close.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
            });
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            });
            if vertical {
                return f.gap(SHOT_GAP);
            }
            f.gap(11.0);
            let (title, sub) = (tr("Screenshot"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0, 600, None).0.max(f.sh.measure(sub, 11.5, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, 23.0, r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(20.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            if vertical {
                f.gap(10.0);
                let half = k.digits.chars().count().div_ceil(2);
                for part in [k.digits.chars().take(half).collect::<String>(), k.digits.chars().skip(half).collect()] {
                    f.line(&part, 13.0, 600, c.text);
                }
                f.gap(4.0);
                f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
                return f.gap(10.0);
            }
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
            if vertical {
                f.gap(9.0);
                f.add(28.0, |ui, r| {
                    ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, v, c.accent, c.track);
                    ui.p.icon(volume_glyph(st), r, 12.0, c.text);
                });
                f.gap(3.0);
                f.line(&percent(v), 12.0, 600, c.text);
                return f.gap(10.0);
            }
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
        Pill::Next(start, title) => {
            let min = (start - st.now + 59) / 60;
            if vertical {
                f.gap(11.0);
                f.icon(g::CALENDAR, 16.0, c.accent);
                f.gap(4.0);
                f.line(&if min > 0 { format!("{min} {}", tr("min")) } else { tr("now").into() }, 11.0, 600, c.text);
                return f.gap(11.0);
            }
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { tr("in {}").replace("{}", &format!("{min} {}", tr("min"))) } else { tr("now").to_string() }, 12.5, 400, c.dim);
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
    ui.text(&tr("Code from {}").replace("{}", &k.from), head, 13.0, 400, c.dim);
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
    fn show_desktop_is_a_button_without_a_panel() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let st = State::new(Default::default(), look);
        assert!(matches!(whole(&st, Island::ShowDesktop), Some((_, Act::ShowDesktop))));
    }

    #[test]
    fn side_pill_keeps_own_event_titles_in_its_tooltip() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.now = Date::new(2026, 12, 24).at(10 * 60);
        st.own.push(smooth_core::store::OwnEvent { title: "Встреча".into(), start: st.now + 1800 });
        for edge in [Edge::Left, Edge::Right] {
            st.cfg.bar.edge = edge;
            assert_eq!(detail(&st, Island::Pill), "Встреча");
        }
    }

    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
