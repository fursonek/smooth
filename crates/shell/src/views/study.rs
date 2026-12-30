//! Native focus controls. Digits and tick marks share a cylindrical projection.
use crate::{
    focus::{minutes, Drum},
    state::{Act, Field, State, What},
    ui::*,
};
use smooth_compose::{painter::Shared, Align};
use smooth_core::{color::Color, date::countdown, i18n::tr, rect, Rect};
use std::time::Instant;

fn glass(ui: &mut Ui, b: Rect, color: Color, icon: char, text: &str, act: Act) {
    let radius = b.h / 2.0;
    let light = Color::WHITE;
    let deep = color.mix(Color::BLACK, 0.10);
    ui.p.fill(b.offset(0.0, 1.0), radius, deep.alpha(0.10));
    ui.p.fill_gradient(b, radius, &[(0.0, color.mix(light, 0.16).alpha(0.95)), (0.55, color.alpha(0.94)), (1.0, deep.alpha(0.94))], false);
    ui.p.stroke(b, radius, 0.8, deep.alpha(0.18));
    ui.p.stroke(b.inset(0.8, 0.8), radius, 0.8, light.alpha(0.24));
    let hi = rect(b.x + 5.0, b.y + 2.0, b.w - 10.0, b.h * 0.42);
    ui.p.fill_gradient(hi, hi.h / 2.0, &[(0.0, light.alpha(0.14)), (1.0, light.alpha(0.0))], false);
    let label = if b.w > b.h * 1.5 { text } else { "" };
    let w = if label.is_empty() { 0.0 } else { ui.p.measure(label, 13.0, 600) + 6.0 };
    let mut line = b.center(16.0 + w, b.h);
    let glyph = line.cut_left(16.0).offset(0.6, 0.0);
    ui.p.icon(icon, glyph, if w == 0.0 { 13.5 } else { 12.5 }, light);
    if w > 0.0 {
        line.cut_left(5.0);
        ui.center(label, line, 13.0, 600, light);
    }
    ui.spot(b, text, radius, act);
}

