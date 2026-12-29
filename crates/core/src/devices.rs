//! What is left in the batteries of wireless devices: what they answer, what is remembered while they sleep,
//! and when one is worth a word.
//!
//! The two protocols were worked out by others; this follows the drivers of BatteryHub
//! (<https://github.com/krisgfx9/Wireless-Device-Battery-Monitor>, GPL-3.0) and the sources they name.
use crate::bluetooth::{Bluetooth, DeviceKind};
use crate::config::Status;
use std::collections::{BTreeMap, HashMap, HashSet};

/// It has to get above this before it is called low again.
const BACK: u8 = 30;
/// How long the last number of a sleeping device is still worth showing, in seconds.
const KEPT: i64 = 30 * 60;
/// How many have room on the bar.
const ON_BAR: usize = 3;
/// What the ids of Bluetooth devices begin with.
const BLUETOOTH: &str = "bluetooth:";

/// What came of asking a device once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Level {
        percent: u8,
        charging: bool,
    },
    /// Its receiver is there, but the device says nothing.
    Silent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The same for a device on its receiver and on its cable.
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub answer: Answer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    /// `None` if it has not answered for a long time, or not yet: it is off, or in its dock.
    pub percent: Option<u8>,
    pub charging: bool,
    /// It does not answer; the number is the last one known.
    pub asleep: bool,
}
impl Device {
    /// Is it one that Windows lists, and not known by its own receiver?
    pub fn bluetooth(&self) -> bool {
        self.id.starts_with(BLUETOOTH)
    }
    pub fn low(&self) -> bool {
        self.percent.is_some_and(|p| p <= Status::LOW) && !self.charging
    }
}

/// What Windows knows about the batteries of those that are connected over Bluetooth.
pub fn of_bluetooth(devices: &[Bluetooth]) -> impl Iterator<Item = Reading> + '_ {
    devices.iter().filter(|d| d.connected).filter_map(|d| {
        let id = if d.container != 0 { format!("{BLUETOOTH}{:032x}", d.container) } else { format!("{BLUETOOTH}{}", d.name) };
        Some(Reading { id, name: d.name.clone(), kind: d.kind, answer: Answer::Level { percent: d.battery?, charging: false } })
    })
}

/// Devices sleep after seconds, so the last answer is kept for a while.
#[derive(Default)]
pub struct Memory(HashMap<String, (Device, i64)>);

impl Memory {
    /// What to show after a look at `now`, the emptiest first and those without a number last. A device that is not among
    /// the readings is gone.
    pub fn update(&mut self, readings: Vec<Reading>, now: i64) -> Vec<Device> {
        self.0.retain(|id, _| readings.iter().any(|r| r.id == *id));
        for (d, at) in self.0.values_mut() {
            (d.asleep, d.charging) = (true, false);
            d.percent = d.percent.filter(|_| now - *at < KEPT);
        }
        for r in readings {
            let Answer::Level { percent, charging } = r.answer else {
                self.0.entry(r.id.clone()).or_insert((Device { id: r.id, name: r.name, kind: r.kind, percent: None, charging: false, asleep: true }, now));
                continue;
            };
            // On its cable and its receiver at once: the cable knows that it is charging.
            if self.0.get(&r.id).is_some_and(|(d, _)| !d.asleep && d.charging) {
                continue;
            }
            self.0.insert(r.id.clone(), (Device { id: r.id, name: r.name, kind: r.kind, percent: Some(percent), charging, asleep: false }, now));
        }
        let mut all: Vec<_> = self.0.values().map(|(d, _)| d.clone()).collect();
        all.sort_by(|a, b| (a.percent.is_none(), a.percent, &a.name, &a.id).cmp(&(b.percent.is_none(), b.percent, &b.name, &b.id)));
        all
    }
}

