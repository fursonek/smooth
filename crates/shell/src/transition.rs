//! Smooth initiates dock commands. For title bar clicks it only prepares the
//! picture on press and waits for Windows to confirm the actual minimisation.
use crate::app::{App, Tick};
use smooth_core::config::{MotionStyle, WindowMotion};
use smooth_core::window_motion::{Arrival, Dismiss, Path, Travel, Zoom};
use smooth_core::Rect;
use smooth_platform::{util, wins};
use std::time::{Duration, Instant};

const DISSOLVE: Duration = Duration::from_millis(84);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Dock,
    Caption,
    NativeTail,
    // A state change already confirmed by the application. Never send it back.
    Reported,
}

impl Origin {
    fn travel(self, start: f32, minimise: bool, full: Duration, effect: WindowMotion) -> Travel {
        match self {
            // By the time a bare WinEvent is delivered the source may already
            // be gone or visible. Never replay the entire window over it.
            Self::Reported if !minimise => {
                let mut travel = Travel::new(if effect == WindowMotion::Fade { 0.28 } else { 0.12 }, false, full);
                travel.time = full.mul_f32(0.55);
                travel
            }
            Self::Reported | Self::NativeTail => Travel::native_tail(full, effect),
            Self::Caption | Self::Dock => Travel::new(start, minimise, full),
        }
    }
}

const NATIVE_SETTLE: Duration = Duration::from_millis(190);

fn activation_delay(duration: Duration, isolate: bool) -> Duration {
    // With a separate desktop behind the picture, Windows can already
    // restore underneath the second half of the visible animation.
    if isolate {
        duration.saturating_sub(NATIVE_SETTLE).max(duration / 3)
    } else {
        duration
    }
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

/// Keep the first frame still until Windows confirms a close. Never
/// animate over a save prompt, a cancelled gesture, or a minimise.
pub struct Closing {
    hwnd: isize,
    owner: u32,
    screen: isize,
    motion: Dismiss,
    picture: smooth_compose::Layer,
    phase: ClosePhase,
}

enum ClosePhase {
    Pending { deadline: Instant, _guard: Option<wins::TransitionGuard> },
    Playing,
}

impl App {
    pub fn request_close(&mut self, h: isize) {
        self.prepare_close(h, false);
        wins::close(h);
    }

    pub fn prepare_close(&mut self, h: isize, pressed: bool) {
        if !self.visible
            || self.game
            || !self.st.cfg.look.animate_close(self.motion.reduced)
            || h != wins::foreground()
            || !self.st.owner.contains_key(&h)
            || wins::minimized(h)
            || self.transition.as_ref().is_some_and(|m| m.hwnd == h && m.travel.minimise)
            || self.closing.as_ref().is_some_and(|m| m.hwnd == h && matches!(m.phase, ClosePhase::Pending { .. }))
        {
            return;
        }
        self.stop_close();
        self.stop_transition();
        let owner = wins::pid(util::hwnd(h));
        let Some((monitor, frame, maximized)) = wins::close_bounds(h) else { return };
        let Some(screen) = self.screens.iter_mut().find(|s| s.m.id == monitor) else { return };
        let (x, y) = (screen.m.x as f32, screen.m.y as f32);
        let left = frame.x.max(x);
        let top = frame.y.max(y);
        let visible = smooth_core::rect(left, top, frame.right().min(x + screen.m.w as f32) - left, frame.bottom().min(y + screen.m.h as f32) - top);
        let bounds = visible.offset(-x, -y);
        if owner == 0 || self.covered.contains(&monitor) || visible.w < frame.w * 0.9 || visible.h < frame.h * 0.9 {
            return;
        }
        let Some(pixels) = wins::closing_pixels(h, owner, frame, visible) else { return };
        let Ok(picture) = screen.close_picture(bounds, maximized, pixels) else { return };
        let motion = Dismiss::new(bounds, self.st.cfg.look.close, self.st.cfg.look.speed);
        let phase = ClosePhase::Pending { _guard: wins::TransitionGuard::acquire(h), deadline: Instant::now() + Duration::from_millis(if pressed { 900 } else { 220 }) };
        self.closing = Some(Closing { hwnd: h, owner, screen: monitor, motion, picture, phase });
        if self.run.hands_off {
            eprintln!("Close prepared {:?}", motion.effect);
        }
        self.after(Tick::Closing, 10);
    }

    pub fn release_close(&mut self, h: isize) {
        if let Some(Closing { hwnd, phase: ClosePhase::Pending { deadline, .. }, .. }) = &mut self.closing {
            if h == *hwnd {
                *deadline = (*deadline).min(Instant::now() + Duration::from_millis(155));
                self.advance_close();
            }
        }
    }

    pub fn advance_close(&mut self) {
        let Some(m) = self.closing.as_mut() else { return };
        if let ClosePhase::Pending { ref mut deadline, .. } = m.phase {
            let gone = wins::disappeared(m.hwnd, m.owner);
            let cancel = wins::minimized(m.hwnd) || (!gone && wins::waiting_for_dialog(m.hwnd));
            if Instant::now() < *deadline && !cancel && !self.game && self.visible && !self.covered.contains(&m.screen) {
                if gone {
                    if let Some(s) = self.screens.iter().find(|s| s.m.id == m.screen) {
                        if s.play_close(&m.picture, m.motion).is_ok() {
                            if self.run.hands_off {
                                eprintln!("Close play {:?}", m.motion.effect);
                            }
                            m.phase = ClosePhase::Playing;
                            let finish = m.motion.time.as_millis() as u64 + 32;
                            self.later(Tick::Closing, finish);
                            return;
                        }
                    }
                } else {
                    // Focus often transfers a frame before the old HWND hides.
                    let front = wins::foreground();
                    if front != 0 && front != m.hwnd {
                        *deadline = (*deadline).min(Instant::now() + Duration::from_millis(48));
                    }
                    self.after(Tick::Closing, 8);
                    return;
                }
            }
        }
        self.stop_close();
    }

    pub fn stop_close(&mut self) {
        if let Some(m) = self.closing.take() {
            self.cancel(Tick::Closing);
            if self.run.hands_off && matches!(m.phase, ClosePhase::Pending { .. }) {
                eprintln!("Close cancelled");
            }
            if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == m.screen) {
                s.stop_close();
            }
        }
    }
}

