//! Desktop context menus and folder double-clicks, without injecting code into Explorer.
//! The mouse hook must return immediately: Shell/MSAA and filesystem calls can hang
//! on the Explorer thread (or a network-redirected Desktop). An independent STA
//! worker resolves the cursor ahead of time. Unverified/stale points pass natively.
use crate::{fs::DesktopTarget, Post};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex, Once};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{AccessibleObjectFromPoint, IAccessible, ROLE_SYSTEM_CLIENT, ROLE_SYSTEM_LIST, ROLE_SYSTEM_LISTITEM, ROLE_SYSTEM_PANE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub static ENABLED: AtomicBool = AtomicBool::new(false);
/// When true, double-clicking a folder or Recycle Bin opens Smooth Files instead of Explorer.
pub static INTERCEPT_OPEN: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
static STARTING: AtomicBool = AtomicBool::new(false);

const OURS: usize = 0x534d_444b;
const POLL: Duration = Duration::from_millis(35);
const REFRESH: Duration = Duration::from_millis(150);
const MAX_AGE: Duration = Duration::from_millis(250);

#[derive(Clone, Debug)]
pub enum DesktopEvent {
    Menu(i32, i32, Option<DesktopTarget>),
    Open(DesktopTarget),
}

#[derive(Clone)]
struct Snapshot {
    pt: POINT,
    // HWND wraps a raw pointer. Carry only its identity across threads.
    window: isize,
    sampled: Instant,
    // None means confirmed empty background. No snapshot means unknown.
    target: Option<DesktopTarget>,
}

impl Snapshot {
    fn matches(&self, pt: POINT, window: isize, now: Instant) -> bool {
        same_point(self.pt, pt) && self.window != 0 && self.window == window && now.saturating_duration_since(self.sampled) <= MAX_AGE
    }
}

static SNAPSHOT: Mutex<Option<Snapshot>> = Mutex::new(None);
static SAMPLER: Once = Once::new();

#[derive(Clone)]
struct Click {
    snapshot: Snapshot,
    time: u32,
    drag: (u32, u32),
}

impl Click {
    fn within_drag(&self, pt: POINT) -> bool {
        within(self.snapshot.pt, pt, self.drag)
    }

    fn matches_double(&self, next: &Self, ms: u32, distance: (u32, u32)) -> bool {
        self.snapshot.window == next.snapshot.window
            && self.snapshot.target.is_some()
            && self.snapshot.target == next.snapshot.target
            && next.time.wrapping_sub(self.time) <= ms
            && within(self.snapshot.pt, next.snapshot.pt, distance)
    }
}

struct RightClick {
    click: Click,
    dragged: bool,
}

enum Dispatch {
    Event(DesktopEvent),
    Native(POINT, isize),
}

#[derive(Default)]
struct HookState {
    right: Option<RightClick>,
    left_down: Option<Click>,
    last_left: Option<Click>,
    swallow_left: bool,
    dispatch: Option<mpsc::Sender<Dispatch>>,
    dispatcher_alive: Option<Arc<AtomicBool>>,
}

thread_local! {
    static STATE: RefCell<HookState> = RefCell::new(HookState::default());
}

fn same_point(a: POINT, b: POINT) -> bool {
    a.x == b.x && a.y == b.y
}

fn within(a: POINT, b: POINT, (dx, dy): (u32, u32)) -> bool {
    a.x.abs_diff(b.x) <= dx && a.y.abs_diff(b.y) <= dy
}

fn openable(target: &DesktopTarget) -> bool {
    matches!(target, DesktopTarget::RecycleBin | DesktopTarget::ThisPc | DesktopTarget::Item { is_dir: true, .. })
}

/// Whether the window ancestry belongs to the Windows desktop.
fn is_desktop_chain(class: &str, parent: &str, grand: &str) -> bool {
    let shell_parent = |s: &str| s == "Progman" || s == "WorkerW";
    (class == "SysListView32" && parent == "SHELLDLL_DefView" && shell_parent(grand)) || (class == "SHELLDLL_DefView" && shell_parent(parent)) || shell_parent(class)
}

unsafe fn class_of(h: HWND) -> String {
    if h.0.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 64];
    let n = GetClassNameW(h, &mut buf) as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// Called only off the hook. Verify that a similarly named WorkerW/Progman
/// really belongs to the shell, including on a secondary monitor.
unsafe fn is_desktop_window(h: HWND) -> bool {
    if h.0.is_null() {
        return false;
    }
    let mut owner = 0;
    let mut shell = 0;
    GetWindowThreadProcessId(h, Some(&mut owner));
    GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
    if shell == 0 || owner != shell {
        return false;
    }
    let p = GetParent(h).unwrap_or_default();
    let g = if p.0.is_null() { HWND::default() } else { GetParent(p).unwrap_or_default() };
    if is_desktop_chain(&class_of(h), &class_of(p), &class_of(g)) {
        return true;
    }
    let root = GetAncestor(h, GA_ROOT);
    let rc = class_of(root);
    rc == "Progman" || (rc == "WorkerW" && FindWindowExW(Some(root), None, windows::core::w!("SHELLDLL_DefView"), None).is_ok())
}

fn safe_icon_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['\\', '/', ':'])
}

