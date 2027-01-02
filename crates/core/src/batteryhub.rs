//! Batteries that Windows does not know, such as those of mice and headsets with a receiver of their own. The drivers of BatteryHub
//! ask for them: <https://github.com/krisgfx9/Wireless-Device-Battery-Monitor>. They are in the crate `smooth-drivers`.
use crate::bluetooth::{Bluetooth, DeviceKind};
use serde_json::{json, Value};

/// A device as BatteryHub knows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub name: String,
    pub kind: DeviceKind,
    /// `None` until it has told it.
    pub percent: Option<u8>,
    /// On power, and not full yet. Not every device tells.
    pub charging: bool,
    /// How it is connected, in a word that needs no translation.
    pub via: &'static str,
    /// Its number in Windows; 0 if BatteryHub does not say.
    pub container: u128,
    /// Whether it may be one of those that Windows has in its own list.
    pub bluetooth: bool,
}

/// What the drivers have found, without the devices that are away. The `status.json` of BatteryHub looks the same.
pub fn read(json: &str) -> Vec<Found> {
    let Ok(all) = serde_json::from_str::<Value>(json) else { return vec![] };
    let one = |d: &Value| {
        let text = |key: &str| d[key].as_str().unwrap_or("").trim();
        let percent = d["percent"].as_u64().filter(|p| *p <= 100).map(|p| p as u8);
        let (name, via) = (text("name"), text("via"));
        if name.is_empty() || d["connected"].as_bool() == Some(false) {
            return None;
        }
        let kind = match text("kind") {
            "headset" => DeviceKind::Headphones,
            "mouse" | "touchpad" => DeviceKind::Mouse,
            "keyboard" => DeviceKind::Keyboard,
            "gamepad" => DeviceKind::Gamepad,
            "phone" => DeviceKind::Phone,
            "speaker" => DeviceKind::Speaker,
            _ => DeviceKind::Other,
        };
        let container = text("key").strip_prefix("bt:").map_or(0, number);
        // There are receivers whose battery is read over Bluetooth.
        let bluetooth = container != 0 || via.contains("Bluetooth") && !via.contains("receiver");
        let has = |words: &[&str]| words.iter().any(|w| via.contains(w));
        let via = match () {
            _ if bluetooth => "Bluetooth",
            _ if has(&["receiver", "dongle", "2.4 GHz", "Wireless adapter", "Base station"]) => "2.4 GHz",
            _ if has(&["USB"]) => "USB",
            _ => "",
        };
        Some(Found { name: name.into(), kind, percent, charging: d["charging"].as_bool() == Some(true), via, container, bluetooth })
    };
    all["devices"].as_array().map_or(vec![], |d| d.iter().filter_map(one).collect())
}

