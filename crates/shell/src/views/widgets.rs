//! The panels that open above the smaller islands.
use super::bar::*;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Count, Island, Showing, Units};
use smooth_core::date::{Date, DAY};
use smooth_core::feeds::air_level;
use smooth_core::i18n::{capital, pair, plural, span, tr, weekday, weekday_short};
use smooth_core::life::{DueState, FollowUp, HabitDef, LifeTask, LinkKind, Priority, Project, ProjectStatus};
use smooth_core::usage::{seats, Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform::media::{Button, Cmd, Player};
use smooth_platform::stats::{By, Gpu};
use smooth_platform::wins::Win;

const PAD: f32 = 18.0;
const TOP: usize = 6;
const TRANSPORT: f32 = 44.0;
/// One window among those of an app.
pub const PREVIEW: (f32, f32) = (230.0, 170.0);

/// How many windows of an app stand next to each other: not so many that they cover the icon at an upright bar.
fn abreast(st: &State, ctx: Ctx) -> usize {
    if st.cfg.bar.edge.upright() {
        (((ctx.w - crate::layout::strip(st) - 36.0) / 236.0) as usize).clamp(1, 4)
    } else {
        4
    }
}

pub fn size(st: &State, ctx: Ctx, w: &What) -> (f32, f32) {
    let max = ctx.h - 90.0;
    match w {
        What::Weather => (400.0, WEATHER + forecast(st, max) as f32 * FORECAST),
        What::Windows(id) => {
            let n = st.windows_on(id, ctx.monitor).len().max(1);
            let most = abreast(st, ctx);
            let keys = if preview_player(st, id).is_some() { TRANSPORT } else { 0.0 };
            (n.min(most) as f32 * 236.0 + 20.0, (n.div_ceil(most) as f32 * 176.0 + 20.0 + keys).min(max))
        }
        What::Widget(i) => match i {
            Island::Memory | Island::Cpu => (340.0, PAD * 2.0 + 30.0 + 92.0 + 34.0 + TOP as f32 * 38.0),
            Island::Gpu => (340.0, (PAD * 2.0 + 30.0 + 92.0 + CARD + st.stats.gpus.len().saturating_sub(1) as f32 * LINE + 34.0 + TOP as f32 * 38.0).min(max)),
            Island::Network => (340.0, PAD * 2.0 + 30.0 + 150.0 + 66.0),
            Island::Disk => (330.0, PAD * 2.0 + 34.0 + st.stats.disks.len().max(1) as f32 * 72.0 + 40.0),
            Island::Ai => (404.0, (PAD * 2.0 + 34.0 + if plans(st).next().is_none() { 210.0 } else { plans_height(st) }).min(max)),
            Island::Github => (400.0, 260.0),
            Island::Life => {
                let foot = if st.life_tab == LifeTab::Today { 0.0 } else { 44.0 };
                let chrome = PAD * 2.0 + 30.0 + 46.0 + foot;
                let body = life_body_height(st).max(160.0);
                (416.0, (chrome + body).min(max).min(660.0))
            }
            Island::ScreenTime => (350.0, PAD * 2.0 + 40.0 + 60.0 + 118.0 + 8.0 + 6.0 * 38.0),
            Island::Wallpaper => (440.0, 460.0f32.min(max)),
            Island::Tray => super::quick::tray_size(st, ctx),
            Island::Apps => {
                let n = st.tasks_on(ctx.monitor).len().saturating_sub(ctx.apps).max(1);
                (n.min(5) as f32 * 84.0 + 24.0, (n.div_ceil(5) as f32 * 86.0 + 24.0).min(max))
            }
            _ => (300.0, 200.0),
        },
        _ => (300.0, 200.0),
    }
}

fn title(ui: &mut Ui, a: &mut Rect, s: &str, right: &str) {
    let mut h = a.cut_top(24.0);
    a.cut_top(6.0);
    let w = ui.p.measure(right, 12.5, 400) + 4.0;
    ui.right(right, h.cut_right(w), 12.5, 400, ui.c.dim);
    ui.text(s, h, 15.0, 600, ui.c.text);
}

/// The same with a way to the Task Manager, for those who want to know more.
fn meter_title(ui: &mut Ui, a: &mut Rect, s: &str, right: &str) {
    ui.icon_button(rect(a.right() - 26.0, a.y - 3.0, 30.0, 30.0), g::SPEED, tr("Task Manager"), Act::Url(smooth_platform::util::system("taskmgr.exe")));
    let mut t = rect(a.x, a.y, a.w - 34.0, a.h);
    title(ui, &mut t, s, right);
    *a = rect(a.x, t.y, a.w, t.h);
}

pub fn draw(ui: &mut Ui, w: &What) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let i = match w {
        What::Weather => return weather(ui, a),
        What::Windows(id) => return app_windows(ui, id),
        What::Carried(h) => {
            if let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) {
                preview(ui, w, ui.p.area(), false, None);
            }
            return;
        }
        What::Widget(Island::Tray) => return super::quick::tray_panel(ui),
        What::Widget(i) => *i,
        _ => return,
    };
    if st.desktop.contains(&i) {
        // Quiet drag affordance centered in the top padding while resting on the desktop.
        ui.p.fill(rect(ui.p.area().cx() - 16.0, 6.0, 32.0, 3.0), 1.5, c.text.alpha(0.18));
    }
    match i {
        Island::Memory => {
            let s = &st.stats;
            meter_title(ui, &mut a, tr("Memory"), &format!("{} / {}", bytes(s.mem_used), bytes(s.mem_total)));
            big(ui, &mut a, part(s.mem_used, s.mem_total), tr("in use"));
            top(ui, a, By::Memory);
        }
        Island::Cpu => {
            let up = if st.stats.uptime > 0 { tr("Up for {}").replace("{}", &span(st.stats.uptime)) } else { String::new() };
            meter_title(ui, &mut a, tr("Processor"), &up);
            lately(ui, &mut a, st.stats.cpu, &st.cpu);
            top(ui, a, By::Cpu);
        }
        Island::Gpu => {
            meter_title(ui, &mut a, tr("Graphics card"), "");
            let Some((g, others)) = st.stats.gpus.split_first() else {
                return ui.empty(a, g::INFO, tr("No graphics card found"), "");
            };
            lately(ui, &mut a, g.load, st.gpu.of(g.id));
            let r = a.cut_top(CARD);
            card(ui, rect(r.x, r.y - 4.0, r.w, r.h - 4.0), g);
            for g in others {
                let mut r = a.cut_top(LINE);
                ui.right(&percent(g.load), r.cut_right(48.0).offset(-14.0, 0.0), 12.0, 600, c.dim);
                ui.text(&g.name, r.inset(14.0, 0.0), 12.0, 400, c.dim);
            }
            top(ui, a, By::Gpu);
        }
        Island::Network => {
            let bar = &st.cfg.bar;
            let name = if bar.adapter.is_empty() { &st.net.name } else { &st.stats.adapter };
            meter_title(ui, &mut a, tr("Network"), if name.is_empty() { tr("Not connected") } else { name });
            let r = a.cut_top(138.0);
            a.cut_top(12.0);
            ui.card(r);
            let peak = st.traffic.iter().flat_map(|t| [t.0, t.1]).fold(64.0 * 1024.0, f32::max);
            for (k, col) in [(0, c.accent), (1, c.good)] {
                let mut h: Vec<f32> = st.traffic.iter().map(|t| if k == 0 { t.0 } else { t.1 } / peak).collect();
                while h.len() < 60 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(r.inset(12.0, 16.0), &h, 2.0, col, k == 0);
            }
            ui.right(&speed(bar, peak as f64), rect(r.x, r.y + 5.0, r.w - 10.0, 14.0), 10.5, 400, c.faint);
            for (r, (l, v, col)) in a.columns(2, 10.0).into_iter().zip([(tr("Download"), st.stats.down, c.accent), (tr("Upload"), st.stats.up, c.good)]) {
                ui.card(r);
                ui.p.circle(r.x + 17.0, r.y + 21.0, 4.0, col);
                ui.text(l, rect(r.x + 28.0, r.y + 11.0, r.w - 34.0, 18.0), 12.0, 400, c.dim);
                ui.text(&speed(bar, v), rect(r.x + 14.0, r.y + 31.0, r.w - 20.0, 22.0), 15.0, 600, c.text);
            }
        }
        Island::Disk => {
            meter_title(ui, &mut a, tr("Disks"), "");
            a.cut_top(4.0);
            for d in &st.stats.disks {
                let r = a.cut_top(72.0).inset(0.0, 4.0);
                ui.card(r);
                let mut q = r.inset(14.0, 11.0);
                let name = d.name();
                let mut t = q.cut_top(20.0);
                ui.right(&format!("{} · {}", tr("{} active").replace("{}", &percent(d.busy)), tr("{} free").replace("{}", &bytes(d.free))), t.cut_right(180.0), 12.0, 400, c.dim);
                ui.text(&name, t, 13.0, 600, c.text);
                let b = rect(q.x, q.bottom() - 10.0, q.w, 7.0);
                level(ui, b, 1.0 - part(d.free, d.total));
                ui.spot(r, &name, 16.0, Act::Url(format!("{}:\\", d.letter)));
            }
            a.cut_top(6.0);
            ui.button(a.cut_top(34.0), None, tr("Free up space"), Kind::Normal, Act::Url("ms-settings:storagesense".into()));
        }
        Island::Ai => limits(ui, a),
        Island::Github => github(ui, a),
        Island::Life => life_panel(ui, a),
        Island::ScreenTime => screen(ui, a),
        Island::Wallpaper => {
            title(ui, &mut a, tr("Wallpaper"), "");
            a.cut_top(4.0);
            let foot = a.cut_bottom(34.0);
            a.cut_bottom(10.0);
            ui.button(foot, None, tr("Personalisation"), Kind::Normal, Act::Url("ms-settings:personalization-background".into()));
            ui.out.body = Some((a, st.wallpapers.len().div_ceil(3) as f32 * 88.0));
        }
        Island::Apps => {
            let n = st.tasks_on(ui.ctx.monitor).len().saturating_sub(ui.ctx.apps);
            ui.out.body = Some((ui.p.area().inset(12.0, 12.0), n.div_ceil(5) as f32 * 86.0));
        }
        _ => {}
    }
}

/// The apps there was no room for on the bar.
fn more_apps(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let tasks = st.tasks_on(ui.ctx.monitor);
    let mut a = ui.p.area();
    for row in tasks[ui.ctx.apps.min(tasks.len())..].chunks(5) {
        let mut line = a.cut_top(86.0);
        for t in row {
            let r = line.cut_left(84.0).inset(2.0, 2.0);
            let AppButton { name, act, menu, .. } = button(st, t);
            ui.spot(r, &name, 14.0, act).alt = menu;
            let icon = rect(r.cx() - 18.0, r.y + 12.0, 36.0, 36.0);
            ui.picture(&IconRef::App(t.id.clone()), icon);
            if let Some(b) = st.badge(t) {
                b.draw(ui.p, b.place(icon));
            }
            ui.center(&name, rect(r.x + 4.0, r.bottom() - 26.0, r.w - 8.0, 18.0), 11.5, 400, c.text);
            if !t.windows.is_empty() {
                let col = if st.alert(t) { c.warn } else { c.accent };
                ui.p.fill(rect(r.cx() - 3.0, r.y + 51.0, 6.0, 3.0), 1.5, col);
            }
        }
    }
}

