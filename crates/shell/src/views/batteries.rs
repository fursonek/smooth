//! Compact previews for the same connected devices shown in Quick settings.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::{percent, tr};
use smooth_core::{rect, Rect};
use smooth_platform::net::Bluetooth;

// Leave room for the clock. Quick settings still lists every paired device.
fn readings(devices: &[Bluetooth]) -> impl Iterator<Item = (&str, u8)> {
    devices
        .iter()
        .filter_map(|device| {
            let level = device.battery?;
            if !device.connected || device.name.is_empty() || level > 100 {
                return None;
            }
            Some((device.name.as_str(), level))
        })
        .take(3)
}

pub(super) fn visible(st: &State) -> impl Iterator<Item = (&str, u8)> {
    let enabled = st.cfg.bar.bluetooth_batteries && st.net.bluetooth == Some(true);
    readings(if enabled { &st.net.devices } else { &[] })
}

pub(crate) fn level(st: &State, name: &str) -> Option<u8> {
    visible(st).find(|(device, _)| *device == name).map(|(_, n)| n)
}

// The Bluetooth list has display names but no device class. Unknown names
// keep the Bluetooth symbol, and the full name is always available on hover.
fn glyph(name: &str) -> char {
    let name = name.to_ascii_lowercase();
    if name.contains("mouse") {
        g::MOUSE
    } else if name.contains("keyboard") {
        g::KEYBOARD
    } else if ["headphone", "headset", "buds", "airpods"].iter().any(|word| name.contains(word)) {
        g::HEADPHONES
    } else {
        g::BLUETOOTH
    }
}

fn dial(ui: &Ui, area: Rect, name: &str, level: u8, large: bool) {
    let c = ui.c;
    let color = match level {
        0..=10 => c.bad,
        11..=20 => c.warn,
        _ => c.accent,
    };
    let (radius, stroke, size) = if large { (21.0, 3.2, 21.0) } else { (11.6, 2.3, 12.0) };
    ui.p.ring(area.cx(), area.cy(), radius, stroke, f32::from(level) / 100.0, color, c.track);
    ui.p.icon(glyph(name), area, size, if level <= 10 { color } else { c.text });
}

pub(super) fn button(ui: &mut Ui, area: Rect, name: &str, level: u8) {
    dial(ui, area, name, level, false);
    let spot = ui.spot(area, name, 14.0, Act::Battery(name.into()));
    spot.detail = percent(level);
    spot.alt = Act::Open(What::Settings(Page::Bar));
}

pub(super) fn card(ui: &mut Ui, name: &str) {
    let Some(n) = level(ui.st, name) else { return };
    let c = ui.c;
    dial(ui, rect(16.0, 15.0, 48.0, 48.0), name, n, true);
    ui.text(name, rect(77.0, 16.0, 181.0, 22.0), 14.0, 600, c.text);
    let detail = format!("{} · {}", percent(n), tr("Connected"));
    ui.text(&detail, rect(77.0, 39.0, 181.0, 21.0), 13.0, 400, c.dim);
    ui.icon_button(rect(267.0, 21.0, 36.0, 36.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Bar)));
    ui.button(rect(14.0, 75.0, 290.0, 35.0), Some(g::BLUETOOTH), "Bluetooth", Kind::Normal, Act::Open(What::Quick(Quick::Bluetooth)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_connected_devices_with_readings_take_space() {
        let device = |name: &str, connected, battery| Bluetooth { name: name.into(), connected, battery };
        let devices = [
            device("Offline", false, Some(62)),
            device("Unknown", true, None),
            device("Invalid", true, Some(255)),
            device("Empty", true, Some(0)),
            device("Full", true, Some(100)),
            device("Mouse", true, Some(32)),
            device("Fourth", true, Some(80)),
        ];
        assert_eq!(readings(&devices).collect::<Vec<_>>(), [("Empty", 0), ("Full", 100), ("Mouse", 32)]);
    }

    #[test]
    fn the_card_follows_the_switch_radio_and_connection() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.net.devices = vec![Bluetooth { name: "Mouse".into(), connected: true, battery: Some(42) }];
        st.net.bluetooth = Some(true);
        assert_eq!(level(&st, "Mouse"), None);
        st.cfg.bar.bluetooth_batteries = true;
        assert_eq!(level(&st, "Mouse"), Some(42));
        st.net.bluetooth = Some(false);
        assert_eq!(level(&st, "Mouse"), None);
        st.net.bluetooth = Some(true);
        st.net.devices[0].connected = false;
        assert_eq!(level(&st, "Mouse"), None);
        st.net.devices[0].connected = true;
        assert_eq!(level(&st, "Mouse"), Some(42));
    }
}
