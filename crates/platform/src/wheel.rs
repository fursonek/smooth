//! Optional low-level mouse wheel hook for adjusting volume across the full bar edge (including gaps between floating islands).
//! Left/right clicks and mouse movement are never intercepted.
use crate::Post;
use std::cell::RefCell;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Desktop pixel rectangle `(left, top, right, bottom)` where an unclaimed wheel event changes volume.
pub type Zone = (i32, i32, i32, i32);

static ZONES: OnceLock<Mutex<Vec<Zone>>> = OnceLock::new();

fn zones() -> &'static Mutex<Vec<Zone>> {
    ZONES.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn set_zones(rects: Vec<Zone>) {
    if let Ok(mut g) = zones().lock() {
        *g = rects;
    }
}

thread_local! {
    static POST: RefCell<Option<Post<i32>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && w.0 as u32 == WM_MOUSEWHEEL {
        let info = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) };
        let (x, y) = (info.pt.x, info.pt.y);
        let hit = zones().try_lock().is_ok_and(|z| z.iter().any(|&(l, t, r, b)| x >= l && x < r && y >= t && y < b));
        if hit {
            // Let Smooth's own input windows handle wheel events over islands/panels to avoid double-stepping.
            let target = unsafe { WindowFromPoint(info.pt) };
            let mut pid = 0u32;
            if !target.is_invalid() {
                unsafe { GetWindowThreadProcessId(target, Some(&mut pid)) };
            }
            if pid != unsafe { GetCurrentProcessId() } {
                let delta = ((info.mouseData >> 16) as i16) as i32;
                if delta != 0 {
                    POST.with_borrow(|p| {
                        if let Some(post) = p {
                            post(delta);
                        }
                    });
                    return LRESULT(1);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

pub struct Watch {
    thread_id: u32,
}

impl Drop for Watch {
    fn drop(&mut self) {
        set_zones(Vec::new());
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn watch(post: Post<i32>) -> Option<Watch> {
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("edge wheel", move || {
        let tid = unsafe { GetCurrentThreadId() };
        POST.with_borrow_mut(|p| *p = Some(post));
        let h = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(hook), None, 0) };
        let Ok(h) = h else {
            let _ = tx.send(None);
            POST.with_borrow_mut(|p| *p = None);
            return;
        };
        let _ = tx.send(Some(tid));
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {}
        unsafe {
            let _ = UnhookWindowsHookEx(h);
        }
        POST.with_borrow_mut(|p| *p = None);
    });
    rx.recv().ok()?.map(|thread_id| Watch { thread_id })
}