/// Only a newly shown main window gets an entrance. Restores already have
/// a path of their own. Keep the shell out of the application's input path.
pub struct Opening {
    pub hwnd: isize,
    owner: u32,
    phase: OpenPhase,
}

fn can_arrive(age: Duration, was_active: bool, front: bool) -> bool {
    if was_active {
        front && age <= Duration::from_millis(1250)
    } else {
        age <= Duration::from_millis(165)
    }
}

enum OpenPhase {
    Waiting { shown: Instant, active: bool },
    Playing { screen: isize, bounds: Rect, end: Instant },
}

impl App {
    pub fn begin_opening(&mut self, h: isize, at: Instant) {
        if self.st.owner.contains_key(&h)
            || self.minimized_frames.contains_key(&h)
            || self.game
            || !self.visible
            || self.transition.is_some()
            || self.closing.is_some()
            || self.zoom.is_some()
            || self.screens.len() != 1
            || !util::win11()
            || !self.st.cfg.look.windows.curved()
            || !self.st.cfg.look.animate_windows(self.motion.reduced)
            || self.opening.as_ref().is_some_and(|m| m.hwnd == h || wins::foreground() != h)
        {
            return;
        }
        let owner = wins::pid(util::hwnd(h));
        if owner == 0 {
            return;
        }
        self.stop_opening();
        self.opening = Some(Opening { hwnd: h, owner, phase: OpenPhase::Waiting { shown: at, active: false } });
        self.advance_opening();
    }

