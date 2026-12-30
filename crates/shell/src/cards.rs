//! The windows the cards on the wallpaper are in. One for each card and no larger than it, so everything beside it,
//! the icons of the desktop included, is clicked as if there were no cards.
//!
//! They are ordinary windows that lie right on top of the desktop, and nothing but this program may move them up or down.
//! Being a child of the desktop window would look simpler, but Windows has rearranged that one more than once (24H2 made it
//! one with the wallpaper), it goes down with Explorer, and it ties our keyboard and mouse to those of Explorer. "Show
//! desktop" lifts the desktop over all windows and makes it the one in front. That is heard of, and the cards follow; the
//! same happens on the way back. Rainmeter does it like this (github.com/rainmeter/rainmeter, GPL-2.0): how it
//! works was read there, no code is taken.
//!
//! Brought over from Desktopsoftware by rafatahmed210907 (github.com/rafatahmed210907/desktopsoftware-claude, GPL-3.0).
use crate::win;
use smooth_core::{rect, Rect};
use smooth_platform::util::{hwnd, id, Monitor};
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering::Relaxed};
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("SmoothDesk");

thread_local! {
    /// We are the one who moves them just now.
    static OURS: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_WINDOWPOSCHANGING && !OURS.get() && l.0 != 0 {
        // Not even the keyboard lifts a card over other windows.
        unsafe { (*(l.0 as *mut WINDOWPOS)).flags |= SWP_NOZORDER };
        return LRESULT(0);
    }
    if m == WM_DPICHANGED {
        // On its way to another screen a card has the size it needs already.
        return LRESULT(0);
    }
    if for_all(m) {
        return unsafe { DefWindowProcW(h, m, w, l) };
    }
    unsafe { win::proc(h, m, w, l) }
}
/// Messages that Windows and Explorer send to every window. The one that hears about the system (`win::host`) takes care of
/// them; from each card as well, everything would be done over and over again.
fn for_all(m: u32) -> bool {
    const REGISTERED: u32 = 0xC000;
    let system = [
        WM_SETTINGCHANGE,
        WM_DISPLAYCHANGE,
        WM_POWERBROADCAST,
        WM_QUERYENDSESSION,
        WM_ENDSESSION,
        WM_WTSSESSION_CHANGE,
        WM_THEMECHANGED,
        WM_SYSCOLORCHANGE,
        WM_FONTCHANGE,
        WM_TIMECHANGE,
        WM_DEVICECHANGE,
    ];
    system.contains(&m) || (REGISTERED..=0xFFFF).contains(&m)
}

fn register() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let hi = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
    });
}

/// A window for one card. It is not on the taskbar, not in Alt+Tab, and never takes the keyboard by itself.
pub fn create(name: &str) -> Result<isize> {
    register();
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let h = CreateWindowExW(style, CLASS, &HSTRING::from(name), WS_POPUP, 0, 0, 1, 1, None, None, Some(hi.into()), None)?;
        let on = BOOL(1);
        for what in [DWMWA_EXCLUDED_FROM_PEEK, DWMWA_TRANSITIONS_FORCEDISABLED] {
            let _ = DwmSetWindowAttribute(h, what, &on as *const _ as _, 4);
        }
        Ok(id(h))
    }
}

/// Put a picture (premultiplied BGRA) into the window, and the window where it belongs. Where the picture has nothing, the
/// window is not there for the mouse either.
/// `alpha`: how much of it is there, as `here` has it for the cards.
pub fn show(h: isize, (x, y): (i32, i32), (w, high): (u32, u32), bgra: &[u8], alpha: u8) -> Result<()> {
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(high as i32), biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let made = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let done = made.and_then(|b| {
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len().min((w * high * 4) as usize));
            let old = SelectObject(dc, b.into());
            let blend = blend(alpha);
            let size = SIZE { cx: w as i32, cy: high as i32 };
            let r = UpdateLayeredWindow(hwnd(h), None, Some(&POINT { x, y }), Some(&size), Some(dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
            r
        });
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        done
    }
}

pub fn destroy(h: isize) {
    crate::uia::forget(h);
    win::destroy(h);
}
fn blend(alpha: u8) -> BLENDFUNCTION {
    BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 }
}

