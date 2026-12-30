//! Optional UAC-approved Win and Alt+Tab routing. This process never loads the
//! shell or reads its settings. Only fixed shortcuts reach the normal process.
use super::*;
use crate::{util, wins};
use std::cell::Cell;
use windows::core::{w, Owned, HSTRING, PCWSTR};

const SESSION: PCWSTR = w!("Smooth.Switcher.Session");
const ROUTES: PCWSTR = w!("Smooth.Shortcuts.Enabled");
const START_ENABLED: usize = 1;
const SWITCH_ENABLED: usize = 2;
pub const MESSAGE: u32 = WM_APP + 3;
const NEXT: usize = 1;
const PREVIOUS: usize = 2;
const DONE: usize = 3;
const CANCEL: usize = 4;
const READY: usize = 5;
const START: usize = 6;
static RUNNING: AtomicBool = AtomicBool::new(false);

pub(super) fn running() -> bool {
    RUNNING.load(Relaxed)
}

// Only the shell's UI thread owns the stop signal. The helper can wait on
// it and on the shell process, so neither disabling nor a crash needs polling.
thread_local! {
    static STOP: Cell<Option<Owned<HANDLE>>> = const { Cell::new(None) };
}

fn stop_name(pid: u32, token: isize) -> HSTRING {
    HSTRING::from(format!(r"Local\Smooth.Shortcuts.{pid}.{token}"))
}

fn session(host: HWND) -> isize {
    unsafe { GetPropW(host, SESSION).0 as isize }
}

fn routes(host: HWND) -> usize {
    unsafe { GetPropW(host, ROUTES).0 as usize }
}

fn enabled_routes(win: bool, their_start: bool, alt_tab: bool) -> usize {
    (if win && !their_start { START_ENABLED } else { 0 }) | (if alt_tab { SWITCH_ENABLED } else { 0 })
}

/// One request per opt-in or launch. Declining UAC keeps the ordinary hook
/// without asking again on every focus change.
pub fn configure(host: isize, enabled: bool) {
    let window = util::hwnd(host);
    let active = session(window) != 0;
    let requested = enabled_routes(WIN.load(Relaxed) || WIN_ONLY.load(Relaxed), THEIR_START.load(Relaxed), ALT_TAB.load(Relaxed));
    if !enabled || requested == 0 {
        if !active {
            return;
        }
        let _ = unsafe { RemovePropW(window, SESSION) };
        let _ = unsafe { RemovePropW(window, ROUTES) };
        RUNNING.store(false, Relaxed);
        if let Some(stop) = STOP.take() {
            let _ = unsafe { SetEvent(*stop) };
        }
        return;
    }
    // A change to one shortcut does not require another approval for the other.
    if active {
        if routes(window) != requested {
            let _ = unsafe { SetPropW(window, ROUTES, Some(HANDLE(requested as _))) };
        }
        return;
    }
    if wins::elevated(std::process::id()) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let token = (unsafe { GetTickCount64() } as isize).max(1);
    let Ok(stop) = (unsafe { CreateEventW(None, true, false, &stop_name(std::process::id(), token)).map(|h| Owned::new(h)) }) else { return };
    if unsafe { SetPropW(window, ROUTES, Some(HANDLE(requested as _))) }.is_err() {
        return;
    }
    if unsafe { SetPropW(window, SESSION, Some(HANDLE(token as _))) }.is_err() {
        let _ = unsafe { RemovePropW(window, ROUTES) };
        return;
    }
    STOP.set(Some(stop));
    let args = format!("--switch-helper {host} {token}");
    util::thread("ask for shortcuts", move || {
        util::run(&exe.to_string_lossy(), &args, true);
    });
}