fn wheel(ui: &mut Ui, r: Rect, drum: Drum, small: bool) {
    let (st, c) = (ui.st, ui.c);
    let ink = c.accent;
    let n = minutes(st, drum.work());
    let offset = st.study.offsets[drum as usize];
    let center = if drum == Drum::Hour { (n / 60) as f32 + offset } else { n as f32 + offset };
    let editing = st.study.entry.as_ref().filter(|e| e.drum == drum);
    let opens = small;
    let small = small || r.h < 60.0;
    let radius = if small { 9.0 } else { 15.0 };
    let black = Color::BLACK;
    let white = Color::WHITE;
    let face = if c.dark { c.raised.mix(white, 0.045) } else { white.mix(ink, 0.035) };
    ui.p.fill(r.offset(0.0, 0.9), radius, white.alpha(if c.dark { 0.1 } else { 0.8 }));
    ui.p.fill(r, radius, face);
    let shade = if c.dark { 0.47 } else { 0.19 };
    ui.p.fill_gradient(
        r,
        radius,
        &[(0.0, black.alpha(shade)), (0.09, black.alpha(shade * 0.46)), (0.34, black.alpha(0.0)), (0.61, black.alpha(0.0)), (0.85, black.alpha(shade * 0.34)), (1.0, black.alpha(shade))],
        false,
    );
    ui.p.fill_gradient(r, radius, &[(0.0, black.alpha(0.11)), (0.08, black.alpha(0.0)), (0.92, black.alpha(0.0)), (1.0, black.alpha(0.10))], true);
    let band = r.center(r.w - 5.0, if small { 20.0 } else { 34.0 });
    ui.p.fill(band, 6.0, ink.alpha(0.08 + offset.abs().min(1.0) * 0.07));
    let pitch = if small { 17.0 } else { 30.0 };
    let depth = if small { 19.5 } else { r.h * 0.485 };
    let unit: f32 = pitch / depth;
    ui.p.clip(r.inset(1.5, 1.0));
    for i in -14..=14 {
        let angle = (i as f32 / 4.0 - center.fract()) * unit;
        if angle.abs() > 1.45 {
            continue;
        }
        let y = r.cy() + depth * angle.sin();
        let length = if i % 4 == 0 {
            if small {
                3.5
            } else {
                7.0
            }
        } else {
            if small {
                1.5
            } else {
                3.0
            }
        };
        let inset = if small { 3.0 } else { 6.0 };
        for x in [r.x + inset, r.right() - inset - length] {
            ui.p.fill(rect(x, y - 0.55, length, 1.1), 0.5, ink.alpha(angle.cos() * if i % 4 == 0 { 0.62 } else { 0.25 }));
        }
    }
    for k in -4..=4 {
        let item = center.floor() as i64 + k;
        let angle = (item as f32 - center) * unit;
        if angle.abs() > 1.49 {
            continue;
        }
        let v = match drum {
            Drum::Hour if (0..=4).contains(&item) => item,
            Drum::Minute if (1..=240).contains(&item) => item % 60,
            Drum::Rest if (1..=60).contains(&item) => item,
            _ => continue,
        };
        let cos = angle.cos();
        let y = r.cy() + depth * angle.sin();
        let main = angle.abs() < unit * 0.51;
        if main && editing.is_some() {
            continue;
        }
        let size = if small {
            16.0
        } else if main {
            23.0
        } else {
            19.0
        };
        let color = if main { c.text } else { c.dim.alpha(cos.powi(2) * 0.85) };
        let style = Ui::style(size, if main { 650 } else { 450 }, color, Align::Center);
        ui.p.drum_text(&format!("{v:02}"), rect(r.x, y - 16.0, r.w, 32.0), style, cos.max(0.12));
    }
    if let Some(e) = editing {
        let size = if small { 16.0 } else { 23.0 };
        let w = ui.p.measure(&e.digits, size, 650);
        let field = band.center((w + 12.0).max(24.0), band.h - 2.0);
        if e.selected {
            ui.p.fill(field, 5.0, ink.alpha(0.22));
        }
        ui.center(&e.digits, band, size, 650, c.text);
        if !e.selected {
            ui.p.fill(rect(band.cx() + w / 2.0 + 1.5, band.cy() - size * 0.50, 1.6, size), 0.8, ink);
        }
        ui.p.stroke(band, 6.0, 1.3, ink.alpha(0.85));
    }
    ui.p.unclip();
    ui.p.stroke(r, radius, 0.9, black.alpha(if c.dark { 0.42 } else { 0.14 }));
    let shine = rect(r.x + 3.0, band.y + 0.6, r.w - 6.0, band.h * 0.38);
    ui.p.fill_gradient(shine, 4.0, &[(0.0, white.alpha(0.31)), (1.0, white.alpha(0.0))], false);
    let title = match drum {
        Drum::Hour => tr("Hour drum"),
        Drum::Minute => tr("Minute drum"),
        Drum::Rest => tr("Break duration"),
    };
    let s = ui.spot(r, &format!("{title} {:02}", center.round() as i64), radius, Act::Dial(drum, opens));
    s.glow = None;
    s.detail = tr("Scroll to adjust, click to expand").into();
}

fn pair(ui: &mut Ui, r: Rect, small: bool) {
    let gap = if small { 12.0 } else { 18.0 };
    let w = (r.w - gap) * 0.5;
    wheel(ui, rect(r.x, r.y, w, r.h), Drum::Hour, small);
    wheel(ui, rect(r.right() - w, r.y, w, r.h), Drum::Minute, small);
    for dir in [-1.0, 1.0] {
        ui.p.circle(r.cx(), r.cy() + dir * if small { 3.0 } else { 5.0 }, if small { 1.25 } else { 1.85 }, ui.c.dim);
    }
    if small {
        ui.spot(r.center(gap, r.h), tr("Focus duration"), 3.0, Act::Dial(Drum::Minute, true)).glow = None;
    }
}

