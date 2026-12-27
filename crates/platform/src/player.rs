//! A player's own volume: the slider in its window, moved the way a screen reader would move it. Windows has no other way
//! to it: the volume Windows keeps for a program is another one, on top of this.
use crate::util::{hwnd, thread};
use crate::Post;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;

#[derive(Clone, Debug)]
pub enum Cmd {
    /// The windows of the player; none when nobody looks at its volume.
    Follow(Vec<isize>),
    Set(f32),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Where the slider is, 0–1, if there is one.
    Level(Option<f32>),
    /// It cannot be moved.
    Failed(f32),
}

/// How often to look for the slider: a window takes a moment to tell what is in it, but may not have one.
const TRIES: u32 = 6;

/// What such a slider is called.
fn is_volume(name: &str) -> bool {
    const WORDS: [&str; 15] = ["volum", "громкост", "гучніст", "głośno", "lautst", "hlasit", "hlasno", "hangerő", "ses düzey", "ses seviye", "âm lượng", "音量", "볼륨", "음량", "声音"];
    let name = name.to_lowercase();
    WORDS.iter().any(|w| name.contains(w))
}

struct Slider {
    range: IUIAutomationRangeValuePattern,
    from: f64,
    to: f64,
}
impl Slider {
    fn get(&self) -> Option<f32> {
        let v = unsafe { self.range.CurrentValue().ok()? };
        Some(((v - self.from) / (self.to - self.from)).clamp(0.0, 1.0) as f32)
    }
    fn set(&self, v: f32) -> bool {
        unsafe { self.range.SetValue(self.from + (self.to - self.from) * v as f64) }.is_ok()
    }
}
/// A program can take its time to tell where its slider is now, above all one that is busy drawing. What it says before
/// is still the old place.
struct Asked {
    v: f32,
    at: Instant,
}
impl Asked {
    /// Whether to believe what the slider says.
    fn done(&self, now: f32) -> bool {
        (now - self.v).abs() < 0.02 || self.at.elapsed() > Duration::from_secs(4)
    }
}

fn find(a: &IUIAutomation, window: isize) -> Option<Slider> {
    unsafe {
        let all = a.ElementFromHandle(hwnd(window)).ok()?.FindAll(TreeScope_Descendants, &a.CreatePropertyCondition(UIA_IsRangeValuePatternAvailablePropertyId, &VARIANT::from(true)).ok()?).ok()?;
        (0..all.Length().ok()?).find_map(|i| {
            let e = all.GetElement(i).ok()?;
            if !is_volume(&e.CurrentName().ok()?.to_string()) {
                return None;
            }
            let range: IUIAutomationRangeValuePattern = e.GetCurrentPatternAs(UIA_RangeValuePatternId).ok()?;
            let (from, to) = (range.CurrentMinimum().ok()?, range.CurrentMaximum().ok()?);
            (to > from && !range.CurrentIsReadOnly().is_ok_and(|r| r.as_bool())).then_some(Slider { range, from, to })
        })
    }
}

/// Runs until the sender is dropped. Does nothing while there is nobody to follow.
pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    thread("player", move || {
        let mut automation: Option<IUIAutomation> = None;
        let mut windows: Vec<isize> = vec![];
        let (mut slider, mut tries, mut last, mut asked) = (None::<Slider>, 0, None, None::<Asked>);
        loop {
            let mut next =
                match if windows.is_empty() { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { rx.recv_timeout(Duration::from_millis(if asked.is_some() { 150 } else { 700 })) } {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
            // A dragged slider sends many values; only the latest matters.
            while let Ok(c) = rx.try_recv() {
                next = Some(c);
            }
            match next {
                Some(Cmd::Follow(w)) => (windows, slider, tries, last, asked) = (w, None, 0, None, None),
                Some(Cmd::Set(v)) => {
                    if slider.as_ref().is_some_and(|s| s.set(v)) {
                        asked = Some(Asked { v, at: Instant::now() });
                        // Not faster than anybody can hear.
                        std::thread::sleep(Duration::from_millis(25));
                    } else {
                        (slider, last, asked, tries) = (None, None, None, TRIES);
                        post(Event::Failed(v));
                    }
                    continue;
                }
                None => {}
            }
            if windows.is_empty() {
                // Nothing of the other program is kept.
                automation = None;
                continue;
            }
            if slider.is_none() && tries < TRIES {
                tries += 1;
                if automation.is_none() {
                    automation = unsafe { CoCreateInstance::<_, IUIAutomation2>(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.ok().and_then(|a| {
                        // A program that hangs must not hold this up for long.
                        unsafe {
                            let _ = a.SetConnectionTimeout(1000);
                            let _ = a.SetTransactionTimeout(1000);
                            // Or the player would come to the front with every step, and close what its volume is set in.
                            let _ = a.SetAutoSetFocus(false);
                        }
                        a.cast().ok()
                    });
                }
                slider = automation.as_ref().and_then(|a| windows.iter().find_map(|w| find(a, *w)));
            }
            let now = slider.as_ref().and_then(Slider::get);
            if now.is_none() && slider.take().is_some() {
                // Its window was closed or shows something else: look again.
                tries = 0;
            }
            if let (Some(a), Some(v)) = (&asked, now) {
                if !a.done(v) {
                    continue;
                }
                asked = None;
            }
            if now != last {
                last = now;
                post(Event::Level(now));
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_in_many_languages() {
        for n in ["Volume", "Change volume", "Громкость", "Głośność", "Lautstärke", "音量", "Volumen"] {
            assert!(is_volume(n), "{n}");
        }
        for n in ["", "Seek slider", "Position", "Позиция", "Brightness"] {
            assert!(!is_volume(n), "{n}");
        }
    }
    #[test]
    fn the_old_place_is_not_believed_for_a_while() {
        let a = Asked { v: 1.0, at: Instant::now() };
        assert!(!a.done(0.45));
        assert!(a.done(0.99));
        let long_ago = Asked { v: 1.0, at: Instant::now().checked_sub(Duration::from_secs(5)).unwrap() };
        assert!(long_ago.done(0.45), "somebody else moved it");
    }
    #[test]
    fn it_ends_with_its_sender() {
        let (tx, rx) = channel();
        let to = start(std::sync::Arc::new(move |e| {
            let _ = tx.send(e);
        }));
        to.send(Cmd::Follow(vec![])).unwrap();
        to.send(Cmd::Set(0.5)).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(Event::Failed(0.5)));
        drop(to);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Err(RecvTimeoutError::Disconnected));
    }
}
