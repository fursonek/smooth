//! The battery, and what there is to say about it for a moment: what is news, whether it may still be
//! said and on which screen, and the stages of the small pill that says it while the bar cannot.
use crate::config::Status;
use std::time::{Duration, Instant};

/// How long the pill is a circle before it opens.
pub const OPENS: Duration = Duration::from_millis(200);
/// How long it takes to close before it goes.
pub const SHUTS: Duration = Duration::from_millis(270);
const SHOWS: Duration = Duration::from_millis(2500);
const SHOWS_URGENT: Duration = Duration::from_millis(6000);
const VERY_LOW: u8 = 10;
/// Some stop charging a little earlier than at 100 %.
const FULL: u8 = 95;
/// One that has only paused is charging again within this.
const PAUSE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub plugged: bool,
    pub saver: bool,
    pub minutes: Option<u32>,
}

/// Whether a charger is in, from what Windows says: 0, 1, or something else where it does not know.
pub fn plugged(line: u8, was: bool) -> bool {
    match line {
        0 => false,
        1 => true,
        _ => was,
    }
}

/// What has just happened to the battery and is worth telling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// Plugged in, or out.
    Mains(bool),
    Full,
    Low,
    VeryLow,
    Saver(bool),
}
impl News {
    /// Whether the computer will soon be off if nobody does anything.
    pub fn urgent(self) -> bool {
        matches!(self, News::Low | News::VeryLow)
    }
    /// Is it still so? A low one may go up by one or two without a charger.
    pub fn holds(self, b: &Battery) -> bool {
        match self {
            News::Mains(on) => b.plugged == on,
            News::Full => b.plugged && b.percent >= FULL,
            News::Low => !b.plugged && b.percent <= Status::LOW + 2,
            News::VeryLow => !b.plugged && b.percent <= VERY_LOW + 2,
            News::Saver(on) => b.saver == on,
        }
    }
}

