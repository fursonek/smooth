#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mouse,
    Keyboard,
    Headset,
    Gamepad,
    Phone,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub percent: u8,
    pub charging: bool,
    pub coarse: bool,
}

pub fn scale_hid(vid: u16, val: u32, min: i32, max: i32) -> Option<u8> {
    if (vid == 0x05AC || vid == 0x004C) && val <= 100 {
        return Some(val as u8);
    }
    if max > min {
        let scaled = (val as i64 - min as i64) * 100 / (max as i64 - min as i64);
        return Some(scaled.clamp(0, 100) as u8);
    }
    (val <= 100).then_some(val as u8)
}

pub fn generic_level(percent: u8, charging: bool) -> Option<u8> {
    (percent <= 100 && (percent > 0 || charging)).then_some(percent)
}

pub fn xbox(level: u8) -> Option<u8> {
    Some(match level {
        0 => 5,
        1 => 20,
        2 => 60,
        3 => 100,
        _ => return None,
    })
}

pub fn ds4(report: &[u8]) -> Option<(u8, bool)> {
    let at = match report.first().copied()? {
        0x01 => 30,
        0x11 => 32,
        _ => return None,
    };
    let b = *report.get(at)?;
    let level = b & 0x0F;
    let cable = b & 0x10 != 0;
    let percent = if cable {
        if level >= 11 {
            100
        } else {
            (level * 10).min(100)
        }
    } else {
        (level * 10 + 5).min(100)
    };
    Some((percent, cable && level < 11))
}

pub fn dualsense(report: &[u8]) -> Option<(u8, bool)> {
    let at = match report.first().copied()? {
        0x01 if report.len() > 53 => 53,
        0x31 => 54,
        _ => return None,
    };
    let b = *report.get(at)?;
    let level = b & 0x0F;
    let state = b >> 4;
    let mut percent = (level * 10 + 5).min(100);
    let charging = state == 0x1 || state == 0x2;
    if state == 0x2 {
        percent = 100;
    }
    Some((percent, charging))
}

/// Is `report` what a Logitech device says to `asked`? `Some(Err(()))` when it says no. Anything else is for another
/// question: one that sleeps answers late, and other programs ask things too. So every question carries its own number.
pub fn hidpp_answer<'a>(asked: &[u8], report: &'a [u8]) -> Option<Result<&'a [u8], ()>> {
    let (ask, got) = (asked.get(1..4)?, report.get(1..5)?);
    if got[..3] == *ask {
        return Some(Ok(&report[4..]));
    }
    (got[0] == ask[0] && matches!(got[1], 0x8F | 0xFF) && got[2..4] == ask[1..3]).then_some(Err(()))
}

pub fn hidpp_unified(p: &[u8]) -> Option<(u8, bool)> {
    if p.len() < 3 {
        return None;
    }
    let percent = if p[0] > 0 && p[0] <= 100 {
        p[0]
    } else if p[1] != 0 {
        if p[1] & 8 != 0 {
            100
        } else if p[1] & 4 != 0 {
            60
        } else if p[1] & 2 != 0 {
            20
        } else {
            5
        }
    } else {
        return None;
    };
    Some((percent, (1..=3).contains(&p[2])))
}

pub fn hidpp_status(p: &[u8]) -> Option<(u8, bool)> {
    if p.len() < 3 || p[0] > 100 {
        return None;
    }
    let charging = (1..=4).contains(&p[2]);
    let percent = if p[0] == 0 && p[2] == 3 { 100 } else { p[0] };
    Some((percent, charging))
}

/// The question for the battery of a headset behind a receiver of the newer Logitech kind ("Centurion"). The receiver
/// hands it on, so there is a message in the message. Only asks, changes nothing.
pub fn centurion_ask() -> [u8; 64] {
    let mut m = [0; 64];
    // Report, length, flags, the part that hands on, its function, length of what is inside, and inside: feature 4.
    m[..10].copy_from_slice(&[0x51, 0x08, 0, 0x03, 0x1A, 0, 0x03, 0, 0x04, 0x0A]);
    m
}

/// What such a headset says to `centurion_ask`. `Some(None)`: the receiver says that it is switched off. `None`: this
/// report is about something else, such as that the question was handed on.
pub fn centurion(r: &[u8]) -> Option<Option<(u8, bool)>> {
    if r.len() < 13 || r[0] != 0x51 {
        return None;
    }
    if r[1] == 0x05 && r[3] == 0x03 && r[4] == 0 {
        return (r[6] == 0).then_some(None);
    }
    // 1 and 2 are charging, 3 is full.
    (r[1] == 0x0B && r[3] == 0x03 && r[8] == 0x04 && r[9] == 0x0A && r[10] <= 100).then(|| Some((r[10], matches!(r[12], 1 | 2))))
}

