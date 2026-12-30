//! The island at the top of the screen: when it is there, on which screen, and what the mouse and the keyboard do
//! with it. What it shows is decided in `core/notch.rs`, what that looks like in `views/notch.rs`.
//!
//! It has two small windows of its own instead of a place in those of the bar. Those cover a whole screen, exist only on
//! screens with a bar, and go away together with it; this one has to be there without a bar, too, and over a window that has
//! sent the bar away. The first is as large as the largest form and lets every click through; the second takes the clicks and
//! is cut to exactly what can be seen. While nothing goes on both are hidden, and nothing is painted, timed or moved.
//!
//! To be called while it is away, the second one keeps a line of one pixel at the upper edge. That only listens for the
//! pointer: it is gone with its first movement there, before anything could be clicked, and comes back once the pointer has
//! left. The tabs of a browser below it stay usable up to the edge.
//!
//! Nothing here asks around by itself. It lives from what the program knows anyway, and says to `App::demand` what it needs.
//!
//! Brought over from Desktopsoftware by rafatahmed210907 (github.com/rafatahmed210907/desktopsoftware-claude, GPL-3.0).
use crate::acts::At;
use crate::app::{App, Tick};
use crate::layout;
use crate::overlay::{Overlay, Slot};
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views::{notch as view, topic};
use crate::win::{self, Button, Ev, Touch};
use smooth_compose::parts::Lens;
use smooth_compose::{Backdrop, Bitmap, Gfx, GlassStyle, Layer, Shape};
use smooth_core::color::{Color, Palette};
use smooth_core::config::Edge;
use smooth_core::layout::input_bounds;
use smooth_core::notch::{self as core, arrange, Activity, Look, Places, Scene, Screens, View};
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform::calls::{self, Ringing};
use smooth_platform::notify::Note;
use smooth_platform::power::Battery;
use smooth_platform::util::{self, hwnd, Monitor};
use smooth_platform::wins;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

/// What is open: the day, or one of the activities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Day,
    One(Activity),
}
impl Tab {
    pub fn activity(self) -> Option<Activity> {
        match self {
            Tab::Day => None,
            Tab::One(a) => Some(a),
        }
    }
}
/// The forms it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// The time.
    Rest,
    Pill,
    /// The same without text.
    Icons,
    Bubble(Activity),
    /// Something is said.
    Moment,
    /// A message somebody points at.
    Grown,
    Open(Tab),
    Ringing,
}
/// What can be done with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Open(Tab),
    Answer(u64),
    /// Also for a call that cannot be declined from here: then it is only hidden.
    Decline(u64),
}
/// What it says by itself. Messages and the volume come from where the pill has them.
#[derive(Clone, Debug, PartialEq)]
pub enum Say {
    Battery,
}
impl Say {
    pub fn activity(&self) -> Activity {
        match self {
            Say::Battery => Activity::Charging,
        }
    }
}
pub struct Call {
    pub call: Ringing,
    pub face: Option<Rc<Bitmap>>,
}
impl Call {
    pub fn new(call: Ringing) -> Call {
        let face = call.face.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone()));
        Call { call, face }
    }
}
/// Something made up, to try it out. It stands in for everything else.
#[derive(Default)]
pub struct Sample {
    pub track: Option<smooth_platform::media::Track>,
    pub cover: Option<(Rc<Bitmap>, Option<Color>)>,
    pub downloads: Vec<smooth_platform::loads::Download>,
    pub toast: Option<Toast>,
    pub ringing: Option<Call>,
    pub until: Option<Instant>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Try {
    Call,
    Music,
    Download,
    Message,
}
impl Try {
    pub fn named(s: &str) -> Option<Try> {
        Some(match s {
            "call" => Try::Call,
            "music" => Try::Music,
            "download" => Try::Download,
            "message" => Try::Message,
            _ => return None,
        })
    }
}

/// What the views need to know. Part of the state.
#[derive(Default)]
pub struct NotchState {
    pub places: Places,
    pub open: Option<Tab>,
    /// The screen it is open on, or where somebody points at the message.
    pub on: isize,
    pub grown: bool,
    pub says: Option<(Say, Instant)>,
    call: Option<Call>,
    /// Messages nobody has looked at, by their numbers, and when they came.
    pub fresh: Vec<(u32, Instant)>,
    /// What went on the last time, and until when something of it is new.
    known: Vec<core::Fact>,
    news: Option<Instant>,
    /// Until when the pill has names for that.
    pub told: Option<Instant>,
    /// When the music stopped.
    pub paused: Option<Instant>,
    /// When the battery of this computer became low.
    pub empty: Option<Instant>,
    pub sample: Option<Box<Sample>>,
}
impl NotchState {
    pub fn ringing(&self) -> Option<&Call> {
        self.sample.as_ref().map_or(self.call.as_ref(), |s| s.ringing.as_ref())
    }
    /// For looking at one without anybody calling.
    pub fn ring(&mut self, call: Ringing) {
        self.call = Some(Call::new(call));
    }
}

/// The pill, or whatever it has become, and the bubbles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Main,
    Bubble(usize),
}
impl Part {
    /// For screen readers, which know the places of the bar.
    pub fn slot(self) -> Slot {
        match self {
            Part::Main => Slot::Pop,
            Part::Bubble(0) => Slot::Sheet,
            Part::Bubble(_) => Slot::Note,
        }
    }
    fn of(s: Slot) -> Part {
        match s {
            Slot::Sheet => Part::Bubble(0),
            Slot::Note => Part::Bubble(1),
            _ => Part::Main,
        }
    }
}

/// One part of it on the screen, and what it was painted from.
struct Piece {
    what: Face,
    facts: String,
    s: Surface,
}

/// What stays free around the largest form, for shadows and for going a little too far.
const AROUND: f32 = 44.0;
/// How far below the bar it floats, if that is at the top as well.
const BELOW: f32 = 6.0;

struct Pane {
    m: Monitor,
    /// Pixels for one unit.
    k: f32,
    ctx: Ctx,
    /// The window, in pixels of the desktop.
    at: (i32, i32, i32, i32),
    /// The bar is at the top there: it floats below that instead of hanging from the edge.
    floats: bool,
    show: isize,
    input: isize,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    style: GlassStyle,
    _wall: Option<Layer>,
    lens: Lens,
    main: Option<Piece>,
    bubbles: Vec<(Activity, Piece)>,
    leaving: Vec<(Surface, Instant)>,
    view: View,
    /// All of it is on its way up, and out of sight then.
    gone: Option<Instant>,
    region: Vec<(i32, i32, i32, i32, i32)>,
    bounds: (i32, i32, i32, i32),
    /// Listening for the pointer at the edge.
    listens: bool,
    full: bool,
}

