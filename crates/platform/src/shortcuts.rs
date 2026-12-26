//! Shortcuts of Windows, done by hand. While some games are open Windows refuses every made-up key, also from us,
//! so a shortcut whose Windows key was kept back cannot be handed on. Nothing here makes up keys.
use crate::taskbar::explorer_bars;
use crate::util::{hwnd, monitors, open, run};
use crate::wins;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Dir {
    Left,
    Right,
    Up,
    Down,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Do {
    Move(Dir),
    /// To the next screen on this side; true is right.
    Screen(bool),
    Open(&'static str),
    Run(&'static str),
    /// A command that the taskbar of Windows takes, hidden or not.
    Bar(usize),
}
const RUN: usize = 401;
const DESKTOP: usize = 407;
fn meaning(vk: u16, shift: bool) -> Option<Do> {
    Some(match (VIRTUAL_KEY(vk), shift) {
        (VK_LEFT, false) => Do::Move(Dir::Left),
        (VK_RIGHT, false) => Do::Move(Dir::Right),
        (VK_UP, false) => Do::Move(Dir::Up),
        (VK_DOWN, false) => Do::Move(Dir::Down),
        (VK_LEFT, true) => Do::Screen(false),
        (VK_RIGHT, true) => Do::Screen(true),
        (VK_S, true) => Do::Open("ms-screenclip:"),
        (VK_E, false) => Do::Run("explorer.exe"),
        // Show the desktop, and show the windows again.
        (VK_D | VK_M, false) | (VK_M, true) => Do::Bar(DESKTOP),
        (VK_R, false) => Do::Bar(RUN),
        (VK_I, false) => Do::Open("ms-settings:"),
        (VK_U, false) => Do::Open("ms-settings:easeofaccess"),
        (VK_N, false) => Do::Open("ms-actioncenter:"),
        (VK_P, false) => Do::Run("DisplaySwitch.exe"),
        _ => return None,
    })
}

/// How a window lies on its screen. Of the halves: `right`, and which half of the height, if not all of it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lies {
    Free,
    Full,
    Side { right: bool, low: Option<bool> },
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    To(Lies),
    Minimize,
    Stay,
}
fn step(now: Lies, d: Dir) -> Step {
    use Lies::*;
    let side = |right, low| Step::To(Side { right, low });
    match (now, d) {
        (Full, Dir::Up) => Step::Stay,
        (Full, Dir::Down) => Step::To(Free),
        (Free, Dir::Up) => Step::To(Full),
        (Free, Dir::Down) => Step::Minimize,
        (Free | Full, Dir::Left) => side(false, None),
        (Free | Full, Dir::Right) => side(true, None),
        (Side { right, low }, Dir::Left | Dir::Right) => match (right == (d == Dir::Right), low) {
            (true, _) => Step::Stay,
            (false, None) => Step::To(Free),
            (false, low) => side(!right, low),
        },
        (Side { right, low: None }, _) => side(right, Some(d == Dir::Down)),
        (Side { low: Some(false), .. }, Dir::Up) => Step::To(Full),
        (Side { low: Some(true), .. }, Dir::Down) => Step::Minimize,
        (Side { right, .. }, _) => side(right, None),
    }
}
fn part(w: RECT, right: bool, low: Option<bool>) -> RECT {
    let (x, y) = ((w.left + w.right) / 2, (w.top + w.bottom) / 2);
    RECT { left: if right { x } else { w.left }, right: if right { w.right } else { x }, top: if low == Some(true) { y } else { w.top }, bottom: if low == Some(false) { y } else { w.bottom } }
}
/// `seen` is the window without its invisible edges, `work` the screen without the taskbar.
fn lies(seen: RECT, work: RECT, zoomed: bool) -> Lies {
    if zoomed {
        return Lies::Full;
    }
    let near = |p: RECT| [(p.left, seen.left), (p.top, seen.top), (p.right, seen.right), (p.bottom, seen.bottom)].iter().all(|(a, b)| (a - b).abs() <= 12);
    for right in [false, true] {
        for low in [None, Some(false), Some(true)] {
            if near(part(work, right, low)) {
                return Lies::Side { right, low };
            }
        }
    }
    Lies::Free
}

fn class(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
/// The window in front, unless it is the desktop, a taskbar or ours.
fn target() -> Option<HWND> {
    unsafe {
        let w = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        let part_of_windows =
            matches!(class(w).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "XamlExplorerHostIslandWindow" | "Windows.UI.Core.CoreWindow" | "ForegroundStaging");
        (!w.is_invalid() && pid != GetCurrentProcessId() && !part_of_windows && !IsHungAppWindow(w).as_bool()).then_some(w)
    }
}
fn rects(w: HWND) -> Option<(RECT, RECT)> {
    unsafe {
        let (mut r, mut q) = (RECT::default(), RECT::default());
        GetWindowRect(w, &mut r).ok()?;
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_err() {
            q = r;
        }
        Some((r, q))
    }
}
/// Where the window goes for `p` to be what is seen of it; `r` is all of it now and `q` what is seen.
fn around(p: RECT, r: RECT, q: RECT) -> RECT {
    RECT { left: p.left - (q.left - r.left), top: p.top - (q.top - r.top), right: p.right + (r.right - q.right), bottom: p.bottom + (r.bottom - q.bottom) }
}
fn put(w: HWND, r: RECT) {
    unsafe {
        let _ = SetWindowPos(w, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// Where windows were before they were put to a side.
type Before = HashMap<isize, RECT>;

fn arrow(d: Dir, before: &mut Before) -> Option<()> {
    unsafe {
        let w = target()?;
        let id = w.0 as isize;
        let style = WINDOW_STYLE(GetWindowLongW(w, GWL_STYLE) as u32);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut i).ok().ok()?;
        let zoomed = IsZoomed(w).as_bool();
        let full = wins::fullscreen(id).is_some();
        let now = if full { Lies::Free } else { lies(rects(w)?.1, i.rcWork, zoomed) };
        let to = match step(now, d) {
            Step::Stay => return None,
            Step::Minimize => {
                if style.contains(WS_MINIMIZEBOX) {
                    wins::minimize(id);
                }
                return None;
            }
            Step::To(to) => to,
        };
        if full {
            return None;
        }
        match to {
            Lies::Full => {
                if style.contains(WS_MAXIMIZEBOX) {
                    // So that it comes back from there to where it was, and not to a side.
                    if let Some(r) = before.remove(&id) {
                        put(w, r);
                    }
                    let _ = ShowWindow(w, SW_MAXIMIZE);
                }
            }
            Lies::Free if zoomed => {
                let _ = ShowWindow(w, SW_RESTORE);
            }
            Lies::Free => match before.remove(&id) {
                Some(r) => put(w, r),
                // Windows put it there and knows where it was. If it did not, the window only looks as if: then to the other side.
                None => {
                    let old = rects(w)?.0;
                    let _ = ShowWindow(w, SW_RESTORE);
                    let (r, q) = rects(w)?;
                    if r == old {
                        put(w, around(part(i.rcWork, d == Dir::Right, None), r, q));
                    }
                }
            },
            Lies::Side { right, low } => {
                if !style.contains(WS_THICKFRAME) {
                    return None;
                }
                if zoomed {
                    let _ = ShowWindow(w, SW_RESTORE);
                }
                let (r, q) = rects(w)?;
                if !matches!(now, Lies::Side { .. }) {
                    before.retain(|h, _| IsWindow(Some(hwnd(*h))).as_bool());
                    before.insert(id, r);
                }
                put(w, around(part(i.rcWork, right, low), r, q));
            }
        }
        Some(())
    }
}
fn screen(right: bool) -> Option<()> {
    unsafe {
        let w = target()?;
        let mut all = monitors();
        all.sort_by_key(|m| (m.x, m.y));
        let at = all.iter().position(|m| m.id == MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST).0 as isize)?;
        let to = &all[(at + if right { 1 } else { all.len() - 1 }) % all.len()];
        if all.len() > 1 {
            let l = wins::landing(w.0 as isize, to.x + to.w / 2, to.y + to.h / 2)?;
            wins::move_to(w.0 as isize, &l);
        }
        Some(())
    }
}

/// The Shell object of Windows would ask whoever has the taskbar, and that is us, so Explorer is told directly.
fn bar(what: usize) -> Option<()> {
    unsafe {
        let mut shell = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
        let of_shell = |h: &HWND| {
            let mut pid = 0;
            GetWindowThreadProcessId(*h, Some(&mut pid));
            pid == shell
        };
        let dialogs = || {
            let (mut v, mut after) = (vec![], None);
            while let Ok(h) = FindWindowExW(None, after, w!("#32770"), None) {
                if of_shell(&h) && IsWindowVisible(h).as_bool() {
                    v.push(h);
                }
                after = Some(h);
            }
            v
        };
        let before = dialogs();
        wins::let_forward();
        PostMessageW(Some(explorer_bars().into_iter().find(of_shell)?), WM_COMMAND, WPARAM(what), LPARAM(0)).ok()?;
        if what == RUN {
            // It opens behind the others when nobody helps it.
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                if let Some(h) = dialogs().into_iter().find(|h| !before.contains(h)) {
                    wins::front(h.0 as isize);
                    break;
                }
            }
        }
        Some(())
    }
}

/// Do what Windows would do for Win and this key. Returns at once: the hook has no time to spare.
pub fn perform(vk: u16, shift: bool) {
    static WORK: OnceLock<Sender<Do>> = OnceLock::new();
    let Some(what) = meaning(vk, shift) else { return };
    let _ = WORK
        .get_or_init(|| {
            let (tx, rx) = channel::<Do>();
            crate::util::thread("shortcuts", move || {
                let mut before = Before::new();
                for what in rx {
                    match what {
                        Do::Move(d) => _ = arrow(d, &mut before),
                        Do::Screen(right) => _ = screen(right),
                        Do::Open(url) => _ = open(url),
                        Do::Run(exe) => _ = run(exe, "", false),
                        Do::Bar(what) => _ = bar(what),
                    }
                }
            });
            tx
        })
        .send(what);
}

#[cfg(test)]
mod tests {
    use super::*;
    const WORK: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };

    #[test]
    fn arrows() {
        let go = |from, keys: &[Dir]| keys.iter().fold(Step::To(from), |s, d| if let Step::To(l) = s { step(l, *d) } else { s });
        use Dir::*;
        assert_eq!(go(Lies::Full, &[Down]), Step::To(Lies::Free));
        assert_eq!(go(Lies::Full, &[Down, Down]), Step::Minimize);
        assert_eq!(go(Lies::Free, &[Up]), Step::To(Lies::Full));
        assert_eq!(go(Lies::Free, &[Left, Right]), Step::To(Lies::Free));
        assert_eq!(go(Lies::Free, &[Right, Up]), Step::To(Lies::Side { right: true, low: Some(false) }));
        assert_eq!(go(Lies::Free, &[Right, Up, Left]), Step::To(Lies::Side { right: false, low: Some(false) }));
        assert_eq!(go(Lies::Free, &[Right, Up, Up]), Step::To(Lies::Full));
        assert_eq!(go(Lies::Free, &[Left, Down, Up]), Step::To(Lies::Side { right: false, low: None }));
        assert_eq!(go(Lies::Free, &[Left, Down, Down]), Step::Minimize);
    }
    #[test]
    fn where_it_lies() {
        for right in [false, true] {
            for low in [None, Some(false), Some(true)] {
                assert_eq!(lies(part(WORK, right, low), WORK, false), Lies::Side { right, low });
            }
        }
        assert_eq!(lies(WORK, WORK, true), Lies::Full);
        assert_eq!(lies(RECT { left: 200, top: 100, right: 900, bottom: 700 }, WORK, false), Lies::Free);
    }
    #[test]
    fn only_shortcuts_that_exist() {
        assert_eq!(meaning(VK_DOWN.0, false), Some(Do::Move(Dir::Down)));
        assert_eq!(meaning(VK_S.0, true), Some(Do::Open("ms-screenclip:")));
        assert_eq!(meaning(VK_D.0, false), Some(Do::Bar(DESKTOP)));
        assert_eq!(meaning(VK_E.0, true), None);
        assert_eq!(meaning(VK_J.0, false), None);
    }
}
