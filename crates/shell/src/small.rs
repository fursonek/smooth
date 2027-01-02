//! A video from a window that is behind others, small on a piece of our glass. Windows draws the picture, so it costs next to nothing.
//! This is the second process, see `smooth_platform::pip`.
use crate::state::State;
use crate::ui::g;
use serde_json::{json, Value};
use smooth_compose::painter::{Painter, TextStyle};
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Shape, Thumbs};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Config, VideoAt};
use smooth_core::discord::Wish;
use smooth_core::{rect, Rect};
use smooth_platform::pip::{self, Ask, Part, Said, Seen};
use smooth_platform::util::{self, hwnd, id, thread};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, ValidateRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

const FOUND: u32 = WM_APP + 1;
const TOLD: u32 = WM_APP + 2;
const END: u32 = WM_APP + 3;
const SEEN: u32 = WM_APP + 4;

const PAD: f32 = 8.0;
/// The words and the keys below the picture.
const FOOT: f32 = 46.0;
const KEY: f32 = 32.0;
/// The keys for a call, below the words.
const ROW: f32 = 40.0;
const RADIUS: f32 = 20.0;
pub const WIDTHS: [u32; 3] = [280, 360, 480];
/// The clock of the way into a corner, and how long that takes.
const GLIDE: usize = 2;
const GLIDES: f32 = 0.24;

/// What the shell says about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    /// The corner it stands in, or the middle of an edge, and which point of it that is: 0 for left and top, 1 for right and bottom.
    pub at: (i32, i32),
    pub anchor: (f32, f32),
    pub width: u32,
    pub scale: f32,
    /// Left, top, right and bottom of what the bar leaves of its screen, and the gap to its edges.
    pub room: [i32; 4],
    pub gap: i32,
    pub dark: bool,
    pub accent: Color,
    /// The windows behind it shine through.
    pub live: bool,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// It is a call, which nobody can stop from here.
    pub call: bool,
    /// Show all of the window if nothing in it looks like a video.
    pub whole: bool,
    /// There are a call and a video, and this is one of them.
    pub both: bool,
    /// Nobody sees it in a stream or a picture of the screen.
    pub secret: bool,
    /// What can be done in the call, and whether it is on.
    pub wishes: Vec<(Wish, bool)>,
}
impl Told {
    pub fn write(&self) -> String {
        json!({
            "at": [self.at.0, self.at.1], "anchor": [self.anchor.0, self.anchor.1], "width": self.width, "scale": self.scale, "room": self.room, "gap": self.gap,
            "dark": self.dark, "accent": self.accent.hex(), "live": self.live, "title": self.title, "artist": self.artist, "playing": self.playing, "call": self.call, "whole": self.whole, "both": self.both, "secret": self.secret,
            "wishes": self.wishes.iter().map(|(w, on)| json!([w.word(), on])).collect::<Vec<_>>(),
        })
        .to_string()
    }
    fn read(line: &str) -> Option<Told> {
        let v: Value = serde_json::from_str(line).ok()?;
        let n = |p: &str| v.pointer(p).and_then(Value::as_f64);
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        Some(Told {
            at: (n("/at/0")? as i32, n("/at/1")? as i32),
            anchor: (n("/anchor/0")? as f32, n("/anchor/1")? as f32),
            width: n("/width")? as u32,
            scale: n("/scale")? as f32,
            room: [n("/room/0")? as i32, n("/room/1")? as i32, n("/room/2")? as i32, n("/room/3")? as i32],
            gap: n("/gap")? as i32,
            dark: v["dark"] == true,
            accent: Color::parse(&text("accent"))?,
            live: v["live"] == true,
            title: text("title"),
            artist: text("artist"),
            playing: v["playing"] == true,
            call: v["call"] == true,
            whole: v["whole"] == true,
            both: v["both"] == true,
            secret: v["secret"] == true,
            wishes: v["wishes"].as_array().into_iter().flatten().filter_map(|w| Some((Wish::read(w[0].as_str()?)?, w[1] == true))).collect(),
        })
    }
}

