//! Bluetooth battery selection for the bar indicator.

#[derive(Clone, Copy, Debug)]
pub struct BtDevice<'a> {
    pub name: &'a str,
    pub connected: bool,
    pub battery: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtIndicator {
    pub name: String,
    pub battery: u8,
    /// Hover tooltip listing the primary device (and any other connected devices with battery).
    pub tip: String,
    pub count: usize,
}

/// Heuristic: does this Bluetooth device name look like earbuds / headphones / headset?
pub fn is_audio_device(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    const KEYWORDS: [&str; 22] = [
        "airpods",
        "buds",
        "ear",
        "headphone",
        "headset",
        "pods",
        "wh-",
        "wf-",
        "jabra",
        "bose",
        "beats",
        "soundcore",
        "qcy",
        "haylou",
        "freebuds",
        "sony",
        "jbl",
        "anker",
        "sennheiser",
        "marshall",
        "audio",
        "hands-free",
    ];
    KEYWORDS.iter().any(|k| lower.contains(k))
}

/// Choose the primary connected Bluetooth device that reports a battery level.
///
/// Priority when multiple devices are connected:
/// 1. Matches the active headphone audio output name (if known).
/// 2. Looks like an audio/earbuds device.
/// 3. Any other connected Bluetooth device reporting battery.
///
/// Within the same priority tier, picks the lowest battery level so low charge is noticed first.
pub fn pick_battery(devices: &[BtDevice<'_>], active_headphone: Option<&str>) -> Option<BtIndicator> {
    let active = active_headphone.map(|s| s.to_ascii_lowercase()).filter(|s| !s.is_empty());
    let mut candidates: Vec<(u8, u8, &str)> = devices
        .iter()
        .filter(|d| d.connected)
        .filter_map(|d| {
            let pct = d.battery?.min(100);
            let lower = d.name.to_ascii_lowercase();
            let tier = if active.as_ref().is_some_and(|a| a.contains(&lower) || lower.contains(a.as_str())) {
                0
            } else if is_audio_device(d.name) {
                1
            } else {
                2
            };
            Some((tier, pct, d.name))
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(b.2)));
    let (_, battery, name) = candidates[0];
    let tip = if candidates.len() == 1 { format!("{name} · {battery}%") } else { candidates.iter().map(|(_, p, n)| format!("{n} {p}%")).collect::<Vec<_>>().join(" · ") };
    Some(BtIndicator { name: name.to_string(), battery, tip, count: candidates.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_when_nothing_connected_or_no_battery() {
        let devs = [BtDevice { name: "AirPods Pro", connected: false, battery: Some(80) }, BtDevice { name: "Galaxy Buds", connected: true, battery: None }];
        assert_eq!(pick_battery(&devs, None), None);
    }

    #[test]
    fn prefers_audio_over_other_devices_and_lists_all_in_tip() {
        let devs = [BtDevice { name: "MX Master 3S", connected: true, battery: Some(20) }, BtDevice { name: "AirPods Pro", connected: true, battery: Some(85) }];
        let ind = pick_battery(&devs, None).unwrap();
        assert_eq!(ind.name, "AirPods Pro");
        assert_eq!(ind.battery, 85);
        assert_eq!(ind.count, 2);
        assert_eq!(ind.tip, "AirPods Pro 85% · MX Master 3S 20%");
    }

    #[test]
    fn prefers_active_headphone_and_lowest_battery_within_tier() {
        let devs = [BtDevice { name: "Galaxy Buds2", connected: true, battery: Some(75) }, BtDevice { name: "WH-1000XM5", connected: true, battery: Some(25) }];
        let low = pick_battery(&devs, None).unwrap();
        assert_eq!((low.name.as_str(), low.battery), ("WH-1000XM5", 25));

        let active = pick_battery(&devs, Some("Headphones (Galaxy Buds2 Stereo)")).unwrap();
        assert_eq!((active.name.as_str(), active.battery), ("Galaxy Buds2", 75));
    }

    #[test]
    fn falls_back_to_non_audio_device_if_only_one_reports_battery() {
        let devs = [BtDevice { name: "Keyboard", connected: true, battery: Some(42) }];
        let ind = pick_battery(&devs, None).unwrap();
        assert_eq!((ind.name.as_str(), ind.battery, ind.tip.as_str()), ("Keyboard", 42, "Keyboard · 42%"));
    }
}