    pub fn advance_opening(&mut self) {
        let Some(m) = self.opening.take() else { return };
        let h = m.hwnd;
        let now = Instant::now();
        let front = wins::foreground() == h;
        let valid = self.visible && !self.game && self.transition.is_none() && self.closing.is_none() && self.zoom.is_none() && wins::pid(util::hwnd(h)) == m.owner && !wins::minimized(h);
        let (started, active) = match m.phase {
            OpenPhase::Playing { screen, bounds, end } => {
                if valid && front && now < end && !self.covered.contains(&screen) && wins::close_bounds(h).is_some_and(|(id, r, _)| id == screen && r == bounds) {
                    self.opening = Some(m);
                    self.at(Tick::Opening, end.min(now + Duration::from_millis(28)));
                } else {
                    self.clear_zoom(screen);
                }
                return;
            }
            OpenPhase::Waiting { shown, active } => (shown, active),
        };
        // Activation needs to be prompt, but a focused window may still
        // need a few hundred milliseconds to submit its first paint.
        if !valid || !can_arrive(now.saturating_duration_since(started), active, front) {
            if self.run.hands_off {
                eprintln!("Open skipped valid={valid} front={front} activated={active} elapsed={:?}", started.elapsed());
            }
            return;
        }
        if !front || wins::painted_bounds(h).is_none() {
            self.opening = Some(Opening { phase: OpenPhase::Waiting { shown: started, active: front }, ..m });
            self.after(Tick::Opening, if started.elapsed() > Duration::from_millis(200) { 16 } else { 8 });
            return;
        }
        if !wins::can_present(h) {
            return;
        }
        let Some(frame) = wins::frame(h, self.link_host(), None) else { return };
        if self.covered.contains(&frame.screen) || frame.bounds.w < 280.0 || frame.bounds.h < 160.0 {
            return;
        }
        let Some(s) = self.screens.iter_mut().find(|s| s.m.id == frame.screen) else { return };
        let look = &self.st.cfg.look;
        let edge = self.st.cfg.bar.edge;
        let motion = Arrival::new(frame.bounds, frame.maximized, edge, look.speed, look.style);
        if s.arrive(h, frame, motion, edge) {
            if self.run.hands_off {
                eprintln!("Open live after={}ms duration={}ms", started.elapsed().as_millis(), motion.time.as_millis());
            }
            let phase = OpenPhase::Playing { screen: frame.screen, bounds: frame.bounds, end: Instant::now() + motion.time };
            self.opening = Some(Opening { phase, ..m });
            self.after(Tick::Opening, 28);
        }
    }

    pub fn stop_opening(&mut self) {
        if let Some(m) = self.opening.take() {
            self.cancel(Tick::Opening);
            if let OpenPhase::Playing { screen, .. } = m.phase {
                self.clear_zoom(screen);
            }
        }
    }
}

pub struct ZoomMotion {
    pub change: wins::ZoomChange,
    phase: ZoomPhase,
}

enum ZoomPhase {
    Waiting(Option<crate::overlay::ZoomPlane>),
    Playing,
}

impl App {
    fn can_zoom(&self, change: wins::ZoomChange) -> bool {
        self.transition.is_none()
            && self.visible
            && !self.game
            && self.st.owner.contains_key(&change.window)
            && self.st.cfg.look.animate_windows(self.motion.reduced)
            && !self.covered.contains(&change.screen)
            && change.window == wins::foreground()
            && change.started.elapsed() <= Duration::from_millis(110)
    }

    pub fn begin_zoom(&mut self, change: wins::ZoomChange) {
        self.stop_zoom();
        if !self.can_zoom(change) {
            return;
        }
        // Prepare the desktop while Windows is still calculating the new
        // bounds. Attach the app only after validating the new placement.
        let look = &self.st.cfg.look;
        let plane = if look.style == MotionStyle::Springy && look.windows.curved() && self.screens.len() == 1 && util::win11() { self.screens[0].prepare_zoom(change.window) } else { None };
        self.zoom = Some(ZoomMotion { change, phase: ZoomPhase::Waiting(plane) });
        let ready = change.started + Duration::from_millis(28);
        if Instant::now() >= ready {
            self.advance_zoom();
        } else {
            self.at(Tick::Zoom, ready);
        }
    }

