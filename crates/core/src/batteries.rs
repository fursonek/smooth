//! Battery readings of connected peripherals. Unknown levels never stand in for zero.
use crate::bluetooth::{Bluetooth, DeviceKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Battery {
    pub name: String,
    pub kind: DeviceKind,
    /// Windows groups the interfaces of one physical device under this ID. Zero if unavailable.
    pub container: u128,
    pub percent: u8,
    pub charging: bool,
}

impl Battery {
    pub fn level(&self) -> String {
        crate::i18n::percent(self.percent)
    }
}

/// Keep the two sources separate. Windows Gaming Input does not give a container ID.
#[derive(Debug, Default)]
pub struct Receivers {
    pub hid: Vec<Battery>,
    pub controllers: Vec<Battery>,
}

impl Receivers {
    /// Start with the existing Bluetooth list. Where Windows has no level, keep the HID reading.
    pub fn merge(&self, devices: &[Bluetooth]) -> Vec<Battery> {
        let mut all: Vec<_> =
            devices.iter().filter(|d| d.connected).filter_map(|d| Some(Battery { name: d.name.clone(), kind: d.kind, container: d.container, percent: d.battery?, charging: false })).collect();
        for b in &self.hid {
            if b.container == 0 || !all.iter().any(|d| d.container == b.container) {
                all.push(b.clone());
            }
        }
        // Match each physical pad at most once, even when it appeared in both lists above.
        let mut pads: Vec<_> = all.iter().filter(|b| b.kind == DeviceKind::Gamepad).map(|b| b.name.clone()).collect();
        for b in &self.controllers {
            if let Some(i) = pads.iter().position(|name| name.eq_ignore_ascii_case(&b.name)) {
                pads.swap_remove(i);
            } else {
                all.push(b.clone());
            }
        }
        all.sort_by_cached_key(|b| b.name.to_lowercase());
        all
    }
}

/// Keep the same order as the panel. When space runs out, drop the fullest first.
pub fn on_bar(all: &[Battery]) -> Vec<&Battery> {
    let mut shown = Vec::with_capacity(4);
    for b in all {
        shown.push(b);
        if shown.len() > 3 {
            let fullest = (0..shown.len()).max_by_key(|i| shown[*i].percent).unwrap();
            shown.remove(fullest);
        }
    }
    shown
}

/// HID Battery Strength and Windows controller capacities need not be out of 100.
pub fn percent(value: i64, min: i32, max: i32) -> Option<u8> {
    let (min, max) = (i64::from(min), i64::from(max));
    if min < 0 || max <= min || !(min..=max).contains(&value) {
        return None;
    }
    let span = max - min;
    Some((((value - min) * 100 + span / 2) / span) as u8)
}

/// A7 V2 device info on the receiver. The payload after the report ID is inverted.
/// See OpenMouse-Project/mouse-protocol, docs/mchose-protocol.md.
pub fn a7(report: &[u8]) -> Option<(u8, bool)> {
    let [0x11 | 0x12, cmd, vid_lo, vid_hi, _, _, _, _, _, _, flags, level, charging, ..] = *report else { return None };
    let level = !level;
    if cmd != !0x06 || !matches!(u16::from_le_bytes([!vid_lo, !vid_hi]), 0x3837 | 0x41e4) || (!flags & 8) == 0 || level > 100 {
        return None;
    }
    Some((level, charging != 0xff))
}

#[derive(Debug, PartialEq, Eq)]
pub enum X9 {
    Level(u8, bool),
    Offline,
    Ignore,
}

/// MCHOSE X9 on its 2.4 GHz receiver. State 00 alone does not confirm a level.
/// See Sapd/HeadsetControl, lib/devices/mchose_x9.hpp, and BatteryHub's MCHOSE driver.
pub fn x9(report: &[u8]) -> X9 {
    match *report {
        [0x55, 0x65, level @ 0..=100, state @ 2..=4, ..] => X9::Level(level, state == 3),
        [0x55, 0x65, _, 0x1a, ..] => X9::Offline,
        _ => X9::Ignore,
    }
}

/// A DualSense only sends battery status in its long reports. Never change its mode.
pub fn dualsense(report: &[u8]) -> Option<(u8, bool)> {
    let status = match report.first()? {
        // A short Bluetooth report can arrive padded to 78 bytes with the same ID as USB.
        0x01 if report.len() == 64 => report[53],
        0x31 if report.len() >= 78 => report[54],
        _ => return None,
    };
    let step = status & 15;
    match status >> 4 {
        2 => Some((100, false)),
        state @ 0..=1 if step <= 10 => Some(((step * 10 + 5).min(100), state == 1)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_connected_device_with_a_level_can_replace_a_hid_reading() {
        let mouse = |container| Battery { name: "Mouse".into(), kind: DeviceKind::Mouse, container, percent: 40, charging: false };
        let bluetooth = |container, connected, battery| Bluetooth { name: "Mouse".into(), kind: DeviceKind::Mouse, container, connected, battery, ..Default::default() };
        let paired = [bluetooth(1, true, Some(0)), bluetooth(2, false, Some(30)), bluetooth(3, true, None)];
        let all = Receivers { hid: vec![mouse(1), mouse(2), mouse(3), mouse(0), mouse(0)], controllers: vec![] }.merge(&paired);
        assert_eq!(all.iter().map(|b| (b.container, b.percent)).collect::<Vec<_>>(), [(1, 0), (2, 40), (3, 40), (0, 40), (0, 40)]);
    }

    #[test]
    fn one_controller_report_per_pad_even_when_bluetooth_and_hid_overlap() {
        let pad = |container, percent| Battery { name: "Pad".into(), kind: DeviceKind::Gamepad, container, percent, charging: false };
        let known = Bluetooth { name: "PAD".into(), kind: DeviceKind::Gamepad, connected: true, container: 7, battery: Some(60), ..Default::default() };
        let found = Receivers { hid: vec![pad(7, 61)], controllers: vec![pad(0, 62), pad(0, 20)] };
        let all = found.merge(&[known]);
        assert_eq!(all.iter().map(|b| (b.container, b.percent)).collect::<Vec<_>>(), [(7, 60), (0, 20)]);
    }

    #[test]
    fn lowest_three_in_panel_order() {
        let all = [60, 90, 0, 100, 25].map(|percent| Battery { name: String::new(), kind: DeviceKind::Other, container: 0, percent, charging: false });
        assert!(on_bar(&[]).is_empty());
        assert_eq!(on_bar(&all[..2]), [&all[0], &all[1]]);
        assert_eq!(on_bar(&all), [&all[0], &all[2], &all[4]]);
    }

    #[test]
    fn scale_only_valid_levels() {
        assert_eq!(percent(128, 0, 255), Some(50));
        assert_eq!(percent(1, 1, 100), Some(0));
        assert_eq!(percent(100, 0, 100), Some(100));
        assert_eq!(percent(255, 0, 100), None);
        assert_eq!(percent(0, 0, 0), None);
        assert_eq!(percent(-1, 0, 1), None);
    }

    #[test]
    fn a7_must_report_a_live_device() {
        let mut mouse = [0x11, !6, !0x37, !0x38, !0x21, !0x40, 0, 0, 0, 0, !8, !64, !1];
        assert_eq!(a7(&mouse), Some((64, true)));
        mouse[10] = !0;
        assert_eq!(a7(&mouse), None);
        assert_eq!(a7(&mouse[..9]), None);
        assert_eq!(a7(&[0x11, 0xf9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]), None);
    }

    #[test]
    fn x9_distinguishes_levels_from_receiver_status() {
        assert_eq!(x9(&[0x55, 0x65, 0x32, 2]), X9::Level(50, false));
        assert_eq!(x9(&[0x55, 0x65, 10, 2]), X9::Level(10, false));
        assert_eq!(x9(&[0x55, 0x65, 0, 2]), X9::Level(0, false));
        assert_eq!(x9(&[0x55, 0x65, 41, 3]), X9::Level(41, true));
        assert_eq!(x9(&[0x55, 0x65, 100, 4]), X9::Level(100, false));
        assert_eq!(x9(&[0x55, 0x65, 41, 0x1a]), X9::Offline);
        assert_eq!(x9(&[0x55, 0x65, 0x0a, 0]), X9::Ignore);
        assert_eq!(x9(&[0x55, 0x65, 1, 0]), X9::Ignore);
        assert_eq!(x9(&[0x55, 0x65, 255, 2]), X9::Ignore);
        assert_eq!(x9(&[0x55, 0x66, 42, 2]), X9::Ignore);
        assert_eq!(x9(&[0x55, 0x65, 42]), X9::Ignore);
    }

    #[test]
    fn controller_reports() {
        let mut report = [0; 78];
        report[0] = 1;
        report[53] = 0x14;
        assert_eq!(dualsense(&report[..64]), Some((45, true)));
        assert_eq!(dualsense(&report[..10]), None);
        assert_eq!(dualsense(&report), None);
        report[0] = 0x31;
        report[54] = 0x2a;
        assert_eq!(dualsense(&report), Some((100, false)));
        report[54] = 0xff;
        assert_eq!(dualsense(&report), None);
    }
}
