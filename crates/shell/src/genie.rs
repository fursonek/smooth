//! Orchestrates 1:1 macOS / Cove Genie, Scale, and Suck animations for window minimize,
//! unminimize/restore, external titlebar `—` minimize, and new-window open.

use crate::app::{App, Tick};
use crate::jobs::{Link, Msg};
use smooth_compose::genie::{GenieFrameImage, GenieOverlay, GenieSpec};
use smooth_core::config::{Edge, MotionSpeed, WindowEffect};
use smooth_motion::genie::{resolve_duration_ms, DockEdge, MinimizeEffect, RectF};
use smooth_platform::genie_win::{self, CapturedWindow};
use smooth_platform::util::{self, hwnd};
use smooth_platform::wins;
use std::collections::HashMap;
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_CACHED_SNAPSHOTS: usize = 16;
const OPEN_RETRY_DELAY_MS: u64 = 45;
const OPEN_MAX_RETRIES: u8 = 6;
const OPEN_MIN_W: i32 = 160;
const OPEN_MIN_H: i32 = 100;
const SNAP_IDLE_MS: u64 = 250;

struct CachedSnap {
    w: u32,
    h: u32,
    bgra: Arc<Vec<u8>>,
    rect: [i32; 4],
    corner_radius: f32,
    touched: Instant,
}

impl CachedSnap {
    fn from_captured(cap: CapturedWindow, touched: Instant) -> Self {
        Self { w: cap.w, h: cap.h, bgra: Arc::new(cap.bgra), rect: cap.rect, corner_radius: cap.corner_radius, touched }
    }

    fn frame(&self) -> GenieFrameImage {
        GenieFrameImage { w: self.w, h: self.h, bgra: Arc::clone(&self.bgra) }
    }
}

struct PendingOpen {
    retries: u8,
    first_seen: Instant,
}

#[derive(Default)]
pub struct GenieController {
    overlay: GenieOverlay,
    cache: HashMap<isize, CachedSnap>,
    last_rects: HashMap<isize, [i32; 4]>,
    in_flight: HashMap<isize, Instant>,
    pending_open: HashMap<isize, PendingOpen>,
    pub seeded: bool,
    suppressed_anim: bool,
    snap_tx: Option<Sender<isize>>,
    popup_closed_at: Option<Instant>,
}

impl GenieController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn note_popup_closed(&mut self) {
        self.popup_closed_at = Some(Instant::now());
    }

    fn popup_recently_closed(&self, now: Instant) -> bool {
        self.popup_closed_at.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(180))
    }

    fn is_in_flight(&mut self, h: isize, now: Instant) -> bool {
        self.in_flight.retain(|_, until| *until > now);
        self.in_flight.contains_key(&h)
    }

    fn mark_in_flight(&mut self, h: isize, dur_ms: f64, now: Instant) {
        let ttl = Duration::from_millis((dur_ms as u64).saturating_add(350));
        self.in_flight.insert(h, now + ttl);
    }

    /// Cached snapshot whose bounds still match the window's current visible bounds.
    fn cached_matching_rect(&self, h: isize) -> Option<(GenieFrameImage, [i32; 4], f32)> {
        let c = self.cache.get(&h)?;
        let rect = genie_win::window_rect(h)?;
        (rect == c.rect).then(|| (c.frame(), c.rect, c.corner_radius))
    }

    /// Is the picture kept of this window still what is on screen? Nothing was typed or moved since it was taken,
    /// or it is a moment old, and the window has not moved.
    fn fresh(&self, h: isize, now: Instant) -> Option<(GenieFrameImage, [i32; 4], f32)> {
        let c = self.cache.get(&h)?;
        let age = now.saturating_duration_since(c.touched).as_millis() as u64;
        let rect = genie_win::window_rect(h)?;
        (rect == c.rect && (age < 300 || genie_win::idle_ms() >= age)).then(|| (c.frame(), c.rect, c.corner_radius))
    }

    fn cached_any(&self, h: isize) -> Option<(GenieFrameImage, [i32; 4], f32)> {
        self.cache.get(&h).map(|c| (c.frame(), c.rect, c.corner_radius))
    }

    fn store_cache(&mut self, h: isize, cap: CapturedWindow, now: Instant) {
        if genie_win::is_mostly_blank_body(&cap.bgra, cap.w, cap.h) {
            return;
        }
        self.last_rects.insert(h, cap.rect);
        self.cache.insert(h, CachedSnap::from_captured(cap, now));
        while self.cache.len() > MAX_CACHED_SNAPSHOTS {
            if let Some(oldest) = self.cache.iter().min_by_key(|(_, v)| v.touched).map(|(&k, _)| k) {
                self.cache.remove(&oldest);
            } else {
                break;
            }
        }
    }

    fn store_frame(&mut self, h: isize, img: GenieFrameImage, rect: [i32; 4], corner_radius: f32, now: Instant) {
        self.last_rects.insert(h, rect);
        self.cache.insert(h, CachedSnap { w: img.w, h: img.h, bgra: img.bgra, rect, corner_radius, touched: now });
        while self.cache.len() > MAX_CACHED_SNAPSHOTS {
            if let Some(oldest) = self.cache.iter().min_by_key(|(_, v)| v.touched).map(|(&k, _)| k) {
                self.cache.remove(&oldest);
            } else {
                break;
            }
        }
    }

    fn request_async_snapshot(&mut self, link: &Link, h: isize) {
        if h == 0 {
            return;
        }
        let tx = self.snap_tx.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel::<isize>();
            let link = link.clone();
            util::thread("genie-snap", move || {
                while let Ok(mut target) = rx.recv() {
                    // Coalesce bursty focus switches to the latest window only.
                    while let Ok(newer) = rx.try_recv() {
                        target = newer;
                    }
                    if let Some(cap) = genie_win::capture_window(target) {
                        link.send(Msg::GenieSnapshot(target, cap));
                    }
                }
            });
            tx
        });
        let _ = tx.send(h);
    }
}