/// Finds the news in what Windows says about the battery, and tells each only once.
#[derive(Default)]
pub struct Watch {
    last: Option<Battery>,
    /// Told that it is full, since it was plugged in.
    full: bool,
    /// Told that it is low (1) or very low (2), since it was plugged in.
    level: u8,
    /// When it stopped charging close to full.
    stopped: Option<Instant>,
}
impl Watch {
    /// The first look is no news.
    pub fn look(&mut self, now: Option<Battery>, at: Instant) -> Option<News> {
        let Some(b) = now else {
            *self = Self::default();
            return None;
        };
        let level = match b.percent {
            _ if b.plugged => 0,
            p if p <= VERY_LOW => 2,
            p if p <= Status::LOW => 1,
            _ => 0,
        };
        let lack = [None, Some(News::Low), Some(News::VeryLow)][level as usize];
        let whole = b.plugged && b.percent == 100;
        let Some(was) = self.last.replace(b) else {
            (self.full, self.level) = (whole, level);
            return None;
        };
        if was.plugged != b.plugged {
            (self.full, self.level, self.stopped) = (whole, level, None);
            return lack.or(Some(News::Mains(b.plugged)));
        }
        if !b.plugged || b.charging || b.percent < FULL {
            self.stopped = None;
        } else if was.charging {
            self.stopped = Some(at);
        }
        if level > self.level {
            self.level = level;
            return lack;
        }
        // The number can go up by one now and then without a charger.
        if b.percent > Status::LOW + 2 {
            self.level = 0;
        }
        if !self.full && (whole || self.stopped.is_some_and(|t| at.saturating_duration_since(t) >= PAUSE)) {
            self.full = true;
            return Some(News::Full);
        }
        (was.saver != b.saver).then_some(News::Saver(b.saver))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Round,
    Open,
    Closing,
    Gone,
}

/// Where the pill is at `now`. `until`: when there is nothing more to say. Where nothing `moves` it is open for all of that time.
pub fn stage(since: Instant, until: Instant, now: Instant, moves: bool) -> Stage {
    match now {
        _ if now >= until + if moves { SHUTS } else { Duration::ZERO } => Stage::Gone,
        _ if now >= until => Stage::Closing,
        _ if moves && now < since + OPENS => Stage::Round,
        _ => Stage::Open,
    }
}

/// News that is out. The stage is the one that was last painted, so that no step is left out however late that was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub since: Instant,
    pub until: Instant,
    pub stage: Stage,
}
impl Run {
    /// When it has to be looked at again. That may be past already.
    pub fn next(&self, moves: bool) -> Instant {
        match self.stage {
            Stage::Round => self.since + OPENS,
            Stage::Closing if moves => self.until + SHUTS,
            _ => self.until,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice {
    pub news: News,
    /// The screen it is on, or was on last.
    pub monitor: isize,
    /// `None` while it waits until it can be seen.
    pub run: Option<Run>,
    /// The one it takes over from, whose pill may still be out.
    before: Option<(Instant, Instant)>,
    /// Whether readers of the screen have been told.
    pub said: bool,
}
impl Notice {
    pub fn running(news: News, monitor: isize, since: Instant, until: Instant, stage: Stage) -> Self {
        Notice { news, monitor, run: Some(Run { since, until, stage }), before: None, said: true }
    }
}

/// A screen that has a bar.
#[derive(Clone, Copy, Debug, Default)]
pub struct Screen {
    pub id: isize,
    /// Its bar has the island with the symbol of the battery.
    pub symbol: bool,
    /// Something is over all of it.
    pub covered: bool,
    /// A panel or a menu is open there, and the word is not on the bar beside it.
    pub busy: bool,
}

/// What decides whether and where news can be seen.
#[derive(Clone, Debug, Default)]
pub struct Room {
    /// Wanted in the settings.
    pub on: bool,
    pub battery: Option<Battery>,
    /// The display is on.
    pub display: bool,
    pub game: bool,
    pub moves: bool,
    pub screens: Vec<Screen>,
}

/// When something new has begun. One that is still out keeps its circle behind it, or finishes it, and does not come again.
fn begin(was: Option<(Instant, Instant)>, now: Instant, moves: bool) -> Instant {
    match was.map(|(since, until)| (since, stage(since, until, now, moves))) {
        Some((since, Stage::Round)) => since,
        Some((_, Stage::Open | Stage::Closing)) => now.checked_sub(OPENS).unwrap_or(now),
        _ => now,
    }
}

/// Something new, on top of what is there, which has been through `settle`. `quiet`: not to be disturbed.
pub fn arrive(was: Option<Notice>, news: News, quiet: bool, now: Instant) -> Option<Notice> {
    // The saver often goes on or off with the charger or because the battery is low, and that says more.
    let less = matches!(news, News::Saver(_)) && was.is_some_and(|n| !matches!(n.news, News::Saver(_)) && n.run.is_none_or(|r| now < r.until));
    if less || quiet && !news.urgent() {
        return was;
    }
    let before = was.and_then(|n| n.run).map(|r| (r.since, r.until));
    Some(Notice { news, monitor: was.map_or(0, |n| n.monitor), run: None, before, said: false })
}

/// Whether the news stays, where, and how far it has got. Asked whenever one of these may have changed.
pub fn settle(notice: Option<Notice>, room: &Room, now: Instant) -> Option<Notice> {
    let mut n = notice?;
    let battery = room.battery?;
    if !room.on || !n.news.holds(&battery) {
        return None;
    }
    let urgent = n.news.urgent();
    let may = |s: &&Screen| !(s.covered && (room.game || !urgent));
    // The screen it is on, then one with the symbol.
    let screen = room.screens.iter().filter(may).filter(|s| room.display && !s.busy).min_by_key(|s| (s.id != n.monitor, !s.symbol));
    let over = n.run.is_some_and(|r| now >= r.until);
    let Some(screen) = screen else {
        // Only what cannot wait is kept for later, and then has all of its time.
        if !urgent || over || room.display && !room.screens.iter().any(|s| may(&s)) {
            return None;
        }
        (n.run, n.before) = (None, None);
        return Some(n);
    };
    let (since, until) = match n.run {
        Some(r) if screen.id == n.monitor => (r.since, r.until),
        Some(_) if over => return None,
        Some(r) => (now, r.until),
        None => (begin(n.before, now, room.moves), now + if urgent { SHOWS_URGENT } else { SHOWS }),
    };
    let stage = stage(since, until, now, room.moves);
    if stage == Stage::Gone {
        return None;
    }
    (n.monitor, n.run, n.before) = (screen.id, Some(Run { since, until, stage }), None);
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(percent: u8, plugged: bool, charging: bool, saver: bool) -> Battery {
        Battery { percent, charging, plugged, saver, minutes: None }
    }
    fn out(percent: u8) -> Battery {
        at(percent, false, false, false)
    }
    /// What is told when it is looked at every 30 seconds.
    fn told(all: &[Battery]) -> Vec<News> {
        let (mut w, start) = (Watch::default(), Instant::now());
        all.iter().zip(0..).filter_map(|(b, n)| w.look(Some(*b), start + Duration::from_secs(30 * n))).collect()
    }
    fn screen(id: isize) -> Screen {
        Screen { id, symbol: true, ..Default::default() }
    }
    fn room(battery: Battery) -> Room {
        Room { on: true, battery: Some(battery), display: true, game: false, moves: true, screens: vec![screen(1)] }
    }
    fn ms(t: Instant, n: u64) -> Instant {
        t + Duration::from_millis(n)
    }
    /// It arrives in that room at `t`.
    fn shown(room: &Room, news: News, t: Instant) -> Option<Notice> {
        settle(arrive(None, news, false, t), room, t)
    }

    #[test]
    fn a_battery_has_news() {
        // How it is at the start is no news, nor is one more or less.
        assert_eq!(told(&[out(15), out(14)]), []);
        assert_eq!(told(&[out(80), at(80, true, false, false), at(80, true, true, false), out(80)]), [News::Mains(true), News::Mains(false)]);
        assert_eq!(told(&[out(21), out(20), out(21), out(20), out(11), out(10), out(9)]), [News::Low, News::VeryLow]);
        // Unplugged while it is low, that matters more.
        assert_eq!(told(&[at(15, true, true, false), out(15)]), [News::Low]);
        assert_eq!(told(&[out(50), at(50, false, false, true), out(50)]), [News::Saver(true), News::Saver(false)]);
    }

    #[test]
    fn a_pause_in_charging_is_not_full() {
        let on = |p, charging| at(p, true, charging, false);
        // Stopped at 95 and on again within the minute, then really full.
        assert_eq!(told(&[on(95, true), on(95, false), on(96, true), on(99, true), on(100, true), on(100, false), on(99, true), on(100, false)]), [News::Full]);
        assert_eq!(told(&[on(95, true), on(95, false), on(96, true), on(96, true)]), []);
        // Still not charging a minute later.
        assert_eq!(told(&[on(95, true), on(96, false), on(96, false)]), []);
        assert_eq!(told(&[on(95, true), on(96, false), on(96, false), on(96, false)]), [News::Full]);
        // Held at 80 %, plugged in already holding, or full at the start.
        assert_eq!(told(&[on(80, true), on(80, false), on(80, false), on(80, false)]), []);
        assert_eq!(told(&[on(97, false), on(97, false), on(97, false), on(97, false)]), []);
        assert_eq!(told(&[on(100, false), on(100, false)]), []);
    }

    #[test]
    fn a_charger_that_windows_does_not_know_about_stays_as_it_was() {
        assert_eq!([0, 1, 255].map(|line| plugged(line, true)), [false, true, true]);
        assert!(!plugged(255, false));
    }

    #[test]
    fn what_is_no_longer_so_or_wanted_goes() {
        let t = Instant::now();
        let low = shown(&room(out(19)), News::Low, t);
        assert!(low.is_some());
        assert_eq!(settle(low, &Room { on: false, ..room(out(19)) }, t), None, "switched off");
        assert_eq!(settle(low, &Room { battery: None, ..room(out(19)) }, t), None, "no battery");
        assert_eq!(settle(low, &room(at(19, true, true, false)), t), None, "plugged in");
        // Also while something new is not to disturb.
        assert_eq!(arrive(settle(low, &room(at(19, true, true, false)), t), News::Mains(true), true, t), None);
    }

    #[test]
    fn what_covers_a_screen_later_takes_it_away() {
        let t = Instant::now();
        let power = at(50, true, true, false);
        let n = shown(&room(power), News::Mains(true), t);
        let full = Room { screens: vec![Screen { covered: true, ..screen(1) }], ..room(power) };
        assert_eq!(settle(n, &full, ms(t, 500)), None);
        // A warning stays over a video, not over a game.
        let low = shown(&room(out(19)), News::Low, t);
        let video = Room { screens: vec![Screen { covered: true, ..screen(1) }], ..room(out(19)) };
        assert!(settle(low, &video, ms(t, 500)).is_some());
        assert_eq!(settle(low, &Room { game: true, ..video }, ms(t, 500)), None);
    }

    #[test]
    fn another_screen_takes_it_before_it_is_given_up() {
        let t = Instant::now();
        let power = at(50, true, true, false);
        let two = Room { screens: vec![Screen { covered: true, ..screen(1) }, screen(2)], ..room(power) };
        let n = shown(&two, News::Mains(true), t);
        assert_eq!(n.map(|n| n.monitor), Some(2));
        // That screen is unplugged.
        let n = settle(n, &room(power), ms(t, 500)).unwrap();
        assert_eq!((n.monitor, n.run.unwrap().until), (1, ms(t, 2500)));
        // One whose bar has the symbol comes first.
        let second = Room { screens: vec![Screen { symbol: false, ..screen(1) }, screen(2)], ..room(power) };
        assert_eq!(shown(&second, News::Mains(true), t).map(|n| n.monitor), Some(2));
    }

    #[test]
    fn no_step_is_left_out_by_a_late_look() {
        let t = Instant::now();
        let power = room(at(50, true, true, false));
        let n = shown(&power, News::Mains(true), t).unwrap();
        // Painted as a circle at 0; looked at again only at 210, when the time to open is past.
        assert_eq!((n.run.unwrap().stage, n.run.unwrap().next(true)), (Stage::Round, ms(t, 200)));
        let n = settle(Some(n), &power, ms(t, 210)).unwrap();
        assert_eq!((n.run.unwrap().stage, n.run.unwrap().next(true)), (Stage::Open, ms(t, 2500)));
        let n = settle(Some(n), &power, ms(t, 2600)).unwrap();
        assert_eq!((n.run.unwrap().stage, n.run.unwrap().next(true)), (Stage::Closing, ms(t, 2770)));
        assert_eq!(settle(Some(n), &power, ms(t, 3000)), None);
        // Without movement it is there or not.
        let still = Room { moves: false, ..power };
        let n = shown(&still, News::Mains(true), t).unwrap();
        assert_eq!((n.run.unwrap().stage, n.run.unwrap().next(false)), (Stage::Open, ms(t, 2500)));
        assert_eq!(settle(Some(n), &still, ms(t, 2500)), None);
    }

    #[test]
    fn a_warning_waits_until_it_can_be_seen() {
        let t = Instant::now();
        let panel = Room { screens: vec![Screen { busy: true, ..screen(1) }], ..room(out(19)) };
        let dark = Room { display: false, screens: vec![], ..room(out(19)) };
        for hidden in [panel, dark] {
            let n = shown(&hidden, News::Low, t);
            assert_eq!(n.map(|n| n.run), Some(None));
            // All of its time, however late.
            let seen = settle(n, &room(out(18)), ms(t, 60_000)).unwrap();
            assert_eq!(seen.run.map(|r| r.until), Some(ms(t, 66_000)));
            // Hidden again halfway, it waits again.
            let again = settle(Some(seen), &hidden, ms(t, 62_000)).unwrap();
            assert_eq!(again.run, None);
            assert_eq!(settle(Some(again), &room(at(18, true, true, false)), ms(t, 70_000)), None, "no longer so");
            // Said to the end, it does not come again.
            assert_eq!(settle(Some(seen), &hidden, ms(t, 66_100)), None);
            // Anything else is not kept.
            let power = at(50, true, true, false);
            assert_eq!(shown(&Room { battery: Some(power), ..hidden.clone() }, News::Mains(true), t), None);
        }
    }

    #[test]
    fn what_comes_after_does_not_start_over() {
        let t = Instant::now() + Duration::from_secs(10);
        let power = room(at(50, true, true, false));
        let first = shown(&power, News::Mains(true), t);
        let next = |when| settle(arrive(first, News::Mains(true), false, when), &power, when).unwrap().run.unwrap();
        assert_eq!((next(ms(t, 100)).since, next(ms(t, 100)).stage), (t, Stage::Round));
        assert_eq!(next(ms(t, 1000)).stage, Stage::Open);
        // The saver says less than what is there, unless that is over.
        let saving = News::Saver(true);
        assert_eq!(arrive(first, saving, false, ms(t, 1000)), first);
        assert_eq!(arrive(first, saving, false, ms(t, 3000)).map(|n| n.news), Some(saving));
        assert_eq!(arrive(first, News::Full, true, ms(t, 1000)), first, "not to be disturbed");
    }
}
