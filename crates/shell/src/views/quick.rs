//! Quick settings: what the status island grows into.
use super::bar::{net_glyph, percent, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::Bar;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::power::Mode;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 16.0;
const TRAY_W: f32 = 168.0;
const TRAY_EDIT_W: f32 = 264.0;
const TRAY_PAD: f32 = 6.0;
const TRAY_MAX_H: f32 = 250.0;
const TRAY_GRID_COLS: usize = 5;
const TRAY_TILE_H: f32 = 32.0;
const TRAY_TILE_GAP: f32 = 4.0;
const TRAY_ROW_H: f32 = 30.0;
const TRAY_HEAD_H: f32 = 18.0;
const TRAY_EMPTY_H: f32 = 48.0;
const TRAY_HEADER_H: f32 = 22.0;
const TRAY_HEADER_GAP: f32 = 2.0;
const TRAY_SWITCH_W: f32 = 24.0;
const TRAY_SWITCH_H: f32 = 14.0;
const TRAY_SHOW_W: f32 = 32.0;
const TRAY_EXT_W: f32 = 52.0;

fn tray_label(st: &State, i: usize) -> String {
    let tip = &st.tray[i].tip;
    if tip.is_empty() {
        tr("App in the background").to_string()
    } else {
        tip.replace(['\r', '\n'], " ")
    }
}

/// Draws a tray icon's picture, dimmed while it flashes for a message.
fn paint_tray_icon(ui: &mut Ui, i: usize, r: Rect) {
    let key = format!("tray:{i}");
    let opacity = ui.st.tray.get(i).map_or(1.0, |t| if ui.st.tray_alert_dim(&t.pin_key) { 0.22 } else { 1.0 });
    match ui.st.icon(&key) {
        Some(b) => ui.p.image_fit(&b, r, opacity),
        None => ui.picture(&IconRef::File(key), r),
    }
}

fn tray_tile(ui: &mut Ui, i: usize, q: Rect) {
    let tip = tray_label(ui.st, i);
    let s = ui.spot(q, &tip, 9.0, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    paint_tray_icon(ui, i, q.center(16.0, 16.0));
}

pub(super) fn tray_icon(ui: &mut Ui, i: usize, q: Rect) {
    let tip = tray_label(ui.st, i);
    let s = ui.spot(q, &tip, 10.0, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    paint_tray_icon(ui, i, q.center(16.0, 16.0));
}

fn clip_label(ui: &mut Ui, s: &str, w: f32, size: f32, weight: u16) -> String {
    if ui.p.measure(s, size, weight) <= w {
        return s.to_string();
    }
    let mut out = String::new();
    for ch in s.chars() {
        let mut next = out.clone();
        next.push(ch);
        next.push('…');
        if ui.p.measure(&next, size, weight) > w {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

/// A compact switch in its own column, for the tray arrangement list.
fn mini_switch(ui: &mut Ui, r: Rect, on: bool, enabled: bool, label: &str, act: Act, tip: Option<String>) {
    let c = ui.c;
    let t = rect(r.cx() - TRAY_SWITCH_W / 2.0, r.cy() - TRAY_SWITCH_H / 2.0, TRAY_SWITCH_W, TRAY_SWITCH_H);
    let (bg, knob) = if !enabled {
        (c.track.alpha(0.45), c.faint)
    } else if on {
        (c.accent, c.on_accent)
    } else {
        (c.track, c.dim)
    };
    ui.p.fill(t, TRAY_SWITCH_H / 2.0, bg);
    let x = if on { t.right() - TRAY_SWITCH_H / 2.0 } else { t.x + TRAY_SWITCH_H / 2.0 };
    ui.p.circle(x, t.cy(), TRAY_SWITCH_H * 0.32, knob);
    let s = ui.spot(rect(t.x - 4.0, r.y, t.w + 8.0, r.h), label, 9.0, if enabled { act } else { Act::None });
    s.role = Role::Toggle(on);
    s.tip = tip;
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    st.screens.iter().find(|s| s.monitor == ctx.monitor)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => PAD * 2.0 + 2.0 * 62.0 + 8.0 + 12.0 + 48.0 + 152.0,
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Tray => {
            let body = if st.tray_edit {
                let n = st.tray_all().len();
                if n == 0 {
                    TRAY_EMPTY_H
                } else {
                    TRAY_HEAD_H + n as f32 * TRAY_ROW_H
                }
            } else {
                let n = st.tray_shown().len();
                if n == 0 {
                    TRAY_EMPTY_H
                } else {
                    n.div_ceil(TRAY_GRID_COLS) as f32 * TRAY_TILE_H
                }
            };
            TRAY_PAD * 2.0 + TRAY_HEADER_H + TRAY_HEADER_GAP + body
        }
        Quick::Sound => (PAD * 2.0 + 48.0 + 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + session_height(st)).min(620.0),
        Quick::Power => PAD * 2.0 + 48.0 + if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 } + 28.0 + st.plans.len() as f32 * 42.0 + 44.0,
    };
    let (w, cap) = if q == Quick::Tray { (if st.tray_edit { TRAY_EDIT_W } else { TRAY_W }, TRAY_MAX_H) } else { (W, ctx.h - 24.0) };
    (w, h.min(ctx.h - 24.0).min(cap))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let pad = if q == Quick::Tray { TRAY_PAD } else { PAD };
    let a = ui.p.area().inset(pad, pad);
    match q {
        Quick::Main => main(ui, a),
        Quick::Tray => tray_panel(ui, a),
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            ui.out.body = Some((a, 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + session_height(st)));
        }
        Quick::Power => power(ui, a),
    }
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

/// The tray panel: a grid of background icons, with a way into arranging them.
fn tray_panel(ui: &mut Ui, mut a: Rect) {
    let editing = ui.st.tray_edit;
    let mut h = a.cut_top(TRAY_HEADER_H);
    a.cut_top(TRAY_HEADER_GAP);
    // Line the title and the edit button up with the icon boxes below them.
    let inset = if editing { 8.0 } else { 6.0 };
    h.x += inset;
    h.w -= inset * 2.0;
    let (label, glyph) = if editing { (tr("Done"), g::CHECK) } else { (tr("Customise"), g::EDIT) };
    let button = h.cut_right(20.0);
    let s = ui.spot(button, label, 9.0, Act::TrayEdit(!editing));
    s.tip = Some(label.into());
    ui.p.icon(glyph, button, 11.5, if editing { ui.c.accent } else { ui.c.dim });
    ui.text(tr("Tray icons"), h, 11.5, 600, ui.c.text);
    let total = if editing {
        let n = ui.st.tray_all().len();
        if n == 0 {
            TRAY_EMPTY_H
        } else {
            TRAY_HEAD_H + n as f32 * TRAY_ROW_H
        }
    } else {
        let n = ui.st.tray_shown().len();
        if n == 0 {
            TRAY_EMPTY_H
        } else {
            n.div_ceil(TRAY_GRID_COLS) as f32 * TRAY_TILE_H
        }
    };
    ui.out.body = Some((a, total));
}

fn tray_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if st.tray_edit {
        let icons = st.tray_all();
        if icons.is_empty() {
            ui.center(tr("No tray icons"), rect(a.x, 0.0, a.w, TRAY_EMPTY_H), 11.0, 400, c.dim);
            return;
        }
        let pinned = st.tray_external().len();
        let mut head = a.cut_top(TRAY_HEAD_H);
        head.x += 8.0;
        head.w -= 16.0;
        let ext_h = head.cut_right(TRAY_EXT_W);
        let show_h = head.cut_right(TRAY_SHOW_W);
        ui.text(tr("Apps in the background"), rect(head.x, head.y, (head.w - 2.0).max(0.0), head.h), 9.2, 400, c.dim);
        ui.center(tr("Show"), show_h, 9.2, 400, c.dim);
        ui.center(&format!("{} {}/{}", tr("On bar"), pinned, Bar::MAX_TRAY_PINS), ext_h, 9.2, 400, c.dim);
        for i in icons {
            let r = a.cut_top(TRAY_ROW_H).inset(0.0, 1.0);
            ui.p.fill(r, 7.0, c.card);
            let key = st.tray[i].pin_key.clone();
            let shown = !st.cfg.bar.is_tray_hidden(&key);
            let on_bar = st.cfg.bar.tray_pins.contains(&key);
            let label = tray_label(st, i);
            let mut row = r.inset(8.0, 0.0);
            let icon_r = row.cut_left(16.0).center(16.0, 16.0);
            paint_tray_icon(ui, i, icon_r);
            row.cut_left(4.0);
            let ext_col = row.cut_right(TRAY_EXT_W);
            let show_col = row.cut_right(TRAY_SHOW_W);
            let text = clip_label(ui, &label, (row.w - 2.0).max(0.0), 10.5, 400);
            ui.text(&text, row, 10.5, 400, if shown { c.text } else { c.faint });
            let hide_key = key.clone();
            mini_switch(ui, show_col, shown, true, &format!("{}: {}", label, tr("Show")), Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_hidden(&hide_key))), None);
            let can_bar = on_bar || pinned < Bar::MAX_TRAY_PINS;
            mini_switch(ui, ext_col, on_bar, can_bar, &format!("{}: {}", label, tr("On bar")), Act::TrayPin(key, !on_bar), (!can_bar).then(|| tr("At most three icons can be on the bar").to_string()));
        }
    } else {
        let icons = st.tray_shown();
        if icons.is_empty() {
            ui.center(tr("No tray icons"), rect(a.x, 0.0, a.w, TRAY_EMPTY_H), 11.0, 400, c.dim);
            return;
        }
        for row in icons.chunks(TRAY_GRID_COLS) {
            let line = a.cut_top(TRAY_TILE_H);
            for (i, cell) in row.iter().zip(line.columns(TRAY_GRID_COLS, TRAY_TILE_GAP)) {
                tray_tile(ui, *i, cell);
            }
        }
    }
}

/// A wide tile: the left part switches, the arrow leads further.
#[allow(clippy::too_many_arguments)]
fn wide(ui: &mut Ui, r: Rect, glyph: char, title: &str, sub: &str, on: bool, act: Act, more: Option<Act>) {
    let c = ui.c;
    ui.p.fill(r, 17.0, if on { c.accent.alpha(0.24) } else { c.card });
    let s = ui.spot(r, &format!("{title}: {sub}"), 17.0, act);
    s.role = Role::Toggle(on);
    let mut a = r.inset(11.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if on { c.accent } else { c.track });
    ui.p.icon(glyph, i, 16.0, if on { c.on_accent } else { c.text });
    a.cut_left(10.0);
    if let Some(m) = more {
        let b = a.cut_right(22.0);
        ui.p.icon(g::RIGHT, b, 11.0, c.dim);
        ui.spot(rect(b.x - 6.0, r.y, r.right() - b.x + 6.0, r.h), &format!("{title}: {}", tr("more")), 17.0, m);
    }
    ui.text(title, rect(a.x, a.cy() - 18.0, a.w, 18.0), 13.0, 600, c.text);
    ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), 11.5, 400, c.dim);
}