/// Where the small one stands on a screen whose bar leaves this room, and which point of it that is.
pub fn place(at: VideoAt, room: RECT, gap: i32, pill: (i32, i32, bool)) -> ((i32, i32), (f32, f32)) {
    let (l, r, t, b) = (room.left + gap, room.right - gap, room.top + gap, room.bottom - gap);
    match at {
        VideoAt::BottomLeft => ((l, b), (0.0, 1.0)),
        VideoAt::BottomRight => ((r, b), (1.0, 1.0)),
        VideoAt::TopLeft => ((l, t), (0.0, 0.0)),
        VideoAt::TopRight => ((r, t), (1.0, 0.0)),
        VideoAt::Pill => ((pill.0, pill.1), (0.5, if pill.2 { 1.0 } else { 0.0 })),
    }
}

/// The corner nearest to a window that was let go there: whether it is on the right, whether at the bottom, and where that is.
fn corner(w: RECT, room: [i32; 4], gap: i32) -> ((bool, bool), (i32, i32)) {
    let [l, t, r, b] = room;
    let (right, bottom) = (w.left + w.right > l + r, w.top + w.bottom > t + b);
    ((right, bottom), (if right { r - gap } else { l + gap }, if bottom { b - gap } else { t + gap }))
}

/// The parts of it: its size, the picture, the words, and the keys to stop and to close.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Parts {
    size: (f32, f32),
    picture: Rect,
    words: Rect,
    toggle: Rect,
    /// From the call to the video, or back; empty if there is only one.
    switch: Rect,
    close: Rect,
    /// For a call in place of the one to stop: the picture before, whether it chooses by itself, and the next one.
    steps: [Rect; 3],
    /// The row of what can be done in a call; empty without.
    row: Rect,
}
fn parts(width: f32, (w, h): (f32, f32), steps: bool, row: bool, both: bool) -> Parts {
    let most = width - 2.0 * PAD;
    // One that is higher than wide gets no more room than a square.
    let k = (most / w.max(1.0)).min(most / h.max(1.0));
    let (pw, ph) = (w * k, h * k);
    let foot = rect(PAD, PAD + ph, most, FOOT + PAD);
    let mut q = rect(foot.x + 6.0, foot.y, foot.w - 6.0, foot.h);
    let close = q.cut_right(KEY).center(KEY, KEY);
    q.cut_right(2.0);
    let switch = if both { q.cut_right(KEY - 2.0).center(KEY - 2.0, KEY) } else { Rect::default() };
    let (mut toggle, mut keys) = (Rect::default(), [Rect::default(); 3]);
    if steps {
        keys.iter_mut().rev().for_each(|k| *k = q.cut_right(KEY - 4.0).center(KEY - 4.0, KEY));
    } else {
        toggle = q.cut_right(KEY).center(KEY, KEY);
    }
    q.cut_right(8.0);
    let more = if row { ROW } else { 0.0 };
    let row = rect(PAD, foot.bottom() - 2.0, most, more);
    Parts { row, size: (width, 2.0 * PAD + ph + FOOT + more), picture: rect(PAD + (most - pw) / 2.0, PAD, pw, ph), words: q, toggle, switch, close, steps: keys }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Key {
    Toggle,
    Switch,
    Before,
    Auto,
    Next,
    Wish(Wish, bool),
    Close,
}

/// Since when, from where and to where.
type Glide = (Instant, (i32, i32), (i32, i32));

struct Small {
    me: HWND,
    source: isize,
    told: Told,
    /// Where the shell wants it, which is not where somebody may have dragged it.
    wished: ((i32, i32), (f32, f32)),
    pal: Palette,
    cfg: Config,
    part: Option<Part>,
    /// Of a call: which of its pictures this is.
    seen: Option<Seen>,
    ask: Option<Sender<Ask>>,
    over: Option<Key>,
    /// Where the pointer went down, where the window was, and whether it has moved since.
    pressed: Option<(POINT, (i32, i32), bool)>,
    /// On its way into a corner: since when, from where and to where.
    glide: Option<Glide>,
    /// A minimised Discord is next to the screens meanwhile.
    tucked: Option<pip::Tucked>,
    awake: Option<pip::Awake>,
    glass: Glass,
    layer: Layer,
    thumbs: Thumbs,
    _target: DesktopWindowTarget,
    gfx: Rc<Gfx>,
}
thread_local!(static SMALL: RefCell<Option<Small>> = const { RefCell::new(None) });

impl Small {
    fn new(me: HWND, source: isize, told: Told) -> Result<Small> {
        let cfg = Config::load(&crate::app::file("config.toml"));
        let gfx = Gfx::new()?;
        gfx.shared.set_family(&cfg.look.font);
        let target = unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(me, false)? };
        let glass = Glass::new(&gfx, (1.0, 1.0))?;
        let root = gfx.compositor.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&glass.root)?;
        target.SetRoot(&root)?;
        let layer = gfx.layer()?;
        glass.content.Children()?.InsertAtTop(&layer.visual)?;
        let pal = Palette::new(true, told.accent, 0.7);
        let mut s = Small {
            me,
            source,
            wished: (told.at, told.anchor),
            told,
            pal,
            cfg,
            part: None,
            seen: None,
            ask: None,
            over: None,
            pressed: None,
            glide: None,
            tucked: None,
            awake: None,
            glass,
            layer,
            thumbs: Thumbs::new(id(me)),
            _target: target,
            gfx,
        };
        s.style()?;
        Ok(s)
    }
    fn style(&mut self) -> Result<()> {
        let mut st = State::new(self.cfg.clone(), util::system_look());
        st.contrast = util::contrast();
        st.colour(self.told.dark, self.told.accent);
        self.pal = st.pal;
        let back = if self.told.live && st.contrast.is_none() { Backdrop::Live } else { Backdrop::Solid };
        self.glass.style(&GlassStyle::new(&self.gfx, back, self.told.scale, (0.0, 1.0), (0.0, 1.0))?, &self.pal)
    }
    fn parts(&self) -> Parts {
        let p = self.part.unwrap_or((0, 0, 16, 9));
        parts(self.told.width as f32, ((p.2 - p.0) as f32, (p.3 - p.1) as f32), self.told.call && self.seen.is_some_and(|s| s.of > 1), !self.told.wishes.is_empty(), self.told.both)
    }
    fn keys(&self, p: &Parts) -> Vec<(Key, Rect, char, f32)> {
        let close = (Key::Close, p.close, g::CLOSE, 12.0);
        let switch = (Key::Switch, p.switch, if self.told.call { g::VIDEO } else { g::HEADPHONES }, 15.0);
        let switch = self.told.both.then_some(switch);
        if !self.told.call {
            let toggle = (Key::Toggle, p.toggle, if self.told.playing { g::PAUSE } else { g::PLAY }, 15.0);
            return [toggle].into_iter().chain(switch).chain([close]).collect();
        }
        let [a, b, c] = p.steps;
        let steps = [(Key::Before, a, g::LEFT, 12.0), (Key::Auto, b, g::REFRESH, 14.0), (Key::Next, c, g::RIGHT, 12.0)];
        let (mut row, n) = (p.row, self.told.wishes.len().max(1) as f32);
        let each = (row.w - 6.0 * (n - 1.0)) / n;
        let wishes = self.told.wishes.iter().map(|(w, on)| {
            let r = row.cut_left(each);
            row.cut_left(6.0);
            let glyph = match w {
                Wish::Mute => [g::MIC, g::MIC_OFF][*on as usize],
                Wish::Deafen => [g::HEADPHONES, g::MUTE][*on as usize],
                Wish::Stream => g::SCREEN,
                Wish::Leave => g::HANG_UP,
            };
            (Key::Wish(*w, *on), r.center(r.w, KEY), glyph, 15.0)
        });
        let wishes: Vec<_> = wishes.collect();
        steps.into_iter().filter(|s| s.1.w > 0.0).chain(switch).chain([close]).chain(wishes).collect()
    }
    /// Everything anew, for another size, place or look.
    fn lay(&mut self) -> Result<()> {
        let seen = if self.told.secret { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        let _ = unsafe { SetWindowDisplayAffinity(self.me, seen) };
        // The own stream would be in that too.
        if self.part.is_none() && self.told.whole && !self.streams() {
            self.part = pip::whole(self.source);
            if let Some(p) = self.part {
                self.thumbs.cut(p);
            }
        }
        if self.part.is_none() {
            return Ok(());
        }
        let (p, k) = (self.parts(), self.told.scale);
        let (w, h) = ((p.size.0 * k).round(), (p.size.1 * k).round());
        let (x, y) = (self.told.at.0 - (w * self.told.anchor.0) as i32, self.told.at.1 - (h * self.told.anchor.1) as i32);
        // What the shell says in between does not take it there at once.
        let (x, y) = self.glides().unwrap_or((x, y));
        let first = !self.glass.visible();
        unsafe { SetWindowPos(self.me, Some(HWND_TOPMOST), x, y, w as i32, h as i32, SWP_NOACTIVATE | SWP_SHOWWINDOW)? };
        self.glass.resize_overlay(w, h)?;
        let round = self.cfg.look.corners / 100.0;
        self.glass.move_to(Shape { rect: rect(0.0, 0.0, w, h), radius: RADIUS * k * round }, None)?;
        self.paint()?;
        let r = p.picture;
        self.thumbs.show(&[(self.source, rect((r.x * k).round(), (r.y * k).round(), (r.w * k).round(), (r.h * k).round()))], 12.0 * k * round);
        if first {
            self.glass.show()?;
            self.glass.fade_in(Duration::from_millis(180))?;
            Said::Shown.tell();
        }
        Ok(())
    }
    fn paint(&self) -> Result<()> {
        let (p, c, t) = (self.parts(), self.pal, &self.told);
        self.layer.paint(p.size.0, p.size.1, t.scale, |q: &mut Painter| {
            // Before the first picture, and around one that Windows makes a dot too small.
            q.fill(p.picture, 12.0 * self.cfg.look.corners / 100.0, c.well);
            let style = |size, weight, color| TextStyle { size, weight, align: Align::Left, color, wrap: false };
            let w = p.words;
            let kept = self.seen.filter(|s| s.kept).map(|s| format!("{} of {}, stays until you change it", s.n, s.of));
            let below = kept.as_ref().unwrap_or(&t.artist);
            if below.is_empty() {
                q.text(&t.title, w, style(13.0, 600, c.text));
            } else {
                q.text(&t.title, rect(w.x, w.cy() - 18.0, w.w, 19.0), style(13.0, 600, c.text));
                q.text(below, rect(w.x, w.cy() + 1.0, w.w, 17.0), style(12.0, 400, c.faint));
            }
            for (key, r, glyph, size) in self.keys(&p) {
                let on = matches!(key, Key::Wish(_, true));
                if on {
                    q.fill(r, 10.0, c.accent);
                } else if self.over == Some(key) || matches!(key, Key::Wish(..)) {
                    q.fill(r, 10.0, if self.over == Some(key) { c.track } else { c.well });
                }
                // Lit while it chooses by itself.
                q.icon(
                    glyph,
                    r,
                    size,
                    if on {
                        c.on_accent
                    } else if key == Key::Auto && kept.is_none() {
                        c.accent
                    } else {
                        c.text
                    },
                );
            }
        })
    }
    fn key(&self, x: i32, y: i32) -> Option<Key> {
        let (x, y) = (x as f32 / self.told.scale, y as f32 / self.told.scale);
        self.keys(&self.parts()).into_iter().find(|k| k.1.contains(x, y)).map(|k| k.0)
    }
    /// Until there is something to show again.
    fn hide(&mut self) {
        (self.seen, self.part) = (None, None);
        let _ = self.glass.hide();
        let _ = unsafe { ShowWindow(self.me, SW_HIDE) };
    }
    fn streams(&self) -> bool {
        self.told.wishes.contains(&(Wish::Stream, true))
    }
    /// Discord stops painting when it is minimised.
    fn tuck(&mut self) {
        let moved = match &self.tucked {
            Some(t) => t.stay(),
            None if self.told.call => {
                self.tucked = pip::Tucked::new(self.source);
                self.tucked.is_some()
            }
            None => false,
        };
        if let Some(a) = self.awake.as_ref().filter(|_| moved) {
            a.again();
        }
    }
    fn point(&mut self, at: Option<(i32, i32)>) {
        let over = at.and_then(|(x, y)| self.key(x, y));
        if std::mem::replace(&mut self.over, over) != over {
            let _ = self.paint();
        }
    }
    /// Into the nearest corner of the screen it was let go on.
    fn snap(&mut self, w: RECT) {
        let mut room = self.told.room;
        unsafe {
            let here = MonitorFromWindow(self.me, MONITOR_DEFAULTTONEAREST);
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            // The shell tells of the screen with the bar that is in use. What others have free is known to Windows.
            if MonitorFromPoint(POINT { x: (room[0] + room[2]) / 2, y: (room[1] + room[3]) / 2 }, MONITOR_DEFAULTTONEAREST) != here && GetMonitorInfoW(here, &mut m).as_bool() {
                room = [m.rcWork.left, m.rcWork.top, m.rcWork.right, m.rcWork.bottom];
            }
        }
        let ((right, bottom), at) = corner(w, room, self.told.gap);
        (self.told.at, self.told.anchor) = (at, (right as i32 as f32, bottom as i32 as f32));
        let to = (at.0 - if right { w.right - w.left } else { 0 }, at.1 - if bottom { w.bottom - w.top } else { 0 });
        self.glide = Some((Instant::now(), (w.left, w.top), to));
        unsafe { SetTimer(Some(self.me), GLIDE, 7, None) };
        Said::Corner(right, bottom).tell();
    }
    /// Where it is on that way by now; `None` once it has arrived.
    fn glides(&mut self) -> Option<(i32, i32)> {
        let (since, from, to) = self.glide?;
        let t = (since.elapsed().as_secs_f32() / GLIDES).min(1.0);
        if t >= 1.0 {
            self.glide = None;
        }
        // Fast at first, and slowly into the corner.
        let k = 1.0 - (1.0 - t).powi(4);
        let way = |a: i32, b: i32| a + ((b - a) as f32 * k).round() as i32;
        Some((way(from.0, to.0), way(from.1, to.1)))
    }
    fn hear(&mut self, mut t: Told) {
        let wished = (t.at, t.anchor);
        // It was dragged into the very corner the shell has now written down, maybe on another screen.
        if std::mem::replace(&mut self.wished, wished) == wished || t.anchor == self.told.anchor && self.told.at != t.at && self.told.room == t.room {
            (t.at, t.anchor) = (self.told.at, self.told.anchor);
        }
        let was = std::mem::replace(&mut self.told, t);
        let streams = self.streams();
        if let Some(a) = self.ask.as_ref().filter(|_| was.wishes.contains(&(Wish::Stream, true)) != streams) {
            let _ = a.send(Ask::Mine(streams));
        }
        let t = &self.told;
        if let Some(a) = self.ask.as_ref().filter(|_| was.artist != t.artist) {
            let _ = a.send(Ask::Talk);
        }
        if (was.dark, was.accent, was.live, was.scale) != (t.dark, t.accent, t.live, t.scale) {
            let _ = self.style();
        }
        let _ = self.lay();
    }
}