/// What the second set of drivers has found: the crate `smooth-drivers-more`.
#[derive(Clone, Debug, PartialEq)]
pub struct Extra {
    pub name: String,
    /// In the words of BatteryHub, such as "mouse".
    pub kind: &'static str,
    pub percent: u8,
    pub charging: bool,
    pub bluetooth: bool,
}
/// Maker and model of all devices in there, also of those that are away.
pub fn ids(json: &str) -> Vec<(u16, u16)> {
    let Ok(all) = serde_json::from_str::<Value>(json) else { return vec![] };
    let hex = |s: &str| u16::from_str_radix(s, 16).ok();
    let one = |d: &Value| d["id"].as_str()?.split_once(':').and_then(|(v, p)| Some((hex(v)?, hex(p)?)));
    all["devices"].as_array().map_or(vec![], |d| d.iter().filter_map(one).filter(|id| *id != (0, 0)).collect())
}
/// The same text with more devices in it. One that is there by its name already stays as it is.
pub fn with(json: &str, more: &[Extra]) -> String {
    let Ok(mut all) = serde_json::from_str::<Value>(json) else { return json.into() };
    let Some(devices) = all["devices"].as_array_mut().filter(|_| !more.is_empty()) else { return json.into() };
    for m in more {
        let there = devices.iter().any(|d| d["connected"].as_bool() != Some(false) && d["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&m.name)));
        if !there {
            // One that charges may just as well be on its cable.
            let via = if m.bluetooth {
                "Bluetooth"
            } else if m.charging {
                ""
            } else {
                "2.4 GHz receiver"
            };
            devices.push(json!({ "name": m.name, "kind": m.kind, "via": via, "percent": m.percent, "charging": m.charging, "connected": true }));
        }
    }
    all.to_string()
}
/// `{00000000-0000-0000-0000-000000000000}` as a number.
fn number(guid: &str) -> u128 {
    let digits: String = guid.chars().filter(|c| !matches!(c, '{' | '}' | '-')).collect();
    u128::from_str_radix(&digits, 16).unwrap_or(0)
}

/// Whether one name has all the words of the other in a row: "LIFT" and "Logitech LIFT Mouse", but not "Pad" and "iPad".
fn alike(a: &str, b: &str) -> bool {
    let words = |s: &str| format!(" {} ", s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let (a, b) = (words(a), words(b));
    !a.trim().is_empty() && !b.trim().is_empty() && (a.contains(&b) || b.contains(&a))
}

/// Give the Bluetooth devices the levels that Windows does not know. What is left over are devices of their own.
pub fn merge(devices: &mut [Bluetooth], found: Vec<Found>) -> Vec<Bluetooth> {
    let fill = |d: &mut Bluetooth, f: &Found| {
        if d.connected {
            d.battery = d.battery.or(f.percent);
            d.charging |= f.charging;
        }
    };
    // By their number first, so that a name does not take what belongs to another device of the model.
    let mut taken = vec![];
    let mut rest = vec![];
    // Windows lists those with Bluetooth, so there has to be something to add.
    for f in found.into_iter().filter(|f| !f.bluetooth || f.percent.is_some() || f.charging) {
        match devices.iter().position(|d| f.container != 0 && d.container == f.container) {
            Some(i) => {
                fill(&mut devices[i], &f);
                taken.push(i);
            }
            None => rest.push(f),
        }
    }
    rest.retain(|f| {
        // A controller has a switch for how it is connected, and its receiver keeps the last level for a while.
        if f.container != 0 || !f.bluetooth && f.kind != DeviceKind::Gamepad {
            return true;
        }
        let like: Vec<usize> = (0..devices.len()).filter(|i| !taken.contains(i) && devices[*i].connected && alike(&devices[*i].name, &f.name)).collect();
        match like[..] {
            [] => true,
            [i] => {
                fill(&mut devices[i], f);
                taken.push(i);
                false
            }
            // It is one of them, but nobody knows which. It only has to be said when one has no level.
            _ => like.iter().any(|i| devices[*i].battery.is_none()),
        }
    });
    let mut rest: Vec<_> = rest.into_iter().map(|f| Bluetooth { name: f.name, connected: true, battery: f.percent, charging: f.charging, kind: f.kind, via: f.via, ..Default::default() }).collect();
    rest.sort_by_key(|d| d.name.to_lowercase());
    rest
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paired(name: &str, container: u128, connected: bool, battery: Option<u8>) -> Bluetooth {
        Bluetooth { name: name.into(), container, connected, battery, ..Default::default() }
    }
    fn found(name: &str, container: u128, bluetooth: bool, percent: u8) -> Found {
        Found { name: name.into(), container, bluetooth, percent: Some(percent), ..Default::default() }
    }
    fn levels(all: &[Bluetooth]) -> Vec<(&str, Option<u8>)> {
        all.iter().map(|d| (d.name.as_str(), d.battery)).collect()
    }
    #[test]
    fn the_second_drivers_only_add() {
        let text = r#"{"devices":[{"id":"1532:053a","name":"Razer","kind":"headset","via":"2.4 GHz receiver","percent":40},{"id":"0000:0000","name":"Old"}]}"#;
        assert_eq!(ids(text), [(0x1532, 0x053a)]);
        assert_eq!(with(text, &[]), text);
        let extra = |name: &str, percent| Extra { name: name.into(), kind: "mouse", percent, charging: false, bluetooth: false };
        let all = read(&with(text, &[extra("razer", 90), extra("Rapoo VT9", 70)]));
        assert_eq!(all.iter().map(|f| (f.name.as_str(), f.percent, f.via)).collect::<Vec<_>>(), [("Razer", Some(40), "2.4 GHz"), ("Old", None, ""), ("Rapoo VT9", Some(70), "2.4 GHz")]);
        assert_eq!(with("not json", &[extra("x", 1)]), "not json");
    }
    #[test]
    fn reads_what_batteryhub_writes() {
        let json = r#"{ "version": 1, "updated": "2027-01-01T12:00:00Z", "source": "snapshot", "devices": [
            {"key": "logitech:4093", "name": "PRO X", "kind": "mouse", "via": "Logitech receiver", "percent": 64, "live": true, "connected": true},
            {"key": "bt:{0000000A-0000-0000-0000-00000000000B}", "name": "Buds", "kind": "headset", "via": "Bluetooth", "percent": 30, "connected": true},
            {"key": "g", "name": "Pad", "kind": "gamepad", "via": "2.4 GHz receiver (battery over Bluetooth LE)", "percent": 5, "asleep": true, "connected": true},
            {"key": "x", "name": "Silent", "kind": "keyboard", "via": "HID", "percent": -1, "connected": true},
            {"key": "y", "name": "Away", "kind": "headset", "via": "USB", "percent": 50, "connected": false},
            {"key": "z", "name": "Odd", "percent": 300}, {"percent": 4}, 7 ] }"#;
        let all = read(json);
        assert_eq!(
            all.iter().map(|f| (f.name.as_str(), f.kind, f.percent, f.bluetooth)).collect::<Vec<_>>(),
            [
                ("PRO X", DeviceKind::Mouse, Some(64), false),
                ("Buds", DeviceKind::Headphones, Some(30), true),
                ("Pad", DeviceKind::Gamepad, Some(5), false),
                ("Silent", DeviceKind::Keyboard, None, false),
                ("Odd", DeviceKind::Other, None, false)
            ]
        );
        assert_eq!(all.iter().map(|f| f.via).collect::<Vec<_>>(), ["2.4 GHz", "Bluetooth", "2.4 GHz", "", ""]);
        assert_eq!(all[1].container, 0xA << 96 | 0xB);
        for broken in ["", "{", "[]", "7", r#"{"devices": 3}"#, r#"{"devices": [[]]}"#] {
            assert!(read(broken).is_empty(), "{broken}");
        }
    }
    #[test]
    fn a_device_with_a_receiver_stands_for_itself() {
        // The same mouse may be paired as well, and not be connected that way.
        let mut own = vec![paired("PRO X", 1, false, None)];
        let rest = merge(&mut own, vec![found("PRO X", 0, false, 64), found("Arctis", 0, false, 20)]);
        assert_eq!((levels(&own), levels(&rest)), (vec![("PRO X", None)], vec![("Arctis", Some(20)), ("PRO X", Some(64))]));
        assert!(rest.iter().all(|d| d.connected && !d.audio));
    }
    #[test]
    fn a_bluetooth_device_is_not_there_twice() {
        let mut own = vec![paired("LIFT", 1, true, None), paired("Buds", 2, true, Some(80)), paired("Old", 3, false, None)];
        let rest = merge(&mut own, vec![found("Logitech LIFT Mouse", 0, true, 40), found("Renamed", 2, true, 77), found("Anything", 3, true, 9)]);
        assert_eq!(levels(&own), [("LIFT", Some(40)), ("Buds", Some(80)), ("Old", None)], "what Windows says comes first");
        assert!(rest.is_empty());
    }
    #[test]
    fn a_controller_is_not_there_twice_after_its_switch_was_moved() {
        let pad = || Found { kind: DeviceKind::Gamepad, ..found("8BitDo Ultimate 2 Wireless", 0, false, 100) };
        let mut own = vec![paired("8BitDo Ultimate 2 Wireless", 1, true, Some(90))];
        assert!(merge(&mut own, vec![pad()]).is_empty());
        assert_eq!(levels(&own), [("8BitDo Ultimate 2 Wireless", Some(90))]);
        // Only paired, it is there through its receiver.
        let mut own = vec![paired("8BitDo Ultimate 2 Wireless", 1, false, None)];
        assert_eq!(levels(&merge(&mut own, vec![pad()])), [("8BitDo Ultimate 2 Wireless", Some(100))]);
    }
    #[test]
    fn one_that_has_not_told_its_level_is_shown_without() {
        let silent = |name: &str, bluetooth| Found { percent: None, ..found(name, 0, bluetooth, 0) };
        let rest = merge(&mut [], vec![silent("G435", false), silent("Buds", true)]);
        assert_eq!(levels(&rest), [("G435", None)]);
    }
    #[test]
    fn twins_keep_their_own_levels() {
        let mut own = vec![paired("Pad", 1, true, None), paired("Pad", 2, true, None)];
        assert!(merge(&mut own, vec![found("Pad", 2, true, 40), found("Pad", 1, true, 90)]).is_empty());
        assert_eq!(levels(&own), [("Pad", Some(90)), ("Pad", Some(40))]);
        // Without a number it could be either of them.
        let mut own = vec![paired("Pad", 1, true, None), paired("Pad", 2, true, Some(50))];
        assert_eq!(levels(&merge(&mut own, vec![found("Pad", 0, true, 40)])), [("Pad", Some(40))]);
        assert_eq!(levels(&own), [("Pad", None), ("Pad", Some(50))]);
    }
    #[test]
    fn says_what_is_charging() {
        let json = r#"{"devices": [{"name": "Mouse", "percent": 40, "charging": true}, {"name": "Pad", "percent": 90, "charging": false}, {"name": "Old", "percent": 5}]}"#;
        assert_eq!(read(json).iter().map(|f| f.charging).collect::<Vec<_>>(), [true, false, false]);
        // Windows knows the level, and only the driver that it goes up. One that is away does not charge here.
        let mut own = vec![paired("Pad", 1, true, Some(50)), paired("Buds", 2, false, None), paired("Silent", 3, true, None)];
        let on = |name: &str, n, percent| Found { charging: true, percent, ..found(name, n, true, 0) };
        let rest = merge(&mut own, vec![on("Pad", 1, Some(51)), on("Buds", 2, Some(9)), on("Silent", 3, None), Found { bluetooth: false, ..on("Mouse", 0, Some(40)) }]);
        assert_eq!(own.iter().map(|d| (d.battery, d.charging)).collect::<Vec<_>>(), [(Some(50), true), (None, false), (None, true)]);
        assert_eq!(rest.iter().map(|d| (d.battery, d.charging)).collect::<Vec<_>>(), [(Some(40), true)]);
    }
    #[test]
    fn names_are_compared_by_words() {
        assert!(alike("LIFT", "Logitech Lift-Mouse") && alike("WH-1000XM5", "wh 1000xm5"));
        assert!(!alike("Pad", "iPad") && !alike("", "Pad") && !alike("--", "Pad"));
    }
}
