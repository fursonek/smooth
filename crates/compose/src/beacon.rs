//! Keeps covered Chromium and Electron windows painting while we show live pictures of them.
//!
//! Chromium stops painting a window that is covered, unless a window of class `TaskListThumbnailWnd`
//! is on show, which is how it knows about the previews of the Windows taskbar. It learns that from
//! the events for SHOW and HIDE alone and remembers one yes or no, whichever window they came from.
//!
//! So every copy of Smooth has one such window that nobody can see, shown exactly while it has
//! pictures. The HIDE of one copy also counts for the others, so it asks those that are still on
//! show to say so again. Each window is only ever changed by its own thread and nobody waits for
//! anybody: whatever the order, a window that is on show has the last word.
//!
//! Only the taskbar of Windows does not know about this. If its own preview goes away while ours is
//! open, which takes `--try`, ours may stand still until it is opened again.
use std::cell::Cell;
use std::sync::LazyLock;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("TaskListThumbnailWnd");
/// Registered, because the taskbar has windows of this class too and must not take it for something else.
static SAY_AGAIN: LazyLock<u32> = LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("SmoothPreviewBeacon")) });

thread_local! {
    static WINDOW: Cell<Option<HWND>> = const { Cell::new(None) };
    static HOLDERS: Cell<usize> = const { Cell::new(0) };
}

/// Covered windows keep painting while one of these exists. Every screen with pictures has its own.
pub struct Beacon(HWND);

impl Beacon {
    pub fn hold() -> Option<Beacon> {
        if WINDOW.get().is_none() {
            WINDOW.set(create());
        }
        let win = WINDOW.get()?;
        HOLDERS.set(HOLDERS.get() + 1);
        if HOLDERS.get() == 1 {
            show(win);
        }
        Some(Beacon(win))
    }
}

impl Drop for Beacon {
    fn drop(&mut self) {
        HOLDERS.set(HOLDERS.get() - 1);
        if HOLDERS.get() == 0 {
            hide(self.0);
            wake_others();
        }
    }
}

/// After a copy has ended, however that happened: take back what its window said. Chromium looks up
/// the class of a window a little after the event, so ours stays for that long.
pub fn reset(stay: Duration) {
    unsafe {
        let Some(win) = create() else { return };
        // Only what is on show can be hidden.
        show(win);
        hide(win);
        wake_others();
        // Answer messages meanwhile, or a program that sends one to every window has to wait for us.
        if SetTimer(Some(win), 1, stay.as_millis() as u32, None) == 0 {
            std::thread::sleep(stay);
        } else {
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 && (msg.message, msg.hwnd) != (WM_TIMER, win) {
                DispatchMessageW(&msg);
            }
        }
        let _ = DestroyWindow(win);
    }
}

fn show(win: HWND) {
    let _ = unsafe { ShowWindow(win, SW_SHOWNOACTIVATE) };
}
fn hide(win: HWND) {
    let _ = unsafe { ShowWindow(win, SW_HIDE) };
}
/// Ask everybody who is still on show to say so again. Must follow every `hide`.
fn wake_others() {
    unsafe extern "system" fn ask(win: HWND, _: LPARAM) -> BOOL {
        unsafe {
            let mut class = [0; 32];
            if IsWindowVisible(win).as_bool() && GetClassNameW(win, &mut class) as usize == CLASS.len() && class.starts_with(CLASS.as_wide()) {
                let _ = PostMessageW(Some(win), *SAY_AGAIN, WPARAM(0), LPARAM(0));
            }
        }
        true.into()
    }
    let _ = unsafe { EnumWindows(Some(ask), LPARAM(0)) };
}

unsafe extern "system" fn proc(win: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg == *SAY_AGAIN {
            // It may have been hidden since it was asked. Showing what is on show says nothing.
            if IsWindowVisible(win).as_bool() {
                hide(win);
                show(win);
            }
            return LRESULT(0);
        }
        if msg == WM_CLOSE {
            // `taskkill` without `/F` sends it to every window. This one ends with its thread.
            return LRESULT(0);
        }
        DefWindowProcW(win, msg, w, l)
    }
}