pub fn compact(ui: &mut Ui, mut r: Rect) {
    let play = r.cut_right(34.0);
    r.cut_right(7.0);
    pair(ui, r, true);
    glass(ui, play, ui.c.accent, g::PLAY, tr("Start focus"), Act::Focus);
}

pub fn row(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let alarm = a.cut_left(34.0);
    if st.drafts.get(&Field::Timer).is_some_and(|t| !t.composing() && smooth_core::quickadd::duration(&t.text).is_some()) {
        ui.icon_button(alarm, g::PLAY, tr("Set a timer"), Act::Submit(Field::Timer));
    } else {
        ui.icon_button(alarm, g::TIMER, tr("Set a timer"), Act::RegularTimer);
    }
    a.cut_left(7.0);
    for (i, n) in st.cfg.home.focus_presets.into_iter().enumerate() {
        let b = a.cut_left(55.0).inset(0.0, 1.0);
        ui.p.fill(b, 11.0, c.track);
        ui.p.stroke(b, 11.0, 0.8, c.line);
        ui.center(&format!("{n}"), b, 15.0, 600, c.text);
        let s = ui.spot(b, &format!("{} {n} {}", tr("Focus"), tr("min")), 11.0, Act::Preset(i));
        s.alt = Act::StorePreset(i);
        s.tip = Some(format!("{} {n} {} · {}", tr("Focus"), tr("min"), tr("Right-click a shortcut to save the current duration.")));
        a.cut_left(7.0);
    }
    let mut right = a.cut_right(187.0);
    let play = right.cut_right(37.0).center(34.0, 34.0);
    right.cut_right(10.0);
    pair(ui, right.center(right.w, 40.0), true);
    glass(ui, play, c.accent, g::PLAY, tr("Start focus"), Act::Focus);
}

pub fn picker(ui: &mut Ui) {
    let c = ui.c;
    ui.icon_button(rect(14.0, 12.0, 32.0, 32.0), g::BACK, tr("Back"), Act::Picker(false));
    ui.center(tr("Focus"), rect(52.0, 12.0, 276.0, 32.0), 18.0, 650, c.text);
    ui.center(tr("Focus duration"), rect(19.0, 47.0, 213.0, 22.0), 13.0, 600, c.text);
    ui.center(tr("Break duration"), rect(258.0, 47.0, 102.0, 22.0), 13.0, 600, c.text);
    pair(ui, rect(19.0, 74.0, 213.0, 132.0), false);
    wheel(ui, rect(258.0, 74.0, 102.0, 132.0), Drum::Rest, false);
    ui.center(tr("Drag or scroll to set minutes"), rect(12.0, 208.0, 356.0, 26.0), 11.5, 400, c.dim);
    glass(ui, rect(109.0, 236.0, 162.0, super::bar::H), c.accent, g::PLAY, tr("Start focus"), Act::Focus);
}