pub fn config_effect(e: WindowEffect) -> Option<MinimizeEffect> {
    match e {
        WindowEffect::Genie => Some(MinimizeEffect::Genie),
        WindowEffect::Scale => Some(MinimizeEffect::Scale),
        WindowEffect::Suck => Some(MinimizeEffect::Suck),
        WindowEffect::Off => None,
    }
}

pub fn config_edge(e: Edge) -> DockEdge {
    match e {
        Edge::Top => DockEdge::Top,
        Edge::Bottom => DockEdge::Bottom,
        Edge::Left => DockEdge::Left,
        Edge::Right => DockEdge::Right,
    }
}

/// Exact 1:1 Cove duration at `MotionSpeed::Normal` (500ms Genie, 200ms Scale, 400ms Suck,
/// plus 10x Shift and 2x Ctrl slow-mo), scaled gently only if user chose Relaxed or Snappy.
pub fn resolve_genie_duration_ms(effect: MinimizeEffect, speed: MotionSpeed, mods: (bool, bool, bool, bool)) -> f64 {
    let base = resolve_duration_ms(effect, mods.0, mods.1, mods.2, mods.3);
    let k = match speed {
        MotionSpeed::Relaxed => 1.35,
        MotionSpeed::Normal => 1.0,
        MotionSpeed::Snappy => 0.72,
    };
    base * k
}

pub fn rect_i32_to_f(r: [i32; 4]) -> RectF {
    RectF::new(r[0] as f64, r[1] as f64, (r[2] - r[0]).max(1) as f64, (r[3] - r[1]).max(1) as f64)
}

pub fn rect_i16_to_f(r: [i16; 4]) -> RectF {
    RectF::new(r[0] as f64, r[1] as f64, (r[2] as i32 - r[0] as i32).max(1) as f64, (r[3] as i32 - r[1] as i32).max(1) as f64)
}

fn fallback_icon_rect(canvas: RectF, edge: DockEdge) -> RectF {
    let sz = 48.0;
    match edge {
        DockEdge::Bottom => RectF::new(canvas.x + (canvas.w - sz) * 0.5, canvas.y + canvas.h - sz - 10.0, sz, sz),
        DockEdge::Top => RectF::new(canvas.x + (canvas.w - sz) * 0.5, canvas.y + 10.0, sz, sz),
        DockEdge::Left => RectF::new(canvas.x + 10.0, canvas.y + (canvas.h - sz) * 0.5, sz, sz),
        DockEdge::Right => RectF::new(canvas.x + canvas.w - sz - 10.0, canvas.y + (canvas.h - sz) * 0.5, sz, sz),
    }
}

