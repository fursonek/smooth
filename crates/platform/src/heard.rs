//! What Explorer reads out about the pictures on its taskbar buttons. Programs that asked for the list of tasks before Smooth
//! was there talk to Explorer's until they are started again. Of theirs we get no picture, but Explorer has the words that go
//! with it, even while its taskbar is hidden.
use crate::Post;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::Duration;
use windows::core::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow, IAccessible};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, OBJID_CLIENT};

/// The name of a button, which starts with that of the app, and the words.
pub type Words = Vec<(String, String)>;
/// What there is to know from there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub words: Words,
    /// "Show badges on taskbar apps" is off in the settings of Windows, which counts for us too.
    pub off: bool,
}

/// The buttons that say something. `None` when Explorer has no such list.
pub fn words() -> Option<Words> {
    unsafe {
        let list = FindWindowExW(Some(crate::tray::real_tasks()?), None, w!("MSTaskListWClass"), None).ok()?;
        let mut a: Option<IAccessible> = None;
        AccessibleObjectFromWindow(list, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut a as *mut _ as *mut _).ok()?;
        let a = a?;
        let mut out = Words::new();
        for i in 1..=a.accChildCount().ok()?.min(400) {
            let at = VARIANT::from(i);
            let text = a.get_accHelp(&at).map(|t| t.to_string()).unwrap_or_default();
            if text.trim().is_empty() {
                continue;
            }
            // Every app is there twice: as a group, and as its only window.
            let one = (a.get_accName(&at).map(|t| t.to_string()).unwrap_or_default(), text.trim().to_string());
            if !out.contains(&one) {
                out.push(one);
            }
        }
        Some(out)
    }
}

/// The listener of today. One of yesterday sees that it is not meant any more.
static TURN: AtomicU32 = AtomicU32::new(0);
static WANTED: AtomicBool = AtomicBool::new(true);
/// Whether anybody looks at badges. If not, Explorer is not asked.
pub fn want(on: bool) {
    WANTED.store(on, Relaxed);
}
/// Tell whenever the words change, until `stop`. On a thread of its own, as Explorer may take its time.
pub fn start(post: Post<Said>) {
    let turn = TURN.fetch_add(1, Relaxed) + 1;
    crate::util::thread("heard", move || {
        let mut last = Said::default();
        while TURN.load(Relaxed) == turn {
            if !WANTED.load(Relaxed) {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
            let off = !crate::tray::badges_wanted();
            // When Explorer does not answer, what was there stays.
            let words = if off { Words::new() } else { words().unwrap_or_else(|| last.words.clone()) };
            let now = Said { words, off };
            if now != last {
                last.clone_from(&now);
                post(now);
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}
pub fn stop() {
    TURN.fetch_add(1, Relaxed);
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "shows what is on this computer"]
    fn on_this_computer() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let since = std::time::Instant::now();
        println!("{:?} in {:?}", super::words(), since.elapsed());
    }
}
