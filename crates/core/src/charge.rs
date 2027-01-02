//! what batteries and the chargers at USB-C ports say about themselves
use crate::date::Date;
use std::time::{Duration, Instant};

/// a battery as its driver describes it (None: it does not say)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub maker: String,
    pub model: String,
    /// `Li-ion`, `NiMH` (empty: unknown)
    pub kind: String,
    /// what it could hold when it was new, holds now when full, and has left, in mWh
    pub designed: Option<u32>,
    pub full: Option<u32>,
    pub left: Option<u32>,
    /// these three only say something compared with each other
    pub relative: bool,
    pub cycles: Option<u32>,
    pub millivolts: Option<u32>,
    /// mW that go into it, or out of it when negative
    pub flow: Option<i32>,
    /// °C
    pub temperature: Option<f32>,
    pub made: Option<Date>,
}
impl Cell {
    /// how much of what it could hold when new is left, in percent
    pub fn health(&self) -> Option<u8> {
        let (full, new) = (self.full?, self.designed.filter(|n| *n > 0)?);
        Some((full as f32 * 100.0 / new as f32).round().min(100.0) as u8)
    }
    /// minutes until it is full, if it goes on like this
    fn wait(&self) -> Option<u32> {
        let (flow, missing) = (self.flow.filter(|f| *f > 0)? as u64, self.full?.checked_sub(self.left?)? as u64);
        (!self.relative && missing > 0).then(|| (missing * 60).div_ceil(flow) as u32)
    }
}

/// name of the chemistry, from the letters in its description
pub fn kind(chemistry: &str) -> String {
    match chemistry.to_uppercase().as_str() {
        "LION" | "LI-I" => "Li-ion",
        "LIP" | "LIPO" => "Li-Po",
        "LIFE" => "LiFePO₄",
        "PBAC" => "Pb",
        _ => chemistry,
    }
    .to_string()
}

/// what a source of USB Power Delivery promises about a voltage
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Supply {
    Fixed,
    /// anywhere in a range, as it comes
    Variable,
    /// the same, from a battery
    Battery,
    /// wherever in the range the computer wants it (PPS)
    Programmable,
    /// the same in larger steps, for more power (AVS)
    Adjustable,
    /// newer than this program
    Unknown,
}
/// one entry of what a source of USB Power Delivery offers
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub supply: Supply,
    /// lowest and highest voltage in mV
    pub mv: (u32, u32),
    /// mA
    pub ma: u32,
    /// mW
    pub mw: u32,
}
/// some bits of a number
fn bits(v: u32, from: u32, count: u32) -> u32 {
    v >> from & ((1 << count) - 1)
}
impl Offer {
    /// from the "power data object" of the standard
    pub fn read(v: u32) -> Offer {
        let power = |mv: (u32, u32), ma: u32| Offer { supply: Supply::Fixed, mv, ma, mw: (mv.1 as u64 * ma as u64 / 1000) as u32 };
        let current = |mv: (u32, u32), mw: u32| Offer { supply: Supply::Battery, mv, ma: (mw as u64 * 1000 / mv.1.max(1) as u64) as u32, mw };
        let range = (bits(v, 10, 10) * 50, bits(v, 20, 10) * 50);
        match (bits(v, 30, 2), bits(v, 28, 2)) {
            (0, _) => power((range.0, range.0), bits(v, 0, 10) * 10),
            (1, _) => current(range, bits(v, 0, 10) * 250),
            (2, _) => Offer { supply: Supply::Variable, ..power(range, bits(v, 0, 10) * 10) },
            (_, 0) => Offer { supply: Supply::Programmable, ..power((bits(v, 8, 8) * 100, bits(v, 17, 8) * 100), bits(v, 0, 7) * 50) },
            (_, 1) => Offer { supply: Supply::Adjustable, ..current((bits(v, 8, 8) * 100, bits(v, 17, 9) * 100), bits(v, 0, 8) * 1000) },
            // Up to 15 V with one current, up to 20 V with another
            (_, 2) => match (bits(v, 0, 10) * 10, bits(v, 10, 10) * 10) {
                (0, ma) => Offer { supply: Supply::Adjustable, ..power((9000, 15000), ma) },
                (ma, _) => Offer { supply: Supply::Adjustable, ..power((9000, 20000), ma) },
            },
            _ => Offer { supply: Supply::Unknown, mv: (0, 0), ma: 0, mw: 0 },
        }
    }
}