/// How much of all cards is there, 0 to 255: they can come when nobody uses the computer, and go again.
static HERE: AtomicU8 = AtomicU8::new(255);
/// The newest wish; an older one gives up.
static TURN: AtomicU32 = AtomicU32::new(0);
pub fn here() -> u8 {
    HERE.load(Relaxed)
}
/// So it is from now on, without a way there.
pub fn be(cards: &[(isize, i32, i32)], here: bool) {
    TURN.fetch_add(1, Relaxed);
    HERE.store(if here { 255 } else { 0 }, Relaxed);
    cards.iter().for_each(|c| drop(part(*c, if here { 1.0 } else { 0.0 })));
}
/// So much of a card is there, and it still has a little way to go.
fn part((h, x, y): (isize, i32, i32), here: f32) -> Result<()> {
    let e = here * here * (3.0 - 2.0 * here);
    let at = POINT { x, y: y + ((1.0 - e) * 16.0).round() as i32 };
    unsafe { UpdateLayeredWindow(hwnd(h), None, Some(&at), None, None, None, COLORREF(0), Some(&blend((e * 255.0).round() as u8)), ULW_ALPHA) }
}
/// They come softly, or go quickly: whoever moves the mouse wants to see the desktop. `done` when they are there, or gone,
/// unless something else is wanted by then.
pub fn fade(cards: Vec<(isize, i32, i32)>, here: bool, done: impl FnOnce() + Send + 'static) {
    let me = TURN.fetch_add(1, Relaxed) + 1;
    smooth_platform::util::thread("cards", move || {
        let time = if here { 0.75 } else { 0.24 };
        // Backwards through the curve, so that it goes on from where the last one was.
        let e = HERE.load(Relaxed) as f32 / 255.0;
        let mut at = 0.5 - ((1.0 - 2.0 * e).clamp(-1.0, 1.0).asin() / 3.0).sin();
        let mut last = Instant::now();
        loop {
            let _ = unsafe { DwmFlush() };
            if TURN.load(Relaxed) != me {
                return;
            }
            let now = Instant::now();
            let step = (now - last).as_secs_f32().min(0.05) / time;
            last = now;
            at = (at + if here { step } else { -step }).clamp(0.0, 1.0);
            HERE.store((at * at * (3.0 - 2.0 * at) * 255.0).round() as u8, Relaxed);
            cards.iter().for_each(|c| drop(part(*c, at)));
            if at == if here { 1.0 } else { 0.0 } {
                return done();
            }
        }
    });
}
pub fn hide(cards: &[isize]) {
    for h in cards {
        let _ = unsafe { ShowWindow(hwnd(*h), SW_HIDE) };
    }
}

fn set(h: isize, after: Option<HWND>, at: Option<(i32, i32)>, flags: SET_WINDOW_POS_FLAGS) {
    let (x, y) = at.unwrap_or_default();
    let mut flags = flags | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    if at.is_none() {
        flags |= SWP_NOMOVE;
    }
    if after.is_none() {
        flags |= SWP_NOZORDER;
    }
    let was = OURS.replace(true);
    let _ = unsafe { SetWindowPos(hwnd(h), after, x, y, 0, 0, flags) };
    OURS.set(was);
}
pub fn move_to(h: isize, x: i32, y: i32) {
    set(h, None, Some((x, y)), Default::default());
}
/// Over everything else, while the cards are being arranged.
pub fn lift(h: isize) {
    set(h, Some(HWND_TOPMOST), None, SWP_SHOWWINDOW);
}

