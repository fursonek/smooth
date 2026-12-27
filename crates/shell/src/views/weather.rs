//! The weather panel: now on top, below it today, the days to come, the air, or the past.
use super::bar::{degrees, percent, sky_glyph, utc};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Pressure, Units, Wind};
use smooth_core::date::{minutes, Date};
use smooth_core::i18n::{capital, day_month, decimal_comma, month_year, plural, span, tr, weekday};
use smooth_core::weather::*;
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const W: f32 = 420.0;
const GAP: f32 = 8.0;
const HOURS: f32 = 148.0;
const TILE: f32 = 58.0;
const SKY: f32 = 124.0;
const DAY_ROW: f32 = 38.0;
const LINE: f32 = 28.0;
const STRIP: f32 = 40.0;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let strip = if st.warnings.is_empty() { 0.0 } else { STRIP + 10.0 };
    (W, (540.0 + strip).min(ctx.h - 90.0))
}

/// The clock of the town.
fn there(st: &State, w: &Weather) -> i64 {
    utc(st) + w.offset
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let (Some(w), Some(town)) = (&st.weather, &st.cfg.weather.town) else {
        ui.empty(a, g::SUN, tr("Nothing to show yet"), tr("Weather"));
        return;
    };
    let mut h = a.cut_top(56.0);
    ui.p.text(sky_glyph(w.sky, w.day), h.cut_left(60.0), Ui::style(42.0, 400, c.text, Align::Left));
    h.cut_left(8.0);
    let now = degrees(st, w.temp);
    let wide = ui.p.measure(&now, 38.0, 600) + 12.0;
    ui.text(&now, h.cut_left(wide), 38.0, 600, c.text);
    ui.right(&town.name, rect(h.x, h.y + 7.0, h.w, 22.0), 15.0, 600, c.text);
    ui.right(sky_name(w.sky), rect(h.x, h.y + 29.0, h.w, 18.0), 12.5, 400, c.dim);
    a.cut_top(10.0);
    if let Some(first) = st.warnings.first() {
        let r = a.cut_top(STRIP);
        a.cut_top(10.0);
        let col = warning_color(&c, first.level);
        ui.p.fill(r, 14.0, col.alpha(0.16));
        let mut q = r.inset(13.0, 0.0);
        ui.p.icon(g::WARNING, q.cut_left(18.0), 15.0, col);
        q.cut_left(9.0);
        let more = if st.warnings.len() > 1 { format!("+{}", st.warnings.len() - 1) } else { String::new() };
        let wide = ui.p.measure(&more, 12.5, 600) + 4.0;
        ui.right(&more, q.cut_right(wide), 12.5, 600, c.dim);
        ui.text(&first.title, q, 13.0, 600, c.text);
        let on = st.outlook == Outlook::Warnings;
        ui.spot(r, &first.title, 14.0, Act::Outlook(if on { Outlook::Today } else { Outlook::Warnings })).role = Role::Toggle(on);
    }
    let tabs = [(Outlook::Today, tr("Today")), (Outlook::Days, tr("Forecast")), (Outlook::Air, tr("Air")), (Outlook::Past, tr("History"))];
    ui.segments(a.cut_top(34.0), &tabs.map(|(o, l)| (l.to_string(), st.outlook == o, Act::Outlook(o))));
    a.cut_top(10.0);
    let mut foot = a.cut_bottom(30.0);
    a.cut_bottom(8.0);
    // Radar, clouds, wind and the rest of the maps need a browser, so they open in one.
    let label = tr("Weather map");
    let wide = ui.p.measure(label, 13.0, 600) + 50.0;
    ui.button(foot.cut_right(wide), Some(g::GLOBE), label, Kind::Normal, Act::Url(format!("https://www.windy.com/?radar,{:.3},{:.3},8", town.lat, town.lon)));
    ui.text(&format!("Open-Meteo · {}", st.clock(minutes(st.weather_at))), foot, 11.5, 400, c.faint);
    ui.out.body = Some((a, height(ui, w, a.w)));
}