fn create() -> Option<HWND> {
    unsafe {
        let here = GetModuleHandleW(None).ok()?;
        // It may be there already. Whether it can be used shows in the next step.
        RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: here.into(), lpszClassName: CLASS, ..Default::default() });
        let style = WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE;
        let win = CreateWindowExW(style, CLASS, None, WS_POPUP, 0, 0, 1, 1, None, None, Some(here.into()), None).ok()?;
        let _ = SetLayeredWindowAttributes(win, COLORREF(0), 0, LWA_ALPHA);
        // A copy that runs as administrator would not hear the others.
        let _ = ChangeWindowMessageFilterEx(win, *SAY_AGAIN, MSGFLT_ALLOW, None);
        Some(win)
    }
}

/// With real windows and real events: each window stands for a copy of Smooth, and a hook like the
/// one in Chromium listens. Messages are only delivered in `expect`, so a test decides what overlaps.
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows::Win32::UI::Accessibility::*;

    thread_local! {
        static PAINTING: Cell<bool> = const { Cell::new(false) };
    }

    struct Chromium(HWINEVENTHOOK);
    impl Chromium {
        fn new() -> Chromium {
            unsafe extern "system" fn heard(_: HWINEVENTHOOK, event: u32, win: HWND, object: i32, _: i32, _: u32, _: u32) {
                let mut class = [0; 32];
                let n = unsafe { GetClassNameW(win, &mut class) } as usize;
                if object == OBJID_WINDOW.0 && class[..n] == *unsafe { CLASS.as_wide() } {
                    PAINTING.set(event == EVENT_OBJECT_SHOW);
                }
            }
            let hook = unsafe { SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE, None, Some(heard), GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_OUTOFCONTEXT) };
            assert!(!hook.is_invalid());
            Chromium(hook)
        }
        /// Deliver everything that is on its way. A slow computer gets more time.
        #[track_caller]
        fn expect(&self, painting: bool) {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                let mut msg = MSG::default();
                while unsafe { MsgWaitForMultipleObjects(None, false, 100, QS_ALLINPUT) } == WAIT_OBJECT_0 {
                    while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                        unsafe { DispatchMessageW(&msg) };
                    }
                }
                if PAINTING.get() == painting {
                    return;
                }
                assert!(Instant::now() < until, "covered windows should be painting: {painting}");
            }
        }
    }
    impl Drop for Chromium {
        fn drop(&mut self) {
            // The real ones on this computer have to hear the last HIDE as well.
            if !std::thread::panicking() {
                self.expect(false);
            }
            let _ = unsafe { UnhookWinEvent(self.0) };
        }
    }

    fn close(win: HWND) {
        hide(win);
        wake_others();
    }

    #[test]
    fn screens_share_one_window() {
        let chromium = Chromium::new();
        let one = Beacon::hold().unwrap();
        let two = Beacon::hold().unwrap();
        drop(one);
        chromium.expect(true);
        drop(two);
        chromium.expect(false);
        let _again = Beacon::hold().unwrap();
        chromium.expect(true);
    }

    #[test]
    fn copies_do_not_put_each_other_to_sleep() {
        let chromium = Chromium::new();
        let (a, b) = (create().unwrap(), create().unwrap());
        show(a);
        show(b);
        close(a);
        chromium.expect(true);
        // The question is on its way to b, which closes first and stays closed.
        show(a);
        close(a);
        close(b);
        chromium.expect(false);
        // b opens between the two halves of a closing.
        show(a);
        hide(a);
        show(b);
        wake_others();
        chromium.expect(true);
        close(b);
        chromium.expect(false);
        show(a);
        chromium.expect(true);
        close(a);
    }

    #[test]
    fn a_killed_copy_is_cleaned_up_without_disturbing_the_other() {
        let chromium = Chromium::new();
        let (a, b) = (create().unwrap(), create().unwrap());
        let kill = |win| unsafe { DestroyWindow(win) }.unwrap();
        let stay = Duration::from_millis(50);
        show(a);
        show(b);
        kill(a);
        reset(stay);
        chromium.expect(true);
        // Gone before anybody could ask for its class, so nobody has noticed.
        kill(b);
        chromium.expect(true);
        reset(stay);
        chromium.expect(false);
    }
}