impl App {
    pub fn genie_active(&self) -> bool {
        self.st.moves() && self.st.cfg.look.window_effect != WindowEffect::Off && !self.game && !self.run.hands_off
    }

    /// Keeps Windows's built-in minimize zoom (`ANIMATIONINFO.iMinAnimate`) suppressed while
    /// Smooth's Genie effect is active so external titlebar `—` clicks never double-animate.
    pub fn genie_sync_system(&mut self) {
        let want = self.genie_active() && !self.run.trial;
        if want != self.genie.suppressed_anim {
            genie_win::suppress_system_min_animate(want);
            self.genie.suppressed_anim = want;
        }
    }

    /// Build the GPU side ahead of time, on the main screen, so that the first animation is as smooth as any.
    pub fn genie_warm(&mut self) {
        if !self.genie_active() {
            return;
        }
        if let Some(s) = self.screens.iter().find(|s| s.m.primary).or_else(|| self.screens.first()) {
            self.genie.overlay.warm(RectF::new(s.m.x as f64, s.m.y as f64, s.m.w as f64, s.m.h as f64));
        }
    }

    pub fn genie_shutdown(&mut self) {
        self.genie.overlay.shutdown();
        genie_win::restore_all_hidden();
        if self.genie.suppressed_anim {
            genie_win::restore_system_min_animate();
            self.genie.suppressed_anim = false;
        }
    }

    pub fn genie_store_snapshot(&mut self, h: isize, cap: CapturedWindow) {
        if wins::exists(h) {
            self.genie.store_cache(h, cap, Instant::now());
        }
    }

    pub fn genie_schedule_snapshot(&mut self) {
        if self.genie_active() {
            self.later(Tick::GenieSnap, SNAP_IDLE_MS);
        }
    }

    pub fn genie_on_snap_tick(&mut self) {
        if !self.genie_active() {
            return;
        }
        // Keep the picture of the window in front fresh, so that a minimize that starts in the window itself
        // (its own button) still shows what was on screen a moment ago.
        let now = Instant::now();
        self.genie.in_flight.retain(|_, until| *until > now);
        if !self.genie.in_flight.is_empty() {
            self.after(Tick::GenieSnap, SNAP_IDLE_MS);
            return;
        }
        if self.shown.panel.is_some() || self.shown.menu.is_some() || self.shown.tip.is_some() || self.hover.is_some() {
            self.after(Tick::GenieSnap, SNAP_IDLE_MS);
            return;
        }
        let idle = genie_win::idle_ms();
        self.after(Tick::GenieSnap, if idle > 2000 { 1000 } else { SNAP_IDLE_MS });
        let h = wins::foreground();
        if h == 0 || self.is_own_window(h) || wins::minimized(h) || wins::fullscreen(h).is_some() {
            return;
        }
        if !self.st.wins.iter().any(|w| w.hwnd == h) {
            return;
        }
        // Nothing changes on a window nobody touches, once it has a picture.
        if genie_win::idle_ms() > 2000 && self.genie.cache.contains_key(&h) {
            return;
        }
        self.genie.request_async_snapshot(&self.link, h);
    }

    fn is_own_window(&self, h: isize) -> bool {
        wins::pid(hwnd(h)) == std::process::id()
    }

    /// Resolves `(monitor_canvas, dock_icon_rect)` for window `h`.
    fn genie_geometry(&self, h: isize, src_rect: [i32; 4]) -> (RectF, RectF) {
        let mon_id = self.st.wins.iter().find(|w| w.hwnd == h).map(|w| w.monitor).unwrap_or_else(|| wins::monitor_of(h));
        let bar_mon = if self.st.cfg.bar.all_screens { mon_id } else { self.st.main };
        let screen = self.screens.iter().find(|s| s.m.id == bar_mon).or_else(|| self.screens.iter().find(|s| s.m.id == mon_id)).or_else(|| self.screens.first());
        let canvas = screen.map(|s| RectF::new(s.m.x as f64, s.m.y as f64, s.m.w as f64, s.m.h as f64)).unwrap_or_else(|| {
            let cx = (src_rect[0] + src_rect[2]) / 2;
            let cy = (src_rect[1] + src_rect[3]) / 2;
            let m = util::monitors().into_iter().find(|m| cx >= m.x && cx < m.x + m.w && cy >= m.y && cy < m.y + m.h).or_else(|| util::monitors().into_iter().next());
            m.map(|m| RectF::new(m.x as f64, m.y as f64, m.w as f64, m.h as f64)).unwrap_or(RectF::new(0.0, 0.0, 1920.0, 1080.0))
        });
        let edge = config_edge(self.st.cfg.bar.edge);
        let icon = self.st.owner.get(&h).and_then(|owner_id| {
            let key = self.st.icon_of(owner_id, h);
            let s = screen?;
            s.icon(&key).or_else(|| s.icon(owner_id)).map(rect_i16_to_f)
        });
        let dst = icon.unwrap_or_else(|| fallback_icon_rect(canvas, edge));
        (canvas, dst)
    }

