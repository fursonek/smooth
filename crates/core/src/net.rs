//! Facts about Wi-Fi that need no Windows.

/// How a network keeps others out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Security {
    #[default]
    Open,
    Wep,
    Wpa,
    Wpa2,
    Wpa3,
    /// Opportunistic Wireless Encryption; no password, but not plain text.
    Owe,
    /// WPA/WPA2/WPA3-Enterprise: needs an account, not only a password.
    Enterprise,
}

impl Security {
    /// Whether a password or an account stands in the way.
    pub fn secure(self) -> bool {
        !matches!(self, Security::Open | Security::Owe)
    }
    /// From the numbers Windows uses for authentication and cipher (wlantypes.h).
    pub fn from_windows(auth: u32, cipher: u32) -> Security {
        match auth {
            // Open or shared key, with WEP as the cipher.
            1 | 2 if matches!(cipher, 1 | 5 | 0x101) => Security::Wep,
            1 | 2 => Security::Open,
            3 | 6 => Security::Enterprise,
            4 => Security::Wpa,
            7 => Security::Wpa2,
            // 8 and 11 are WPA3-Enterprise, 9 is WPA3-SAE.
            8 | 11 => Security::Enterprise,
            9 => Security::Wpa3,
            10 => Security::Owe,
            _ => Security::Enterprise,
        }
    }
}

/// Signal bars 0–4 for a quality of 0–100.
pub fn bars(quality: u32) -> u8 {
    match quality {
        0 => 0,
        1..=24 => 1,
        25..=49 => 2,
        50..=74 => 3,
        _ => 4,
    }
}

/// The band and the channel of a centre frequency in kHz.
pub fn band(freq_khz: u32) -> Option<(&'static str, u32)> {
    match freq_khz {
        2_412_000..=2_484_000 => Some(("2.4 GHz", if freq_khz == 2_484_000 { 14 } else { (freq_khz - 2_407_000) / 5_000 })),
        5_000_000..=5_925_000 => Some(("5 GHz", (freq_khz - 5_000_000) / 5_000)),
        5_955_000..=7_125_000 => Some(("6 GHz", (freq_khz - 5_950_000) / 5_000)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_follow_the_quality() {
        assert_eq!([0, 10, 25, 50, 74, 75, 100].map(bars), [0, 1, 2, 3, 3, 4, 4]);
    }

    #[test]
    fn bands_and_channels() {
        assert_eq!(band(2_412_000), Some(("2.4 GHz", 1)));
        assert_eq!(band(2_437_000), Some(("2.4 GHz", 6)));
        assert_eq!(band(2_484_000), Some(("2.4 GHz", 14)));
        assert_eq!(band(5_180_000), Some(("5 GHz", 36)));
        assert_eq!(band(5_745_000), Some(("5 GHz", 149)));
        assert_eq!(band(5_955_000), Some(("6 GHz", 1)));
        assert_eq!(band(123_000), None);
    }

    #[test]
    fn security_names() {
        assert_eq!(Security::from_windows(1, 0), Security::Open);
        assert_eq!(Security::from_windows(1, 1), Security::Wep);
        assert_eq!(Security::from_windows(4, 2), Security::Wpa);
        assert_eq!(Security::from_windows(7, 4), Security::Wpa2);
        assert_eq!(Security::from_windows(9, 4), Security::Wpa3);
        assert_eq!(Security::from_windows(10, 4), Security::Owe);
        assert_eq!(Security::from_windows(6, 4), Security::Enterprise);
        assert!(Security::Wpa3.secure() && !Security::Open.secure() && !Security::Owe.secure());
    }
}
