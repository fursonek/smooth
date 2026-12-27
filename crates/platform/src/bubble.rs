//! the bubble Windows shows for volume, brightness, airplane mode and a few other things
//!
//! Explorer has one window for all of them. It is no use to hide it only: at the next key it is back on the screen before anybody hears of it.
//! So it is see-through as well, until Explorer is done with it. What it is about can be read the way a screen reader does, but only while it is shown
use crate::util::hwnd;
use crate::{keys, net, Post};
use smooth_core::bubble::About;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::thread::sleep;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What Explorer puts its own surfaces in: the bubbles for volume and brightness, but also Alt+Tab and Task View.
pub(crate) const ISLAND: &str = "XamlExplorerHostIslandWindow";
/// how long after the last key Explorer has hidden its window by itself, and starts anew
const DONE: Duration = Duration::from_millis(2500);

/// the pill speaks about brightness and airplane mode
pub static SPEAKS: AtomicBool = AtomicBool::new(false);
/// is this for the pill to say?
pub fn ours(what: About) -> bool {
    if what == About::Volume { &keys::VOLUME } else { &SPEAKS }.load(Relaxed)
}

/// Small enough for a bubble. The others cover the screen, or most of it.
fn small(r: RECT, screen: RECT) -> bool {
    let size = |r: RECT| (r.right - r.left, r.bottom - r.top);
    let ((w, h), (sw, sh)) = (size(r), size(screen));
    w > 0 && h > 0 && w * 3 < sw && h * 6 < sh
}
fn is_bubble(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() && small(r, m.rcMonitor)
    }
}
/// (`EnumWindows` leaves it out)
fn bubbles() -> Vec<HWND> {
    let (class, mut out) = (HSTRING::from(ISLAND), vec![]);
    while let Ok(h) = unsafe { FindWindowExW(None, out.last().copied(), &class, None) } {
        out.push(h);
    }
    out.retain(|h| is_bubble(*h));
    out
}
/// Hide it, if it is there. Explorer shows it again by itself the next time, whether we are there or not.
pub fn hide() {
    for h in bubbles() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                // Not waiting: if Explorer hangs, the bar must not hang with it.
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
        }
    }
}

fn veil(h: HWND) {
    unsafe {
        let clear = || SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
        if clear().is_err() {
            // Waits for Explorer, but only once: the window keeps this, and looks no different with it
            SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) | WS_EX_LAYERED.0 as isize);
            let _ = clear();
        }
    }
}
fn unveil(h: HWND) {
    unsafe {
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
    }
}
/// let Windows have its bubble back, whatever a copy of us was doing with it
pub fn restore() {
    bubbles().into_iter().for_each(unveil);
}

/// look at each of those windows as it is shown, and tell what the pill has to say instead (`None`: it cannot be read)
pub(crate) fn start(post: Post<Option<About>>) -> Sender<isize> {
    let (tx, rx) = channel();
    crate::util::thread("bubble", move || {
        // It takes 30 ms to come up, however busy the computer is
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        let mut hidden = None;
        loop {
            match rx.recv_timeout(if hidden.is_some() { DONE } else { Duration::MAX }) {
                Ok(h) => {
                    let h = hwnd(h);
                    if soon(|| is_bubble(h).then_some(())).is_some() {
                        hidden = shown(h, &post).then_some(h);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(h) = hidden.take() {
                        unveil(h);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    tx
}
/// deal with one that has just been shown (true: it is hidden again)
fn shown(h: HWND, post: &Post<Option<About>>) -> bool {
    if !ours(About::Volume) && !ours(About::Brightness) {
        unveil(h);
        return false;
    }
    veil(h);
    let hidden = match look(h) {
        Seen::Is(what) if ours(what) => {
            post(Some(what));
            let _ = unsafe { ShowWindow(h, SW_HIDE) };
            true
        }
        Seen::Nothing => {
            post(None);
            // Whoever hears of it may want to hide it
            sleep(Duration::from_millis(50));
            !unsafe { IsWindowVisible(h) }.as_bool()
        }
        _ => false,
    };
    if !hidden {
        unveil(h);
    }
    hidden
}

enum Seen {
    Is(About),
    /// camera, microphone and the like
    Other,
    Nothing,
}
fn look(h: HWND) -> Seen {
    match slider(h).as_deref() {
        Some("volumeSlider") => Seen::Is(About::Volume),
        Some("brightnessSlider") => Seen::Is(About::Brightness),
        Some("") if net::airplane_lately() => Seen::Is(About::Airplane),
        Some("" | "KeyboardBrightnessSlider") => Seen::Other,
        _ => Seen::Nothing,
    }
}
/// the name of its slider, which is the same in every language (empty: there are only words)
fn slider(h: HWND) -> Option<String> {
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let kind = |k: UIA_CONTROLTYPE_ID| ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(k.0)).ok();
        let (slider, words) = (kind(UIA_SliderControlTypeId)?, kind(UIA_TextControlTypeId)?);
        soon(|| {
            let all = ui.ElementFromHandle(h).ok()?;
            match all.FindFirst(TreeScope_Descendants, &slider) {
                Ok(s) => s.CurrentAutomationId().ok().map(|n| n.to_string()),
                Err(_) => all.FindFirst(TreeScope_Descendants, &words).is_ok().then(String::new),
            }
        })
    }
}
/// ask again for a moment, because Explorer shows its window before it is ready
fn soon<T>(ask: impl Fn() -> Option<T>) -> Option<T> {
    (0..5).find_map(|n| {
        if n > 0 {
            sleep(Duration::from_millis(10));
        }
        ask()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bubble_is_small() {
        let screen = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        assert!(small(RECT { left: 2734, top: 960, right: 3026, bottom: 1037 }, screen));
        assert!(!small(screen, screen), "Task View");
        assert!(!small(RECT { left: 2200, top: 300, right: 3500, bottom: 700 }, screen), "Alt+Tab");
        assert!(!small(RECT::default(), screen));
    }
}
