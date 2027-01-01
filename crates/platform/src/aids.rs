//! The aids of Windows for seeing, hearing and typing, see `core/aids.rs`. Most of them are programs that may reach every
//! window, so Windows lets nobody close them from outside. What it has for that are its shortcuts.
use crate::{keys, util};
use smooth_core::aids::{sort_out, Aid, Found, Switch};
use std::time::Duration;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{SKF_STICKYKEYSON, STICKYKEYS};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const FILTERS: &str = r"Software\Microsoft\ColorFiltering";

/// The page of Windows that can do more.
pub fn page(aid: Aid) -> &'static str {
    match aid {
        Aid::Magnifier => "ms-settings:easeofaccess-magnifier",
        Aid::ColourFilters => "ms-settings:easeofaccess-colorfilter",
        Aid::Narrator => "ms-settings:easeofaccess-narrator",
        Aid::LiveCaptions => "ms-settings:easeofaccess-closedcaptioning",
        Aid::StickyKeys | Aid::Keyboard => "ms-settings:easeofaccess-keyboard",
    }
}

/// The programs that run here, without those of somebody else who is signed in too.
fn running() -> Vec<String> {
    let session = |pid| {
        let mut s = 0;
        unsafe { ProcessIdToSessionId(pid, &mut s) }.is_ok().then_some(s)
    };
    let (own, mut all) = (session(unsafe { GetCurrentProcessId() }), vec![]);
    util::processes(|name, pid, _| {
        if session(pid) == own {
            all.push(name);
        }
    });
    all
}
fn sticky() -> Option<STICKYKEYS> {
    let mut k = STICKYKEYS { cbSize: size_of::<STICKYKEYS>() as u32, ..Default::default() };
    unsafe { SystemParametersInfoW(SPI_GETSTICKYKEYS, k.cbSize, Some(&mut k as *mut _ as _), Default::default()) }.is_ok().then_some(k)
}
/// Remembered, as if done in the settings. Tells every window, which takes a moment.
fn set_sticky(on: bool) {
    if let Some(mut k) = sticky() {
        k.dwFlags = if on { k.dwFlags | SKF_STICKYKEYSON } else { k.dwFlags & !SKF_STICKYKEYSON };
        let _ = unsafe { SystemParametersInfoW(SPI_SETSTICKYKEYS, k.cbSize, Some(&mut k as *mut _ as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) };
    }
}

pub fn read() -> Vec<Switch> {
    let filter = |name| util::reg_u32(HKEY_CURRENT_USER, FILTERS, name);
    let found = Found { running: &running(), sticky: sticky().map(|k| k.dwFlags.contains(SKF_STICKYKEYSON)), filter: filter("Active"), filter_key: filter("HotkeyEnabled") };
    sort_out(&found, |p| std::path::Path::new(&util::system(p)).is_file())
}

/// Press the shortcut that turns it off, or the filters on as well. `false` if Windows does not take it.
fn press(aid: Aid) -> bool {
    let (with, key): (&[_], _) = match aid {
        Aid::Magnifier => (&[VK_LWIN], VK_ESCAPE),
        Aid::ColourFilters => (&[VK_LCONTROL, VK_LWIN], VK_C),
        Aid::Narrator => (&[VK_LCONTROL, VK_LWIN], VK_RETURN),
        Aid::LiveCaptions => (&[VK_LCONTROL, VK_LWIN], VK_L),
        Aid::Keyboard => (&[VK_LCONTROL, VK_LWIN], VK_O),
        Aid::StickyKeys => return false,
    };
    // The Enter that has chosen the switch may still be down, and would make a repetition of ours.
    wait(100, 20, || !keys::held(&[key]));
    keys::shortcut(with, key)
}
/// Until it has come true, but no longer than so many looks with so many milliseconds between them.
fn wait(looks: usize, ms: u64, done: impl Fn() -> bool) {
    for _ in 0..looks {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(ms));
    }
}

/// Says whether it is on afterwards. Waits until Windows has followed, or a few seconds if it does not.
pub fn switch(aid: Aid, on: bool) -> bool {
    let now = || read().iter().any(|s| s.aid == aid && s.on);
    // Most of the shortcuts go back and forth, so none may be pressed for something that is done already.
    if now() == on {
        return on;
    }
    let taken = match aid.program() {
        Some(p) if on => util::open(&util::system(p)),
        None if aid == Aid::StickyKeys => {
            set_sticky(on);
            true
        }
        _ => press(aid),
    };
    if taken {
        // Narrator says goodbye before it goes.
        wait(25, 200, || now() == on);
    }
    now()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_tells_about_all_that_are_settings() {
        let all = read();
        for aid in [Aid::ColourFilters, Aid::StickyKeys] {
            assert!(all.iter().any(|s| s.aid == aid), "{aid:?}");
        }
        assert!(all.iter().all(|s| !s.busy && !s.failed));
    }
    #[test]
    fn those_that_run_here_are_found() {
        let own = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert!(running().contains(&own));
    }
}