    pub fn advance_zoom(&mut self) {
        let Some(z) = self.zoom.take() else { return };
        let change = z.change;
        let ZoomPhase::Waiting(plane) = z.phase else {
            self.clear_zoom(change.screen);
            return;
        };
        let look = &self.st.cfg.look;
        let h = change.window;
        if !self.can_zoom(change) {
            return;
        }
        let Some(to) = wins::zoom_target(change) else { return };
        let springy = look.style == MotionStyle::Springy && look.windows.curved();
        let prepared = plane.and_then(|plane| {
            let frame = wins::frame(h, self.link_host(), None)?;
            (frame.screen == change.screen && frame.bounds == to && frame.maximized == change.expanding).then_some((plane, frame.crop))
        });
        let Some(s) = self.screens.iter_mut().find(|s| s.m.id == change.screen) else { return };
        let local = |r: Rect| r.offset(-s.m.x as f32, -s.m.y as f32);
        let Some(zoom) = Zoom::new(local(change.from), local(to), change.expanding, look.speed, springy) else {
            return;
        };
        if !s.zoom_window(prepared, zoom, change.started.elapsed()) {
            return;
        }
        if self.run.hands_off {
            eprintln!("Zoom unfold={} expanding={} start={}ms duration={}ms", s.unfolding(), change.expanding, change.started.elapsed().as_millis(), zoom.time.as_millis());
        }
        self.zoom = Some(ZoomMotion { change, phase: ZoomPhase::Playing });
        self.at(Tick::Zoom, change.started + zoom.time + Duration::from_millis(40));
    }

    pub fn stop_zoom(&mut self) {
        self.stop_opening();
        if let Some(z) = self.zoom.take() {
            self.cancel(Tick::Zoom);
            if matches!(z.phase, ZoomPhase::Playing) {
                self.clear_zoom(z.change.screen);
            }
        }
    }

    fn clear_zoom(&mut self, screen: isize) {
        if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == screen) {
            s.stop_zoom();
        }
    }
}

pub struct NativeMinimise {
    hwnd: isize,
    owner: u32,
    tail: bool,
}

