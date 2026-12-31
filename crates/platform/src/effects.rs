//! The animation Windows itself plays when a window is minimised or maximised. While we play one of our own, that
//! one is switched off, the way *Animate windows when minimizing and maximizing* does it, but only until the next sign-in: nothing is
//! written into the settings of Windows. As with the taskbar, what it was like is written down first.
use std::path::PathBuf;
use windows::Win32::UI::WindowsAndMessaging::*;

fn note() -> PathBuf {
    crate::util::data_dir().join("animation.txt")
}
fn info(on: i32) -> ANIMATIONINFO {
    ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: on }
}
fn get() -> Option<i32> {
    let mut i = info(0);
    unsafe { SystemParametersInfoW(SPI_GETANIMATION, i.cbSize, Some(&mut i as *mut _ as _), Default::default()) }.ok()?;
    Some(i.iMinAnimate)
}
fn set(on: i32) -> bool {
    let mut i = info(on);
    unsafe { SystemParametersInfoW(SPI_SETANIMATION, i.cbSize, Some(&mut i as *mut _ as _), Default::default()) }.is_ok()
}

/// Switch it off. `false` when that did not work, and then ours should not play either, or there would be two.
pub fn take() -> bool {
    // A note that is there already comes from a copy that ended badly. It knows better than Windows does now.
    if !note().exists() {
        let Some(was) = get() else { return false };
        if smooth_core::store::write_atomic(&note(), was.to_string().as_bytes()).is_err() {
            return false;
        }
    }
    set(0)
}
/// Put it back. Safe to call at any time, from any process.
pub fn restore() {
    let Ok(t) = std::fs::read_to_string(note()) else { return };
    if set(t.trim().parse().unwrap_or(1)) {
        let _ = std::fs::remove_file(note());
    }
}
