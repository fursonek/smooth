//! What a small picture of a video needs to know about the window it comes from, and how the two processes talk. What it looks like is
//! in the shell. A process of its own, as finding out which part is the video loads the driver of the graphics card.
use crate::scale::{client, glimpse, Area};
use crate::util::{self, hwnd};
use smooth_core::discord::Wish;
use smooth_core::video::{choose, fitted, mini, same, tiles, Look, Tile, MINI};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const ARG: &str = "--video";
pub const CALL: &str = "call";

/// Browsers stop painting a window that is wholly behind others, and the video stands still. They go on while the taskbar shows its
/// previews, as these need a picture that moves, and they know that from a window of this name. Nobody sees this one.
pub struct Awake(HWND);
impl Awake {
    pub fn new() -> Result<Awake> {
        unsafe {
            let (hi, class) = (GetModuleHandleW(None)?, w!("TaskListThumbnailWnd"));
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(nothing), hInstance: hi.into(), lpszClassName: class, ..Default::default() });
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            let h = CreateWindowExW(style, class, None, WS_POPUP, 0, 0, 1, 1, None, None, Some(hi.into()), None)?;
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            Ok(Awake(h))
        }
    }
    /// They only notice when it appears, and forget it for a window that is opened after that.
    pub fn again(&self) {
        unsafe {
            let _ = ShowWindow(self.0, SW_HIDE);
            let _ = ShowWindow(self.0, SW_SHOWNOACTIVATE);
        }
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        unsafe {
            // They wait for it to be hidden. That it is gone they do not notice.
            let _ = ShowWindow(self.0, SW_HIDE);
            let _ = DestroyWindow(self.0);
        }
    }
}
extern "system" fn nothing(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// Where the page is in a browser, without its tabs and buttons. Others have only themselves.
fn page(source: HWND) -> Option<Area> {
    inside(source).or_else(|| client(source))
}
/// `None` too while a browser has put its page away, as it may if others cover it.
fn inside(source: HWND) -> Option<Area> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let mut name = [0u16; 64];
        let n = unsafe { GetClassNameW(h, &mut name) } as usize;
        let found = String::from_utf16_lossy(&name[..n]) == "Chrome_RenderWidgetHostHWND" && unsafe { IsWindowVisible(h) }.as_bool();
        if found {
            unsafe { *(l.0 as *mut Option<Area>) = client(h) };
        }
        (!found).into()
    }
    let mut out: Option<Area> = None;
    let _ = unsafe { EnumChildWindows(Some(source), Some(each), LPARAM(&mut out as *mut _ as isize)) };
    out
}

/// A part of the picture of a window, in its dots: left, top, right and bottom.
pub type Part = (i32, i32, i32, i32);