pub struct Transition {
    hwnd: isize,
    owner: u32,
    frame: wins::WindowFrame,
    path: Path,
    travel: Travel,
    impact: Option<Duration>,
    started: Instant,
    // A restore must never take the keyboard after the user has already switched away.
    foreground: isize,
    handoff: Handoff,
    guard: Option<wins::TransitionGuard>,
    isolate: bool,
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
    /// The press prepares a picture behind the app and scopes the DWM guard to this
    /// window. Windows owns the click, including any cancellation by the app.
    pub fn caption_minimise(&mut self, h: isize, down: bool) {
        if !down {
            self.release_caption(h);
            return;
        }
        // A custom title bar may generate both mouse and capture notices.
        if self.transition.as_ref().is_some_and(|m| m.hwnd == h && m.waiting_for_minimise()) {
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
    /// of truth. Cancellation drops the picture behind the live window.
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
        // The task list may have moved between mouse down and release.
        if let Some(icon) = self.st.owner.get(&m.hwnd).and_then(|app| screen.dock_target(app, self.st.cfg.bar.edge)) {
            m.path.icon = icon;
        }
        if !screen.window_effect(m.hwnd, m.path, m.travel, m.frame, m.isolate) {
            self.stop_transition();
            return;
        }
        self.minimized_frames.insert(m.hwnd, (m.owner, m.frame));
        m.started = Instant::now();
        m.handoff = Handoff::Travelling;
        m.guard = None;
        if self.run.hands_off {
            eprintln!("Dock {:?} minimise caption duration={}ms target_x={}", m.path.effect, m.travel.time.as_millis(), m.path.icon.cx());
        }
        self.after(Tick::Transition, 32);
    }

    /// Let Windows own actions it already animates. If it is not animating and
    /// the window has actually minimised, its last frame can travel to the dock.
    pub fn native_dock_feedback(&mut self, h: isize, minimise: bool) {
        if self.opening.as_ref().is_some_and(|m| m.hwnd == h) {
            self.stop_opening();
        }
        if self.zoom.as_ref().is_some_and(|z| z.change.window == h || minimise) {
            self.stop_zoom();
        }
        if minimise && self.transition.as_ref().is_some_and(|m| m.hwnd == h && m.waiting_for_minimise()) {
            self.release_caption(h);
            return;
        }
        let look = &self.st.cfg.look;
        if self.transition.is_some() || !look.animate_windows(self.motion.reduced) || !self.visible || !self.st.owner.contains_key(&h) {
            return;
        }
        // Custom chrome can skip capture entirely. The state notification
        // also covers keyboard commands and activation from the tray.
        if wins::compact_frame(h) && !self.game && self.closing.is_none() {
            if minimise && !wins::minimized(h) {
                self.caption_minimise(h, true);
                self.release_caption(h);
                if self.transition.is_some() {
                    return;
                }
            } else if self.begin_transition(h, minimise, Origin::Reported) {
                return;
            }
        }
        let look = &self.st.cfg.look;
        if minimise && look.windows != WindowMotion::Fade {
            let tail = look.independent_windows && !wins::native_minimise_animation();
            if tail || look.dock_ripple {
                // Keyboard and app-initiated commands have no caption press.
                // Respect native motion, then check for a real landing.
                self.native_minimise = Some(NativeMinimise { hwnd: h, owner: wins::pid(util::hwnd(h)), tail });
                self.later(Tick::NativeMinimise, if tail { 1 } else { 140 });
            }
            if tail {
                return;
            }
        }
        if !self.st.cfg.look.windows.curved() {
            return;
        }
        let Some(app) = self.st.owner.get(&h) else { return };
        let Some(w) = self.st.wins.iter().find(|w| w.hwnd == h) else { return };
        if let Some(s) = self.screen(w.monitor) {
            if self.run.hands_off && minimise {
                if let Some(target) = s.dock_target(app, self.st.cfg.bar.edge) {
                    eprintln!("Dock native minimise feedback target_x={}", target.cx());
                }
            }
            s.native_dock_light(app, self.st.cfg.bar.edge, minimise);
        }
    }

    pub fn after_native_minimise(&mut self) {
        let Some(NativeMinimise { hwnd: h, owner, tail }) = self.native_minimise.take() else { return };
        if self.transition.is_some() || !self.visible || owner == 0 || owner != wins::pid(util::hwnd(h)) || !wins::minimized(h) || !self.st.cfg.look.animate_windows(self.motion.reduced) {
            return;
        }
        if tail && self.st.cfg.look.independent_windows && self.begin_transition(h, true, Origin::NativeTail) {
            return;
        }
        let Some(app) = self.st.owner.get(&h) else { return };
        let Some(w) = self.st.wins.iter().find(|w| w.hwnd == h) else { return };
        if let Some(s) = self.screen(w.monitor).filter(|_| !self.covered.contains(&w.monitor)) {
            s.dock_impact(app, self.st.cfg.bar.edge, &self.st.cfg.look);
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
        self.stop_zoom();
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
        let reported = origin == Origin::Reported;
        let observed = reported || origin == Origin::NativeTail;
        let pressed = origin == Origin::Caption;
        let request = Instant::now();
        let look = &self.st.cfg.look;
        if !look.animate_windows(self.motion.reduced) || !self.visible {
            return false;
        }
        let hidden = wins::minimized(h);
        let owner = wins::pid(util::hwnd(h));
        if owner == 0 {
            return false;
        }
        if reported {
            if hidden != minimise || (!minimise && wins::foreground() != h) {
                return false;
            }
        } else if (!hidden && (!minimise || observed)) || (hidden && minimise && self.transition.is_none() && !observed) {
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
        let travel = origin.travel(start, minimise, full, path.effect);
        if travel.time < Duration::from_millis(16) {
            return false;
        }
        // Release any previous guard before arming a new one for the same window.
        if let Some(prev) = &mut self.transition {
            prev.guard = None;
        }
        let (guard, isolate) = if reported {
            (None, true)
        } else if hidden && minimise {
            (None, self.transition.as_ref().is_some_and(|m| m.isolate))
        } else if let Some(g) = wins::TransitionGuard::acquire(h) {
            (Some(g), false)
        } else if wins::compact_frame(h) {
            // A custom frame may manage its own transitions despite sharing a
            // live thumbnail. Leave the source alone and animate on our plane.
            (None, true)
        } else {
            return false;
        };
        let ready = if pressed { screen.prepare_window_effect(h, path, frame, isolate) } else { screen.window_effect(h, path, travel, frame, isolate) };
        if !ready {
            return false;
        }
        let started = Instant::now();
        let handoff = if pressed {
            Handoff::Pressed
        } else if reported && !minimise {
            Handoff::Settling(Settling { visible: started, previous: None })
        } else {
            Handoff::Travelling
        };
        let impact = travel.impact(path.effect);
        self.transition = Some(Transition { hwnd: h, owner, frame, path, travel, impact, started, foreground: wins::foreground(), handoff, guard, isolate });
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
                "Dock {:?} {} start={:.3} duration={}ms preparation={:?} observed={observed} target_x={}",
                path.effect,
                if minimise { "minimise" } else { "restore" },
                travel.start,
                travel.time.as_millis(),
                started.duration_since(request),
                path.icon.cx()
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
                if now < end && (hidden || (m.guard.is_some() || m.isolate) && elapsed < Duration::from_millis(85)) {
                    next = Some(end.min(now + Duration::from_millis(32)));
                }
                // An interrupted or failed minimise must never shake the dock.
                if let Some(impact) = m.impact.filter(|_| hidden) {
                    if elapsed >= impact {
                        m.impact = None;
                        if let (Some(screen), Some(app)) = (self.screens.iter().find(|s| s.m.id == m.frame.screen), self.st.owner.get(&m.hwnd)) {
                            screen.dock_impact(app, m.path.edge, &self.st.cfg.look);
                        }
                    } else {
                        next = Some((m.started + impact).min(next.unwrap_or(end)));
                    }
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
                            let activate_at = m.started + activation_delay(m.travel.time, m.isolate);
                            if now >= activate_at {
                                wins::activate(m.hwnd);
                                m.handoff = Handoff::Requested(now);
                                next = Some(now + Duration::from_millis(26));
                            } else {
                                next = Some(activate_at.min(now + Duration::from_millis(32)));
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
                            let ready = state.ready(now, wins::painted_bounds(m.hwnd));
                            if !ready || (m.isolate && (now < end || now.duration_since(state.visible) < NATIVE_SETTLE)) {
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
        self.stop_zoom();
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
    fn late_notifications_do_not_replay_the_missing_or_restored_window() {
        let time = Duration::from_millis(328);
        let effect = WindowMotion::Sweep;
        let down = Origin::Reported.travel(0.0, true, time, effect);
        let up = Origin::Reported.travel(1.0, false, time, effect);
        assert!(down.start > 0.5 && down.minimise && down.time < time);
        assert!(up.start < 0.2 && !up.minimise && up.time < time);
        assert_eq!(down.at(1.0), 1.0);
        assert_eq!(up.at(1.0), 0.0);
        // Travel scales the duration with a floating-point distance.
        assert!(Origin::Caption.travel(0.0, true, time, effect).time.abs_diff(time) < Duration::from_micros(1));
        assert!(Origin::Dock.travel(1.0, false, time, effect).time.abs_diff(time) < Duration::from_micros(1));
    }

    #[test]
    fn only_isolated_windows_restore_under_the_animation() {
        let ms = Duration::from_millis;
        assert_eq!(activation_delay(ms(328), false), ms(328));
        assert_eq!(activation_delay(ms(328), true), ms(138));
        assert_eq!(activation_delay(ms(90), true), ms(30));
    }

    #[test]
    fn slow_paint_only_gets_extra_time_while_focus_is_held() {
        let ms = Duration::from_millis;
        assert!(can_arrive(ms(50), false, false));
        assert!(can_arrive(ms(72), false, true));
        assert!(!can_arrive(ms(185), false, true));
        assert!(can_arrive(ms(185), true, true));
        assert!(!can_arrive(ms(90), true, false));
        assert!(can_arrive(ms(750), true, true));
        assert!(!can_arrive(ms(1260), true, true));
    }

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