fn front() -> POINT {
    let (x, y) = util::cursor();
    POINT { x, y }
}

extern "system" fn procedure(me: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    fn with<T>(f: impl FnOnce(&mut Small) -> T) -> Option<T> {
        // Windows calls in here again while a window is moved.
        SMALL.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
    }
    let at = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    unsafe {
        match m {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_PAINT => {
                let _ = ValidateRect(Some(me), None);
            }
            WM_MOUSEMOVE => {
                let to = with(|s| {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: me, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                    s.point(Some(at));
                    let (now, far) = (front(), 5.0 * s.told.scale);
                    let (from, corner, moved) = s.pressed.as_mut()?;
                    let (dx, dy) = (now.x - from.x, now.y - from.y);
                    *moved |= dx.abs().max(dy.abs()) as f32 > far;
                    moved.then_some((corner.0 + dx, corner.1 + dy))
                });
                if let Some((x, y)) = to.flatten() {
                    let _ = SetWindowPos(me, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
            WM_MOUSELEAVE => {
                with(|s| s.point(None));
            }
            WM_LBUTTONDOWN => {
                let mut r = RECT::default();
                let _ = GetWindowRect(me, &mut r);
                with(|s| {
                    s.glide = None;
                    s.pressed = Some((front(), (r.left, r.top), false));
                });
                SetCapture(me);
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                let mut r = RECT::default();
                let _ = GetWindowRect(me, &mut r);
                let does = with(|s| {
                    let (.., moved) = s.pressed.take()?;
                    if moved {
                        s.snap(r);
                        return None;
                    }
                    let key = s.key(at.0, at.1);
                    let step = match key {
                        Some(Key::Before) => Some(Ask::Step(-1)),
                        Some(Key::Next) => Some(Ask::Step(1)),
                        Some(Key::Auto) => Some(Ask::Auto),
                        _ => None,
                    };
                    if let (Some(a), Some(to)) = (step, &s.ask) {
                        let _ = to.send(a);
                    }
                    Some((key, s.source, if key.is_none() { s.tucked.take() } else { None }))
                });
                match does.flatten() {
                    Some((Some(Key::Switch), ..)) => Said::Switch.tell(),
                    Some((Some(Key::Toggle), ..)) => Said::Toggle.tell(),
                    Some((Some(Key::Wish(w, _)), ..)) => Said::Wish(w).tell(),
                    Some((Some(Key::Close), ..)) => {
                        Said::Closed.tell();
                        PostQuitMessage(0);
                    }
                    // It was clicked, so it may say who comes to the front.
                    Some((Some(_), ..)) => {}
                    Some((None, source, tucked)) => {
                        if let Some(t) = tucked {
                            t.back(true);
                        }
                        let _ = SetForegroundWindow(hwnd(source));
                    }
                    None => {}
                }
            }
            WM_MOUSEWHEEL => {
                let up = (w.0 >> 16) as i16 > 0;
                with(|s| {
                    s.told.width = (s.told.width as i32 + if up { 40 } else { -40 }).clamp(240, 800) as u32;
                    Said::Width(s.told.width).tell();
                    let _ = s.lay();
                });
            }
            FOUND => {
                let part = *Box::from_raw(l.0 as *mut Part);
                with(|s| {
                    s.part = Some(part);
                    s.thumbs.cut(part);
                    let _ = s.lay();
                });
            }
            SEEN => {
                let Some(seen) = *Box::from_raw(l.0 as *mut Option<Seen>) else {
                    with(Small::hide);
                    return LRESULT(0);
                };
                with(|s| {
                    (s.seen, s.part) = (Some(seen), Some(seen.part));
                    s.thumbs.cut(seen.part);
                    let _ = s.lay();
                });
            }
            TOLD => {
                let t = *Box::from_raw(l.0 as *mut Told);
                with(|s| s.hear(t));
            }
            END => PostQuitMessage(0),
            WM_TIMER if w.0 == GLIDE => match with(Small::glides).flatten() {
                Some((x, y)) => {
                    let _ = SetWindowPos(me, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
                None => {
                    let _ = KillTimer(Some(me), GLIDE);
                }
            },
            WM_TIMER => {
                let gone = with(|s| {
                    s.tuck();
                    // After the driver of the graphics card has started over.
                    if s.gfx.recover() || !s.thumbs.healthy() {
                        s.thumbs.recover();
                        let _ = s.lay();
                    }
                    !IsWindow(Some(hwnd(s.source))).as_bool()
                });
                if gone == Some(true) {
                    PostQuitMessage(0);
                }
            }
            _ => return DefWindowProcW(me, m, w, l),
        }
    }
    LRESULT(0)
}

/// Hand something over to the thread of the window.
fn post<T>(to: isize, m: u32, what: T) {
    let p = Box::into_raw(Box::new(what));
    unsafe {
        if PostMessageW(Some(hwnd(to)), m, WPARAM(0), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

pub fn serve(args: &[String]) -> Result<()> {
    let source = args.first().and_then(|a| a.parse::<isize>().ok()).ok_or_else(Error::empty)?;
    let call = args.iter().any(|a| a == pip::CALL);
    let mut first = String::new();
    let _ = std::io::stdin().read_line(&mut first);
    let told = Told::read(&first).ok_or_else(Error::empty)?;
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let (hi, class) = (GetModuleHandleW(None)?, w!("SmoothVideo"));
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: hi.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let me = CreateWindowExW(style, class, w!("Uni Launcher video"), WS_POPUP, told.at.0, told.at.1, 1, 1, None, None, Some(hi.into()), None)?;
        util::see_behind(id(me));
        let on = BOOL(1);
        for what in [DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_EXCLUDED_FROM_PEEK] {
            let _ = DwmSetWindowAttribute(me, what, &on as *const _ as _, 4);
        }
        SMALL.set(Some(Small::new(me, source, told)?));
        // Before anything is looked for, as what is not painted does not move.
        let mut awake = pip::Awake::new().ok();
        SMALL.with_borrow_mut(|s| s.iter_mut().for_each(|s| s.awake = awake.take()));
        SetTimer(Some(me), 1, 1000, None);
        let at = id(me);
        if call {
            let (ask, asked) = channel();
            SMALL.with_borrow_mut(|s| {
                if let Some(s) = s {
                    s.tuck();
                    if s.streams() {
                        let _ = ask.send(Ask::Mine(true));
                    }
                    s.ask = Some(ask);
                }
            });
            pip::find_call(source, asked, move |s| post(at, SEEN, s));
        } else {
            pip::find(source, move |p| post(at, FOUND, p));
        }
        thread("input", move || {
            for t in std::io::stdin().lines().map_while(std::result::Result::ok).filter_map(|l| Told::read(&l)) {
                post(at, TOLD, t);
            }
            let _ = PostMessageW(Some(hwnd(at)), END, WPARAM(0), LPARAM(0));
        });
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
        let tucked = SMALL.take().and_then(|mut s| s.tucked.take());
        if let Some(t) = tucked {
            t.back(GetForegroundWindow() == hwnd(source));
        }
        let _ = DestroyWindow(me);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_told_arrives() {
        let t = Told {
            at: (-5, 900),
            anchor: (0.5, 1.0),
            width: 360,
            scale: 1.25,
            room: [-1920, 0, 0, 1040],
            gap: 12,
            dark: true,
            accent: smooth_core::color::rgb(0x7aa2f7),
            live: false,
            title: "A \"song\"\nin two lines".into(),
            artist: "Ä".into(),
            playing: true,
            call: true,
            whole: false,
            both: true,
            secret: true,
            wishes: vec![(Wish::Mute, true), (Wish::Leave, false)],
        };
        let line = t.write();
        assert!(!line.contains('\n'));
        assert_eq!(Told::read(&line), Some(t));
        assert_eq!(Told::read("{}"), None);
    }
    #[test]
    fn it_goes_into_the_nearest_corner() {
        let (room, at) = ([0, 0, 1920, 1100], |l, t| RECT { left: l, top: t, right: l + 360, bottom: t + 260 });
        assert_eq!(corner(at(700, 800), room, 10), ((false, true), (10, 1090)));
        assert_eq!(corner(at(1000, 100), room, 10), ((true, false), (1910, 10)));
        assert_eq!(corner(at(-1700, 20), [-1920, 0, 0, 1040], 10), ((false, false), (-1910, 10)));
        assert_eq!(corner(at(-400, 900), [-1920, 0, 0, 1040], 10), ((true, true), (-10, 1030)));
    }
    #[test]
    fn every_video_fits() {
        for (shape, steps) in [(1920.0, 1080.0), (1080.0, 1920.0), (500.0, 500.0), (2560.0, 1080.0), (1.0, 0.0)].into_iter().flat_map(|s| [(s, false), (s, true)]) {
            for w in WIDTHS {
                let p = parts(w as f32, shape, steps, steps, true);
                let all = rect(0.0, 0.0, p.size.0, p.size.1);
                for r in [p.picture, p.words, p.toggle, p.switch, p.steps[0], p.steps[1], p.steps[2], p.close] {
                    assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= all.w + 0.1 && r.bottom() <= all.h + 0.1, "{shape:?} {r:?} in {all:?}");
                }
                let first = if steps { p.steps[0] } else { p.toggle };
                assert!(
                    p.words.w > 60.0
                        && p.words.right() <= first.x
                        && p.toggle.right() <= p.switch.x
                        && p.steps[2].right() <= p.switch.x
                        && p.switch.right() <= p.close.x
                        && p.picture.bottom() <= first.y + 8.0
                );
                assert!(p.size.1 <= p.size.0 + FOOT + p.row.h && p.row.bottom() <= p.size.1 && (!steps || p.row.y >= p.close.bottom() - 1.0));
            }
        }
    }
    #[test]
    fn it_stands_where_it_was_wished_for() {
        let room = RECT { left: 0, top: 0, right: 1920, bottom: 1100 };
        assert_eq!(place(VideoAt::default(), room, 10, (960, 1090, true)), ((10, 1090), (0.0, 1.0)));
        assert_eq!(place(VideoAt::TopRight, room, 10, (960, 1090, true)), ((1910, 10), (1.0, 0.0)));
        assert_eq!(place(VideoAt::Pill, room, 10, (960, 60, false)), ((960, 60), (0.5, 0.0)));
    }
}