/// Of the glass, for one screen. `wall`: the blurred wallpaper of that screen, if the glass is made of it.
fn style(gfx: &Rc<Gfx>, st: &State, k: f32, m: &Monitor, at: (i32, i32, i32, i32), solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<(GlassStyle, Option<Layer>)> {
    let (backdrop, layer) = match wall {
        _ if solid || st.cfg.notch.look == Look::Black => (Backdrop::Solid, None),
        // Only the part of it that is behind this window.
        Some(b) => {
            let small = 0.25;
            let (w, h) = (at.2 as f32 * small, at.3 as f32 * small);
            let l = gfx.layer()?;
            let whole = rect((m.x - at.0) as f32 * small, (m.y - at.1) as f32 * small, m.w as f32 * small, m.h as f32 * small);
            l.paint(w, h, 1.0, |p| p.image_part(b, whole, p.area(), 0.0, 1.0))?;
            l.stretch()?;
            (Backdrop::Wallpaper(l.brush().cast()?), Some(l))
        }
        None => (Backdrop::Live, None),
    };
    Ok((GlassStyle::new(gfx, backdrop, k, Overlay::shadow(st), (0.0, 1.0))?, layer))
}

impl Pane {
    fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor, floats: bool, solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<Pane> {
        let k = scale_of(st, m);
        // Its bubbles push the pill to the left, and it stays in the middle all the same.
        let w = (((core::MOST.0 + 2.0 * (AROUND + 2.0 * (core::HIGH + core::GAP))) * k).ceil() as i32).min(m.w);
        let h = (((core::MOST.1 + AROUND + BELOW) * k).ceil() as i32).min(m.h);
        // Below the bar the window begins where that ends, so it comes out from behind it.
        let y = if floats { (layout::strip(st) * m.scale * st.cfg.general.size / 100.0).round() as i32 } else { 0 };
        let at = (m.x + (m.w - w) / 2, m.y + y, w, h);
        let (show, input) = win::pair(at.0, at.1, w, h)?;
        let made = || -> Result<Pane> {
            let c = &gfx.compositor;
            let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd(show), false)? };
            let root = c.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            let (style, _wall) = style(gfx, st, k, m, at, solid, wall)?;
            Ok(Pane {
                m: m.clone(),
                k,
                ctx: Ctx { apps: 0, monitor: m.id, w: w as f32 / k, h: h as f32 / k },
                at,
                floats,
                show,
                input,
                _target: target,
                root,
                style,
                _wall,
                lens: Lens::new(gfx)?,
                main: None,
                bubbles: vec![],
                leaving: vec![],
                view: View::Away,
                gone: None,
                region: vec![],
                bounds: (0, 0, 1, 1),
                listens: false,
                full: false,
            })
        };
        made().inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }

    fn surface(&self, p: Part) -> Option<&Surface> {
        match p {
            Part::Main => self.main.as_ref().map(|m| &m.s),
            Part::Bubble(n) => self.bubbles.get(n).map(|b| &b.1.s),
        }
    }
    fn parts(&self) -> impl Iterator<Item = (Part, &Surface)> {
        let bubbles = self.bubbles.iter().enumerate().map(|(n, b)| (Part::Bubble(n), &b.1.s));
        self.main.iter().map(|m| (Part::Main, &m.s)).chain(bubbles)
    }
    fn with<R>(&mut self, gfx: &Rc<Gfx>, st: &State, motion: Motion, p: Part, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx, st, motion, ctx: self.ctx, scale: self.k, lens: &self.lens };
        let s = match p {
            Part::Main => self.main.as_mut().map(|m| &mut m.s),
            Part::Bubble(n) => self.bubbles.get_mut(n).map(|b| &mut b.1.s),
        }?;
        Some(f(&cx, s))
    }
    /// A point of the desktop, in units of the window.
    fn point(&self, x: i32, y: i32) -> (f32, f32) {
        ((x - self.at.0) as f32 / self.k, (y - self.at.1) as f32 / self.k)
    }
    fn hit(&self, x: i32, y: i32) -> Option<(Part, Option<Place>)> {
        let (x, y) = self.point(x, y);
        self.parts().find_map(|(p, s)| s.local(x, y).map(|(lx, ly)| (p, s.page.hit(lx, ly))))
    }
    fn spot(&self, p: Part, at: Place) -> Option<(&Spot, Rect)> {
        let s = self.surface(p)?;
        Some((s.page.spot(at)?, s.page.place(at)?.offset(s.rect.x, s.rect.y)))
    }

    /// Bring it in line with the state. The colours in `st` are those of the notch.
    fn refresh(&mut self, gfx: &Rc<Gfx>, st: &State, motion: Motion, scene: Scene, listens: bool) -> Result<()> {
        let view = View::of(scene);
        let open = st.notch.open.filter(|_| view == View::Open);
        let face = match view {
            View::Away => None,
            View::Rest => Some(Face::Rest),
            View::Pill => Some(view::pill(st, Instant::now())),
            View::Moment if st.notch.grown && st.notch.on == self.m.id && scene.moment == Some(Activity::Messages) => Some(Face::Grown),
            View::Moment => Some(Face::Moment),
            View::Open => open.map(Face::Open),
            View::Ringing => Some(Face::Ringing),
        };
        self.view = view;
        self.listens = listens && face.is_none();
        let Some(face) = face else {
            self.leave(motion)?;
            self.mask(st);
            return Ok(());
        };
        let sh = gfx.shared.clone();
        let what = What::Notch(face);
        let beside = if view.has_bubbles() { st.notch.places.beside(open.and_then(Tab::activity)) } else { vec![] };
        let g = arrange(view::size(st, &sh, &face), beside.len(), view::beside(st, &face), self.ctx.w, if self.floats { BELOW } else { 0.0 });
        let cx = Cx { gfx, st, motion, ctx: self.ctx, scale: self.k, lens: &self.lens };
        let turned = self.gone.take().is_some();
        let hidden = self.main.is_none();
        if hidden {
            win::visible(self.show, true);
            win::raise(self.show);
        }
        let facts = view::facts(st, &face);
        match &mut self.main {
            Some(p) => {
                let dirty = if p.facts != facts { topic::ALL } else { 0 };
                p.s.update(&cx, &what, g.main, dirty, motion.island())?;
                (p.what, p.facts) = (face, facts);
                hang(st, &p.s, self.floats, self.k)?;
            }
            None => self.main = Some(come(&cx, &self.style, &self.root, self.at, face, facts, g.main, self.floats)?),
        }
        let mut old = std::mem::take(&mut self.bubbles);
        for (a, r) in beside.into_iter().zip(g.bubbles) {
            let face = Face::Bubble(a);
            let facts = view::facts(st, &face);
            match old.iter().position(|b| b.0 == a) {
                Some(n) => {
                    let (a, mut p) = old.remove(n);
                    let dirty = if p.facts != facts { topic::ALL } else { 0 };
                    p.s.update(&cx, &What::Notch(face), r, dirty, motion.island())?;
                    p.facts = facts;
                    self.bubbles.push((a, p));
                }
                None => self.bubbles.push((a, come(&cx, &self.style, &self.root, self.at, face, facts, r, self.floats)?)),
            }
        }
        for (_, p) in old {
            let t = rise(&p.s, motion, self.k)?;
            self.leaving.push((p.s, t));
        }
        self.mask(st);
        if hidden || turned {
            win::raise(self.input);
        }
        Ok(())
    }
    /// Up over the edge, all of it.
    fn leave(&mut self, motion: Motion) -> Result<()> {
        if self.main.is_none() || self.gone.is_some() {
            return Ok(());
        }
        let mut last = Instant::now();
        for (_, s) in self.parts() {
            last = last.max(rise(s, motion, self.k)?);
        }
        self.gone = Some(last);
        Ok(())
    }
    /// Take clicks exactly where there is something of it.
    fn mask(&mut self, st: &State) {
        let k = self.k;
        let mut v = vec![];
        if self.gone.is_none() {
            for (_, s) in self.parts() {
                let r = px(s.rect, k);
                let q = (crate::views::radius(st, &s.what, (s.rect.w, s.rect.h)) * k) as i32;
                // Square above, where it hangs from the edge.
                v.push((r.x as i32, r.y as i32 - if self.floats { 0 } else { q }, r.right() as i32, r.bottom() as i32, q));
            }
        }
        if v.is_empty() && self.listens {
            let (l, r) = core::doorstep(self.at.2, k);
            v.push((l, 0, r, 1, 0));
        }
        if v == self.region {
            return;
        }
        if v.is_empty() {
            win::visible(self.input, false);
        } else {
            self.bounds = input_bounds(&v, self.at.2, self.at.3);
            let b = self.bounds;
            win::place(self.input, self.at.0 + b.0, self.at.1 + b.1, b.2, b.3);
            win::region(self.input, (b.0, b.1), &v);
            if self.region.is_empty() {
                win::visible(self.input, true);
                win::raise(self.input);
            }
        }
        self.region = v;
    }
    fn raise(&self) {
        if self.main.is_some() {
            win::raise(self.show);
        }
        if !self.region.is_empty() {
            win::raise(self.input);
        }
    }
    fn restyle(&mut self, gfx: &Rc<Gfx>, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<()> {
        (self.style, self._wall) = style(gfx, st, self.k, &self.m, self.at, solid, wall)?;
        let cx = Cx { gfx, st, motion, ctx: self.ctx, scale: self.k, lens: &self.lens };
        for p in self.main.iter_mut().chain(self.bubbles.iter_mut().map(|b| &mut b.1)) {
            p.s.redo(&cx, &self.style)?;
        }
        Ok(())
    }
    /// Finish what was begun. Says when to look again.
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        if self.gone.is_some_and(|t| now >= t) {
            self.gone = None;
            for (_, s) in self.parts() {
                let _ = self.root.Children().and_then(|c| c.Remove(&s.glass.root));
            }
            self.main = None;
            self.bubbles.clear();
            win::visible(self.show, false);
        }
        let root = &self.root;
        self.leaving.retain(|(s, t)| {
            if now >= *t {
                let _ = root.Children().and_then(|c| c.Remove(&s.glass.root));
            }
            now < *t
        });
        let ticks = self.main.iter_mut().chain(self.bubbles.iter_mut().map(|b| &mut b.1)).filter_map(|p| p.s.tick(now)).min();
        ticks.into_iter().chain(self.gone).chain(self.leaving.iter().map(|l| l.1)).min()
    }
}
impl Drop for Pane {
    fn drop(&mut self) {
        (self.main, self.bubbles, self.leaving) = (None, vec![], vec![]);
        crate::uia::forget(self.input);
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

pub fn scale_of(st: &State, m: &Monitor) -> f32 {
    m.scale * st.cfg.general.size / 100.0 * st.cfg.notch.size
}
/// The glass goes on above the edge, further than it ever swings.
fn hang(st: &State, s: &Surface, floats: bool, k: f32) -> Result<()> {
    s.glass.hang(if floats { 0.0 } else { (crate::views::radius(st, &s.what, (s.rect.w, s.rect.h)) + 24.0) * k })
}
/// A new part comes down over the edge.
#[allow(clippy::too_many_arguments)]
fn come(cx: &Cx, style: &GlassStyle, root: &ContainerVisual, at: (i32, i32, i32, i32), face: Face, facts: String, r: Rect, floats: bool) -> Result<Piece> {
    let s = Surface::new(cx, style, (at.2 as f32, at.3 as f32), &What::Notch(face), r, (0.5, 0.0))?;
    hang(cx.st, &s, floats, cx.scale)?;
    // Bubbles come from behind the pill.
    root.Children()?.InsertAtBottom(&s.glass.root)?;
    let to = s.glass.target();
    if cx.motion.island().is_some() {
        s.glass.move_to(above(to, cx.scale), None)?;
    }
    s.glass.show()?;
    s.glass.move_to(to, cx.motion.island())?;
    Ok(Piece { what: face, facts, s })
}
fn above(s: Shape, k: f32) -> Shape {
    Shape { rect: rect(s.rect.x, -s.rect.h - 14.0 * k, s.rect.w, s.rect.h), ..s }
}
/// Go back over the edge. Says when nothing of it is left to see.
fn rise(s: &Surface, motion: Motion, k: f32) -> Result<Instant> {
    s.glass.move_to(above(s.glass.target(), k), motion.retreat())?;
    let now = Instant::now();
    Ok(now + s.glass.left(now))
}

/// Something is held down: where, and what it is called.
struct Held {
    win: isize,
    part: Part,
    place: Place,
    label: String,
    button: Button,
    /// A slider, and its box.
    slide: Option<(Slide, Rect)>,
}

#[derive(Default)]
pub struct Notch {
    panes: Vec<Pane>,
    hover: Option<(isize, Part, Option<Place>)>,
    held: Option<Held>,
    /// The pointer has rested on it long enough then: this opens.
    opens: Option<(Instant, isize, Wish)>,
    /// The pointer has left it: it closes then.
    closes: Option<Instant>,
    /// Somebody is at the upper edge of this screen.
    peeks: Option<(Instant, isize)>,
    /// But means something else there, or has just closed it: nothing opens until the pointer has left the edge.
    shy: bool,
    /// It has the keyboard: whose that was before, and what is chosen.
    keyed: Option<isize>,
    focus: Option<(Part, Place)>,
    /// Escape is asked for by this window.
    escape: Option<isize>,
    /// It has just been switched on: what leaves the bar goes first.
    from: Option<Instant>,
    calls: Option<Sender<calls::Cmd>>,
    calls_on: bool,
    /// A call that was hidden here, though it still rings.
    ignored: Option<u64>,
    played: bool,
    battery: Option<Option<Battery>>,
    /// The windows are on the right screens.
    sure: bool,
}
/// One of its windows: where it is on the desktop, pixels for a unit, what is in it, and which place has the keyboard.
pub struct Shown<'a> {
    pub win: isize,
    pub origin: (i32, i32),
    pub k: f32,
    pub parts: Vec<(Slot, &'a Surface)>,
    pub focus: Option<(Slot, Place)>,
}
#[derive(Clone, Copy, PartialEq)]
enum Wish {
    Open(Tab),
    Grow,
}

/// How long the pointer rests on it, on a message, and at the edge, until something happens; how long it may be away; and
/// how soon to look again whether it has left the edge.
const REST: Duration = Duration::from_millis(450);
const POINT: Duration = Duration::from_millis(160);
const PEEK: Duration = Duration::from_millis(330);
const LEAVE: Duration = Duration::from_millis(420);
const AGAIN: Duration = Duration::from_millis(1000);
/// Windows does not always say that the pointer has left, such as when a window goes from under it.
const CHECK: Duration = Duration::from_millis(1000);
/// What leaves the bar has as long as this before it comes down.
const DROP: Duration = Duration::from_millis(200);

impl Notch {
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        self.panes.iter_mut().filter_map(|p| p.tick(now)).min()
    }
    pub fn raise(&self) {
        self.panes.iter().for_each(Pane::raise);
    }
    fn index(&self, win: isize) -> Option<usize> {
        self.panes.iter().position(|p| p.input == win)
    }
    /// Is this one of its windows?
    pub fn owns(&self, win: isize) -> bool {
        self.index(win).is_some()
    }
    /// Another window is used now, perhaps on another screen.
    pub fn other_window(&mut self) {
        self.sure = false;
    }
    /// Is any of it to be seen?
    fn seen(&self) -> bool {
        self.panes.iter().any(|p| p.view != View::Away)
    }
    /// For screen readers.
    pub fn shown(&self) -> impl Iterator<Item = Shown<'_>> {
        self.panes.iter().filter(|p| p.main.is_some() && p.gone.is_none()).map(|p| Shown {
            win: p.input,
            origin: (p.at.0, p.at.1),
            k: p.k,
            parts: p.parts().map(|(part, s)| (part.slot(), s)).collect(),
            focus: self.focus.filter(|_| self.keyed.is_some() && p.view == View::Open).map(|(part, place)| (part.slot(), place)),
        })
    }
}

