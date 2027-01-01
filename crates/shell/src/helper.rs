//! A second copy of us that runs as administrator and does nothing but hear the keys. While a program with those rights is in
//! front, Windows keeps them from a normal one. It is told which shortcuts are ours, and tells which one was pressed. It opens
//! nothing and takes no other wish: whatever asks it could be any program.
use crate::win::{push, Ev};
use smooth_platform::keys::{self, Key};
use smooth_platform::util::{self, hwnd, id};
use smooth_platform::wins;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The helper is there: its window and process. It heard a key: which one, and the number of the switch it belongs to.
/// And to the helper: the shortcuts that are ours, or 0 for none; or else the switch that is over, or `END`.
fn messages() -> [u32; 3] {
    static ALL: OnceLock<[u32; 3]> = OnceLock::new();
    *ALL.get_or_init(|| unsafe { [w!("SmoothKeysHere"), w!("SmoothKeysPressed"), w!("SmoothKeysWanted")].map(|n| RegisterWindowMessageW(n)) })
}
const PRESSED: u32 = WM_APP;
const END: isize = -1;

/// What the shell hears from the helper. Says whether the message was one of these.
pub fn heard(m: u32, w: WPARAM, l: LPARAM) -> bool {
    let [here, pressed, _] = messages();
    if m == here && here != 0 {
        push(Ev::Helper(w.0 as isize, l.0 as u32));
    } else if m == pressed && pressed != 0 {
        if let Some(k) = Key::unpack(w.0) {
            push(Ev::Pressed(k, l.0));
        }
    } else {
        return false;
    }
    true
}
/// Whether the window belongs to that process, and the process to an administrator.
pub fn valid(h: isize, pid: u32) -> bool {
    pid != 0 && wins::pid(hwnd(h)) == pid && wins::elevated(pid)
}
/// Start it, unless Windows is still asking. That takes as long as the user does, and `refused` hears of a no.
pub fn begin(refused: impl FnOnce() + Send + 'static) {
    static ASKING: AtomicBool = AtomicBool::new(false);
    if !ASKING.swap(true, Relaxed) {
        util::thread("helper", move || {
            let started = util::run_raised(&format!("--keys {}", std::process::id()));
            ASKING.store(false, Relaxed);
            if !started {
                refused();
            }
        });
    }
}
fn tell(helper: isize, w: usize, l: isize) {
    let _ = unsafe { PostMessageW(Some(hwnd(helper)), messages()[2], WPARAM(w), LPARAM(l)) };
}
/// Which shortcuts are ours now, if any.
pub fn want(helper: isize, any: bool) {
    tell(helper, if any { keys::switches() } else { 0 }, 0);
}
/// The switcher is closed. The user may have opened it once more by now, so it is said which one.
pub fn switched(helper: isize, which: isize) {
    if which > 0 {
        tell(helper, 0, which);
    }
}
pub fn end(helper: isize) {
    tell(helper, 0, END);
}

thread_local!(static SHELL: Cell<(isize, u32)> = const { Cell::new((0, 0)) });
thread_local!(static SWITCH: Cell<isize> = const { Cell::new(0) });

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let [_, pressed, wanted] = messages();
        let (shell, pid) = SHELL.get();
        match m {
            PRESSED => {
                let k = Key::unpack(w.0);
                let switch = matches!(k, Some(Key::Switch(_) | Key::SwitchApp(_)));
                if switch {
                    SWITCH.set(SWITCH.get() + 1);
                }
                if !matches!(k, Some(Key::VolumeUp | Key::VolumeDown | Key::Mute | Key::Language | Key::Lock(..) | Key::Snip)) {
                    // The right to come to the front is with whoever sent the last input, and can be passed on.
                    SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
                    let _ = AllowSetForegroundWindow(pid);
                }
                let _ = PostMessageW(Some(hwnd(shell)), pressed, w, LPARAM(if switch { SWITCH.get() } else { 0 }));
            }
            _ if m == wanted && wanted != 0 => match l.0 {
                END => PostQuitMessage(0),
                0 if w.0 == 0 => keys::stop(),
                0 => {
                    keys::set_switches(w.0);
                    let us = id(h);
                    keys::start(Arc::new(move |k: Key| {
                        // Before the shell hears of it, so that the next Alt+Tab is a new one.
                        if k == Key::SwitchDone {
                            keys::SWITCHING.store(false, Relaxed);
                        }
                        let _ = PostMessageW(Some(hwnd(us)), PRESSED, WPARAM(k.pack()), LPARAM(0));
                    }));
                }
                which if which == SWITCH.get() => keys::SWITCHING.store(false, Relaxed),
                _ => {}
            },
            WM_CLOSE => PostQuitMessage(0),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

/// The helper itself. Ends with the shell it belongs to.
pub fn run(pid: u32) -> Result<()> {
    unsafe {
        let shell = crate::win::host_of(pid).ok_or(Error::empty())?;
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid)?.0 as isize;
        SHELL.set((shell, pid));
        let hi = GetModuleHandleW(None)?;
        let name = w!("SmoothKeys");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: name, ..Default::default() });
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, name, None, WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None)?;
        ChangeWindowMessageFilterEx(h, messages()[2], MSGFLT_ALLOW, None)?;
        let us = id(h);
        util::thread("shell", move || {
            WaitForSingleObject(HANDLE(process as _), INFINITE);
            let _ = PostMessageW(Some(hwnd(us)), WM_CLOSE, WPARAM(0), LPARAM(0));
        });
        PostMessageW(Some(hwnd(shell)), messages()[0], WPARAM(us as usize), LPARAM(std::process::id() as isize))?;
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        keys::stop();
        Ok(())
    }
}