    /// Flow A: Minimize initiated from Smooth (dock click, preview menu, Win+Down).
    /// Captures live pixels, commits Frame 0 to DWM, and minimizes real window inside `on_first_frame` (0ms flash).
    pub fn genie_minimize(&mut self, h: isize) {
        let Some(effect) = config_effect(self.st.cfg.look.window_effect) else {
            wins::minimize(h);
            return;
        };
        let now = Instant::now();
        if !self.genie_active() || self.is_own_window(h) || wins::minimized(h) || wins::fullscreen(h).is_some() || self.genie.is_in_flight(h, now) {
            wins::minimize(h);
            return;
        }
        // When a Smooth preview/menu/tooltip is visible or was just closed (not yet repainted away),
        // prefer our clean pre-hover cached snapshot so Smooth's popup is never baked into the window.
        let popup_closing = self.shown.panel.is_some() || self.shown.menu.is_some() || self.shown.tip.is_some() || self.genie.popup_recently_closed(now);
        let live_valid = || {
            genie_win::capture_window(h).filter(|c| !genie_win::is_mostly_blank_body(&c.bgra, c.w, c.h)).map(|c| (GenieFrameImage { w: c.w, h: c.h, bgra: Arc::new(c.bgra) }, c.rect, c.corner_radius))
        };
        let picked = if popup_closing {
            self.genie.cached_matching_rect(h).or_else(live_valid).or_else(|| self.genie.cached_any(h))
        } else {
            self.genie.fresh(h, now).or_else(live_valid).or_else(|| self.genie.cached_any(h))
        };
        let Some((img, rect, corner_radius)) = picked else {
            wins::minimize(h);
            return;
        };
        self.genie.store_frame(h, GenieFrameImage { w: img.w, h: img.h, bgra: Arc::clone(&img.bgra) }, rect, corner_radius, now);
        let dur_ms = resolve_genie_duration_ms(effect, self.st.cfg.look.speed, genie_win::modifier_keys());
        self.genie.mark_in_flight(h, dur_ms, now);

        let (canvas, dst_rect) = self.genie_geometry(h, rect);
        let edge = config_edge(self.st.cfg.bar.edge);
        self.genie.overlay.play(GenieSpec {
            image: img,
            src_rect: rect_i32_to_f(rect),
            dst_rect,
            canvas_rect: canvas,
            edge,
            effect,
            minimizing: true,
            fade_out_at_end: false,
            duration_ms: dur_ms,
            initial_elapsed_ms: 0.0,
            corner_radius,
            wait_until_hidden: Some(Box::new(move || wins::minimized(h))),
            wait_until_visible: None,
            on_first_frame: Some(Box::new(move || {
                genie_win::set_dwm_transitions_disabled(h, true);
                wins::minimize(h);
            })),
            on_complete: Some(Box::new(move || {
                genie_win::set_dwm_transitions_disabled(h, false);
            })),
        });
    }