/// what both sides have agreed on
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contract {
    /// which of the offers
    pub at: usize,
    pub mv: u32,
    pub ma: u32,
}
impl Contract {
    /// from the "request data object" of the standard, which counts the offers from 1
    pub fn read(v: u32, offers: &[Offer]) -> Option<Contract> {
        let at = bits(v, 28, 4).checked_sub(1)? as usize;
        let o = offers.get(at)?;
        let (mv, ma) = match o.supply {
            Supply::Fixed | Supply::Variable => (o.mv.1, bits(v, 10, 10) * 10),
            Supply::Battery => (o.mv.1, bits(v, 10, 10) * 250_000 / o.mv.1.max(1)),
            Supply::Programmable => (bits(v, 9, 12) * 20, bits(v, 0, 7) * 50),
            Supply::Adjustable => (bits(v, 9, 12) * 25, bits(v, 0, 7) * 50),
            Supply::Unknown => return None,
        };
        Some(Contract { at, mv, ma })
    }
    pub fn mw(&self) -> u32 {
        (self.mv as u64 * self.ma as u64 / 1000) as u32
    }
}

/// what is at the other end of a USB-C port
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Partner {
    #[default]
    Nothing,
    Device,
    /// a charger, or another computer
    Host,
    /// only the cable
    Cable,
    Headphones,
    /// what engineers use to look inside
    Debug,
}
/// how fast a charger is for this computer
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Normal,
    Slow,
    Trickle,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Port {
    pub partner: Partner,
    /// this computer is fed through it
    pub takes: bool,
    /// and is the one that others are connected to
    pub host: Option<bool>,
    /// mA at 5 V that the plug alone allows (0: unknown)
    pub plain: u32,
    /// of the side that gives the power
    pub offers: Vec<Offer>,
    pub contract: Option<Contract>,
    pub pace: Option<Pace>,
}
impl Port {
    /// the most that can come through it, in mW
    pub fn most(&self) -> Option<u32> {
        self.offers.iter().map(|o| o.mw).max().or(Some(self.plain * 5)).filter(|mw| *mw > 0)
    }
}

/// everything about how the computer gets its power
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Charge {
    pub cells: Vec<Cell>,
    pub ports: Vec<Port>,
}
impl Charge {
    /// the port that feeds the computer
    pub fn charger(&self) -> Option<usize> {
        self.ports.iter().position(|p| p.takes && p.partner != Partner::Nothing)
    }
    /// minutes until the last battery is full, in steps of five: it never goes on exactly like this
    pub fn wait(&self) -> Option<u32> {
        self.cells.iter().filter_map(|c| c.wait()).max().map(|m| m.next_multiple_of(5)).filter(|m| *m < 24 * 60)
    }
    /// mW that go into all batteries together, or out of them when negative
    pub fn flow(&self) -> Option<i32> {
        self.cells.iter().filter_map(|c| c.flow).reduce(i32::saturating_add)
    }
}

/// a charger that brings less than this is slow, in mW, and one that brings the other is not any more
const SLOW: (i32, i32) = (3000, 4000);
/// how long that has to last, and how old the last look may be to count
const LASTS: Duration = Duration::from_secs(115);
const GAP: Duration = Duration::from_secs(200);
/// from here on a battery takes less and less by itself
const NEARLY_FULL: u8 = 95;

