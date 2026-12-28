//! Picking a file, and picking a colour from the screen.
use crate::jobs::{Link, Msg};
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use std::sync::atomic::{AtomicI64, AtomicU8, Ordering::SeqCst};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Blocks, so call it on its own thread.
pub fn file() -> Option<String> {
    file_type(tr("Picture"), "*.png;*.ico;*.jpg;*.jpeg;*.webp;*.bmp")
}
pub fn start11_backup() -> Option<String> {
    file_type("Start11 backup", "*.S11Backup")
}
// Shell file dialogs require an STA. Jobs run in the MTA, so use a fresh thread.
fn sta_dialog<T: Send + 'static>(dialog: impl FnOnce() -> windows::core::Result<T> + Send + 'static) -> std::result::Result<T, String> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    let worker = std::thread::Builder::new()
        .name("file dialog".into())
        .spawn(move || unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(|e| format!("Cannot initialize file dialog: {e}"))?;
            let _apartment = Apartment;
            dialog().map_err(|e| format!("File dialog failed: {e}"))
        })
        .map_err(|e| format!("Cannot start file dialog: {e}"))?;
    worker.join().map_err(|_| "File dialog stopped unexpectedly".to_owned())?
}

fn show_dialog(d: &IFileDialog) -> windows::core::Result<bool> {
    match unsafe { d.Show(None) } {
        Ok(()) => Ok(true),
        Err(e) if e.code().0 as u32 == 0x800704c7 => Ok(false), // User cancelled.
        Err(e) => Err(e),
    }
}

/// A settings backup can be chosen for reading or saved under a new name.
pub fn settings_backup(save: bool) -> std::result::Result<Option<std::path::PathBuf>, String> {
    sta_dialog(move || unsafe {
        let d: IFileDialog = if save {
            let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_ALL)?;
            d.cast()?
        } else {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
            d.cast()?
        };
        let label = HSTRING::from("Smooth backup");
        let pattern = HSTRING::from("*.json");
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(label.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) }])?;
        d.SetDefaultExtension(&HSTRING::from("json"))?;
        if save {
            d.SetFileName(&HSTRING::from("Smooth-settings.json"))?;
            let flags = d.GetOptions()?;
            d.SetOptions(flags | FOS_OVERWRITEPROMPT)?;
        }
        if !show_dialog(&d)? {
            return Ok(None);
        }
        let path = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        Ok(Some(std::path::PathBuf::from(smooth_platform::util::take(path))))
    })
}
fn file_type(label: &str, pattern: &str) -> Option<String> {
    let (label, pattern) = (label.to_owned(), pattern.to_owned());
    sta_dialog(move || unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        let name = HSTRING::from(label);
        let spec = HSTRING::from(pattern);
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }])?;
        let dialog: IFileDialog = d.cast()?;
        if !show_dialog(&dialog)? {
            return Ok(None);
        }
        let path = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        Ok(Some(smooth_platform::util::take(path)))
    })
    .ok()
    .flatten()
}

/// Where the pointer is while a colour is being picked: x above, y below.
static AT: AtomicI64 = AtomicI64::new(0);
static STATE: AtomicU8 = AtomicU8::new(IDLE);
const IDLE: u8 = 0;
const LOOKING: u8 = 1;
const TAKEN: u8 = 2;
const DROPPED: u8 = 3;

fn under(x: i32, y: i32) -> Color {
    unsafe {
        let dc = GetDC(None);
        let c = GetPixel(dc, x, y).0;
        ReleaseDC(None, dc);
        smooth_core::color::rgb((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff))
    }
}
fn finish(state: u8) -> LRESULT {
    STATE.store(state, SeqCst);
    unsafe { PostQuitMessage(0) };
    LRESULT(1)
}
// Reading a pixel can take a whole frame, and every movement of the mouse waits for this
// function. So it only writes down where the pointer is.
unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && STATE.load(SeqCst) == LOOKING {
            let p = (*(l.0 as *const MSLLHOOKSTRUCT)).pt;
            AT.store((p.x as i64) << 32 | p.y as u32 as i64, SeqCst);
            match w.0 as u32 {
                // Both the press and the release are ours, so nothing under the pointer is clicked.
                WM_LBUTTONDOWN | WM_RBUTTONDOWN => return LRESULT(1),
                WM_LBUTTONUP => return finish(TAKEN),
                WM_RBUTTONUP => return finish(DROPPED),
                _ => {}
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}
unsafe extern "system" fn keys(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && (*(l.0 as *const KBDLLHOOKSTRUCT)).vkCode == VK_ESCAPE.0 as u32 {
            return finish(DROPPED);
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Follow the pointer until a click, Esc or the right button.
pub fn colour(link: &Link) {
    if STATE.compare_exchange(IDLE, LOOKING, SeqCst, SeqCst).is_err() {
        return;
    }
    let (x, y) = smooth_platform::util::cursor();
    AT.store((x as i64) << 32 | y as u32 as i64, SeqCst);
    smooth_platform::util::thread("colour hook", || unsafe {
        let hooks = [SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0), SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), None, 0)];
        if hooks.iter().all(|h| h.is_ok()) {
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {}
        } else {
            STATE.store(DROPPED, SeqCst);
        }
        for h in hooks.into_iter().flatten() {
            let _ = UnhookWindowsHookEx(h);
        }
    });
    let link = link.clone();
    smooth_platform::util::thread("colour", move || {
        let mut last = None;
        loop {
            let state = STATE.load(SeqCst);
            let at = AT.load(SeqCst);
            let (x, y) = ((at >> 32) as i32, at as i32);
            if state == DROPPED {
                link.send(Msg::Picked(None));
                break;
            }
            // What is under a resting pointer may change as well.
            let now = (under(x, y), x, y, state == TAKEN);
            if last != Some(now) {
                last = Some(now);
                link.send(Msg::Picked(last));
            }
            if state == TAKEN {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        STATE.store(IDLE, SeqCst);
    });
}
