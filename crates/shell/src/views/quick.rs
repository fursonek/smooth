//! Quick settings: what the status island grows into.
use super::bar::{battery_glyph, net_glyph, net_name, percent, signal_glyph, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::i18n::tr;
use smooth_core::ime::Method;
use smooth_core::mobile::Mobile;
use smooth_core::{rect, Rect};
use smooth_platform::power::Mode;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 16.0;
const TRAY_COLS: usize = 8;
const INPUT_H: f32 = 52.0;
/// around the list of Win+Space
const EDGE: f32 = 8.0;

fn tray(st: &State) -> Vec<usize> {
    st.tray.iter().enumerate().filter(|(_, i)| i.available()).map(|(i, _)| i).collect()
}

fn tray_label(st: &State, i: usize) -> String {
    let tip = &st.tray[i].tip;
    if tip.is_empty() {
        tr("App in the background").to_string()
    } else {
        tip.replace(['\r', '\n'], " ")
    }
}

pub(super) fn toggle_pin(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_pin(&key)))
}

pub(super) fn tray_icon(ui: &mut Ui, i: usize, q: Rect) {
    let tip = tray_label(ui.st, i);
    let s = ui.spot(q, &tip, 11.0, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    ui.picture(&IconRef::File(format!("tray:{i}")), q.center(16.0, 16.0));
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    st.screens.iter().find(|s| s.monitor == ctx.monitor)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5, own: false });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3, own: true });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
}

/// wide tiles only some computers have
fn extras(st: &State) -> usize {
    st.net.mobile.is_some() as usize + st.input.matters() as usize
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => {
            let sliders = 1.0 + brightness(st, ctx).is_some() as u8 as f32;
            let n = tray(st).len().div_ceil(TRAY_COLS) as f32;
            let extras = if extras(st) > 0 { 8.0 + 62.0 } else { 0.0 };
            PAD * 2.0 + 2.0 * 62.0 + 8.0 + extras + 12.0 + sliders * 48.0 + 2.0 * 66.0 + 8.0 + 12.0 + if n > 0.0 { 28.0 + n * 42.0 + 8.0 } else { 0.0 } + 36.0
        }
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Tray => (PAD * 2.0 + 48.0 + tray(st).len().max(1) as f32 * 46.0).min(500.0),
        Quick::Sound => (PAD * 2.0 + 48.0 + 28.0 + output_height(st) + 44.0 + session_height(st)).min(620.0),
        Quick::Power => PAD * 2.0 + 48.0 + if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 } + 28.0 + st.plans.len() as f32 * 42.0 + 44.0,
        Quick::Input => (PAD * 2.0 + 48.0 + if st.input.modes().is_some() { 52.0 } else { 0.0 } + st.input.methods.len() as f32 * INPUT_H + 46.0).min(500.0),
        Quick::Mobile => PAD * 2.0 + 48.0 + 78.0 + 46.0,
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main(ui, a),
        Quick::Tray => {
            let mut a = a;
            head(ui, &mut a, tr("Show on the bar"), None);
            let n = tray(ui.st).len();
            if n == 0 {
                ui.center(tr("No tray icons"), a, 13.0, 400, ui.c.dim);
            } else {
                ui.out.body = Some((a, n as f32 * 46.0));
            }
        }
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            ui.out.body = Some((a, 28.0 + output_height(st) + 44.0 + session_height(st)));
        }
        Quick::Power => power(ui, a),
        Quick::Input => input(ui, a),
        Quick::Mobile => mobile(ui, a),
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
    let ink = if on { c.on_accent } else { c.text };
    if glyph.is_alphabetic() {
        // Letters stand for themselves, and the font of the glyphs has none
        ui.center(&glyph.to_string(), i, 15.0, 600, ink);
    } else {
        ui.p.icon(glyph, i, 16.0, ink);
    }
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

