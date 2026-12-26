//! Quick settings: what the island with network, sound and battery grows into.
use super::bar::{battery_glyph, net_glyph, percent, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Island, Tile};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::power::Mode;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 16.0;
const TRAY_COLS: usize = 8;
/// A network or a Bluetooth device in its list.
const DEVICE: f32 = 58.0;
/// A fact about a network, and a service for DNS.
const FACT: f32 = 28.0;
const SERVICE: f32 = 50.0;

/// The icons worth showing, by their place in the list.
pub fn tray(st: &State) -> Vec<usize> {
    st.tray.iter().enumerate().filter(|(_, i)| i.available()).map(|(i, _)| i).collect()
}
/// The same with the pinned ones first, and how many those are.
pub fn tray_in_order(st: &State) -> (Vec<usize>, usize) {
    let pins = &st.cfg.bar.tray_pins;
    let (mut all, rest): (Vec<usize>, Vec<usize>) = tray(st).into_iter().partition(|i| pins.contains(&st.tray[*i].pin_key));
    all.sort_by_key(|i| pins.iter().position(|k| *k == st.tray[*i].pin_key));
    let n = all.len();
    all.extend(rest);
    (all, n)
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

pub(super) fn tray_icon(ui: &mut Ui, i: usize, q: Rect, size: f32) {
    let tip = tray_label(ui.st, i);
    let s = ui.spot(q, &tip, 11.0, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    ui.picture(&IconRef::File(format!("tray:{i}")), q.center(size, size));
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    st.screens.iter().find(|s| s.monitor == ctx.monitor)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
}

/// How high the small tiles are. The mixer takes their place, so it needs some of it in any case.
fn tile_area(st: &State) -> f32 {
    st.cfg.quick.tiles.len().div_ceil(4).max(if st.mixer { 2 } else { 0 }) as f32 * 74.0 + 4.0
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => {
            let sliders = 1.0 + brightness(st, ctx).is_some() as u8 as f32;
            let n = tray(st).len().div_ceil(TRAY_COLS) as f32;
            PAD * 2.0 + 2.0 * 62.0 + 8.0 + 12.0 + sliders * 48.0 + tile_area(st) + if n > 0.0 { 28.0 + n * 42.0 + 8.0 } else { 0.0 } + 36.0
        }
        Quick::Wifi | Quick::Bluetooth => 520.0,
        Quick::Device => (PAD * 2.0 + 48.0 + 46.0 + about_device(st)).min(680.0),
        Quick::Tiles => (PAD * 2.0 + 48.0 + tiles_height(st)).min(680.0),
        Quick::Network => (PAD * 2.0 + 48.0 + 46.0 + about(st)).min(680.0),
        Quick::Tray => (PAD * 2.0 + 48.0 + tray(st).len().max(1) as f32 * 46.0).min(500.0),
        Quick::Sound => (PAD * 2.0 + 48.0 + 50.0 + outputs(st) + 46.0).min(680.0),
        Quick::Power => PAD * 2.0 + 48.0 + if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 } + 28.0 + st.plans.len() as f32 * 42.0 + 44.0,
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
                ui.scrolls(a, n as f32 * 46.0);
            }
        }
        Quick::Wifi => wifi(ui, a),
        Quick::Network => {
            let mut a = a;
            head_to(ui, &mut a, &ui.st.wifi_at, None, Quick::Wifi);
            ui.button(a.cut_bottom(36.0), None, tr("More in Windows settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
            a.cut_bottom(10.0);
            ui.scrolls(a, about(ui.st));
        }
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Device => {
            let mut a = a;
            let (n, id) = (&ui.st.net, &ui.st.device_at);
            let near = || n.near.iter().find(|d| d.id == *id).map(|d| d.name.as_str());
            let name = n.devices.iter().find(|d| d.id == *id).map(|d| d.name.as_str()).or_else(near).unwrap_or("Bluetooth");
            head_to(ui, &mut a, name, None, Quick::Bluetooth);
            ui.button(a.cut_bottom(36.0), None, tr("More in Windows settings"), Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
            a.cut_bottom(10.0);
            ui.scrolls(a, about_device(ui.st));
        }
        Quick::Tiles => {
            let mut a = a;
            head(ui, &mut a, tr("Choose the tiles"), None);
            ui.scrolls(a, tiles_height(ui.st));
        }
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            ui.button(a.cut_bottom(36.0), None, tr("Sound settings"), Kind::Normal, Act::Url("ms-settings:sound".into()));
            a.cut_bottom(10.0);
            let v = if st.sound.muted { 0.0 } else { st.sound.volume };
            ui.slider(a.cut_top(38.0), v, Some(volume_glyph(st)), tr("Volume"), Slide::Volume);
            a.cut_top(12.0);
            ui.scrolls(a, outputs(st));
        }
        Quick::Power => power(ui, a),
    }
}