#[derive(Debug, PartialEq, Eq)]
enum AccessibleHit {
    Icon,
    Background,
}

fn classify_accessible(child: i32, role: i32) -> Option<AccessibleHit> {
    if role == ROLE_SYSTEM_LISTITEM as i32 {
        Some(AccessibleHit::Icon)
    } else if child == 0 && [ROLE_SYSTEM_LIST, ROLE_SYSTEM_CLIENT, ROLE_SYSTEM_PANE].iter().any(|r| role == *r as i32) {
        Some(AccessibleHit::Background)
    } else {
        None
    }
}

/// Distinguish a positively identified list item or background from a failed
/// accessibility query. In particular, an unresolved icon is *not* background.
unsafe fn desktop_hit(pt: POINT) -> Option<Option<DesktopTarget>> {
    let mut acc: Option<IAccessible> = None;
    let mut child = VARIANT::default();
    AccessibleObjectFromPoint(pt, &mut acc, &mut child).ok()?;
    let a = acc?;
    let child_id = i32::try_from(&child).ok()?;
    let role = i32::try_from(&a.get_accRole(&child).ok()?).ok()?;
    match classify_accessible(child_id, role)? {
        AccessibleHit::Icon => {
            let name = a.get_accName(&child).ok()?.to_string();
            let name = name.trim();
            if !safe_icon_name(name) {
                return None;
            }
            crate::fs::resolve_desktop_item(name).map(Some)
        }
        AccessibleHit::Background => Some(None),
    }
}

unsafe fn cursor() -> Option<POINT> {
    let mut pt = POINT::default();
    GetCursorPos(&mut pt).ok()?;
    Some(pt)
}

fn clear_snapshot() {
    if let Ok(mut slot) = SNAPSHOT.lock() {
        *slot = None;
    }
}

fn active() -> bool {
    THREAD.load(Relaxed) != 0 && (ENABLED.load(Relaxed) || INTERCEPT_OPEN.load(Relaxed))
}

