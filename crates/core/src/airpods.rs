//! Public battery fields in AirPods Pro 3 proximity advertisements.
//! Packet layout: https://github.com/t4t5/podpower#readme (model bytes 27 20).
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Charge {
    pub percent: u8,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub left: Option<Charge>,
    pub right: Option<Charge>,
    pub case: Option<Charge>,
}

/// Apple manufacturer data, excluding the company ID. A level is in tenths;
/// 0xf means missing. Reserved values must not turn into a full battery.
pub fn parse(data: &[u8]) -> Option<Battery> {
    let [0x07, 0x19, _, 0x27, 0x20, flags, buds, case, ..] = *data else { return None };
    if data.len() != 27 {
        return None;
    }
    let level = |n: u8, mask| (n <= 10).then_some(Charge { percent: n * 10, charging: case & mask != 0 });
    // The broadcasting bud occupies the low nibble, whichever side it is.
    let first = level(buds & 15, 0x10);
    let second = level(buds >> 4, 0x20);
    let (left, right) = if flags & 0x20 != 0 { (first, second) } else { (second, first) };
    Some(Battery { left, right, case: level(case & 15, 0x40) })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Searching,
    Missing,
    Unavailable,
    Multiple,
    Nearby(Battery),
}

/// Only the latest sender and the expiry of the most recent other sender
/// matter. Addresses may rotate, so they never identify a paired device.
pub struct Scan {
    started: Instant,
    last: Option<(u64, Battery, Instant)>,
    other_until: Option<Instant>,
}

impl Scan {
    pub fn new(started: Instant) -> Self {
        Self { started, last: None, other_until: None }
    }

    pub fn receive(&mut self, address: u64, battery: Battery, now: Instant) {
        if let Some((previous, _, until)) = self.last {
            if previous != address {
                self.other_until = Some(until);
            }
        }
        self.last = Some((address, battery, now + Duration::from_secs(12)));
    }

    /// The next deadline lets the worker sleep until a packet or a change in status.
    pub fn status(&self, now: Instant) -> (Status, Option<Instant>) {
        let wait = self.started + Duration::from_secs(if self.last.is_none() { 5 } else { 1 });
        if now < wait {
            return (Status::Searching, Some(wait));
        }
        if let Some(until) = self.other_until.filter(|t| *t > now) {
            return (Status::Multiple, Some(until));
        }
        match self.last {
            Some((_, battery, until)) if until > now => (Status::Nearby(battery), Some(until)),
            _ => (Status::Missing, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(flags: u8, buds: u8, case: u8) -> [u8; 27] {
        let mut data = [0; 27];
        data[..8].copy_from_slice(&[7, 25, 1, 0x27, 0x20, flags, buds, case]);
        data
    }

    #[test]
    fn charge_flags_follow_the_broadcasting_side() {
        let expected = Battery { left: Some(Charge { percent: 80, charging: true }), right: Some(Charge { percent: 30, charging: false }), case: Some(Charge { percent: 100, charging: true }) };
        assert_eq!(parse(&packet(0x20, 0x38, 0x5a)), Some(expected));
        assert_eq!(parse(&packet(0, 0x83, 0x6a)), Some(expected));
    }

    #[test]
    fn unknown_is_neither_empty_nor_full() {
        let b = parse(&packet(0x20, 0xf0, 0x4f)).unwrap();
        assert_eq!(b.left, Some(Charge { percent: 0, charging: false }));
        assert_eq!((b.right, b.case), (None, None));
        assert_eq!(parse(&packet(0, 0xbe, 0xfd)), Some(Battery { left: None, right: None, case: None }));
    }

    #[test]
    fn reject_other_models_and_incomplete_packets() {
        let mut p = packet(0, 0x99, 0x09);
        for n in 0..p.len() {
            assert_eq!(parse(&p[..n]), None);
        }
        for i in [0, 1, 3, 4] {
            p[i] ^= 1;
            assert_eq!(parse(&p), None);
            p[i] ^= 1;
        }
    }

    #[test]
    fn a_quiet_scan_sleeps_and_can_resume() {
        let start = Instant::now();
        let mut scan = Scan::new(start);
        let later = start + Duration::from_secs(5);
        assert_eq!(scan.status(start), (Status::Searching, Some(later)));
        assert_eq!(scan.status(later), (Status::Missing, None));
        let b = parse(&packet(0, 0x99, 0x09)).unwrap();
        scan.receive(1, b, later);
        let (status, next) = scan.status(later);
        assert_eq!(status, Status::Nearby(b));
        assert_eq!(scan.status(next.unwrap()), (Status::Missing, None));
    }

    #[test]
    fn new_reports_replace_missing_parts_and_extend_the_deadline() {
        let start = Instant::now();
        let mut scan = Scan::new(start);
        let full = parse(&packet(0, 0xaa, 0x0a)).unwrap();
        let no_case = parse(&packet(0, 0x99, 0x0f)).unwrap();
        scan.receive(1, full, start);
        let (_, expiry) = scan.status(start + Duration::from_secs(2));
        scan.receive(1, no_case, start + Duration::from_secs(4));
        assert_eq!(scan.status(expiry.unwrap()).0, Status::Nearby(no_case));
    }

    #[test]
    fn wait_for_other_senders_and_never_combine_their_readings() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut scan = Scan::new(start);
        let a = parse(&packet(0, 0x99, 0x09)).unwrap();
        let b = parse(&packet(0, 0x45, 0xff)).unwrap();
        scan.receive(1, a, start);
        assert_eq!(scan.status(start).0, Status::Searching);
        scan.receive(2, b, at(1));
        scan.receive(2, b, at(4));
        assert_eq!(scan.status(at(4)), (Status::Multiple, Some(at(12))));
        assert_eq!(scan.status(at(12)), (Status::Nearby(b), Some(at(16))));
    }
}
