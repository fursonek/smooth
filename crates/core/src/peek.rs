//! One independent clock per monitor. The shell arms only the earliest pending deadline.
use crate::config::PeekMode;
use std::time::{Duration, Instant};

const HOVER_DELAY: Duration = Duration::from_millis(150);
const EXIT_DELAY: Duration = Duration::from_millis(800);
const IDLE_DELAY: Duration = Duration::from_millis(1200);

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Phase {
    #[default]
    Normal,
    Peek,
    Expanded,
    Hidden,
}

#[derive(Default, Clone, Copy)]
pub struct Input {
    pub mode: PeekMode,
    pub edge: bool,
    pub over: bool,
    pub busy: bool,
    pub full: bool,
    pub hide: bool,
    /// The Peek capsule was dragged: hovering the edge waits until the pointer leaves it.
    pub drag: bool,
}

#[derive(Default)]
pub struct PeekState {
    mode: PeekMode,
    phase: Phase,
    resume: Phase,
    wait_for_exit: bool,
    deadline: Option<Instant>,
}

impl PeekState {
    pub fn update(&mut self, now: Instant, input: Input) -> (Phase, Option<Instant>) {
        use Phase::*;
        let Input { mode, edge, over, busy, full, hide, drag } = input;
        if !edge {
            self.wait_for_exit = false;
        } else if full || drag {
            self.wait_for_exit = true;
        }
        if mode != self.mode {
            self.mode = mode;
            self.phase = if mode == PeekMode::Peek { Peek } else { Normal };
            self.deadline = None;
        }
        if full && hide && !busy {
            if self.phase != Hidden {
                self.resume = if self.phase == Expanded { Peek } else { self.phase };
            }
            self.phase = Hidden;
            self.deadline = None;
            return (Hidden, None);
        }
        if self.phase == Hidden {
            self.phase = self.resume;
        }
        if full && self.phase == Expanded && !busy {
            self.phase = Peek;
            self.deadline = None;
        }
        let next = match self.phase {
            Normal if mode == PeekMode::Auto && !busy && !over && !edge => Some((IDLE_DELAY, Peek)),
            Peek if edge && !over && !busy && !full && !self.wait_for_exit => Some((HOVER_DELAY, Expanded)),
            Expanded if !busy && !over && !edge => Some((EXIT_DELAY, Peek)),
            _ => None,
        };
        if let Some((delay, target)) = next {
            if now >= *self.deadline.get_or_insert(now + delay) {
                self.phase = target;
                self.deadline = None;
            }
        } else {
            self.deadline = None;
        }
        (self.phase, self.deadline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Phase::{Expanded, Hidden, Normal};

    #[test]
    fn idle_hover_exit_and_cancellation() {
        let start = Instant::now();
        let mut state = PeekState::default();
        let mut at = |ms, input| state.update(start + Duration::from_millis(ms), input).0;
        let idle = Input { mode: PeekMode::Auto, ..Input::default() };
        let edge = Input { edge: true, ..idle };
        assert_eq!(at(0, idle), Normal);
        assert_eq!(at(1199, idle), Normal);
        assert_eq!(at(1200, idle), Phase::Peek);
        assert_eq!(at(1300, edge), Phase::Peek);
        assert_eq!(at(1449, idle), Phase::Peek);
        assert_eq!(at(1500, edge), Phase::Peek);
        assert_eq!(at(1650, edge), Expanded);
        assert_eq!(at(1700, idle), Expanded);
        assert_eq!(at(2499, Input { busy: true, ..idle }), Expanded);
        assert_eq!(at(2500, idle), Expanded);
        assert_eq!(at(3299, edge), Expanded);
        assert_eq!(at(3300, idle), Expanded);
        assert_eq!(at(4100, idle), Phase::Peek);
        assert_eq!(at(4101, Input::default()), Normal);
    }

    #[test]
    fn independent_screens_and_fullscreen() {
        let t = Instant::now();
        let (mut a, mut b) = (PeekState::default(), PeekState::default());
        let edge = Input { edge: true, mode: PeekMode::Peek, ..Input::default() };
        let full = Input { full: true, hide: true, ..edge };
        assert_eq!(a.update(t, edge).1, Some(t + HOVER_DELAY));
        let now = t + HOVER_DELAY;
        assert_eq!(b.update(now, edge).0, Phase::Peek);
        assert_eq!(a.update(now, edge).0, Expanded);
        assert_eq!(a.update(now, Input { busy: true, ..full }).0, Expanded);
        assert_eq!(a.update(now, full), (Hidden, None));
        assert_eq!(a.update(now, Input { hide: false, ..full }), (Phase::Peek, None));
        assert_eq!(a.update(now, edge), (Phase::Peek, None));
        assert_eq!(a.update(now + HOVER_DELAY, edge), (Phase::Peek, None));
        a.update(now + HOVER_DELAY, Input { edge: false, ..edge });
        assert_eq!(a.update(now + HOVER_DELAY, edge).1, Some(now + HOVER_DELAY + HOVER_DELAY));
        assert_eq!(b.update(now + HOVER_DELAY, edge).0, Expanded);
    }

    #[test]
    fn hovering_capsule_waits_for_pointer_to_leave_before_edge_arms() {
        let t = Instant::now();
        let mut state = PeekState::default();
        let over = Input { mode: PeekMode::Peek, edge: true, over: true, ..Input::default() };
        assert_eq!(state.update(t, over), (Phase::Peek, None));
        assert_eq!(state.update(t + HOVER_DELAY + HOVER_DELAY, over), (Phase::Peek, None));
        let edge = Input { mode: PeekMode::Peek, edge: true, ..Input::default() };
        let now = t + HOVER_DELAY + HOVER_DELAY;
        assert_eq!(state.update(now, edge), (Phase::Peek, Some(now + HOVER_DELAY)));
        assert_eq!(state.update(now + HOVER_DELAY - Duration::from_millis(1), edge).0, Phase::Peek);
        assert_eq!(state.update(now + HOVER_DELAY, edge).0, Expanded);
    }

    #[test]
    fn capsule_drag_at_edge_waits_for_pointer_to_leave() {
        let t = Instant::now();
        let mut state = PeekState::default();
        let dragging = Input { mode: PeekMode::Peek, edge: true, drag: true, ..Input::default() };
        assert_eq!(state.update(t, dragging), (Phase::Peek, None));
        let dropped = Input { drag: false, ..dragging };
        assert_eq!(state.update(t + HOVER_DELAY * 2, dropped), (Phase::Peek, None), "still at the edge after the drop");
        let left = Input { edge: false, ..dropped };
        assert_eq!(state.update(t + HOVER_DELAY * 3, left), (Phase::Peek, None));
        let now = t + HOVER_DELAY * 4;
        assert_eq!(state.update(now, dropped), (Phase::Peek, Some(now + HOVER_DELAY)));
        assert_eq!(state.update(now + HOVER_DELAY - Duration::from_millis(1), dropped).0, Phase::Peek);
        assert_eq!(state.update(now + HOVER_DELAY, dropped).0, Expanded);
    }

    #[test]
    fn capsule_drag_away_from_edge_leaves_the_next_hover_alone() {
        let t = Instant::now();
        let mut state = PeekState::default();
        let dragging = Input { mode: PeekMode::Peek, drag: true, ..Input::default() };
        assert_eq!(state.update(t, dragging), (Phase::Peek, None));
        let edge = Input { mode: PeekMode::Peek, edge: true, ..Input::default() };
        assert_eq!(state.update(t + HOVER_DELAY, edge), (Phase::Peek, Some(t + HOVER_DELAY * 2)));
        assert_eq!(state.update(t + HOVER_DELAY * 2, edge).0, Expanded);
    }
}