/// what the modem is doing, in a few words
fn mobile_name(m: &Mobile) -> String {
    let network: Vec<_> = [m.name.as_str(), m.kind].into_iter().filter(|s| !s.is_empty()).collect();
    match m {
        Mobile { on: false, .. } => tr("Off").into(),
        Mobile { registered: false, .. } => tr("Not connected").into(),
        _ if network.is_empty() => tr("On").into(),
        _ => network.join(" · "),
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let n = &st.net;
    let row = a.cut_top(62.0).columns(2, 8.0);
    // The modem has a tile of its own, so this one is about everything else
    let connected = !n.name.is_empty() && !n.mobile.as_ref().is_some_and(|m| m.used);
    let (name, glyph) = if connected { (net_name(st), net_glyph(st)) } else { (tr("Not connected"), g::OFFLINE) };
    match n.wifi {
        Some(on) if n.wireless || !connected => {
            wide(ui, row[0], if on { glyph } else { g::WIFI[0] }, "Wi-Fi", if on { name } else { tr("Off") }, on, Act::Wifi(!on), Some(Act::Open(What::Quick(Quick::Wifi))))
        }
        w => wide(
            ui,
            row[0],
            glyph,
            tr("Network"),
            name,
            n.online && connected,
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
    let output = if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER };
    wide(ui, row[0], output, tr("Sound"), out.map_or(tr("No output"), |d| &d.name), !st.sound.muted && out.is_some(), Act::Mute, Some(Act::Open(What::Quick(Quick::Sound))));
    let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
    let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
    wide(ui, row[1], if saver { g::LEAF } else { g::SPEED }, tr("Power"), plan, saver, Act::Open(What::Quick(Quick::Power)), Some(Act::Open(What::Quick(Quick::Power))));
    let extras = extras(st);
    if extras > 0 {
        a.cut_top(8.0);
        let mut row = a.cut_top(62.0).columns(extras, 8.0).into_iter();
        if let Some((m, r)) = n.mobile.as_ref().and_then(|m| Some((m, row.next()?))) {
            wide(ui, r, signal_glyph(m), tr("Mobile data"), &mobile_name(m), m.on, Act::Mobile(!m.on), Some(Act::Open(What::Quick(Quick::Mobile))));
        }
        if let Some(r) = row.next().filter(|_| st.input.matters()) {
            let sign = st.input.signs().1.and_then(|s| s.chars().next());
            let native = st.input.modes().is_some_and(|m| m[0].1);
            let page = Act::Open(What::Quick(Quick::Input));
            wide(ui, r, sign.unwrap_or(g::KEYBOARD), tr("Input method"), st.input.method().map_or("", |m| &m.name), native, page.clone(), Some(page));
        }
    }
    a.cut_top(12.0);
    if let Some(s) = brightness(st, ui.ctx) {
        ui.slider(a.cut_top(38.0), s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
        a.cut_top(10.0);
    }
    let mut volume = a.cut_top(38.0);
    let buttons = volume.cut_right(2.0 * 38.0).columns(2, 0.0);
    volume.cut_right(6.0);
    ui.slider(volume, if st.sound.muted { 0.0 } else { st.sound.volume }, Some(volume_glyph(st)), tr("Volume"), Slide::Volume);
    a.cut_top(10.0);

    let mut list = None;
    for (r, d) in buttons.into_iter().zip([Drawer::Outputs, Drawer::Mixer]) {
        let open = st.drawer == Some(d);
        let (glyph, label, height) = match d {
            Drawer::Outputs => (output, tr("Play through"), output_height(st)),
            Drawer::Mixer => (if open { g::UP } else { g::DOWN }, tr("Volume mixer"), session_height(st)),
        };
        ui.p.icon(glyph, r, 15.0, if open { c.accent } else { c.dim });
        let toggle = ui.spot(r, label, 19.0, Act::Drawer(d));
        toggle.role = Role::Toggle(open);
        toggle.tip = Some(label.into());
        if open {
            list = Some((label, height));
        }
    }

    // Use the tile area so the volume control and the tray stay under the pointer.
    let mut tiles = a.cut_top(152.0);
    if let Some((label, height)) = list {
        ui.text(label, tiles.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        tiles.cut_bottom(12.0);
        ui.out.body = Some((tiles, height));
    } else {
        shortcuts(ui, tiles);
    }
    let icons = tray(st);
    if !icons.is_empty() {
        let mut heading = a.cut_top(28.0).inset(4.0, 0.0);
        let label = tr("Pin icons");
        let width = ui.p.measure(label, 13.0, 600) + 40.0;
        ui.button(heading.cut_right(width), Some(g::PIN), label, Kind::Normal, Act::Open(What::Quick(Quick::Tray)));
        ui.text(tr("In the background"), heading, 12.5, 600, c.dim);
        for row in icons.chunks(TRAY_COLS) {
            for (i, r) in row.iter().zip(a.cut_top(42.0).columns(TRAY_COLS, 0.0)) {
                tray_icon(ui, *i, r.center(38.0, 38.0));
            }
        }
        a.cut_top(8.0);
    }
    let mut foot = a.cut_top(36.0);
    ui.icon_button(foot.cut_right(36.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
    ui.icon_button(foot.cut_right(36.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    ui.icon_button(foot.cut_right(36.0), g::LOCK, tr("Lock"), Act::Session(Session::Lock));
    if st.net.airplane.is_some() {
        let (gl, l, _, act) = accessibility();
        ui.icon_button(foot.cut_right(36.0), gl, l, act);
    }
    if let Some(b) = &st.battery {
        ui.p.icon(battery_glyph(b), foot.cut_left(24.0), 18.0, c.text);
        foot.cut_left(6.0);
        let left = b.minutes.map(|m| format!(" · {}", smooth_core::i18n::span(m as i64 * 60))).unwrap_or_default();
        ui.text(&(smooth_core::i18n::percent(b.percent) + &left), foot, 12.5, 400, c.dim);
    } else if let Some(m) = st.in_use.microphone.first() {
        ui.p.icon(g::MIC, foot.cut_left(20.0), 14.0, c.warn);
        foot.cut_left(6.0);
        ui.text(&tr("{} is listening").replace("{}", &st.app_name(m)), foot, 12.5, 400, c.dim);
    }
}

fn accessibility() -> (char, &'static str, Option<bool>, Act) {
    (g::ACCESS, tr("Accessibility"), None, Act::Url("ms-settings:easeofaccess".into()))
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
        // A switch needs the place more than what only leads to the settings, which is at the foot then
        st.net.airplane.map_or_else(accessibility, |on| (g::AIRPLANE, tr("Airplane mode"), Some(on), Act::Airplane(!on))),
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

fn mobile(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(m) = &st.net.mobile else { return head(ui, &mut a, tr("Mobile data"), None) };
    head(ui, &mut a, tr("Mobile data"), Some((m.on, Act::Mobile(!m.on))));
    ui.button(a.cut_bottom(36.0), None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-cellular".into()));
    a.cut_bottom(10.0);
    if !m.registered {
        return ui.empty(a, signal_glyph(m), if m.on { tr("Not connected") } else { tr("Mobile data is off") }, "");
    }
    ui.card(a);
    let mut r = a.inset(18.0, 0.0);
    ui.p.icon(signal_glyph(m), r.cut_left(28.0), 24.0, if m.used { c.accent } else { c.text });
    r.cut_left(16.0);
    let state = [m.roaming.then(|| tr("Roaming")), Some(if m.connected { tr("Connected") } else { tr("Not connected") })];
    ui.text(&mobile_name(m), rect(r.x, r.cy() - 21.0, r.w, 22.0), 15.0, 600, c.text);
    ui.text(&state.into_iter().flatten().collect::<Vec<_>>().join(" · "), rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
}

fn input(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    head(ui, &mut a, tr("Input method"), None);
    ui.button(a.cut_bottom(36.0), None, tr("Language and region"), Kind::Normal, Act::Url("ms-settings:regionlanguage".into()));
    a.cut_bottom(10.0);
    if let Some([own, letters]) = st.input.modes() {
        ui.segments(a.cut_top(40.0), &[(own.0.into(), own.1, Act::Native(true)), (letters.0.into(), letters.1, Act::Native(false))]);
        a.cut_top(12.0);
    }
    ui.out.body = Some((a, st.input.methods.len() as f32 * INPUT_H));
}

/// input method with its sign (on: this is the one, used: it already types)
fn method(ui: &mut Ui, r: Rect, m: &Method, on: bool, used: bool) {
    let c = ui.c;
    ui.p.fill(r, 12.0, if on { c.accent.alpha(0.22) } else { c.card });
    ui.spot(r, &format!("{}, {}", m.name, m.language), 12.0, Act::Input(m.id)).role = Role::Radio(on);
    let mut r = r.inset(14.0, 0.0);
    let check = r.cut_right(20.0);
    if used {
        ui.p.icon(g::CHECK, check, 13.0, c.accent);
    }
    ui.center(&smooth_core::ime::language(m.id.lang, &m.tag), r.cut_left(28.0), 15.0, 600, if on { c.accent } else { c.dim });
    r.cut_left(12.0);
    ui.text(&m.name, rect(r.x, r.cy() - 18.0, r.w, 19.0), 13.0, if on { 600 } else { 400 }, c.text);
    ui.text(&m.language, rect(r.x, r.cy() + 1.0, r.w, 16.0), 11.5, 400, c.dim);
}

/// list of Win+Space, as wide as its names
pub fn methods_size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let all = &st.input.methods;
    let text = all.iter().map(|m| sh.measure(&m.name, 13.0, 600, None).0.max(sh.measure(&m.language, 11.5, 400, None).0)).fold(0.0, f32::max);
    ((text.ceil() + 88.0 + 2.0 * EDGE).clamp(240.0, W), (all.len() as f32 * INPUT_H + 2.0 * EDGE).min(ctx.h - 120.0))
}
pub fn methods(ui: &mut Ui) {
    ui.out.body = Some((ui.p.area().inset(EDGE, EDGE), ui.st.input.methods.len() as f32 * INPUT_H));
}
pub fn methods_body(ui: &mut Ui) {
    let (st, mut a) = (ui.st, ui.p.area());
    for (i, m) in st.input.methods.iter().enumerate() {
        let r = a.cut_top(INPUT_H).inset(0.0, 2.0);
        let on = st.method == Some(m.id);
        if on {
            ui.out.ring = Some((r, 12.0));
        }
        method(ui, r, m, on, st.input.current == Some(i));
    }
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
        Quick::Tray => {
            for i in tray(st) {
                let r = a.cut_top(46.0).inset(0.0, 2.0);
                let key = st.tray[i].pin_key.clone();
                let label = tray_label(st, i);
                let on = st.cfg.bar.tray_pins.contains(&key);
                ui.p.fill(r, 13.0, c.card);
                ui.toggle(r, 12.0, 13.0, on, &label, toggle_pin(key));
                let mut row = r.inset(12.0, 0.0);
                ui.picture(&IconRef::File(format!("tray:{i}")), row.cut_left(22.0).center(16.0, 16.0));
                row.cut_left(10.0);
                row.cut_right(54.0);
                ui.text(&label, row, 13.0, 500, c.text);
            }
        }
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
            outputs(ui, a.cut_top(output_height(st)));
            a.cut_top(12.0);
            ui.text(tr("Apps"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            a.cut_top(4.0);
            sessions(ui, a);
        }
        Quick::Input => {
            for (i, m) in st.input.methods.iter().enumerate() {
                let used = st.input.current == Some(i);
                method(ui, a.cut_top(INPUT_H).inset(0.0, 2.0), m, used, used);
            }
        }
        Quick::Main => match st.drawer {
            Some(Drawer::Outputs) => outputs(ui, a),
            Some(Drawer::Mixer) => sessions(ui, a),
            None => {}
        },
        _ => {}
    }
}

fn output_height(st: &State) -> f32 {
    st.sound.devices.len().max(1) as f32 * 44.0
}

fn outputs(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    if st.sound.devices.is_empty() {
        ui.text(tr("No output"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, ui.c.faint);
    }
    for d in &st.sound.devices {
        choice(ui, a.cut_top(44.0).inset(0.0, 2.0), &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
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
        st.drawer = Some(Drawer::Mixer);
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 56.0);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 10];
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 560.0);
    }

    #[test]
    fn outputs_take_the_place_of_the_mixer() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let closed = size(&st, ctx, Quick::Main);
        st.drawer = Some(Drawer::Outputs);
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(output_height(&st), 44.0, "one line that says there is none");
        st.sound.devices = vec![smooth_platform::audio::Device { id: String::new(), name: String::new(), headphones: false }; 5];
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(output_height(&st), 220.0);
    }

    #[test]
    fn tiles_of_some_computers_need_a_row_of_their_own() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let height = |st: &State| size(st, ctx, Quick::Main).1;
        let plain = height(&st);
        st.input.methods = vec![Default::default(); 2];
        assert_eq!(height(&st), plain + 70.0, "a choice of input methods");
        st.net.mobile = Some(Default::default());
        assert_eq!(height(&st), plain + 70.0, "a modem beside it");
        st.input = Default::default();
        assert_eq!(height(&st), plain + 70.0, "a modem alone");
    }
    #[test]
    fn a_modem_says_what_it_is_doing() {
        let m = Mobile { on: true, name: "Telecom".into(), kind: "LTE", registered: true, ..Default::default() };
        assert_eq!(mobile_name(&m), "Telecom · LTE");
        assert_eq!(mobile_name(&Mobile { name: String::new(), ..m.clone() }), "LTE");
        assert_eq!(mobile_name(&Mobile { registered: false, ..m.clone() }), "Not connected");
        assert_eq!(mobile_name(&Mobile { on: false, ..m }), "Off");
    }
}