pub fn details(ui: &mut Ui, r: Rect) {
    let Some(t) = &ui.st.study.timer else { return };
    let c = ui.c;
    let paused = t.paused.is_some();
    let ink = if paused { c.dim } else { c.accent };
    let left = t.left().as_secs_f32();
    let ring = rect(r.x + 17.0, r.cy() - 31.0, 62.0, 62.0);
    ui.p.fill_gradient(r, 16.0, &[(0.0, ink.alpha(0.1)), (0.8, ink.alpha(0.0))], true);
    ui.p.circle(ring.cx(), ring.cy(), 25.5, ink.alpha(0.09));
    ui.p.ring(ring.cx(), ring.cy(), 29.0, 4.2, left / t.total.max(1) as f32, ink, c.track);
    ui.p.icon(if t.focus { g::FOCUS } else { g::CLOCK }, ring, 22.0, ink);
    let label = if paused {
        tr("Paused")
    } else if t.focus {
        tr("Focus")
    } else {
        tr("Break")
    };
    let desc = format!("{label}  ·  {} {}", t.total / 60, tr("min"));
    let x = ring.right() + 16.0;
    ui.text(&desc, rect(x, r.y + 8.0, 186.0, 18.0), 12.0, 600, ink);
    ui.text(&countdown(left.ceil() as i64), rect(x - 1.0, r.cy() - 22.0, 180.0, 39.0), 30.0, 650, c.text);
    let end = smooth_core::date::minutes(smooth_platform::util::local_now() + left.ceil() as i64);
    let subtitle = if paused { tr("Paused").to_string() } else { tr("Ends at {}").replace("{}", &ui.st.clock(end)) };
    ui.text(&subtitle, rect(x, r.bottom() - 29.0, 180.0, 20.0), 12.0, 400, c.dim);
    ui.icon_button(rect(r.right() - 155.0, r.cy() - 16.0, 32.0, 32.0), g::TIMER, tr("Set a timer"), Act::RegularTimer);
    glass(ui, rect(r.right() - 111.0, r.cy() - 21.0, 42.0, 42.0), ink, if paused { g::PLAY } else { g::PAUSE }, if paused { tr("Resume") } else { tr("Pause") }, Act::StudyPause);
    let stop = rect(r.right() - 59.0, r.cy() - 21.0, 42.0, 42.0);
    ui.p.fill(stop, 21.0, c.track);
    ui.p.fill(stop.center(13.0, 13.0), 3.0, c.dim);
    ui.spot(stop, tr("End"), 21.0, Act::StudyStop);
}

pub fn running_width(st: &State, sh: &Shared) -> f32 {
    let Some(t) = &st.study.timer else { return 168.0 };
    let phase = if t.focus { tr("Focus") } else { tr("Break") };
    let left = t.left().as_secs_f32().ceil() as i64;
    let like = if t.total >= 3600 { "8:88:88" } else { "88:88" };
    let text_w = sh
        .measure(phase, 10.0, 600, None)
        .0
        .max(sh.measure(tr("Paused"), 10.0, 600, None).0)
        .max(sh.measure(&countdown(left), 15.0, 650, None).0)
        .max(sh.measure(like, 15.0, 650, None).0)
        .ceil()
        .max(48.0);
    7.0 + 26.0 + 9.0 + text_w + 12.0 + 26.0 + 5.0 + 26.0 + 7.0
}

