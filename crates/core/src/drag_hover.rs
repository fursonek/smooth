//! Resting on a running app or a particular preview during an external drag.
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    App(String),
    Preview(isize),
}

#[derive(Default)]
pub struct Hover {
    over: Option<(isize, Target)>,
    due: Option<Instant>,
}

impl Hover {
    /// The same icon can receive many moves. Only a new target starts a delay.
    pub fn track(&mut self, over: Option<(isize, Target)>, now: Instant) -> Option<Instant> {
        if self.over != over {
            self.over = over;
            self.due = self.over.as_ref().map(|_| now + Duration::from_millis(450));
        }
        self.due
    }

    pub fn input(&self) -> Option<isize> {
        self.over.as_ref().map(|o| o.0)
    }

    /// Check the live hit again in case a window closed or the bar moved.
    pub fn ready(&mut self, current: Option<(isize, Target)>, now: Instant) -> bool {
        if current != self.over {
            *self = Self::default();
            return false;
        }
        self.due.take_if(|at| *at <= now).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_inside_an_icon_neither_delays_nor_repeats_activation() {
        let mut h = Hover::default();
        let app = || Some((1, Target::App("Brave".into())));
        let t = Instant::now();
        let due = t + Duration::from_millis(450);
        assert_eq!(h.track(app(), t), Some(due));
        assert_eq!(h.track(app(), t + Duration::from_millis(449)), Some(due));
        assert!(!h.ready(app(), due - Duration::from_millis(1)));
        assert!(h.ready(app(), due));
        assert_eq!(h.track(app(), due), None);
        assert!(!h.ready(app(), due));
        h.track(None, due);
        assert!(h.track(app(), due).is_some());
    }

    #[test]
    fn switching_screens_or_previews_restarts_and_leaving_cancels() {
        let mut h = Hover::default();
        let t = Instant::now();
        let preview = |screen, w| Some((screen, Target::Preview(w)));
        let first = h.track(preview(1, 5), t).unwrap();
        let next = h.track(preview(2, 5), first).unwrap();
        assert!(next > first);
        assert!(!h.ready(preview(2, 5), first));
        let last = h.track(preview(2, 6), next).unwrap();
        assert!(last > next);
        h.track(None, next);
        assert!(!h.ready(preview(2, 6), last));
        h.track(preview(2, 6), t);
        assert!(!h.ready(None, last));
    }
}