/// The place of the graphics card that is shown.
const CARD: f32 = 84.0;
fn card(ui: &mut Ui, r: Rect, g: &Gpu) {
    let c = ui.c;
    ui.card(r);
    let mut q = r.inset(14.0, 10.0);
    let mut t = q.cut_top(20.0);
    if let Some(v) = g.celsius {
        ui.right(&temperature(ui.st, v), t.cut_right(60.0), 13.0, 600, c.text);
    }
    ui.text(&g.name, t, 13.0, 600, c.text);
    t = q.cut_top(20.0);
    ui.right(&format!("{} / {}", bytes(g.used), bytes(g.total)), t.cut_right(150.0), 12.0, 400, c.dim);
    ui.text(tr("Video memory"), t, 12.0, 400, c.dim);
    level(ui, rect(q.x, q.y + 5.0, q.w, 7.0), part(g.used, g.total));
}
fn level(ui: &Ui, r: Rect, v: f32) {
    ui.p.fill(r, r.h / 2.0, ui.c.track);
    ui.p.fill(rect(r.x, r.y, (r.w * v.min(1.0)).max(r.h), r.h), r.h / 2.0, load_color(&ui.c, v));
}
/// A load now, and how it was in the last minute.
fn lately(ui: &mut Ui, a: &mut Rect, load: f32, loads: &std::collections::VecDeque<f32>) {
    let mut r = a.cut_top(80.0);
    a.cut_top(12.0);
    ui.card(r);
    r = r.inset(14.0, 12.0);
    ui.text(&percent(load), r.cut_left(86.0), 26.0, 600, ui.c.text);
    curve(ui, r, loads, 60, 2.0);
}
fn big(ui: &mut Ui, a: &mut Rect, v: f32, what: &str) {
    let c = ui.c;
    let r = a.cut_top(80.0);
    a.cut_top(12.0);
    ui.card(r);
    let mut q = r.inset(16.0, 0.0);
    let ring = q.cut_left(56.0);
    ui.p.ring(ring.cx(), ring.cy(), 24.0, 6.0, v, load_color(&c, v), c.track);
    q.cut_left(16.0);
    ui.text(&percent(v), rect(q.x, q.cy() - 25.0, q.w, 32.0), 26.0, 600, c.text);
    ui.text(what, rect(q.x, q.cy() + 7.0, q.w, 18.0), 12.5, 400, c.dim);
}

/// Small loads with a digit after the point, or everything would be 0%.
fn share(v: f32) -> String {
    let p = v * 100.0;
    smooth_core::i18n::percent(if p < 9.95 { tenths(p as f64) } else { format!("{p:.0}") })
}
fn top(ui: &mut Ui, mut a: Rect, by: By) {
    let (st, c) = (ui.st, ui.c);
    let head = match by {
        By::Memory => tr("Takes the most memory"),
        By::Cpu => tr("Works the hardest"),
        By::Gpu => tr("Uses it the most"),
    };
    ui.text(head, a.cut_top(28.0), 12.5, 600, c.dim);
    a.cut_top(6.0);
    for p in st.top.iter().take(TOP.min((a.h / 38.0) as usize)) {
        let mut r = a.cut_top(38.0);
        let name = st.app_name(&p.exe);
        let act = super::menu::program(p);
        ui.picture(&IconRef::App(p.exe.clone()), r.cut_left(26.0).center(24.0, 24.0));
        let all = rect(a.x - 8.0, r.y, a.w + 16.0, r.h);
        r.cut_left(10.0);
        let says = match by {
            By::Memory => bytes(p.memory),
            By::Cpu => share(p.cpu),
            By::Gpu => share(p.gpu),
        };
        if let Some(act) = act {
            let s = ui.spot(all, &name, 11.0, act.clone());
            (s.alt, s.detail) = (act, says.clone());
        }
        ui.right(&says, r.cut_right(74.0), 12.5, 600, c.text);
        ui.text(&name, r, 13.0, 400, c.text);
    }
}

/// All but the days, and one of them.
const WEATHER: f32 = PAD * 2.0 + 64.0 + 8.0 + 46.0 + 10.0 + 92.0 + 10.0;
const FORECAST: f32 = 27.0;
fn forecast(st: &State, max: f32) -> usize {
    st.weather.as_ref().map_or(0, |w| w.days.len()).min(((max - WEATHER) / FORECAST) as usize)
}

fn weather(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(w) = &st.weather else { return };
    let town = st.cfg.weather.town.as_ref().map_or("", |t| t.name.as_str());
    let mut h = a.cut_top(64.0);
    ui.p.text(sky_glyph(w.sky, w.day), h.cut_left(60.0), Ui::style(42.0, 400, c.text, smooth_compose::Align::Left));
    h.cut_left(8.0);
    ui.text(&degrees(st, w.temp), h.cut_left(84.0), 38.0, 600, c.text);
    ui.right(town, rect(h.x, h.y + 10.0, h.w, 22.0), 15.0, 600, c.text);
    ui.right(sky_name(w.sky), rect(h.x, h.y + 32.0, h.w, 18.0), 12.5, 400, c.dim);
    a.cut_top(8.0);
    let fahrenheit = st.cfg.weather.units == Units::Fahrenheit;
    let mut facts = vec![
        (tr("Feels like"), degrees(st, w.feels), c.dim),
        (tr("Wind"), format!("{:.0} {}", w.wind, tr("km/h")), c.dim),
        (tr("Humidity"), smooth_core::i18n::percent(w.humidity.round()), c.dim),
        (tr("UV index"), w.days.first().and_then(|d| d.uv).map_or("–".into(), |v| format!("{v:.0}")), c.dim),
    ];
    facts.extend(w.sun().map(|(rises, at)| (if rises { tr("Sunrise") } else { tr("Sunset") }, st.clock(at), c.dim)));
    if let Some(v) = w.air.map(|v| v[fahrenheit as usize]) {
        let (word, col) = [(tr("good"), c.dim), (tr("moderate"), c.dim), (tr("poor"), c.warn), (tr("very poor"), c.warn)][air_level(v, fahrenheit)];
        facts.push((tr("Air"), format!("{v:.0} {word}"), col));
    }
    // The longest of each column decides how wide it is.
    let wide = |ui: &Ui, n: usize| facts.iter().skip(n).step_by(3).map(|(l, v, _)| ui.p.measure(l, 12.0, 400) + 5.0 + ui.p.measure(v, 12.0, 600)).fold(0.0, f32::max).ceil() + 1.0;
    let cols = [0, 1, 2].map(|n| wide(ui, n));
    let gap = ((a.w - cols.iter().sum::<f32>()) / 2.0).clamp(6.0, 40.0);
    for row in facts.chunks(3) {
        let mut line = a.cut_top(23.0);
        for ((l, v, col), w) in row.iter().zip(cols) {
            let mut r = line.cut_left(w);
            line.cut_left(gap);
            let lw = ui.p.measure(l, 12.0, 400) + 5.0;
            ui.text(l, r.cut_left(lw), 12.0, 400, c.faint);
            ui.text(v, r, 12.0, 600, *col);
        }
    }
    a.cut_top(10.0);
    let hours = a.cut_top(92.0);
    ui.card(hours);
    // `10:00 p. m.` is wider than a column.
    let size = 10.8 * ((hours.w - 16.0) / 7.0 / (ui.p.measure(&st.clock(22 * 60), 10.8, 400) + 5.0)).min(1.0);
    let chance = |rain: f32| if rain >= 10.0 { smooth_core::i18n::percent(rain.round()) } else { String::new() };
    for (r, h) in hours.inset(8.0, 8.0).columns(7, 0.0).into_iter().zip(w.hours(st.forecast)) {
        ui.center(&st.clock(h.hour as i64 * 60), rect(r.x, r.y, r.w, 16.0), size, 400, c.faint);
        ui.p.text(sky_glyph(h.sky, h.light), rect(r.x, r.y + 18.0, r.w, 24.0), Ui::style(17.0, 400, c.text, smooth_compose::Align::Center));
        ui.center(&degrees(st, h.temp), rect(r.x, r.y + 43.0, r.w, 18.0), 13.0, 600, c.text);
        ui.center(&chance(h.rain), rect(r.x, r.y + 61.0, r.w, 14.0), 10.5, 400, c.accent);
    }
    a.cut_top(10.0);
    let shown = &w.days[..((a.h / FORECAST + 0.5) as usize).min(w.days.len())];
    let (lo, hi) = shown.iter().fold((f32::MAX, f32::MIN), |m, d| (m.0.min(d.low), m.1.max(d.high)));
    for (n, d) in shown.iter().enumerate() {
        let mut r = a.cut_top(FORECAST);
        let name = if n == 0 { tr("Today").to_string() } else { capital(weekday(d.date.weekday())) };
        let row = rect(r.x - 8.0, r.y + 1.0, r.w + 16.0, r.h - 2.0);
        if n == st.forecast {
            ui.plate(row, 9.0, c.card);
        }
        ui.spot(row, &name, 9.0, Act::Forecast(n)).role = Role::Radio(n == st.forecast);
        ui.text(&name, r.cut_left(106.0), 13.0, 400, c.text);
        ui.p.text(sky_glyph(d.sky, true), r.cut_left(28.0), Ui::style(15.0, 400, c.text, smooth_compose::Align::Center));
        ui.right(&chance(d.rain), r.cut_left(36.0), 11.5, 400, c.accent);
        ui.right(&degrees(st, d.low), r.cut_left(36.0), 12.5, 400, c.dim);
        ui.right(&degrees(st, d.high), r.cut_right(36.0), 12.5, 600, c.text);
        let b = rect(r.x + 10.0, r.cy() - 2.5, r.w - 14.0, 5.0);
        let k = (hi - lo).max(1.0);
        ui.p.fill(b, 2.5, c.track);
        ui.p.fill_gradient(rect(b.x + b.w * (d.low - lo) / k, b.y, (b.w * (d.high - d.low) / k).max(5.0), 5.0), 2.5, &[(0.0, c.accent), (1.0, c.warn)], true);
    }
}
pub fn sky_name(s: smooth_core::feeds::Sky) -> &'static str {
    use smooth_core::feeds::Sky::*;
    match s {
        Clear => tr("Clear"),
        Partly => tr("Partly cloudy"),
        Cloudy => tr("Cloudy"),
        Fog => tr("Fog"),
        Rain => tr("Rain"),
        Snow => tr("Snow"),
        Storm => tr("Storm"),
    }
}

