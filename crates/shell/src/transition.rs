//! Smooth initiates dock commands. For title bar clicks it only prepares the
//! picture on press and waits for Windows to confirm the actual minimisation.
use crate::app::{App, Tick};
use smooth_core::config::WindowMotion;
use smooth_core::window_motion::{Path, Travel};
use smooth_core::Rect;
use smooth_platform::{util, wins};
use std::time::{Duration, Instant};

const DISSOLVE: Duration = Duration::from_millis(84);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Dock,
    Caption,
    NativeTail,
}

/// Only the last phase blends pixels. Never dissolve onto an empty desktop while
/// the target is still iconic or has not had a chance to submit its first frame.
enum Handoff {
    Pressed,
    Released(Instant),
    Travelling,
    Requested(Instant),
    Settling(Settling),
    Blending,
}

/// Many applications erase their client area before rebuilding the first
/// frame. Wait for two stable samples and allow delayed first presents, but
/// never pin a stale thumbnail over an application that repaints continuously.
struct Settling {
    visible: Instant,
    previous: Option<Rect>,
}

impl Settling {
    const HOLD: Duration = Duration::from_millis(96);
    const LIMIT: Duration = Duration::from_millis(180);

    fn ready(&mut self, now: Instant, bounds: Option<Rect>) -> bool {
        let age = now.saturating_duration_since(self.visible);
        let same = bounds.is_some() && bounds == self.previous;
        self.previous = bounds;
        age >= Self::LIMIT || age >= Self::HOLD && same
    }
}

pub struct Transition {
    hwnd: isize,
    owner: u32,
    frame: wins::WindowFrame,
    path: Path,
    travel: Travel,
    started: Instant,
    // A restore must never take the keyboard after the user has already switched away.
    foreground: isize,
    handoff: Handoff,
    guard: Option<wins::TransitionGuard>,
}

impl Transition {
    fn waiting_for_minimise(&self) -> bool {
        matches!(self.handoff, Handoff::Pressed | Handoff::Released(_))
    }

    fn valid(&self) -> bool {
        wins::pid(util::hwnd(self.hwnd)) == self.owner
    }
}

impl App {
    /// The press only prepares a hidden picture and scopes the DWM guard to this
    /// window. Windows owns the click, including any cancellation by the app.
    pub fn caption_minimise(&mut self, h: isize, down: bool) {
        if !down {
            self.release_caption(h);
            return;
        }
        if !self.visible || !self.st.owner.contains_key(&h) || wins::minimized(h) || !self.st.cfg.look.animate_windows(self.motion.reduced) {
            return;
        }
        self.stop_transition();
        self.native_minimise = None;
        self.begin_transition(h, true, Origin::Caption);
    }

    fn release_caption(&mut self, h: isize) {
        let Some(m) = &mut self.transition else { return };
        if m.hwnd != h || !m.waiting_for_minimise() {
            return;
        }
        if matches!(m.handoff, Handoff::Pressed) {
            m.handoff = Handoff::Released(Instant::now());
        }
        self.cancel(Tick::Transition);
        self.check_caption();
    }

    /// Capture can end before or after MINIMIZESTART. IsIconic is the source
    /// of truth: on cancellation the detached picture is simply discarded.
    fn check_caption(&mut self) {
        let Some(m) = &mut self.transition else { return };
        let now = Instant::now();
        // Only a release or a real MINIMIZESTART may start the effect. A
        // watchdog tick on a lost press must never replay a stale window.
        if matches!(m.handoff, Handoff::Pressed) || !m.valid() || !self.visible || self.covered.contains(&m.frame.screen) {
            self.stop_transition();
            return;
        }
        if !wins::minimized(m.hwnd) {
            if matches!(m.handoff, Handoff::Released(at) if now.duration_since(at) < Duration::from_millis(85)) {
                self.after(Tick::Transition, 4);
            } else {
                self.stop_transition();
            }
            return;
        }
        let Some(screen) = self.screens.iter_mut().find(|s| s.m.id == m.frame.screen) else {
            self.stop_transition();
            return;
        };
        if !screen.window_effect(m.hwnd, m.path, m.travel, m.frame) {
            self.stop_transition();
            return;
        }
        self.minimized_frames.insert(m.hwnd, (m.owner, m.frame));
        m.started = Instant::now();
        m.handoff = Handoff::Travelling;
        m.guard = None;
        if self.run.hands_off {
            eprintln!("Dock {:?} minimise caption duration={}ms", m.path.effect, m.travel.time.as_millis());
        }
        self.after(Tick::Transition, 32);
    }

