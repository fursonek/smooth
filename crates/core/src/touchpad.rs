//! Pure 3-finger horizontal swipe gesture detector for Precision Touchpads.

pub const MAX_CONTACTS: usize = 5;

const ACTIVATE_X: f32 = 0.05;
const REJECT_Y: f32 = 0.05;
const STEP_X: f32 = 0.055;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TouchFrame {
    pub contacts: [(i32, i32); MAX_CONTACTS],
    pub count: u8,
    pub max_x: i32,
    pub max_y: i32,
}

impl TouchFrame {
    pub fn new(contacts: &[(i32, i32)], max_x: i32, max_y: i32) -> Self {
        let mut buf = [(0, 0); MAX_CONTACTS];
        let copy_len = contacts.len().min(MAX_CONTACTS);
        buf[..copy_len].copy_from_slice(&contacts[..copy_len]);
        Self { contacts: buf, count: contacts.len().min(u8::MAX as usize) as u8, max_x, max_y }
    }

    pub fn push(&mut self, x: i32, y: i32) {
        let idx = self.count as usize;
        if idx < MAX_CONTACTS {
            self.contacts[idx] = (x, y);
        }
        self.count = self.count.saturating_add(1);
    }

    pub fn contacts(&self) -> &[(i32, i32)] {
        &self.contacts[..(self.count as usize).min(MAX_CONTACTS)]
    }

    pub fn contact_count(&self) -> usize {
        self.count as usize
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchAction {
    None,
    Step(i32),
    Commit,
    Cancel,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, Default)]
enum Phase {
    #[default]
    Idle,
    Armed {
        x0: f32,
        y0: f32,
    },
    Active {
        anchor: f32,
    },
    Cooldown,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Detector {
    phase: Phase,
}

impl Detector {
    pub fn feed(&mut self, frame: TouchFrame) -> TouchAction {
        if frame.max_x <= 0 || frame.max_y <= 0 {
            return TouchAction::None;
        }
        if frame.is_empty() {
            let action = if matches!(self.phase, Phase::Active { .. }) { TouchAction::Commit } else { TouchAction::None };
            self.phase = Phase::Idle;
            return action;
        }
        if frame.contact_count() >= 4 {
            let action = if matches!(self.phase, Phase::Active { .. }) { TouchAction::Cancel } else { TouchAction::None };
            self.phase = Phase::Cooldown;
            return action;
        }
        if frame.contact_count() < 3 {
            return match self.phase {
                Phase::Active { .. } => {
                    self.phase = Phase::Cooldown;
                    TouchAction::Commit
                }
                Phase::Armed { .. } => {
                    self.phase = Phase::Idle;
                    TouchAction::None
                }
                Phase::Idle | Phase::Cooldown => TouchAction::None,
            };
        }

        let (sx, sy) = frame.contacts().iter().fold((0.0_f32, 0.0_f32), |(ax, ay), &(x, y)| (ax + x as f32, ay + y as f32));
        let (cx, cy) = (sx / 3.0, sy / 3.0);

        match self.phase {
            Phase::Idle => {
                self.phase = Phase::Armed { x0: cx, y0: cy };
                TouchAction::None
            }
            Phase::Cooldown => TouchAction::None,
            Phase::Armed { x0, y0 } => {
                let nx = (cx - x0) / frame.max_x as f32;
                let ny = (cy - y0) / frame.max_y as f32;
                if ny.abs() >= REJECT_Y && ny.abs() >= nx.abs() {
                    self.phase = Phase::Cooldown;
                    if ny < 0.0 {
                        TouchAction::Up
                    } else {
                        TouchAction::Down
                    }
                } else if nx.abs() >= ACTIVATE_X {
                    if ny.abs() > nx.abs() * 0.85 {
                        self.phase = Phase::Cooldown;
                        TouchAction::None
                    } else {
                        let dir = if nx > 0.0 { 1 } else { -1 };
                        self.phase = Phase::Active { anchor: cx };
                        TouchAction::Step(dir)
                    }
                } else {
                    TouchAction::None
                }
            }
            Phase::Active { mut anchor } => {
                let step_px = frame.max_x as f32 * STEP_X;
                let steps = ((cx - anchor) / step_px).trunc() as i32;
                if steps != 0 {
                    anchor += steps as f32 * step_px;
                    self.phase = Phase::Active { anchor };
                    TouchAction::Step(steps)
                } else {
                    TouchAction::None
                }
            }
        }
    }

    pub fn cancel(&mut self) {
        if matches!(self.phase, Phase::Armed { .. } | Phase::Active { .. }) {
            self.phase = Phase::Cooldown;
        }
    }

    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
    }