fn height(ui: &Ui, w: &Weather, width: f32) -> f32 {
    let st = ui.st;
    match st.outlook {
        Outlook::Today => HOURS + 10.0 + tiles_height(today(st, w).len()) + 10.0 + SKY,
        Outlook::Days => {
            let days = w.coming(there(st, w));
            let open = days.iter().any(|d| Some(d.date) == st.forecast_day);
            days.len() as f32 * DAY_ROW + if open { OPEN } else { 0.0 }
        }
        Outlook::Air => match &st.air {
            None => 200.0,
            Some(n) => match &n.air {
                None => 120.0 + if n.kp.is_some() { SPACE } else { 0.0 },
                Some(a) => 84.0 + list_height(a.parts.iter().flatten().count()) + list_height(a.pollen.iter().flatten().count()) + if n.kp.is_some() { SPACE } else { 0.0 },
            },
        },
        Outlook::Past => match &st.past {
            Some(p) if p.len() > 1 => 32.0 + 40.0 + CHART + 10.0 + RAIN + 10.0 + tiles_height(gone(st, p).len()),
            _ => 272.0,
        },
        Outlook::Warnings => st.warnings.iter().map(|x| warning_height(ui, x, width)).sum(),
    }
}

pub fn body(ui: &mut Ui) {
    let st = ui.st;
    let Some(w) = &st.weather else { return };
    let mut a = ui.p.area();
    match st.outlook {
        Outlook::Today => {
            let now = there(st, w);
            hours(ui, a.cut_top(HOURS), w.ahead(now));
            a.cut_top(10.0);
            let t = today(st, w);
            tiles(ui, a.cut_top(tiles_height(t.len())), &t);
            a.cut_top(10.0);
            sun_and_moon(ui, a.cut_top(SKY), w, now);
        }
        Outlook::Days => days(ui, a, w),
        Outlook::Air => air(ui, a),
        Outlook::Past => past(ui, a),
        Outlook::Warnings => {
            for x in &st.warnings {
                let r = a.cut_top(warning_height(ui, x, a.w));
                warning(ui, rect(r.x, r.y, r.w, r.h - GAP), x);
            }
        }
    }
}

// Words and numbers.

fn sky_name(s: Sky) -> &'static str {
    match s {
        Sky::Clear => tr("Clear"),
        Sky::Partly => tr("Partly cloudy"),
        Sky::Cloudy => tr("Cloudy"),
        Sky::Fog => tr("Fog"),
        Sky::Rain => tr("Rain"),
        Sky::Snow => tr("Snow"),
        Sky::Storm => tr("Storm"),
    }
}
fn number(v: f32, digits: usize) -> String {
    let s = format!("{v:.digits$}");
    if decimal_comma() {
        s.replace('.', ",")
    } else {
        s
    }
}
fn american(st: &State) -> bool {
    st.cfg.weather.units == Units::Fahrenheit
}
fn wind_unit(st: &State) -> (f32, &'static str) {
    match st.cfg.weather.wind {
        Wind::Kmh => (1.0, tr("km/h")),
        Wind::Ms => (1.0 / 3.6, tr("m/s")),
        Wind::Mph => (0.621371, "mph"),
        Wind::Knots => (0.539957, "kn"),
    }
}
fn speed(st: &State, kmh: f32) -> String {
    let (by, unit) = wind_unit(st);
    format!("{} {unit}", number(kmh * by, 0))
}
/// Beside a speed, so without the unit.
fn gusts(st: &State, kmh: f32) -> String {
    tr("gusts {}").replace("{}", &number(kmh * wind_unit(st).0, 0))
}
fn pressure(st: &State, hpa: f32) -> String {
    match st.cfg.weather.pressure {
        Pressure::Hpa => format!("{hpa:.0} {}", tr("hPa")),
        Pressure::Mmhg => format!("{:.0} {}", hpa * 0.750062, tr("mmHg")),
        Pressure::Inhg => format!("{} inHg", number(hpa * 0.02953, 2)),
    }
}
/// Rain comes in millimetres and snow in centimetres, or both in inches.
fn amount(st: &State, mm: f32) -> String {
    match american(st) {
        true => format!("{} in", number(mm / 25.4, 2)),
        false => format!("{} {}", number(mm, if mm < 10.0 && mm > 0.0 { 1 } else { 0 }), tr("mm")),
    }
}
fn snow(st: &State, cm: f32) -> String {
    match american(st) {
        true => format!("{} in", number(cm / 2.54, 1)),
        false => format!("{} {}", number(cm, if cm < 10.0 { 1 } else { 0 }), tr("cm")),
    }
}
fn distance(st: &State, m: f32) -> String {
    let (v, unit) = if american(st) { (m / 1609.34, "mi") } else { (m / 1000.0, tr("km")) };
    format!("{} {unit}", number(v, if v < 10.0 { 1 } else { 0 }))
}
fn level_color(c: &Palette, l: usize) -> Color {
    [c.good, c.good.mix(c.warn, 0.5), c.warn, c.warn.mix(c.bad, 0.5), c.bad, c.bad][l.min(5)]
}
fn warning_color(c: &Palette, level: u8) -> Color {
    [c.warn, c.warn, c.warn.mix(c.bad, 0.5), c.bad][level.min(3) as usize]
}
/// `until Friday, 18:00`
pub fn until(st: &State, w: &Warning) -> String {
    let t = w.until + st.weather.as_ref().map_or_else(|| smooth_platform::util::to_local(w.until) - w.until, |w| w.offset);
    tr("until {}").replace("{}", &format!("{}, {}", weekday(Date::of(t).weekday()), st.clock(minutes(t))))
}