/// What a limit is on, in words.
pub fn window_name(w: &Window) -> String {
    match w.length / DAY {
        _ if !w.label.is_empty() => &w.label,
        _ if w.length == 0 => tr("Limit"),
        0 | 1 => tr("Session"),
        2..=10 => tr("Week"),
        _ => tr("Month"),
    }
    .to_string()
}
/// The accounts of the panel.
fn plans(st: &State) -> impl Iterator<Item = &Plan> {
    st.accounts.iter().zip(seats(&st.cfg.ai, &st.accounts)).filter(|x| x.1 != Showing::Hidden).map(|x| x.0)
}
const GAP: f32 = 10.0;
const HEAD: f32 = 30.0;
const LIMIT: f32 = 44.0;
const LINE: f32 = 20.0;
/// Two limits side by side.
const PAIR: f32 = 32.0;
/// The worst that is about to happen to an account.
fn trouble(p: &Plan, now: i64) -> Option<String> {
    let soon = p.windows.iter().filter(|w| w.used < 99.5).filter_map(|w| Some((w.runs_out(now)?, w)));
    soon.min_by_key(|s| s.0).map(|(s, w)| pair(window_name(w), tr("at this pace runs out in {}").replace("{}", &span(s))))
}
fn plan_height(p: &Plan, now: i64) -> f32 {
    let lines = trouble(p, now).is_some() as u8 + (p.spare > 0) as u8 + p.balance.is_some() as u8;
    26.0 + HEAD + p.windows.len() as f32 * LIMIT + lines as f32 * LINE
}
/// The accounts of the panel by service.
fn groups(st: &State) -> Vec<Vec<&Plan>> {
    let mut all: Vec<Vec<&Plan>> = vec![];
    for p in plans(st) {
        match all.iter_mut().find(|g| g[0].maker == p.maker) {
            Some(g) => g.push(p),
            None => all.push(vec![p]),
        }
    }
    all
}
/// An account that is alone and called like its service needs no line for its name.
fn named(group: &[&Plan]) -> bool {
    group.len() > 1 || group[0].name != group[0].maker
}
const NEXT: f32 = 8.0;
fn group_height(group: &[&Plan]) -> f32 {
    let line = if named(group) { LINE } else { 0.0 };
    26.0 + HEAD + group.iter().map(|p| line + p.windows.len().div_ceil(2) as f32 * PAIR + NEXT).sum::<f32>() - NEXT
}
fn plans_height(st: &State) -> f32 {
    // The scroll extent and the space reserved by size() must agree. A gap
    // belongs between cards, never after the last one.
    let now = utc(st);
    let all: Vec<f32> = if st.cfg.ai.grouped { groups(st).iter().map(|g| group_height(g)).collect() } else { plans(st).map(|p| plan_height(p, now)).collect() };
    all.iter().sum::<f32>() + GAP * all.len().saturating_sub(1) as f32
}

fn limits(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let gear = rect(a.right() - 26.0, a.y - 3.0, 30.0, 30.0);
    let what = if st.cfg.ai.count == Count::Left { tr("what is left") } else { tr("what is used") };
    let w = ui.p.measure(tr("AI limits"), 15.0, 600) + 9.0;
    ui.text(what, rect(a.x + w, a.y + 1.0, a.w - w - 30.0, 24.0), 12.5, 400, ui.c.faint);
    title(ui, &mut a, tr("AI limits"), "");
    ui.icon_button(gear, g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Ai)));
    a.cut_top(4.0);
    if plans(st).next().is_none() {
        let foot = a.cut_bottom(36.0);
        ui.empty(a, g::BOLT, tr("No numbers yet"), tr("Choose where they should come from"));
        ui.button(foot, None, tr("Choose sources"), Kind::Normal, Act::Open(What::Settings(Page::Ai)));
        return;
    }
    ui.out.body = Some((a, plans_height(st)));
}
/// The card of a service, with its icon. What is left of its first line, and what is below.
fn service(ui: &mut Ui, r: Rect, maker: &str) -> (Rect, Rect) {
    let st = ui.st;
    ui.card(r);
    let mut q = r.inset(15.0, 13.0);
    let mut h = q.cut_top(HEAD).inset(0.0, 1.0);
    h.h = 22.0;
    // The program of that service lends its icon, if it is here.
    let app = st.apps.iter().find(|a| a.name.eq_ignore_ascii_case(maker)).or_else(|| st.apps.iter().find(|a| a.name.starts_with(maker)));
    let icon = h.cut_left(22.0);
    match app {
        Some(a) => ui.picture(&IconRef::App(a.id.clone()), icon),
        None if super::marks::known(maker).is_some() => super::marks::draw(ui.p, maker, icon.center(18.0, 18.0), ui.c.text),
        None => letter(ui.p, &ui.c, maker, icon),
    }
    h.cut_left(9.0);
    (h, q)
}
fn old(p: &Plan, now: i64) -> Option<String> {
    (now - p.seen > 1800).then(|| tr("Last seen {} ago").replace("{}", &span(now - p.seen)))
}
/// How full a limit is, and where an even pace would be by now.
fn limit_bar(ui: &Ui, bar: Rect, w: &Window) {
    let (c, v, ai) = (&ui.c, w.used / 100.0, &ui.st.cfg.ai);
    let (shown, round) = (ai.shown(v), bar.h / 2.0);
    ui.p.fill(bar, round, load_track(c, v));
    if shown > 0.0 {
        ui.p.fill(rect(bar.x, bar.y, (bar.w * shown.min(1.0)).max(bar.h), bar.h), round, load_color(c, v));
    }
    if let Some(g) = w.gone(utc(ui.st)) {
        let x = bar.x + bar.w * ai.shown(g);
        ui.p.fill(rect(x.clamp(bar.x + 1.0, bar.right() - 3.0), bar.y - 2.0, 2.0, bar.h + 4.0), 1.0, c.text.alpha(0.55));
    }
}
fn group(ui: &mut Ui, r: Rect, group: &[&Plan]) {
    let (st, c, now) = (ui.st, ui.c, utc(ui.st));
    let (mut head, mut q) = service(ui, r, &group[0].maker);
    let named = named(group);
    if !named {
        rest(ui, &mut head, group[0], 14.0);
    }
    ui.text(&group[0].maker, head, 14.0, 600, c.text);
    for p in group {
        if named {
            let mut l = q.cut_top(LINE);
            rest(ui, &mut l, p, 13.0);
            ui.text(&p.name, l, 13.0, 600, c.text);
        }
        for pair in p.windows.chunks(2) {
            for (w, r) in pair.iter().zip(q.cut_top(PAIR).columns(2, 14.0)) {
                let w = w.current(now);
                let v = w.used / 100.0;
                let mut t = rect(r.x, r.y, r.w, 20.0);
                // There is no room to say when it will be over, only that it will be too early.
                let col = if v > 0.8 { load_color(&c, v) } else { w.runs_out(now).map_or(c.text, |_| c.warn) };
                ui.right(&percent(st.cfg.ai.shown(v)), t.cut_right(40.0), 12.5, 600, col);
                let name = window_name(&w);
                let long = ui.p.measure(&name, 12.5, 400) + 6.0;
                ui.text(&name, t.cut_left(long), 12.5, 400, c.dim);
                // Of a limit on spending the sum says more than the time.
                let more = w.money(st.cfg.ai.shown(v)).map(|m| m.text()).or_else(|| (w.resets_at > now).then(|| span(w.resets_at - now)));
                ui.text(&more.unwrap_or_default(), t, 12.0, 400, c.faint);
                limit_bar(ui, rect(r.x, r.y + 22.0, r.w, 5.0), &w);
            }
        }
        q.cut_top(NEXT);
    }
}
/// What there is to say about an account besides its limits, at the end of its line, as far as its name leaves room.
fn rest(ui: &Ui, line: &mut Rect, p: &Plan, size: f32) {
    let name = ui.p.measure(&p.name, size, 600) + 8.0;
    let c = &ui.c;
    let balance = p.balance.as_ref().map(|b| (b.text(), if b.amount > 0.0 { c.text } else { c.bad }));
    let spare = (p.spare > 0).then(|| (plural(p.spare as u64, "reset left to use", "resets left to use"), c.dim));
    for (t, col) in [balance, spare, old(p, utc(ui.st)).map(|t| (t, c.faint))].into_iter().flatten() {
        let w = ui.p.measure(&t, 12.0, 400) + 4.0;
        if line.w < name + w {
            break;
        }
        ui.right(&t, line.cut_right(w), 12.0, 400, col);
        line.cut_right(8.0);
    }
}
fn plan(ui: &mut Ui, r: Rect, p: &Plan) {
    let (st, c, now) = (ui.st, ui.c, utc(ui.st));
    let (mut h, mut q) = service(ui, r, &p.maker);
    if let Some(old) = old(p, now) {
        let w = ui.p.measure(&old, 11.5, 400) + 4.0;
        ui.right(&old, h.cut_right(w), 11.5, 400, c.faint);
    }
    let w = ui.p.measure(&p.name, 14.0, 600).min(h.w) + 7.0;
    ui.text(&p.name, h.cut_left(w), 14.0, 600, c.text);
    if p.name != p.maker {
        ui.text(&p.maker, h, 12.0, 400, c.faint);
    }
    for w in &p.windows {
        let mut l = q.cut_top(LIMIT);
        let w = w.current(now);
        let v = w.used / 100.0;
        let shown = st.cfg.ai.shown(v);
        let mut t = l.cut_top(20.0);
        ui.right(&percent(shown), t.cut_right(42.0), 13.0, 600, if v > 0.8 { load_color(&c, v) } else { c.text });
        let left = w.resets_at - now;
        let when = match left {
            _ if w.resets_at == 0 => String::new(),
            1.. => tr("resets in {}").replace("{}", &span(left)),
            _ => tr("just reset").into(),
        };
        let long = ui.p.measure(&when, 12.0, 400) + 6.0;
        ui.right(&when, t.cut_right(long), 12.0, 400, c.faint);
        let name = window_name(&w);
        let long = ui.p.measure(&name, 13.0, 400) + 8.0;
        ui.text(&name, t.cut_left(long), 13.0, 400, c.dim);
        if let Some(m) = w.money(shown) {
            ui.text(&words(&st.cfg.ai).replace("{}", &m.text()), t, 12.0, 400, c.faint);
        }
        limit_bar(ui, rect(l.x, l.y + 5.0, l.w, 7.0), &w);
    }
    if let Some(b) = &p.balance {
        let mut l = q.cut_top(LINE);
        let b = (b.text(), if b.amount > 0.0 { c.text } else { c.bad });
        let w = ui.p.measure(&b.0, 13.0, 600) + 4.0;
        ui.right(&b.0, l.cut_right(w), 13.0, 600, b.1);
        ui.text(tr("Balance"), l, 13.0, 400, c.dim);
    }
    if let Some(t) = trouble(p, now) {
        ui.text(&t, q.cut_top(LINE), 12.0, 400, c.warn);
    }
    if p.spare > 0 {
        ui.text(&plural(p.spare as u64, "reset left to use", "resets left to use"), q.cut_top(LINE), 12.0, 400, c.dim);
    }
}