/// The part of its picture that is the page and not the browser around it.
pub fn whole(source: isize) -> Option<Part> {
    all_of(hwnd(source)).ok()
}
fn all_of(source: HWND) -> Result<Part> {
    unsafe {
        let all = {
            // Nothing is shown with it, it only tells the size.
            let me = CreateWindowExW(Default::default(), w!("Static"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None)?;
            let size = DwmRegisterThumbnail(me, source).and_then(|t| {
                let size = DwmQueryThumbnailSourceSize(t);
                let _ = DwmUnregisterThumbnail(t);
                size
            });
            let _ = DestroyWindow(me);
            size?
        };
        let (mut r, page) = (RECT::default(), page(source).ok_or_else(Error::empty)?);
        GetWindowRect(source, &mut r)?;
        // The picture has the whole window, with the edges nobody sees.
        let (kx, ky) = (all.cx as f32 / (r.right - r.left).max(1) as f32, all.cy as f32 / (r.bottom - r.top).max(1) as f32);
        let (x, y) = (((page.x - r.left) as f32 * kx) as i32, ((page.y - r.top) as f32 * ky) as i32);
        Ok((x.max(0), y.max(0), (x + (page.w as f32 * kx) as i32).min(all.cx), (y + (page.h as f32 * ky) as i32).min(all.cy)))
    }
}

/// So long it looks for the video often, and so long now and then, if it has not seen all of it move by then.
const OFTEN: Duration = Duration::from_secs(20);
const RARELY: Duration = Duration::from_secs(300);
/// Look for the video in a window. Until it has been seen, and if nothing ever moves, it is the whole page. Says another part whenever there
/// turns out to be more of it.
pub fn find(source: isize, say: impl Fn(Part) + Send + 'static) {
    util::thread("look", move || {
        let (w, since) = (hwnd(source), Instant::now());
        let (mut browser, mut size, mut look, mut seen, mut part, mut told, mut done) = (false, (0, 0), Look::default(), 0, None, false, false);
        while !done && since.elapsed() < RARELY && unsafe { IsWindow(Some(w)) }.as_bool() {
            let inner = inside(w);
            if browser && inner.is_none() {
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            browser = inner.is_some();
            let (Ok(all), Some(area)) = (all_of(w), inner.or_else(|| client(w))) else { return };
            if size != (area.w, area.h) {
                // Everything on the page is somewhere else now.
                (size, look, seen, part, told) = ((area.w, area.h), Look::default(), 0, None, false);
            }
            let (pw, ph) = ((all.2 - all.0) as f32, (all.3 - all.1) as f32);
            let often = since.elapsed() < OFTEN;
            let every = if often { Duration::from_millis(250) } else { Duration::from_secs(2) };
            let _ = glimpse(w, area, every, false, |g| {
                seen += 1;
                look.see(g);
                let found = look.picture();
                if let Some((at, _)) = found.filter(|f| part != Some(f.0)) {
                    let [x, y, w, h] = at;
                    let (l, t) = (all.0 + (x * pw) as i32, all.1 + (y * ph) as i32);
                    // At its edges half a step of what was looked at can be something else.
                    say((l + 6, t + 6, l + (w * pw) as i32 - 6, t + (h * ph) as i32 - 6));
                    (part, told) = (Some(at), true);
                }
                // Something has to be there meanwhile.
                if seen >= 10 && !told {
                    say(all);
                    told = true;
                }
                // A picture within the video can be one that moves as a whole too, so not at once.
                done = !often && found.is_some_and(|f| f.1);
                !done && often == (since.elapsed() < OFTEN) && since.elapsed() < RARELY && if browser { inside(w) } else { page(w) }.is_none_or(|a| (a.w, a.h) == size)
            });
            if !told {
                say(all);
                told = true;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
}

/// What the one who looks is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// The next picture of the call, or the one before. It stays until somebody wants another.
    Step(i32),
    /// Choose by itself again.
    Auto,
    /// Somebody begins or stops talking.
    Talk,
    /// Whether the user shares their own screen.
    Mine(bool),
}
/// What is shown of a call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub part: Part,
    /// The how manieth it is, and of how many.
    pub n: usize,
    pub of: usize,
    /// It was chosen by hand.
    pub kept: bool,
}
/// What can be seen on the screens, each and then the windows on them, very small, with its width by its height. The user may share any of
/// them.
fn on_screen() -> Vec<(f32, Vec<u8>)> {
    unsafe extern "system" fn screen(_: HMONITOR, _: HDC, r: *mut RECT, l: LPARAM) -> BOOL {
        unsafe { (*(l.0 as *mut Vec<RECT>)).push(*r) };
        true.into()
    }
    let mut all: Vec<RECT> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(screen), LPARAM(&mut all as *mut _ as isize));
        let front = crate::wins::all().into_iter().filter(|h| IsWindowVisible(*h).as_bool() && !IsIconic(*h).as_bool() && !is_away(util::id(*h)));
        for h in front.take(12) {
            let mut r = RECT::default();
            let found = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_ok();
            if found && r.right - r.left > 300 && r.bottom - r.top > 200 {
                all.push(r);
            }
        }
        let (w, h) = (MINI.0 as i32, MINI.1 as i32);
        let from = GetDC(None);
        let to = CreateCompatibleDC(Some(from));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut dots = std::ptr::null_mut();
        let mut out = vec![];
        if let Ok(b) = CreateDIBSection(Some(to), &info, DIB_RGB_COLORS, &mut dots, None, 0) {
            let was = SelectObject(to, b.into());
            SetStretchBltMode(to, HALFTONE);
            let whole = |r: &RECT| (r.left, r.top, r.right - r.left, r.bottom - r.top);
            // In a call it has bars next to it, or its edges are cut off.
            let wide = |r: &RECT| {
                let (x, y, w, h) = whole(r);
                let (cw, ch) = (w.min(h * 16 / 9), h.min(w * 9 / 16));
                (x + (w - cw) / 2, y + (h - ch) / 2, cw, ch)
            };
            for (x, y, rw, rh) in all.iter().flat_map(|r| [whole(r), wide(r)]) {
                if StretchBlt(to, 0, 0, w, h, Some(from), x, y, rw, rh, SRCCOPY).as_bool() {
                    let _ = GdiFlush();
                    let p = std::slice::from_raw_parts(dots as *const u8, (w * h * 4) as usize);
                    out.push((rw as f32 / rh.max(1) as f32, p.chunks(4).map(|p| ((p[0] as u32 + p[1] as u32 * 2 + p[2] as u32) / 4) as u8).collect()));
                }
            }
            SelectObject(to, was);
            let _ = DeleteObject(b.into());
        }
        let _ = DeleteDC(to);
        ReleaseDC(None, from);
        out
    }
}
/// Look for what is to be seen in a call, for as long as this process is there: a stream can begin later, or somebody switches a camera
/// on. A stream comes first, and then whoever talks. The stream of the user is left out. `None`: there is nothing to show any more.
pub fn find_call(source: isize, ask: Receiver<Ask>, say: impl Fn(Option<Seen>) + Send + 'static) {
    /// How long a look takes, how long one that only wants to know who talks, and how long it waits in between.
    const LOOK: Duration = Duration::from_millis(2500);
    const WHO: Duration = Duration::from_millis(900);
    const WAIT: (Duration, Duration) = (Duration::from_secs(8), Duration::from_secs(60));
    util::thread("look", move || {
        let window = hwnd(source);
        let (mut all, mut pick, mut now, mut told): (Vec<Tile>, _, _, _) = (vec![], None, None, None);
        // A page can have something of that shape too. It is a call once something in it has moved or somebody talked.
        let (mut alive, mut wait, mut who) = (false, WAIT.0, false);
        // Whether the user shares their screen, and where that is seen.
        let (mut streams, mut own): (bool, Vec<[f32; 4]>) = (false, vec![]);
        while unsafe { IsWindow(Some(window)) }.as_bool() {
            let (since, mut seen) = (Instant::now(), vec![]);
            if let (false, Some(area)) = (unsafe { IsIconic(window) }.as_bool(), page(window)) {
                let time = if who { WHO } else { LOOK };
                let _ = glimpse(window, area, Duration::from_millis(if who { 100 } else { 200 }), true, |g| {
                    seen.push(g);
                    let talks = who && tiles(&seen[seen.len() - 1..]).iter().any(|t| t.talks && !now.is_some_and(|n| t.is_at(n)));
                    !talks && since.elapsed() < time
                });
            }
            let new = tiles(if who { &seen[seen.len().saturating_sub(1)..] } else { &seen });
            if who {
                // So short a look says nothing about what moves.
                for t in &mut all {
                    t.talks = new.iter().any(|n| n.talks && n.is_at(t.at));
                }
            } else if let Some(last) = seen.last().filter(|_| !new.is_empty()) {
                // A stream in which nothing happens for a while is still one.
                let was = std::mem::replace(&mut all, new);
                all.iter_mut().for_each(|t| t.stream |= was.iter().any(|w| w.stream && w.is_at(t.at)));
                let here = if all.iter().any(|t| t.stream || t.moves > 0.3) || streams { on_screen() } else { vec![] };
                let found: Vec<[f32; 4]> = all
                    .iter()
                    .filter(|t| {
                        let still = t.moves < 0.02;
                        // Discord stops showing the user their own stream while its window is not in use.
                        here.iter().any(|(shape, h)| same(&mini(last, fitted(last, t.at, *shape)), h)) || still && (streams && t.stream || own.iter().any(|o| t.is_at(*o)))
                    })
                    .map(|t| t.at)
                    .collect();
                all.retain(|t| !found.contains(&t.at));
                own = found;
            }
            alive |= all.iter().any(|t| t.talks || t.stream || t.moves > 0.02);
            loop {
                let shown = choose(&all, pick, now).filter(|_| alive);
                if shown.is_none() && told.take().is_some() {
                    say(None);
                }
                if let (Some(i), Some(size)) = (shown, whole(source)) {
                    now = Some(all[i].at);
                    let s = Seen { part: cut(size, all[i].at), n: i + 1, of: all.len(), kept: pick.is_some_and(|p| all[i].is_at(p)) };
                    if told.replace(s) != Some(s) {
                        say(Some(s));
                    }
                }
                wait = if alive { WAIT.0 } else { (wait * 2).min(WAIT.1) };
                who = false;
                match ask.recv_timeout(wait) {
                    Ok(Ask::Step(d)) => {
                        // Chosen from what is known already, so nobody waits for it.
                        if let Some(i) = shown {
                            pick = Some(all[(i as i32 + d).rem_euclid(all.len() as i32) as usize].at);
                        }
                    }
                    Ok(Ask::Auto) => pick = None,
                    Ok(Ask::Mine(on)) => {
                        streams = on;
                        if !on {
                            own.clear();
                        }
                        break;
                    }
                    Ok(Ask::Talk) if all.len() > 1 && pick.is_none() && !all.iter().any(|t| t.stream) => {
                        who = true;
                        break;
                    }
                    // Perhaps the first word in a call that did not look like one.
                    Ok(Ask::Talk) if !alive => break,
                    Ok(Ask::Talk) => {}
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    });
}
/// A part of the page, in the dots of the window.
fn cut(all: Part, [x, y, w, h]: [f32; 4]) -> Part {
    let (pw, ph) = ((all.2 - all.0) as f32, (all.3 - all.1) as f32);
    let (l, t) = (all.0 + (x * pw) as i32, all.1 + (y * ph) as i32);
    // At its edges half a step of what was looked at can be something else.
    (l + 6, t + 6, l + (w * pw) as i32 - 6, t + (h * ph) as i32 - 6)
}

/// A window that was minimised, and is now next to all screens. A minimised one is not painted, and so its picture would stand still.
pub struct Tucked {
    window: HWND,
    /// Where it was, and where it goes again.
    was: WINDOWPLACEMENT,
}
/// Whether it is on none of the screens, without being minimised.
pub fn is_away(h: isize) -> bool {
    unsafe { !IsIconic(hwnd(h)).as_bool() && MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONULL).is_invalid() }
}
impl Tucked {
    /// `None` if it is not minimised, or does not want to.
    pub fn new(window: isize) -> Option<Tucked> {
        let h = hwnd(window);
        unsafe {
            let mut was = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            // One that still has the keyboard would look as if somebody had opened it.
            if !IsIconic(h).as_bool() || GetForegroundWindow() == h || GetWindowPlacement(h, &mut was).is_err() {
                return None;
            }
            let t = Tucked { window: h, was };
            t.out().then_some(t)
        }
    }
    /// Once more, if it was minimised meanwhile. Says whether it was.
    pub fn stay(&self) -> bool {
        if unsafe { IsIconic(self.window).as_bool() && GetForegroundWindow() != self.window } {
            return self.out();
        }
        false
    }
    fn out(&self) -> bool {
        unsafe {
            // Windows brings one back that would be next to all screens. So first only a corner of it is on one.
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromRect(&self.was.rcNormalPosition, MONITOR_DEFAULTTONEAREST), &mut m);
            let (n, c) = (self.was.rcNormalPosition, m.rcMonitor);
            let (x, y) = (c.right - 2 - (m.rcWork.left - c.left), c.bottom - 2 - (m.rcWork.top - c.top));
            let corner = RECT { left: x, top: y, right: x + n.right - n.left, bottom: y + n.bottom - n.top };
            let to = WINDOWPLACEMENT { showCmd: SW_SHOWNOACTIVATE.0 as u32, flags: Default::default(), rcNormalPosition: corner, ..self.was };
            if SetWindowPlacement(self.window, &to).is_err() {
                return false;
            }
            let right = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let bottom = GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN);
            SetWindowPos(self.window, Some(HWND_BOTTOM), right + 200, bottom + 200, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE).is_ok()
        }
    }
    /// Where it was: minimised, or open if somebody wants to see it.
    pub fn back(self, open: bool) {
        unsafe {
            // Somebody else has taken it back already.
            if !IsWindow(Some(self.window)).as_bool() || !IsIconic(self.window).as_bool() && !is_away(util::id(self.window)) {
                return;
            }
            let show = match open {
                true if self.was.flags.contains(WPF_RESTORETOMAXIMIZED) => SW_SHOWMAXIMIZED,
                true => SW_SHOWNORMAL,
                false => SW_SHOWMINNOACTIVE,
            };
            let to = WINDOWPLACEMENT { showCmd: show.0 as u32, ..self.was };
            let _ = SetWindowPlacement(self.window, &to);
            // Next to the screens Windows takes where it is now for where it belongs, and only listens once it is minimised.
            if !open {
                let _ = SetWindowPlacement(self.window, &to);
            }
        }
    }
}
/// For one that was left next to the screens, as nobody was there any more to bring it back.
pub fn rescue(h: isize) {
    unsafe {
        let (mut m, mut r) = (MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }, RECT::default());
        if !GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut m).as_bool() || GetWindowRect(hwnd(h), &mut r).is_err() {
            return;
        }
        let w = m.rcWork;
        let (x, y) = ((w.left + w.right - (r.right - r.left)) / 2, (w.top + w.bottom - (r.bottom - r.top)) / 2);
        let _ = SetWindowPos(hwnd(h), None, x.max(w.left), y.max(w.top), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

fn recover(window: isize) {
    if is_away(window) {
        rescue(window);
        if unsafe { GetForegroundWindow() } != hwnd(window) {
            let _ = unsafe { ShowWindow(hwnd(window), SW_SHOWMINNOACTIVE) };
        }
    }
}

/// What somebody did with the small video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Said {
    Closed,
    /// Go on, or stop.
    Toggle,
    /// It is so wide now, with a scale of 100%.
    Width(u32),
    /// It was let go near that corner: whether on the right, and whether at the bottom.
    Corner(bool, bool),
    /// Something in the call.
    Wish(Wish),
    /// The call instead of the video, or the other way round.
    Switch,
    /// It can be seen now.
    Shown,
}
impl Said {
    pub fn tell(self) {
        let text = match self {
            Said::Closed => "closed".into(),
            Said::Toggle => "toggle".into(),
            Said::Switch => "switch".into(),
            Said::Shown => "shown".into(),
            Said::Width(w) => format!("width {w}"),
            Said::Wish(w) => w.word().into(),
            Said::Corner(right, bottom) => format!("corner {right} {bottom}"),
        };
        println!("{text}");
        let _ = std::io::stdout().flush();
    }
    fn read(s: &str) -> Option<Said> {
        match s.trim() {
            "closed" => Some(Said::Closed),
            "toggle" => Some(Said::Toggle),
            "switch" => Some(Said::Switch),
            "shown" => Some(Said::Shown),
            s => match s.strip_prefix("corner ") {
                Some(c) => c.split_once(' ').and_then(|(r, b)| Some(Said::Corner(r.parse().ok()?, b.parse().ok()?))),
                None if s.starts_with("width ") => s[6..].parse().ok().map(Said::Width),
                None => Wish::read(s).map(Said::Wish),
            },
        }
    }
}

// ---- The first process ----

/// The video is there for as long as this is kept.
pub struct Small {
    pub window: isize,
    /// It is a call in Discord, and not a video.
    pub call: bool,
    child: Child,
    last: String,
}
impl Small {
    /// Say how it is to be, on one line. What has not changed is not said again.
    pub fn tell(&mut self, line: String) {
        if let Some(i) = self.child.stdin.as_mut().filter(|_| line != self.last) {
            let _ = i.write_all(format!("{line}\n").as_bytes());
            self.last = line;
        }
    }
}
impl Drop for Small {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        // Nobody else waits for it.
        let _ = self.child.try_wait();
    }
}
pub fn start(window: isize, call: bool, said: impl Fn(Said) + Send + 'static) -> Option<Small> {
    let mut c = Command::new(std::env::current_exe().ok()?);
    c.args([ARG, &window.to_string()]).args(call.then_some(CALL));
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    let out = child.stdout.take()?;
    util::thread("video", move || {
        BufReader::new(out).lines().map_while(std::result::Result::ok).filter_map(|l| Said::read(&l)).for_each(said);
        // It has ended, and brings Discord back before that. If not, it has crashed.
        if call {
            recover(window);
        }
    });
    Some(Small { window, call, child, last: String::new() })
}

/// Whether most of a window is behind another one, or it is not on the screen at all.
pub fn hidden(h: isize, behind: isize) -> bool {
    let of = |h| {
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd(h), &mut r) }.ok().map(|_| r)
    };
    let (Some(a), Some(b)) = (of(h), of(behind)) else { return false };
    let size = |r: &RECT| (r.right - r.left).max(0) as i64 * (r.bottom - r.top).max(0) as i64;
    let both = RECT { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) };
    size(&both) * 2 > size(&a)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `LOOK`: the number of a window.
    #[test]
    #[ignore = "looks at a window"]
    fn what_is_in_a_call() {
        let _ = unsafe { windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED) };
        let h: isize = std::env::var("LOOK").unwrap().parse().unwrap();
        let (_awake, mut seen, since) = (Awake::new(), vec![], Instant::now());
        let done = glimpse(hwnd(h), page(hwnd(h)).unwrap(), Duration::from_millis(200), true, |g| {
            seen.push(g);
            since.elapsed() < Duration::from_millis(2500)
        });
        println!("{done:?}, {} pictures, {} green", seen.len(), seen.last().map_or(0, |g| g.green.iter().filter(|g| **g).count()));
        tiles(&seen).iter().for_each(|t| println!("{t:?}"));
    }
    /// `LOOK`: the number of a window.
    #[test]
    #[ignore = "looks at a window"]
    fn where_the_video_is() {
        let _ = unsafe { windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED) };
        let h: isize = std::env::var("LOOK").unwrap().parse().unwrap();
        let (_awake, since) = (Awake::new(), Instant::now());
        println!("page {:?}", whole(h));
        find(h, move |p| println!("{:.1} s: {p:?}, {} x {}", since.elapsed().as_secs_f32(), p.2 - p.0, p.3 - p.1));
        std::thread::sleep(Duration::from_secs(30));
    }
    /// `TUCK`: the number of a minimised window.
    #[test]
    #[ignore = "moves a window"]
    fn a_minimised_window_goes_on() {
        let h: isize = std::env::var("TUCK").unwrap().parse().unwrap();
        let _ = unsafe { windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED) };
        let front = unsafe { GetForegroundWindow() };
        let place = || {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            unsafe { GetWindowPlacement(hwnd(h), &mut p) }.unwrap();
            p.rcNormalPosition
        };
        let was = place();
        let t = Tucked::new(h).expect("minimised");
        println!("away {} front changed {}", is_away(h), front != unsafe { GetForegroundWindow() });
        let _awake = Awake::new();
        std::thread::sleep(Duration::from_millis(300));
        let (mut n, mut changed, mut last) = (0, 0, smooth_core::video::Grey::default());
        let since = Instant::now();
        // Another size makes it paint itself anew, even if nothing else goes on in it.
        util::thread("size", move || unsafe {
            if std::env::var("SIZE").is_err() {
                return;
            }
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd(h), &mut r);
            for i in 0..8 {
                std::thread::sleep(Duration::from_millis(300));
                let _ = SetWindowPos(hwnd(h), None, 0, 0, r.right - r.left + (i + 1) % 2 * 80, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        });
        let seen = glimpse(hwnd(h), page(hwnd(h)).unwrap(), Duration::from_millis(100), false, |g| {
            n += 1;
            changed += (g != last) as u32;
            last = g;
            since.elapsed() < Duration::from_secs(3)
        });
        println!("{seen:?}");
        let (lo, hi) = last.dots.iter().fold((255, 0), |(l, h), d| (*d.min(&l), *d.max(&h)));
        println!("pictures {n}, different {changed}, {}x{} shades {lo} to {hi}", last.w, last.h);
        t.back(false);
        std::thread::sleep(Duration::from_millis(300));
        let back = (unsafe { IsIconic(hwnd(h)) }.as_bool(), place() == was);
        // As if the process had crashed.
        if std::env::var("CRASH").is_ok() {
            let _ = Tucked::new(h);
            recover(h);
            std::thread::sleep(Duration::from_millis(300));
            println!("after a crash: minimised {}, on a screen {}", unsafe { IsIconic(hwnd(h)) }.as_bool(), unsafe { !MonitorFromRect(&place(), MONITOR_DEFAULTTONULL).is_invalid() });
        }
        println!("minimised again {}, in its place {}", back.0, back.1);
    }
    #[test]
    fn understands_the_small_one() {
        assert_eq!(
            ["closed\r", "toggle", "width 420", "width x", "", "leave"].map(Said::read),
            [Some(Said::Closed), Some(Said::Toggle), Some(Said::Width(420)), None, None, Some(Said::Wish(Wish::Leave))]
        );
    }
}