/// How high the outputs and the apps that make sound are together.
fn outputs(st: &State) -> f32 {
    28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + session_height(st)
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    head_to(ui, a, title, switch, Quick::Main);
}
/// With a way back to this page.
fn head_to(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>, back: Quick) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);

    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(back)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

/// What is known of the network that is being looked at.
fn facts(st: &State) -> Vec<(&'static str, String)> {
    let Some(i) = st.net.info.as_ref().filter(|i| i.ssid == st.wifi_at) else { return vec![] };
    let mut v = vec![];
    if let Some(w) = st.net.networks.iter().find(|w| w.ssid == i.ssid) {
        v.push((tr("Signal"), format!("{}%", w.signal)));
        v.push((tr("Security"), if w.secure { w.security().to_string() } else { tr("None").into() }));
    }
    match i.frequency {
        0 => {}
        f @ ..3000 => v.push((tr("Band"), format!("2.4 GHz · {}", if f == 2484 { 14 } else { f.saturating_sub(2407) / 5 }))),
        f @ ..5925 => v.push((tr("Band"), format!("5 GHz · {}", f.saturating_sub(5000) / 5))),
        f => v.push((tr("Band"), format!("6 GHz · {}", (f - 5950) / 5))),
    }
    if i.interface.is_some() {
        v.push((tr("Speed"), format!("↓ {} ↑ {} Mbit/s", i.speed.0, i.speed.1)));
        v.extend(i.addresses.iter().map(|a| (if a.contains(':') { "IPv6" } else { "IPv4" }, a.clone())));
        v.push((tr("Router"), i.gateway.clone()));
        v.push(("DNS", i.dns.join(", ")));
        v.push(("MAC", i.mac.clone()));
    }
    v.retain(|f| !f.1.is_empty());
    v
}
/// How high all that is.
fn about(st: &State) -> f32 {
    let i = st.net.info.as_ref().filter(|i| i.ssid == st.wifi_at);
    let saved = i.is_some_and(|i| i.auto.is_some());
    let secure = st.net.networks.iter().any(|w| w.ssid == st.wifi_at && w.secure);
    let dns = if i.is_some_and(|i| i.interface.is_some()) { 12.0 + 28.0 + (smooth_platform::dns::SERVICES.len() + 1) as f32 * SERVICE + 48.0 } else { 0.0 };
    46.0 + if saved { 44.0 + if secure { 44.0 } else { 0.0 } } else { 0.0 } + facts(st).len() as f32 * FACT + 8.0 + dns
}