    /// Let Windows own actions it already animates. If it is not animating and
    /// the window has actually minimised, its last frame can travel to the dock.
    pub fn native_dock_feedback(&mut self, h: isize, minimise: bool) {
        if minimise && self.transition.as_ref().is_some_and(|m| m.hwnd == h && m.waiting_for_minimise()) {
            self.release_caption(h);
            return;
        }
        let look = &self.st.cfg.look;
        if self.transition.is_some() || !look.animate_windows(self.motion.reduced) || !self.visible || !self.st.owner.contains_key(&h) {
            return;
        }
        if minimise && look.independent_windows && look.windows != WindowMotion::Fade && !wins::native_minimise_animation() {
            self.native_minimise = Some((h, wins::pid(util::hwnd(h))));
            self.after(Tick::NativeMinimise, 1);
            return;
        }
        if !look.windows.curved() {
            return;
        }
        let Some(app) = self.st.owner.get(&h) else { return };
        let Some(w) = self.st.wins.iter().find(|w| w.hwnd == h) else { return };
        if let Some(s) = self.screen(w.monitor) {
            s.native_dock_light(app, self.st.cfg.bar.edge, minimise);
        }
    }

    pub fn after_native_minimise(&mut self) {
        let Some((h, owner)) = self.native_minimise.take() else { return };
        if self.transition.is_none() && self.st.cfg.look.independent_windows && owner != 0 && owner == wins::pid(util::hwnd(h)) && wins::minimized(h) {
            self.begin_transition(h, true, Origin::NativeTail);
        }
    }

    /// The list is refreshed asynchronously; a second click may precede that refresh.
    pub fn dock_toggle(&self, h: isize, active: bool) -> bool {
        match &self.transition {
            Some(m) if m.hwnd == h && m.valid() && !m.waiting_for_minimise() => !m.travel.minimise,
            _ => {
                let front = wins::root_owner(wins::foreground());
                let ours = self.screens.iter().any(|s| s.input == front);
                let focused = if front == 0 || ours { active } else { front == h };
                focused && !wins::minimized(h)
            }
        }
    }

    pub fn dock_window(&mut self, h: isize, minimise: bool) {
        if self.transition.as_ref().is_some_and(|m| m.hwnd != h || !m.valid() || !matches!(m.handoff, Handoff::Travelling)) {
            self.stop_transition();
        }
        if self.transition.as_ref().is_some_and(|m| m.travel.minimise == minimise) {
            return;
        }
        if !self.begin_transition(h, minimise, Origin::Dock) {
            if self.run.hands_off && (minimise || wins::minimized(h)) {
                eprintln!("Fallback minimise={minimise} hidden={}", wins::minimized(h));
            }
            self.stop_transition();
            if minimise {
                wins::minimize(h);
            } else {
                wins::activate(h);
            }
        }
    }

    fn begin_transition(&mut self, h: isize, minimise: bool, origin: Origin) -> bool {
        let observed = origin == Origin::NativeTail;
        let pressed = origin == Origin::Caption;
        let request = Instant::now();
        let look = &self.st.cfg.look;
        if !look.animate_windows(self.motion.reduced) || !self.visible {
            return false;
        }
        let hidden = wins::minimized(h);
        let owner = wins::pid(util::hwnd(h));
        if owner == 0 || (!hidden && (!minimise || observed)) || (hidden && minimise && self.transition.is_none() && !observed) {
            return false;
        }
        let Some(app) = self.st.owner.get(&h) else { return false };
        let remembered = self.minimized_frames.get(&h).filter(|(pid, _)| *pid == owner).map(|(_, f)| *f);
        // A reversal must not depend on a fresh thumbnail registration in the middle
        // of a state change. Its existing visual already has the right crop and size.
        let Some(frame) = self.transition.as_ref().map(|m| m.frame).or_else(|| wins::frame(h, self.link_host(), remembered)) else { return false };
        let Some(screen) = self.screens.iter_mut().find(|s| s.m.id == frame.screen) else { return false };
        if self.covered.contains(&frame.screen) {
            return false;
        }
        let (path, start) = if let Some(prev) = &self.transition {
            (prev.path, prev.travel.after(prev.started.elapsed()))
        } else {
            let Some(icon) = screen.dock_target(app, self.st.cfg.bar.edge) else { return false };
            let window = frame.bounds.offset(-screen.m.x as f32, -screen.m.y as f32);
            let path = Path { window, icon, edge: self.st.cfg.bar.edge, effect: look.windows };
            (path, if minimise { 0.0 } else { 1.0 })
        };
        let full = path.duration(look.speed);
        let travel = if observed { Travel::native_tail(full, path.effect) } else { Travel::new(start, minimise, full) };
        if travel.time < Duration::from_millis(16) {
            return false;
        }
        // Release any previous guard before arming a new one for the same window.
        if let Some(prev) = &mut self.transition {
            prev.guard = None;
        }
        let guard = if hidden && minimise {
            None // A reversal or an observed minimise never needs another window command.
        } else {
            let Some(g) = wins::TransitionGuard::acquire(h) else { return false };
            Some(g)
        };
        let ready = if pressed { screen.prepare_window_effect(h, path, frame) } else { screen.window_effect(h, path, travel, frame) };
        if !ready {
            return false;
        }
        let started = Instant::now();
        let handoff = if pressed { Handoff::Pressed } else { Handoff::Travelling };
        self.transition = Some(Transition { hwnd: h, owner, frame, path, travel, started, foreground: wins::foreground(), handoff, guard });
        if pressed {
            // A lost capture-end (window destroyed or hung) must not leave a guard.
            self.later(Tick::Transition, 2500);
            return true;
        }
        if origin == Origin::Dock && minimise && !hidden {
            self.minimized_frames.insert(h, (owner, frame));
            wins::minimize(h);
        }
        if self.run.hands_off {
            eprintln!(
                "Dock {:?} {} start={:.3} duration={}ms preparation={:?} observed={observed}",
                path.effect,
                if minimise { "minimise" } else { "restore" },
                travel.start,
                travel.time.as_millis(),
                started.duration_since(request)
            );
        }
        self.cancel(Tick::Transition);
        self.at(Tick::Transition, started + travel.time.min(Duration::from_millis(32)));
        true
    }