pub fn running(ui: &mut Ui, r: Rect) {
    let Some(t) = &ui.st.study.timer else { return };
    let c = ui.c;
    let paused = t.paused.is_some();
    let ink = if paused { c.dim } else { c.accent };
    let radius = r.h / 2.0;
    if paused {
        ui.p.fill_gradient(r, radius, &[(0.0, c.dim.alpha(0.06)), (0.6, c.dim.alpha(0.0)), (1.0, c.dim.alpha(0.0))], true);
    } else {
        ui.p.fill_gradient(
            r,
            radius,
            &[(0.0, ink.alpha(if c.dark { 0.16 } else { 0.11 })), (0.6, ink.alpha(if c.dark { 0.03 } else { 0.02 })), (1.0, ink.alpha(0.0))],
            true,
        );
    }
    let left = t.left().as_secs_f32();
    let ring = rect(r.x + 7.0, r.cy() - 13.0, 26.0, 26.0);
    ui.p.circle(ring.cx(), ring.cy(), 9.2, ink.alpha(if paused { 0.08 } else if c.dark { 0.16 } else { 0.11 }));
    ui.p.ring(ring.cx(), ring.cy(), 11.6, 2.2, left / t.total.max(1) as f32, ink, ink.alpha(if c.dark { 0.18 } else { 0.15 }));
    ui.p.icon(if t.focus { g::FOCUS } else { g::CLOCK }, ring, 11.0, ink);
    let ring_act = if ui.st.cfg.home.focus_dial { Act::Toggle(What::StudyDial) } else { Act::Toggle(What::Home) };
    let ring_tip = if ui.st.cfg.home.focus_dial { tr("Watch dial") } else { tr("Details") };
    ui.spot(ring, ring_tip, 13.0, ring_act);
    let label = if paused {
        tr("Paused")
    } else if t.focus {
        tr("Focus")
    } else {
        tr("Break")
    };
    let text_w = (r.w - 42.0 - 76.0).max(48.0);
    ui.text(label, rect(r.x + 42.0, r.cy() - 14.5, text_w, 12.0), 10.0, 600, ink);
    ui.text(&countdown(left.ceil() as i64), rect(r.x + 41.0, r.cy() - 2.0, text_w + 1.0, 17.0), 15.0, 650, if paused { c.dim } else { c.text });
    let pause = rect(r.right() - 64.0, r.cy() - 13.0, 26.0, 26.0);
    let stop = rect(r.right() - 33.0, r.cy() - 13.0, 26.0, 26.0);
    let mid = rect(ring.right() + 2.0, r.y + 3.0, (pause.x - ring.right() - 4.0).max(20.0), r.h - 6.0);
    ui.spot(mid, tr("Open details"), 8.0, Act::Toggle(What::Home)).glow = None;
    if paused {
        ui.p.fill(pause, 13.0, c.accent);
        ui.p.stroke(pause, 13.0, 0.8, Color::WHITE.alpha(if c.dark { 0.18 } else { 0.25 }));
        ui.p.icon(g::PLAY, pause.offset(0.7, 0.0), 10.5, c.on_accent);
    } else {
        ui.p.fill(pause, 13.0, ink.alpha(if c.dark { 0.20 } else { 0.13 }));
        ui.p.stroke(pause, 13.0, 0.8, ink.alpha(if c.dark { 0.30 } else { 0.22 }));
        ui.p.icon(g::PAUSE, pause, 10.5, ink);
    }
    ui.spot(pause, if paused { tr("Resume") } else { tr("Pause") }, 13.0, Act::StudyPause);
    ui.p.fill(stop, 13.0, if c.dark { c.track } else { Color::BLACK.alpha(0.06) });
    ui.p.stroke(stop, 13.0, 0.8, c.line);
    ui.p.fill(stop.center(8.0, 8.0), 2.2, c.dim);
    ui.spot(stop, tr("End"), 13.0, Act::StudyStop);
}

pub fn prompt(ui: &mut Ui, r: Rect, done: bool) {
    let c = ui.c;
    let ink = c.accent;
    ui.p.fill_gradient(
        r,
        26.0,
        &[(0.0, ink.alpha(if c.dark { 0.15 } else { 0.10 })), (0.48, ink.alpha(0.0)), (1.0, ink.alpha(0.0))],
        false,
    );
    let icon = rect(r.x + 16.0, r.y + 13.0, 29.0, 29.0);
    ui.p.circle(icon.cx(), icon.cy(), 14.5, ink.alpha(if c.dark { 0.20 } else { 0.14 }));
    ui.p.stroke(icon, 14.5, 0.8, ink.alpha(if c.dark { 0.32 } else { 0.22 }));
    ui.p.icon(g::CHECK, icon, 15.0, ink);
    ui.text(if done { tr("Focus complete") } else { tr("Time to study again") }, rect(r.x + 54.0, r.y + 11.0, 218.0, 33.0), 16.0, 650, c.text);
    ui.icon_button(rect(r.right() - 43.0, r.y + 12.0, 30.0, 30.0), g::CLOSE, tr("End"), Act::StudyStop);
    let mut strip = rect(r.x + 15.0, r.y + 53.0, r.w - 30.0, 62.0);
    ui.p.fill(strip, 16.0, c.card);
    ui.p.stroke(strip, 16.0, 0.8, c.line);
    strip = strip.inset(12.0, 8.0);
    ui.text(if done { tr("Break duration") } else { tr("Focus duration") }, strip.cut_left(105.0), 13.5, 600, c.text);
    if done {
        ui.right(tr("min"), strip.cut_right(33.0), 12.0, 500, c.dim);
        wheel(ui, strip.cut_right(85.0), Drum::Rest, false);
    } else {
        pair(ui, strip.cut_right(156.0), false);
    }
    let side = rect(r.x + 16.0, r.y + 129.0, 140.0, 37.0);
    ui.button(side, None, if done { tr("Keep focusing") } else { tr("Another break") }, Kind::Normal, Act::StudyStart(done));
    glass(ui, rect(r.x + 165.0, r.y + 129.0, 151.0, 37.0), ink, g::PLAY, if done { tr("Start break") } else { tr("Back to study") }, Act::StudyStart(!done));
}

