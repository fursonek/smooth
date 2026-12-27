//! New windows are held back for a moment, so that they can come out of their icon.
//!
//! Only Explorer can hide a window of another program without that program noticing. It does so with
//! those on other virtual desktops, and is asked here to do the same for a new one.
// The names of the methods come from Windows.
#![allow(non_snake_case)]
use crate::util::{hwnd, id};
use crate::{wins, Post};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::OnceLock;
use std::thread::Thread;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const IMMERSIVE_SHELL: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
/// On a window that is held back, so that the guard finds it if we end before it is shown.
const MARK: PCWSTR = w!("SmoothHeld");
/// Whatever happens, no window is kept from its user for longer.
const LONGEST: Duration = Duration::from_secs(1);

// Not in the documentation. Only what is called has its real arguments.
#[interface("1841c6d7-4f9d-42c0-af41-8747538f10e5")]
unsafe trait IApplicationViewCollection: IUnknown {
    fn GetViews(&self) -> HRESULT;
    fn GetViewsByZOrder(&self) -> HRESULT;
    fn GetViewsByAppUserModelId(&self) -> HRESULT;
    fn GetViewForHwnd(&self, win: HWND, view: *mut Option<IApplicationView>) -> HRESULT;
}
#[interface("372e1d3b-38d3-42e4-a15b-8ab2b178f513")]
unsafe trait IApplicationView: IUnknown {
    fn GetIids(&self) -> HRESULT;
    fn GetRuntimeClassName(&self) -> HRESULT;
    fn GetTrustLevel(&self) -> HRESULT;
    fn SetFocus(&self) -> HRESULT;
    fn SwitchTo(&self) -> HRESULT;
    fn TryInvokeBack(&self) -> HRESULT;
    fn GetThumbnailWindow(&self) -> HRESULT;
    fn GetMonitor(&self) -> HRESULT;
    fn GetVisibility(&self) -> HRESULT;
    fn SetCloak(&self, kind: i32, how: i32) -> HRESULT;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// This window is open and nobody sees it. It waits for `release`.
    Held(isize),
    /// It is on the screen now.
    Shown,
}

/// Is there anything for windows to come out of?
pub static WANTED: AtomicBool = AtomicBool::new(false);
/// One at a time. Others that open meanwhile do it the way Windows does.
static HELD: AtomicIsize = AtomicIsize::new(0);
static RELEASED: AtomicBool = AtomicBool::new(false);
static WORKER: OnceLock<Thread> = OnceLock::new();

pub fn held() -> isize {
    HELD.load(SeqCst)
}
pub fn release() {
    RELEASED.store(true, SeqCst);
    wake();
}
fn wake() {
    if let Some(t) = WORKER.get() {
        t.unpark();
    }
}
/// A window has appeared.
pub(crate) fn appeared(h: HWND) {
    if WANTED.load(SeqCst) && WORKER.get().is_some() && wins::opens(h) && HELD.compare_exchange(0, id(h), SeqCst, SeqCst).is_ok() {
        wake();
    }
}

/// Explorer shows a window once more when it gets to know it, which can be after we have hidden it.
pub(crate) fn uncloaked(h: HWND) {
    if id(h) == held() {
        wake();
    }
}

/// Explorer may hang, so all of this has a thread to itself, which sleeps until a window opens.
pub fn watch(post: Post<Step>) {
    crate::util::thread("opening", move || {
        let _ = WORKER.set(std::thread::current());
        loop {
            let h = held();
            if h == 0 {
                std::thread::park();
                continue;
            }
            RELEASED.store(false, SeqCst);
            if let Some(view) = hide(hwnd(h)) {
                post(Step::Held(h));
                let end = Instant::now() + LONGEST;
                while !RELEASED.load(SeqCst) && Instant::now() < end {
                    if !wins::cloaked(hwnd(h)) {
                        unsafe {
                            let _ = view.SetCloak(1, 2);
                        }
                    }
                    std::thread::park_timeout(end.saturating_duration_since(Instant::now()));
                }
                show(hwnd(h), &view);
                post(Step::Shown);
            }
            HELD.store(0, SeqCst);
        }
    });
}

fn view(h: HWND) -> Option<IApplicationView> {
    unsafe {
        let shell: IServiceProvider = CoCreateInstance(&IMMERSIVE_SHELL, None, CLSCTX_LOCAL_SERVER).ok()?;
        let all: IApplicationViewCollection = shell.QueryService(&IApplicationViewCollection::IID).ok()?;
        // Explorer hears of a new window at the same time as we do.
        (0..10).find_map(|_| {
            let mut v = None;
            let _ = all.GetViewForHwnd(h, &mut v);
            if v.is_none() {
                std::thread::sleep(Duration::from_millis(2));
            }
            v
        })
    }
}
fn hide(h: HWND) -> Option<IApplicationView> {
    unsafe {
        let view = view(h)?;
        SetPropW(h, MARK, Some(HANDLE(1 as _))).ok()?;
        if view.SetCloak(1, 2).is_ok() && wins::cloaked(h) {
            return Some(view);
        }
        show(h, &view);
        None
    }
}
fn show(h: HWND, view: &IApplicationView) {
    unsafe {
        let _ = view.SetCloak(1, 0);
        let _ = RemovePropW(h, MARK);
    }
}
/// For the guard: show what was still held back.
pub fn rescue() {
    unsafe extern "system" fn look(h: HWND, _: LPARAM) -> BOOL {
        unsafe {
            if !GetPropW(h, MARK).is_invalid() {
                if let Some(v) = view(h) {
                    show(h, &v);
                }
            }
        }
        true.into()
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = EnumWindows(Some(look), LPARAM(0));
    }
}