/// The collection a Keychron mouse, or the receiver of one, answers questions on. Their keyboards have other numbers.
pub fn keychron_talks(vid: u16, pid: u16, page: u16, input: u16, output: u16) -> bool {
    matches!(vid, 0x3434 | 0x362D) && pid >> 8 == 0xD0 && page == 0xFFC1 && input == 64 && output == 64
}

/// What a Keychron mouse says to `B3 06`. `Some(None)`: the receiver cannot reach it, because it sleeps or is on its cable.
pub fn keychron(r: &[u8]) -> Option<Option<(u8, bool)>> {
    match r {
        [0xB4, 0x06, ..] if r.len() > 20 && r[20] & 0x7F <= 100 => Some(Some((r[20] & 0x7F, r[20] & 0x80 != 0))),
        [0xB6, 0xE4, _, 0x06, ..] => Some(None),
        _ => None,
    }
}

/// Which mouse is connected to a Keychron receiver, from what it says to `B5 03`.
pub fn keychron_paired(r: &[u8]) -> Option<u16> {
    let slots = r.get(3..18).filter(|_| r[1] == 0x03)?;
    slots.chunks(5).find(|s| s[4] == 1).map(|s| u16::from_le_bytes([s[2], s[3]]))
}

pub fn keychron_name(pid: u16) -> &'static str {
    match pid {
        0xD048 | 0xD068 => "Keychron M5",
        0xD049 => "Keychron M6",
        0xD06D => "Keychron G4",
        0xD033 => "Lemokey G1",
        _ => "Keychron mouse",
    }
}

pub fn razer_percent(raw: u8) -> u8 {
    ((raw as u16 * 100 + 127) / 255) as u8
}

pub fn hyperx_cloud3(report: &[u8], cmd: u8) -> Option<&[u8]> {
    (report.len() >= 5 && report[0] == 0x66 && report[1] == cmd).then_some(report)
}

pub fn hyperx_cloud2(report: &[u8], cmd: u8) -> Option<&[u8]> {
    (report.len() >= 8 && report[0] == 0x06 && report[1] == 0xFF && report[2] == 0xBB && report[3] == cmd).then_some(report)
}

pub fn hyperx_alpha(report: &[u8], cmd: u8) -> Option<&[u8]> {
    (report.len() >= 4 && report[0] == 0x21 && report[2] == cmd).then_some(report)
}

pub fn razer_crc(report: &[u8]) -> u8 {
    report.get(2..88).map(|s| s.iter().fold(0, |a, b| a ^ b)).unwrap_or(0)
}

pub fn kind_from_hid(page: u16, usage: u16) -> Kind {
    match (page, usage) {
        (0x01, 0x02) => Kind::Mouse,
        (0x01, 0x06) => Kind::Keyboard,
        (0x01, 0x04 | 0x05 | 0x08) => Kind::Gamepad,
        (0x0C, _) => Kind::Headset,
        _ => Kind::Other,
    }
}

pub fn kind_from_name(name: &str) -> Kind {
    let n = name.to_ascii_lowercase();
    if n.contains("mouse") || n.contains("mice") {
        Kind::Mouse
    } else if n.contains("keyboard") || n.contains("keys") {
        Kind::Keyboard
    } else if n.contains("head") || n.contains("buds") || n.contains("ear") || n.contains("airpod") {
        Kind::Headset
    } else if n.contains("xbox") || n.contains("dualsense") || n.contains("dualshock") || n.contains("controller") || n.contains("gamepad") {
        Kind::Gamepad
    } else if n.contains("phone") || n.contains("iphone") {
        Kind::Phone
    } else {
        Kind::Other
    }
}

pub fn kind_of(hid: Kind, name: &str) -> Kind {
    if hid != Kind::Other {
        hid
    } else {
        kind_from_name(name)
    }
}