fn github(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let user = &st.cfg.feeds.github;
    let profile = Act::Url(format!("https://github.com/{user}"));
    if !user.is_empty() {
        // Also the way to see whether the name is right, as long as there is nothing else.
        let w = ui.p.measure(user, 12.5, 400) + 16.0;
        ui.spot(rect(a.right() + 8.0 - w, a.y, w, 24.0), tr("Open profile"), 8.0, profile.clone());
    }
    title(ui, &mut a, "GitHub", user);
    if user.is_empty() || st.github.is_empty() {
        ui.empty(rect(a.x, a.y, a.w, a.h - 46.0), g::CODE, if user.is_empty() { tr("Whose contributions?") } else { tr("Nothing to show yet") }, tr("Enter a user name in settings"));
        ui.button(a.cut_bottom(36.0), None, tr("Open settings"), Kind::Normal, Act::Open(What::Settings(Page::Feeds)));
        return;
    }
    let today = st.today();
    let sum = |n: i64| st.github.iter().filter(|d| d.0 > today.add(-n) && d.0 <= today).map(|d| d.2 as u64).sum::<u64>();
    let row = a.cut_top(56.0).columns(4, 8.0);
    let days = |n| plural(n, "day", "days");
    for (r, (l, v)) in row.into_iter().zip([(tr("Today").into(), sum(1)), (days(7), sum(7)), (days(30), sum(30)), (tr("Streak").into(), streak(st, today))]) {
        ui.card(r);
        ui.text(&v.to_string(), rect(r.x + 11.0, r.y + 7.0, r.w - 14.0, 24.0), 18.0, 600, c.text);
        ui.text(&l, rect(r.x + 11.0, r.y + 31.0, r.w - 14.0, 16.0), 11.5, 400, c.dim);
    }
    a.cut_top(12.0);
    let weeks = 24;
    let first = today.week_start(st.first_day()).add(-(weeks - 1) * 7);
    let cell = (a.w + 3.0) / weeks as f32;
    for d in &st.github {
        let n = d.0.days() - first.days();
        if n >= 0 && d.0 <= today {
            ui.p.fill(rect(a.x + (n / 7) as f32 * cell, a.y + (n % 7) as f32 * cell, cell - 3.0, cell - 3.0), 3.4, level_color(&c, d.1));
        }
    }
    let area = rect(a.x, a.y, a.w, 7.0 * cell);
    ui.spot(area, tr("Open profile"), 6.0, profile).glow = None;
}
fn streak(st: &State, today: Date) -> u64 {
    let n = |d: Date| st.github.iter().find(|x| x.0 == d).map_or(0, |x| x.2);
    // Today does not break the streak until it is over.
    let start = if n(today) > 0 { 0 } else { 1 };
    (start..400i64).take_while(|i| n(today.add(-i)) > 0).count() as u64
}

const LIFE_COUNTER_ROW: f32 = 58.0;
const LIFE_TOGGLE_ROW: f32 = 44.0;
const LIFE_TOGGLE_GAP: f32 = 8.0;
const LIFE_HISTORY_H: f32 = 108.0;
const LIFE_SEC: f32 = 24.0;
const LIFE_CARD_PAD: f32 = 12.0;
const LIFE_PROJECT_ROW: f32 = 54.0;
const LIFE_TASK_ROW: f32 = 38.0;
const LIFE_TASK_ROW_META: f32 = 52.0;
const LIFE_FOLLOWUP_ROW: f32 = 58.0;
const LIFE_PREVIEW_ROW: f32 = 34.0;

fn life_task_has_meta(t: &LifeTask) -> bool {
    t.project.is_some() || t.due.is_some() || (!t.source.is_empty() && !t.done)
}

fn life_task_height(t: &LifeTask) -> f32 {
    if life_task_has_meta(t) {
        LIFE_TASK_ROW_META
    } else {
        LIFE_TASK_ROW
    }
}

fn life_short_due(due: &str, today: Date) -> String {
    let Some(d) = Date::parse(due) else {
        return due.to_string();
    };
    let diff = d.days() - today.days();
    match diff {
        0 => tr("Today").to_string(),
        1 => tr("Tomorrow").to_string(),
        -1 => tr("Yesterday").to_string(),
        _ => format!("{} {}", weekday_short(d.weekday()).trim_end_matches('.'), d.d),
    }
}

fn life_habit_glyph(icon: &str) -> char {
    match icon {
        "water" => g::DROP,
        "meal" => g::CAFE,
        "meds" => g::HEART,
        "vitamins" => g::STAR,
        "workout" => g::BOLT,
        "outside" => g::SUN,
        "walk" => g::WALK,
        _ => g::LEAF,
    }
}

fn life_habit_label(h: &HabitDef) -> &str {
    match h.id.as_str() {
        "water" if h.name == "Water" => tr("Water"),
        "meals" if h.name == "Meals" => tr("Meals"),
        "meds" if h.name == "Meds" => tr("Meds"),
        "vitamins" if h.name == "Vitamins" => tr("Vitamins"),
        "workout" if h.name == "Workout" => tr("Workout"),
        "outside" if h.name == "Go outside" => tr("Go outside"),
        "walk" if h.name == "Go for a walk" => tr("Go for a walk"),
        _ => &h.name,
    }
}

fn life_up_next_count(st: &State) -> usize {
    let today = st.today();
    let due = st.life.sorted_followups(today).into_iter().filter(|f| matches!(f.due_state(today), DueState::Overdue | DueState::Today)).count();
    let open_tasks = st.life.sorted_tasks().into_iter().filter(|t| !t.done).count();
    let active_proj = st.life.projects.iter().filter(|p| p.status != ProjectStatus::Done).count();
    let mut n = 0;
    if due > 0 {
        n += 1;
    }
    n += open_tasks.min(2);
    if n < 3 && active_proj > 0 {
        n += active_proj.min(3 - n);
    }
    n.min(3)
}

fn life_visible_projects(st: &State) -> Vec<&Project> {
    st.life.projects.iter().filter(|p| st.life_show_closed || p.status != ProjectStatus::Done || st.life_project_transition(&p.id).is_some()).collect()
}

fn life_project_row_height(st: &State, p: &Project) -> f32 {
    match st.life_project_transition(&p.id) {
        Some((_, scale)) => LIFE_PROJECT_ROW * scale,
        None => LIFE_PROJECT_ROW,
    }
}

fn life_body_height(st: &State) -> f32 {
    match st.life_tab {
        LifeTab::Today => {
            let counters = st.life.enabled_habits().filter(|h| h.is_counter()).count();
            let toggles = st.life.enabled_habits().filter(|h| !h.is_counter()).count();
            let mut h = 0.0;
            if counters > 0 {
                h += 20.0 + counters as f32 * LIFE_COUNTER_ROW - 10.0 + 10.0;
            }
            if toggles > 0 {
                let rows = toggles.div_ceil(2);
                h += rows as f32 * LIFE_TOGGLE_ROW + rows.saturating_sub(1) as f32 * LIFE_TOGGLE_GAP + 10.0;
            }
            h += LIFE_HISTORY_H;
            let preview = life_up_next_count(st);
            if preview > 0 {
                h += 10.0 + LIFE_SEC + LIFE_CARD_PAD + preview as f32 * LIFE_PREVIEW_ROW;
            }
            h
        }
        LifeTab::Tasks => {
            let projects = life_visible_projects(st);
            let tasks = st.life.sorted_tasks();
            let mut h = 0.0;
            if projects.is_empty() && st.life.projects.is_empty() {
                h += LIFE_SEC + 48.0 + 10.0;
            } else if projects.is_empty() {
                h += LIFE_SEC + LIFE_CARD_PAD + LIFE_PROJECT_ROW + 10.0;
            } else {
                let proj_h: f32 = projects.iter().map(|p| life_project_row_height(st, p)).sum();
                h += LIFE_SEC + LIFE_CARD_PAD + proj_h + 10.0;
            }
            if tasks.is_empty() {
                h += LIFE_SEC + 96.0;
            } else {
                let rows_h: f32 = tasks.iter().map(|t| life_task_height(t)).sum();
                h += LIFE_SEC + LIFE_CARD_PAD + rows_h;
            }
            h
        }
        LifeTab::FollowUps => {
            let list = st.life.sorted_followups(st.today());
            if list.is_empty() {
                170.0
            } else {
                LIFE_SEC + LIFE_CARD_PAD + list.len() as f32 * LIFE_FOLLOWUP_ROW
            }
        }
    }
}

fn life_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let day = today.add(st.life_day);
    let score = st.life.day_score(day);
    let streak = st.life.streak(today);
    let all_done = score.total > 0 && score.done >= score.total;

    let sub_text = if st.life_day < 0 {
        let label = if st.life_day == -1 { tr("Yesterday").to_string() } else { capital(weekday(day.weekday())) };
        format!("{label} · {}", percent(score.ratio))
    } else if all_done {
        if streak > 0 {
            format!("{} · {}", tr("All done for today"), tr("{}d streak").replace("{}", &streak.to_string()))
        } else {
            tr("All done for today").to_string()
        }
    } else if streak > 0 {
        format!("{} · {}", percent(score.ratio), tr("{}d streak").replace("{}", &streak.to_string()))
    } else {
        format!("{}/{} · {}", score.done, score.total, percent(score.ratio))
    };
    let sub_col = if all_done {
        c.good
    } else if st.life_day < 0 || streak > 0 {
        c.accent
    } else {
        c.dim
    };

    let on_desktop = st.desktop.contains(&Island::Life);
    let bell_btn = rect(a.right() - 90.0, a.y - 3.0, 30.0, 30.0);
    let gear_btn = rect(a.right() - 58.0, a.y - 3.0, 30.0, 30.0);
    let desk_btn = rect(a.right() - 26.0, a.y - 3.0, 30.0, 30.0);
    let mut h = a.cut_top(24.0);
    a.cut_top(6.0);
    h.cut_right(96.0);
    let tw = ui.p.measure(tr("Life Status"), 15.0, 600) + 9.0;
    ui.text(tr("Life Status"), h.cut_left(tw), 15.0, 600, c.text);
    ui.text(&sub_text, rect(h.x, h.y + 1.0, h.w, h.h), 12.5, 400, sub_col);

    let rem_on = st.cfg.life.reminders;
    let rem_label = if rem_on { tr("Mute reminders") } else { tr("Unmute reminders") };
    if rem_on {
        ui.p.fill(bell_btn, bell_btn.h / 2.0, c.accent.alpha(0.18));
        ui.p.icon(g::BELL, bell_btn, 14.0, c.accent);
    } else {
        ui.p.icon(g::BELL_OFF, bell_btn, 14.0, c.dim);
    }
    let bs = ui.spot(bell_btn, rem_label, bell_btn.h / 2.0, Act::Set(std::rc::Rc::new(|cfg| cfg.life.reminders ^= true)));
    bs.role = Role::Toggle(rem_on);
    bs.tip = Some(rem_label.into());
    ui.icon_button(gear_btn, g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Islands)));
    if on_desktop {
        let s = ui.icon_button(desk_btn, g::CLOSE, tr("Hide from desktop"), Act::Set(std::rc::Rc::new(|cfg| cfg.life.desktop = false)));
        s.tip = Some(tr("Hide from desktop").into());
    } else {
        let s = ui.icon_button(desk_btn, g::PIN, tr("Show on desktop"), Act::ShowLifeDesktop);
        s.tip = Some(tr("Show on desktop").into());
    }

    let open_tasks = st.life.open_tasks();
    let open_followups = st.life.open_followups();
    let tab_items = [
        (if all_done { tr("Today").to_string() } else { format!("{}  {}/{}", tr("Today"), score.done, score.total) }, st.life_tab == LifeTab::Today, Act::LifeTab(LifeTab::Today)),
        (if open_tasks > 0 { format!("{}  {open_tasks}", tr("Tasks")) } else { tr("Tasks").to_string() }, st.life_tab == LifeTab::Tasks, Act::LifeTab(LifeTab::Tasks)),
        (if open_followups > 0 { format!("{}  {open_followups}", tr("Follow-ups")) } else { tr("Follow-ups").to_string() }, st.life_tab == LifeTab::FollowUps, Act::LifeTab(LifeTab::FollowUps)),
    ];
    ui.segments(a.cut_top(36.0), &tab_items);
    a.cut_top(10.0);

    match st.life_tab {
        LifeTab::Today => {}
        LifeTab::Tasks => {
            let foot = a.cut_bottom(36.0);
            a.cut_bottom(8.0);
            ui.field(foot, Field::LifeTask, tr("Add task, p: project, or !urgent"), Some(g::ADD), 13.0);
        }
        LifeTab::FollowUps => {
            let foot = a.cut_bottom(36.0);
            a.cut_bottom(8.0);
            ui.field(foot, Field::LifeFollowUp, tr("Add follow-up: Who - topic (email)"), Some(g::ADD), 13.0);
        }
    }

    ui.out.body = Some((a, life_body_height(st)));
}