/// Was a button of the mouse pressed since this was asked last? Whoever clicks at the edge means what lies there.
fn clicked() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().filter(|k| util::pressed(*k)).count() > 0
}

impl App {
    /// With the colours of the notch in the state, so that everything that paints uses them.
    fn in_black<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        let own: Palette = view::palette(&self.st);
        let was = std::mem::replace(&mut self.st.pal, own);
        let r = f(self);
        self.st.pal = was;
        r
    }
    fn notch_wanted(&self) -> bool {
        self.st.cfg.notch.on || self.st.notch.sample.is_some()
    }
    /// Does it need this, so that whoever knows about it has to be asked?
    pub fn notch_needs(&self, a: Activity) -> bool {
        self.st.cfg.notch.shows(a) && self.awake() && !self.game
    }
    /// A second hand is needed: something with seconds on it can be seen.
    pub fn notch_counts(&self) -> bool {
        let n = &self.st.notch;
        self.notch.seen()
            && (n.open == Some(Tab::One(Activity::Music)) && view::track(&self.st).is_some_and(|t| t.playing)
                || self.st.voice.is_some() && n.places.all().any(|a| a == Activity::Voice) && (n.open.is_some() || view::pill(&self.st, Instant::now()) == Face::Pill))
    }
    /// the card with the song is open: it can be made louder there.
    pub fn notch_plays(&self) -> bool {
        self.notch.seen() && self.st.notch.open == Some(Tab::One(Activity::Music)) && view::track(&self.st).is_some()
    }
    /// somebody holds a slider that says how loud something is.
    pub fn notch_slides(&self) -> bool {
        self.notch.held.as_ref().and_then(|h| h.slide.as_ref()).is_some_and(|s| matches!(s.0, Slide::Volume | Slide::App(_)))
    }
    /// The panel of the voice chat is open here.
    pub fn notch_listens(&self) -> (bool, bool) {
        let here = self.notch.seen() && self.st.notch.places.all().any(|a| a == Activity::Voice);
        (here, here && self.st.notch.open == Some(Tab::One(Activity::Voice)))
    }

    /// The screens it is on, the main one first.
    fn notch_screens(&self) -> Vec<Monitor> {
        if !self.notch_wanted() || self.run.hands_off {
            return vec![];
        }
        let all = util::monitors();
        match self.st.cfg.notch.screens {
            Screens::Every => all,
            Screens::Main => all.into_iter().take(1).collect(),
            Screens::Active => {
                let used = self.st.wins.iter().find(|w| w.hwnd == self.st.active && !w.minimized).map(|w| w.monitor);
                let at = used.unwrap_or_else(|| {
                    let (x, y) = self.pointer();
                    util::monitor_at(x, y)
                });
                let n = all.iter().position(|m| m.id == at).unwrap_or(0);
                all.into_iter().nth(n).into_iter().collect()
            }
        }
    }
    /// Have windows on the right screens, and nowhere else.
    pub fn notch_sync(&mut self) {
        let top = self.st.cfg.bar.edge == Edge::Top;
        let want: Vec<(Monitor, bool)> = self.notch_screens().into_iter().map(|m| (m.clone(), top && self.screen(m.id).is_some())).collect();
        let fits = |p: &Pane, (m, floats): &(Monitor, bool), st: &State| p.m == *m && p.floats == *floats && (p.k - scale_of(st, m)).abs() < 1e-3;
        if self.notch.panes.len() == want.len() && self.notch.panes.iter().zip(&want).all(|(p, w)| fits(p, w, &self.st)) {
            return;
        }
        let mut old = std::mem::take(&mut self.notch.panes);
        let (solid, wall) = self.notch_glass();
        let gfx = self.gfx.clone();
        self.in_black(|a| {
            for w in &want {
                let kept = old.iter().position(|p| fits(p, w, &a.st)).map(|n| old.remove(n));
                let new = || Pane::new(&gfx, &a.st, &w.0, w.1, solid, a.walls.get(&w.0.id).filter(|_| wall)).ok();
                a.notch.panes.extend(kept.or_else(new));
            }
        });
        drop(old);
        (self.notch.hover, self.notch.held, self.notch.opens, self.notch.peeks) = (None, None, None, None);
        self.notch_look();
    }
    /// Without transparency in Windows it is a plain colour, and some glass is made of the wallpaper.
    fn notch_glass(&self) -> (bool, bool) {
        (self.solid(), self.wallpaper_glass())
    }
    /// Colours or glass have changed.
    pub fn notch_restyle(&mut self) {
        if self.notch.panes.is_empty() {
            return;
        }
        let (solid, wall) = self.notch_glass();
        let gfx = self.gfx.clone();
        self.in_black(|a| {
            for n in 0..a.notch.panes.len() {
                let b = a.walls.get(&a.notch.panes[n].m.id).cloned().filter(|_| wall);
                let _ = a.notch.panes[n].restyle(&gfx, &a.st, a.motion, solid, b.as_ref());
            }
        });
    }
    /// What covers the screens it is on.
    pub fn notch_look(&mut self) {
        if self.notch.panes.is_empty() {
            return;
        }
        let front = wins::foreground();
        let mut changed = false;
        for p in &mut self.notch.panes {
            let there = || self.st.wins.iter().filter(|w| w.monitor == p.m.id && !w.minimized).map(|w| w.hwnd);
            // What is in front there decides, not only what has the keyboard.
            let full = [Some(front), there().next()].into_iter().flatten().any(|h| wins::fullscreen(h) == Some(p.m.id));
            changed |= std::mem::replace(&mut p.full, full) != full;
        }
        if changed {
            self.dirty |= topic::VIEW;
        }
    }

    /// After every change of the state: what goes on now, and where that is to be seen.
    pub fn notch_refresh(&mut self) {
        if !self.notch_wanted() && self.notch.panes.is_empty() {
            return;
        }
        // Switched off, it goes back up before its windows go.
        let off = !self.notch_wanted();
        if off && self.notch.panes.iter().all(|p| p.main.is_none()) {
            self.notch.panes.clear();
        } else if !off && !std::mem::replace(&mut self.notch.sure, true) {
            self.notch_sync();
        }
        if self.notch.panes.is_empty() {
            return;
        }
        let now = Instant::now();
        self.notch_news(now);
        self.st.notch.places = Places::of(&view::running(&self.st, now));
        // New things, and those somebody points at, are there for a while.
        let known = view::known(&self.st, now);
        let stays = Duration::from_secs(self.st.cfg.notch.seconds as u64);
        let watched = self.notch.hover.is_some() || self.st.notch.open.is_some();
        let n = &mut self.st.notch;
        // A sample says by itself how long it is there, and what went on before it is no news after it.
        if n.sample.is_none() {
            let new = core::news(&n.known, &known);
            if !new.is_empty() {
                n.news = Some(now + stays);
            }
            // Nothing gets another place under the pointer.
            if !watched && new.iter().any(|a| n.places.pill.contains(a)) {
                n.told = n.told.max(Some(now + Duration::from_secs(core::told_for(self.st.cfg.notch.seconds, &new))));
            }
            n.known = known;
        }
        if watched {
            n.news = n.news.max(Some(now + CHECK * 2));
            n.told = n.told.filter(|t| *t > now).map(|t| t.max(now + CHECK * 2));
        }
        if n.open.and_then(Tab::activity).is_some_and(|a| !view::has(&self.st, a)) {
            self.st.notch.open = None;
        }
        let moment = view::moment(&self.st, now);
        if self.st.notch.grown && moment != Some(Activity::Messages) {
            self.st.notch.grown = false;
        }
        let waits = self.notch.from.is_some_and(|t| t > now);
        let (gfx, motion, game, awake) = (self.gfx.clone(), self.motion, self.game, self.awake());
        let cfg = self.st.cfg.notch.clone();
        let top = self.st.cfg.bar.edge == Edge::Top;
        self.in_black(|a| {
            for i in 0..a.notch.panes.len() {
                let id = a.notch.panes[i].m.id;
                let panel = a.shown.panel.as_ref().filter(|p| p.monitor == id);
                let (full, floats) = (a.notch.panes[i].full, a.notch.panes[i].floats);
                let mut scene = Scene {
                    ringing: a.st.notch.ringing().is_some(),
                    open: a.st.notch.open.is_some() && a.st.notch.on == id,
                    moment,
                    running: !a.st.notch.places.is_empty(),
                    news: a.st.notch.sample.is_some() || a.st.notch.news.is_some_and(|t| t > now),
                    when: cfg.when,
                    games: cfg.games,
                    full,
                    game: game && full,
                    // The panels of a bar at the top grow down from there.
                    taken: panel.is_some_and(|p| top || p.what == What::Switcher),
                };
                if waits || off || !awake {
                    scene = Scene { full: true, game: true, ..Default::default() };
                }
                let listens = cfg.hover && cfg.on && awake && !full && !scene.taken && !floats && !waits && a.notch.peeks.is_none_or(|p| p.1 != id);
                let ok = a.notch.panes[i].refresh(&gfx, &a.st, motion, scene, listens);
                if ok.is_err() && a.gfx.recover() {
                    // Everything has to be painted again.
                    a.after(Tick::Restyle, 0);
                }
            }
        });
        self.notch_keys();
        self.notch_settle();
        self.notch_timers(now);
        if off {
            self.after(Tick::Notch, 450);
        }
    }
    /// Things that have just happened, found by comparing with the last time.
    fn notch_news(&mut self, now: Instant) {
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        if playing {
            self.st.notch.paused = None;
        } else if std::mem::replace(&mut self.notch.played, playing) {
            self.st.notch.paused = Some(now);
        }
        self.notch.played = playing;
        let quiet = self.quiet();
        if let Some(was) = self.notch.battery.replace(self.st.battery) {
            let (was, is) = (was, self.st.battery);
            let low = core::turned_low(was.map(|b| b.percent), is.map(|b| b.percent), is.is_some_and(|b| b.plugged));
            let plugged = matches!((was, is), (Some(w), Some(i)) if !w.plugged && i.plugged);
            if low {
                self.st.notch.empty = Some(now);
            }
            if low || plugged && !quiet {
                self.notch_say(Say::Battery, now);
            }
        }
        let kept = Duration::from_secs(self.st.cfg.notch.seconds as u64);
        self.st.notch.fresh.retain(|f| now < f.1 + kept);
        if self.st.notch.sample.as_ref().is_some_and(|s| s.until.is_some_and(|t| t <= now)) {
            self.st.notch.sample = None;
            (self.notch.sure, self.dirty) = (false, self.dirty | topic::VIEW);
        }
    }
    fn notch_say(&mut self, s: Say, now: Instant) {
        if self.st.cfg.notch.shows(s.activity()) {
            self.st.notch.says = Some((s, now + Duration::from_secs(self.st.cfg.notch.seconds as u64)));
            self.dirty |= topic::VIEW;
        }
    }
    /// A message has come that is told.
    pub fn notch_message(&mut self, n: &Note) {
        if n.id != 0 && self.st.cfg.notch.shows(Activity::Messages) {
            self.st.notch.fresh.retain(|f| f.0 != n.id);
            self.st.notch.fresh.push((n.id, Instant::now()));
        }
    }

    // Calls.

    /// Whether anybody wants to know of calls.
    pub fn notch_calls(&mut self) {
        let on = self.st.cfg.notch.shows(Activity::Calls);
        if on == self.notch.calls_on {
            return;
        }
        self.notch.calls_on = on;
        if on && self.notch.calls.is_none() {
            self.notch.calls = Some(calls::start(self.link.post(crate::jobs::Msg::Ringing)));
        }
        if let Some(to) = &self.notch.calls {
            let _ = to.send(calls::Cmd::On(on));
        }
        if !on {
            self.st.notch.call = None;
        }
    }
    /// Notifications have come or gone: one of them may be a call.
    pub fn notch_notes(&self, new: &[Note], gone: &[u32]) {
        let Some(to) = self.notch.calls.as_ref().filter(|_| self.notch.calls_on) else { return };
        for id in gone {
            let _ = to.send(calls::Cmd::NoteGone(*id));
        }
        for n in new.iter().cloned() {
            let to = to.clone();
            let tell = move || {
                let face = n.face.as_ref().and_then(|f| smooth_platform::image::load(&f.path, 128).ok());
                let _ = to.send(calls::Cmd::Note { id: n.id, aumid: n.aumid, title: n.title, body: n.body, face });
            };
            // Reading a picture takes a moment.
            util::thread("face", tell);
        }
    }
    pub fn ringing(&mut self, r: Option<Ringing>) {
        let r = r.filter(|r| self.st.cfg.notch.shows(Activity::Calls) && self.notch.ignored != Some(r.id));
        if let Some(r) = &r {
            // The same said again, as a message.
            if self.st.toast.as_ref().is_some_and(|t| !r.source.is_empty() && t.note.aumid == r.source) {
                self.st.toast = None;
                self.dirty |= topic::NOTES;
            }
            let who = format!("{}: {}", r.app, r.name);
            if self.st.notch.call.as_ref().map(|c| c.call.id) != Some(r.id) {
                crate::uia::announce(self, &who);
            }
        }
        self.st.notch.call = r.map(Call::new);
        self.dirty |= topic::VIEW;
    }

    pub fn notch_do(&mut self, d: Do, at: At) {
        self.dirty |= topic::VIEW;
        match d {
            Do::Open(tab) => self.notch_open(tab, at.monitor),
            Do::Answer(_) | Do::Decline(_) if self.st.notch.sample.is_some() => (self.st.notch.sample, self.notch.sure) = (None, false),
            Do::Answer(id) | Do::Decline(id) => {
                let Some(c) = self.st.notch.call.take_if(|c| c.call.id == id) else { return };
                let (can, cmd) = if matches!(d, Do::Answer(_)) { (c.call.answer, calls::Cmd::Answer(id)) } else { (true, calls::Cmd::Decline(id)) };
                self.notch.ignored = Some(id);
                if can {
                    if let Some(to) = &self.notch.calls {
                        let _ = to.send(cmd);
                    }
                } else if matches!(d, Do::Answer(_)) && !c.call.source.is_empty() {
                    self.show(&c.call.source);
                }
            }
        }
    }
    pub fn notch_open(&mut self, tab: Tab, monitor: isize) {
        let n = &mut self.st.notch;
        (n.open, n.on, n.grown) = (Some(tab), monitor, false);
        (self.notch.opens, self.notch.focus) = (None, None);
        self.dirty |= topic::VIEW;
    }
    fn notch_close(&mut self) {
        let (was, grown) = (self.st.notch.open.take(), std::mem::take(&mut self.st.notch.grown));
        if was == Some(Tab::One(Activity::Messages)) || grown {
            // Somebody has read them.
            self.st.notch.fresh.clear();
        }
        if was == Some(Tab::One(Activity::Charging)) {
            self.st.notch.empty = None;
        }
        (self.notch.opens, self.notch.closes, self.notch.focus) = (None, None, None);
        if let Some(before) = self.notch.keyed.take() {
            let ours = self.notch.index(wins::foreground()).is_some();
            if ours && before != 0 && wins::exists(before) {
                wins::activate(before);
            }
        }
        self.dirty |= topic::VIEW;
    }
    /// Asked for by its shortcut: open it with the keyboard, or close it.
    pub fn notch_toggle(&mut self) {
        if self.st.notch.open.is_some() {
            return self.notch_close();
        }
        let (x, y) = self.pointer();
        let here = util::monitor_at(x, y);
        let Some(p) = self.notch.panes.iter().find(|p| p.m.id == here).or(self.notch.panes.first()) else { return };
        let (id, input) = (p.m.id, p.input);
        self.notch_open(self.notch_first(), id);
        self.notch.keyed = Some(wins::foreground());
        self.notch_refresh();
        if !self.run.hands_off {
            win::focus(input);
        }
        self.notch_step(1);
    }
    /// What opens when nobody says what.
    fn notch_first(&self) -> Tab {
        let first = self.st.notch.places.all().find(|a| a.opens() && *a != Activity::Events);
        first.map(Tab::One).or(view::track(&self.st).filter(|_| self.st.cfg.notch.shows(Activity::Music)).map(|_| Tab::One(Activity::Music))).unwrap_or(Tab::Day)
    }

    /// Show something made up for a few seconds.
    pub fn notch_try(&mut self, what: Try) {
        let mut s = view::sample(what);
        s.until = Some(Instant::now() + Duration::from_secs(8));
        self.st.notch.sample = Some(Box::new(s));
        self.st.notch.told = Some(Instant::now() + Duration::from_secs(4));
        self.notch.sure = false;
        self.dirty |= topic::VIEW;
    }
    /// After the settings have changed.
    pub fn notch_changed(&mut self, was: &core::Notch) {
        if was.on != self.st.cfg.notch.on {
            self.notch.from = Some(Instant::now() + DROP);
            self.st.notch.open = None;
        }
        if was.look != self.st.cfg.notch.look {
            // Another glass, and other parts of it.
            self.notch.panes.clear();
        }
        self.notch.sure = false;
        self.notch_calls();
    }
    /// Screens came, went or changed.
    pub fn notch_moved_screens(&mut self) {
        self.notch.sure = false;
        self.dirty |= topic::VIEW;
    }

    // Time.

    /// Ask to be woken for whatever comes first.
    fn notch_timers(&mut self, now: Instant) {
        if self.notch.closes.is_none() && self.notch.keyed.is_none() && (self.st.notch.open.is_some() || self.notch.hover.is_some()) {
            self.notch.closes = Some(now + CHECK);
        }
        let n = &self.st.notch;
        let after = |t: Option<Instant>, a: Activity| t.map(|t| t + Duration::from_secs(core::stays_for(a)));
        let all = [
            n.says.as_ref().map(|s| s.1),
            n.sample.as_ref().and_then(|s| s.until),
            after(n.paused, Activity::Music),
            after(n.empty, Activity::Charging),
            n.fresh.first().map(|f| f.1 + Duration::from_secs(self.st.cfg.notch.seconds as u64)),
            n.news,
            n.told,
            self.notch.from,
        ];
        let soon = all.into_iter().flatten().filter(|t| *t > now);
        let mine = [self.notch.opens.map(|o| o.0), self.notch.closes, self.notch.peeks.map(|p| p.0)].into_iter().flatten();
        self.cancel(Tick::Notch);
        if let Some(t) = soon.chain(mine).min() {
            self.at(Tick::Notch, t + Duration::from_millis(2));
        }
    }
    pub fn notch_tick(&mut self) {
        let now = Instant::now();
        self.dirty |= topic::VIEW;
        if let Some((_, id)) = self.notch.peeks.filter(|p| p.0 <= now) {
            let (x, y) = self.pointer();
            let p = self.notch.panes.iter().find(|p| p.m.id == id);
            let there = p.is_some_and(|p| {
                let (l, r) = core::doorstep(p.at.2, p.k);
                (p.at.0 + l..p.at.0 + r).contains(&x) && (p.m.y..p.m.y + 2).contains(&y)
            });
            self.notch.shy |= clicked() || self.notch.keyed.is_some();
            if !there {
                (self.notch.peeks, self.notch.shy) = (None, false);
            } else if self.notch.shy {
                self.notch.peeks = Some((now + AGAIN, id));
            } else {
                self.notch.peeks = None;
                if self.st.cfg.notch.when == core::When::News && !self.st.notch.places.is_empty() {
                    // What still goes on comes back.
                    self.st.notch.news = Some(now + CHECK * 2);
                } else {
                    self.notch_open(self.notch_first(), id);
                    // It leaves again unless the pointer comes to it.
                    self.notch.closes = Some(now + LEAVE * 3);
                }
            }
        }
        if let Some((_, id, wish)) = self.notch.opens.filter(|o| o.0 <= now) {
            self.notch.opens = None;
            match wish {
                Wish::Open(tab) => self.notch_open(tab, id),
                Wish::Grow => (self.st.notch.grown, self.st.notch.on) = (true, id),
            }
        }
        if self.notch.closes.is_some_and(|t| t <= now) {
            self.notch.closes = None;
            if !self.notch_pointed() && self.notch.keyed.is_none() && self.notch.held.is_none() {
                self.notch_hover(None);
                self.notch_close();
                self.notch_let_speak(false);
            }
        }
        // Timers are set again with the next painting.
    }
    /// Is the pointer on any of it?
    fn notch_pointed(&self) -> bool {
        let (x, y) = self.pointer();
        self.notch.panes.iter().any(|p| p.gone.is_none() && p.hit(x, y).is_some())
    }
    /// A message does not leave while somebody points at it.
    fn notch_let_speak(&mut self, stay: bool) {
        let Some(t) = self.st.toast.as_mut().filter(|t| self.st.cfg.notch.shows(view::kind_of(t))) else { return };
        let now = Instant::now();
        t.until = if stay { now + Duration::from_secs(60) } else { t.until.min(now + Duration::from_millis(900)) };
        self.dirty |= topic::PILL;
    }

    // The mouse and the keyboard.

    /// What it makes of an event; `true` if it was its own.
    pub fn notch_event(&mut self, e: &Ev) -> bool {
        if self.notch.panes.is_empty() {
            return false;
        }
        let ours = |h: &isize| self.notch.index(*h).is_some();
        match e {
            Ev::Move(h, x, y) if ours(h) => self.notch_moved(*h, *x, *y),
            Ev::Leave(h) if ours(h) => self.notch_left(),
            Ev::Press(h, b, x, y) if ours(h) => self.notch_press(*h, *b, *x, *y),
            Ev::Release(h, b, x, y) if ours(h) => self.notch_release(*h, *b, *x, *y),
            Ev::Wheel(h, d, ..) if ours(h) => {
                self.turned += d.delta;
                let steps = self.turned / 60;
                self.turned -= steps * 60;
                if steps != 0 {
                    self.volume(steps);
                }
            }
            // A finger does what the left button does.
            Ev::Touch(h, t, x, y) if ours(h) => match t {
                Touch::Down => self.notch_press(*h, Button::Left, *x, *y),
                Touch::Move => self.notch_moved(*h, *x, *y),
                Touch::Up => {
                    self.notch_release(*h, Button::Left, *x, *y);
                    self.notch_left();
                }
                Touch::Lost => {
                    self.notch_drop();
                    self.notch_left();
                }
            },
            Ev::Lost if self.notch.held.is_some() && !win::captured() => self.notch_drop(),
            Ev::Escape(h) if ours(h) => {
                self.notch_close();
                (self.notch.shy, self.notch.peeks) = (true, Some((Instant::now() + AGAIN, self.st.notch.on)));
            }
            Ev::Active(h, on) if ours(h) => {
                if !on && self.notch.keyed.take().is_some() {
                    self.notch_close();
                }
            }
            Ev::Key(k) if self.notch.keyed.is_some() => return self.notch_key(VIRTUAL_KEY(*k)),
            Ev::Ask(h, id, a) if ours(h) => self.notch_asked(*h, *id, a),
            _ => return false,
        }
        true
    }
    fn notch_moved(&mut self, h: isize, x: i32, y: i32) {
        self.last = (x, y);
        win::text_cursor(false);
        let Some(n) = self.notch.index(h) else { return };
        let id = self.notch.panes[n].m.id;
        if self.notch.panes[n].main.is_none() || self.notch.panes[n].gone.is_some() {
            // At the edge: out of the way at once, and see whether the pointer stays.
            if self.notch.peeks.is_none() {
                // Clicks from before do not count.
                clicked();
                self.notch.peeks = Some((Instant::now() + PEEK, id));
                self.dirty |= topic::VIEW;
            }
            return;
        }
        if let Some(Held { slide: Some((s, r)), .. }) = &self.notch.held {
            let (s, v) = (s.clone(), ((self.notch.panes[n].point(x, y).0 - r.x) / r.w).clamp(0.0, 1.0));
            return self.slide_to(&s, v);
        }
        self.notch.closes = None;
        let hit = self.notch.panes[n].hit(x, y);
        self.notch_hover(hit.map(|(p, at)| (h, p, at)));
    }
    fn notch_hover(&mut self, to: Option<(isize, Part, Option<Place>)>) {
        let was = std::mem::replace(&mut self.notch.hover, to);
        if was == to {
            return;
        }
        let (gfx, motion) = (self.gfx.clone(), self.motion);
        self.in_black(|a| {
            for (h, part, place) in [was.filter(|w| to.is_none_or(|t| (t.0, t.1) != (w.0, w.1))).map(|w| (w.0, w.1, None)), to].into_iter().flatten() {
                if let Some(n) = a.notch.index(h) {
                    a.notch.panes[n].with(&gfx, &a.st, motion, part, |cx, s| s.page.hover(cx, place));
                }
            }
        });
        let Some((h, part, place)) = to else { return };
        let Some(n) = self.notch.index(h) else { return };
        let p = &self.notch.panes[n];
        let act = place.and_then(|at| p.spot(part, at)).map(|s| s.0.act.clone());
        let wish = match (p.view, act) {
            (View::Moment, _) => (view::moment(&self.st, Instant::now()) == Some(Activity::Messages)).then_some((Wish::Grow, POINT)),
            (View::Pill | View::Rest, Some(Act::Notch(Do::Open(tab)))) => Some((Wish::Open(tab), REST)),
            _ => None,
        };
        let id = p.m.id;
        let same = |w: &Wish| self.notch.opens.is_some_and(|o| o.2 == *w);
        match wish {
            Some((w, _)) if same(&w) => {}
            Some((w, time)) => self.notch.opens = Some((Instant::now() + time, id, w)),
            None => self.notch.opens = None,
        }
        self.notch_let_speak(true);
        self.notch_timers(Instant::now());
    }
    fn notch_left(&mut self) {
        if self.notch.held.is_some() {
            return;
        }
        self.notch_hover(None);
        self.notch.opens = None;
        self.notch.closes = Some(Instant::now() + LEAVE);
        self.notch_timers(Instant::now());
    }
    fn notch_press(&mut self, h: isize, button: Button, x: i32, y: i32) {
        self.notch_moved(h, x, y);
        self.notch.opens = None;
        if self.shown.menu.is_some() {
            return self.close_menu();
        }
        let Some(n) = self.notch.index(h) else { return };
        let Some((part, Some(place))) = self.notch.panes[n].hit(x, y) else { return };
        let Some((spot, r)) = self.notch.panes[n].spot(part, place).map(|(s, r)| (s.clone(), r)) else { return };
        win::capture(Some(h));
        let slide = match &spot.act {
            Act::Slide(s) if button == Button::Left => Some((s.clone(), r)),
            _ => None,
        };
        let at = self.notch.panes[n].point(x, y);
        if let Some((s, r)) = &slide {
            self.slide_to(s, ((at.0 - r.x) / r.w).clamp(0.0, 1.0));
        } else {
            self.notch_feel(h, part, place, Some(at));
        }
        self.notch.held = Some(Held { win: h, part, place, label: spot.label, button, slide });
    }
    /// What was pressed gives way; `None` when it is let go.
    fn notch_feel(&mut self, h: isize, part: Part, place: Place, at: Option<(f32, f32)>) {
        let (gfx, motion) = (self.gfx.clone(), self.motion);
        self.in_black(|a| {
            if let Some(n) = a.notch.index(h) {
                a.notch.panes[n].with(&gfx, &a.st, motion, part, |cx, s| s.page.press(cx, place, at.map(|(x, y)| (x - s.rect.x, y - s.rect.y))));
            }
        });
    }
    fn notch_drop(&mut self) {
        let Some(held) = self.notch.held.take() else { return };
        match held.slide {
            Some((s, _)) => self.slide_end(&s),
            None => self.notch_feel(held.win, held.part, held.place, None),
        }
        if !self.notch_pointed() {
            self.notch_left();
        }
    }
    fn notch_release(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let held = self.notch.held.as_ref().map(|p| (p.win, p.part, p.place, p.label.clone(), p.button, p.slide.is_some()));
        self.notch_drop();
        win::capture(None);
        let Some((win, part, place, label, b, slide)) = held else { return };
        let Some(n) = self.notch.index(h).filter(|_| win == h && b == button && !slide) else { return };
        if self.notch.panes[n].hit(x, y) != Some((part, Some(place))) {
            return;
        }
        // It may have become something else in the meantime; then this is another button.
        let Some((spot, r)) = self.notch.panes[n].spot(part, place).map(|(s, r)| (s.clone(), r)).filter(|s| s.0.label == label) else { return };
        match button {
            Button::Left => self.notch_act(n, spot.act, r),
            Button::Right => self.notch_act(n, spot.alt, r),
            Button::Middle => {}
        }
    }
    fn notch_act(&mut self, n: usize, act: Act, r: Rect) {
        let monitor = self.notch.panes[n].m.id;
        if self.st.notch.sample.is_some() && !matches!(act, Act::Notch(_)) {
            // Nothing of it is real.
            self.st.notch.sample = None;
            self.notch.sure = false;
            self.dirty |= topic::VIEW;
            return;
        }
        // Whatever leads elsewhere closes it.
        let away = matches!(act, Act::Open(_) | Act::Url(_) | Act::Agent(_) | Act::NoteOpen(_) | Act::VoiceOpen);
        self.act(act, At { monitor, slot: Slot::Pop, from: r, x: r.cx(), y: r.bottom() });
        if away {
            self.notch.keyed = None;
            self.notch_close();
        }
    }

    /// Escape belongs to it while it is open, though it never takes the keyboard by itself.
    fn notch_keys(&mut self) {
        let open = self.notch.panes.iter().find(|p| p.view == View::Open).map(|p| p.input);
        if open == self.notch.escape || self.run.hands_off {
            return;
        }
        if let Some(h) = self.notch.escape.take() {
            win::escape(h, false);
        }
        if let Some(h) = open {
            win::escape(h, true);
        }
        self.notch.escape = open;
    }
    /// Places have new numbers after a painting: the highlight and the keyboard go to where the pointer and the choice are now.
    fn notch_settle(&mut self) {
        if let Some((h, part, _)) = self.notch.hover.filter(|_| self.notch.held.is_none()) {
            let (x, y) = self.pointer();
            let now = self.notch.index(h).and_then(|n| self.notch.panes[n].hit(x, y));
            if now.map(|n| n.0) != Some(part) {
                self.notch.hover = None;
            }
            let again = now.map(|(p, at)| (h, p, at));
            if again != self.notch.hover {
                let opens = self.notch.opens;
                self.notch_hover(again);
                // What it has just turned into was not rested on.
                self.notch.opens = self.notch.opens.filter(|_| opens.is_some());
            }
        }
        if let Some((part, place)) = self.notch.focus {
            let there = self.notch.panes.iter().any(|p| p.view == View::Open && p.spot(part, place).is_some());
            if !there {
                self.notch.focus = None;
            }
        }
    }
    fn notch_key(&mut self, k: VIRTUAL_KEY) -> bool {
        let by = if win::held(VK_SHIFT) { -1 } else { 1 };
        match k {
            VK_ESCAPE => self.notch_close(),
            VK_TAB => self.notch_step(by),
            VK_RIGHT | VK_DOWN => self.notch_step(1),
            VK_LEFT | VK_UP => self.notch_step(-1),
            VK_RETURN | VK_SPACE => {
                let at = self
                    .notch
                    .focus
                    .and_then(|(part, place)| self.notch.panes.iter().enumerate().find_map(|(n, p)| p.spot(part, place).filter(|_| p.view == View::Open).map(|(s, r)| (n, s.act.clone(), r))));
                if let Some((n, act, r)) = at {
                    let name = self.notch_named();
                    self.notch_act(n, act, r);
                    self.notch_refresh();
                    // The keyboard stays on the button, also if that has moved.
                    self.notch_find(&name);
                }
            }
            _ => return false,
        }
        true
    }
    fn notch_places(&self) -> Option<(usize, Vec<(Part, Place)>)> {
        let n = self.notch.panes.iter().position(|p| p.view == View::Open)?;
        Some((n, self.notch.panes[n].parts().flat_map(|(part, s)| s.page.order().into_iter().map(move |p| (part, p))).collect()))
    }
    fn notch_named(&self) -> String {
        let at = self.notch.focus.and_then(|(part, place)| self.notch_places().and_then(|(n, _)| self.notch.panes[n].spot(part, place).map(|s| s.0.label.clone())));
        at.unwrap_or_default()
    }
    fn notch_find(&mut self, name: &str) {
        let Some((n, all)) = self.notch_places() else { return };
        let at = all.into_iter().find(|(part, p)| self.notch.panes[n].spot(*part, *p).is_some_and(|s| s.0.label == name));
        self.notch_focus(at);
    }
    fn notch_step(&mut self, by: isize) {
        let Some((_, all)) = self.notch_places() else { return };
        if all.is_empty() {
            return;
        }
        let now = self.notch.focus.and_then(|f| all.iter().position(|p| *p == f));
        let next = match now {
            Some(i) => (i as isize + by).rem_euclid(all.len() as isize) as usize,
            None if by < 0 => all.len() - 1,
            None => 0,
        };
        self.notch_focus(Some(all[next]));
    }
    fn notch_focus(&mut self, to: Option<(Part, Place)>) {
        let was = std::mem::replace(&mut self.notch.focus, to);
        let (gfx, motion) = (self.gfx.clone(), self.motion);
        let Some(n) = self.notch.panes.iter().position(|p| p.view == View::Open) else { return };
        self.in_black(|a| {
            for (part, place) in [was.map(|w| (w.0, None)), to.map(|t| (t.0, Some(t.1)))].into_iter().flatten() {
                a.notch.panes[n].with(&gfx, &a.st, motion, part, |cx, s| s.page.focus(cx, &s.what.clone(), place));
            }
        });
        if let Some((part, place)) = to {
            crate::uia::focused_in(self, self.notch.panes[n].input, part.slot(), place);
        }
    }
    fn notch_asked(&mut self, h: isize, id: usize, a: &crate::uia::Ask) {
        use crate::uia::Ask;
        let Some((slot, place)) = crate::uia::decode(id) else { return };
        let (part, Some(n)) = (Part::of(slot), self.notch.index(h)) else { return };
        let Some((s, r)) = self.notch.panes[n].spot(part, place).map(|(s, r)| (s.clone(), r)) else { return };
        match (a, &s.act) {
            (Ask::Focus, _) => self.notch_focus(Some((part, place))),
            (Ask::Value(v), Act::Slide(x)) => {
                self.slide_to(x, *v);
                self.slide_end(x);
            }
            _ => self.notch_act(n, s.act, r),
        }
    }
    /// The program ends.
    pub fn notch_ends(&mut self) {
        self.notch.panes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;
    use windows::Win32::Foundation::{FILETIME, HWND, RECT};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::ProcessStatus::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::System::WinRT::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    #[link(name = "user32")]
    extern "system" {
        fn CreateDesktopW(name: PCWSTR, device: *const u16, mode: *const u8, flags: u32, access: u32, security: *const u8) -> isize;
        fn SetThreadDesktop(d: isize) -> BOOL;
        fn CloseDesktop(d: isize) -> BOOL;
        fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL;
    }

    #[test]
    fn a_place_of_it_is_found_again() {
        for p in [Part::Main, Part::Bubble(0), Part::Bubble(1)] {
            assert_eq!(Part::of(p.slot()), p, "a screen reader presses what it has read");
        }
        assert_eq!(["call", "music", "download", "message", "x"].map(Try::named), [Some(Try::Call), Some(Try::Music), Some(Try::Download), Some(Try::Message), None]);
    }

    /// Wait like the program does: until something is due or a message comes. Says how long this thread and the others worked.
    fn rest(p: &mut Pane, time: Duration) -> Duration {
        let (from, end) = (worked(), Instant::now() + time);
        while Instant::now() < end {
            let next = p.tick(Instant::now()).unwrap_or(end).min(end);
            unsafe {
                let ms = next.saturating_duration_since(Instant::now()).as_millis() as u32 + 1;
                MsgWaitForMultipleObjects(None, false, ms, QS_ALLINPUT);
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
        }
        worked() - from
    }
    fn worked() -> Duration {
        let mut t = [FILETIME::default(); 4];
        let [a, b, kernel, user] = &mut t;
        unsafe { GetProcessTimes(GetCurrentProcess(), a, b, kernel, user) }.unwrap();
        let of = |f: &FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) * 100;
        Duration::from_nanos(of(kernel) + of(user))
    }
    fn used() -> usize {
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        unsafe {
            let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32);
        }
        m.PrivateUsage >> 10
    }
    fn visible(h: isize) -> bool {
        unsafe { IsWindowVisible(hwnd(h)).as_bool() }
    }

    /// The real windows and the real compositor, on a desktop of its own that is never shown: does Windows accept every
    /// movement, what does it cost at rest, and is everything given back?
    #[test]
    #[ignore = "makes windows on a desktop that is never shown, and takes half a minute"]
    fn it_costs_nothing_while_nothing_goes_on() {
        std::thread::spawn(|| unsafe {
            let desk = CreateDesktopW(w!("SmoothNotchTest"), std::ptr::null(), std::ptr::null(), 0, 0x1000_0000, std::ptr::null());
            assert!(desk != 0 && SetThreadDesktop(desk).as_bool(), "never on the desktop of the user");
            on_that_desktop();
            desk
        })
        .join()
        .map(|desk| unsafe { CloseDesktop(desk) })
        .unwrap()
        .unwrap();
    }
    fn on_that_desktop() {
        render::com_stays();
        let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(options) }.unwrap();
        let _ = win::register();
        let gfx = Gfx::new().unwrap();
        let motion = Motion::default();
        let m = util::monitors().remove(0);
        let mut st = render::demo(true, None, None);
        st.cfg.notch.on = true;
        // Only music.
        (st.toast, st.code, st.timer, st.agents, st.events, st.own) = (None, None, None, None, vec![], vec![]);
        st.pal = view::palette(&st);
        let mut p = Pane::new(&gfx, &st, &m, false, false, None).unwrap();
        let go = |p: &mut Pane, st: &mut State, scene: Scene| {
            st.notch.places = Places::of(&view::running(st, Instant::now()));
            st.notch.on = p.m.id;
            let t = Instant::now();
            p.refresh(&gfx, st, motion, Scene { moment: view::moment(st, t), running: !st.notch.places.is_empty(), ..scene }, true).unwrap();
            t.elapsed()
        };
        let second = Duration::from_secs(1);
        let away = Scene { full: true, game: true, ..Default::default() };

        go(&mut p, &mut st, away);
        assert!(!visible(p.show) && visible(p.input), "only the line at the edge listens");
        assert_eq!((p.bounds.1, p.bounds.3), (0, 1), "one pixel high");
        rest(&mut p, second);
        let asleep = rest(&mut p, second * 4);

        // Music.
        go(&mut p, &mut st, Scene::default());
        assert!(visible(p.show) && visible(p.input));
        rest(&mut p, second);
        picture(&p, "music");
        let playing = rest(&mut p, second * 4);
        assert_eq!(p.tick(Instant::now()), None, "nothing is due while it plays");
        // No part of the screen is taken that has nothing on it.
        let main = px(p.main.as_ref().unwrap().s.rect, p.k);
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd(p.input), &mut r) }.unwrap();
        assert_eq!((r.left - p.at.0, r.top - p.at.1, r.right - r.left, r.bottom - r.top), (main.x as i32, 0, main.w as i32, main.h as i32));

        // Every form after the other, also in the middle of the last movement.
        let mut paint = vec![];
        for (n, tab) in [Tab::One(Activity::Music), Tab::Day, Tab::One(Activity::Charging)].into_iter().enumerate() {
            st.notch.open = Some(tab);
            paint.push(go(&mut p, &mut st, Scene { open: true, ..Default::default() }));
            rest(&mut p, Duration::from_millis([60, 700, 30][n]));
            if n == 1 {
                picture(&p, "day");
            }
        }
        st.notch.ring(Ringing { id: 1, app: "Phone".into(), source: String::new(), name: "Ada".into(), face: None, answer: true, decline: true });
        go(&mut p, &mut st, Scene { ringing: true, ..Default::default() });
        rest(&mut p, second);
        picture(&p, "call");
        st.notch.call = None;
        go(&mut p, &mut st, away);
        rest(&mut p, second);
        assert!(p.main.is_none() && p.bubbles.is_empty() && !visible(p.show), "all of it is gone");

        // White, so that its outline can be seen on a picture, and on its way.
        if std::env::var_os("SMOOTH_NOTCH_PICTURES").is_some() {
            let mut st = render::demo(false, None, None);
            (st.cfg.notch.on, st.cfg.notch.look) = (true, Look::Glass);
            (st.code, st.agents) = (None, None);
            crate::notch_picture::downloads(&mut st, 1);
            let mut p = Pane::new(&gfx, &st, &m, false, true, None).unwrap();
            go(&mut p, &mut st, Scene::default());
            for (n, ms) in [30, 40, 60, 500].into_iter().enumerate() {
                rest(&mut p, Duration::from_millis(ms));
                picture(&p, &format!("white-{n}"));
            }
            // It grows to say something, and shrinks again.
            for (name, told) in [("told", Some(Instant::now() + second * 60)), ("back", None)] {
                st.notch.told = told;
                go(&mut p, &mut st, Scene::default());
                for (n, ms) in [30, 50, 80, 500].into_iter().enumerate() {
                    rest(&mut p, Duration::from_millis(ms));
                    picture(&p, &format!("white-{name}-{n}"));
                }
            }
            st.notch.open = Some(Tab::One(Activity::Music));
            go(&mut p, &mut st, Scene { open: true, ..Default::default() });
            for (n, ms) in [30, 40, 60, 60, 500].into_iter().enumerate() {
                rest(&mut p, Duration::from_millis(ms));
                picture(&p, &format!("white-open-{n}"));
            }
        }

        // Many times, as over a long day.
        let mut memory = vec![];
        let twelve: usize = std::env::var("SMOOTH_NOTCH_ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(5);
        for round in 0..12 * twelve {
            crate::notch_picture::downloads(&mut st, round % 3 + 1);
            st.timer = (round % 2 == 0).then(|| Timer { total: 600, ends: Instant::now() + second * 300, paused: None, focus: false });
            for told in [true, false] {
                st.notch.told = told.then(|| Instant::now() + second * 60);
                go(&mut p, &mut st, Scene::default());
                rest(&mut p, Duration::from_millis([200, 90, 20][round % 3]));
            }
            st.notch.open = Some(if round % 2 == 0 { Tab::One(Activity::Downloads) } else { Tab::One(Activity::Music) });
            paint.push(go(&mut p, &mut st, Scene { open: true, ..Default::default() }));
            rest(&mut p, Duration::from_millis(120));
            st.notch.open = None;
            go(&mut p, &mut st, away);
            rest(&mut p, Duration::from_millis([500, 40, 450][round % 3]));
            if round % 12 == 11 {
                rest(&mut p, second);
                gfx.trim();
                memory.push(used());
            }
        }
        paint.sort();
        eprintln!("processor time in 4 s: asleep {asleep:?}, music in the pill {playing:?}");
        eprintln!("opening takes {:?} (at most {:?})", paint[paint.len() / 2], paint.last().unwrap());
        eprintln!("memory in kB after every twelve rounds: {memory:?}");
        assert!(asleep < Duration::from_millis(50) && playing < Duration::from_millis(100));
        assert!(memory[memory.len() - 1] < memory[1] + 2048, "what was used is given back");
    }
    /// What Windows shows of it, if it shows anything of a desktop that is not in front.
    fn picture(p: &Pane, name: &str) {
        let Some(folder) = std::env::var_os("SMOOTH_NOTCH_PICTURES") else { return };
        let (w, h) = (p.at.2, p.at.3);
        unsafe {
            let screen = GetDC(Some(hwnd(p.show)));
            let dc = CreateCompatibleDC(Some(screen));
            let b = CreateCompatibleBitmap(screen, w, h);
            SelectObject(dc, b.into());
            let _ = PrintWindow(hwnd(p.show), dc, 2);
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let mut bgra = vec![0u8; (w * h * 4) as usize];
            GetDIBits(dc, b, 0, h as u32, Some(bgra.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
            eprintln!("{name}: {} bytes are not black", bgra.iter().filter(|x| **x != 0).count());
            bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
            let _ = smooth_platform::image::save_png(&std::path::Path::new(&folder).join(format!("{name}.png")), &smooth_platform::image::Pixels { w: w as u32, h: h as u32, bgra });
        }
    }
}
