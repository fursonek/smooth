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
    fn names_and_hid_usages_tell_the_kind() {
        assert_eq!(kind_from_hid(0x01, 0x02), Kind::Mouse);
        assert_eq!(kind_from_hid(0x01, 0x06), Kind::Keyboard);
        assert_eq!(kind_of(Kind::Other, "MX Master Mouse"), Kind::Mouse);
        assert_eq!(kind_of(Kind::Headset, "Something"), Kind::Headset);
    }
}