/// whether hardly anything reaches the battery, and has not for a while
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drip {
    /// first and last look at which it was like that
    seen: Option<(Instant, Instant)>,
    pub slow: bool,
    /// it has been told about this charger
    told: bool,
}
impl Drip {
    /// whether it is worth a look
    pub fn matters(plugged: bool, percent: u8) -> bool {
        plugged && percent < NEARLY_FULL
    }
    /// one more look (`flow`: see `Charge::flow`); returns whether there is something to tell
    pub fn look(&mut self, plugged: bool, charging: bool, percent: u8, flow: Option<i32>, now: Instant) -> bool {
        if !plugged {
            *self = Drip::default();
            return false;
        }
        // A battery that is not to be charged any further gets nothing, and loses nothing either
        let short = flow.filter(|f| Drip::matters(plugged, percent) && (charging || *f < 0)).is_some_and(|f| f < if self.slow { SLOW.1 } else { SLOW.0 });
        if !short {
            (self.seen, self.slow) = (None, false);
            return false;
        }
        let since = self.seen.filter(|s| now.duration_since(s.1) < GAP).map_or(now, |s| s.0);
        self.seen = Some((since, now));
        self.slow |= now.duration_since(since) >= LASTS;
        self.slow && !std::mem::replace(&mut self.told, self.slow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // What a charger has said
    const REAL: [u32; 4] = [0x0a01_912c, 0x0002_d12c, 0x0004_b0c0, 0x0006_40d0];

    fn all(v: &[u32]) -> Vec<Offer> {
        v.iter().copied().map(Offer::read).collect()
    }

    #[test]
    fn a_charger_offers_several_voltages() {
        let v: Vec<_> = all(&REAL).iter().map(|o| (o.supply, o.mv, o.ma, o.mw)).collect();
        let fixed = |mv: u32, ma, mw| (Supply::Fixed, (mv, mv), ma, mw);
        assert_eq!(v, [fixed(5000, 3000, 15000), fixed(9000, 3000, 27000), fixed(15000, 1920, 28800), fixed(20000, 2080, 41600)]);
    }
    #[test]
    fn a_range_is_an_offer_too() {
        let read = |v| {
            let o = Offer::read(v);
            (o.supply, o.mv, o.ma, o.mw)
        };
        assert_eq!(read(3 << 30 | 210 << 17 | 33 << 8 | 60), (Supply::Programmable, (3300, 21000), 3000, 63000));
        assert_eq!(read(3 << 30 | 1 << 28 | 280 << 17 | 150 << 8 | 140), (Supply::Adjustable, (15000, 28000), 5000, 140000));
        assert_eq!(read(3 << 30 | 2 << 28 | 300 << 10 | 225), (Supply::Adjustable, (9000, 20000), 2250, 45000));
        assert_eq!(read(3 << 30 | 2 << 28 | 300 << 10), (Supply::Adjustable, (9000, 15000), 3000, 45000));
        assert_eq!(read(2 << 30 | 400 << 20 | 180 << 10 | 150), (Supply::Variable, (9000, 20000), 1500, 30000));
        assert_eq!(read(1 << 30 | 400 << 20 | 100 << 10 | 120), (Supply::Battery, (5000, 20000), 1500, 30000));
        assert_eq!(read(3 << 30 | 3 << 28 | 0xffff).0, Supply::Unknown);
    }
    #[test]
    fn a_request_picks_one_of_the_offers() {
        let c = Contract::read(0x4383_40d0, &all(&REAL)).unwrap();
        assert_eq!((c.at, c.mv, c.ma, c.mw()), (3, 20000, 2080, 41600));
        assert_eq!(Contract::read(0x4383_40d0, &all(&REAL[..3])), None, "an offer nobody has told about");
        assert_eq!(Contract::read(0, &all(&REAL)), None, "nothing has been agreed on");
        let range = all(&[REAL[0], 3 << 30 | 210 << 17 | 33 << 8 | 60]);
        let c = Contract::read(2 << 28 | 450 << 9 | 50, &range).unwrap();
        assert_eq!((c.mv, c.ma, c.mw()), (9000, 2500, 22500), "the voltage is in the request then");
        let above = all(&[3 << 30 | 1 << 28 | 280 << 17 | 150 << 8 | 140]);
        let c = Contract::read(1 << 28 | 800 << 9 | 100, &above).unwrap();
        assert_eq!((c.mv, c.ma), (20000, 5000));
    }
    #[test]
    fn a_plug_without_power_delivery_still_says_how_much() {
        let p = Port { partner: Partner::Host, takes: true, plain: 1500, ..Default::default() };
        assert_eq!(p.most(), Some(7500));
        assert_eq!(Port { offers: all(&REAL), ..p.clone() }.most(), Some(41600));
        assert_eq!(Port { plain: 0, ..p }.most(), None);
    }
    #[test]
    fn the_charger_is_where_power_comes_in() {
        let feeds = Port { partner: Partner::Host, takes: true, ..Default::default() };
        let phone = Port { partner: Partner::Device, ..Default::default() };
        let left = Port { partner: Partner::Nothing, ..feeds.clone() };
        let of = |ports: &[&Port]| Charge { ports: ports.iter().map(|p| (*p).clone()).collect(), ..Default::default() }.charger();
        assert_eq!(of(&[&phone, &feeds]), Some(1));
        assert_eq!(of(&[&phone, &left]), None);
    }
    #[test]
    fn a_battery_ages() {
        let old = Cell { designed: Some(49660), full: Some(46620), ..Default::default() };
        assert_eq!(old.health(), Some(94));
        assert_eq!(Cell { full: Some(51000), ..old.clone() }.health(), Some(100), "new ones often hold a little more");
        assert_eq!(Cell { designed: Some(0), ..old }.health(), None);
    }
    #[test]
    fn it_takes_a_while_until_it_is_full() {
        let c = Cell { full: Some(46000), left: Some(23000), flow: Some(20000), ..Default::default() };
        let of = |c: &Cell| Charge { cells: vec![Cell::default(), c.clone()], ports: vec![] }.wait();
        assert_eq!(of(&c), Some(70), "69 minutes");
        assert_eq!(of(&Cell { flow: Some(-8000), ..c.clone() }), None, "it is being used");
        assert_eq!(of(&Cell { left: Some(46000), ..c.clone() }), None);
        assert_eq!(of(&Cell { flow: Some(300), ..c.clone() }), None, "nobody waits for days");
        assert_eq!(of(&Cell { relative: true, ..c }), None, "the units do not match");
    }
    /// what comes of looks at a battery at 40 %, each with its second and what flows then
    fn drip(looks: &[(u64, i32)]) -> Vec<(bool, bool)> {
        let (from, mut d) = (Instant::now(), Drip::default());
        let mut look = |(s, flow): &(u64, i32)| (d.look(true, *flow >= 0, 40, Some(*flow), from + Duration::from_secs(*s)), d.slow);
        looks.iter().map(&mut look).collect()
    }
    const NO: (bool, bool) = (false, false);
    const STILL: (bool, bool) = (false, true);
    const NEWS: (bool, bool) = (true, true);
    #[test]
    fn a_slow_charger_is_told_about_once() {
        assert_eq!(drip(&[(0, 2400), (60, 2900), (120, 2400), (180, 2400)]), [NO, NO, NEWS, STILL]);
        assert_eq!(drip(&[(0, 2400), (60, 9000), (120, 2400), (180, 2400), (240, 2400)]), [NO, NO, NO, NO, NEWS], "it has to last");
        // Around the limit it stays what it is, and comes back without another word
        assert_eq!(drip(&[(0, 0), (120, 0), (180, 3500), (240, 4100), (300, 3500), (360, 2000), (480, 2000)]), [NO, NEWS, STILL, NO, NO, NO, STILL]);
        assert_eq!(drip(&[(0, -5000), (120, -200)]), [NO, NEWS], "it does not even hold");
    }
    #[test]
    fn a_sleep_is_not_a_while() {
        assert_eq!(drip(&[(0, 1000), (3600, 1000), (3660, 1000), (3720, 1000)]), [NO, NO, NO, NEWS]);
    }
    #[test]
    fn a_battery_may_have_enough() {
        let (from, later) = (Instant::now(), Instant::now() + Duration::from_secs(120));
        let slow = |plugged, charging, percent, flow| {
            let mut d = Drip::default();
            d.look(plugged, charging, percent, flow, from);
            d.look(plugged, charging, percent, flow, later)
        };
        assert!(slow(true, true, 80, Some(2000)));
        assert!(!slow(true, false, 80, Some(0)), "it keeps to a limit");
        assert!(!slow(true, true, 97, Some(2000)), "nearly full");
        assert!(!slow(true, true, 80, None), "nobody knows");
        assert!(!slow(false, false, 80, Some(-9000)));
    }
    #[test]
    fn another_charger_is_news_again() {
        let (from, mut d) = (Instant::now(), Drip::default());
        let mut look = |s, plugged| d.look(plugged, plugged, 40, Some(1000), from + Duration::from_secs(s));
        assert_eq!([(0, true), (120, true), (130, false), (140, true), (260, true)].map(|(s, on)| look(s, on)), [false, true, false, false, true]);
    }
    #[test]
    fn all_batteries_count_together() {
        let of = |v: &[Option<i32>]| Charge { cells: v.iter().map(|f| Cell { flow: *f, ..Default::default() }).collect(), ports: vec![] }.flow();
        assert_eq!((of(&[Some(9000), Some(0)]), of(&[Some(9000), Some(-2000), None]), of(&[None]), of(&[])), (Some(9000), Some(7000), None, None));
    }
    #[test]
    fn chemistry_has_a_name() {
        assert_eq!(["LION", "Li-I", "LiP", "NiMH", ""].map(kind), ["Li-ion", "Li-ion", "Li-Po", "NiMH", ""]);
    }
}
