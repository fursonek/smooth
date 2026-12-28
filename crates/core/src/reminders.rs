//! Reminders that come again and again, each with a length of its own.
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Water,
    Exercise,
    Mail,
    Eyes,
    Rest,
    Medicine,
}
impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Water, Kind::Exercise, Kind::Mail, Kind::Eyes, Kind::Rest, Kind::Medicine];
}

/// The lengths on offer, in minutes. By hand it can be any other.
pub const LENGTHS: [u32; 5] = [5, 10, 15, 30, 60];
/// How long one that was put off stays away.
pub const LATER: u32 = 5;

/// Minutes from one time to the next; 0 is off.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reminders {
    pub water: u32,
    pub exercise: u32,
    pub mail: u32,
    pub eyes: u32,
    pub rest: u32,
    pub medicine: u32,
}
impl Reminders {
    pub fn of(&self, k: Kind) -> u32 {
        match k {
            Kind::Water => self.water,
            Kind::Exercise => self.exercise,
            Kind::Mail => self.mail,
            Kind::Eyes => self.eyes,
            Kind::Rest => self.rest,
            Kind::Medicine => self.medicine,
        }
    }
    pub fn set(&mut self, k: Kind, minutes: u32) {
        *match k {
            Kind::Water => &mut self.water,
            Kind::Exercise => &mut self.exercise,
            Kind::Mail => &mut self.mail,
            Kind::Eyes => &mut self.eyes,
            Kind::Rest => &mut self.rest,
            Kind::Medicine => &mut self.medicine,
        } = minutes;
    }
    pub fn repair(&mut self) {
        for k in Kind::ALL {
            self.set(k, self.of(k).min(24 * 60));
        }
    }
}

fn minutes(n: u32) -> Duration {
    Duration::from_secs(n as u64 * 60)
}

/// When each of them comes next.
#[derive(Clone, Debug, Default)]
pub struct Schedule(Vec<(Kind, u32, Instant)>);
impl Schedule {
    /// Do what the settings say. Those that have not changed keep their time.
    pub fn follow(&mut self, r: &Reminders, now: Instant) {
        self.0.retain(|d| r.of(d.0) == d.1);
        for k in Kind::ALL {
            let n = r.of(k);
            if n > 0 && self.at(k).is_none() {
                self.0.push((k, n, now + minutes(n)));
            }
        }
    }
    pub fn at(&self, k: Kind) -> Option<Instant> {
        self.0.iter().find(|d| d.0 == k).map(|d| d.2)
    }
    pub fn next(&self) -> Option<Instant> {
        self.0.iter().map(|d| d.2).min()
    }
    /// The one that has waited longest, if it is time. However late it is, it comes once, and then after its full length.
    pub fn take(&mut self, now: Instant) -> Option<Kind> {
        let d = self.0.iter_mut().filter(|d| d.2 <= now).min_by_key(|d| d.2)?;
        d.2 = now + minutes(d.1);
        Some(d.0)
    }
    pub fn put_off(&mut self, k: Kind, now: Instant) {
        if let Some(d) = self.0.iter_mut().find(|d| d.0 == k) {
            d.2 = now + minutes(LATER);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_come_again_and_again() {
        let t = Instant::now();
        let mut s = Schedule::default();
        s.follow(&Reminders { water: 30, mail: 10, ..Default::default() }, t);
        assert_eq!(s.next(), Some(t + minutes(10)));
        assert_eq!(s.take(t + minutes(9)), None);
        assert_eq!(s.take(t + minutes(10)), Some(Kind::Mail));
        assert_eq!(s.at(Kind::Mail), Some(t + minutes(20)));
        assert_eq!(s.at(Kind::Eyes), None);
    }
    #[test]
    fn after_a_quiet_hour_each_comes_once() {
        let t = Instant::now();
        let mut s = Schedule::default();
        s.follow(&Reminders { water: 30, mail: 10, ..Default::default() }, t);
        let late = t + minutes(65);
        assert_eq!([s.take(late), s.take(late), s.take(late)], [Some(Kind::Mail), Some(Kind::Water), None]);
        assert_eq!(s.next(), Some(late + minutes(10)));
    }
    #[test]
    fn a_change_moves_only_what_has_changed() {
        let t = Instant::now();
        let mut s = Schedule::default();
        let mut r = Reminders { water: 30, mail: 10, ..Default::default() };
        s.follow(&r, t);
        r.set(Kind::Mail, 15);
        s.follow(&r, t + minutes(5));
        assert_eq!((s.at(Kind::Water), s.at(Kind::Mail)), (Some(t + minutes(30)), Some(t + minutes(20))));
        r.set(Kind::Water, 0);
        s.follow(&r, t + minutes(6));
        assert_eq!(s.at(Kind::Water), None);
    }
    #[test]
    fn put_off_for_a_while() {
        let t = Instant::now();
        let mut s = Schedule::default();
        s.follow(&Reminders { eyes: 60, ..Default::default() }, t);
        let due = t + minutes(60);
        assert_eq!(s.take(due), Some(Kind::Eyes));
        s.put_off(Kind::Eyes, due);
        assert_eq!(s.next(), Some(due + minutes(LATER)));
        s.put_off(Kind::Water, due);
        assert_eq!(s.at(Kind::Water), None);
    }
    #[test]
    fn every_kind_has_a_place_of_its_own() {
        let mut r = Reminders::default();
        for (i, k) in Kind::ALL.into_iter().enumerate() {
            r.set(k, i as u32 + 1);
        }
        assert_eq!(Kind::ALL.map(|k| r.of(k)), [1, 2, 3, 4, 5, 6]);
        r.set(Kind::Rest, u32::MAX);
        r.repair();
        assert_eq!(r.of(Kind::Rest), 1440);
    }
}