    /// Flow B: External minimize triggered from a window's own `—` titlebar button, `Win+M`, or `Win+D`.
    pub fn genie_on_minimize_start(&mut self, h: isize) {
        let Some(effect) = config_effect(self.st.cfg.look.window_effect) else {
            return;
        };
        let now = Instant::now();
        if !self.genie_active() || h == 0 || self.is_own_window(h) || self.genie.is_in_flight(h, now) || wins::fullscreen(h).is_some() {
            return;
        }
        // Only animate real taskbar-managed windows (ignore helper/tool/popups).
        if !self.st.wins.iter().any(|w| w.hwnd == h) && !self.genie.cache.contains_key(&h) {
            return;
        }

        // Because Windows hides the window immediately (iMinAnimate=0) before EVENT_SYSTEM_MINIMIZESTART
        // reaches Smooth, prefer the clean pre-minimize cache so BitBlt never captures what sits behind it.
        let picked = self.genie.cached_any(h).or_else(|| {
            (!wins::minimized(h))
                .then(|| genie_win::capture_window(h))
                .flatten()
                .filter(|c| !genie_win::is_mostly_blank_body(&c.bgra, c.w, c.h))
                .map(|c| (GenieFrameImage { w: c.w, h: c.h, bgra: Arc::new(c.bgra) }, c.rect, c.corner_radius))
        });
        let Some((img, rect, corner_radius)) = picked else { return };
        self.genie.store_frame(h, GenieFrameImage { w: img.w, h: img.h, bgra: Arc::clone(&img.bgra) }, rect, corner_radius, now);

        let dur_ms = resolve_genie_duration_ms(effect, self.st.cfg.look.speed, genie_win::modifier_keys());
        self.genie.mark_in_flight(h, dur_ms, now);
        let (canvas, dst_rect) = self.genie_geometry(h, rect);
        let edge = config_edge(self.st.cfg.bar.edge);

        self.genie.overlay.play(GenieSpec {
            image: img,
            src_rect: rect_i32_to_f(rect),
            dst_rect,
            canvas_rect: canvas,
            edge,
            effect,
            minimizing: true,
            fade_out_at_end: false,
            duration_ms: dur_ms,
            initial_elapsed_ms: 18.0,
            corner_radius,
            wait_until_hidden: None,
            wait_until_visible: None,
            on_first_frame: None,
            on_complete: None,
        });
    }

    /// Flow C: Activate/restore initiated from Smooth (dock click, preview, Alt+Tab, wheel).
    /// When the target window is minimized, plays 1:1 Reverse Genie from the dock icon and restores
    /// the real window inside `on_complete` while the overlay holds the settled frame until painted (0ms blink).
    pub fn genie_activate(&mut self, h: isize) {
        let Some(effect) = config_effect(self.st.cfg.look.window_effect) else {
            wins::activate(h);
            return;
        };
        let now = Instant::now();
        if !self.genie_active() || !wins::minimized(h) || self.is_own_window(h) || self.genie.is_in_flight(h, now) {
            wins::activate(h);
            return;
        }

        let restore_rect = genie_win::window_rect(h).or_else(|| self.genie.last_rects.get(&h).copied()).or_else(|| self.genie.cache.get(&h).map(|c| c.rect));
        let Some(restore_rect) = restore_rect else {
            wins::activate(h);
            return;
        };

        // Without a real picture of it there is nothing to unfold: it just comes back, as it is.
        let Some((img, _, corner_radius)) = self.genie.cached_any(h) else {
            wins::activate(h);
            return;
        };

        let dur_ms = resolve_genie_duration_ms(effect, self.st.cfg.look.speed, genie_win::modifier_keys());
        self.genie.mark_in_flight(h, dur_ms, now);

        let (canvas, dst_rect) = self.genie_geometry(h, restore_rect);
        let edge = config_edge(self.st.cfg.bar.edge);
        self.genie.overlay.play(GenieSpec {
            image: img,
            src_rect: rect_i32_to_f(restore_rect),
            dst_rect,
            canvas_rect: canvas,
            edge,
            effect,
            minimizing: false,
            fade_out_at_end: false,
            duration_ms: dur_ms,
            initial_elapsed_ms: 0.0,
            corner_radius,
            wait_until_hidden: None,
            wait_until_visible: Some(Box::new(move || !wins::minimized(h))),
            on_first_frame: None,
            on_complete: Some(Box::new(move || {
                genie_win::set_dwm_transitions_disabled(h, true);
                wins::activate(h);
                util::thread("genie-restore-dwm", move || {
                    std::thread::sleep(Duration::from_millis(260));
                    genie_win::set_dwm_transitions_disabled(h, false);
                });
            })),
        });
    }

    /// Flow D: External unminimize (already restored visibly by Windows / another app).
    /// Avoid fighting Windows with `SetWindowRgn` (which causes double-blink and white GDI repaints);
    /// simply refresh the snapshot once the restored window has settled.
    pub fn genie_on_minimize_end(&mut self, h: isize) {
        if self.genie_active() && h != 0 && !self.is_own_window(h) {
            self.later(Tick::GenieSnap, 260);
        }
    }