fn life_body(ui: &mut Ui, mut a: Rect) {
    match ui.st.life_tab {
        LifeTab::Today => life_today_body(ui, &mut a),
        LifeTab::Tasks => life_tasks_body(ui, &mut a),
        LifeTab::FollowUps => life_followups_body(ui, &mut a),
    }
}

fn life_today_body(ui: &mut Ui, a: &mut Rect) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let day = today.add(st.life_day);
    let counters: Vec<&HabitDef> = st.life.enabled_habits().filter(|h| h.is_counter()).collect();
    let toggles: Vec<&HabitDef> = st.life.enabled_habits().filter(|h| !h.is_counter()).collect();

    if !counters.is_empty() {
        let card_h = 20.0 + counters.len() as f32 * LIFE_COUNTER_ROW - 10.0;
        let card = a.cut_top(card_h);
        a.cut_top(10.0);
        ui.card(card);
        let mut inner = card.inset(14.0, 10.0);
        for (idx, h) in counters.iter().enumerate() {
            if idx > 0 {
                inner.cut_top(10.0);
            }
            let mut block = inner.cut_top(LIFE_COUNTER_ROW - 10.0);
            let count = st.life.count(day, &h.id);
            let target = h.target.max(1);
            let done = count >= target;
            let fill_col = if done { c.good } else { c.accent };

            let mut top = block.cut_top(26.0);
            let plus = top.cut_right(44.0);
            top.cut_right(6.0);
            let minus = top.cut_right(26.0);
            top.cut_right(8.0);

            let add_label = if h.id == "water" {
                tr("Add glass")
            } else if h.id == "meals" {
                tr("Add meal")
            } else {
                life_habit_label(h)
            };
            let sub_label = if h.id == "water" {
                tr("Remove glass")
            } else if h.id == "meals" {
                tr("Remove meal")
            } else {
                life_habit_label(h)
            };
            let plus_btn = ui.button(plus, None, "+1", if done { Kind::Normal } else { Kind::Primary }, Act::LifeStep { id: h.id.clone(), delta: 1 });
            plus_btn.label = add_label.into();
            if count > 0 {
                ui.icon_button(minus.center(24.0, 24.0), g::MINUS, sub_label, Act::LifeStep { id: h.id.clone(), delta: -1 });
            } else {
                ui.p.icon(g::MINUS, minus.center(24.0, 24.0), 12.0, c.faint.alpha(0.45));
            }

            let icon_box = top.cut_left(22.0);
            ui.p.icon(life_habit_glyph(&h.icon), icon_box, 14.5, fill_col);
            top.cut_left(7.0);
            let title = life_habit_label(h);
            let tw = ui.p.measure(title, 13.5, 600) + 8.0;
            ui.text(title, top.cut_left(tw), 13.5, 600, c.text);
            let stat = if h.id == "water" {
                format!("{count}/{target} {}", plural(target as u64, "glass", "glasses").split_once(' ').map_or(h.unit.as_str(), |x| x.1))
            } else if h.id == "meals" {
                format!("{count}/{target} {}", plural(target as u64, "meal", "meals").split_once(' ').map_or(h.unit.as_str(), |x| x.1))
            } else if !h.unit.is_empty() {
                format!("{count}/{target} {}", h.unit)
            } else {
                format!("{count}/{target}")
            };
            ui.text(&stat, top, 12.0, 400, if done { c.good } else { c.dim });

            block.cut_top(8.0);
            let bar = block.cut_top(12.0);
            let segs = (target as usize).clamp(1, 12);
            let gap = if segs > 6 { 4.0 } else { 6.0 };
            for (i, seg) in bar.columns(segs, gap).into_iter().enumerate() {
                let filled = if target as usize <= segs {
                    (i as u16) < count
                } else {
                    let frac = (i as f32 + 1.0) / segs as f32;
                    (count as f32 / target as f32) >= frac
                };
                let pill = rect(seg.x, seg.y + 1.0, seg.w, 10.0);
                ui.p.fill(pill, 5.0, if filled { fill_col } else { c.track });
            }
            let s = ui.spot(bar, add_label, 6.0, Act::LifeStep { id: h.id.clone(), delta: 1 });
            s.glow = None;
        }
    }

    if !toggles.is_empty() {
        for (row_idx, chunk) in toggles.chunks(2).enumerate() {
            if row_idx > 0 {
                a.cut_top(LIFE_TOGGLE_GAP);
            }
            let row = a.cut_top(LIFE_TOGGLE_ROW);
            let cols = row.columns(2, 8.0);
            for (col_idx, h) in chunk.iter().enumerate() {
                let r = if chunk.len() == 1 { row } else { cols[col_idx] };
                let done = st.life.count(day, &h.id) >= h.target.max(1);
                let h_streak = st.life.habit_streak(today, &h.id);
                if done {
                    ui.p.fill(r, 14.0, c.good.alpha(0.16));
                    ui.p.stroke(r, 14.0, 1.0, c.good.alpha(0.45));
                } else {
                    ui.card(r);
                }
                let label = life_habit_label(h);
                let s = ui.spot(r, label, 14.0, Act::LifeToggleHabit(h.id.clone()));
                s.role = Role::Toggle(done);
                let mut q = r.inset(11.0, 0.0);
                let badge = q.cut_left(26.0).center(26.0, 26.0);
                ui.p.fill(badge, 9.0, if done { c.good } else { c.track });
                ui.p.icon(if done { g::CHECK } else { life_habit_glyph(&h.icon) }, badge, if done { 12.0 } else { 13.0 }, if done { c.on_accent } else { c.dim });
                q.cut_left(9.0);
                if h_streak >= 2 {
                    let stxt = format!("{h_streak}d");
                    let sw = ui.p.measure(&stxt, 11.0, 600) + 6.0;
                    ui.right(&stxt, q.cut_right(sw), 11.0, 600, if done { c.good } else { c.faint });
                }
                ui.text(label, q, 13.0, if done { 600 } else { 400 }, if done { c.text } else { c.dim });
            }
        }
        a.cut_top(10.0);
    }

    // 7-Day History & Streak Card.
    let hist_card = a.cut_top(LIFE_HISTORY_H);
    ui.card(hist_card);
    let mut hq = hist_card.inset(14.0, 10.0);
    let mut head = hq.cut_top(20.0);
    let streak = st.life.streak(today);
    let right_txt = if streak > 0 { tr("{}d streak").replace("{}", &streak.to_string()) } else { percent(st.life.day_score(day).ratio) };
    let rw = ui.p.measure(&right_txt, 12.0, 600) + 4.0;
    ui.right(&right_txt, head.cut_right(rw), 12.0, 600, if streak > 0 { c.accent } else { c.dim });
    ui.text(tr("7-day streak"), head, 12.0, 600, c.dim);
    hq.cut_top(6.0);

    let history = st.life.history(today, 7);
    for ((d, sc), col) in history.into_iter().zip(hq.columns(7, 8.0)) {
        let selected = d == day;
        let offset = d.days() - today.days();
        let bar = rect(col.x + 6.0, col.y, col.w - 12.0, (col.h - 20.0).max(20.0));
        ui.plate(bar, 6.0, c.track);
        if sc.ratio > 0.0 {
            let fh = (bar.h * sc.ratio).max(6.0);
            let fill = rect(bar.x, bar.bottom() - fh, bar.w, fh);
            let base = if sc.ratio >= 0.999 {
                c.good
            } else if sc.ratio >= smooth_core::life::STREAK_THRESHOLD {
                c.accent
            } else {
                c.accent.alpha(0.55)
            };
            ui.p.fill(fill, 6.0, if selected { base } else { base.alpha(0.75) });
        }
        if selected {
            ui.p.stroke(bar.inset(-1.5, -1.5), 7.5, 1.5, c.accent);
        }
        ui.center(
            weekday_short(d.weekday()).trim_end_matches('.'),
            rect(col.x - 4.0, col.bottom() - 16.0, col.w + 8.0, 15.0),
            11.0,
            if selected { 600 } else { 400 },
            if selected { c.text } else { c.faint },
        );
        let tip = format!("{} · {} ({}/{})", capital(weekday(d.weekday())), percent(sc.ratio), sc.done, sc.total);
        let s = ui.spot(col, &tip, 8.0, Act::LifeDay(offset));
        s.role = Role::Radio(selected);
        s.tip = Some(tip);
    }

    // Compact "Up next" strip if there are due follow-ups, open tasks, or active projects.
    let preview_count = life_up_next_count(st);
    if preview_count > 0 {
        a.cut_top(10.0);
        ui.text(tr("Up next"), a.cut_top(LIFE_SEC).inset(4.0, 0.0), 12.0, 600, c.dim);
        let card = a.cut_top(LIFE_CARD_PAD + preview_count as f32 * LIFE_PREVIEW_ROW);
        ui.card(card);
        let mut inner = card.inset(8.0, LIFE_CARD_PAD / 2.0);
        let mut shown = 0usize;

        if let Some(f) = st.life.sorted_followups(today).into_iter().find(|f| matches!(f.due_state(today), DueState::Overdue | DueState::Today)) {
            let mut r = inner.cut_top(LIFE_PREVIEW_ROW);
            ui.spot(r, &f.who, 9.0, Act::LifeTab(LifeTab::FollowUps));
            r = r.inset(6.0, 0.0);
            let col = if f.due_state(today) == DueState::Overdue { c.bad } else { c.warn };
            ui.p.icon(g::MAIL, r.cut_left(18.0), 13.0, col);
            r.cut_left(8.0);
            let tag = if f.due_state(today) == DueState::Overdue { tr("Overdue") } else { tr("Due today") };
            let tw = ui.p.measure(tag, 11.0, 600) + 8.0;
            ui.right(tag, r.cut_right(tw), 11.0, 600, col);
            let text = if f.subject.is_empty() { f.who.clone() } else { format!("{} · {}", f.who, f.subject) };
            ui.text(&text, r, 12.5, 500, c.text);
            shown += 1;
        }
        for t in st.life.sorted_tasks().into_iter().filter(|t| !t.done).take(2) {
            if shown >= 3 {
                break;
            }
            let mut r = inner.cut_top(LIFE_PREVIEW_ROW);
            ui.spot(r, &t.text, 9.0, Act::LifeToggleTask(t.id.clone()));
            r = r.inset(6.0, 0.0);
            let box_r = r.cut_left(18.0).center(15.0, 15.0);
            ui.p.stroke(box_r, 5.0, 1.5, if t.priority == Priority::High { c.warn } else { c.faint });
            r.cut_left(8.0);
            if let Some(p) = &t.project {
                let tag = format!("#{p}");
                let pw = ui.p.measure(&tag, 11.0, 400) + 8.0;
                ui.right(&tag, r.cut_right(pw), 11.0, 400, c.faint);
            }
            ui.text(&t.text, r, 12.5, 400, c.text);
            shown += 1;
        }
        for p in st.life.projects.iter().filter(|p| p.status != ProjectStatus::Done) {
            if shown >= 3 {
                break;
            }
            let mut r = inner.cut_top(LIFE_PREVIEW_ROW);
            ui.spot(r, &p.name, 9.0, Act::LifeTab(LifeTab::Tasks));
            r = r.inset(6.0, 0.0);
            ui.p.icon(g::FOLDER, r.cut_left(18.0), 13.0, c.accent);
            r.cut_left(8.0);
            let (done_n, total_n) = st.life.project_tasks(&p.id);
            if total_n > 0 {
                let stat = format!("{done_n}/{total_n}");
                let sw = ui.p.measure(&stat, 11.5, 600) + 6.0;
                ui.right(&stat, r.cut_right(sw), 11.5, 600, c.dim);
            }
            ui.text(&p.name, r, 12.5, 500, c.text);
            shown += 1;
        }
    }
}

