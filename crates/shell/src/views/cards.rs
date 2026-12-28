//! The cards of the search in the middle of the screen: what a word after a slash shows. They say the same as the panels of
//! the bar, but have the whole width of the box, and leave out what it says already: a name, a way back, a field.
//!
//! A card is painted as one page that scrolls when the screen is too low for it, so `height` has to know how long it gets.
use super::bar::{degrees, level_color, load_color, net_glyph, percent, sky_glyph, utc, volume_glyph};
use super::home::{self, row_height};
use super::{quick, widgets};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::config::{Count, Island};
use smooth_core::date::{countdown, Date};
use smooth_core::i18n::{capital, long_date, month_year, span, tr, weekday_short};
use smooth_core::slash::Word;
use smooth_core::{rect, Rect};
use smooth_platform::power::Mode;

const GAP: f32 = 8.0;
/// A few words above a list.
const HEAD: f32 = 26.0;
/// The line that says how to add something.
const HINT: f32 = 42.0;
const BUTTON: f32 = 36.0;
/// A card that only has something to say.
const NOTE: f32 = 132.0;
const MINUTES: [i64; 5] = [5, 10, 15, 30, 60];
const WEEKS: i64 = 37;

/// As long as `n` parts of `h` below each other, with a gap between them.
fn stack(n: usize, h: f32) -> f32 {
    (n as f32 * (h + GAP) - GAP).max(0.0)
}
fn sides(mut a: Rect, k: f32) -> (Rect, Rect) {
    let left = a.cut_left(((a.w - GAP) * k).round());
    a.cut_left(GAP);
    (left, a)
}

/// What is missing before there can be any weather.
fn no_weather(st: &State) -> Option<&'static str> {
    match (&st.cfg.weather.town, &st.weather) {
        (None, _) => Some(tr("Choose a town for the weather in the settings")),
        (_, None) => Some(tr("Nothing to show yet")),
        _ => None,
    }
}
/// The accounts next to each other, each below the shorter of the two rows: the row, how far down, how long.
fn packed(st: &State) -> (Vec<(usize, f32, f32)>, f32) {
    let mut ends = [0.0f32; 2];
    let mut all: Vec<_> = widgets::plans(st).map(|p| widgets::plan_height(p, utc(st)) - 10.0).collect();
    let single = all.len() == 1;
    if let [a, b] = &mut all[..] {
        // Two next to each other look better with the same length.
        (*a, *b) = (a.max(*b), a.max(*b));
    }
    let at = all.into_iter().map(|h| {
        let k = (!single && ends[1] < ends[0]) as usize;
        let y = ends[k];
        ends[k] += h + GAP;
        (k, y, h)
    });
    let at: Vec<_> = at.collect();
    (at, ends[0].max(ends[1]) - GAP)
}
fn choices(st: &State) -> f32 {
    let mode = if st.mode.is_some() { HEAD + 40.0 + GAP } else { 0.0 };
    (mode + if st.plans.is_empty() { 0.0 } else { HEAD + st.plans.len() as f32 * 42.0 }).max(if st.battery.is_some() { 168.0 } else { 0.0 })
}
/// Networks or devices, two in a row, or a word that there are none.
fn pairs(n: usize) -> f32 {
    if n == 0 {
        NOTE
    } else {
        stack(n.div_ceil(2), 48.0)
    }
}
fn networks(st: &State) -> usize {
    if st.net.wifi == Some(true) && !st.net.blocked {
        st.net.networks.len()
    } else {
        0
    }
}
fn devices(st: &State) -> usize {
    if st.net.bluetooth == Some(true) {
        st.net.devices.len()
    } else {
        0
    }
}
const TRAY: usize = 14;