/// Only the main process interprets commands and chooses which window to show.
pub fn receive(host: isize, token: isize, action: usize) -> Option<Key> {
    if token == 0 || token != session(util::hwnd(host)) {
        return None;
    }
    match action {
        READY => {
            RUNNING.store(true, Relaxed);
            None
        }
        START if routes(util::hwnd(host)) & START_ENABLED != 0 => Some(Key::Win),
        NEXT | PREVIOUS if routes(util::hwnd(host)) & SWITCH_ENABLED != 0 => {
            SWITCHING.store(true, Relaxed);
            Some(Key::Switch(action == PREVIOUS))
        }
        DONE if SWITCHING.load(Relaxed) => Some(Key::SwitchDone),
        CANCEL if SWITCHING.load(Relaxed) => Some(Key::SwitchKey(VK_ESCAPE.0)),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Target {
    host: HWND,
    token: isize,
    pid: u32,
}
impl Target {
    fn live(self) -> bool {
        session(self.host) == self.token && wins::pid(self.host) == self.pid
    }
    fn send(self, action: usize) -> bool {
        self.live() && unsafe { PostMessageW(Some(self.host), MESSAGE, WPARAM(action), LPARAM(self.token)) }.is_ok()
    }
    fn enabled(self, flag: usize) -> bool {
        self.live() && routes(self.host) & flag != 0
    }
}

/// Observe only the Win modifier. Windows must receive both edges for shortcuts
/// like Win+E. Any other press cancels the standalone tap, including a second Win.
#[derive(Default, Clone, Copy)]
struct WinTap {
    down: u8,
    alone: bool,
}

impl WinTap {
    fn step(&mut self, key: VIRTUAL_KEY, down: bool, eligible: impl FnOnce() -> bool) -> bool {
        let side = match key {
            VK_LWIN => 1,
            VK_RWIN => 2,
            _ => {
                if down {
                    self.alone = false;
                }
                return false;
            }
        };
        if down {
            if self.down & side == 0 {
                self.alone = self.down == 0 && eligible();
                self.down |= side;
            }
            return false;
        }
        if self.down & side == 0 {
            return false;
        }
        self.down &= !side;
        self.down == 0 && std::mem::take(&mut self.alone)
    }
}

pub(super) fn admin_foreground() -> bool {
    let front = unsafe { GetForegroundWindow() };
    wins::token_elevated(wins::pid(front)) == Some(true) && !wins::front_is_locked()
}

thread_local! {
    static TARGET: Cell<Option<Target>> = const { Cell::new(None) };
    static WIN_TAP: Cell<WinTap> = const { Cell::new(WinTap { down: 0, alone: false }) };
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static TAB_DOWN: Cell<bool> = const { Cell::new(false) };
}

fn route(target: Target, key: VIRTUAL_KEY, down: bool, alt: bool) -> bool {
    let mut tap = WIN_TAP.get();
    let start = tap.step(key, down, || !alt && !held(&[VK_CONTROL, VK_SHIFT, VK_MENU]) && target.enabled(START_ENABLED) && admin_foreground());
    WIN_TAP.set(tap);
    if start && target.enabled(START_ENABLED) {
        // Cancel native Start before delivering the physical release, using the
        // same unassigned key as the ordinary hook. No focus handoff while held.
        if mask_key() {
            let _ = unsafe { AllowSetForegroundWindow(target.pid) };
            target.send(START);
        }
        return false;
    }
    match key {
        VK_TAB if !down => TAB_DOWN.replace(false),
        VK_TAB if alt => {
            if !ACTIVE.get() && (held(&[VK_CONTROL, VK_LWIN, VK_RWIN]) || !target.enabled(SWITCH_ENABLED) || !admin_foreground()) {
                return false;
            }
            let sent = target.send(if held(&[VK_SHIFT]) { PREVIOUS } else { NEXT });
            ACTIVE.set(sent);
            TAB_DOWN.set(sent);
            sent
        }
        VK_LMENU | VK_RMENU | VK_MENU if !down && ACTIVE.replace(false) => {
            target.send(DONE);
            false
        }
        VK_ESCAPE | VK_RETURN if down && ACTIVE.replace(false) => target.send(if key == VK_ESCAPE { CANCEL } else { DONE }),
        _ => false,
    }
}

unsafe extern "system" fn shortcut(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if k.dwExtraInfo != OURS && TARGET.get().is_some_and(|t| route(t, VIRTUAL_KEY(k.vkCode as u16), down, k.flags.contains(LLKHF_ALTDOWN))) {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Entered before any regular shell initialization. The only permitted peer
/// is a live Smooth host running this exact executable.
pub fn run(host: isize, token: isize) {
    let host = util::hwnd(host);
    let target = Target { host, token, pid: wins::pid(host) };
    let me = std::process::id();
    if token == 0 || !target.live() || wins::class(host) != "SmoothShellHost" || wins::token_elevated(me) != Some(true) || wins::token_elevated(target.pid) != Some(false) {
        return;
    }
    let Some(path) = util::process_path(me) else { return };
    if !util::process_path(target.pid).is_some_and(|p| path.eq_ignore_ascii_case(&p)) {
        return;
    }
    unsafe {
        let Ok(parent) = OpenProcess(PROCESS_SYNCHRONIZE, false, target.pid).map(|h| Owned::new(h)) else { return };
        let Ok(stop) = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &stop_name(target.pid, token)).map(|h| Owned::new(h)) else { return };
        let handles = [*parent, *stop];
        TARGET.set(Some(target));
        let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(shortcut), None, 0) else { return };
        if target.send(READY) {
            let mut msg = MSG::default();
            while target.live() {
                // Check for a missed Alt release only while switching.
                let timeout = if ACTIVE.get() { 250 } else { INFINITE };
                let wake = MsgWaitForMultipleObjectsEx(Some(&handles), timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                if wake == WAIT_TIMEOUT && ACTIVE.get() && !held(&[VK_MENU]) {
                    ACTIVE.set(false);
                    target.send(DONE);
                } else if wake.0 == WAIT_OBJECT_0.0 + handles.len() as u32 {
                    if PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() && msg.message == WM_QUIT {
                        break;
                    }
                } else if wake != WAIT_TIMEOUT {
                    break;
                }
            }
        }
        let _ = UnhookWindowsHookEx(hook);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabling_signals_the_helper_without_a_timer() {
        unsafe {
            let name = stop_name(std::process::id(), -1);
            let stop = Owned::new(CreateEventW(None, true, false, &name).unwrap());
            let peer = Owned::new(OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &name).unwrap());
            assert_eq!(WaitForSingleObject(*peer, 0), WAIT_TIMEOUT);
            SetEvent(*stop).unwrap();
            assert_eq!(WaitForSingleObject(*peer, 0), WAIT_OBJECT_0);
        }
    }

    #[test]
    fn only_a_standalone_win_release_opens_start() {
        for win in [VK_LWIN, VK_RWIN] {
            let mut tap = WinTap::default();
            assert!(!tap.step(win, false, || unreachable!()));
            assert!(!tap.step(win, true, || true));
            assert!(tap.step(win, false, || unreachable!()), "quick tap");
            assert!(!tap.step(win, true, || true));
            assert!(!tap.step(win, true, || unreachable!()));
            assert!(tap.step(win, false, || unreachable!()), "repeats produce one toggle");
            assert!(!tap.step(win, false, || unreachable!()));
            assert!(!tap.step(win, true, || false));
            assert!(!tap.step(win, false, || unreachable!()), "ordinary window, disabled or modified");
            for key in [VK_E, VK_L, VK_TAB, VK_SHIFT, VK_CONTROL, VK_MENU, VK_SPACE, VK_X] {
                assert!(!tap.step(win, true, || true));
                assert!(!tap.step(key, true, || unreachable!()));
                assert!(!tap.step(key, false, || unreachable!()));
                assert!(!tap.step(win, true, || unreachable!()));
                assert!(!tap.step(win, false, || unreachable!()), "{key:?}");
            }
        }
        let mut tap = WinTap::default();
        for (key, down) in [(VK_LWIN, true), (VK_RWIN, true), (VK_LWIN, false), (VK_RWIN, false)] {
            assert!(!tap.step(key, down, || true));
        }
    }

    #[test]
    fn start_and_switcher_preferences_are_independent() {
        for alt in [false, true] {
            for win in [false, true] {
                for theirs in [false, true] {
                    let mask = enabled_routes(win, theirs, alt);
                    assert_eq!(mask & START_ENABLED != 0, win && !theirs);
                    assert_eq!(mask & SWITCH_ENABLED != 0, alt);
                }
            }
        }
    }

    #[test]
    fn commands_are_bound_to_the_live_window_and_session() {
        unsafe {
            let host = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None).unwrap();
            let peer = Target { host, token: 41, pid: std::process::id() };
            let id = host.0 as isize;
            assert!(!peer.send(NEXT));
            SetPropW(host, SESSION, Some(HANDLE(41 as _))).unwrap();
            SetPropW(host, ROUTES, Some(HANDLE(START_ENABLED as _))).unwrap();
            assert_eq!(receive(id, 41, NEXT), None);
            assert_eq!(receive(id, 41, START), Some(Key::Win));
            assert_eq!(receive(id, 42, START), None);
            SetPropW(host, ROUTES, Some(HANDLE(SWITCH_ENABLED as _))).unwrap();
            assert_eq!(receive(id, 41, START), None);
            SetPropW(host, ROUTES, Some(HANDLE((SWITCH_ENABLED | START_ENABLED) as _))).unwrap();
            assert!(!Target { pid: 0, ..peer }.send(PREVIOUS));
            assert_eq!(receive(id, 42, NEXT), None);
            assert_eq!(receive(id, 41, 99), None);
            for (action, expected) in [(START, Key::Win), (NEXT, Key::Switch(false)), (PREVIOUS, Key::Switch(true)), (CANCEL, Key::SwitchKey(VK_ESCAPE.0)), (DONE, Key::SwitchDone)] {
                assert!(peer.send(action));
                let mut msg = MSG::default();
                assert!(PeekMessageW(&mut msg, Some(host), MESSAGE, MESSAGE, PM_REMOVE).as_bool());
                assert_eq!(receive(id, msg.lParam.0, msg.wParam.0), Some(expected));
            }
            SWITCHING.store(false, Relaxed);
            assert_eq!(receive(id, 41, DONE), None);
            assert!(!route(peer, VK_TAB, true, false));
            assert!(!route(peer, VK_ESCAPE, true, false));
            assert!(!route(peer, VK_A, true, true));
            RemovePropW(host, SESSION).unwrap();
            assert!(!peer.live());
            assert!(!peer.enabled(START_ENABLED));
            RemovePropW(host, ROUTES).unwrap();
            assert!(!peer.send(NEXT));
            DestroyWindow(host).unwrap();
        }
    }
}