// Today.

struct Tile {
    label: &'static str,
    value: String,
    more: String,
}
fn tile(label: &'static str, value: Option<String>, more: String) -> Option<Tile> {
    Some(Tile { label, value: value?, more })
}
fn tiles_height(n: usize) -> f32 {
    n.div_ceil(2) as f32 * (TILE + GAP) - GAP
}
fn tiles(ui: &mut Ui, mut a: Rect, all: &[Tile]) {
    let c = ui.c;
    for pair in all.chunks(2) {
        let row = a.cut_top(TILE);
        a.cut_top(GAP);
        for (t, r) in pair.iter().zip(row.columns(2, GAP)) {
            ui.card(r);
            let q = r.inset(13.0, 0.0);
            ui.text(t.label, rect(q.x, r.y + 8.0, q.w, 16.0), 11.5, 400, c.dim);
            let mut v = rect(q.x, r.y + 26.0, q.w, 22.0);
            let wide = ui.p.measure(&t.value, 15.0, 600) + 8.0;
            ui.text(&t.value, v.cut_left(wide.min(v.w)), 15.0, 600, c.text);
            ui.right(&t.more, rect(v.x, v.y + 1.0, v.w, v.h), 11.5, 400, c.faint);
        }
    }
}
fn today(st: &State, w: &Weather) -> Vec<Tile> {
    let day = w.coming(there(st, w)).first();
    let wet = |d: &Day| d.chance.map_or(String::new(), |p| percent(p / 100.0));
    let from = w.from.map_or("", |f| word(COMPASS, compass(f)));
    [
        tile(tr("Feels like"), w.feels.map(|t| degrees(st, t)), day.map_or(String::new(), |d| format!("{} / {}", degrees(st, d.low), degrees(st, d.high)))),
        tile(tr("Wind"), w.wind.map(|v| format!("{} {from}", speed(st, v)).trim_end().to_string()), w.gust.map_or(String::new(), |v| gusts(st, v))),
        match day.and_then(|d| Some((d, d.snow.filter(|s| *s >= 0.1)?))) {
            Some((d, s)) => tile(tr("Snow"), Some(snow(st, s)), wet(d)),
            None => tile(tr("Rain"), day.and_then(|d| d.rain).map(|v| amount(st, v)), day.map_or(String::new(), wet)),
        },
        tile(tr("Humidity"), w.humidity.map(|v| percent(v / 100.0)), w.dew.map_or(String::new(), |t| tr("dew point {}").replace("{}", &degrees(st, t)))),
        tile(tr("UV index"), w.uv.map(|v| number(v, 0)), w.uv.map_or(String::new(), |v| word(UV, uv_level(v)).into())),
        tile(tr("Pressure"), w.pressure.map(|v| pressure(st, v)), String::new()),
        tile(tr("Visibility"), w.visibility.map(|v| distance(st, v)), String::new()),
        tile(tr("Clouds"), w.clouds.map(|v| percent(v / 100.0)), String::new()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Up to 24 hours: a line for the temperature, with the sky above and the chance of rain below.
fn hours(ui: &mut Ui, r: Rect, all: &[Hour]) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let all = &all[..all.len().min(24)];
    let cols = r.inset(8.0, 10.0).columns(8, 0.0);
    // Every third hour has a column; the line goes through those between as well.
    let last = (all.len().saturating_sub(1) / 3).min(7);
    let line = &all[..(last * 3 + 1).min(all.len())];
    let (lo, hi) = line.iter().fold((f32::MAX, f32::MIN), |m, h| (m.0.min(h.temp), m.1.max(h.temp)));
    let at = |t: f32| if hi - lo < 0.5 { 0.5 } else { (t - lo) / (hi - lo) };
    let zone = rect(cols[0].cx(), r.y + 76.0, cols[last].cx() - cols[0].cx(), 28.0);
    // A chart is level at each of its values, which shows as steps on a slope as slow as this one.
    ui.p.chart(zone, &fine(&line.iter().map(|h| at(h.temp)).collect::<Vec<_>>(), 8), 2.0, c.accent, true);
    for (q, h) in cols.into_iter().zip(all.iter().step_by(3)) {
        ui.center(&st.clock(minutes(h.at)), rect(q.x - 3.0, q.y, q.w + 6.0, 15.0), 10.5, 400, c.faint);
        ui.p.text(sky_glyph(h.sky, h.day), rect(q.x, q.y + 16.0, q.w, 24.0), Ui::style(16.0, 400, c.text, Align::Center));
        let y = zone.bottom() - at(h.temp) * zone.h;
        ui.center(&degrees(st, h.temp), rect(q.x, y - 21.0, q.w, 17.0), 12.5, 600, c.text);
        ui.p.circle(q.cx(), y, 2.6, c.accent);
        if let Some(p) = h.chance.filter(|p| *p >= 10.0) {
            ui.center(&percent(p / 100.0), rect(q.x, r.bottom() - 25.0, q.w, 15.0), 10.5, 400, c.accent);
        }
    }
}

fn sun_and_moon(ui: &mut Ui, r: Rect, w: &Weather, now: i64) {
    let (st, c) = (ui.st, ui.c);
    let cols = r.columns(2, GAP);
    let clock = |t: Option<i64>| t.map_or("–".to_string(), |t| st.clock(minutes(t)));
    let (sun, moon_card) = (cols[0], cols[1]);
    ui.card(sun);
    let day = w.coming(now).first();
    let (rise, set) = (day.and_then(|d| d.sunrise), day.and_then(|d| d.sunset));
    let (x, y, radius) = (sun.cx(), sun.y + 78.0, 58.0);
    // The way of the sun is the upper half of a circle: from nine o'clock to three.
    ui.p.arc(x, y, radius, 4.0, 0.75, 1.25, c.track);
    if let (Some(a), Some(b)) = (rise, set) {
        let gone = ((now - a) as f32 / (b - a).max(1) as f32).clamp(0.0, 1.0);
        ui.p.arc(x, y, radius, 4.0, 0.75, 0.75 + gone / 2.0, c.warn);
        if (a..=b).contains(&now) {
            let (s, k) = (gone * std::f32::consts::PI).sin_cos();
            ui.p.circle(x - radius * k, y - radius * s, 7.0, c.warn);
        }
        ui.center(&span(b - a), rect(sun.x, y - 26.0, sun.w, 18.0), 13.0, 600, c.text);
    }
    ui.center(tr("Daylight"), rect(sun.x + 42.0, y - 9.0, sun.w - 84.0, 16.0), 11.0, 400, c.dim);
    for (t, x) in [(rise, x - radius), (set, x + radius)] {
        ui.center(&clock(t), rect(x - 32.0, y + 14.0, 64.0, 16.0), 11.5, 600, c.dim);
    }
    ui.card(moon_card);
    let q = moon_card.inset(13.0, 0.0);
    let p = moon(now - w.offset);
    let phase = moon_phase(p);
    // South of the equator it is seen the other way up.
    let town = st.cfg.weather.town.as_ref();
    let south = town.is_some_and(|t| t.lat < 0.0);
    let face = ["🌑", "🌒", "🌓", "🌔", "🌕", "🌖", "🌗", "🌘"][if south { (8 - phase) % 8 } else { phase }];
    ui.p.text(face, rect(q.x, q.y + 11.0, q.w, 40.0), Ui::style(30.0, 400, c.text, Align::Center));
    ui.center(word(PHASES, phase), rect(q.x - 6.0, q.y + 53.0, q.w + 12.0, 18.0), 12.5, 600, c.text);
    let lit = (1.0 - (p * std::f64::consts::TAU).cos()) / 2.0;
    ui.center(&tr("{} lit").replace("{}", &percent(lit as f32)), rect(q.x, q.y + 71.0, q.w, 16.0), 11.0, 400, c.dim);
    if let Some(t) = town {
        let (up, down) = moon_times(Date::of(now).at(0) - w.offset, t.lat, t.lon);
        let line = format!("↑ {}   ↓ {}", clock(up.map(|t| t + w.offset)), clock(down.map(|t| t + w.offset)));
        ui.center(&line, rect(q.x, q.y + 92.0, q.w, 16.0), 11.5, 600, c.dim);
    }
}

// The days to come.

/// What an opened day adds.
const OPEN: f32 = HOURS + GAP + TILE * 2.0 + GAP + 14.0;

fn days(ui: &mut Ui, mut a: Rect, w: &Weather) {
    let (st, c) = (ui.st, ui.c);
    let now = there(st, w);
    let all = w.coming(now);
    let (lo, hi) = all.iter().fold((f32::MAX, f32::MIN), |m, d| (m.0.min(d.low), m.1.max(d.high)));
    for d in all {
        let r = a.cut_top(DAY_ROW);
        let open = st.forecast_day == Some(d.date);
        let name = if d.date == Date::of(now) { tr("Today").to_string() } else { capital(weekday(d.date.weekday())) };
        let mut q = r.inset(10.0, 0.0);
        if open {
            ui.p.fill(r.inset(0.0, 2.0), 12.0, c.card);
        }
        ui.p.icon(if open { g::UP } else { g::DOWN }, q.cut_right(14.0), 10.0, c.faint);
        q.cut_right(4.0);
        let mut n = q.cut_left(126.0);
        ui.right(&d.date.d.to_string(), n.cut_right(20.0), 12.0, 400, c.faint);
        ui.text(&name, n, 13.0, if open { 600 } else { 400 }, c.text);
        ui.p.text(sky_glyph(d.sky, true), q.cut_left(34.0), Ui::style(15.0, 400, c.text, Align::Center));
        let wet = q.cut_left(34.0);
        if let Some(p) = d.chance.filter(|p| *p >= 10.0) {
            ui.center(&percent(p / 100.0), wet, 11.0, 400, c.accent);
        }
        ui.right(&degrees(st, d.low), q.cut_left(32.0), 12.5, 400, c.dim);
        ui.right(&degrees(st, d.high), q.cut_right(32.0), 12.5, 600, c.text);
        let b = rect(q.x + 9.0, q.cy() - 2.5, q.w - 12.0, 5.0);
        let k = (hi - lo).max(1.0);
        ui.p.fill(b, 2.5, c.track);
        ui.p.fill_gradient(rect(b.x + b.w * (d.low - lo) / k, b.y, (b.w * (d.high - d.low) / k).max(5.0), 5.0), 2.5, &[(0.0, c.accent), (1.0, c.warn)], true);
        let s = ui.spot(r.inset(0.0, 2.0), &format!("{name} {}", d.date.d), 12.0, Act::ForecastDay(d.date));
        s.role = Role::Toggle(open);
        s.detail = format!("{}, {} / {}", sky_name(d.sky), degrees(st, d.low), degrees(st, d.high));
        if open {
            let mut o = a.cut_top(OPEN);
            o.cut_top(4.0);
            hours(ui, o.cut_top(HOURS), w.on(d.date));
            o.cut_top(GAP);
            let wet = match d.snow.filter(|s| *s >= 0.1) {
                Some(s) => tile(tr("Snow"), Some(snow(st, s)), String::new()),
                None => tile(tr("Rain"), d.rain.map(|v| amount(st, v)), String::new()),
            };
            let more = d.gust.map_or(String::new(), |v| gusts(st, v));
            let sun = d.sunrise.zip(d.sunset).map(|(a, b)| format!("{} – {}", st.clock(minutes(a)), st.clock(minutes(b))));
            let t: Vec<Tile> = [
                wet,
                tile(tr("Wind"), d.wind.map(|v| speed(st, v)), more),
                tile(tr("UV index"), d.uv.map(|v| number(v, 0)), d.uv.map_or(String::new(), |v| word(UV, uv_level(v)).into())),
                tile(tr("Daylight"), sun, String::new()),
            ]
            .into_iter()
            .flatten()
            .collect();
            tiles(ui, o, &t);
        }
    }
}

// The air.

const SPACE: f32 = 10.0 + TILE;
fn list_height(n: usize) -> f32 {
    if n == 0 {
        0.0
    } else {
        10.0 + 34.0 + n as f32 * LINE + 8.0
    }
}
/// A card with a title and a bar for each: name, value, how much of the bar, colour.
fn bars(ui: &mut Ui, a: &mut Rect, title: &str, unit: &str, all: &[(&str, String, f32, Color)]) {
    if all.is_empty() {
        return;
    }
    let c = ui.c;
    a.cut_top(10.0);
    let r = a.cut_top(list_height(all.len()) - 10.0);
    ui.card(r);
    let mut q = r.inset(14.0, 0.0);
    let mut h = q.cut_top(34.0);
    let wide = ui.p.measure(unit, 11.5, 400) + 4.0;
    ui.right(unit, h.cut_right(wide), 11.5, 400, c.faint);
    ui.text(title, h, 12.5, 600, c.dim);
    for (name, value, v, col) in all {
        let mut l = q.cut_top(LINE);
        ui.text(name, l.cut_left(104.0), 12.5, 400, c.text);
        ui.right(value, l.cut_right(44.0), 12.5, 600, c.text);
        let b = rect(l.x + 4.0, l.cy() - 2.5, l.w - 8.0, 5.0);
        ui.p.fill(b, 2.5, c.track);
        if *v > 0.0 {
            ui.p.fill(rect(b.x, b.y, (b.w * v.min(1.0)).max(5.0), 5.0), 2.5, *col);
        }
    }
}
fn air(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(now) = &st.air else {
        ui.empty(a, g::LEAF, tr("Asking…"), "Open-Meteo");
        return;
    };
    match &now.air {
        None => ui.empty(a.cut_top(120.0), g::OFFLINE, tr("No answer"), tr("It is asked again when you come back here")),
        Some(air) => {
            let r = a.cut_top(84.0);
            ui.card(r);
            let mut q = r.inset(16.0, 0.0);
            let ring = q.cut_left(56.0);
            q.cut_left(16.0);
            let (value, level, full, name, words) = match now.european {
                true => (air.europe, air.europe.map(europe_level), 100.0, tr("European air quality index"), EUROPE),
                false => (air.us, air.us.map(us_level), 300.0, tr("US air quality index"), US),
            };
            let v = value.unwrap_or(0.0);
            ui.p.ring(ring.cx(), ring.cy(), 25.0, 6.0, v / full, level.map_or(c.track, |l| level_color(&c, l)), c.track);
            ui.center(&value.map_or("–".into(), |v| number(v, 0)), ring, 15.0, 600, c.text);
            ui.text(level.map_or("–", |l| word(words, l)), rect(q.x, r.cy() - 22.0, q.w, 24.0), 17.0, 600, c.text);
            ui.text(name, rect(q.x, r.cy() + 3.0, q.w, 18.0), 12.0, 400, c.dim);
            let parts: Vec<_> = POLLUTANTS
                .iter()
                .zip(air.parts)
                .filter_map(|(p, v)| {
                    let v = v?;
                    // There are no bands for carbon monoxide; the WHO asks for less than 4 mg on a day.
                    let (full, col) = p.2.map_or((4000.0, c.accent), |b| (b[4], level_color(&c, part_level(&b, v))));
                    Some((p.1, number(v, if v < 10.0 { 1 } else { 0 }), v / full, col))
                })
                .collect();
            bars(ui, &mut a, tr("Pollutants"), "µg/m³", &parts);
            // How much is a lot differs from plant to plant and from person to person, so there is a bar and no verdict.
            let pollen: Vec<_> = air.pollen.iter().enumerate().filter_map(|(i, v)| v.map(|v| (word(PLANTS, i), number(v, 0), v / 100.0, c.accent))).collect();
            bars(ui, &mut a, tr("Pollen"), tr("grains/m³"), &pollen);
        }
    }
    if let Some(kp) = now.kp {
        a.cut_top(10.0);
        let storm = storm(kp);
        let lat = st.cfg.weather.town.as_ref().map_or(0.0, |t| t.lat);
        let t = [
            Tile { label: tr("Geomagnetic activity"), value: format!("Kp {}", number(kp, 1)), more: format!("G{storm}") },
            Tile { label: tr("Aurora on a clear night"), value: percent(aurora(kp, lat) / 100.0), more: String::new() },
        ];
        tiles(ui, a, &t);
    }
}

// The past.

const CHART: f32 = 132.0;
const RAIN: f32 = 74.0;

fn gone(st: &State, all: &[Gone]) -> Vec<Tile> {
    let on = |m: Option<(Date, f32)>, show: &dyn Fn(f32) -> String| m.map(|(d, v)| (show(v), day_month(d)));
    let pair = |label, m: Option<(String, String)>| m.and_then(|(v, d)| tile(label, Some(v), d));
    let mean = all.iter().map(|d| d.mean).sum::<f32>() / all.len().max(1) as f32;
    let sum = |f: fn(&Gone) -> Option<f32>| all.iter().any(|d| f(d).is_some()).then(|| all.iter().filter_map(f).sum::<f32>());
    let wet = all.iter().filter(|d| d.rain.is_some_and(|r| r >= 1.0)).count();
    [
        tile(tr("Average"), Some(degrees(st, mean)), String::new()),
        tile(tr("Sunshine"), sum(|d| d.sun).map(|s| span((s / all.len() as f32) as i64)), tr("a day").into()),
        pair(tr("Warmest day"), on(most(all, |d| Some(d.high)), &|v| degrees(st, v))),
        pair(tr("Coldest night"), on(most(all, |d| Some(-d.low)), &|v| degrees(st, -v))),
        tile(tr("Rain and snow"), sum(|d| d.rain).map(|v| amount(st, v)), plural(wet as u64, "wet day", "wet days")),
        pair(tr("Wettest day"), on(most(all, |d| d.rain).filter(|m| m.1 > 0.0), &|v| amount(st, v))),
        pair(tr("Strongest gust"), on(most(all, |d| d.gust), &|v| speed(st, v))),
    ]
    .into_iter()
    .flatten()
    .collect()
}
fn past(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let (stretch, back) = st.stretch;
    let choices = [(Stretch::Week, tr("Week")), (Stretch::Month, tr("Month")), (Stretch::Year, tr("Year"))];
    ui.segments(a.cut_top(32.0), &choices.map(|(s, l)| (l.to_string(), s == stretch, Act::Past(s, 0))));
    let mut h = a.cut_top(40.0);
    ui.icon_button(h.cut_left(30.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), Act::Past(stretch, back + 1));
    let later = h.cut_right(30.0);
    if back > 0 {
        ui.icon_button(later.center(28.0, 28.0), g::RIGHT, tr("Later"), Act::Past(stretch, back - 1));
    }
    let (from, to) = st.stretch_dates();
    let name = |d: Date| match stretch {
        Stretch::Year => month_year(d),
        _ if d.y != st.today().y => format!("{} {}", day_month(d), d.y),
        _ => day_month(d),
    };
    ui.center(&format!("{} – {}", name(from), name(to)), h, 13.0, 600, c.text);
    let all = match &st.past {
        None => return ui.empty(a, g::CLOCK, tr("Asking…"), "Open-Meteo"),
        Some(p) if p.len() < 2 => return ui.empty(a, g::OFFLINE, tr("No answer"), tr("It is asked again when you come back here")),
        Some(p) => p,
    };
    let r = a.cut_top(CHART);
    a.cut_top(10.0);
    ui.card(r);
    let (lo, hi) = all.iter().fold((f32::MAX, f32::MIN), |m, d| (m.0.min(d.low), m.1.max(d.high)));
    let at = |t: f32| (t - lo) / (hi - lo).max(1.0);
    let zone = rect(r.x + 46.0, r.y + 18.0, r.w - 62.0, r.h - 36.0);
    for (of, col) in [((|d| d.high) as fn(&Gone) -> f32, c.warn), (|d| d.low, c.accent)] {
        ui.p.chart(zone, &thin(&all.iter().map(|d| at(of(d))).collect::<Vec<_>>(), 52), 2.0, col, false);
    }
    // Averaged over a week each, the lines no longer reach the ends; the numbers are those of the days.
    ui.right(&degrees(st, hi), rect(r.x, zone.y - 8.0, 38.0, 16.0), 11.5, 600, c.dim);
    ui.right(&degrees(st, lo), rect(r.x, zone.bottom() - 8.0, 38.0, 16.0), 11.5, 600, c.dim);
    let r = a.cut_top(RAIN);
    a.cut_top(10.0);
    ui.card(r);
    let rain = thin(&all.iter().map(|d| d.rain.unwrap_or(0.0)).collect::<Vec<_>>(), 52);
    let top = rain.iter().copied().fold(0.0, f32::max).max(1.0);
    let zone = rect(r.x + 46.0, r.y + 12.0, r.w - 62.0, r.h - 24.0);
    ui.p.text(sky_glyph(Sky::Rain, true), rect(r.x + 8.0, r.y, 32.0, r.h), Ui::style(15.0, 400, c.text, Align::Center));
    let step = zone.w / rain.len() as f32;
    for (i, v) in rain.iter().enumerate() {
        let w = (step * 0.62).clamp(2.0, 14.0);
        let h = (zone.h * v / top).max(2.0);
        ui.p.fill(rect(zone.x + (i as f32 + 0.5) * step - w / 2.0, zone.bottom() - h, w, h), w / 2.0, if *v > 0.0 { c.accent } else { c.track });
    }
    tiles(ui, a, &gone(st, all));
}

// Warnings.

fn warning_height(ui: &Ui, w: &Warning, width: f32) -> f32 {
    let q = width - 34.0;
    let text = if w.text.is_empty() { 0.0 } else { 8.0 + ui.p.height(&w.text, 12.5, 400, q) };
    13.0 + ui.p.height(&w.title, 14.0, 600, q).max(20.0) + 18.0 + text + 14.0 + GAP
}
fn warning(ui: &mut Ui, r: Rect, w: &Warning) {
    let c = ui.c;
    ui.card(r);
    ui.p.fill(rect(r.x + 9.0, r.y + 14.0, 4.0, r.h - 28.0), 2.0, warning_color(&c, w.level));
    let mut q = rect(r.x + 22.0, r.y + 13.0, r.w - 34.0, r.h - 27.0);
    let h = ui.p.height(&w.title, 14.0, 600, q.w).max(20.0);
    ui.p.text(&w.title, q.cut_top(h), smooth_compose::TextStyle { size: 14.0, weight: 600, align: Align::Left, color: c.text, wrap: true });
    ui.text(&until(ui.st, w), q.cut_top(18.0), 12.0, 400, c.dim);
    q.cut_top(8.0);
    if !w.text.is_empty() {
        ui.para(&w.text, q, 12.5, c.dim);
    }
}