    /// The compositor runs the entire path. Only check for cancellation and hand the
    /// final frame back to the application, never paint or move the live window per tick.
    pub fn advance_transition(&mut self) {
        let Some(m) = &mut self.transition else { return };
        let now = Instant::now();
        if m.waiting_for_minimise() {
            self.check_caption();
            return;
        }
        let elapsed = now.saturating_duration_since(m.started);
        let end = m.started + m.travel.time;
        let hidden = wins::minimized(m.hwnd);
        let mut next = None;
        if m.valid() && self.visible && !self.covered.contains(&m.frame.screen) {
            if m.travel.minimise {
                if hidden {
                    m.guard = None;
                }
                if now < end && (hidden || m.guard.is_some() && elapsed < Duration::from_millis(85)) {
                    next = Some(end.min(now + Duration::from_millis(32)));
                }
            } else {
                match m.handoff {
                    Handoff::Travelling if hidden => {
                        let front = wins::foreground();
                        let expected = front == m.foreground || wins::root_owner(front) == wins::root_owner(m.foreground);
                        // Windows briefly reports no foreground while switching. A real
                        // switch to another program cancels the pending activation.
                        if expected || front == 0 || m.foreground == 0 || m.foreground == m.hwnd {
                            if front != 0 {
                                m.foreground = front;
                            }
                            if now >= end {
                                wins::activate(m.hwnd);
                                m.handoff = Handoff::Requested(now);
                                next = Some(now + Duration::from_millis(26));
                            } else {
                                next = Some(end.min(now + Duration::from_millis(32)));
                            }
                        }
                    }
                    Handoff::Requested(since) => {
                        if hidden {
                            if now.duration_since(since) < Duration::from_millis(155) {
                                next = Some(now + Duration::from_millis(12));
                            }
                        } else {
                            m.handoff = Handoff::Settling(Settling { visible: now, previous: None });
                            next = Some(now + Duration::from_millis(55));
                        }
                    }
                    Handoff::Settling(ref mut state) if !hidden => {
                        let front = wins::foreground();
                        if front == 0 || wins::root_owner(front) == wins::root_owner(m.hwnd) {
                            if !state.ready(now, wins::painted_bounds(m.hwnd)) {
                                next = Some(now + Duration::from_millis(16));
                            } else if self.screens.iter().find(|s| s.m.id == m.frame.screen).is_some_and(|s| s.dissolve_window_effect(DISSOLVE)) {
                                // Keep the guard until the composited fade finishes.
                                m.handoff = Handoff::Blending;
                                next = Some(now + DISSOLVE + Duration::from_millis(18));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(when) = next {
            self.at(Tick::Transition, when);
        } else {
            self.stop_transition();
        }
    }

    pub fn stop_transition(&mut self) {
        if let Some(m) = self.transition.take() {
            if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == m.frame.screen) {
                s.finish_window_effect();
            }
            self.cancel(Tick::Transition);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::rect;

    #[test]
    fn restore_waits_out_an_early_blank_paint_and_resizing() {
        let visible = Instant::now();
        let mut settle = Settling { visible, previous: None };
        let a = Some(rect(15.0, 22.0, 640.0, 370.0));
        let b = Some(rect(0.0, 0.0, 1920.0, 1050.0));
        let at = |ms| visible + Duration::from_millis(ms);
        assert!(!settle.ready(at(10), a));
        assert!(!settle.ready(at(70), a));
        assert!(!settle.ready(at(100), None));
        assert!(!settle.ready(at(117), a));
        assert!(!settle.ready(at(134), b));
        assert!(settle.ready(at(150), b));
    }

    #[test]
    fn continuously_repainting_windows_cannot_hold_the_picture_forever() {
        let visible = Instant::now();
        let mut settle = Settling { visible, previous: None };
        assert!(!settle.ready(visible + Settling::HOLD, None));
        assert!(settle.ready(visible + Settling::LIMIT, None));
    }
}
