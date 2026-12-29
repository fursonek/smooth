//! Calling a bar at an edge where the next screen begins.
//!
//! Nothing stops the pointer there, so it runs over the edge onto the next screen, and nobody can stop it on two pixels.
//! What tells is how it moves: whoever is after the bar slows down around the edge, just before it or just past it.
//! Raw input says that the mouse has begun to move, however fast it reports. From then on the pointer is looked at now
//! and then until it rests, and nothing at all happens while it does.
use crate::Post;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
use windows::Win32::UI::Input::{RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_INPUTSINK, RIDEV_REMOVE};
use windows::Win32::UI::WindowsAndMessaging::*;

/// A piece of an edge with a hidden bar on one side and another screen on the other, in pixels of the desktop.
#[derive(Clone, Debug, PartialEq)]
pub struct Seam {
    /// The screen of the bar.
    pub monitor: isize,
    pub from: i32,
    pub to: i32,
    /// The first line of the lower one of the two screens.
    pub y: i32,
    /// The bar is on the upper one.
    pub above: bool,
    pub scale: f32,
    /// How near the pointer has to be to call the bar, in units: on the screen of the bar, where there are things to click on, ...
    pub before: f32,
    /// ... and past the edge, for a while after crossing it.
    pub past: f32,
}
impl Seam {
    /// How far the pointer is from the edge, in units of the interface: above zero on the screen of the bar.
    fn depth(&self, (x, y): (i32, i32)) -> Option<f32> {
        let lines = if self.above { self.y - y } else { y - self.y + 1 };
        (self.from..self.to).contains(&x).then_some(lines as f32 / self.scale)
    }
}
/// The pointer is at a seam, at `x` on the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub monitor: isize,
    pub x: i32,
    /// It has slowed down enough to mean it. Before that it may still go elsewhere.
    pub called: bool,
}

/// How long ago it may have crossed the edge.
const FRESH: Duration = Duration::from_millis(600);
/// Units per second. Faster than the first the pointer is on its way to somewhere else.
const SLOWING: f32 = 800.0;
const SLOW: f32 = 250.0;
const RESTS: Duration = Duration::from_millis(45);

#[derive(Default)]
struct Hand {
    last: Option<(Instant, (i32, i32))>,
    /// The seam the pointer is at and whether it is past it.
    at: Option<(Seam, bool)>,
    /// When it was last on the screens with a bar.
    home: Vec<(isize, Instant)>,
    slow: Option<Instant>,
    glowed: bool,
    called: bool,
}
impl Hand {
    fn look(&mut self, now: Instant, p: (i32, i32), seams: &[Seam]) -> Option<Touch> {
        let (then, was) = self.last.replace((now, p)).unwrap_or((now, p));
        for s in seams.iter().filter(|s| s.depth(p).is_some_and(|d| d > 0.0)) {
            self.home.retain(|h| h.0 != s.monitor);
            self.home.push((s.monitor, now));
        }
        let near = seams.iter().filter_map(|s| Some((s, s.depth(p)?))).min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
        let at = near.and_then(|(s, depth)| {
            if depth > 0.0 {
                return (depth <= s.before).then(|| (s.clone(), false));
            }
            let crossed = self.at.as_ref().is_some_and(|a| a.0 == *s && a.1) || self.home.iter().any(|(m, t)| *m == s.monitor && now - *t < FRESH);
            (crossed && depth > -s.past).then(|| (s.clone(), true))
        });
        if at != self.at {
            (self.slow, self.glowed, self.called) = (None, false, false);
            self.at = at;
        }
        let (seam, _) = self.at.as_ref()?;
        let way = ((p.0 - was.0) as f32).hypot((p.1 - was.1) as f32) / seam.scale;
        let speed = way / (now - then).as_secs_f32().max(0.001);
        if speed > SLOW {
            self.slow = None;
        }
        // The way here is part of the first step, so that counts from its end.
        let since = if speed <= SLOW { *self.slow.get_or_insert(now) } else { now };
        let touch = |called| Some(Touch { monitor: seam.monitor, x: p.0, called });
        if !self.called && now - since >= RESTS {
            (self.called, self.glowed) = (true, true);
            return touch(true);
        }
        if !self.glowed && speed <= SLOWING {
            self.glowed = true;
            return touch(false);
        }
        None
    }
}

static SEAMS: Mutex<Vec<Seam>> = Mutex::new(vec![]);
static THREAD: AtomicU32 = AtomicU32::new(0);

