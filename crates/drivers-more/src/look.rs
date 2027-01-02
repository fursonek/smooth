//! One look at all devices: which of them are ours to ask, and what they say.
use crate::drivers::{self, table, Driver};
use crate::reader::Reader;
use crate::{icons, Hid, LogicalDevice, Reading};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Makers whose devices the other drivers know well, each by its own protocol and not by a list. Two that ask the same one get in each
/// other's way.
const LEFT_OUT: [&str; 7] = ["hidpp", "logitech-f2", "logitech-g435", "playstation", "nintendo", "controllers", "pulse3d"];
/// To list all devices, and to read one. The same as in Battery Hub.
const LIST: Duration = Duration::from_secs(20);
const READ: (Duration, Duration) = (Duration::from_secs(12), Duration::from_secs(20));
/// A level is still shown for so long after a device has fallen asleep.
const KEEP: Duration = Duration::from_secs(30 * 60);
/// One that does not answer is asked less and less often.
const PAUSE: (Duration, Duration) = (Duration::from_secs(30), Duration::from_secs(8 * 60));

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// Who made it, and which of theirs it is.
    pub id: (u16, u16),
    pub name: String,
    /// A word such as "mouse".
    pub kind: &'static str,
    pub percent: u8,
    pub charging: bool,
    pub bluetooth: bool,
}

#[derive(Default)]
struct Known {
    last: Option<(Reading, Instant)>,
    /// How often in a row it has said nothing, and when it is asked again.
    silent: u32,
    next: Option<Instant>,
}
impl Known {
    fn heard(&mut self, r: Option<Reading>, now: Instant) {
        match r {
            Some(r) => *self = Known { last: Some((r, now)), ..Default::default() },
            None => {
                self.next = Some(now + (PAUSE.0 * (1 << self.silent.min(4))).min(PAUSE.1));
                self.silent += 1;
            }
        }
    }
    fn shown(&self, now: Instant) -> Option<Reading> {
        self.last.filter(|(_, at)| now - *at < KEEP).map(|(r, _)| r)
    }
}

/// Who asks them. It may be used from one thread only, and no other program of ours may ask at the same time.
#[derive(Default)]
pub struct More {
    reader: Reader,
    known: HashMap<String, Known>,
}
impl More {
    /// What the devices say that `theirs` does not want for the other drivers.
    pub fn look(&mut self, theirs: impl Fn(u16, u16) -> bool) -> Vec<Device> {
        let Ok(Ok(all)) = self.reader.run("list", LIST, |h: &mut Hid| h.list()) else { return vec![] };
        let ours: Vec<_> = all.into_iter().filter(|d| !theirs(d.vendor_id, d.product_id)).filter_map(|d| driver(&d).map(|x| (d, x))).collect();
        // Whatever is unplugged begins anew.
        self.known.retain(|id, _| ours.iter().any(|(d, _)| d.id == *id));
        let mut out = vec![];
        for (d, x) in ours {
            let k = self.known.entry(d.id.clone()).or_default();
            if k.next.is_none_or(|t| t <= Instant::now()) {
                let one = d.clone();
                let said = self.reader.run(&d.id, if x.slow() { READ.1 } else { READ.0 }, move |h: &mut Hid| x.read_battery(h, &one, None));
                k.heard(said.and_then(|r| r).ok().filter(|r| r.capacity <= 100), Instant::now());
            }
            if let Some(r) = k.shown(Instant::now()) {
                out.push(device(&d, x.id(), &r));
            }
        }
        out
    }
}

/// The one that reads this device, if it is one for us.
fn driver(d: &LogicalDevice) -> Option<&'static dyn Driver> {
    // One that only listens would need a thread of its own all the time.
    drivers::detect(d).filter(|x| !LEFT_OUT.contains(&x.id()) && !x.event_driven())
}
fn device(d: &LogicalDevice, by: &str, r: &Reading) -> Device {
    let entry = table::find(d).filter(|_| by == "tabled");
    let name = match (r.model, entry) {
        (Some(m), _) => m.as_str().to_string(),
        // What a receiver calls itself says little: "2.4G Receiver".
        (_, Some(e)) if !e.name.is_empty() => e.name.clone(),
        _ => d.product.clone(),
    };
    let kind = match (entry.map_or("", |e| e.kind), icons::icon_for(&d.product, by)) {
        ("controller", _) | ("", "controller") => "gamepad",
        ("", k) | (k, _) => k,
    };
    Device { id: (d.vendor_id, d.product_id), name, kind, percent: r.capacity, charging: r.charging == Some(true) && r.capacity < 100, bluetooth: d.is_bluetooth() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::test_device;
    #[test]
    fn what_the_others_know_is_left_to_them() {
        // A mouse of Logitech has a driver in there, but not for us.
        let g = test_device(0x046d, 0xc539, "USB Receiver", &[(0xff00, 1), (0xff00, 2)]);
        assert!(drivers::detect(&g).is_some() && driver(&g).is_none());
    }
    #[test]
    fn one_that_is_silent_is_asked_less_often_and_shown_for_a_while() {
        let (mut k, t) = (Known::default(), Instant::now());
        k.heard(Some(Reading::new(70, false)), t);
        assert!(k.next.is_none() && k.shown(t).is_some());
        let mut before = Duration::ZERO;
        for _ in 0..4 {
            k.heard(None, t);
            let wait = k.next.unwrap() - t;
            assert!(wait > before && wait <= PAUSE.1);
            before = wait;
        }
        k.heard(None, t);
        k.heard(None, t);
        assert_eq!(k.next.unwrap() - t, PAUSE.1);
        assert!(k.shown(t + Duration::from_secs(60)).is_some() && k.shown(t + KEEP).is_none());
    }
    #[test]
    #[ignore = "asks the devices of this computer"]
    fn what_is_here() {
        for d in More::default().look(|_, _| false) {
            println!("{:04x}:{:04x} {} {} {}% charging {} bluetooth {}", d.id.0, d.id.1, d.name, d.kind, d.percent, d.charging, d.bluetooth);
        }
    }
    #[test]
    fn it_has_the_name_from_the_list() {
        let e = table::devices().iter().find(|e| e.product.is_none() && e.channel.is_none() && !e.name.is_empty() && e.kind == "mouse").unwrap();
        let d = test_device(e.vendor_id, e.product_ids[0], "2.4G Receiver", &[(0xff00, 1)]);
        let x = device(&d, "tabled", &Reading::new(100, true));
        assert!(x.kind == "mouse" && x.name != "2.4G Receiver" && !x.charging && !x.bluetooth);
    }
}