fn life_tasks_body(ui: &mut Ui, a: &mut Rect) {
    let (st, c) = (ui.st, ui.c);
    let projects = life_visible_projects(st);
    let has_closed = st.life.projects.iter().any(|p| p.status == ProjectStatus::Done);

    // Projects header.
    let mut ph = a.cut_top(LIFE_SEC);
    if has_closed {
        let lbl = if st.life_show_closed { tr("Hide closed") } else { tr("Show closed") };
        let w = ui.p.measure(lbl, 11.5, 600) + 12.0;
        let btn = ph.cut_right(w);
        ui.right(lbl, btn, 11.5, 600, c.accent);
        ui.spot(btn, lbl, 6.0, Act::LifeShowClosedProjects);
    }
    ui.text(tr("Active projects"), ph.inset(4.0, 0.0), 12.0, 600, c.dim);

    if projects.is_empty() && st.life.projects.is_empty() {
        let r = a.cut_top(48.0);
        a.cut_top(10.0);
        ui.card(r);
        ui.center(tr("Type p: Project name below or sync via CLI"), r.inset(12.0, 0.0), 12.0, 400, c.faint);
    } else if projects.is_empty() {
        let r = a.cut_top(LIFE_CARD_PAD + LIFE_PROJECT_ROW);
        a.cut_top(10.0);
        ui.card(r);
        ui.center(tr("No active projects"), r, 12.5, 400, c.faint);
    } else {
        let rows_h: f32 = projects.iter().map(|p| life_project_row_height(st, p)).sum();
        let card = a.cut_top(LIFE_CARD_PAD + rows_h);
        a.cut_top(10.0);
        ui.card(card);
        let mut inner = card.inset(8.0, LIFE_CARD_PAD / 2.0);
        for p in projects {
            let trans = st.life_project_transition(&p.id);
            let (opacity, scale) = trans.unwrap_or((1.0, 1.0));
            let rh = LIFE_PROJECT_ROW * scale;
            let mut row = inner.cut_top(rh);
            if opacity <= 0.02 || rh < 14.0 {
                continue;
            }
            let fade = |col: smooth_core::color::Color| col.alpha(col.a * opacity);
            let done = p.status == ProjectStatus::Done;
            if trans.is_some() {
                ui.p.fill(row.inset(2.0, 2.0), 10.0, c.good.alpha(0.11 * opacity));
            }
            let del = row.cut_right(28.0).center(24.0, 24.0);
            if opacity > 0.5 {
                ui.icon_button(del, g::CLOSE, tr("Delete"), Act::LifeDeleteProject(p.id.clone()));
            }
            if let Some((uri, kind)) = p.link_target() {
                let open = row.cut_right(28.0).center(24.0, 24.0);
                if opacity > 0.5 {
                    let (glyph, label) = match kind {
                        LinkKind::Web => (g::GLOBE, tr("Open link")),
                        LinkKind::Editor => (g::CODE, tr("Open link")),
                        LinkKind::Folder => (g::FOLDER, tr("Open folder")),
                        LinkKind::App => (g::LINK, tr("Open link")),
                    };
                    let s = ui.icon_button(open, glyph, label, Act::Url(uri.to_string()));
                    s.tip = Some(uri.to_string());
                }
            }
            if let Some(tid) = &p.t3_thread_id {
                let open = row.cut_right(28.0).center(24.0, 24.0);
                if opacity > 0.5 {
                    ui.icon_button(open, g::WINDOW, tr("Open T3 thread"), Act::Agent(tid.clone()));
                }
            }

            if opacity > 0.5 {
                let action_lbl = if done { tr("Reopen project") } else { tr("Close project") };
                let s = ui.spot(row, &format!("{action_lbl}: {}", p.name), 10.0, Act::LifeToggleProject(p.id.clone()));
                s.role = Role::Toggle(done);
            }

            let mut q = row.inset(6.0, 6.0);
            let chk = q.cut_left(22.0).center(18.0, 18.0);
            if done {
                ui.p.fill(chk, 9.0, fade(c.good));
                ui.p.icon(g::CHECK, chk, 11.0, fade(c.on_accent));
            } else {
                ui.p.stroke(chk, 9.0, 1.6, fade(c.accent));
            }
            q.cut_left(9.0);

            let mut top = q.cut_top(20.0);
            if trans.is_some() {
                let lbl = tr("Completed");
                let bw = ui.p.measure(lbl, 10.5, 600) + 12.0;
                let pill = top.cut_right(bw).center(bw - 2.0, 17.0);
                ui.p.fill(pill, 8.5, c.good.alpha(0.16 * opacity));
                ui.center(lbl, pill, 10.5, 600, fade(c.good));
                top.cut_right(4.0);
            } else {
                let (done_n, total_n) = st.life.project_tasks(&p.id);
                if total_n > 0 {
                    let stat = format!("{done_n}/{total_n}");
                    let sw = ui.p.measure(&stat, 11.5, 600) + 8.0;
                    ui.right(&stat, top.cut_right(sw), 11.5, 600, fade(if done_n == total_n { c.good } else { c.dim }));
                }
            }
            ui.text(&p.name, top, 13.0, if done { 400 } else { 600 }, fade(if done { c.faint } else { c.text }));
            let sub = if !p.next_step.is_empty() {
                p.next_step.clone()
            } else if done {
                tr("Completed").to_string()
            } else {
                format!("#{}", p.id)
            };
            ui.text(&sub, q, 11.5, 400, fade(if done { c.faint } else { c.dim }));
        }
    }

    // Tasks header.
    let tasks = st.life.sorted_tasks();
    let has_done = tasks.iter().any(|t| t.done);
    let mut th = a.cut_top(LIFE_SEC);
    if has_done {
        let lbl = tr("Clear done");
        let w = ui.p.measure(lbl, 11.5, 600) + 12.0;
        let btn = th.cut_right(w);
        ui.right(lbl, btn, 11.5, 600, c.dim);
        ui.spot(btn, lbl, 6.0, Act::LifeClearDoneTasks);
    }
    ui.text(tr("Open tasks"), th.inset(4.0, 0.0), 12.0, 600, c.dim);

    if tasks.is_empty() {
        let r = a.cut_top(96.0);
        ui.card(r);
        ui.empty(r, g::TODO, tr("No open tasks"), tr("Add one below or sync tasks via CLI or an agent"));
        return;
    }

    let rows_h: f32 = tasks.iter().map(|t| life_task_height(t)).sum();
    let card = a.cut_top(LIFE_CARD_PAD + rows_h);
    ui.card(card);
    let mut inner = card.inset(8.0, LIFE_CARD_PAD / 2.0);
    for t in tasks {
        let rh = life_task_height(t);
        life_task_row(ui, inner.cut_top(rh), t);
    }
}

fn life_task_row(ui: &mut Ui, mut row: Rect, t: &LifeTask) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let has_meta = life_task_has_meta(t);
    let del = row.cut_right(28.0).center(24.0, 24.0);
    ui.icon_button(del, g::CLOSE, tr("Delete"), Act::LifeDeleteTask(t.id.clone()));

    let s = ui.spot(row, &t.text, 10.0, Act::LifeToggleTask(t.id.clone()));
    s.role = Role::Toggle(t.done);
    let mut q = row.inset(6.0, if has_meta { 6.0 } else { 0.0 });
    let chk_col = q.cut_left(20.0);
    let chk = if has_meta { rect(chk_col.x + 1.5, chk_col.y + 2.0, 17.0, 17.0) } else { chk_col.center(17.0, 17.0) };
    if t.done {
        ui.p.fill(chk, 5.5, c.accent);
        ui.p.icon(g::CHECK, chk, 10.5, c.on_accent);
    } else {
        ui.p.stroke(chk, 5.5, 1.6, if t.priority == Priority::High { c.warn } else { c.faint });
    }
    q.cut_left(9.0);

    if !has_meta {
        ui.text(&t.text, q, 13.0, if t.priority == Priority::High && !t.done { 600 } else { 400 }, if t.done { c.faint } else { c.text });
        return;
    }

    ui.text(&t.text, q.cut_top(20.0), 13.0, if t.priority == Priority::High && !t.done { 600 } else { 400 }, if t.done { c.faint } else { c.text });
    q.cut_top(2.0);
    let mut meta = q;
    if let Some(proj) = &t.project {
        let label = st.life.projects.iter().find(|p| p.id.eq_ignore_ascii_case(proj)).map_or_else(|| format!("#{proj}"), |p| p.name.clone());
        let pw = ui.p.measure(&label, 10.5, 600).min(140.0) + 12.0;
        let pill = meta.cut_left(pw).center(pw, 16.0);
        ui.p.fill(pill, 8.0, c.accent.alpha(0.14));
        ui.center(&label, pill, 10.5, 600, c.accent);
        meta.cut_left(6.0);
    }
    if let Some(due) = &t.due {
        let dtxt = life_short_due(due, today);
        let dw = ui.p.measure(&dtxt, 11.0, 600) + 4.0;
        let dcol = match Date::parse(due) {
            Some(d) if !t.done && d < today => c.bad,
            Some(d) if !t.done && d == today => c.warn,
            _ => c.faint,
        };
        ui.text(&dtxt, meta.cut_left(dw), 11.0, 600, dcol);
        meta.cut_left(6.0);
    }
    if !t.source.is_empty() && !t.done {
        let bw = ui.p.measure(&t.source, 10.0, 600) + 10.0;
        let pill = meta.cut_left(bw).center(bw, 16.0);
        ui.p.fill(pill, 8.0, c.track);
        ui.center(&t.source, pill, 10.0, 600, c.dim);
    }
}

fn life_followups_body(ui: &mut Ui, a: &mut Rect) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let list = st.life.sorted_followups(today);
    if list.is_empty() {
        ui.empty(a.cut_top(170.0), g::MAIL, tr("No follow-ups waiting"), tr("Add an email or person to follow up with"));
        return;
    }

    let has_done = list.iter().any(|f| f.done);
    let mut head = a.cut_top(LIFE_SEC);
    if has_done {
        let lbl = tr("Clear done");
        let w = ui.p.measure(lbl, 11.5, 600) + 12.0;
        let btn = head.cut_right(w);
        ui.right(lbl, btn, 11.5, 600, c.dim);
        ui.spot(btn, lbl, 6.0, Act::LifeClearDoneFollowUps);
    }
    ui.text(tr("Follow-ups"), head.inset(4.0, 0.0), 12.0, 600, c.dim);

    let card = a.cut_top(LIFE_CARD_PAD + list.len() as f32 * LIFE_FOLLOWUP_ROW);
    ui.card(card);
    let mut inner = card.inset(8.0, LIFE_CARD_PAD / 2.0);
    for f in list {
        life_followup_row(ui, inner.cut_top(LIFE_FOLLOWUP_ROW), f, today);
    }
}