fn key_name(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

pub fn merge(mut cells: Vec<Cell>) -> Vec<Cell> {
    cells.retain(|c| !c.name.is_empty() && c.percent <= 100);
    cells.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    // An Xbox controller on Bluetooth is known twice, and there its real level is known.
    let pads = cells.iter().filter(|c| c.id.starts_with("bt:") && c.kind == Kind::Gamepad && c.name.to_lowercase().contains("xbox")).count();
    let mut twice = 0;
    cells.retain(|c| {
        let again = c.id.starts_with("xbox:") && twice < pads;
        twice += again as usize;
        !again
    });
    let mut out: Vec<Cell> = vec![];
    for c in cells {
        if let Some(had) = out.iter_mut().find(|o| o.id == c.id || key_name(&o.name) == key_name(&c.name)) {
            if (had.coarse && !c.coarse) || (had.percent == 0 && c.percent > 0) {
                *had = c;
            }
            continue;
        }
        out.push(c);
    }
    out.sort_by_key(|c| (c.percent, c.name.to_lowercase()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hid_values_become_a_percentage() {
        assert_eq!(scale_hid(0x046D, 50, 0, 100), Some(50));
        assert_eq!(scale_hid(0x046D, 128, 0, 255), Some(50));
        assert_eq!(scale_hid(0x004C, 80, 0, 255), Some(80));
        assert_eq!(scale_hid(0x046D, 3, 5, 5), Some(3));
        assert_eq!(scale_hid(0x046D, 300, 0, 0), None);
    }

    #[test]
    fn a_generic_zero_is_not_an_empty_battery() {
        assert_eq!(generic_level(0, false), None);
        assert_eq!(generic_level(0, true), Some(0));
        assert_eq!(generic_level(40, false), Some(40));
        assert_eq!(generic_level(101, false), None);
    }

    #[test]
    fn xbox_steps_and_playstation_reports() {
        assert_eq!(xbox(0), Some(5));
        assert_eq!(xbox(3), Some(100));
        assert_eq!(xbox(9), None);
        let mut ds4 = vec![0u8; 32];
        ds4[0] = 0x01;
        ds4[30] = 0x08;
        assert_eq!(ds4_level(&ds4), Some((85, false)));
        ds4[30] = 0x14;
        assert_eq!(ds4_level(&ds4), Some((40, true)));
        let mut sense = vec![0u8; 55];
        sense[0] = 0x01;
        sense[53] = 0x15;
        assert_eq!(dualsense(&sense), Some((55, true)));
        sense[53] = 0x2A;
        assert_eq!(dualsense(&sense), Some((100, true)));
        sense[0] = 0x31;
        sense[54] = 0x04;
        assert_eq!(dualsense(&sense), Some((45, false)));
    }

    fn ds4_level(r: &[u8]) -> Option<(u8, bool)> {
        ds4(r)
    }

    #[test]
    fn a_late_answer_is_not_taken_for_the_next_one() {
        // Asked for one feature, then for another; what comes is about the first.
        let (first, second) = ([0x11, 1, 0, 0x08, 0x10, 0x04], [0x11, 1, 0, 0x09, 0x10, 0x00]);
        let late = [0x11, 1, 0, 0x08, 8, 0, 5];
        assert_eq!(hidpp_answer(&second, &late), None);
        assert_eq!(hidpp_answer(&first, &late), Some(Ok(&[8, 0, 5][..])));
        // Nobody in this place, in the short and in the long form.
        assert_eq!(hidpp_answer(&first, &[0x10, 1, 0x8F, 0, 0x08, 8, 0]), Some(Err(())));
        assert_eq!(hidpp_answer(&first, &[0x11, 1, 0xFF, 0, 0x08, 2, 0]), Some(Err(())));
        assert_eq!(hidpp_answer(&first, &[0x10, 2, 0x8F, 0, 0x08, 8, 0]), None);
        assert_eq!(hidpp_answer(&first, &[0x10]), None);
    }

    #[test]
    fn logitech_and_razer_replies() {
        assert_eq!(hidpp_unified(&[72, 0, 0]), Some((72, false)));
        assert_eq!(hidpp_unified(&[0, 4, 1]), Some((60, true)));
        assert_eq!(hidpp_status(&[0, 0, 3]), Some((100, true)));
        assert_eq!(hidpp_status(&[41, 0, 0]), Some((41, false)));
        assert_eq!(razer_percent(255), 100);
        assert_eq!(razer_percent(128), 50);
        assert_eq!(hyperx_cloud3(&[0x66, 0x89, 0x0E, 0x10, 47], 0x89).map(|r| r[4]), Some(47));
        assert_eq!(hyperx_cloud3(&[0x66, 0x82, 1], 0x89), None);
        assert_eq!(hyperx_cloud2(&[0x06, 0xFF, 0xBB, 0x02, 0, 0, 0, 73], 0x02).map(|r| r[7]), Some(73));
        assert_eq!(hyperx_alpha(&[0x21, 0xBB, 0x0B, 64], 0x0B).map(|r| r[3]), Some(64));
        let mut r = [0u8; 90];
        r[6] = 0x07;
        r[7] = 0x80;
        assert_eq!(razer_crc(&r), 0x87);
    }

    #[test]
    fn a_headset_behind_a_newer_logitech_receiver() {
        let report = |b: &[u8]| {
            let mut r = [0u8; 64];
            r[..b.len()].copy_from_slice(b);
            r
        };
        assert_eq!(centurion(&report(&[0x51, 0x0B, 0, 3, 0x10, 0, 6, 0, 4, 0x0A, 94, 0, 0])), Some(Some((94, false))));
        assert_eq!(centurion(&report(&[0x51, 0x0B, 0, 3, 0x10, 0, 6, 0, 4, 0x0A, 40, 0, 2])), Some(Some((40, true))));
        assert_eq!(centurion(&report(&[0x51, 0x05, 0, 3, 0, 0, 0])), Some(None), "switched off");
        assert_eq!(centurion(&report(&[0x51, 0x05, 0, 3, 0, 0, 1])), None, "just switched on");
        assert_eq!(centurion(&report(&[0x51, 0x03, 0, 3, 0x1A])), None, "handed on");
        assert_eq!(centurion(&report(&[0x51, 0x0B, 0, 3, 0x10, 0, 6, 0, 4, 0x01, 94])), None, "for another program");
        assert_eq!(centurion(&[0x51]), None);
    }

    #[test]
    fn a_keychron_mouse() {
        let mut r = [0u8; 64];
        (r[0], r[1], r[20]) = (0xB4, 0x06, 0x3D);
        assert_eq!(keychron(&r), Some(Some((61, false))));
        r[20] = 0x80 | 77;
        assert_eq!(keychron(&r), Some(Some((77, true))));
        r[20] = 0x7F;
        assert_eq!(keychron(&r), None);
        assert_eq!(keychron(&[0xB6, 0xE4, 0x02, 0x06, 0]), Some(None));
        assert_eq!(keychron(&[0xB4]), None);
        assert_eq!(keychron_paired(&[0xB5, 3, 0, 0, 0, 0, 0, 0, 0x34, 0x34, 0x48, 0xD0, 1, 0, 0, 0, 0, 0]), Some(0xD048));
        assert_eq!(keychron_paired(&[0xB5, 3, 0]), None);
        assert_eq!(keychron_name(0xD048), "Keychron M5");
        assert!(keychron_talks(0x3434, 0xD028, 0xFFC1, 64, 64));
        assert!(!keychron_talks(0x3434, 0x0433, 0xFFC1, 64, 64), "a keyboard");
    }

    #[test]
    fn two_readings_of_one_device_become_one() {
        let a = Cell { id: "bt:1".into(), name: "Buds".into(), kind: Kind::Headset, percent: 40, charging: false, coarse: false };
        let b = Cell { id: "hid:1".into(), name: "buds".into(), kind: Kind::Headset, percent: 0, charging: false, coarse: true };
        let c = Cell { id: "xbox:0".into(), name: "Pad".into(), kind: Kind::Gamepad, percent: 60, charging: false, coarse: true };
        let d = Cell { id: "ps:1".into(), name: "Pad".into(), kind: Kind::Gamepad, percent: 75, charging: false, coarse: false };
        let got = merge(vec![a, b, c, d]);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].name, "Buds");
        assert_eq!(got[0].percent, 40);
        assert_eq!(got[1].percent, 75);
        assert!(!got[1].coarse);
    }

    #[test]
    fn an_xbox_controller_on_bluetooth_is_listed_once() {
        let pad = |id: &str, name: &str, percent, coarse| Cell { id: id.into(), name: name.into(), kind: Kind::Gamepad, percent, charging: false, coarse };
        let got = merge(vec![pad("bt:x", "Xbox Wireless Controller", 79, false), pad("xbox:0", "Xbox 1", 60, true), pad("xbox:1", "Xbox 2", 20, true)]);
        assert_eq!(got.iter().map(|c| c.percent).collect::<Vec<_>>(), [20, 79]);
    }

    #[test]
    fn names_and_hid_usages_tell_the_kind() {
        assert_eq!(kind_from_hid(0x01, 0x02), Kind::Mouse);
        assert_eq!(kind_from_hid(0x01, 0x06), Kind::Keyboard);
        assert_eq!(kind_of(Kind::Other, "MX Master Mouse"), Kind::Mouse);
        assert_eq!(kind_of(Kind::Headset, "Something"), Kind::Headset);
    }
}