/// Those with a ring on the bar, with what is left in them: the emptiest, but by name, so that they do not change places.
/// None without a number, for an empty ring would only take up room.
pub fn rings(devices: &[Device]) -> Vec<(&Device, u8)> {
    let mut all: Vec<_> = devices.iter().filter_map(|d| Some((d, d.percent?))).collect();
    all.sort_by_key(|(_, percent)| *percent);
    all.truncate(ON_BAR);
    all.sort_by(|(a, _), (b, _)| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    all
}

/// Every device there is a switch for, by id with its name: those that were met, even asleep, and those that were switched off.
pub fn known(met: &BTreeMap<String, String>, off: &BTreeMap<String, String>) -> Vec<(String, String)> {
    let mut all: Vec<_> = off.iter().chain(met).collect::<BTreeMap<_, _>>().into_iter().map(|(id, name)| (id.clone(), name.clone())).collect();
    all.sort_by(|a, b| (&a.1, &a.0).cmp(&(&b.1, &b.0)));
    all
}

/// The devices that have just become low, without those that are `off`. `told` remembers which ones were mentioned.
pub fn running_low(told: &mut HashSet<String>, devices: &[Device], off: &BTreeMap<String, String>) -> Vec<Device> {
    let mut news = vec![];
    for d in devices.iter().filter(|d| !d.asleep && !off.contains_key(&d.id)) {
        if d.charging || d.percent.is_some_and(|p| p > BACK) {
            told.remove(&d.id);
        } else if d.low() && told.insert(d.id.clone()) {
            news.push(d.clone());
        }
    }
    news
}

/// Mice on receivers by Compx, such as the VXE Dragonfly R1: 17 bytes, the last one a check sum.
pub mod compx {
    use super::Answer;
    pub const ONLINE: u8 = 3;
    pub const BATTERY: u8 = 4;

    fn sum(b: &[u8]) -> u8 {
        b[..16].iter().fold(0x55, |s: u8, x| s.wrapping_sub(*x))
    }
    pub fn ask(what: u8) -> [u8; 17] {
        let mut b = [0; 17];
        (b[0], b[1]) = (8, what);
        b[16] = sum(&b);
        b
    }
    pub fn answers(what: u8, r: &[u8]) -> bool {
        r.len() >= 17 && r[0] == 8 && r[1] == what && r[16] == sum(r)
    }
    pub fn online(r: &[u8]) -> bool {
        answers(ONLINE, r) && r[6] != 0
    }
    pub fn battery(r: &[u8]) -> Option<Answer> {
        (answers(BATTERY, r) && r[6] <= 100).then(|| Answer::Level { percent: r[6], charging: r[7] != 0 })
    }
}

/// The 8BitDo Ultimate 2, by the channel its own program uses.
pub mod ultimate2 {
    use super::Answer;
    pub const INFO: &[u8] = &[0x81, 4, 0, 1];
    pub const LINK: &[u8] = &[0x81, 4, 0x20, 1];
    pub const BATTERY: &[u8] = &[0x81, 4, 0x21, 1, 0, 0, 6];

    pub fn answers(ask: &[u8], r: &[u8]) -> bool {
        r.len() >= 19 && r[..2] == [2, 4] && r[4..6] == ask[2..4]
    }
    /// Is this the controller itself, on a cable, and not its receiver?
    pub fn wired(r: &[u8]) -> bool {
        answers(INFO, r) && r.len() >= 24 && !matches!(u16::from_le_bytes([r[22], r[23]]), 0x6013 | 0x3109)
    }
    pub fn linked(r: &[u8]) -> bool {
        answers(LINK, r) && r[18] != 0
    }
    pub fn battery(r: &[u8], wired: bool) -> Option<Answer> {
        // 0 is what it says while it does not know.
        let percent = if answers(BATTERY, r) { r[18] & 0x7f } else { 0 };
        (1..=100).contains(&percent).then(|| Answer::Level { percent, charging: wired || r[18] & 0x80 != 0 && percent < 100 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(id: &str, answer: Answer) -> Reading {
        Reading { id: id.into(), name: id.into(), kind: DeviceKind::Mouse, answer }
    }
    fn level(percent: u8, charging: bool) -> Answer {
        Answer::Level { percent, charging }
    }

    #[test]
    fn a_sleeping_device_keeps_its_number_for_a_while() {
        let mut m = Memory::default();
        let now = m.update(vec![reading("a", Answer::Silent)], 0);
        assert_eq!((now.len(), now[0].percent, now[0].asleep), (1, None, true), "it is here, though nothing is known yet");
        assert!(!m.update(vec![reading("a", level(60, true))], 60)[0].asleep);
        let now = m.update(vec![reading("a", Answer::Silent)], 120);
        assert_eq!((now[0].percent, now[0].asleep, now[0].charging), (Some(60), true, false));
        let now = m.update(vec![reading("a", Answer::Silent)], 60 + KEPT);
        assert_eq!((now.len(), now[0].percent, now[0].asleep), (1, None, true));
        // Unplugged is gone at once.
        m.update(vec![reading("a", level(60, false))], 5000);
        assert!(m.update(vec![], 5001).is_empty());
    }
    #[test]
    fn cable_and_receiver_are_one_device() {
        for silent_first in [true, false] {
            let mut two = vec![reading("a", Answer::Silent), reading("a", level(40, true))];
            if !silent_first {
                two.reverse();
            }
            let now = Memory::default().update(two, 0);
            assert_eq!((now.len(), now[0].percent, now[0].charging, now[0].asleep), (1, Some(40), true, false));
        }
        let now = Memory::default().update(vec![reading("a", level(40, true)), reading("a", level(39, false))], 0);
        assert!(now[0].charging);
        // Taken off the cable, it no longer charges.
        let mut m = Memory::default();
        m.update(vec![reading("a", level(40, true))], 0);
        assert!(!m.update(vec![reading("a", level(41, false))], 60)[0].charging);
    }
    #[test]
    fn the_emptiest_are_on_the_bar() {
        let all = [("a", 90), ("b", 15), ("c", 50), ("d", 40)].map(|(id, percent)| reading(id, level(percent, false)));
        let now = Memory::default().update([all.to_vec(), vec![reading("e", Answer::Silent)]].concat(), 0);
        assert_eq!((now.len(), now[0].id.as_str(), now[4].id.as_str()), (5, "b", "e"));
        // Those that need it, and always in the same order.
        assert_eq!(rings(&now).iter().map(|(d, percent)| (d.id.as_str(), *percent)).collect::<Vec<_>>(), [("b", 15), ("c", 50), ("d", 40)]);
        assert!(rings(&now[4..]).is_empty() && rings(&[]).is_empty());
    }
    #[test]
    fn bluetooth_devices_that_are_here_count_too() {
        let bt = |container, connected, battery| Bluetooth { name: "Buds".into(), container, connected, battery, ..Default::default() };
        let got: Vec<_> = of_bluetooth(&[bt(7, true, Some(30)), bt(8, true, Some(40)), bt(9, true, None), bt(10, false, Some(5))]).collect();
        // Two of a model are two devices.
        assert_eq!(got.iter().map(|r| r.answer).collect::<Vec<_>>(), [level(30, false), level(40, false)]);
        assert_ne!(got[0].id, got[1].id);
        let now = Memory::default().update([got, vec![reading("pad", level(50, false))]].concat(), 0);
        assert_eq!(now.iter().map(|d| d.bluetooth()).collect::<Vec<_>>(), [true, true, false]);
    }
    #[test]
    fn low_is_said_once() {
        let mut told = HashSet::new();
        let mut look = |percent, charging, asleep| {
            let d = Device { id: "a".into(), name: "a".into(), kind: DeviceKind::Mouse, percent: Some(percent), charging, asleep };
            running_low(&mut told, &[d], &Default::default()).len()
        };
        assert_eq!(look(21, false, false), 0);
        assert_eq!(look(20, false, true), 0, "an old number is no news");
        assert_eq!(look(20, false, false), 1);
        assert_eq!(look(19, false, false), 0);
        // A reading that wavers is not said again, a charge in between is.
        assert_eq!(look(25, false, false), 0);
        assert_eq!(look(20, false, false), 0);
        assert_eq!(look(20, true, false), 0);
        assert_eq!(look(20, false, false), 1);
    }
    #[test]
    fn each_device_can_be_kept_quiet() {
        let map = |all: &[(&str, &str)]| all.iter().map(|x| (x.0.to_string(), x.1.to_string())).collect::<BTreeMap<_, _>>();
        let now = Memory::default().update(vec![reading("a", level(9, false)), reading("b", level(8, false))], 0);
        let mut told = HashSet::new();
        assert_eq!(running_low(&mut told, &now, &map(&[("a", "A")])).iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["b"]);
        // Switched on again, it is said after all.
        assert_eq!(running_low(&mut told, &now, &map(&[])).iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["a"]);
        // One that is away keeps its switch, and one that is here has it once, under the name it has now.
        assert_eq!(known(&map(&[("1", "Mouse"), ("2", "Buds")]), &map(&[("1", "Old"), ("3", "Pad")])), [("2", "Buds"), ("1", "Mouse"), ("3", "Pad")].map(|x| (x.0.to_string(), x.1.to_string())));
    }
    #[test]
    fn compx_frames() {
        assert_eq!(compx::ask(compx::BATTERY), [8, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x49]);
        let mut r = compx::ask(compx::BATTERY);
        (r[6], r[7]) = (84, 1);
        assert_eq!(compx::battery(&r), None, "the sum is wrong");
        r[16] = r[16].wrapping_sub(85);
        assert_eq!(compx::battery(&r), Some(level(84, true)));
        assert!(!compx::online(&r));
        assert_eq!(compx::battery(&r[..9]), None);
    }
    #[test]
    fn ultimate2_frames() {
        let mut r = [0u8; 64];
        (r[0], r[1], r[4], r[5], r[18]) = (2, 4, 0x21, 1, 0x80 | 32);
        assert_eq!(ultimate2::battery(&r, false), Some(level(32, true)));
        r[18] = 32;
        assert_eq!(ultimate2::battery(&r, false), Some(level(32, false)));
        assert_eq!(ultimate2::battery(&r, true), Some(level(32, true)));
        r[18] = 0;
        assert_eq!(ultimate2::battery(&r, true), None);
        assert!(!ultimate2::linked(&r) && !ultimate2::wired(&r));
        (r[4], r[22], r[23]) = (0, 0x13, 0x60);
        assert!(!ultimate2::wired(&r));
        r[22] = 0x12;
        assert!(ultimate2::wired(&r) && !ultimate2::wired(&r[..20]));
    }
}