fn life_followup_row(ui: &mut Ui, mut row: Rect, f: &FollowUp, today: Date) {
    let c = ui.c;
    let del = row.cut_right(26.0).center(24.0, 24.0);
    ui.icon_button(del, g::CLOSE, tr("Delete"), Act::LifeDeleteFollowUp(f.id.clone()));
    if !f.done {
        let snooze = row.cut_right(26.0).center(24.0, 24.0);
        let s = ui.icon_button(snooze, g::CLOCK, tr("Snooze 1 day"), Act::LifeSnoozeFollowUp(f.id.clone()));
        s.tip = Some(tr("Snooze 1 day").into());
    }
    if let Some(uri) = f.contact_uri() {
        let open = row.cut_right(26.0).center(24.0, 24.0);
        let glyph = if uri.starts_with("mailto:") { g::MAIL } else { g::LINK };
        let s = ui.icon_button(open, glyph, tr("Open email or link"), Act::Url(uri));
        s.tip = Some(f.contact.clone());
    }

    let s = ui.spot(row, &f.who, 10.0, Act::LifeToggleFollowUp(f.id.clone()));
    s.role = Role::Toggle(f.done);

    let mut q = row.inset(6.0, 7.0);
    let chk = q.cut_left(20.0).center(17.0, 17.0);
    let state = f.due_state(today);
    if f.done {
        ui.p.fill(chk, 8.5, c.good);
        ui.p.icon(g::CHECK, chk, 10.5, c.on_accent);
    } else {
        let rim = match state {
            DueState::Overdue => c.bad,
            DueState::Today => c.warn,
            _ => c.faint,
        };
        ui.p.stroke(chk, 8.5, 1.6, rim);
    }
    q.cut_left(9.0);

    let mut top = q.cut_top(20.0);
    let badge = match state {
        DueState::Overdue => Some((tr("Overdue").to_string(), c.bad)),
        DueState::Today => Some((tr("Due today").to_string(), c.warn)),
        DueState::Upcoming => f.due.as_deref().map(|d| (life_short_due(d, today), c.dim)),
        DueState::None => None,
    };
    if let Some((btxt, bcol)) = badge {
        let bw = ui.p.measure(&btxt, 10.5, 600) + 12.0;
        let pill = top.cut_right(bw).center(bw - 2.0, 17.0);
        ui.p.fill(pill, 8.5, bcol.alpha(0.16));
        ui.center(&btxt, pill, 10.5, 600, bcol);
        top.cut_right(4.0);
    }
    ui.text(&f.who, top, 13.0, if f.done { 400 } else { 600 }, if f.done { c.faint } else { c.text });
    let sub = if !f.subject.is_empty() {
        f.subject.as_str()
    } else if !f.contact.is_empty() {
        f.contact.as_str()
    } else {
        ""
    };
    ui.text(sub, q, 11.5, 400, if f.done { c.faint } else { c.dim });
}

fn screen(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let day = today.add(st.screen_day);
    let mut h = a.cut_top(34.0);
    a.cut_top(6.0);
    if st.screen_day < 0 {
        ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Next day"), Act::ScreenDay(st.screen_day + 1));
    } else {
        h.cut_right(30.0);
    }
    ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Previous day"), Act::ScreenDay(st.screen_day - 1));
    let name = match st.screen_day {
        0 => tr("Today").to_string(),
        -1 => tr("Yesterday").to_string(),
        _ => st.long_date(day),
    };
    ui.text(tr("Screen time"), h, 15.0, 600, c.text);
    let mut t = a.cut_top(60.0);
    ui.text(&span(st.screen.total(day)), rect(t.x, t.y, t.w, 34.0), 28.0, 600, c.text);
    ui.text(&name, rect(t.x, t.y + 35.0, t.w, 18.0), 12.5, 400, c.dim);
    t = a.cut_top(118.0);
    a.cut_top(8.0);
    let first = day.week_start(st.first_day());
    let week: Vec<_> = (0..7).map(|i| first.add(i)).collect();
    let max = week.iter().map(|d| st.screen.total(*d)).max().unwrap_or(0).max(3600) as f32;
    for (d, r) in week.into_iter().zip(t.columns(7, 8.0)) {
        let v = st.screen.total(d) as f32 / max;
        let bar = rect(r.x + 4.0, r.y, r.w - 8.0, r.h - 24.0);
        ui.plate(bar, 8.0, c.card);
        let q = rect(bar.x, bar.bottom() - (bar.h * v).max(if v > 0.0 { 8.0 } else { 0.0 }), bar.w, (bar.h * v).max(8.0));
        if v > 0.0 {
            ui.p.fill(q, 8.0, if d == day { c.accent } else { c.accent.alpha(0.38) });
        }
        ui.center(
            weekday_short(d.weekday()).trim_end_matches('.'),
            rect(r.x - 4.0, r.bottom() - 19.0, r.w + 8.0, 16.0),
            11.0,
            if d == day { 600 } else { 400 },
            if d == day { c.text } else { c.faint },
        );
        if d <= today {
            ui.spot(r, &pair(weekday(d.weekday()), span(st.screen.total(d))), 9.0, Act::ScreenDay(d.days() - today.days())).role = Role::Radio(d == day);
        }
    }
    let top = st.screen.top(day, 6);
    if top.is_empty() {
        ui.text(tr("Nothing recorded that day"), a.cut_top(38.0), 13.0, 400, c.faint);
    }
    for (id, s) in top {
        let mut r = a.cut_top(38.0);
        ui.picture(&IconRef::App(id.clone()), r.cut_left(26.0).center(24.0, 24.0));
        r.cut_left(10.0);
        ui.right(&span(s), r.cut_right(74.0), 12.5, 600, c.text);
        ui.text(&st.app_name(&id), r, 13.0, 400, c.text);
    }
}