fn seams() -> Vec<Seam> {
    SEAMS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
/// Where a bar can be called now. With no seams the mouse is not listened to.
pub fn set(v: Vec<Seam>) {
    let mut s = SEAMS.lock().unwrap_or_else(|e| e.into_inner());
    if *s != v {
        *s = v;
        drop(s);
        let t = THREAD.load(Relaxed);
        if t != 0 {
            unsafe {
                let _ = PostThreadMessageW(t, WM_NULL, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Be told when the mouse moves, or no longer. Whether that is so now.
fn listen(window: HWND, on: bool) -> bool {
    let mouse = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE }, hwndTarget: if on { window } else { HWND::default() } };
    unsafe { RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32) }.is_ok() && on
}
/// Something is being dragged or drawn.
fn pressed() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}
/// Follow the pointer until it rests, or is out of reach: on the secure desktop nobody is told where it is.
fn follow(hand: &mut Hand, post: &Post<Touch>) {
    let mut moved = (Instant::now(), (0, 0));
    loop {
        let mut at = POINT::default();
        if unsafe { GetCursorPos(&mut at) }.is_err() {
            return;
        }
        let (now, p, seams) = (Instant::now(), (at.x, at.y), seams());
        if p != moved.1 {
            moved = (now, p);
        }
        if seams.is_empty() || now - moved.0 > Duration::from_millis(250) {
            return;
        }
        if pressed() {
            *hand = Hand::default();
        } else if let Some(t) = hand.look(now, p, &seams) {
            post(t);
        }
        // Even thrown, it needs a while from far away.
        let far = seams.iter().map(|s| (s.y - p.1).abs()).min().unwrap_or(0) as u64;
        std::thread::sleep(Duration::from_millis((far / 8).clamp(15, 100)));
    }
}
/// Report who is after a bar at one of the seams. Runs on its own thread.
pub fn watch(post: Post<Touch>) {
    crate::util::thread("seam", move || unsafe {
        let Ok(window) = CreateWindowExW(Default::default(), w!("STATIC"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) else { return };
        THREAD.store(windows::Win32::System::Threading::GetCurrentThreadId(), Relaxed);
        let (mut hand, mut on, mut m) = (Hand::default(), false, MSG::default());
        loop {
            let want = !seams().is_empty();
            if want != on {
                on = listen(window, want);
            }
            if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                return;
            }
            let moves = m.message == WM_INPUT;
            DispatchMessageW(&m);
            if moves && on {
                // A mouse may report a thousand times a second, and once was enough.
                on = listen(window, false);
                follow(&mut hand, &post);
                while PeekMessageW(&mut m, None, WM_INPUT, WM_INPUT, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is reported when the pointer is looked at every 16 ms and goes down these lines.
    fn down(seam: &Seam, lines: &[i32]) -> Vec<bool> {
        let (start, mut hand) = (Instant::now(), Hand::default());
        let look = |(i, y): (usize, &i32)| hand.look(start + Duration::from_millis(16 * i as u64), (100, *y), std::slice::from_ref(seam));
        lines.iter().enumerate().filter_map(look).map(|t| t.called).collect()
    }
    fn seam(above: bool, scale: f32) -> Seam {
        Seam { monitor: 1, from: 0, to: 1000, y: 0, above, scale, before: 8.0, past: 48.0 }
    }

    #[test]
    fn slowing_down_around_the_edge_calls_the_bar() {
        let s = seam(true, 1.0);
        assert_eq!(down(&s, &[-200, -90, -30, -6, -5, -5, -5, -5, -5]), [false, true], "just before it");
        assert_eq!(down(&s, &[-200, -90, -20, 25, 33, 35, 35, 35, 35]), [false, true], "just past it, and only once");
        assert_eq!(down(&s, &[-200, -90, -20, 25, 33, 25, 9, -5, -7, -7, -7, -7, -7]).last(), Some(&true), "past it and back");
        assert_eq!(down(&Seam { past: 120.0, ..s.clone() }, &[-200, -90, -20, 80, 108, 110, 110, 110, 110]), [false, true], "further with a longer reach");
        assert!(down(&s, &[-200, -90, -20, 80, 108, 110, 110, 110, 110]).is_empty());
        assert_eq!(down(&seam(true, 2.0), &[-200, -90, -20, 70, 76, 78, 78, 78, 78]), [false, true], "in units, not pixels");
    }
    #[test]
    fn who_only_passes_by_does_not() {
        let s = seam(true, 1.0);
        assert!(down(&s, &[-200, -90, 20, 130, 240]).is_empty(), "on the way to the next screen");
        assert!(down(&s, &[-200, -100, -30, -20, -20, -20, -20, -20]).is_empty(), "something to click on near the edge");
        assert!(down(&s, &[300, 100, 30, 25, 25, 25, 25, 25]).is_empty(), "it belongs to the next screen and comes from there");
        assert!(down(&s, &[-90, -20, 90, 200, 200, 200]).is_empty(), "gone further");
    }
    #[test]
    fn a_throw_across_most_of_the_screen_in_the_middle() {
        let seams = [seam(true, 1.0), Seam { monitor: 2, y: 1440, ..seam(true, 1.0) }];
        let (start, mut hand) = (Instant::now(), Hand::default());
        let lines = [300, 500, 715, 1460, 1468, 1470, 1470, 1470, 1470];
        let v: Vec<_> = (0..).zip(lines).filter_map(|(i, y)| hand.look(start + Duration::from_millis(16 * i), (100, y), &seams)).collect();
        assert_eq!(v.last(), Some(&Touch { monitor: 2, x: 100, called: true }), "the other edge was nearer until it had crossed this one");
    }
    #[test]
    fn a_bar_at_the_top_of_the_lower_screen() {
        let s = seam(false, 1.0);
        assert_eq!(down(&s, &[200, 90, 20, -25, -33, -35, -35, -35, -35]), [false, true]);
        assert_eq!((s.depth((5, 0)), s.depth((5, -1)), s.depth((1000, 0))), (Some(1.0), Some(0.0), None));
    }
}