/// The window with the icons of the desktop. That is the desktop itself, or one that has taken them over: before 24H2 it
/// does so once the wallpaper moves.
fn icons() -> Option<HWND> {
    unsafe {
        let desktop = Some(GetShellWindow()).filter(|h| !h.is_invalid())?;
        let view = w!("SHELLDLL_DefView");
        if FindWindowExW(Some(desktop), None, view, None).is_ok() {
            return Some(desktop);
        }
        let mut at = None;
        while let Ok(h) = FindWindowExW(None, at, w!("WorkerW"), None) {
            if FindWindowExW(Some(h), None, view, None).is_ok() {
                return Some(h);
            }
            at = Some(h);
        }
        Some(desktop)
    }
}
/// The next one above that can be seen.
fn above(h: HWND) -> Option<HWND> {
    let mut at = h;
    unsafe {
        while let Ok(up) = GetWindow(at, GW_HWNDPREV) {
            if IsWindowVisible(up).as_bool() {
                return Some(up);
            }
            at = up;
        }
    }
    None
}
fn topmost(h: HWND) -> bool {
    unsafe { GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

/// Where a window really is, if it hides what is behind it: one that Windows keeps out of sight or that lets something through
/// does not.
fn hides(h: HWND) -> Option<Rect> {
    unsafe {
        let layered = GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOREDIRECTIONBITMAP.0) != 0;
        if layered || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return None;
        }
        let (mut r, mut cloaked) = (RECT::default(), 0u32);
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).ok()?;
        (cloaked == 0).then(|| rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32))
    }
}
/// What hides the desktop in front of this card, wherever that is.
pub fn before(card: isize) -> Vec<Rect> {
    let mut seen = std::collections::HashSet::new();
    let mut all = vec![];
    let mut at = hwnd(card);
    // The order may change while we look; that must not go on for ever.
    while let Ok(up) = unsafe { GetWindow(at, GW_HWNDPREV) } {
        if !seen.insert(id(up)) || seen.len() > 10_000 {
            break;
        }
        all.extend(hides(up));
        at = up;
    }
    all
}
/// Whether nothing of a card can be seen. One of them has to hide all of it: more would rarely save anything.
pub fn covered(card: Rect, before: &[Rect]) -> bool {
    before.iter().any(|w| w.x <= card.x && w.y <= card.y && w.right() >= card.right() && w.bottom() >= card.bottom())
}
/// What is left of a screen beside the bars.
pub fn free_part(m: &Monitor) -> Rect {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if unsafe { GetMonitorInfoW(HMONITOR(m.id as _), &mut i) }.as_bool() && i.rcWork.right > i.rcWork.left {
        let r = i.rcWork;
        return rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
    }
    rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32)
}

/// Lay the cards right on top of the desktop, wherever that is at the moment. Costs next to nothing if they are there.
/// `true` if something had to be moved and the desktop may still be on its way.
pub fn settle(cards: &[isize]) -> bool {
    if cards.is_empty() {
        return false;
    }
    let icons = icons();
    let mut others = icons;
    if let Some(desktop) = icons {
        let mut left = cards.len();
        let mut at = desktop;
        while let Some(up) = above(at).filter(|up| cards.contains(&id(*up))) {
            left -= 1;
            at = up;
        }
        if left == 0 {
            return false;
        }
        // The lowest window that is neither a card nor the desktop.
        others = above(desktop);
        while let Some(up) = others.filter(|up| cards.contains(&id(*up))) {
            others = above(up);
        }
    }
    let after = match (icons, others) {
        (None, _) => HWND_BOTTOM,
        // Everything above is always on top: the desktop is being shown.
        (_, Some(o)) if !topmost(o) => o,
        _ => HWND_TOP,
    };
    for h in cards {
        if topmost(hwnd(*h)) {
            set(*h, Some(HWND_NOTOPMOST), None, Default::default());
        }
        set(*h, Some(after), None, SWP_SHOWWINDOW);
    }
    // Without Explorer there is nothing to wait for. It says so when it is back.
    icons.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_window_answers_for_all() {
        for m in [WM_SETTINGCHANGE, WM_DISPLAYCHANGE, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_ENDSESSION, 0xC000, 0xC123, 0xFFFF] {
            assert!(for_all(m), "{m:#x}");
        }
        for m in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_CHAR, WM_KEYDOWN, WM_ACTIVATE, WM_CAPTURECHANGED, WM_SETCURSOR, WM_APP + 1] {
            assert!(!for_all(m), "{m:#x}");
        }
    }

    #[test]
    #[ignore = "opens small windows on the desktop"]
    fn cards_stay_right_on_top_of_the_desktop() {
        win::register().unwrap();
        let cards: Vec<isize> = (0..3).map(|n| create(&format!("test {n}")).unwrap()).collect();
        for (n, h) in cards.iter().enumerate() {
            show(*h, (200 + 80 * n as i32, 200), (60, 60), &[40, 40, 40, 200].repeat(3600), 255).unwrap();
        }
        assert!(settle(&cards));
        assert!(!settle(&cards), "they are there already");
        // Somebody tries to lift one.
        unsafe { SetWindowPos(hwnd(cards[0]), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).unwrap() };
        assert!(!settle(&cards), "and nobody lifts them");
        cards.into_iter().for_each(win::destroy);
    }

    #[test]
    fn a_card_is_hidden_only_by_what_covers_all_of_it() {
        let card = rect(100.0, 100.0, 200.0, 100.0);
        assert!(!covered(card, &[]));
        assert!(covered(card, &[rect(0.0, 0.0, 50.0, 50.0), rect(0.0, 0.0, 1920.0, 1040.0)]));
        assert!(!covered(card, &[rect(120.0, 0.0, 900.0, 900.0)]));
    }
}