/// One process-lifetime sampler: if Explorer ever stalls the synchronous COM
/// call, avoid creating more blocked workers every time settings are toggled.
/// No cache lock is held across COM, filesystem, or other Shell calls.
fn start_sampler() {
    SAMPLER.call_once(|| {
        crate::util::sta_thread("desktop-resolver", move || unsafe {
            let mut last: Option<(POINT, isize, Instant)> = None;
            loop {
                if !active() {
                    clear_snapshot();
                    last = None;
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                let Some(pt) = cursor() else {
                    clear_snapshot();
                    std::thread::sleep(POLL);
                    continue;
                };
                let h = WindowFromPoint(pt);
                let window = h.0 as isize;
                let sampled = Instant::now();
                if last.is_some_and(|(p, w, t)| same_point(p, pt) && w == window && sampled.saturating_duration_since(t) < REFRESH) {
                    std::thread::sleep(POLL);
                    continue;
                }
                let thread = THREAD.load(Relaxed);
                last = Some((pt, window, sampled));
                // Invalidate a different point immediately; keep a still-fresh
                // sample of the same point usable while refreshing.
                if let Ok(mut slot) = SNAPSHOT.lock() {
                    if slot.as_ref().is_some_and(|s| !same_point(s.pt, pt) || s.window != window) {
                        *slot = None;
                    }
                }
                let resolved = is_desktop_window(h).then(|| desktop_hit(pt)).flatten();
                let snapshot = resolved.and_then(|target| {
                    (active() && THREAD.load(Relaxed) == thread && sampled.elapsed() <= MAX_AGE && cursor().is_some_and(|p| same_point(p, pt)) && WindowFromPoint(pt).0 as isize == window)
                        .then_some(Snapshot { pt, window, sampled, target })
                });
                if let Ok(mut slot) = SNAPSHOT.lock() {
                    *slot = snapshot;
                }
                std::thread::sleep(POLL);
            }
        });
    });
}

/// The only hit-test done by the hook is checking the current window identity
/// against the fresh, already-resolved point. Never wait on a cache writer.
unsafe fn verified(pt: POINT) -> Option<Snapshot> {
    let snapshot = {
        let slot = SNAPSHOT.try_lock().ok()?;
        let snapshot = slot.as_ref()?;
        // Reject a cache miss before copying the target or calling USER32.
        if !snapshot.matches(pt, snapshot.window, Instant::now()) {
            return None;
        }
        snapshot.clone()
    };
    snapshot.matches(pt, WindowFromPoint(pt).0 as isize, Instant::now()).then_some(snapshot)
}

unsafe fn drag_distance() -> (u32, u32) {
    (GetSystemMetrics(SM_CXDRAG).max(1) as u32, GetSystemMetrics(SM_CYDRAG).max(1) as u32)
}

fn dispatcher_ready(s: &HookState) -> bool {
    s.dispatcher_alive.as_ref().is_some_and(|t| t.load(Relaxed)) && s.dispatch.is_some()
}

fn dispatch(s: &HookState, job: Dispatch) -> bool {
    // std::sync::mpsc::Sender::send does not block; UI's Post closure runs only
    // on the dispatcher, where it can safely wait for its own application lock.
    dispatcher_ready(s) && s.dispatch.as_ref().is_some_and(|tx| tx.send(job).is_ok())
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && l.0 != 0 {
            let m = &*(l.0 as *const MSLLHOOKSTRUCT);
            let injected = (m.flags & LLMHF_INJECTED) != 0 || m.dwExtraInfo == OURS;
            if !injected {
                match w.0 as u32 {
                    WM_MOUSEMOVE => {
                        STATE.with_borrow_mut(|s| {
                            if s.left_down.as_ref().is_some_and(|c| !c.within_drag(m.pt)) {
                                s.left_down = None;
                            }
                            if let Some(r) = &mut s.right {
                                if !r.click.within_drag(m.pt) {
                                    r.dragged = true;
                                }
                            }
                        });
                    }
                    WM_LBUTTONDOWN => {
                        let candidate =
                            if INTERCEPT_OPEN.load(Relaxed) && GetAsyncKeyState(VK_SHIFT.0 as i32) >= 0 && GetAsyncKeyState(VK_CONTROL.0 as i32) >= 0 && GetAsyncKeyState(VK_MENU.0 as i32) >= 0 {
                                verified(m.pt).filter(|s| s.target.as_ref().is_some_and(openable)).map(|snapshot| Click { snapshot, time: m.time, drag: drag_distance() })
                            } else {
                                None
                            };
                        let eat = STATE.with_borrow_mut(|s| {
                            s.left_down = None;
                            if let Some(r) = &mut s.right {
                                r.dragged = true; // Chorded mouse buttons are not a single right click.
                            }
                            let previous = s.last_left.take();
                            let Some(next) = candidate else { return false };
                            let distance = ((GetSystemMetrics(SM_CXDOUBLECLK) / 2).max(1) as u32, (GetSystemMetrics(SM_CYDOUBLECLK) / 2).max(1) as u32);
                            let double = previous.is_some_and(|p| p.matches_double(&next, GetDoubleClickTime(), distance));
                            if double {
                                if let Some(target) = next.snapshot.target.clone() {
                                    if dispatch(s, Dispatch::Event(DesktopEvent::Open(target))) {
                                        s.swallow_left = true;
                                        return true;
                                    }
                                }
                                // Failed to queue the custom open: Windows gets its
                                // second click. Never replay or open a duplicate.
                                return false;
                            }
                            s.left_down = Some(next);
                            false
                        });
                        if eat {
                            return LRESULT(1);
                        }
                    }
                    WM_LBUTTONUP => {
                        let eat = STATE.with_borrow_mut(|s| {
                            if std::mem::take(&mut s.swallow_left) {
                                return true;
                            }
                            s.last_left = s.left_down.take().filter(|c| c.within_drag(m.pt) && WindowFromPoint(m.pt).0 as isize == c.snapshot.window);
                            false
                        });
                        if eat {
                            return LRESULT(1);
                        }
                    }
                    WM_RBUTTONDOWN => {
                        let candidate = if ENABLED.load(Relaxed) && GetAsyncKeyState(VK_SHIFT.0 as i32) >= 0 { verified(m.pt) } else { None };
                        let eat = STATE.with_borrow_mut(|s| {
                            s.left_down = None;
                            s.last_left = None;
                            if dispatcher_ready(s) {
                                if let Some(snapshot) = candidate {
                                    s.right = Some(RightClick { click: Click { snapshot, time: m.time, drag: drag_distance() }, dragged: false });
                                    return true;
                                }
                            }
                            s.right = None;
                            false
                        });
                        if eat {
                            return LRESULT(1);
                        }
                    }
                    WM_RBUTTONUP => {
                        // Clear pending state even if a setting changed mid-click.
                        let eat = STATE.with_borrow_mut(|s| {
                            let Some(right) = s.right.take() else { return false };
                            if right.dragged || !right.click.within_drag(m.pt) {
                                // Never synthesize a context click at the end of a drag.
                                return false;
                            }
                            let start = &right.click.snapshot;
                            let window = WindowFromPoint(m.pt).0 as isize;
                            if window != start.window {
                                return false;
                            }
                            let still_verified =
                                ENABLED.load(Relaxed) && GetAsyncKeyState(VK_SHIFT.0 as i32) >= 0 && verified(m.pt).is_some_and(|now| now.window == start.window && now.target == start.target);
                            if still_verified {
                                return dispatch(s, Dispatch::Event(DesktopEvent::Menu(m.pt.x, m.pt.y, start.target.clone())));
                            }
                            // We already consumed the verified down. If the cache
                            // became stale, let the dispatcher replay a native
                            // click only at the same still-valid desktop point.
                            dispatch(s, Dispatch::Native(m.pt, window))
                        });
                        if eat {
                            return LRESULT(1);
                        }
                    }
                    _ => {}
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

unsafe fn send_right_click() {
    let mk = |flags| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, dwExtraInfo: OURS, ..Default::default() } } };
    let _ = SendInput(&[mk(MOUSEEVENTF_RIGHTDOWN), mk(MOUSEEVENTF_RIGHTUP)], size_of::<INPUT>() as i32);
}

/// Install the desktop hook on a responsive message-loop thread.
pub fn start(post: Post<DesktopEvent>) {
    if THREAD.load(Relaxed) != 0 || STARTING.swap(true, Relaxed) {
        return;
    }
    clear_snapshot();
    start_sampler();
    let (dispatch_tx, dispatch_rx) = mpsc::channel::<Dispatch>();
    let dispatcher_alive = Arc::new(AtomicBool::new(false));
    let alive = dispatcher_alive.clone();
    crate::util::thread("desktop-events", move || {
        alive.store(true, Relaxed);
        while let Ok(job) = dispatch_rx.recv() {
            match job {
                Dispatch::Event(event) => post(event),
                Dispatch::Native(pt, window) => unsafe {
                    // Let the physical up leave the hook before checking the
                    // button again; a new physical down must never be replayed.
                    std::thread::sleep(Duration::from_millis(10));
                    // Do not move the cursor or click if the original desktop
                    // window/position changed while we were dispatching.
                    if GetAsyncKeyState(VK_RBUTTON.0 as i32) >= 0 && cursor().is_some_and(|p| same_point(p, pt)) && WindowFromPoint(pt).0 as isize == window && is_desktop_window(WindowFromPoint(pt)) {
                        send_right_click();
                    }
                },
            }
        }
        alive.store(false, Relaxed);
    });
    let (tx, rx) = mpsc::sync_channel(0);
    crate::util::thread("desktop-menu", move || unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        STATE.with_borrow_mut(|s| *s = HookState { dispatch: Some(dispatch_tx), dispatcher_alive: Some(dispatcher_alive), ..Default::default() });
        let Ok(h) = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), None, 0) else {
            THREAD.store(0, Relaxed);
            STARTING.store(false, Relaxed);
            STATE.with_borrow_mut(|s| *s = HookState::default());
            let _ = tx.send(());
            return;
        };
        STARTING.store(false, Relaxed);
        let _ = tx.send(());
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
        let _ = UnhookWindowsHookEx(h);
        STATE.with_borrow_mut(|s| *s = HookState::default());
        THREAD.store(0, Relaxed);
    });
    if rx.recv_timeout(Duration::from_secs(2)).is_err() {
        STARTING.store(false, Relaxed);
    }
}