    /// Updates tracked window rects, prunes closed windows, and triggers Flow E (new-window open Reverse Genie).
    pub fn genie_on_windows_updated(&mut self, new_windows: &[isize]) {
        // Keep last visible rects fresh and prune closed windows.
        let mut live = std::collections::HashSet::with_capacity(self.st.wins.len());
        for w in &self.st.wins {
            live.insert(w.hwnd);
            if !w.minimized {
                if let Some(r) = genie_win::window_rect(w.hwnd) {
                    self.genie.last_rects.insert(w.hwnd, r);
                }
            }
        }
        self.genie.cache.retain(|h, _| live.contains(h));
        self.genie.last_rects.retain(|h, _| live.contains(h));
        self.genie.pending_open.retain(|h, _| live.contains(h));

        if !self.genie.seeded {
            self.genie.seeded = true;
            self.genie_warm();
            self.genie_schedule_snapshot();
            return;
        }
        if !self.genie_active() || !self.st.cfg.look.open_effect {
            return;
        }
        let now = Instant::now();
        for &h in new_windows {
            if h == 0 || self.is_own_window(h) || wins::minimized(h) || wins::fullscreen(h).is_some() || wins::shell_overlay(h) || self.genie.is_in_flight(h, now) {
                continue;
            }
            self.try_open_genie(h, 0);
        }
    }

    /// Flow E retry tick for newly opened windows whose initial frame was still blank.
    pub fn genie_on_open_tick(&mut self) {
        if !self.genie_active() || !self.st.cfg.look.open_effect {
            self.genie.pending_open.clear();
            return;
        }
        let due: Vec<(isize, u8)> = self.genie.pending_open.iter().filter(|(_, p)| p.first_seen.elapsed() >= Duration::from_millis(OPEN_RETRY_DELAY_MS)).map(|(&h, p)| (h, p.retries)).collect();
        for (h, retries) in due {
            self.genie.pending_open.remove(&h);
            self.try_open_genie(h, retries);
        }
        if !self.genie.pending_open.is_empty() {
            self.after(Tick::GenieOpen, OPEN_RETRY_DELAY_MS);
        }
    }

    fn has_icon_on_bar(&self, h: isize) -> bool {
        let Some(owner_id) = self.st.owner.get(&h) else { return false };
        let key = self.st.icon_of(owner_id, h);
        self.screens.iter().any(|s| s.icon(&key).or_else(|| s.icon(owner_id)).is_some())
    }

