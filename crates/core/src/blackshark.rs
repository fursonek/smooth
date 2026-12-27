//! Razer BlackShark V2 Pro (2020) battery replies. Other generations use different reports.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Battery {
    Level(u8),
    Charging,
    Unavailable,
}

pub fn decode(report: &[u8; 64]) -> Battery {
    // FF 01 is an old receiver reply. A disconnected headset reports zero voltage.
    const REPLY: [u8; 9] = [0xff, 15, 5, 0xfe, 18, 4, 31, 8, 5];
    if report[..9] != REPLY || report[12..14] == [0, 0] {
        return Battery::Unavailable;
    }
    let percent = report[14];
    match report[11] {
        9 => Battery::Charging, // The percentage can stick at 80 while plugged in.
        1 | 2 | 3 | 6 if percent <= 100 => Battery::Level(percent),
        _ => Battery::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> [u8; 64] {
        let mut data = [0u8; 64];
        data[..15].copy_from_slice(&[255, 15, 5, 254, 18, 4, 31, 8, 5, 3, 5, 1, 14, 192, 80]);
        data
    }

    #[test]
    fn charging_hides_an_unreliable_percentage() {
        let mut data = sample();
        assert_eq!(decode(&data), Battery::Level(80));
        data[11] = 9;
        assert_eq!(decode(&data), Battery::Charging);
    }

    #[test]
    fn stale_disconnected_and_invalid_reports_never_show_a_level() {
        for (offset, value) in [(1, 1), (7, 0), (11, 255), (14, 101)] {
            let mut data = sample();
            data[offset] = value;
            assert_eq!(decode(&data), Battery::Unavailable);
        }
        let mut data = sample();
        data[12..14].fill(0);
        assert_eq!(decode(&data), Battery::Unavailable);
    }
}