pub fn height(st: &State, ctx: Ctx, w: &What) -> f32 {
    let volume = if st.sound.devices.is_empty() { 0.0 } else { GAP + 44.0 };
    match w {
        What::Part(Part::Music) => volume + if st.track.is_some() { 148.0 } else { NOTE },
        What::Part(Part::Timer) => GAP + HINT + if st.timer.is_some() { 104.0 } else { 88.0 },
        What::Part(Part::Calendar) => 306.0,
        What::Part(Part::Todo) => GAP + HINT + if st.todos.is_empty() { NOTE } else { st.todos.len() as f32 * row_height(Tab::Todo) + 12.0 },
        What::Part(Part::Notes) if st.notes.is_empty() => NOTE + if st.notes_denied { GAP + BUTTON } else { 0.0 },
        What::Part(Part::Notes) => st.notes.len() as f32 * row_height(Tab::Notes) + 12.0 + GAP + BUTTON,
        What::Weather if no_weather(st).is_some() => NOTE + GAP + BUTTON,
        What::Weather => 96.0 + GAP + 102.0 + GAP + 118.0,
        What::Quick(Quick::Main) => {
            let icons = quick::tray(st).len();
            let tray = if icons > 0 { HEAD + icons.div_ceil(TRAY) as f32 * 42.0 + GAP } else { 0.0 };
            98.0 + GAP + 40.0 + GAP + stack(2, 42.0) + GAP + tray + BUTTON
        }
        What::Quick(Quick::Sound) => 44.0 + GAP + HEAD + (st.sound.devices.len() as f32 * 44.0).max(quick::session_height(st) + 8.0),
        What::Quick(Quick::Wifi) => 58.0 + GAP + if st.wifi_ask.is_some() { 38.0 + GAP } else { 0.0 } + pairs(networks(st)) + GAP + BUTTON,
        What::Quick(Quick::Bluetooth) => 58.0 + GAP + pairs(devices(st)) + GAP + BUTTON,
        What::Quick(Quick::Power) => choices(st) + GAP + BUTTON,
        What::Quick(Quick::Tray) => match quick::tray(st).len() {
            0 => NOTE,
            n => HEAD + n.div_ceil(TRAY) as f32 * 42.0 + GAP + HEAD + stack(n.div_ceil(2), 44.0),
        },
        What::Widget(Island::Ai) => match packed(st).1 {
            h if h <= 0.0 => NOTE + GAP + BUTTON,
            h => HEAD + h,
        },
        What::Widget(Island::Github) if st.cfg.feeds.github.is_empty() || st.github.is_empty() => NOTE + GAP + BUTTON,
        What::Widget(Island::Github) => 58.0 + GAP + 28.0 + 7.0 * week_width(ctx) - 3.0,
        What::Widget(Island::ScreenTime) => widgets::TOP as f32 * 38.0 + 20.0,
        What::Widget(Island::Cpu | Island::Memory) => HEAD + widgets::TOP as f32 * 36.0,
        What::Widget(Island::Disk) => stack(st.stats.disks.len().max(1).div_ceil(2), 66.0) + GAP + BUTTON,
        What::Widget(Island::Network) => stack(3, 64.0),
        What::Widget(Island::Wallpaper) => HEAD + 4.0 + stack(st.wallpapers.len().div_ceil(4), 90.0),
        _ => 0.0,
    }
}
/// How wide the box leaves a card.
pub fn width(ctx: Ctx) -> f32 {
    super::launcher::W.min(ctx.w - 24.0) - 2.0 * super::launcher::PAD
}
fn week_width(ctx: Ctx) -> f32 {
    (width(ctx) - 28.0 + 3.0) / WEEKS as f32
}

pub fn draw(ui: &mut Ui, w: &What) {
    let mut a = ui.p.area();
    match w {
        What::Part(Part::Music) => music(ui, a),
        What::Part(Part::Timer) => timer(ui, a),
        What::Part(Part::Calendar) => calendar(ui, a),
        What::Part(Part::Todo) => todo(ui, a),
        What::Part(Part::Notes) => notes(ui, a),
        What::Weather => weather(ui, a),
        What::Quick(Quick::Main) => everything(ui, a),
        What::Quick(Quick::Sound) => sound(ui, a),
        What::Quick(Quick::Wifi) => wifi(ui, a),
        What::Quick(Quick::Bluetooth) => bluetooth(ui, a),
        What::Quick(Quick::Power) => power(ui, a),
        What::Quick(Quick::Tray) => tray(ui, a),
        What::Widget(Island::Ai) => limits(ui, a),
        What::Widget(Island::Github) => github(ui, a),
        What::Widget(Island::ScreenTime) => screen(ui, a),
        What::Widget(Island::Cpu) => {
            let (left, right) = sides(a, 0.42);
            processor(ui, left);
            hardest(ui, right, false);
        }
        What::Widget(Island::Memory) => {
            let (left, right) = sides(a, 0.42);
            memory(ui, left);
            hardest(ui, right, true);
        }
        What::Widget(Island::Disk) => {
            let disks = &ui.st.stats.disks;
            let columns = if disks.len() == 1 { 1 } else { 2 };
            for row in disks.chunks(columns) {
                for (d, r) in row.iter().zip(a.cut_top(66.0).columns(columns, GAP)) {
                    widgets::disk(ui, r, d);
                }
                a.cut_top(GAP);
            }
            ui.button(a.cut_bottom(BUTTON), None, tr("Free up space"), Kind::Normal, Act::Url("ms-settings:storagesense".into()));
        }
        What::Widget(Island::Network) => network(ui, a),
        What::Widget(Island::Wallpaper) => wallpaper(ui, a),
        _ => {}
    }
}