    fn try_open_genie(&mut self, h: isize, retries: u8) {
        let Some(effect) = config_effect(self.st.cfg.look.window_effect) else {
            return;
        };
        let now = Instant::now();
        if !wins::exists(h) || wins::minimized(h) || wins::fullscreen(h).is_some() || self.genie.is_in_flight(h, now) {
            return;
        }
        // If this is a brand-new unpinned app whose icon hasn't been laid out on the bar yet,
        // wait one frame for `settle() -> refresh()` so Genie emerges from its exact dock icon.
        if retries == 0 && !self.has_icon_on_bar(h) {
            self.genie.pending_open.insert(h, PendingOpen { retries: 1, first_seen: now });
            self.after(Tick::GenieOpen, 16);
            return;
        }
        let Some(cap) = genie_win::capture_window(h) else {
            if retries < OPEN_MAX_RETRIES {
                self.genie.pending_open.insert(h, PendingOpen { retries: retries + 1, first_seen: now });
                self.after(Tick::GenieOpen, OPEN_RETRY_DELAY_MS);
            }
            return;
        };
        let (w_px, h_px) = (cap.rect[2] - cap.rect[0], cap.rect[3] - cap.rect[1]);
        if w_px < OPEN_MIN_W || h_px < OPEN_MIN_H {
            return;
        }
        if genie_win::is_uniform_blank(&cap.bgra) || genie_win::is_mostly_blank_body(&cap.bgra, cap.w, cap.h) {
            if retries < OPEN_MAX_RETRIES {
                self.genie.pending_open.insert(h, PendingOpen { retries: retries + 1, first_seen: now });
                self.after(Tick::GenieOpen, OPEN_RETRY_DELAY_MS);
            }
            return;
        }

        // Only play open Reverse Genie if we can cleanly hide the real window without forcing a white repaint.
        if !genie_win::hide_window_visual(h) {
            return;
        }
        let dur_ms = resolve_genie_duration_ms(effect, self.st.cfg.look.speed, genie_win::modifier_keys());
        self.genie.mark_in_flight(h, dur_ms, now);

        let (canvas, dst_rect) = self.genie_geometry(h, cap.rect);
        let edge = config_edge(self.st.cfg.bar.edge);
        self.genie.overlay.play(GenieSpec {
            image: GenieFrameImage { w: cap.w, h: cap.h, bgra: Arc::new(cap.bgra) },
            src_rect: rect_i32_to_f(cap.rect),
            dst_rect,
            canvas_rect: canvas,
            edge,
            effect,
            minimizing: false,
            fade_out_at_end: false,
            duration_ms: dur_ms,
            initial_elapsed_ms: 0.0,
            corner_radius: cap.corner_radius,
            wait_until_hidden: None,
            wait_until_visible: None,
            on_first_frame: None,
            on_complete: Some(Box::new(move || {
                genie_win::show_window_visual(h);
            })),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_genie_duration_matches_cove_at_normal_and_scales_with_speed() {
        assert_eq!(resolve_genie_duration_ms(MinimizeEffect::Genie, MotionSpeed::Normal, (false, false, false, false)), 500.0);
        assert_eq!(resolve_genie_duration_ms(MinimizeEffect::Genie, MotionSpeed::Normal, (true, false, false, false)), 5000.0);
        assert_eq!(resolve_genie_duration_ms(MinimizeEffect::Genie, MotionSpeed::Normal, (false, true, false, false)), 1000.0);
        assert_eq!(resolve_genie_duration_ms(MinimizeEffect::Scale, MotionSpeed::Normal, (false, false, false, false)), 200.0);
        assert_eq!(resolve_genie_duration_ms(MinimizeEffect::Suck, MotionSpeed::Normal, (false, false, false, false)), 400.0);
        assert!(resolve_genie_duration_ms(MinimizeEffect::Genie, MotionSpeed::Relaxed, (false, false, false, false)) > 500.0);
        assert!(resolve_genie_duration_ms(MinimizeEffect::Genie, MotionSpeed::Snappy, (false, false, false, false)) < 500.0);
    }

    #[test]
    fn in_flight_deduplication_expires_cleanly() {
        let mut g = GenieController::new();
        let t0 = Instant::now();
        assert!(!g.is_in_flight(42, t0));
        g.mark_in_flight(42, 500.0, t0);
        assert!(g.is_in_flight(42, t0 + Duration::from_millis(400)));
        assert!(!g.is_in_flight(42, t0 + Duration::from_millis(900)));
    }

    #[test]
    fn cache_lru_evicts_oldest_entries_beyond_limit() {
        let mut g = GenieController::new();
        let base = Instant::now();
        let mut painted = vec![0u8; 100 * 100 * 4];
        for (i, px) in painted.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            px[0] = (i % 251) as u8;
            px[1] = ((i / 7) % 251) as u8;
            px[2] = ((i / 29) % 251) as u8;
            px[3] = 255;
        }
        for i in 0..(MAX_CACHED_SNAPSHOTS + 4) {
            let cap = CapturedWindow { w: 100, h: 100, bgra: painted.clone(), rect: [0, 0, 100, 100], corner_radius: 0.0 };
            g.store_cache(i as isize + 1, cap, base + Duration::from_millis(i as u64 * 10));
        }
        assert_eq!(g.cache.len(), MAX_CACHED_SNAPSHOTS);
        assert!(!g.cache.contains_key(&1));
        assert!(!g.cache.contains_key(&4));
        assert!(g.cache.contains_key(&(MAX_CACHED_SNAPSHOTS as isize + 4)));
    }

    #[test]
    fn rect_conversion_handles_negative_secondary_monitor_coords() {
        assert_eq!(rect_i32_to_f([-1600, 100, -700, 720]), RectF::new(-1600.0, 100.0, 900.0, 620.0));
        assert_eq!(rect_i16_to_f([-1200, 1020, -1152, 1068]), RectF::new(-1200.0, 1020.0, 48.0, 48.0));
    }
}
