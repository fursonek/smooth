//! Bluetooth device classification, merging, battery matching, and bar selection.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceKind {
    #[default]
    Other,
    Headphones,
    Speaker,
    Keyboard,
    Mouse,
    Gamepad,
    Phone,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bluetooth {
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub kind: DeviceKind,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct RawDevice {
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub container: Option<u128>,
    pub cod: Option<u32>,
    pub appearance: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Normal,
    Low,
    Critical,
}

pub fn level(percent: u8) -> Level {
    match percent {
        0..=15 => Level::Critical,
        16..=25 => Level::Low,
        _ => Level::Normal,
    }
}

pub fn classify(cod: Option<u32>, appearance: Option<u16>, name: &str) -> DeviceKind {
    if let Some(cod) = cod {
        let major = (cod >> 8) & 0x1F;
        match major {
            0x02 => return DeviceKind::Phone,
            0x04 => {
                let minor = (cod >> 2) & 0x3F;
                return match minor {
                    1 | 2 | 4 | 6 => DeviceKind::Headphones,
                    5 | 8 | 10 => DeviceKind::Speaker,
                    _ => DeviceKind::Headphones,
                };
            }
            0x05 => {
                let top = (cod >> 6) & 0x03;
                if top == 1 || top == 3 {
                    return DeviceKind::Keyboard;
                }
                if top == 2 {
                    return DeviceKind::Mouse;
                }
                let sub = (cod >> 2) & 0x0F;
                if sub == 1 || sub == 2 {
                    return DeviceKind::Gamepad;
                }
            }
            _ => {}
        }
    }

    if let Some(app) = appearance {
        match app {
            0x03C1 => return DeviceKind::Keyboard,
            0x03C2 => return DeviceKind::Mouse,
            0x03C3 | 0x03C4 => return DeviceKind::Gamepad,
            0x0941..=0x0944 => return DeviceKind::Headphones,
            0x0840..=0x084F => return DeviceKind::Speaker,
            0x0040..=0x007F => return DeviceKind::Phone,
            _ => {}
        }
    }

    let lower = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if has(&["headphones", "headset", "airpods", "earbuds", "buds", "wh-1000", "wf-1000", "beats"]) {
        DeviceKind::Headphones
    } else if has(&["mouse", "mx master", "mx anywhere", "trackpad", "trackball"]) {
        DeviceKind::Mouse
    } else if has(&["keyboard", "keychron", "hhkb"]) {
        DeviceKind::Keyboard
    } else if has(&["controller", "gamepad", "xbox", "dualsense", "dualshock", "joy-con"]) {
        DeviceKind::Gamepad
    } else if has(&["speaker", "soundbar", "boombox", "homepod", "sonos"]) {
        DeviceKind::Speaker
    } else if has(&["iphone", "galaxy", "pixel", "phone"]) {
        DeviceKind::Phone
    } else {
        DeviceKind::Other
    }
}

fn valid_battery(v: Option<u8>) -> Option<u8> {
    v.filter(|&p| p <= 100)
}

fn valid_container(c: Option<u128>) -> Option<u128> {
    c.filter(|&id| id != 0)
}

pub fn merge_and_match(classic: Vec<RawDevice>, le: Vec<RawDevice>, levels: &[(String, Option<u128>, u8)]) -> Vec<Bluetooth> {
    struct Entry {
        dev: Bluetooth,
        container: Option<u128>,
    }

    let mut entries: Vec<Entry> = Vec::new();
    for raw in classic.into_iter().chain(le) {
        if raw.name.is_empty() {
            continue;
        }
        let container = valid_container(raw.container);
        let battery = valid_battery(raw.battery);
        let kind = classify(raw.cod, raw.appearance, &raw.name);
        let existing = entries.iter_mut().find(|e| (container.is_some() && e.container == container) || e.dev.name == raw.name);
        match existing {
            Some(e) => {
                e.dev.connected |= raw.connected;
                if e.container.is_none() {
                    e.container = container;
                }
                if e.dev.battery.is_none() {
                    e.dev.battery = battery;
                }
                if e.dev.kind == DeviceKind::Other && kind != DeviceKind::Other {
                    e.dev.kind = kind;
                }
            }
            None => entries.push(Entry { dev: Bluetooth { name: raw.name, connected: raw.connected, battery, kind }, container }),
        }
    }

    let valid_levels: Vec<(&str, Option<u128>, u8)> = levels.iter().filter(|(_, _, v)| *v <= 100).map(|(n, c, v)| (n.as_str(), valid_container(*c), *v)).collect();

    // Pass 1: match by container ID.
    for (_, container, v) in &valid_levels {
        if let Some(id) = container {
            if let Some(e) = entries.iter_mut().find(|e| e.dev.connected && e.container == Some(*id)) {
                e.dev.battery = Some(*v);
            }
        }
    }

    // Pass 2: fallback match by device name prefix for connected devices still missing a battery reading.
    for (name, _, v) in &valid_levels {
        if let Some(e) = entries.iter_mut().find(|e| e.dev.connected && e.dev.battery.is_none() && name.starts_with(&e.dev.name)) {
            e.dev.battery = Some(*v);
        }
    }

    let mut out: Vec<Bluetooth> = entries.into_iter().map(|e| e.dev).collect();
    out.sort_by_key(|d| (!d.connected, d.battery.is_none(), d.name.to_lowercase()));
    out
}

pub fn bar_devices(devices: &[Bluetooth], max: usize) -> (Vec<&Bluetooth>, usize) {
    let all: Vec<&Bluetooth> = devices.iter().filter(|d| d.connected && d.battery.is_some()).collect();
    if all.len() <= max {
        return (all, 0);
    }
    let more = all.len() - max;
    let mut ranked = all;
    ranked.sort_by_key(|d| (d.battery.unwrap_or(101), d.name.to_lowercase()));
    ranked.truncate(max);
    (ranked, more)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(name: &str, connected: bool, battery: Option<u8>, container: Option<u128>) -> RawDevice {
        RawDevice { name: name.into(), connected, battery, container, cod: None, appearance: None }
    }

    #[test]
    fn battery_levels_classify_thresholds() {
        assert_eq!(level(0), Level::Critical);
        assert_eq!(level(15), Level::Critical);
        assert_eq!(level(16), Level::Low);
        assert_eq!(level(25), Level::Low);
        assert_eq!(level(26), Level::Normal);
        assert_eq!(level(100), Level::Normal);
    }

    #[test]
    fn classifies_by_cod_then_appearance_then_name() {
        // Classic CoD: Phone (major 0x02)
        assert_eq!(classify(Some(0x02 << 8), None, "Unknown"), DeviceKind::Phone);
        // Classic CoD: Audio/Video headphones (major 0x04, minor 6) and speaker (minor 5)
        assert_eq!(classify(Some((0x04 << 8) | (6 << 2)), None, "Unknown"), DeviceKind::Headphones);
        assert_eq!(classify(Some((0x04 << 8) | (1 << 2)), None, "Unknown"), DeviceKind::Headphones);
        assert_eq!(classify(Some((0x04 << 8) | (5 << 2)), None, "Unknown"), DeviceKind::Speaker);
        assert_eq!(classify(Some((0x04 << 8) | (8 << 2)), None, "Unknown"), DeviceKind::Speaker);
        // Classic CoD: Peripheral keyboard / mouse / gamepad (major 0x05)
        assert_eq!(classify(Some((0x05 << 8) | (1 << 6)), None, "Unknown"), DeviceKind::Keyboard);
        assert_eq!(classify(Some((0x05 << 8) | (3 << 6)), None, "Unknown"), DeviceKind::Keyboard);
        assert_eq!(classify(Some((0x05 << 8) | (2 << 6)), None, "Unknown"), DeviceKind::Mouse);
        assert_eq!(classify(Some((0x05 << 8) | (2 << 2)), None, "Unknown"), DeviceKind::Gamepad);
        // CoD takes precedence over appearance and name
        assert_eq!(classify(Some((0x05 << 8) | (2 << 6)), Some(0x03C1), "Headphones"), DeviceKind::Mouse);

        // BLE GAP appearance
        assert_eq!(classify(None, Some(0x03C1), "Unknown"), DeviceKind::Keyboard);
        assert_eq!(classify(None, Some(0x03C2), "Unknown"), DeviceKind::Mouse);
        assert_eq!(classify(None, Some(0x03C3), "Unknown"), DeviceKind::Gamepad);
        assert_eq!(classify(None, Some(0x03C4), "Unknown"), DeviceKind::Gamepad);
        assert_eq!(classify(None, Some(0x0941), "Unknown"), DeviceKind::Headphones);
        assert_eq!(classify(None, Some(0x0944), "Unknown"), DeviceKind::Headphones);
        assert_eq!(classify(None, Some(0x0845), "Unknown"), DeviceKind::Speaker);
        assert_eq!(classify(None, Some(0x0040), "Unknown"), DeviceKind::Phone);

        // Name heuristics
        assert_eq!(classify(None, None, "Sony WH-1000XM5"), DeviceKind::Headphones);
        assert_eq!(classify(None, None, "AirPods Pro"), DeviceKind::Headphones);
        assert_eq!(classify(None, None, "MX Master 3S"), DeviceKind::Mouse);
        assert_eq!(classify(None, None, "Keychron K2"), DeviceKind::Keyboard);
        assert_eq!(classify(None, None, "Xbox Wireless Controller"), DeviceKind::Gamepad);
        assert_eq!(classify(None, None, "Sonos Roam"), DeviceKind::Speaker);
        assert_eq!(classify(None, None, "iPhone 17"), DeviceKind::Phone);
        assert_eq!(classify(None, None, "Mystery Gadget"), DeviceKind::Other);
    }

    #[test]
    fn merges_classic_and_le_and_ignores_invalid_values() {
        let mut classic_dev = raw("Headphones", false, Some(255), Some(42));
        classic_dev.cod = Some((0x04 << 8) | (6 << 2));
        let le_dev = raw("Headphones LE", true, Some(75), Some(42));
        let empty = raw("", true, Some(50), Some(99));
        let by_name_c = raw("Keyboard", false, None, Some(0));
        let mut by_name_l = raw("Keyboard", true, Some(101), Some(0));
        by_name_l.appearance = Some(0x03C1);

        let out = merge_and_match(vec![classic_dev, empty, by_name_c], vec![le_dev, by_name_l], &[]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], Bluetooth { name: "Headphones".into(), connected: true, battery: Some(75), kind: DeviceKind::Headphones });
        assert_eq!(out[1], Bluetooth { name: "Keyboard".into(), connected: true, battery: None, kind: DeviceKind::Keyboard });
    }

    #[test]
    fn matches_levels_by_container_then_name_prefix_and_sorts() {
        let classic = vec![raw("Mouse", true, None, Some(10)), raw("AirPods", true, None, Some(20)), raw("Speaker", false, None, Some(30)), raw("Watch", true, None, None)];
        let levels = vec![("Random Driver Name".into(), Some(10), 22), ("AirPods Hands-Free AG Audio".into(), None, 85), ("Speaker Battery".into(), Some(30), 90), ("Watch".into(), None, 255)];
        let out = merge_and_match(classic, vec![], &levels);
        assert_eq!(
            out.iter().map(|d| (d.name.as_str(), d.connected, d.battery)).collect::<Vec<_>>(),
            vec![("AirPods", true, Some(85)), ("Mouse", true, Some(22)), ("Watch", true, None), ("Speaker", false, None)]
        );
    }

    #[test]
    fn bar_devices_keeps_order_when_fitting_and_picks_lowest_when_overflowing() {
        let bt = |name: &str, connected, battery| Bluetooth { name: name.into(), connected, battery, kind: DeviceKind::Other };
        let list = vec![bt("Zebra", true, Some(90)), bt("Alpha", true, Some(40)), bt("Offline", false, Some(5)), bt("NoBat", true, None)];
        let (picked, more) = bar_devices(&list, 3);
        assert_eq!(more, 0);
        assert_eq!(picked.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), vec!["Zebra", "Alpha"]);

        let many = vec![bt("Full", true, Some(95)), bt("Mid", true, Some(50)), bt("LowB", true, Some(20)), bt("LowA", true, Some(20)), bt("High", true, Some(80))];
        let (picked, more) = bar_devices(&many, 3);
        assert_eq!(more, 2);
        assert_eq!(picked.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), vec!["LowA", "LowB", "Mid"]);
    }
}