pub fn stop() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        for _ in 0..50 {
            if THREAD.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    clear_snapshot();
}

/// Explicit native-menu action from Smooth's desktop menu. Mark the injected
/// pair instead of setting a pass-next-click flag that could consume real input.
pub fn replay_right_click(x: i32, y: i32) {
    crate::util::thread("desktop-native", move || unsafe {
        let before = cursor();
        std::thread::sleep(Duration::from_millis(80));
        let pt = POINT { x, y };
        if before.zip(cursor()).is_some_and(|(a, b)| same_point(a, b)) && is_desktop_window(WindowFromPoint(pt)) && SetCursorPos(x, y).is_ok() && is_desktop_window(WindowFromPoint(pt)) {
            send_right_click();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: i32, y: i32) -> POINT {
        POINT { x, y }
    }

    fn snapshot(pt: POINT, target: Option<DesktopTarget>, now: Instant) -> Snapshot {
        Snapshot { pt, window: 1, sampled: now, target }
    }

    #[test]
    fn recognises_only_the_desktop_window_chain() {
        assert!(is_desktop_chain("SysListView32", "SHELLDLL_DefView", "Progman"));
        assert!(is_desktop_chain("SysListView32", "SHELLDLL_DefView", "WorkerW"));
        assert!(is_desktop_chain("SHELLDLL_DefView", "WorkerW", ""));
        assert!(is_desktop_chain("Progman", "", ""));
        assert!(!is_desktop_chain("SysListView32", "DirectUIHWND", "CabinetWClass"));
        assert!(!is_desktop_chain("Chrome_RenderWidgetHostHWND", "Chrome_WidgetWin_1", ""));
    }

    #[test]
    fn an_unknown_accessibility_object_is_never_the_background() {
        assert_eq!(classify_accessible(0, ROLE_SYSTEM_LIST as i32), Some(AccessibleHit::Background));
        assert_eq!(classify_accessible(1, ROLE_SYSTEM_LISTITEM as i32), Some(AccessibleHit::Icon));
        assert_eq!(classify_accessible(1, ROLE_SYSTEM_LIST as i32), None);
        assert_eq!(classify_accessible(0, 0), None);
    }

    #[test]
    fn snapshot_requires_the_exact_point_window_and_freshness() {
        let now = Instant::now();
        let s = snapshot(point(-1200, 900), None, now);
        assert!(s.matches(point(-1200, 900), 1, now + MAX_AGE));
        assert!(!s.matches(point(-1199, 900), 1, now));
        assert!(!s.matches(point(-1200, 900), 2, now));
        assert!(!s.matches(point(-1200, 900), 1, now + MAX_AGE + Duration::from_millis(1)));
        assert!(s.target.is_none()); // known background, not a cache miss
    }

    #[test]
    fn double_click_requires_the_same_verified_openable_target() {
        let now = Instant::now();
        let mut a = Click { snapshot: snapshot(point(4, 5), Some(DesktopTarget::ThisPc), now), time: u32::MAX - 100, drag: (4, 4) };
        let mut b = Click { snapshot: snapshot(point(5, 6), Some(DesktopTarget::ThisPc), now), time: 50, drag: (4, 4) };
        assert!(a.matches_double(&b, 500, (3, 3)));
        b.snapshot.target = Some(DesktopTarget::RecycleBin);
        assert!(!a.matches_double(&b, 500, (3, 3)));
        b.snapshot.target = a.snapshot.target.clone();
        b.snapshot.window = 2;
        assert!(!a.matches_double(&b, 500, (3, 3)));
        b.snapshot.window = 1;
        b.time = 900;
        assert!(!a.matches_double(&b, 500, (3, 3)));
        b.time = 50;
        b.snapshot.pt = point(40, 50);
        assert!(!a.matches_double(&b, 500, (3, 3)));
        a.snapshot.target = None;
        b.snapshot.target = None;
        assert!(!a.matches_double(&b, 500, (3, 3)));
        assert!(openable(&DesktopTarget::ThisPc));
        assert!(!openable(&DesktopTarget::Item { path: "file".into(), is_dir: false }));
    }

    #[test]
    fn drag_thresholds_handle_virtual_desktop_extremes_and_names_cannot_escape_a_directory() {
        assert!(within(point(-32, 20), point(-30, 22), (2, 2)));
        assert!(!within(point(i32::MIN, 20), point(i32::MAX, 20), (20, 20)));
        assert!(safe_icon_name("Folder with spaces"));
        for name in ["", ".", "..", "../other", "C:other", "folder\\child"] {
            assert!(!safe_icon_name(name), "{name}");
        }
    }
}