fn caption(ui: &Ui, a: &mut Rect, text: &str) -> Rect {
    let r = a.cut_top(HEAD);
    ui.text(text, r.inset(4.0, 0.0).offset(0.0, -2.0), 12.5, 600, ui.c.dim);
    r
}
/// There is nothing, and what to do about it.
fn nothing(ui: &mut Ui, a: Rect, glyph: char, title: &str, sub: &str) {
    ui.card(a);
    ui.empty(a, glyph, title, sub);
}
/// What can be typed here, for whoever does not know yet. A click types the beginning.
fn hint(ui: &mut Ui, r: Rect, word: Word, label: &str) {
    let (c, e) = (ui.c, word.entry());
    ui.p.fill(r, 14.0, c.well);
    ui.spot(r, label, 14.0, Act::Fill(format!("/{} ", e.word)));
    let mut a = r.inset(14.0, 0.0);
    ui.p.icon(g::ADD, a.cut_left(18.0), 14.0, c.dim);
    a.cut_left(8.0);
    let example = format!("/{} {}", e.word, e.example);
    let w = ui.p.measure(&example, 12.0, 400) + 16.0;
    if ui.p.measure(label, 13.0, 400) + 8.0 > a.w - w {
        // The example says it all.
        return ui.text(&example, a, 13.0, 400, c.dim);
    }
    let k = a.cut_right(w).center(w, 24.0);
    ui.p.fill(k, 7.0, c.track);
    ui.center(&example, k, 12.0, 400, c.dim);
    ui.text(label, a, 13.0, 400, c.dim);
}
fn volume(ui: &mut Ui, r: Rect) {
    let s = &ui.st.sound;
    let (v, glyph) = (if s.muted { 0.0 } else { s.volume }, volume_glyph(ui.st));
    ui.slider(r, v, Some(glyph), tr("Volume"), Slide::Volume);
    // On the bar itself once that reaches so far.
    let ink = if v > 0.92 { ui.c.on_accent } else { ui.c.text };
    ui.right(&if s.muted { tr("Muted").to_string() } else { percent(v) }, rect(r.x, r.y, r.w - 16.0, r.h), 13.0, 600, ink);
}

fn music(ui: &mut Ui, mut a: Rect) {
    if !ui.st.sound.devices.is_empty() {
        volume(ui, a.cut_bottom(44.0));
        a.cut_bottom(GAP);
    }
    if ui.st.track.is_some() {
        home::media(ui, a);
    } else {
        nothing(ui, a, g::PLAY, tr("Nothing is playing"), "");
    }
}

fn sound(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    volume(ui, a.cut_top(44.0));
    a.cut_top(GAP);
    let (mut left, mut right) = sides(a, 0.5);
    caption(ui, &mut left, tr("Play through"));
    for d in &st.sound.devices {
        quick::choice(ui, rect(left.x, left.cut_top(44.0).y, left.w, 40.0), &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
    }
    caption(ui, &mut right, tr("Apps"));
    let r = rect(right.x, right.y, right.w, quick::session_height(st) + 8.0);
    ui.card(r);
    quick::sessions(ui, r.inset(10.0, 4.0));
}

fn weather(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let (Some(w), None) = (&st.weather, no_weather(st)) else {
        ui.button(a.cut_bottom(BUTTON), None, tr("Open settings"), Kind::Normal, Act::Open(What::Settings(Page::Feeds)));
        a.cut_bottom(GAP);
        return nothing(ui, a, g::SUN, no_weather(st).unwrap_or_default(), "");
    };
    let sky = |ui: &Ui, s, day, r, size| ui.p.text(sky_glyph(s, day), r, Ui::style(size, 400, c.text, Align::Center));
    let r = a.cut_top(96.0);
    ui.card(r);
    let mut h = r.inset(18.0, 0.0);
    sky(ui, w.sky, w.day, h.cut_left(58.0), 46.0);
    h.cut_left(12.0);
    let temp = degrees(st, w.temp);
    let tw = ui.p.measure(&temp, 42.0, 600) + 16.0;
    ui.text(&temp, h.cut_left(tw), 42.0, 600, c.text);
    for (l, v) in [(tr("Humidity"), smooth_core::i18n::percent(w.humidity.round())), (tr("Wind"), format!("{:.0} {}", w.wind, tr("km/h"))), (tr("Feels like"), degrees(st, w.feels))] {
        let q = h.cut_right(92.0);
        ui.center(&v, rect(q.x, q.cy() - 20.0, q.w, 22.0), 16.0, 600, c.text);
        ui.center(l, rect(q.x, q.cy() + 3.0, q.w, 16.0), 11.5, 400, c.faint);
    }
    let town = st.cfg.weather.town.as_ref().map_or("", |t| t.name.as_str());
    ui.text(widgets::sky_name(w.sky), rect(h.x, h.cy() - 21.0, h.w, 22.0), 15.0, 600, c.text);
    ui.text(town, rect(h.x, h.cy() + 2.0, h.w, 18.0), 12.5, 400, c.dim);
    a.cut_top(GAP);
    let hours = a.cut_top(102.0);
    ui.card(hours);
    for (r, (h, t, s, rain)) in hours.inset(8.0, 12.0).columns(12, 0.0).into_iter().zip(w.hours.iter().step_by(2)) {
        ui.center(&st.clock(*h as i64 * 60), rect(r.x, r.y, r.w, 16.0), 10.8, 400, c.faint);
        sky(ui, *s, (6..21).contains(h), rect(r.x, r.y + 18.0, r.w, 24.0), 18.0);
        ui.center(&degrees(st, *t), rect(r.x, r.y + 44.0, r.w, 18.0), 13.0, 600, c.text);
        if *rain >= 10.0 {
            ui.center(&smooth_core::i18n::percent(rain.round()), rect(r.x, r.y + 63.0, r.w, 14.0), 10.5, 400, c.accent);
        }
    }
    a.cut_top(GAP);
    let days = &w.days[..w.days.len().min(7)];
    let (lo, hi) = days.iter().fold((f32::MAX, f32::MIN), |m, d| (m.0.min(d.1), m.1.max(d.2)));
    for (n, (r, (d, l, h, s))) in a.cut_top(118.0).columns(days.len().max(1), GAP).into_iter().zip(days).enumerate() {
        ui.p.fill(r, 16.0, if n == 0 { c.raised } else { c.card });
        let line = |y, h| rect(r.x + 4.0, r.y + y, r.w - 8.0, h);
        let name = if n == 0 { tr("Today").to_string() } else { capital(weekday_short(d.weekday()).trim_end_matches('.')) };
        ui.center(&name, line(10.0, 18.0), 12.0, if n == 0 { 600 } else { 400 }, if n == 0 { c.text } else { c.dim });
        sky(ui, *s, true, line(30.0, 28.0), 22.0);
        ui.center(&degrees(st, *h), line(61.0, 18.0), 14.0, 600, c.text);
        ui.center(&degrees(st, *l), line(79.0, 16.0), 12.0, 400, c.faint);
        // From the coldest to the warmest of all these days.
        let (bar, k) = (rect(r.x + 14.0, r.bottom() - 16.0, r.w - 28.0, 4.0), (hi - lo).max(1.0));
        ui.p.fill(bar, 2.0, c.track);
        ui.p.fill_gradient(rect(bar.x + bar.w * (l - lo) / k, bar.y, (bar.w * (h - l) / k).max(4.0), 4.0), 2.0, &[(0.0, c.accent), (1.0, c.warn)], true);
    }
}

fn calendar(ui: &mut Ui, a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let (left, mut right) = sides(a, 0.49);
    ui.card(left);
    let mut a = left.inset(14.0, 10.0);
    let mut head = a.cut_top(34.0);
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Later"), Act::Day(st.day.add_months(1)));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), Act::Day(st.day.add_months(-1)));
    ui.text(&month_year(st.day), head.inset(6.0, 0.0), 14.0, 600, c.text);
    let first = Date::new(st.day.y, st.day.m, 1).week_start(st.cfg.general.week_starts_monday);
    for (i, r) in a.cut_top(22.0).columns(7, 0.0).into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.0, 400, c.faint);
    }
    // Always six weeks, so that nothing moves from one month to the next.
    for week in 0..6 {
        for (i, r) in a.cut_top(38.0).columns(7, 0.0).into_iter().enumerate() {
            home::day(ui, r, first.add(week * 7 + i as i64), true);
        }
    }
    hint(ui, right.cut_bottom(HINT), Word::Add, tr("Add an appointment"));
    right.cut_bottom(GAP);
    let mut head = right.cut_top(40.0);
    if st.day != st.today() {
        let w = ui.p.measure(tr("Today"), 13.0, 600) + 24.0;
        ui.button(head.cut_right(w).center(w, 28.0), None, tr("Today"), Kind::Normal, Act::Day(st.today()));
    }
    ui.text(&capital(&long_date(st.day)), head.inset(4.0, 0.0), 14.0, 600, c.text);
    home::agenda(ui, &mut right);
}

