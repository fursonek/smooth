//! HyperGlass lies in windows of its own, one right behind `show` for each resting island: both composition places of
//! `show` are taken. While something animates, its window stays put and only the glass's shape inside it changes, which the
//! engine draws cheaply, so the glass stays live.
use smooth_core::config::Look;
use smooth_hyperglass as engine;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmGetCompositionTimingInfo, DWM_TIMING_INFO};

/// Wake the window's thread after the next frame is composed. `SetTimer` is too coarse to animate with. One thread does
/// all the waiting, as starting one for each frame costs time at the worst moment.
fn next_frame(wake: isize) {
    static WAITING: AtomicBool = AtomicBool::new(false);
    static PACER: OnceLock<mpsc::Sender<isize>> = OnceLock::new();
    let pacer = PACER.get_or_init(|| {
        let (send, receive) = mpsc::channel::<isize>();
        std::thread::spawn(move || {
            for wake in receive {
                if unsafe { DwmFlush() }.is_err() {
                    std::thread::sleep(Duration::from_millis(8));
                }
                WAITING.store(false, Ordering::Release);
                crate::win::nudge(wake);
            }
        });
        send
    });
    if !WAITING.swap(true, Ordering::AcqRel) {
        let _ = pacer.send(wake);
    }
}

/// How long one frame of the screen takes.
pub fn frame() -> Duration {
    let mut t = DWM_TIMING_INFO { cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    if unsafe { DwmGetCompositionTimingInfo(Default::default(), &mut t) }.is_ok() {
        let rate = t.rateRefresh;
        let (n, d) = (rate.uiNumerator, rate.uiDenominator);
        if n > 0 && d > 0 {
            return Duration::from_secs_f64(f64::from(d) / f64::from(n)).clamp(Duration::from_millis(4), Duration::from_millis(34));
        }
    }
    Duration::from_millis(16)
}

/// Tells the program that a glass has changed, also when it was us who gave up on one.
static CHANGED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// How long a glass may take to appear before live glass takes over.
const PATIENCE: Duration = Duration::from_millis(2000);

/// Tell the engine how Smooth wants it. Once, before the first window.
pub fn start(changed: impl Fn() + Send + Sync + 'static, slow: impl Fn() + Send + Sync + 'static) {
    static LOG: Log = Log(std::sync::OnceLock::new());
    if log::set_logger(&LOG).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    // Never hide the bar from screenshots and screen sharing: without a capture session there is no HyperGlass.
    engine::set_session_only(true);
    // Click-through windows would otherwise be drawn at the pace of windows in the background.
    engine::set_full_rate(true);
    let _ = CHANGED.set(Box::new(changed));
    engine::on_state_change(|| {
        if let Some(changed) = CHANGED.get() {
            changed();
        }
    });
    engine::on_too_slow(slow);
}

pub fn set_look(l: &Look) {
    let p = engine::LookParams { frost: l.hg_frost, tint: l.hg_tint, refraction: l.hg_refraction, saturation: l.hg_saturation, lighting: l.hg_lighting };
    engine::set_look(p);
}

/// The engine's warnings, which would otherwise be lost: Smooth has no console.
struct Log(std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>>);

impl log::Log for Log {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info
    }
    fn log(&self, r: &log::Record) {
        use std::io::Write;
        if !self.enabled(r.metadata()) {
            return;
        }
        let file = self.0.get_or_init(|| std::fs::File::create(std::env::temp_dir().join("smooth-hyperglass.log")).ok().map(Into::into));
        if let Some(Ok(mut f)) = file.as_ref().map(|f| f.lock()) {
            let _ = writeln!(f, "{} {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}

#[derive(Clone, Copy, PartialEq)]
pub enum GlassSpot {
    /// The strip under all islands.
    Strip,
    /// Any other piece of glass, known by its visual.
    Surface(usize),
}

/// Where a piece of glass is wanted.
#[derive(Clone, Copy, PartialEq)]
pub struct Want {
    pub key: GlassSpot,
    /// On the desktop, in pixels: `x, y, width, height`. Not whole ones while it moves.
    pub rect: (f32, f32, f32, f32),
    pub radius: f32,
    /// Where it is on its way to, so that its window can be made large enough at once.
    pub goal: (i32, i32, i32, i32),
    /// The window it lies right behind.
    pub front: isize,
    pub dark: bool,
    /// Of the shadow, 0 to 1. The engine draws it, as Smooth's own would show through the glass.
    pub shadow: f32,
    /// Of the whole glass, 0 to 1.
    pub opacity: f32,
    /// The island is still on its way.
    pub moving: bool,
}

struct Pane {
    want: Want,
    window: isize,
    /// Where the window is: `x, y, width, height`. Only the shape moves within it.
    stage: (i32, i32, i32, i32),
    shown: bool,
    asked: Instant,
}

#[derive(Default)]
pub struct Backings {
    panes: Vec<Pane>,
    /// Hidden windows without glass, ready for the next one.
    spare: Vec<Pane>,
    /// Our windows that have been left out of the capture.
    left_out: Vec<isize>,
    /// Why the engine could not draw one of them.
    pub failure: Option<String>,
}

impl Backings {
    /// Bring the windows in line with what is wanted. Returns those whose glass is on the screen, and when to look again.
    pub fn sync(&mut self, wanted: &[Want], scale: f32, now: Instant) -> (Vec<GlassSpot>, Option<Instant>) {
        let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.panes).into_iter().partition(|p| wanted.iter().any(|w| w.key == p.want.key));
        self.panes = keep;
        for mut p in gone {
            crate::win::visible(p.window, false);
            // Keep the window, not its glass: it would come back with the picture of what it was last, in the wrong place.
            engine::detach(p.window);
            p.shown = false;
            self.spare.push(p);
        }
        let (mut clear, mut next) = (vec![], None::<Instant>);
        let mut soon = |at: Instant| next = Some(next.map_or(at, |n| n.min(at)));
        for &w in wanted {
            if !self.left_out.contains(&w.front) {
                // Or the glass would bend Smooth's own icons.
                engine::exclude_from_capture(w.front, true);
                self.left_out.push(w.front);
            }
            let k = match self.panes.iter().position(|p| p.want.key == w.key) {
                Some(k) => k,
                None => {
                    let pane = match self.spare.pop() {
                        Some(p) => p,
                        None => match crate::win::backing() {
                            Ok(window) => Pane { want: w, window, stage: (0, 0, 0, 0), shown: false, asked: now },
                            Err(e) => {
                                self.failure = Some(e.message());
                                continue;
                            }
                        },
                    };
                    self.panes.push(pane);
                    self.panes.len() - 1
                }
            };
            let p = &mut self.panes[k];
            if !p.shown || p.want != w {
                let first = !p.shown;
                p.want = w;
                p.shown = true;
                if first {
                    p.asked = now;
                }
                attach(p, scale, first);
            }
            if w.moving {
                next_frame(w.front);
                soon(now + Duration::from_millis(50));
            }
            // Our own glass stays until the engine has drawn, or the panel would be a hole for the first frames.
            match engine::state(p.window) {
                engine::GlassState::Running => {
                    p.asked = now;
                    clear.push(w.key);
                }
                engine::GlassState::Failed(why) => self.failure = Some(why),
                _ if now < p.asked + PATIENCE => soon(p.asked + PATIENCE),
                _ => {
                    if self.failure.is_none() {
                        self.failure = Some("HyperGlass did not start.".into());
                        if let Some(changed) = CHANGED.get() {
                            changed();
                        }
                    }
                }
            }
        }
        // A few are enough to have at hand.
        while self.spare.len() > 4 {
            remove(self.spare.remove(0).window);
        }
        (clear, next)
    }

    /// The windows in front were raised or lowered; they follow.
    pub fn restack(&self) {
        for p in self.panes.iter().filter(|p| p.shown) {
            crate::win::behind(p.window, p.want.front);
        }
    }

    pub fn clear(&mut self) {
        self.panes.drain(..).chain(self.spare.drain(..)).for_each(|p| remove(p.window));
        self.left_out.drain(..).for_each(|w| engine::exclude_from_capture(w, false));
    }
}

impl Drop for Backings {
    fn drop(&mut self) {
        self.clear();
    }
}

/// The engine lets go first, then the window.
fn remove(window: isize) {
    engine::detach(window);
    crate::win::destroy(window);
}

fn attach(p: &mut Pane, scale: f32, first: bool) {
    let w = p.want;
    let (x, y, width, height) = w.rect;
    let shadow = (w.shadow > 0.0).then_some(engine::Shadow { opacity: engine::Shadow::SOFT.opacity * w.shadow, ..engine::Shadow::SOFT });
    // Room around the glass for the shadow.
    let room = shadow.map_or(0, |s| ((s.blur + s.dy) * scale).ceil() as i32);
    let (l, t) = (x.floor() as i32 - room, y.floor() as i32 - room);
    let (r, b) = ((x + width).ceil() as i32 + room, (y + height).ceil() as i32 + room);
    let (sx, sy, sw, sh) = p.stage;
    let outside = l < sx || t < sy || r > sx + sw || b > sy + sh;
    // Moving the window costs a new capture, so it is rare: when the shape leaves it, or at rest when it is far too big.
    let wasteful = !w.moving && i64::from(sw) * i64::from(sh) > 16 * i64::from(r - l) * i64::from(b - t);
    if first || outside || wasteful {
        let pad = (if w.moving { 96.0 } else { 24.0 } * scale) as i32;
        let (mut nl, mut nt, mut nr, mut nb) = (l - pad, t - pad, r + pad, b + pad);
        if w.moving {
            let (gx, gy, gw, gh) = w.goal;
            (nl, nt, nr, nb) = (nl.min(gx - room - pad), nt.min(gy - room - pad), nr.max(gx + gw + room + pad), nb.max(gy + gh + room + pad));
        }
        if !first && !wasteful {
            (nl, nt, nr, nb) = (nl.min(sx), nt.min(sy), nr.max(sx + sw), nb.max(sy + sh));
        }
        p.stage = (nl, nt, nr - nl, nb - nt);
        crate::win::place(p.window, nl, nt, nr - nl, nb - nt);
    }
    let options =
        engine::GlassOptions { dark: w.dark, radius_px: Some(w.radius), cut_corners: true, shape: Some([x - p.stage.0 as f32, y - p.stage.1 as f32, width, height]), shadow, notch_ear: None };
    // The strip ends at the edges of the screen, where a rim would only be a line.
    let rim_edges = if w.key == GlassSpot::Strip { [0.0; 4] } else { [1.0; 4] };
    engine::attach_with(p.window, options);
    // Only a window that is attached takes effects.
    engine::set_effects(p.window, engine::GlassEffects { rim_edges, opacity: w.opacity, ..Default::default() });
    // Shown last, or a window used before would flash its old glass.
    if first {
        crate::win::visible(p.window, true);
        crate::win::behind(p.window, w.front);
    }
}