/// A preview represents the whole app. Never guess between two sessions or use the current player as a fallback.
fn preview_player<'a>(st: &'a State, id: &str) -> Option<&'a Player> {
    if !st.cfg.home.media || st.players.is_empty() {
        return None;
    }
    let windows = st.wins.iter().filter_map(|w| Some((st.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
    let mut matches = st.players.iter().filter(|p| smooth_core::tasks::media_owner(&p.app, windows.clone()) == Some(id));
    let p = matches.next()?;
    (matches.next().is_none() && (p.can_prev || p.can_play_pause || p.can_next)).then_some(p)
}

/// All windows of one app, as live pictures.
fn app_windows(ui: &mut Ui, id: &str) {
    let st = ui.st;
    let list = st.windows_on(id, ui.ctx.monitor);
    let mut area = ui.p.area();
    let player = preview_player(st, id);
    if let Some(p) = player {
        let keys = area.cut_bottom(TRANSPORT).offset(0.0, -10.0);
        let cmd = |b| Cmd::Preview(p.key, b);
        let toggle = if p.playing { Button::Pause } else { Button::Play };
        super::home::transport_keys(ui, keys, p.playing, p.can_prev.then(|| cmd(Button::Previous)), p.can_play_pause.then(|| cmd(toggle)), p.can_next.then(|| cmd(Button::Next)));
    }
    let most = abreast(st, ui.ctx);
    let rows = list.len().div_ceil(most).max(1);
    let step = ((area.h - 20.0) / rows as f32).min(176.0);
    for (n, w) in list.iter().enumerate() {
        let r = rect(13.0 + (n % most) as f32 * 236.0, 13.0 + (n / most) as f32 * step, PREVIEW.0, step - 6.0);
        let on = w.hwnd == st.active;
        if on {
            ui.chosen(r, 15.0, 0.18);
        }
        ui.spot(r, &w.title, 15.0, Act::Window(w.hwnd)).role = Role::Radio(on);
        preview(ui, w, r, true, player);
    }
}
/// The name of a window and what it looks like now. `closes`: with a button for that.
fn preview(ui: &mut Ui, w: &Win, r: Rect, closes: bool, player: Option<&Player>) {
    let mut h = rect(r.x + 10.0, r.y + 4.0, r.w - 14.0, 28.0);
    let x = h.cut_right(26.0);
    if closes {
        ui.icon_button(x.center(24.0, 24.0), g::CLOSE, &format!("{} {}", tr("Close"), w.title), Act::CloseWindow(w.hwnd)).tip = None;
    }
    ui.text(&w.title, h, 12.0, 400, ui.c.text);
    let shot = rect(r.x + 8.0, r.y + 34.0, r.w - 16.0, r.h - 42.0);
    if shot.h <= 0.0 {
        return;
    }
    ui.plate(shot, 9.0, ui.c.card);
    if w.minimized {
        if let (Some(p), Some(t), Some(cover)) = (player, &ui.st.track, &ui.st.cover) {
            if shot.h > 24.0 && p.app.eq_ignore_ascii_case(&t.app) {
                let side = (shot.h - 16.0).min(104.0);
                let tint = music_color(ui.st);
                ui.wash(shot, 9.0, tint, 0.08);
                ui.p.image(&cover.1, shot.center(side, side), 10.0, 1.0);
                return;
            }
        }
        // The window manager keeps the last picture of it, which covers this. One that was never open has none.
        if let Some(id) = ui.st.owner.get(&w.hwnd) {
            ui.picture(&IconRef::App(id.clone()), shot.center(40.0, 40.0));
        }
    }
    ui.out.thumbs.push((w.hwnd, shot));
}

pub fn body(ui: &mut Ui, w: &What) {
    let st = ui.st;
    let mut a = ui.p.area();
    if *w == What::Widget(Island::Ai) {
        if st.cfg.ai.grouped {
            for g in groups(st) {
                group(ui, a.cut_top(group_height(&g)), &g);
                a.cut_top(GAP);
            }
            return;
        }
        let all: Vec<_> = plans(st).cloned().collect();
        let now = utc(st);
        for (i, p) in all.iter().enumerate() {
            if i > 0 {
                a.cut_top(GAP);
            }
            plan(ui, a.cut_top(plan_height(p, now)), p);
        }
        return;
    }
    if *w == What::Widget(Island::Life) {
        life_body(ui, a);
        return;
    }
    if *w == What::Widget(Island::Apps) {
        return more_apps(ui);
    }
    if *w != What::Widget(Island::Wallpaper) {
        return;
    }
    for row in st.wallpapers.chunks(3) {
        for (p, r) in row.iter().zip(a.cut_top(88.0).columns(3, 8.0)) {
            let r = rect(r.x, r.y, r.w, r.h - 8.0);
            match st.icon(&format!("wall:{p}")) {
                Some(b) => ui.p.image(&b, r, 12.0, 1.0),
                None => ui.plate(r, 12.0, ui.c.card),
            }
            let name = smooth_platform::util::file_stem(p);
            ui.spot(r, &name, 12.0, Act::Wallpaper(p.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::Easel;
    use smooth_core::feeds::{Day, Sky, Weather};

    #[test]
    fn limits_fit_the_last_warning_and_scroll_only_at_the_screen_edge() {
        let mut st = example();
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let panel = What::Widget(Island::Ai);
        assert_eq!(size(&st, ctx, &panel).1, PAD * 2.0 + 34.0 + 210.0);
        for i in 1..=5 {
            let w = Window { used: 87.0, resets_at: utc(&st) + 4000, length: 7200, ..Default::default() };
            st.accounts.push(Plan { id: i.to_string(), windows: vec![w], spare: 1, ..Default::default() });
            let cards = i as f32 * (26.0 + HEAD + LIMIT + 2.0 * LINE) + (i - 1) as f32 * GAP;
            assert_eq!(plans_height(&st), cards);
            assert_eq!(size(&st, ctx, &panel).1, PAD * 2.0 + 34.0 + cards);
        }
        assert_eq!(size(&st, Ctx { h: 520.0, ..ctx }, &panel).1, 430.0);
        st.cfg.ai.accounts.insert("5".into(), Showing::Hidden);
        assert_eq!(plans(&st).count(), 4);
        assert_eq!(size(&st, ctx, &panel).1, PAD * 2.0 + 34.0 + plans_height(&st));
    }

    #[test]
    fn accounts_of_one_service_share_a_card() {
        let mut st = example();
        st.cfg.ai.grouped = true;
        let plan = |name: &str, maker: &str, n| Plan { id: name.into(), name: name.into(), maker: maker.into(), windows: vec![Window::default(); n], ..Default::default() };
        st.accounts = vec![plan("Claude", "Claude", 3), plan("Codex", "Codex", 2), plan("Claude work", "Claude", 2)];
        assert_eq!(groups(&st).iter().map(|g| (g[0].maker.as_str(), g.len(), named(g))).collect::<Vec<_>>(), [("Claude", 2, true), ("Codex", 1, false)]);
        assert_eq!(plans_height(&st), 2.0 * (26.0 + HEAD) + GAP + 2.0 * LINE + 4.0 * PAIR + NEXT);
    }

    #[test]
    fn the_weather_fits_and_each_day_can_be_chosen() {
        let easel = Easel::new();
        let mut st = example();
        let first = Date::new(2026, 12, 24);
        let day = |i| Day { date: first.add(i), low: -20.0, high: 30.0, sky: Sky::Rain, rain: 100.0, uv: None, sun: None };
        let days: Vec<_> = (0..7).map(day).collect();
        st.weather = Some(Weather { at: (first, 0), temp: 1.0, feels: 1.0, wind: 1.0, humidity: 1.0, sky: Sky::Rain, day: true, air: None, hours: vec![], days });
        for (h, n) in [(1080.0, 7), (540.0, 6), (480.0, 4)] {
            let ctx = Ctx { apps: 10, monitor: 1, w: 960.0, h };
            let (w, tall) = size(&st, ctx, &What::Weather);
            let days: Vec<_> = easel.draw(&st, ctx, (w, tall), |ui| draw(ui, &What::Weather)).spots.into_iter().filter(|s| matches!(s.act, Act::Forecast(_))).collect();
            assert_eq!(days.len(), n, "on {h}");
            assert!(tall <= h - 90.0 && days.iter().all(|d| d.r.bottom() <= tall - PAD + 1.0));
        }
    }

    #[test]
    fn previews_of_windows_leave_the_icons_of_an_upright_bar_free() {
        use smooth_core::config::Edge;
        let mut st = example();
        for hwnd in 10..16 {
            st.owner.insert(hwnd, "Player".into());
            st.wins.push(Win { hwnd, ..st.wins[0].clone() });
        }
        let what = What::Windows("Player".into());
        for (w, cols) in [(1920.0, 4), (1080.0, 4), (900.0, 3), (720.0, 2), (400.0, 1)] {
            let ctx = Ctx { apps: 10, monitor: 1, w, h: 1920.0 };
            for (edge, off) in [(Edge::Left, 12.0), (Edge::Right, w - 12.0 - 38.0)] {
                st.cfg.bar.edge = edge;
                let s = size(&st, ctx, &what);
                assert_eq!(s.0, cols as f32 * 236.0 + 20.0, "on {w}");
                let (icon, r) = (rect(off, 900.0, 38.0, 38.0), crate::layout::above(&st, ctx, rect(off, 900.0, 38.0, 38.0), s, 10.0));
                assert!(r.x >= icon.right() || r.right() <= icon.x, "{edge:?} on {w}: {r:?}");
            }
        }
        st.cfg.bar.edge = Edge::Bottom;
        assert_eq!(size(&st, Ctx { apps: 10, monitor: 1, w: 720.0, h: 1280.0 }, &what).0, 4.0 * 236.0 + 20.0);
    }

    fn example() -> State {
        let mut st = State::new(Default::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.owner.insert(1, "Player".into());
        st.wins.push(Win { hwnd: 1, title: "Other.exe".into(), aumid: "Player.Id".into(), exe: r"C:\Apps\Player.exe".into(), pid: 1, minimized: false, monitor: 1 });
        for (key, app) in [(1, "Other.exe"), (2, "player.EXE")] {
            st.players.push(Player { key, app: app.into(), playing: key == 1, can_play_pause: true, can_prev: false, can_next: false });
        }
        st
    }

    #[test]
    fn shared_executable_does_not_target_another_profile() {
        let mut st = example();
        st.owner.insert(2, "Work".into());
        st.wins.push(Win { hwnd: 2, aumid: "Work.Id".into(), ..st.wins[0].clone() });
        assert!(preview_player(&st, "Player").is_none());
        assert!(preview_player(&st, "Work").is_none());
        st.players[1].app = "Work.Id".into();
        assert!(preview_player(&st, "Player").is_none());
        assert_eq!(preview_player(&st, "Work").unwrap().key, 2);
    }

    #[test]
    fn whole_numbers_have_no_zero_behind_them() {
        assert_eq!([80 << 20, 900 << 20, 3 << 29, 16 << 30].map(bytes), ["80 MB", "900 MB", "1.5 GB", "16 GB"]);
        assert_eq!([0.0, 0.004, 0.06, 0.0999, 0.12].map(share), ["0%", "0.4%", "6%", "10%", "12%"]);
    }

    #[test]
    fn preview_targets_the_owner_even_when_paused() {
        let mut st = example();
        assert_eq!(preview_player(&st, "Player").unwrap().key, 2);
        assert!(preview_player(&st, "Unrelated").is_none());
        for name in ["PLAYER.ID", "player", r"C:\Apps\Player.exe"] {
            st.players[1].app = name.into();
            assert_eq!(preview_player(&st, "Player").unwrap().key, 2);
        }
        st.players.pop();
        assert!(preview_player(&st, "Player").is_none());
    }

    #[test]
    fn preview_has_no_controls_for_ambiguous_disabled_or_read_only_sessions() {
        let mut st = example();
        st.players[0].app = "Player.exe".into();
        assert!(preview_player(&st, "Player").is_none());
        st.players.pop();
        st.cfg.home.media = false;
        assert!(preview_player(&st, "Player").is_none());
        st.cfg.home.media = true;
        st.players[0].can_play_pause = false;
        assert!(preview_player(&st, "Player").is_none());
        st.players[0].can_next = true;
        assert!(preview_player(&st, "Player").is_some());
    }

    #[test]
    fn preview_reserves_one_row_per_app_and_respects_screen_height() {
        let mut st = example();
        let mut ctx = Ctx { w: 1366.0, h: 768.0, monitor: 1, apps: 1 };
        let what = What::Windows("Player".into());
        let height = size(&st, ctx, &what).1;
        st.cfg.home.media = false;
        assert_eq!(height, size(&st, ctx, &what).1 + TRANSPORT);
        st.cfg.home.media = true;
        ctx.h = 300.0;
        assert_eq!(size(&st, ctx, &what).1, 210.0);
    }

    #[test]
    fn life_panel_fits_and_switches_tabs_cleanly() {
        let easel = Easel::new();
        let mut st = example();
        let today = st.today();
        let now = st.now;
        st.life.set_habit(today, "water", 5, now);
        st.life.set_habit(today, "meals", 2, now);
        st.life.toggle_habit(today, "meds", now);
        st.life.add_project("Website Redesign", "Ship responsive header", None, Some("vscode://file/C:/Projects/site".into()), now);
        st.life.add_task("!Finish CLI wrapper #p1", today, now, "agent");
        st.life.add_followup("Alex - invoice check (alex@example.com)", today, now, "");
        let ctx = Ctx { w: 1920.0, h: 1080.0, monitor: 1, apps: 6 };
        let what = What::Widget(Island::Life);
        for tab in [LifeTab::Today, LifeTab::Tasks, LifeTab::FollowUps] {
            st.life_tab = tab;
            let (w, h) = size(&st, ctx, &what);
            assert_eq!(w, 416.0);
            assert!((200.0..=660.0).contains(&h), "{tab:?}: {h}");
            let out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, &what));
            let (body_r, total) = out.body.unwrap();
            assert!((total - life_body_height(&st)).abs() < 0.5);
            let body_out = easel.draw(&st, ctx, (body_r.w, total.max(body_r.h)), |ui| body(ui, &what));
            assert!(!body_out.spots.is_empty(), "{tab:?} has interactive spots");
            if tab == LifeTab::Tasks {
                assert!(body_out.spots.iter().any(|s| matches!(&s.act, Act::Url(u) if u == "vscode://file/C:/Projects/site")));
            }
        }

        // A freshly closed project transitions in-place during the hold window, fades/shrinks, then drops off.
        st.life_tab = LifeTab::Tasks;
        st.life.toggle_project("p1", now);
        st.life_closing_projects.insert("p1".into(), std::time::Instant::now());
        assert_eq!(life_visible_projects(&st).len(), 1);
        assert_eq!(st.life_project_transition("p1"), Some((1.0, 1.0)));

        st.life_closing_projects.insert("p1".into(), std::time::Instant::now() - (LIFE_PROJECT_HOLD + LIFE_PROJECT_FADE / 2));
        let (op, scale) = st.life_project_transition("p1").unwrap();
        assert!(op < 0.5 && scale < 1.0 && scale > 0.0, "mid-fade transition: op={op} scale={scale}");

        st.life_closing_projects.insert("p1".into(), std::time::Instant::now() - (LIFE_PROJECT_DROP + std::time::Duration::from_millis(50)));
        assert_eq!(st.life_project_transition("p1"), None);
        assert!(life_visible_projects(&st).is_empty());
    }

    #[test]
    fn minimized_windows_have_a_picture_too_unless_they_play() {
        use windows::Win32::System::WinRT::*;
        // The compositor wants one on its thread.
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let gfx = smooth_compose::Gfx::new().unwrap();
        let ctx = Ctx { w: 1920.0, h: 1080.0, monitor: 1, apps: 1 };
        let what = What::Windows("Player".into());
        let shown = |st: &State| {
            let (w, h) = size(st, ctx, &what);
            let mut list = vec![];
            gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                p.inner(rect(0.0, 0.0, w, h), |p| {
                    let mut ui = Ui::new(p, st, ctx);
                    draw(&mut ui, &what);
                    list = ui.out.thumbs.iter().map(|t| t.0).collect();
                })
            })
            .unwrap();
            list
        };
        let mut st = example();
        let open = shown(&st);
        st.wins.iter_mut().for_each(|w| w.minimized = true);
        assert!(!open.is_empty());
        assert_eq!(shown(&st), open);
        // The cover of what plays says more than the window did.
        let app = st.wins[0].aumid.clone();
        st.players[1].app = app.clone();
        st.cover = Some((std::sync::Arc::new(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }), smooth_compose::Bitmap::new(1, 1, vec![255; 4]), None));
        st.track = Some(smooth_platform::media::Track {
            app,
            title: "Song".into(),
            artist: String::new(),
            cover: None,
            playing: true,
            position: 0.0,
            duration: 0.0,
            at: std::time::Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: false,
            sources: 1,
            source: None,
        });
        assert!(shown(&st).is_empty());
    }
}