/// A wide tile: the left part switches, the arrow leads further.
#[allow(clippy::too_many_arguments)]
fn wide(ui: &mut Ui, r: Rect, glyph: char, title: &str, sub: &str, on: bool, busy: bool, act: Act, more: Option<Act>) {
    let c = ui.c;
    ui.p.fill(r, 17.0, if on { c.accent.alpha(0.24) } else { c.card });
    let s = ui.spot(r, &format!("{title}: {sub}"), 17.0, act);
    s.role = Role::Toggle(on);
    let mut a = r.inset(11.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if on { c.accent } else { c.track });
    ui.p.icon(glyph, i, 16.0, if on { c.on_accent } else { c.text });
    if busy {
        ui.busy(i.inset(-3.0, -3.0));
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
            let sub = match &n.joining {
                _ if !on => tr("Off"),
                Some(_) => tr("Connecting…"),
                None => name,
            };
            let glyph = if on { net_glyph(st) } else { g::WIFI[0] };
            wide(ui, row[0], glyph, "Wi-Fi", sub, on, on && n.joining.is_some(), Act::Wifi(!on), Some(Act::Open(What::Quick(Quick::Wifi))))
        }
        w => wide(
            ui,
            row[0],
            net_glyph(st),
            tr("Network"),
            name,
            n.online,
            false,
            if w.is_some() { Act::Open(What::Quick(Quick::Wifi)) } else { Act::Url("ms-settings:network".into()) },
            w.map(|_| Act::Open(What::Quick(Quick::Wifi))),
        ),
    }
    let bt = n.bluetooth.unwrap_or(false);
    let sub = match n.devices.iter().find(|d| d.connected) {
        _ if n.bluetooth.is_none() => tr("Not available"),
        _ if !bt => tr("Off"),
        _ if n.pairing.as_ref().is_some_and(|p| p.1) => tr("Connecting…"),
        Some(d) => &d.name,
        None => tr("On"),
    };
    wide(ui, row[1], g::BLUETOOTH, "Bluetooth", sub, bt, bt && n.pairing.is_some(), Act::Bluetooth(!bt), n.bluetooth.map(|_| Act::Open(What::Quick(Quick::Bluetooth))));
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
        false,
        Act::Mute,
        Some(Act::Open(What::Quick(Quick::Sound))),
    );
    let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
    let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
    wide(ui, row[1], if saver { g::LEAF } else { g::SPEED }, tr("Power"), plan, saver, false, Act::Open(What::Quick(Quick::Power)), Some(Act::Open(What::Quick(Quick::Power))));
    a.cut_top(12.0);
    if let Some(s) = brightness(st, ui.ctx) {
        ui.slider(a.cut_top(38.0), s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
        a.cut_top(10.0);
    }
    let mut volume = a.cut_top(38.0);
    let button = volume.cut_right(38.0);
    volume.cut_right(6.0);
    ui.slider(volume, if st.sound.muted { 0.0 } else { st.sound.volume }, Some(volume_glyph(st)), tr("Volume"), Slide::Volume);
    a.cut_top(10.0);

    let label = tr("Volume mixer");
    let toggle = ui.icon_button(button, if st.mixer { g::UP } else { g::DOWN }, label, Act::Mixer);
    toggle.role = Role::Toggle(st.mixer);
    toggle.tip = Some(label.into());

    // Use the tile area so the volume control and the tray stay under the pointer.
    let mut tiles = a.cut_top(tile_area(st));
    if st.mixer {
        ui.text(label, tiles.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        tiles.cut_bottom(12.0);
        ui.scrolls(tiles, session_height(st));
    } else {
        for row in st.cfg.quick.tiles.chunks(4) {
            for (t, r) in row.iter().zip(tiles.cut_top(66.0).columns(4, 8.0)) {
                tile(ui, r, *t);
            }
            tiles.cut_top(8.0);
        }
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
                tray_icon(ui, *i, r.center(38.0, 38.0), 16.0);
            }
        }
        a.cut_top(8.0);
    }
    let mut foot = a.cut_top(36.0);
    ui.icon_button(foot.cut_right(36.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
    ui.icon_button(foot.cut_right(36.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    ui.icon_button(foot.cut_right(36.0), g::LOCK, tr("Lock"), Act::Session(Session::Lock));
    ui.icon_button(foot.cut_right(36.0), g::EDIT, tr("Choose the tiles"), Act::Open(What::Quick(Quick::Tiles)));
    if let Some(b) = &st.battery {
        ui.p.icon(battery_glyph(b), foot.cut_left(24.0), 18.0, c.text);
        foot.cut_left(6.0);
        let left = b.minutes.map(|m| format!(" · {}", smooth_core::date::span(m as i64 * 60))).unwrap_or_default();
        ui.text(&format!("{}%{left}", b.percent), foot, 12.5, 400, c.dim);
    } else if let Some(m) = st.in_use.microphone.first() {
        ui.p.icon(g::MIC, foot.cut_left(20.0), 14.0, c.warn);
        foot.cut_left(6.0);
        ui.text(&format!("{} {}", st.app_name(m), tr("is listening")), foot, 12.5, 400, c.dim);
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let foot = a.cut_bottom(36.0);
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
        // A heading above the one we are in, and one above the rest.
        let on = st.net.networks.iter().any(|w| w.connected) as u8 as f32;
        let ask = st.wifi_ask.is_some() as u8 as f32 * 46.0;
        ui.scrolls(a, (1.0 + on) * SECTION + st.net.networks.len() as f32 * DEVICE + ask);
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, None, tr("Bluetooth in Windows settings"), Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else {
        let (n, all) = (&st.net, st.net.devices.len());
        let on = n.devices.iter().filter(|d| d.connected).count();
        let heads = 1 + (on > 0) as usize + (all > on) as usize;
        let near = if n.near.is_empty() { 60.0 } else { n.near.len() as f32 * DEVICE };
        let pin = if n.pin.is_some() { PIN } else { 0.0 };
        ui.scrolls(a, heads as f32 * SECTION + all as f32 * DEVICE + near + pin);
    }
}

/// The heading of a part of a list, and how high it is.
const SECTION: f32 = 32.0;
/// The question whether two numbers are the same.
const PIN: f32 = 84.0;
/// `scan`: there can be more, and whether it is being looked for.
fn section(ui: &mut Ui, a: &mut Rect, title: &str, scan: Option<bool>) {
    let mut r = a.cut_top(SECTION).inset(4.0, 0.0);
    match scan {
        Some(true) => {
            ui.busy(r.cut_right(24.0).center(16.0, 16.0));
            ui.right(tr("Looking…"), r.cut_right(120.0).inset(4.0, 0.0), 11.5, 400, ui.c.dim);
        }
        Some(false) => {
            let w = ui.p.measure(tr("Scan"), 13.0, 600) + 46.0;
            ui.button(r.cut_right(w).center(w, 26.0), Some(g::REFRESH), tr("Scan"), Kind::Normal, Act::Scan);
        }
        None => {}
    }
    ui.text(title, r, 12.5, 600, ui.c.dim);
}

/// What a row of a list of networks or devices says.
struct Row<'a> {
    glyph: char,
    name: &'a str,
    what: &'a str,
    on: bool,
    busy: bool,
    bad: bool,
    locked: bool,
    battery: Option<u8>,
    /// A click on the row, its button, and the page with more.
    act: Act,
    button: Option<(&'static str, Kind, Act)>,
    more: Option<Act>,
    menu: Menu,
}
fn row(ui: &mut Ui, a: &mut Rect, w: Row) {
    let c = ui.c;
    let r = a.cut_top(DEVICE).inset(0.0, 3.0);
    ui.p.fill(r, 14.0, if w.on { c.accent.alpha(0.22) } else { c.card });
    let s = ui.spot(r, w.name, 14.0, w.act);
    s.role = Role::Radio(w.on);
    s.alt = Act::Open(What::Menu(w.menu));
    s.detail = w.what.into();
    let mut r = r.inset(14.0, 0.0);
    ui.p.icon(w.glyph, r.cut_left(20.0), 16.0, if w.on { c.accent } else { c.text });
    r.cut_left(12.0);
    if let Some(m) = w.more {
        ui.icon_button(r.cut_right(26.0).center(28.0, 28.0), g::SETTINGS, &format!("{}: {}", tr("Settings"), w.name), m);
        r.cut_right(6.0);
    }
    if w.busy {
        ui.busy(r.cut_right(30.0).center(20.0, 20.0));
        r.cut_right(8.0);
    } else if let Some((label, kind, act)) = w.button {
        let wide = ui.p.measure(label, 13.0, 600) + 28.0;
        ui.button(r.cut_right(wide).center(wide, 30.0), None, label, kind, act).label = format!("{label}: {}", w.name);
        r.cut_right(8.0);
    }
    if let Some(b) = w.battery {
        ui.right(&format!("{b}%"), r.cut_right(38.0), 12.5, 600, c.dim);
        r.cut_right(6.0);
    }
    ui.text(w.name, rect(r.x, r.cy() - 19.0, r.w, 20.0), 13.0, 600, c.text);
    let mut sub = rect(r.x, r.cy() + 1.0, r.w, 16.0);
    if w.locked {
        ui.p.icon(g::LOCK, sub.cut_left(11.0), 10.0, c.faint);
        sub.cut_left(5.0);
    }
    ui.text(w.what, sub, 11.5, 400, if w.bad { c.warn } else { c.dim });
}

fn networks(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let n = &st.net;
    let (on, rest): (Vec<_>, Vec<_>) = n.networks.iter().partition(|w| w.connected);
    if !on.is_empty() {
        section(ui, &mut a, tr("Connected"), None);
    }
    for (i, w) in on.iter().chain(&rest).enumerate() {
        if i == on.len() {
            section(ui, &mut a, tr("Available"), Some(st.scanning));
        }
        let joining = !w.connected && n.joining.as_deref() == Some(&w.ssid);
        let failed = !joining && !w.connected && n.failed.as_deref() == Some(&w.ssid);
        let asks = st.wifi_ask.as_deref() == Some(&w.ssid);
        let join = Act::Connect(w.ssid.clone(), w.secure && !w.known);
        let button = if w.connected { (tr("Disconnect"), Kind::Normal, Act::Disconnect) } else { (tr("Connect"), Kind::Primary, join.clone()) };
        let what = match w {
            _ if joining => tr("Connecting…"),
            _ if failed => tr("Could not connect"),
            w if w.connected => tr("Connected"),
            w if w.known => tr("Saved"),
            w if w.secure => tr("Secured"),
            _ => tr("Open to everybody"),
        };
        row(
            ui,
            &mut a,
            Row {
                glyph: g::WIFI[(w.signal as usize / 25).clamp(1, 4)],
                name: &w.ssid,
                what,
                on: w.connected,
                busy: joining,
                bad: failed,
                locked: w.secure,
                battery: None,
                act: if w.connected { Act::Network(w.ssid.clone()) } else { join },
                button: (!asks).then_some(button),
                more: Some(Act::Network(w.ssid.clone())),
                menu: Menu::Wifi(w.ssid.clone()),
            },
        );
        if asks {
            let mut f = a.cut_top(46.0).inset(0.0, 4.0);
            ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
            f.cut_right(8.0);
            let eye = f.cut_right(36.0);
            f.cut_right(4.0);
            ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
            let (glyph, label) = if st.peek { (g::HIDE, tr("Hide the password")) } else { (g::EYE, tr("Show the password")) };
            ui.icon_button(eye.center(34.0, 34.0), glyph, label, Act::Peek);
        }
    }
    if rest.is_empty() {
        section(ui, &mut a, tr("Available"), Some(st.scanning));
    }
}

/// How a paired device is doing, and whether that is bad.
fn doing(st: &State, d: &smooth_platform::net::Bluetooth) -> (&'static str, bool) {
    let busy = st.net.pairing.as_ref().filter(|p| p.0 == d.id).map(|p| p.1);
    match busy {
        Some(true) => (tr("Connecting…"), false),
        Some(false) => (tr("Disconnecting…"), false),
        None if d.connected => (tr("Connected"), false),
        // It may have come by itself since.
        None if st.net.missed.as_deref() == Some(&d.id) => (tr("No answer. Is it on and near?"), true),
        None if !d.audio => (tr("Connects by itself when it is on"), false),
        None => (tr("Paired"), false),
    }
}
fn devices(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let n = &st.net;
    let busy = |id: &str| n.pairing.as_ref().is_some_and(|p| p.0 == id);
    for on in [true, false] {
        for (i, d) in n.devices.iter().filter(|d| d.connected == on).enumerate() {
            if i == 0 {
                section(ui, &mut a, if on { tr("Connected") } else { tr("Paired") }, None);
            }
            let (what, bad) = doing(st, d);
            let (label, kind) = if on { (tr("Disconnect"), Kind::Normal) } else { (tr("Connect"), Kind::Primary) };
            row(
                ui,
                &mut a,
                Row {
                    glyph: if d.audio { g::HEADPHONES } else { g::BLUETOOTH },
                    name: &d.name,
                    what,
                    on,
                    busy: busy(&d.id),
                    bad,
                    locked: false,
                    battery: d.battery,
                    act: Act::DevicePage(d.id.clone()),
                    // What makes no sound cannot be asked.
                    button: d.audio.then(|| (label, kind, Act::Device(d.id.clone(), !on))),
                    more: Some(Act::DevicePage(d.id.clone())),
                    menu: Menu::Device(d.id.clone()),
                },
            );
        }
    }
    section(ui, &mut a, tr("Available"), Some(n.seeking));
    if n.near.is_empty() {
        let r = a.cut_top(60.0).inset(4.0, 0.0);
        let (one, two) = if n.seeking { (tr("Looking for devices…"), tr("Switch pairing on at the device")) } else { (tr("Nothing found yet"), tr("Switch pairing on at the device, then scan")) };
        ui.text(one, rect(r.x, r.y + 8.0, r.w, 20.0), 13.0, 400, c.text);
        ui.text(two, rect(r.x, r.y + 28.0, r.w, 18.0), 11.5, 400, c.dim);
    }
    for d in &n.near {
        let (busy, bad) = (busy(&d.id), n.missed.as_deref() == Some(&d.id));
        row(
            ui,
            &mut a,
            Row {
                glyph: g::BLUETOOTH,
                name: &d.name,
                what: if busy {
                    tr("Connecting…")
                } else if bad {
                    tr("That did not work. Is it ready for pairing?")
                } else {
                    tr("Not paired")
                },
                on: false,
                busy,
                bad,
                locked: false,
                battery: None,
                act: if busy { Act::None } else { Act::Pair(d.id.clone()) },
                button: Some((tr("Connect"), Kind::Primary, Act::Pair(d.id.clone()))),
                more: Some(Act::DevicePage(d.id.clone())),
                menu: Menu::Near(d.id.clone()),
            },
        );
        if let Some((pin, ask)) = n.pin.as_ref().filter(|_| busy) {
            let mut r = a.cut_top(PIN).inset(4.0, 2.0);
            let mut t = r.cut_top(36.0);
            let w = ui.p.measure(pin, 20.0, 600) + 10.0;
            ui.right(pin, t.cut_right(w), 20.0, 600, c.accent);
            ui.text(if *ask { tr("Does the device show the same number?") } else { tr("Type this on the device") }, t, 12.5, 400, c.text);
            if *ask {
                let b = r.cut_top(34.0).columns(2, 8.0);
                ui.button(b[0], None, tr("No"), Kind::Normal, Act::PairAnswer(false));
                ui.button(b[1], None, tr("Yes, connect"), Kind::Primary, Act::PairAnswer(true));
            }
        }
    }
}

fn device_facts(st: &State) -> Vec<(&'static str, String)> {
    let Some(d) = st.net.devices.iter().find(|d| d.id == st.device_at) else { return vec![(tr("Status"), tr("Not paired").into())] };
    let mut v = vec![(tr("Status"), doing(st, d).0.to_string()), (tr("Kind"), if d.audio { tr("Headphones or speaker") } else { tr("Other device") }.into())];
    v.extend(d.battery.map(|b| (tr("Battery"), format!("{b}%"))));
    v.push((tr("Address"), d.address.clone()));
    v.retain(|f| !f.1.is_empty());
    v
}
fn about_device(st: &State) -> f32 {
    46.0 + 8.0 + device_facts(st).len() as f32 * FACT + 8.0
}
fn device(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let mut row = a.cut_top(46.0).inset(0.0, 4.0);
    let Some(d) = st.net.devices.iter().find(|d| d.id == st.device_at) else {
        ui.button(row, None, tr("Connect"), Kind::Primary, Act::Pair(st.device_at.clone()));
        a.cut_top(8.0);
        return list_facts(ui, a);
    };
    let forget = if d.audio { row.cut_right((row.w - 8.0) / 2.0) } else { row };
    ui.button(forget, Some(g::DELETE), tr("Forget"), Kind::Normal, Act::ForgetDevice(d.id.clone()));
    if d.audio {
        row.cut_right(8.0);
        if st.net.pairing.as_ref().is_some_and(|p| p.0 == d.id) {
            ui.busy(row.center(22.0, 22.0));
        } else if d.connected {
            ui.button(row, None, tr("Disconnect"), Kind::Normal, Act::Device(d.id.clone(), false));
        } else {
            ui.button(row, None, tr("Connect"), Kind::Primary, Act::Device(d.id.clone(), true));
        }
    }
    a.cut_top(8.0);
    list_facts(ui, a);
}
fn list_facts(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    for (name, value) in device_facts(ui.st) {
        let mut r = a.cut_top(FACT).inset(4.0, 0.0);
        ui.text(name, r.cut_left(80.0), 12.5, 400, c.dim);
        ui.right(&value, r, 12.5, 400, c.text);
    }
}

/// The picture, the name and the state of a small tile, and what it does.
fn about_tile(st: &State, t: Tile) -> (char, &'static str, Option<bool>, Act) {
    let url = |s: &str| Act::Url(s.into());
    let (dark, focus, quiet) = (st.pal.dark, st.timer.as_ref().is_some_and(|t| t.focus), st.cfg.alerts.do_not_disturb);
    match t {
        Tile::Quiet => (g::BELL, tr("Quiet"), Some(quiet), Act::Set(Rc::new(move |c| c.alerts.do_not_disturb = !quiet))),
        Tile::Focus => (g::FOCUS, tr("Focus"), Some(focus), if focus { Act::TimerStop } else { Act::Focus }),
        Tile::Dark => (if dark { g::MOON } else { g::SUN }, if dark { tr("Dark") } else { tr("Light") }, Some(dark), Act::Dark(!dark)),
        Tile::Screenshot => (g::PICTURE, tr("Screenshot"), None, url("ms-screenclip:")),
        Tile::Picker => (g::PICKER, tr("Colour picker"), None, Act::ColorPicker),
        Tile::Night => (g::NIGHT, tr("Night light"), None, url("ms-settings:nightlight")),
        Tile::Cast => (g::CAST, tr("Cast"), None, url("ms-settings-connectabledevices:devicediscovery")),
        Tile::Access => (g::ACCESS, tr("Accessibility"), None, url("ms-settings:easeofaccess")),
        Tile::WindowsDark => (g::HALF, tr("Dark apps"), Some(st.look.dark), Act::WindowsDark(!st.look.dark)),
        Tile::Awake => (g::CUP, tr("Stay awake"), Some(st.awake), Act::Awake(!st.awake)),
        Tile::Tasks => (g::TASKS, tr("Task Manager"), None, url("taskmgr.exe")),
        Tile::Calculator => (g::CALC, tr("Calculator"), None, url("calc.exe")),
        Tile::Terminal => (g::TERMINAL, tr("Terminal"), None, url("wt.exe")),
        Tile::Files => (g::FOLDER, tr("Files"), None, url("explorer.exe")),
        Tile::Clipboard => (g::PASTE, tr("Clipboard"), None, Act::Open(What::Clips)),
        Tile::Wallpaper => (g::BRUSH, tr("Wallpaper"), None, Act::Open(What::Widget(Island::Wallpaper))),
        Tile::Hotspot => (g::HOTSPOT, tr("Hotspot"), None, url("ms-settings:network-mobilehotspot")),
        Tile::Vpn => (g::VPN, "VPN", None, url("ms-settings:network-vpn")),
        Tile::Display => (g::SCREEN, tr("Display"), None, url("ms-settings:display")),
        Tile::Keyboard => (g::KEYBOARD, tr("Keyboard"), None, url("osk.exe")),
        Tile::Windows => (g::SETTINGS, "Windows", None, url("ms-settings:")),
        Tile::Lock => (g::LOCK, tr("Lock"), None, Act::Session(Session::Lock)),
        Tile::Sleep => (g::MOON, tr("Sleep"), None, Act::Session(Session::Sleep)),
    }
}
fn paint_tile(ui: &Ui, r: Rect, glyph: char, label: &str, lit: bool) {
    let c = ui.c;
    ui.p.fill(r, 15.0, if lit { c.accent } else { c.card });
    ui.p.icon(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 17.0, if lit { c.on_accent } else { c.text });
    ui.center(label, rect(r.x + 3.0, r.bottom() - 25.0, r.w - 6.0, 16.0), 10.8, 400, if lit { c.on_accent } else { c.dim });
}
fn tile(ui: &mut Ui, r: Rect, t: Tile) {
    let (glyph, label, on, act) = about_tile(ui.st, t);
    paint_tile(ui, r, glyph, label, on == Some(true));
    let s = ui.spot(r, label, 15.0, act);
    s.alt = Act::Open(What::Menu(Menu::Tile(t)));
    if let Some(v) = on {
        s.role = Role::Toggle(v);
    }
}
fn unused(st: &State) -> Vec<Tile> {
    Tile::ALL.iter().copied().filter(|t| !st.cfg.quick.tiles.contains(t)).collect()
}
fn tiles_height(st: &State) -> f32 {
    let part = |n: usize| if n > 0 { SECTION + n.div_ceil(4) as f32 * 78.0 } else { 0.0 };
    part(st.cfg.quick.tiles.len()) + part(unused(st).len()) + 24.0
}
/// Those on the panel, and those that could be: a click takes one from here to there.
fn all_tiles(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    for (on, list) in [(true, st.cfg.quick.tiles.clone()), (false, unused(st))] {
        if list.is_empty() {
            continue;
        }
        section(ui, &mut a, if on { tr("On the panel") } else { tr("More tiles") }, None);
        for four in list.chunks(4) {
            for (t, r) in four.iter().zip(a.cut_top(78.0).columns(4, 8.0)) {
                let r = rect(r.x, r.y + 6.0, r.w, 66.0);
                let (glyph, label, ..) = about_tile(st, *t);
                paint_tile(ui, r, glyph, label, false);
                let b = rect(r.right() - 20.0, r.y - 5.0, 20.0, 20.0);
                ui.p.circle(b.cx(), b.cy(), 10.0, if on { c.bad } else { c.accent });
                ui.p.icon(if on { g::CLOSE } else { g::ADD }, b, 9.0, c.on_accent);
                let s = ui.spot(r, &format!("{}: {label}", if on { tr("Remove") } else { tr("Add") }), 15.0, Act::TileOn(*t, !on));
                if on {
                    s.alt = Act::Open(What::Menu(Menu::Tile(*t)));
                }
            }
        }
    }
    ui.center(tr("Right-click a tile to move it"), a.cut_top(24.0), 11.5, 400, c.faint);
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
        ui.text(&format!("{}%", b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        let sub = if b.charging {
            tr("Charging").to_string()
        } else if b.plugged {
            tr("Plugged in").to_string()
        } else {
            b.minutes.map_or(tr("On battery").to_string(), |m| format!("{} {}", smooth_core::date::span(m as i64 * 60), tr("left")))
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
        Quick::Wifi => networks(ui, a),
        Quick::Network => {
            let at = &st.wifi_at;
            let w = st.net.networks.iter().find(|w| w.ssid == *at);
            let i = st.net.info.as_ref().filter(|i| i.ssid == *at);
            let auto = i.and_then(|i| i.auto);
            let mut row = a.cut_top(46.0).inset(0.0, 4.0);
            if auto.is_some() {
                let l = tr("Forget");
                ui.button(row.cut_right((row.w - 8.0) / 2.0), Some(g::DELETE), l, Kind::Normal, Act::Forget(at.clone()));
                row.cut_right(8.0);
            }
            if w.is_some_and(|w| w.connected) {
                ui.button(row, None, tr("Disconnect"), Kind::Normal, Act::Disconnect);
            } else if st.net.joining.as_ref() == Some(at) {
                ui.busy(row.center(22.0, 22.0));
            } else {
                ui.button(row, None, tr("Connect"), Kind::Primary, Act::Connect(at.clone(), w.is_some_and(|w| w.secure && !w.known)));
            }
            if let Some(on) = auto {
                let r = a.cut_top(44.0).inset(4.0, 2.0);
                ui.text(tr("Connect automatically"), r, 13.0, 400, c.text);
                ui.toggle(r, 0.0, 12.0, on, tr("Connect automatically"), Act::AutoJoin(at.clone(), !on));
                if w.is_some_and(|w| w.secure) {
                    let mut r = a.cut_top(44.0).inset(4.0, 2.0);
                    let seen = i.and_then(|i| i.password.as_deref());
                    let (glyph, label) = if seen.is_some() { (g::HIDE, tr("Hide the password")) } else { (g::EYE, tr("Show the password")) };
                    ui.icon_button(r.cut_right(36.0).center(34.0, 34.0), glyph, label, Act::SavedPassword);
                    if let Some(p) = seen.filter(|p| !p.is_empty()) {
                        ui.icon_button(r.cut_right(36.0).center(34.0, 34.0), g::COPY, tr("Copy"), Act::Copy(p.into()));
                    }
                    ui.text(tr("Password"), r.cut_left(90.0), 13.0, 400, c.text);
                    let shown = match seen {
                        None => "••••••••",
                        Some("") => tr("Windows does not tell"),
                        Some(p) => p,
                    };
                    ui.right(shown, r.inset(6.0, 0.0), 13.0, 400, c.dim);
                }
            }
            for (name, value) in facts(st) {
                let mut r = a.cut_top(FACT).inset(4.0, 0.0);
                ui.text(name, r.cut_left(80.0), 12.5, 400, c.dim);
                ui.right(&value, r, 12.5, 400, c.text);
            }
            a.cut_top(8.0);
            let Some(i) = i.filter(|i| i.interface.is_some()) else { return };
            a.cut_top(12.0);
            ui.text(tr("DNS for this network"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            let now = smooth_platform::dns::service(&i.chosen).map(|s| s.name);
            let mut service = |ui: &mut Ui, name: &str, about: &str, on: bool, servers: Vec<std::net::IpAddr>| {
                let r = a.cut_top(SERVICE).inset(0.0, 2.0);
                ui.p.fill(r, 12.0, if on { c.accent.alpha(0.22) } else { c.card });
                let act = if on { Act::None } else { Act::Dns(name.into(), servers) };
                let s = ui.spot(r, name, 12.0, act);
                s.role = Role::Radio(on);
                s.detail = about.into();
                let mut r = r.inset(14.0, 0.0);
                if on {
                    ui.p.icon(g::CHECK, r.cut_right(20.0), 13.0, c.accent);
                }
                ui.text(name, rect(r.x, r.cy() - 18.0, r.w, 19.0), 13.0, if on { 600 } else { 400 }, c.text);
                ui.text(about, rect(r.x, r.cy() + 1.0, r.w, 16.0), 11.5, 400, c.dim);
            };
            service(ui, tr("Automatic"), tr("What the router says"), i.chosen.is_empty(), vec![]);
            for s in &smooth_platform::dns::SERVICES {
                let about = format!("{} · {}", tr(s.about), s.servers[0]);
                service(ui, s.name, &about, now == Some(s.name), s.servers.iter().filter_map(|a| a.parse().ok()).collect());
            }
            let mut f = a.cut_top(48.0).inset(0.0, 5.0);
            ui.button(f.cut_right(70.0), None, tr("Use"), Kind::Normal, Act::Submit(Field::Dns));
            f.cut_right(8.0);
            let own = if now.is_none() && !i.chosen.is_empty() { i.chosen.join(", ") } else { tr("Your own: 1.1.1.1, 8.8.8.8").into() };
            ui.field(f, Field::Dns, &own, Some(g::GLOBE), 13.0);
        }
        Quick::Bluetooth => devices(ui, a),
        Quick::Device => device(ui, a),
        Quick::Tiles => all_tiles(ui, a),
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
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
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
