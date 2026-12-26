//! Apple Music tells Windows that a song cannot be moved, and answers "done" to those who try anyway without
//! doing it. The line in its own window does move, so this takes hold of that one, as a screen reader would.
use crate::util::process_path;
use windows::core::*;
use windows::Win32::Foundation::{E_ACCESSDENIED, E_FAIL, HWND};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, IsWindowVisible};

/// Longest wait for its window to answer, in milliseconds.
const PATIENCE: u32 = 2000;

pub fn is(app: &str) -> bool {
    app.starts_with("AppleInc.AppleMusic")
}

fn window() -> Option<HWND> {
    let mut after = None;
    while let Ok(h) = unsafe { FindWindowExW(None, after, w!("WinUIDesktopWin32WindowClass"), None) } {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        let own = || process_path(pid).is_some_and(|p| p.to_ascii_lowercase().ends_with("\\applemusic.exe"));
        if unsafe { IsWindowVisible(h) }.as_bool() && own() {
            return Some(h);
        }
        after = Some(h);
    }
    None
}

/// Whether its window is there to be asked. A minimized one counts.
pub fn there() -> bool {
    window().is_some()
}

fn line() -> Result<IUIAutomationRangeValuePattern> {
    let h = window().ok_or(E_FAIL)?;
    unsafe {
        let ui: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        // Or its window would come to the front, and the panel with the line would close.
        ui.SetAutoSetFocus(false)?;
        ui.SetConnectionTimeout(PATIENCE)?;
        ui.SetTransactionTimeout(PATIENCE)?;
        let named = ui.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("LCDScrubber"))?;
        ui.ElementFromHandle(h)?.FindFirst(TreeScope_Descendants, &named)?.GetCurrentPatternAs(UIA_RangeValuePatternId)
    }
}

/// Move the song to this second.
pub fn seek(to: f64) -> Result<()> {
    let line = line()?;
    unsafe {
        if line.CurrentIsReadOnly()?.as_bool() {
            return Err(E_ACCESSDENIED.into());
        }
        let (low, high) = (line.CurrentMinimum()?, line.CurrentMaximum()?);
        line.SetValue(to.min(high).max(low))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_apple_music_is_asked() {
        assert!(is("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"));
        assert!(!is("Spotify.exe") && !is("AppleInc.AppleTVWin_nzyj5cx40ttqa!App"));
    }

    /// Needs Apple Music with a song: 20 seconds on, and back again.
    #[test]
    #[ignore]
    fn moves_the_song_that_plays() {
        unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) }.unwrap();
        let at = || unsafe { line().unwrap().CurrentValue() }.unwrap();
        let wait = || std::thread::sleep(std::time::Duration::from_secs(2));
        let from = at();
        seek(from + 20.0).unwrap();
        wait();
        let then = at();
        seek(from).unwrap();
        wait();
        println!("{from} -> {then} -> {}", at());
        assert!((then - from - 20.0).abs() < 5.0 && (at() - from).abs() < 5.0);
    }
}