fn todo(ui: &mut Ui, mut a: Rect) {
    hint(ui, a.cut_bottom(HINT), Word::Todo, tr("Add a to-do"));
    a.cut_bottom(GAP);
    if ui.st.todos.is_empty() {
        return nothing(ui, a, g::TODO, tr("All done"), tr("Write down what you must not forget"));
    }
    ui.card(a);
    home::list_body(ui, a.inset(6.0, 6.0), Tab::Todo);
}
fn notes(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    if st.notes.is_empty() {
        if st.notes_denied {
            ui.button(a.cut_bottom(BUTTON), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
            a.cut_bottom(GAP);
            return nothing(ui, a, g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
        }
        return nothing(ui, a, g::BELL, tr("No notifications"), tr("Enjoy the quiet"));
    }
    ui.card(rect(a.x, a.y, a.w, a.h - GAP - BUTTON));
    home::list_body(ui, rect(a.x + 6.0, a.y + 6.0, a.w - 12.0, st.notes.len() as f32 * row_height(Tab::Notes)), Tab::Notes);
    ui.button(a.cut_bottom(BUTTON), None, tr("Clear everything"), Kind::Normal, Act::NotesClear);
}

fn timer(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    hint(ui, a.cut_bottom(HINT), Word::Timer, tr("Set a timer"));
    a.cut_bottom(GAP);
    let Some(t) = &st.timer else {
        let focus = st.cfg.home.focus_minutes;
        for (n, r) in a.columns(MINUTES.len() + 1, GAP).into_iter().enumerate() {
            let last = MINUTES.get(n).is_none();
            let (m, back, ink) = if last { (focus, c.accent, c.on_accent) } else { (MINUTES[n], c.card, c.text) };
            ui.p.fill(r, 16.0, back);
            ui.center(&m.to_string(), rect(r.x, r.cy() - 26.0, r.w, 32.0), 26.0, 600, ink);
            let what = if last { tr("Focus") } else { tr("min") };
            ui.center(what, rect(r.x + 4.0, r.cy() + 8.0, r.w - 8.0, 18.0), 12.0, if last { 600 } else { 400 }, if last { ink } else { c.dim });
            let label = if last { format!("{what} {m}") } else { format!("{} {m} {what}", tr("Timer")) };
            ui.spot(r, &label, 16.0, if last { Act::Focus } else { Act::Timer(m * 60) });
        }
        return;
    };
    ui.card(a);
    let mut a = a.inset(20.0, 0.0);
    let left = t.left().as_secs_f32();
    let ring = a.cut_left(68.0);
    ui.p.ring(ring.cx(), ring.cy(), 29.0, 7.0, left / t.total.max(1) as f32, c.accent, c.track);
    ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, ring, 18.0, c.dim);
    a.cut_left(18.0);
    let mut end = |ui: &mut Ui, glyph, label: &str, act| {
        let w = ui.p.measure(label, 13.0, 600) + 48.0;
        ui.button(a.cut_right(w).center(w, 40.0), Some(glyph), label, Kind::Normal, act);
        a.cut_right(GAP);
    };
    end(ui, g::CLOSE, tr("End"), Act::TimerStop);
    let (glyph, label) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
    end(ui, glyph, label, Act::TimerPause);
    ui.text(&countdown(left.ceil() as i64), rect(a.x, a.cy() - 30.0, a.w, 38.0), 34.0, 600, c.text);
    ui.text(if t.focus { tr("Focus: alerts are quiet") } else { tr("Timer") }, rect(a.x, a.cy() + 11.0, a.w, 18.0), 12.5, 400, c.dim);
}

/// A tile that switches, with an arrow that leads to its card.
fn tall(ui: &mut Ui, r: Rect, s: quick::Switch) {
    let c = ui.c;
    ui.p.fill(r, 17.0, if s.on { c.accent.alpha(0.24) } else { c.card });
    let name = format!("{}: {}", s.title, s.sub);
    ui.spot(r, &name, 17.0, s.act).role = Role::Toggle(s.on);
    let i = rect(r.x + 12.0, r.y + 12.0, 36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if s.on { c.accent } else { c.track });
    ui.p.icon(s.glyph, i, 16.0, if s.on { c.on_accent } else { c.text });
    if let Some(more) = s.more {
        let b = rect(r.right() - 38.0, r.y + 12.0, 28.0, 36.0);
        ui.p.icon(g::RIGHT, b, 11.0, c.dim);
        ui.spot(b, &format!("{}: {}", s.title, tr("more")), 12.0, more);
    }
    ui.text(s.title, rect(r.x + 14.0, r.y + 54.0, r.w - 24.0, 18.0), 13.0, 600, c.text);
    ui.text(&s.sub, rect(r.x + 14.0, r.y + 72.0, r.w - 24.0, 16.0), 11.5, 400, c.dim);
}
fn everything(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    for (r, s) in a.cut_top(98.0).columns(4, GAP).into_iter().zip(quick::switches(st)) {
        tall(ui, r, s);
    }
    a.cut_top(GAP);
    let mut row = a.cut_top(40.0);
    if let Some(s) = quick::brightness(st, ui.ctx) {
        let (left, right) = sides(row, 0.5);
        ui.slider(left, s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
        row = right;
    }
    volume(ui, row);
    a.cut_top(GAP);
    let mut tiles = quick::tiles(ui).into_iter();
    for _ in 0..2 {
        for r in a.cut_top(42.0).columns(4, GAP) {
            let Some((glyph, label, on, act)) = tiles.next() else { break };
            let lit = on == Some(true);
            ui.p.fill(r, 14.0, if lit { c.accent } else { c.card });
            let ink = if lit { c.on_accent } else { c.text };
            ui.p.icon(glyph, rect(r.x + 12.0, r.y, 20.0, r.h), 16.0, ink);
            ui.text(label, rect(r.x + 42.0, r.y, r.w - 50.0, r.h), 12.5, if lit { 600 } else { 400 }, ink);
            let s = ui.spot(r, label, 14.0, act);
            if let Some(on) = on {
                s.role = Role::Toggle(on);
            }
        }
        a.cut_top(GAP);
    }
    icons(ui, &mut a);
    quick::foot(ui, a.cut_top(BUTTON));
}
/// What other programs keep in the notification area.
fn icons(ui: &mut Ui, a: &mut Rect) {
    let all = quick::tray(ui.st);
    if all.is_empty() {
        return;
    }
    caption(ui, a, tr("In the background"));
    for row in all.chunks(TRAY) {
        for (i, r) in row.iter().zip(a.cut_top(42.0).columns(TRAY, 0.0)) {
            quick::tray_icon(ui, *i, r.center(38.0, 38.0));
        }
    }
    a.cut_top(GAP);
}
fn tray(ui: &mut Ui, mut a: Rect) {
    let all = quick::tray(ui.st);
    if all.is_empty() {
        return nothing(ui, a, g::APPS, tr("No tray icons"), "");
    }
    icons(ui, &mut a);
    caption(ui, &mut a, tr("Show on the bar"));
    for row in all.chunks(2) {
        for (i, r) in row.iter().zip(a.cut_top(44.0).columns(2, GAP)) {
            quick::pin(ui, r, *i);
        }
        a.cut_top(GAP);
    }
}

/// What a radio is connected to, and its switch.
fn radio(ui: &mut Ui, r: Rect, glyph: char, title: &str, sub: &str, on: Option<bool>, act: Act) {
    let (c, lit) = (ui.c, on == Some(true));
    ui.p.fill(r, 16.0, if lit { c.accent.alpha(0.24) } else { c.card });
    if on.is_some() {
        ui.toggle(r, 16.0, 16.0, lit, title, act);
    }
    let i = rect(r.x + 12.0, r.cy() - 18.0, 36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if lit { c.accent } else { c.track });
    ui.p.icon(glyph, i, 16.0, if lit { c.on_accent } else { c.text });
    ui.text(title, rect(r.x + 60.0, r.cy() - 19.0, r.w - 130.0, 20.0), 13.5, 600, c.text);
    ui.text(sub, rect(r.x + 60.0, r.cy() + 1.0, r.w - 130.0, 16.0), 11.5, 400, c.dim);
}
fn wifi(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let on = st.net.wifi == Some(true);
    let now = st.net.networks.iter().find(|w| w.connected);
    let sub = if !on { tr("Off") } else { now.map_or(tr("Not connected"), |w| &w.ssid) };
    radio(ui, a.cut_top(58.0), g::WIFI[if on { 4 } else { 0 }], "Wi-Fi", sub, st.net.wifi, Act::Wifi(!on));
    a.cut_top(GAP);
    if st.wifi_ask.is_some() {
        quick::password(ui, a.cut_top(38.0));
        a.cut_top(GAP);
    }
    let mut foot = a.cut_bottom(BUTTON);
    a.cut_bottom(GAP);
    if on {
        let (left, right) = sides(foot, 0.5);
        if st.net.scanning {
            ui.button(left, None, tr("Refreshing…"), Kind::Quiet, Act::None).glow = None;
        } else {
            ui.button(left, Some(g::REFRESH), tr("Refresh"), Kind::Normal, Act::RefreshWifi);
        }
        foot = right;
    }
    if on && st.net.blocked {
        ui.button(foot, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
        return nothing(ui, a, g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
    }
    ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    if networks(st) == 0 {
        let (glyph, why) = if on { (g::WIFI[4], tr("Looking for networks…")) } else { (g::WIFI[0], tr("Wi-Fi is off")) };
        return nothing(ui, a, glyph, why, "");
    }
    for row in st.net.networks.chunks(2) {
        for (w, r) in row.iter().zip(a.cut_top(48.0).columns(2, GAP)) {
            // The one a password is asked for stands out.
            let asked = st.wifi_ask.as_deref() == Some(&w.ssid);
            ui.p.fill(r, 12.0, if asked { c.raised } else { c.card });
            quick::network(ui, r, w);
        }
        a.cut_top(GAP);
    }
}
fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let on = st.net.bluetooth == Some(true);
    let sub = match st.net.devices.iter().find(|d| d.connected) {
        _ if st.net.bluetooth.is_none() => tr("Not available"),
        _ if !on => tr("Off"),
        Some(d) => &d.name,
        None => tr("On"),
    };
    radio(ui, a.cut_top(58.0), g::BLUETOOTH, "Bluetooth", sub, st.net.bluetooth, Act::Bluetooth(!on));
    a.cut_top(GAP);
    ui.button(a.cut_bottom(BUTTON), Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
    a.cut_bottom(GAP);
    if devices(st) == 0 {
        return nothing(ui, a, g::BLUETOOTH, if on { tr("No paired devices") } else { tr("Bluetooth is off") }, "");
    }
    for row in st.net.devices.chunks(2) {
        for (d, r) in row.iter().zip(a.cut_top(48.0).columns(2, GAP)) {
            ui.p.fill(r, 12.0, c.card);
            quick::device(ui, r, d);
        }
        a.cut_top(GAP);
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.button(a.cut_bottom(BUTTON), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
    a.cut_bottom(GAP);
    if let Some(b) = &st.battery {
        let (left, right) = sides(a, 0.34);
        a = right;
        ui.card(left);
        let col = if b.percent <= 15 && !b.plugged { c.bad } else { c.good };
        let r = rect(left.x, left.cy() - 66.0, left.w, 104.0);
        ui.p.ring(r.cx(), r.cy(), 46.0, 9.0, b.percent as f32 / 100.0, col, c.track);
        ui.center(&smooth_core::i18n::percent(b.percent), r, 22.0, 600, c.text);
        ui.center(&quick::supply(b), rect(left.x + 8.0, r.bottom() + 8.0, left.w - 16.0, 18.0), 12.5, 400, c.dim);
    }
    if let Some(m) = st.mode {
        caption(ui, &mut a, tr("Mode"));
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (quick::mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(GAP);
    }
    if !st.plans.is_empty() {
        caption(ui, &mut a, tr("Plan"));
    }
    for p in &st.plans {
        let r = a.cut_top(42.0);
        quick::choice(ui, rect(r.x, r.y, r.w, 38.0), &p.name, p.active, Act::Plan(p.id));
    }
}

fn limits(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let (at, _) = packed(st);
    if at.is_empty() {
        ui.button(a.cut_bottom(BUTTON), None, tr("Choose sources"), Kind::Normal, Act::Open(What::Settings(Page::Ai)));
        a.cut_bottom(GAP);
        return nothing(ui, a, g::BOLT, tr("No numbers yet"), tr("Choose where they should come from"));
    }
    let head = caption(ui, &mut a, &capital(if st.cfg.ai.count == Count::Left { tr("what is left") } else { tr("what is used") }));
    ui.icon_button(rect(head.right() - 28.0, head.y - 4.0, 26.0, 26.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Ai)));
    let columns = a.columns(at.len().min(2), GAP);
    for ((k, y, h), p) in at.into_iter().zip(widgets::plans(st)) {
        widgets::plan(ui, rect(columns[k].x, a.y + y, columns[k].w, h), p);
    }
}

fn github(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let user = &st.cfg.feeds.github;
    if user.is_empty() || st.github.is_empty() {
        ui.button(a.cut_bottom(BUTTON), None, tr("Open settings"), Kind::Normal, Act::Open(What::Settings(Page::Feeds)));
        a.cut_bottom(GAP);
        return nothing(ui, a, g::CODE, if user.is_empty() { tr("Whose contributions?") } else { tr("Nothing to show yet") }, tr("Enter a user name in settings"));
    }
    let today = st.today();
    let sum = |n: i64| st.github.iter().filter(|d| d.0 > today.add(-n) && d.0 <= today).map(|d| d.2 as u64).sum::<u64>().to_string();
    let four = [(user.clone(), "GitHub"), (sum(1), tr("Today")), (sum(7), tr("Week")), (widgets::streak(st, today).to_string(), tr("Streak"))];
    for (n, (r, (v, l))) in a.cut_top(58.0).columns(4, GAP).into_iter().zip(four).enumerate() {
        ui.card(r);
        ui.text(&v, rect(r.x + 14.0, r.y + 8.0, r.w - 24.0, 24.0), if n == 0 { 15.0 } else { 18.0 }, 600, c.text);
        ui.text(l, rect(r.x + 14.0, r.y + 33.0, r.w - 24.0, 16.0), 11.5, 400, c.dim);
        if n == 0 {
            ui.spot(r, tr("Open profile"), 16.0, Act::Url(format!("https://github.com/{user}")));
        }
    }
    a.cut_top(GAP);
    ui.card(a);
    let a = a.inset(14.0, 14.0);
    let first = today.week_start(st.cfg.general.week_starts_monday).add(-(WEEKS - 1) * 7);
    let cell = (a.w + 3.0) / WEEKS as f32;
    for d in &st.github {
        let n = d.0.days() - first.days();
        if n >= 0 && d.0 <= today {
            ui.p.fill(rect(a.x + (n / 7) as f32 * cell, a.y + (n % 7) as f32 * cell, cell - 3.0, cell - 3.0), 3.6, level_color(&c, d.1));
        }
    }
}

fn screen(ui: &mut Ui, a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let day = st.today().add(st.screen_day);
    let (left, right) = sides(a, 0.52);
    ui.card(left);
    let mut a = left.inset(16.0, 12.0);
    let mut head = a.cut_top(46.0);
    if st.screen_day < 0 {
        ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Next day"), Act::ScreenDay(st.screen_day + 1));
    } else {
        ui.p.icon(g::RIGHT, head.cut_right(30.0), 15.0, c.track);
    }
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Previous day"), Act::ScreenDay(st.screen_day - 1));
    let name = match st.screen_day {
        0 => tr("Today").to_string(),
        -1 => tr("Yesterday").to_string(),
        _ => capital(&long_date(day)),
    };
    ui.text(&span(st.screen.total(day)), rect(head.x, head.y - 2.0, head.w, 32.0), 26.0, 600, c.text);
    ui.text(&name, rect(head.x, head.y + 29.0, head.w, 16.0), 12.0, 400, c.dim);
    a.cut_top(14.0);
    widgets::week(ui, a, day);
    ui.card(right);
    widgets::used(ui, right.inset(14.0, 10.0), day);
}

fn processor(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(18.0, 16.0);
    ui.text(tr("Processor"), a.cut_top(18.0), 12.5, 600, c.dim);
    ui.text(&percent(st.stats.cpu), a.cut_top(52.0), 42.0, 600, c.text);
    a.cut_top(10.0);
    let mut h: Vec<f32> = st.cpu.iter().copied().collect();
    while h.len() < 60 {
        h.insert(0, 0.0);
    }
    ui.p.chart(rect(r.x + 2.0, a.y, r.w - 4.0, r.bottom() - a.y - 14.0), &h, 2.0, load_color(&c, st.stats.cpu), true);
}
fn memory(ui: &mut Ui, r: Rect) {
    let (s, c) = (&ui.st.stats, ui.c);
    let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
    ui.card(r);
    let q = rect(r.x, r.y + 20.0, r.w, 146.0);
    ui.p.ring(q.cx(), q.cy(), 66.0, 13.0, v, load_color(&c, v), c.track);
    ui.center(&percent(v), rect(q.x, q.cy() - 22.0, q.w, 32.0), 28.0, 600, c.text);
    ui.center(tr("in use"), rect(q.x, q.cy() + 10.0, q.w, 16.0), 11.5, 400, c.dim);
    ui.center(&format!("{} / {}", bytes(s.mem_used), bytes(s.mem_total)), rect(r.x + 8.0, q.bottom() + 14.0, r.w - 16.0, 20.0), 13.5, 600, c.text);
}
/// The programs that take the most, each on a bar as long as its part of what the first one takes.
fn hardest(ui: &mut Ui, mut a: Rect, memory: bool) {
    let (st, c) = (ui.st, ui.c);
    caption(ui, &mut a, if memory { tr("Takes the most memory") } else { tr("Works the hardest") });
    let of = |p: &smooth_platform::stats::Process| if memory { p.memory as f32 } else { p.cpu };
    let most = st.top.iter().map(of).fold(f32::EPSILON, f32::max);
    for p in st.top.iter().take(widgets::TOP) {
        let r = a.cut_top(36.0);
        let r = rect(r.x, r.y, r.w, 33.0);
        ui.p.fill(r, 10.0, c.well);
        ui.p.fill(rect(r.x, r.y, (r.w * of(p) / most).max(20.0), r.h), 10.0, c.card);
        let mut q = r.inset(10.0, 0.0);
        ui.picture(&IconRef::App(p.exe.clone()), q.cut_left(22.0).center(22.0, 22.0));
        q.cut_left(10.0);
        ui.right(&if memory { bytes(p.memory) } else { widgets::share(p.cpu) }, q.cut_right(74.0), 12.5, 600, c.text);
        ui.text(&st.app_name(&p.exe), q, 13.0, 400, c.text);
    }
}
fn network(ui: &mut Ui, a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let (mut left, right) = sides(a, 0.34);
    let r = left.cut_top(64.0);
    ui.card(r);
    ui.p.icon(net_glyph(st), rect(r.x + 10.0, r.y + 12.0, 16.0, 16.0), 13.0, c.dim);
    ui.text(tr("Network"), rect(r.x + 32.0, r.y + 11.0, r.w - 38.0, 18.0), 12.0, 400, c.dim);
    ui.text(if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, rect(r.x + 14.0, r.y + 31.0, r.w - 20.0, 22.0), 15.0, 600, c.text);
    for down in [true, false] {
        left.cut_top(GAP);
        widgets::flow(ui, left.cut_top(64.0), down);
    }
    widgets::traffic(ui, right);
}
fn wallpaper(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let head = caption(ui, &mut a, tr("Wallpaper"));
    let w = ui.p.measure(tr("Personalisation"), 12.5, 600) + 24.0;
    let b = rect(head.right() - w, head.y - 3.0, w, 26.0);
    ui.button(b, None, tr("Personalisation"), Kind::Normal, Act::Url("ms-settings:personalization-background".into()));
    a.cut_top(4.0);
    for row in st.wallpapers.chunks(4) {
        for (p, r) in row.iter().zip(a.cut_top(90.0).columns(4, GAP)) {
            match st.icon(&format!("wall:{p}")) {
                Some(b) => ui.p.image(&b, r, 12.0, 1.0),
                None => ui.p.fill(r, 12.0, ui.c.card),
            }
            ui.spot(r, &smooth_platform::util::file_stem(p), 12.0, Act::Wallpaper(p.clone()));
        }
        a.cut_top(GAP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{bare, demo, trays};
    use crate::views::launcher;

    /// Whatever there is to show, a card ends where `height` says, and uses the whole width.
    #[test]
    fn a_card_is_as_long_as_it_says() {
        use windows::Win32::System::WinRT::*;
        // The compositor wants one on its thread.
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let gfx = smooth_compose::Gfx::new().unwrap();
        let mut states = [demo(true, None, None), demo(true, None, None), demo(true, None, None)];
        bare(&mut states[1]);
        // Much of everything.
        let st = &mut states[2];
        trays(st);
        st.timer = Some(Timer { total: 60, ends: std::time::Instant::now(), paused: None, focus: false });
        for _ in 0..3 {
            st.net.networks.extend(st.net.networks.clone());
            st.net.devices.extend(st.net.devices.clone());
            st.todos.extend(st.todos.clone());
            st.notes.extend(st.notes.clone());
            st.accounts.extend(st.accounts.clone());
            st.sound.sessions.extend(st.sound.sessions.clone());
        }
        for (n, st) in states.iter().enumerate() {
            for (sw, sh) in [(1920.0, 1080.0), (600.0, 400.0)] {
                let ctx = Ctx { apps: 10, monitor: 1, w: sw, h: sh };
                for e in smooth_core::slash::ALL {
                    let Some(card) = launcher::card(&format!("/{}", e.word)).filter(|c| *c != What::Clips) else { continue };
                    let (w, h) = (width(ctx), height(st, ctx, &card));
                    let mut spots = vec![];
                    gfx.offscreen(w as u32, h.max(1.0) as u32, 1.0, |p| {
                        let mut ui = Ui::new(p, st, ctx);
                        draw(&mut ui, &card);
                        spots = ui.out.spots;
                    })
                    .unwrap();
                    let end = spots.iter().map(|s| s.r.bottom()).fold(0.0, f32::max);
                    assert!(end <= h + 0.5, "/{} in state {n} is {end} long, not {h}", e.word);
                    for s in &spots {
                        assert!(s.r.x >= -0.5 && s.r.right() <= w + 0.5 && s.r.w > 0.0 && s.r.h > 0.0, "/{} in state {n}: {} is at {:?}", e.word, s.label, s.r);
                    }
                }
            }
        }
    }
}
