//! The little window in which Windows shows how bright the screen is. Its keys never reach a program, so it
//! cannot be kept from opening, and once it is open it has been seen. So it is kept transparent, and only
//! becomes visible when it turns out to show something else, such as flight mode.
use crate::wins::class;
use crate::Post;
use smooth_core::bubble::{veiled, Veiled};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

windows::core::link!("user32.dll" "system" fn GetWindowBand(h: HWND, band: *mut u32) -> BOOL);

const CLASS: PCWSTR = w!("XamlExplorerHostIslandWindow");
/// The layer above everything, where only these indicators are.
const LAYER: u32 = 18;
/// Windows may tell of the change a little after it opened the window.
const DOUBT: u32 = 150;
const LOOK: u32 = WM_APP + 1;

static THREAD: AtomicU32 = AtomicU32::new(0);
static VEIL: AtomicBool = AtomicBool::new(false);
static LEVEL: AtomicU8 = AtomicU8::new(50);
static TOLD: Mutex<Option<Instant>> = Mutex::new(None);
thread_local! {
    static TIMER: Cell<usize> = const { Cell::new(0) };
}

fn ours(h: HWND) -> bool {
    let mut band = 0;
    unsafe { GetWindowBand(h, &mut band).as_bool() && band == LAYER }
}
fn all() -> Vec<HWND> {
    let (mut v, mut last) = (vec![], None);
    while let Ok(h) = unsafe { FindWindowExW(None, last, CLASS, None) } {
        if ours(h) {
            v.push(h);
        }
        last = Some(h);
    }
    v
}
/// How much of a window of Explorer can be seen. Waits for Explorer.
fn alpha(h: HWND, a: u8) {
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE);
        if ex & WS_EX_LAYERED.0 as i32 == 0 {
            if a == 255 {
                return;
            }
            SetWindowLongW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as i32);
        }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), a, LWA_ALPHA);
    }
}
/// As Windows made it. Safe to call at any time, from any process.
pub fn restore() {
    for h in all() {
        alpha(h, 255);
        unsafe {
            let ex = GetWindowLongW(h, GWL_EXSTYLE);
            SetWindowLongW(h, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as i32));
        }
    }
}

fn wake() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        let _ = unsafe { PostThreadMessageW(t, LOOK, WPARAM(0), LPARAM(0)) };
    }
}
/// Whether something of ours shows the brightness instead.
pub fn replace(on: bool) {
    if VEIL.swap(on, Relaxed) != on {
        wake();
    }
}
/// The brightness is now `level` percent; `changed` unless this is just how it was at the start.
pub fn told(level: u8, changed: bool) {
    LEVEL.store(level, Relaxed);
    if changed {
        *TOLD.lock().unwrap() = Some(Instant::now());
        wake();
    }
}
fn about(h: HWND) -> Veiled {
    let mut r = RECT::default();
    let k = unsafe {
        let _ = GetWindowRect(h, &mut r);
        GetDpiForWindow(h).max(96) as f32 / 96.0
    };
    let told = TOLD.lock().unwrap().map(|t: Instant| t.elapsed());
    veiled(told, LEVEL.load(Relaxed), ((r.right - r.left) as f32 / k, (r.bottom - r.top) as f32 / k))
}
/// Closed, it opens anew with the next key, and that can be heard.
fn close(h: HWND) {
    let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
}

unsafe extern "system" fn hook(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj != OBJID_WINDOW.0 || child != 0 || !VEIL.load(Relaxed) || class(h) != "XamlExplorerHostIslandWindow" || !ours(h) {
        return;
    }
    alpha(h, 0);
    if ev == EVENT_OBJECT_SHOW {
        if about(h) == Veiled::Close {
            close(h);
        } else {
            TIMER.set(unsafe { SetTimer(None, TIMER.get(), DOUBT, None) });
        }
    }
}

/// Runs on its own thread; costs nothing while nothing happens. `post` hears of keys that changed nothing.
pub fn watch(post: Post<u8>) {
    crate::util::thread("indicator", move || unsafe {
        THREAD.store(windows::Win32::System::Threading::GetCurrentThreadId(), Relaxed);
        SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let look = || {
            if !VEIL.load(Relaxed) {
                return restore();
            }
            for h in all() {
                if !IsWindowVisible(h).as_bool() {
                    alpha(h, 0);
                } else if about(h) == Veiled::Close {
                    alpha(h, 0);
                    close(h);
                }
            }
        };
        look();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            match m.message {
                LOOK => look(),
                WM_TIMER if m.hwnd.is_invalid() => {
                    let _ = KillTimer(None, m.wParam.0);
                    TIMER.set(0);
                    for h in all().into_iter().filter(|h| VEIL.load(Relaxed) && IsWindowVisible(*h).as_bool()) {
                        match about(h) {
                            Veiled::Close => close(h),
                            Veiled::CloseAndSay => {
                                close(h);
                                post(LEVEL.load(Relaxed));
                            }
                            Veiled::Show => alpha(h, 255),
                        }
                    }
                }
                _ => {
                    DispatchMessageW(&m);
                }
            }
        }
    });
}