fn draw_liquid_wave(p: &smooth_compose::Painter, area: Rect, cx: f32, cy: f32, radius: f32, level: f32, phase: f32, boost: f32, slosh: f32, ink: Color, dark: bool) {
    let level = level.clamp(0.04, 0.94);
    let y0 = cy + radius * (1.0 - 2.0 * level);
    let steps = 56usize;
    let draw_layer = |amp: f32, freq: f32, layer_phase: f32, tilt: f32, col: Color| {
        let mut poly = Vec::with_capacity((steps + 1) * 2);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let dx = -radius + 2.0 * radius * t;
            let span = (radius * radius - dx * dx).max(0.0).sqrt();
            let y_top = cy - span;
            let y_bot = cy + span;
            let wave = amp * (layer_phase + dx * freq).sin() + amp * 0.38 * (layer_phase * 1.45 - dx * freq * 1.75).cos() + dx * tilt;
            let y_surf = (y0 + wave).clamp(y_top, y_bot);
            poly.push((cx + dx - area.x, y_surf - area.y));
        }
        for i in (0..=steps).rev() {
            let t = i as f32 / steps as f32;
            let dx = -radius + 2.0 * radius * t;
            let y_bot = cy + (radius * radius - dx * dx).max(0.0).sqrt();
            poly.push((cx + dx - area.x, y_bot - area.y));
        }
        p.contours(&[poly], area, col);
    };
    let s = radius / 118.0;
    let amp = (4.0 + 6.4 * boost) * s;
    draw_layer(amp * 0.85, 0.036 / s.max(0.5), -phase * 0.82 + 1.4, -slosh * 0.55, ink.alpha(if dark { 0.14 } else { 0.10 }));
    draw_layer(amp, 0.044 / s.max(0.5), phase, slosh, ink.alpha(if dark { 0.25 } else { 0.18 }));
}

fn format_delta(secs: i64) -> String {
    let sign = if secs >= 0 { "+" } else { "-" };
    let abs = secs.unsigned_abs();
    if abs >= 60 && abs % 60 == 0 {
        format!("{sign}{}m", abs / 60)
    } else if abs >= 60 {
        format!("{sign}{}:{:02}", abs / 60, abs % 60)
    } else {
        format!("{sign}{abs}s")
    }
}