    pub fn active(&self) -> bool {
        matches!(self.phase, Phase::Active { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX_X: i32 = 1000;
    const MAX_Y: i32 = 1000;

    fn tri(x: i32, y: i32) -> TouchFrame {
        TouchFrame::new(&[(x - 20, y), (x, y), (x + 20, y)], MAX_X, MAX_Y)
    }

    fn pts(n: usize, x: i32, y: i32) -> TouchFrame {
        let mut f = TouchFrame::new(&[], MAX_X, MAX_Y);
        for i in 0..n {
            f.push(x + i as i32 * 10, y);
        }
        f
    }

    #[test]
    fn three_finger_swipe_right_single_and_multi_step() {
        let mut d = Detector::default();
        assert_eq!(d.feed(tri(200, 500)), TouchAction::None);
        assert!(!d.active());
        // Activate at +50 (>= 0.05 * 1000).
        assert_eq!(d.feed(tri(250, 500)), TouchAction::Step(1));
        assert!(d.active());
        // Below next step (+55 from anchor 250).
        assert_eq!(d.feed(tri(304, 500)), TouchAction::None);
        // Single step at +55.
        assert_eq!(d.feed(tri(305, 500)), TouchAction::Step(1));
        // Multi-step jump of +120 from anchor 305 -> 2 steps.
        assert_eq!(d.feed(tri(425, 500)), TouchAction::Step(2));
        // Remainder is 10px (anchor is now 415); +45 more reaches +55.
        assert_eq!(d.feed(tri(470, 500)), TouchAction::Step(1));
    }

    #[test]
    fn three_finger_swipe_left() {
        let mut d = Detector::default();
        assert_eq!(d.feed(tri(700, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(650, 500)), TouchAction::Step(-1));
        assert!(d.active());
        assert_eq!(d.feed(tri(595, 500)), TouchAction::Step(-1));
        assert_eq!(d.feed(tri(480, 500)), TouchAction::Step(-2));
    }

    #[test]
    fn reverse_direction_mid_swipe() {
        let mut d = Detector::default();
        assert_eq!(d.feed(tri(500, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(560, 500)), TouchAction::Step(1));
        assert_eq!(d.feed(tri(615, 500)), TouchAction::Step(1));
        // Reverse by -55 from anchor 615.
        assert_eq!(d.feed(tri(560, 500)), TouchAction::Step(-1));
        assert_eq!(d.feed(tri(505, 500)), TouchAction::Step(-1));
    }

    #[test]
    fn staggered_liftoff_commits_once_and_ignores_bounce() {
        let mut d = Detector::default();
        assert_eq!(d.feed(tri(300, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(360, 500)), TouchAction::Step(1));
        // Drop 3 -> 2 commits once and enters Cooldown.
        assert_eq!(d.feed(pts(2, 360, 500)), TouchAction::Commit);
        assert!(!d.active());
        // Finger bounce back to 3 before reaching 0 must not re-arm or commit.
        assert_eq!(d.feed(tri(360, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(460, 500)), TouchAction::None);
        // Drop 3 -> 2 -> 1 -> 0 does not emit another Commit.
        assert_eq!(d.feed(pts(2, 460, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(1, 460, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(0, 0, 0)), TouchAction::None);
        // Now Idle again: new 3-finger swipe works.
        assert_eq!(d.feed(tri(300, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(360, 500)), TouchAction::Step(1));
    }

    #[test]
    fn direct_liftoff_commits_once_and_returns_to_idle() {
        let mut d = Detector::default();
        assert_eq!(d.feed(tri(300, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(360, 500)), TouchAction::Step(1));
        assert_eq!(d.feed(pts(0, 0, 0)), TouchAction::Commit);
        assert!(!d.active());
        // Subsequent lift-off frames stay None.
        assert_eq!(d.feed(pts(0, 0, 0)), TouchAction::None);
        // Immediately ready for a new gesture.
        assert_eq!(d.feed(tri(500, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(440, 500)), TouchAction::Step(-1));
    }

    #[test]
    fn vertical_swipe_emits_up_or_down_once_and_locks_until_liftoff() {
        for (dy, expected) in [(-60, TouchAction::Up), (60, TouchAction::Down)] {
            let mut d = Detector::default();
            assert_eq!(d.feed(tri(500, 500)), TouchAction::None);
            // Vertical movement >= REJECT_Y emits Up or Down once and locks out into Cooldown.
            assert_eq!(d.feed(tri(510, 500 + dy)), expected);
            assert!(!d.active());
            // Subsequent vertical and horizontal drift while fingers remain down stays locked out.
            assert_eq!(d.feed(tri(510, 500 + dy * 2)), TouchAction::None);
            assert_eq!(d.feed(tri(700, 500 + dy)), TouchAction::None);
            assert!(!d.active());
            // Partial lift does not unlock.
            assert_eq!(d.feed(pts(2, 700, 500 + dy)), TouchAction::None);
            assert_eq!(d.feed(tri(700, 500 + dy)), TouchAction::None);
            // Full lift unlocks.
            assert_eq!(d.feed(pts(0, 0, 0)), TouchAction::None);
            assert_eq!(d.feed(tri(500, 500)), TouchAction::None);
            assert_eq!(d.feed(tri(560, 500)), TouchAction::Step(1));
        }

        // Diagonal where |nx| >= ACTIVATE_X and |ny| > |nx| * 0.85 also locks out.
        let mut d = Detector::default();
        assert_eq!(d.feed(tri(500, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(550, 545)), TouchAction::None);
        assert_eq!(d.feed(tri(700, 545)), TouchAction::None);
        assert!(!d.active());
    }

    #[test]
    fn four_finger_touch_cancels_and_locks_out() {
        let mut d = Detector::default();
        assert_eq!(d.feed(tri(300, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(360, 500)), TouchAction::Step(1));
        assert_eq!(d.feed(pts(4, 360, 500)), TouchAction::Cancel);
        assert!(!d.active());
        // Returning to 3 fingers before lifting to 0 stays in Cooldown.
        assert_eq!(d.feed(tri(500, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(0, 0, 0)), TouchAction::None);

        // 1 -> 2 -> 3 -> 4 -> 3 -> 2 -> 1 -> 0 never triggers.
        let mut d = Detector::default();
        assert_eq!(d.feed(pts(1, 300, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(2, 300, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(300, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(4, 310, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(500, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(2, 500, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(1, 500, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(0, 0, 0)), TouchAction::None);
        assert!(!d.active());

        // > MAX_CONTACTS (e.g. 6) also cancels.
        let mut f6 = pts(5, 300, 500);
        f6.push(400, 500);
        assert_eq!(f6.contact_count(), 6);
        assert_eq!(f6.contacts().len(), MAX_CONTACTS);
        assert_eq!(d.feed(f6), TouchAction::None);
    }

    #[test]
    fn small_touches_jitter_and_invalid_bounds_do_nothing() {
        let mut d = Detector::default();
        // Invalid max_x / max_y.
        assert_eq!(d.feed(TouchFrame::new(&[(100, 100), (200, 100), (300, 100)], 0, 1000)), TouchAction::None);
        assert_eq!(d.feed(TouchFrame::new(&[(100, 100), (200, 100), (300, 100)], 1000, -1)), TouchAction::None);
        // 1 and 2 finger swipes.
        assert_eq!(d.feed(pts(1, 100, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(1, 800, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(2, 100, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(2, 800, 500)), TouchAction::None);
        // Sub-threshold jitter with 3 fingers (< 0.05 * 1000 = 50).
        assert_eq!(d.feed(tri(500, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(549, 510)), TouchAction::None);
        assert_eq!(d.feed(tri(451, 490)), TouchAction::None);
        assert!(!d.active());
        // Dropping to 2 fingers while Armed resets to Idle.
        assert_eq!(d.feed(pts(2, 451, 490)), TouchAction::None);
        assert_eq!(d.feed(tri(500, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(550, 500)), TouchAction::Step(1));
    }

    #[test]
    fn cancel_prevents_rearm_until_liftoff() {
        // Cancel while Active.
        let mut d = Detector::default();
        assert_eq!(d.feed(tri(400, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(460, 500)), TouchAction::Step(1));
        d.cancel();
        assert!(!d.active());
        assert_eq!(d.feed(tri(600, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(0, 0, 0)), TouchAction::None);
        assert_eq!(d.feed(tri(400, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(460, 500)), TouchAction::Step(1));

        // Cancel while Armed.
        let mut d = Detector::default();
        assert_eq!(d.feed(tri(400, 500)), TouchAction::None);
        d.cancel();
        assert_eq!(d.feed(tri(500, 500)), TouchAction::None);
        assert_eq!(d.feed(pts(0, 0, 0)), TouchAction::None);
        assert_eq!(d.feed(tri(400, 500)), TouchAction::None);
        assert_eq!(d.feed(tri(460, 500)), TouchAction::Step(1));

        // reset() returns immediately to Idle.
        d.reset();
        assert!(!d.active());
        assert_eq!(d.feed(tri(400, 500)), TouchAction::None);
    }
}