fn small(ui: &mut Ui, r: Rect, glyph: char, label: &str, on: Option<bool>, act: Act) {
    let c = ui.c;
    let lit = on == Some(true);
    ui.p.fill(r, 15.0, if lit { c.accent } else { c.card });
    ui.p.icon(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 17.0, if lit { c.on_accent } else { c.text });
    ui.center(label, rect(r.x + 3.0, r.bottom() - 25.0, r.w - 6.0, 16.0), 10.8, 400, if lit { c.on_accent } else { c.dim });
    let s = ui.spot(r, label, 15.0, act);
    if let Some(v) = on {
        s.role = Role::Toggle(v);
    }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let n = &st.net;
    let row = a.cut_top(62.0).columns(2, 8.0);
    let name = if n.name.is_empty() { tr("Not connected") } else { &n.name };
    match n.wifi {
        Some(on) if n.wireless || n.name.is_empty() => {
            wide(ui, row[0], if on { net_glyph(st) } else { g::WIFI[0] }, "Wi-Fi", if on { name } else { tr("Off") }, on, Act::Wifi(!on), Some(Act::Open(What::Quick(Quick::Wifi))))
        }
        w => wide(
            ui,
            row[0],
            net_glyph(st),
            tr("Network"),
            name,
            n.online,
            if w.is_some() { Act::Open(What::Quick(Quick::Wifi)) } else { Act::Url("ms-settings:network".into()) },
            w.map(|_| Act::Open(What::Quick(Quick::Wifi))),
        ),
    }
    let bt = n.bluetooth.unwrap_or(false);
    let sub = match n.devices.iter().find(|d| d.connected) {
        _ if n.bluetooth.is_none() => tr("Not available"),
        _ if !bt => tr("Off"),
        Some(d) => &d.name,
        None => tr("On"),
    };
    wide(ui, row[1], g::BLUETOOTH, "Bluetooth", sub, bt, Act::Bluetooth(!bt), n.bluetooth.map(|_| Act::Open(What::Quick(Quick::Bluetooth))));
    a.cut_top(8.0);
    let row = a.cut_top(62.0).columns(2, 8.0);
    let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
    wide(
        ui,
        row[0],
        if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER },
        tr("Sound"),
        out.map_or(tr("No output"), |d| &d.name),
        !st.sound.muted && out.is_some(),
        Act::Mute,
        Some(Act::Open(What::Quick(Quick::Sound))),
    );
    let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
    let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
    wide(ui, row[1], if saver { g::LEAF } else { g::SPEED }, tr("Power"), plan, saver, Act::Open(What::Quick(Quick::Power)), Some(Act::Open(What::Quick(Quick::Power))));
    a.cut_top(12.0);
    // Brightness and volume share one line, with the mixer button at its end.
    let mut row = a.cut_top(38.0);
    let mixer_button = row.cut_right(34.0);
    row.cut_right(6.0);
    let volume = if st.sound.muted { 0.0 } else { st.sound.volume };
    match brightness(st, ui.ctx) {
        Some(s) => {
            let cells = row.columns(2, 8.0);
            ui.slider(cells[0], s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
            ui.slider(cells[1], volume, Some(volume_glyph(st)), tr("Volume"), Slide::Volume);
        }
        None => ui.slider(row, volume, Some(volume_glyph(st)), tr("Volume"), Slide::Volume),
    }
    a.cut_top(10.0);
    let label = tr("Volume mixer");
    let toggle = ui.icon_button(mixer_button, if st.mixer { g::UP } else { g::DOWN }, label, Act::Mixer);
    toggle.role = Role::Toggle(st.mixer);
    toggle.tip = Some(label.into());

    let mut tiles = a.cut_top(152.0);
    if st.mixer {
        ui.text(label, tiles.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        tiles.cut_bottom(12.0);
        ui.out.body = Some((tiles, session_height(st)));
    } else {
        shortcuts(ui, tiles);
    }
}

fn shortcuts(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let focus = st.timer.as_ref().is_some_and(|t| t.focus);
    let tiles: [(char, &str, Option<bool>, Act); 8] = [
        (g::BELL, tr("Quiet"), Some(st.cfg.alerts.do_not_disturb), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))),
        (g::FOCUS, tr("Focus"), Some(focus), if focus { Act::TimerStop } else { Act::Focus }),
        (g::BRUSH, if c.dark { tr("Dark") } else { tr("Light") }, Some(c.dark), {
            let dark = c.dark;
            Act::Set(Rc::new(move |c| c.look.theme = if dark { smooth_core::config::Theme::Light } else { smooth_core::config::Theme::Dark }))
        }),
        (g::PICTURE, tr("Screenshot"), None, Act::Url("ms-screenclip:".into())),
        (g::PICKER, tr("Colour picker"), None, Act::ColorPicker),
        (g::NIGHT, tr("Night light"), None, Act::Url("ms-settings:nightlight".into())),
        (g::CAST, tr("Cast"), None, Act::Url("ms-settings-connectabledevices:devicediscovery".into())),
        (g::ACCESS, tr("Accessibility"), None, Act::Url("ms-settings:easeofaccess".into())),
    ];
    let mut it = tiles.into_iter();
    for _ in 0..2 {
        for r in a.cut_top(66.0).columns(4, 8.0) {
            if let Some((gl, l, on, act)) = it.next() {
                small(ui, r, gl, l, on, act);
            }
        }
        a.cut_top(8.0);
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let mut foot = a.cut_bottom(36.0);
    if on {
        let refresh = foot.cut_left(132.0);
        foot.cut_left(8.0);
        if st.net.scanning {
            ui.button(refresh, None, tr("Refreshing…"), Kind::Quiet, Act::None).glow = None;
        } else {
            ui.button(refresh, Some(g::REFRESH), tr("Refresh"), Kind::Normal, Act::RefreshWifi);
        }
    }
    ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], tr("Looking for networks…"), "");
    } else {
        let ask = st.wifi_ask.is_some() as u8 as f32 * 46.0;
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + ask));
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(12.0);
        ui.card(r);
        r = r.inset(16.0, 0.0);
        let ring = r.cut_left(44.0);
        let col = if b.percent <= 15 && !b.plugged { c.bad } else { c.good };
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&smooth_core::i18n::percent(b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        let sub = if b.charging {
            tr("Charging").to_string()
        } else if b.plugged {
            tr("Plugged in").to_string()
        } else {
            b.minutes.map_or(tr("On battery").to_string(), |m| tr("{} left").replace("{}", &smooth_core::i18n::span(m as i64 * 60)))
        };
        ui.text(&sub, rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    if let Some(m) = st.mode {
        ui.text(tr("Mode"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text(tr("Plan"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    for p in &st.plans {
        let r = a.cut_top(42.0).inset(0.0, 2.0);
        choice(ui, r, &p.name, p.active, Act::Plan(p.id));
    }
    a.cut_top(8.0);
    ui.button(a.cut_top(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    ui.p.fill(r, 12.0, if on { c.accent.alpha(0.22) } else { c.card });
    let mut a = r.inset(14.0, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, 12.0, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Tray => tray_body(ui),
        Quick::Wifi => {
            for w in &st.net.networks {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let ask = w.secure && !w.known;
                ui.spot(r, &w.ssid, 12.0, if w.connected { Act::Disconnect } else { Act::Connect(w.ssid.clone(), ask) }).role = Role::Radio(w.connected);
                let mut r = r.inset(12.0, 0.0);
                ui.p.icon(g::WIFI[(w.signal as usize / 25).clamp(1, 4)], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text(tr("Connected"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text(tr("Could not connect"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.warn);
                } else {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(8.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
                }
            }
        }
        Quick::Bluetooth => {
            for d in &st.net.devices {
                let mut r = a.cut_top(48.0).inset(12.0, 2.0);
                ui.p.icon(g::BLUETOOTH, r.cut_left(20.0), 15.0, if d.connected { c.accent } else { c.dim });
                r.cut_left(12.0);
                if let Some(b) = d.battery {
                    ui.right(&smooth_core::i18n::percent(b), r.cut_right(44.0), 12.5, 600, c.dim);
                }
                ui.text(&d.name, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                ui.text(if d.connected { tr("Connected") } else { tr("Paired") }, rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
            }
        }
        Quick::Sound => {
            ui.text(tr("Play through"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            for d in &st.sound.devices {
                let r = a.cut_top(44.0).inset(0.0, 2.0);
                choice(ui, r, &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
            }
            a.cut_top(12.0);
            ui.text(tr("Apps"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            a.cut_top(4.0);
            sessions(ui, a);
        }
        Quick::Main if st.mixer => sessions(ui, a),
        _ => {}
    }
}

fn session_height(st: &State) -> f32 {
    st.sound.sessions.len().max(1) as f32 * 56.0
}

fn sessions(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.sound.sessions.is_empty() {
        ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
    }
    for s in &st.sound.sessions {
        let mut r = a.cut_top(56.0).inset(4.0, 2.0);
        let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
        let i = r.cut_left(32.0).center(30.0, 30.0);
        if s.exe.is_empty() {
            ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
        } else {
            ui.picture(&IconRef::App(s.exe.clone()), i);
        }
        ui.spot(i, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 9.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
        r.cut_left(12.0);
        let mut top = r.cut_top(24.0);
        ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(64.0), 11.5, 400, c.dim);
        ui.text(&name, top, 12.5, 600, c.text);
        let line = r.cut_top(18.0);
        let v = if s.muted { 0.0 } else { s.volume };
        let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
        ui.p.fill(b, 3.0, c.track);
        ui.p.fill(rect(b.x, b.y, (b.w * v).max(6.0), 6.0), 3.0, c.accent);
        ui.p.circle(b.x + 6.0 + (b.w - 12.0) * v, b.cy(), 7.0, c.accent.mix(c.text, 0.35));
        let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_keeps_volume_and_tray_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let closed = size(&st, ctx, Quick::Main);
        st.mixer = true;
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 56.0);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 10];
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 560.0);
    }
}