pub fn dial_sphere(ui: &mut Ui) {
    let c = ui.c;
    let a = ui.p.area();
    let d = a.w.min(a.h);
    let s = (d / 260.0).max(0.75);
    let (cx, cy) = (a.cx(), a.cy());

    let Some(t) = &ui.st.study.timer else {
        ui.p.circle(cx, cy, d / 2.0 - 12.0 * s, c.accent.alpha(if c.dark { 0.10 } else { 0.07 }));
        glass(ui, rect(cx - 26.0 * s, cy - 26.0 * s, 52.0 * s, 52.0 * s), c.accent, g::PLAY, tr("Start focus"), Act::Focus);
        return;
    };

    let paused = t.paused.is_some();
    let ink = if paused { c.dim } else { c.accent };
    let left = t.left().as_secs_f32();
    let real_progress = (left / t.total.max(1) as f32).clamp(0.0, 1.0);
    let sp = &ui.st.study.sphere;
    let progress = sp.shown_progress.unwrap_or(real_progress).clamp(0.0, 1.0);
    let turning = sp.active_glow > 0.05 || (sp.delta_until.is_some_and(|until| Instant::now() < until) && sp.delta_secs != 0);

    // Register outer rotary drag area first so child controls inside the sphere sit cleanly on top.
    let dial_spot = ui.spot(a, tr("Watch dial"), d / 2.0, Act::StudySphere);
    dial_spot.glow = None;
    dial_spot.detail = tr("Drag the ring or scroll to adjust").into();

    // Inner watch glass depth & dynamic sloshing liquid wave layer.
    let r_well = d / 2.0 - 10.0 * s;
    if ui.st.cfg.home.focus_dial_wave {
        draw_liquid_wave(ui.p, a, cx, cy, r_well, progress, sp.wave_phase, sp.wave_boost, sp.wave_slosh, ink, c.dark);
    }
    ui.p.circle(cx, cy, r_well - 24.0 * s, if c.dark { Color::BLACK.alpha(0.16) } else { Color::WHITE.alpha(0.18) });
    ui.p.arc(cx, cy, r_well, 1.2 * s, 0.0, 1.0, Color::WHITE.alpha(if c.dark { 0.16 } else { 0.45 }));

    // 60 rotating bezel ticks with proximity bloom near the progress head during spins.
    let r_outer = d / 2.0 - 12.0 * s;
    let knob_theta = (progress * std::f32::consts::TAU + sp.angle_offset).rem_euclid(std::f32::consts::TAU);
    let active_ticks = (progress * 60.0).round() as usize;
    for i in 0..60 {
        let major = i % 5 == 0;
        let theta = ((i as f32 / 60.0) * std::f32::consts::TAU + sp.angle_offset).rem_euclid(std::f32::consts::TAU);
        let dist = ((theta - knob_theta + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI).abs();
        let bloom = sp.active_glow * (1.0 - (dist / 0.55).clamp(0.0, 1.0)).powi(2);
        let len = (if major { 8.5 } else { 4.2 } + bloom * 4.5) * s;
        let w = (if major { 2.0 } else { 1.15 } + bloom * 0.9) * s;
        let (sin, cos) = theta.sin_cos();
        let x1 = cx + (r_outer - len) * sin;
        let y1 = cy - (r_outer - len) * cos;
        let x2 = cx + r_outer * sin;
        let y2 = cy - r_outer * cos;
        let base_col = if i < active_ticks {
            ink.alpha(if major { 0.90 } else { 0.48 })
        } else {
            c.dim.alpha(if major { 0.45 } else { 0.22 })
        };
        let col = if bloom > 0.01 { base_col.mix(Color::WHITE, bloom * 0.35) } else { base_col };
        ui.p.line(x1, y1, x2, y2, w, col);
    }

    // Watch countdown progress arc & luminous bezel knob.
    let r_arc = d / 2.0 - 29.0 * s;
    ui.p.arc(cx, cy, r_arc, 4.8 * s, 0.0, 1.0, ink.alpha(if c.dark { 0.18 } else { 0.14 }));
    ui.p.arc(cx, cy, r_arc, (5.0 + sp.active_glow * 1.4) * s, 0.0, progress.max(0.008), ink);
    let (ks, kc) = knob_theta.sin_cos();
    let (kx, ky) = (cx + r_arc * ks, cy - r_arc * kc);
    ui.p.circle(kx, ky, (7.4 + sp.active_glow * 3.0) * s, ink.alpha(0.28 + sp.active_glow * 0.14));
    ui.p.circle(kx, ky, (4.6 + sp.active_glow * 1.1) * s, ink);
    ui.p.circle(kx, ky, 2.0 * s, Color::WHITE.alpha(0.95));

    // Real-time sweeping second indicator inside the progress track.
    let sec_phase = ((60.0 - (left % 60.0)) % 60.0) / 60.0;
    let sec_theta = sec_phase * std::f32::consts::TAU;
    let (ss, sc) = sec_theta.sin_cos();
    let r_sec = r_arc - 9.0 * s;
    ui.p.line(cx + (r_sec - 4.5 * s) * ss, cy - (r_sec - 4.5 * s) * sc, cx + (r_sec + 1.5 * s) * ss, cy - (r_sec + 1.5 * s) * sc, 1.6 * s, ink.alpha(if paused { 0.35 } else { 0.90 }));
    ui.p.circle(cx + r_sec * ss, cy - r_sec * sc, 2.4 * s, ink.alpha(if paused { 0.40 } else { 0.95 }));

    // Minimal phase icon cleanly positioned at the top center well.
    ui.p.icon(if t.focus { g::FOCUS } else { g::CLOCK }, rect(cx - 12.0 * s, cy - 58.0 * s, 24.0 * s, 24.0 * s), 16.0 * s, ink.alpha(0.9));

    // Large center bold numbers: reflect current & newly rotated duration immediately without clutter.
    let num_size = (40.0 + sp.active_glow * 4.5) * s;
    let num_col = if paused {
        c.dim
    } else if turning {
        c.text.mix(ink, 0.32 * sp.active_glow.max(0.45))
    } else {
        c.text
    };
    ui.center(&countdown(left.ceil() as i64), rect(cx - 92.0 * s, cy - 28.0 * s, 184.0 * s, 50.0 * s), num_size, 800, num_col);

    // Subtle bold numeric adjustment indicator only while spinning/nudging or paused.
    let show_delta = sp.delta_until.is_some_and(|until| Instant::now() < until) && sp.delta_secs != 0;
    if show_delta {
        ui.center(&format_delta(sp.delta_secs), rect(cx - 56.0 * s, cy + 16.0 * s, 112.0 * s, 18.0 * s), 13.0 * s, 800, ink);
    } else if paused {
        ui.center(tr("Paused"), rect(cx - 56.0 * s, cy + 16.0 * s, 112.0 * s, 18.0 * s), 11.5 * s, 600, c.dim);
    }

    // Lower curved action cluster: -step, Pause/Resume, +step, and Details link.
    let minus_r = rect(cx - 42.0 * s - 14.0 * s, cy + 48.0 * s - 14.0 * s, 28.0 * s, 28.0 * s);
    let plus_r = rect(cx + 42.0 * s - 14.0 * s, cy + 48.0 * s - 14.0 * s, 28.0 * s, 28.0 * s);
    for (btn, sign) in [(minus_r, -1i64), (plus_r, 1i64)] {
        ui.p.fill(btn, btn.w / 2.0, if c.dark { Color::WHITE.alpha(0.09) } else { Color::BLACK.alpha(0.05) });
        ui.p.stroke(btn, btn.w / 2.0, 0.8, c.line);
        if sign < 0 {
            ui.p.fill(btn.center(9.0 * s, 1.8 * s), 0.9 * s, c.text);
        } else {
            ui.p.icon(g::ADD, btn, 12.0 * s, c.text);
        }
        let step_secs = ui.st.cfg.home.focus_dial_step.clamp(15, 300);
        let tip = format!("{}{}", if sign < 0 { "-" } else { "+" }, if step_secs >= 60 { format!("{} {}", step_secs / 60, tr("min")) } else { format!("{step_secs}s") });
        ui.spot(btn, &tip, btn.w / 2.0, Act::StudyDialNudge(sign));
    }

    let pause_r = rect(cx - 17.0 * s, cy + 51.0 * s - 17.0 * s, 34.0 * s, 34.0 * s);
    glass(ui, pause_r, ink, if paused { g::PLAY } else { g::PAUSE }, if paused { tr("Resume") } else { tr("Pause") }, Act::StudyPause);

    let details_r = rect(cx - 32.0 * s, cy + 75.0 * s, 64.0 * s, 18.0 * s);
    ui.p.fill(details_r, details_r.h / 2.0, if c.dark { Color::WHITE.alpha(0.06) } else { Color::BLACK.alpha(0.04) });
    ui.center(tr("Details"), details_r, 10.0 * s, 600, c.dim);
    ui.spot(details_r, tr("Open details"), details_r.h / 2.0, Act::Toggle(What::Home));
}
