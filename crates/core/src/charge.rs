//! What the charger has just done, as far as the bar tells of it.

/// The sounds there are to choose from, by the names they are saved with. Their files are in `platform`.
pub const SOUNDS: [&str; 5] = ["crystal", "glass", "halo", "pearl", "spark"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charge {
    /// The charger went in.
    Plugged,
    /// It came out.
    Unplugged,
    /// It is in and the battery has just become full.
    Full,
    /// It is out and the battery has just become low.
    Low,
}
impl Charge {
    /// The charger is in, and the battery says so by growing and filling.
    pub fn grows(self) -> bool {
        matches!(self, Charge::Plugged | Charge::Full)
    }
}

/// What a battery says, as far as it matters here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub percent: u8,
    pub plugged: bool,
}

/// What there is to tell between two looks at the battery. Nothing without a battery on both sides: one that comes or goes, or the
/// first look, is no news.
pub fn change(before: Option<Level>, after: Option<Level>, low: u8) -> Option<Charge> {
    let (b, a) = (before?, after?);
    match (b.plugged, a.plugged) {
        (false, true) => Some(Charge::Plugged),
        (true, false) => Some(Charge::Unplugged),
        (true, true) if b.percent < 100 && a.percent >= 100 => Some(Charge::Full),
        (false, false) if b.percent > low && a.percent <= low => Some(Charge::Low),
        _ => None,
    }
}

/// What has been told since the charger last went in or out. Many batteries are kept a little below full while plugged in and
/// topped up now and then: full is told once, not each time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Told {
    full: bool,
}
impl Told {
    /// What there is to tell between two looks, if it was not told already.
    pub fn see(&mut self, before: Option<Level>, after: Option<Level>, low: u8) -> Option<Charge> {
        let what = change(before, after, low);
        match what {
            Some(Charge::Plugged | Charge::Unplugged) => self.full = false,
            Some(Charge::Full) if self.full => return None,
            Some(Charge::Full) => self.full = true,
            _ => {}
        }
        what
    }
}

/// How long it is told, of the `chosen` seconds. Coming out is less news than going in, and stays for half as long.
pub fn seconds(chosen: u32, what: Charge) -> u64 {
    let chosen = chosen.clamp(crate::config::Charging::SECONDS_MIN, crate::config::Charging::SECONDS_MAX) as u64;
    match what {
        Charge::Unplugged => (chosen / 2).max(2),
        _ => chosen,
    }
}

/// How far a movement of `secs` has come after `t`, slowing down towards its end.
pub fn ease(t: f32, secs: f32) -> f32 {
    let x = (t / secs).clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(percent: u8, plugged: bool) -> Option<Level> {
        Some(Level { percent, plugged })
    }

    #[test]
    fn the_charger_going_in_or_out_is_told() {
        assert_eq!(change(at(50, false), at(50, true), 20), Some(Charge::Plugged));
        assert_eq!(change(at(50, true), at(50, false), 20), Some(Charge::Unplugged));
        // Even at the very moment it becomes full or low.
        assert_eq!(change(at(99, false), at(100, true), 20), Some(Charge::Plugged));
        assert_eq!(change(at(21, true), at(20, false), 20), Some(Charge::Unplugged));
    }

    #[test]
    fn full_and_low_are_told_once_on_the_way_there() {
        assert_eq!(change(at(99, true), at(100, true), 20), Some(Charge::Full));
        assert_eq!(change(at(100, true), at(100, true), 20), None);
        assert_eq!(change(at(21, false), at(20, false), 20), Some(Charge::Low));
        assert_eq!(change(at(20, false), at(19, false), 20), None);
        assert_eq!(change(at(19, false), at(20, false), 20), None);
        // Charging up through the line, or a battery that drains while plugged in, is no news.
        assert_eq!(change(at(19, true), at(21, true), 20), None);
        assert_eq!(change(at(21, true), at(20, true), 20), None);
    }

    #[test]
    fn a_battery_kept_just_below_full_is_told_full_once_per_charger() {
        let mut told = Told::default();
        assert_eq!(told.see(at(99, true), at(100, true), 20), Some(Charge::Full));
        // Topped up again and again while it stays plugged in.
        assert_eq!(told.see(at(100, true), at(97, true), 20), None);
        assert_eq!(told.see(at(97, true), at(100, true), 20), None);
        // Out and in again: a new charge, which may be told full again.
        assert_eq!(told.see(at(100, true), at(100, false), 20), Some(Charge::Unplugged));
        assert_eq!(told.see(at(98, false), at(98, true), 20), Some(Charge::Plugged));
        assert_eq!(told.see(at(99, true), at(100, true), 20), Some(Charge::Full));
    }

    #[test]
    fn without_a_battery_there_is_nothing_to_tell() {
        assert_eq!(change(None, None, 20), None);
        assert_eq!(change(None, at(50, true), 20), None);
        assert_eq!(change(at(50, true), None, 20), None);
    }

    #[test]
    fn unplugging_stays_half_as_long_and_nothing_too_short_or_long() {
        assert_eq!(seconds(10, Charge::Plugged), 10);
        assert_eq!(seconds(10, Charge::Unplugged), 5);
        assert_eq!(seconds(3, Charge::Unplugged), 2);
        assert_eq!(seconds(0, Charge::Low), 2);
        assert_eq!(seconds(1000, Charge::Full), 60);
    }

    #[test]
    fn only_with_the_charger_in_does_the_battery_grow() {
        assert!(Charge::Plugged.grows() && Charge::Full.grows());
        assert!(!Charge::Unplugged.grows() && !Charge::Low.grows());
    }

    #[test]
    fn a_movement_eases_out_and_stops_at_its_end() {
        assert_eq!(ease(0.0, 1.0), 0.0);
        assert_eq!(ease(1.0, 1.0), 1.0);
        assert_eq!(ease(5.0, 1.0), 1.0);
        assert!(ease(0.5, 1.0) > 0.5);
    }
}
