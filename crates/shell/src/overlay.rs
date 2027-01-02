//! One screen: its two windows, the islands and whatever is open above them.
use crate::clips::Flight;
use crate::layout;
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::painter::Shared;
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::{Backdrop, Bitmap, Dress, Gfx, Glass, GlassStyle, Layer, Liquid, Shape, Thumbs};
use smooth_core::color::Color;
use smooth_core::config::{Backing, Corner, Edge, Island, StartAt, SwitcherAt, TrayDrop};
use smooth_core::layout::{Seat, CLING, TEAR};
use smooth_core::{liquid, rect, Rect};
use smooth_motion::{Animated, Motion};
use smooth_platform::taskbar::{strip_rect, Strip};
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// The three buttons of a window together, in pixels at 100 % scaling.
const BUTTONS: f32 = 138.0;
/// How high they are at most.
const BUTTONS_HIGH: f32 = 48.0;

/// Pixels of an edge those buttons take on a screen. They follow its scaling, not the size chosen for the bar.
fn buttons(edge: Edge, scale: f32, whole: i32) -> i32 {
    ((if edge.upright() { BUTTONS_HIGH } else { BUTTONS } * scale).round() as i32).min(whole)
}

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

/// Which island a panel grows out of, if it does.
pub fn grows_from(st: &State, w: &What) -> Option<Island> {
    panel_owner(st, w).filter(|_| !floats(st, w))
}
/// Whether a panel that could grow out of an island opens beside the bar instead. Start can do so on its own.
pub fn floats(st: &State, w: &What) -> bool {
    panel_owner(st, w).is_some() && (st.cfg.bar.floats() || *w == What::Start && st.cfg.search.start_at != StartAt::Pill)
}

/// The island that normally expands, even when the panel is set to float.
pub fn panel_owner(st: &State, w: &What) -> Option<Island> {
    match w {
        What::Home | What::Player | What::Start | What::Code | What::Clips | What::Shot | What::Update => Some(Island::Pill),
        // The one that was clicked, as long as it is there.
        What::Quick(_) => st.quick_from.filter(|i| st.cfg.bar.zone(*i).is_some()).or_else(|| Some(views::bar::quick_home(st))),
        _ => layout::widget_owner(st, w),
    }
}
/// The places of the islands while that is open. The pill of an upright bar says less where it would lie down on it.
pub fn arrange(st: &State, sh: &Shared, ctx: &mut Ctx, open: Option<&Panel>, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    arrange_live(st, sh, ctx, open, grown, &mut layout::Widths::default())
}
fn arrange_live(st: &State, sh: &Shared, ctx: &mut Ctx, open: Option<&Panel>, grown: Option<(Island, (f32, f32))>, widths: &mut layout::Widths) -> Vec<(Island, Rect)> {
    if st.no_place.get() == Some(ctx.monitor) {
        st.no_place.set(None);
    }
    let places = layout::live_islands(st, sh, ctx, grown, Some(widths));
    let pill = places.iter().find(|p| p.0 == Island::Pill && st.pill_lies(ctx.monitor)).map(|p| p.1);
    let Some((p, b)) = open.zip(pill) else { return places };
    let a = place_of(st, sh, *ctx, &Panel { from: layout::anchored(st, &p.what, p.from, &places), ..p.clone() }, None);
    if a.x >= b.right() || b.x >= a.right() || a.y >= b.bottom() || b.y >= a.bottom() {
        return places;
    }
    st.no_place.set(Some(ctx.monitor));
    layout::live_islands(st, sh, ctx, grown, Some(widths))
}

/// Where something goes that is open. `apps`: their island, if its icons get larger under the pointer.
pub fn place_of(st: &State, sh: &Shared, ctx: Ctx, p: &Panel, apps: Option<Rect>) -> Rect {
    let s = views::size(st, sh, ctx, &p.what);
    match &p.what {
        What::Settings(_) => layout::aside(ctx, s, st.settings_at).0,
        What::Switcher if st.cfg.switcher.place == SwitcherAt::Bar => {
            let (edge, screen) = (st.cfg.bar.edge, (ctx.w, ctx.h));
            let middle = Seat { at: edge.turn(screen).0 / 2.0, ..Default::default() };
            layout::above(st, ctx, edge.place(screen, middle), s, 10.0)
        }
        w if in_the_middle(w) => layout::middle(ctx, s),
        w if centred(st, w) => views::start::middle(st, ctx, s),
        What::StartFolder(_) => p.from.center(s.0, s.1),
        What::Note => p.from,
        What::Menu(_) => layout::at(st, ctx, p.from.x, p.from.y, s),
        // Magnified apps reach above the bar.
        What::Tip(_) => layout::above(st, ctx, p.from, s, if apps.is_some_and(|a| a.contains(p.from.cx(), p.from.cy())) { 19.0 } else { 9.0 }),
        What::Home if st.cfg.bar.floating_panels && !st.cfg.bar.edge.upright() => layout::popover_middle(st, ctx, s),
        w if floats(st, w) => layout::popover(st, ctx, p.from, s),
        _ => layout::above(st, ctx, p.from, s, 10.0),
    }
}

/// Start can open in the middle of the screen too.
fn centred(st: &State, w: &What) -> bool {
    *w == What::Start && st.cfg.search.start_at == StartAt::Middle
}
/// A centred Start keeps its top edge fixed while its height changes.
fn popover_anchor(st: &State, w: &What, grow: (f32, f32)) -> (f32, f32) {
    if centred(st, w) {
        (0.5, 0.0)
    } else {
        grow
    }
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Welcome(_) | What::Switcher)
}

/// Room around the bar for its shadow, for magnified apps and for the light where the pointer calls it.
const REACH: f32 = 40.0;

/// Tie what is drawn to the edge of the window that stays where it is when the window gets larger or smaller.
fn pin(desk: &ContainerVisual, edge: Edge, m: &Monitor) -> Result<()> {
    let (x, y) = match edge {
        Edge::Bottom => (0.0, 1.0),
        Edge::Right => (1.0, 0.0),
        Edge::Top | Edge::Left => (0.0, 0.0),
    };
    desk.SetRelativeOffsetAdjustment(Vector3 { X: x, Y: y, Z: 0.0 })?;
    desk.SetOffset(Vector3 { X: -x * m.w as f32, Y: -y * m.h as f32, Z: 0.0 })
}

/// How much of the bar a screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    /// Only the pill, because it has something to say.
    Pill,
    /// Nothing of it, but there is a panel in the middle of the screen.
    Panel,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    pub news: bool,
}
impl Side {
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.news => Side::Pill,
            _ if s.middle => Side::Panel,
            _ => Side::Gone,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        match self {
            Side::Here => true,
            Side::Pill => i == Island::Pill,
            Side::Panel | Side::Gone => false,
        }
    }
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    pub held: Option<Moving>,
    pub cargo: Option<Cargo>,
}

/// Islands on the pointer. On the other screens they only change places.
#[derive(Clone, Debug, PartialEq)]
pub struct Moving {
    pub monitor: isize,
    pub who: Vec<Island>,
    /// Where the middle of them is along the bar.
    pub at: f32,
}

/// Glass that flows around some islands, instead of their own.
struct Flow {
    who: Vec<Island>,
    what: Flows,
    skin: Liquid,
}
enum Flows {
    /// Together with these, which are on the pointer (`open`) or on their way from there to their place. `one`: they are one
    /// piece, and do not only touch. How round the neck between them is, from 0 to 1.
    With { with: Vec<Island>, open: bool, one: bool, round: Animated },
    /// It came off something at its right end, or its left one, and swings back from `len`. `held`: this is what is on the
    /// pointer.
    Drop { right: bool, since: Instant, held: bool, len: f32 },
}
/// How far a drop reaches out of either of them when they come off each other.
fn drop_len(one: bool) -> f32 {
    if one {
        TEAR / 2.0
    } else {
        CLING
    }
}

/// How far what is between two bodies that are `d` apart would reach out of either of them. Just before they come off each other
/// it is thin, and where they meet they swell.
fn neck(d: f32, one: bool) -> f32 {
    let len = drop_len(one);
    len + (18.0 - len) * (-d / 12.0).clamp(0.0, 1.0)
}

/// Several islands on one piece of glass.
struct Joint {
    who: Vec<Island>,
    rect: Rect,
    glass: Glass,
    carrier: Carrier,
    /// It lies above the other islands, as long as it is on the pointer.
    raised: bool,
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    Note,
    Sheet,
    Pop,
    Bar(Island),
}

/// How often to ask again for the same strip. Explorer may have its reasons, and asking moves maximised windows.
const STRIP_TRIES: u8 = 5;

/// Whether to ask Explorer for the strip once more. It gets a few tries, and all of them again once the strip has held.
fn ask_again(tries: &mut u8, lost: bool) -> bool {
    *tries = if lost { tries.saturating_add(1) } else { 0 };
    lost && *tries <= STRIP_TRIES
}

/// The thin line that marks a hidden bar, centred along its edge regardless of the pill's zone.
fn hidden_line(edge: Edge, screen: (f32, f32)) -> (Rect, f32) {
    const SIZE: (f32, f32) = (120.0, 3.0);
    let whole = edge.turn(screen).0;
    let place = Seat { at: ((whole - SIZE.0) / 2.0).round(), len: SIZE.0, off: SIZE.1, deep: SIZE.1 };
    (edge.place(screen, place), SIZE.1)
}

pub struct Overlay {
    pub m: Monitor,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    /// How much of the screen `show` covers, from the edge of the bar.
    reach: i32,
    pub edge: Edge,
    /// How far the bar reaches from the edge, in units of the interface.
    depth: f32,
    pub input: isize,
    pub input_bounds: (i32, i32, i32, i32),
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    /// A point of glass above the bar, see `feel`.
    feeler: SpriteVisual,
    /// One piece of glass from side to side, under the islands.
    band: Option<Glass>,
    /// A window fills this screen, up to the bar.
    pub filled: bool,
    /// The thin line where a hidden bar is, and its colour.
    line: Option<(Frame, Color)>,
    /// The islands, and what opens above them.
    bars: ContainerVisual,
    panels: ContainerVisual,
    touch: Touch,
    style: GlassStyle,
    wall: Option<Layer>,
    lens: Lens,
    thumbs: Thumbs,
    thumbs_at: Option<Instant>,
    thumbs_for: Vec<(isize, Rect)>,
    strip: Option<Strip>,
    strip_tries: u8,
    pub bar: Vec<(Island, Surface)>,
    pub widths: layout::Widths,
    pub(crate) follow_input: bool,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    /// The glass under those that are one piece, and what is left of it while it fades.
    joints: Vec<Joint>,
    parted: Vec<Joint>,
    flows: Vec<Flow>,
    /// Something of that has just changed, or will.
    streams: bool,
    on_pointer: Vec<Island>,
    /// Whether the strip is the glass for all of them.
    united: bool,
    pop: Option<Surface>,
    sheet: Option<Surface>,
    menu: Option<Surface>,
    note: Option<Surface>,
    tip: Option<Surface>,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    target: Option<[Frame; 2]>,
    leaving: Vec<(Surface, Option<Carrier>)>,
    /// Drag previews fading out after a drop, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot can own the pill. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    region: Vec<(i32, i32, i32, i32, i32)>,
    pub side: Side,
    /// The pill is out without the others, so it takes the middle of the screen.
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    /// Every click on this screen ends up with us.
    covers: bool,
    /// Pixels at the end of that edge which are left to the buttons of a window.
    spared: i32,
    /// What a tray icon has opened, while this is to stay below it.
    guest: isize,
    /// The picture of a screenshot tool, which this stays below for as long as it is there.
    capture: isize,
    hide_at: Option<Instant>,
    /// The showing window is gone from the screen.
    out: bool,
}

impl Overlay {
    /// `covered`: something is full screen there, so it starts out of sight. `game`: as after `vanish`.
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor, covered: bool, game: bool) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        Self::inside(gfx, st, m, show, input, covered, game).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, show: isize, input: isize, covered: bool, game: bool) -> Result<Overlay> {
        let (scale, edge) = (m.scale * st.cfg.general.size / 100.0, st.cfg.bar.edge);
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        target.SetRoot(&root)?;
        // Holds everything at its place on the screen, whatever the size of `show`.
        let desk = c.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&desk)?;
        pin(&desk, edge, m)?;
        let (bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let touch = Touch::new(gfx, edge.turn((620.0 * scale, 150.0 * scale)), Self::glow(st))?;
        let feeler = c.CreateSpriteVisual()?;
        feeler.SetSize(Vector2 { X: 1.0, Y: 1.0 })?;
        // It counts for the blur all the same, but would be a bright dot over a dark window.
        feeler.SetOpacity(0.004)?;
        desk.Children()?.InsertAtTop(&feeler)?;
        desk.Children()?.InsertAtTop(&touch.visual)?;
        desk.Children()?.InsertAtTop(&bars)?;
        desk.Children()?.InsertAtTop(&panels)?;
        let o = Overlay {
            ctx: Ctx { offsets: Default::default(), apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            show,
            reach: if edge.upright() { m.w } else { m.h },
            edge,
            depth: layout::strip(st),
            input,
            input_bounds: (0, 0, 1, 1),
            gfx: gfx.clone(),
            _target: target,
            feeler,
            band: None,
            line: None,
            filled: false,
            bars,
            panels,
            touch,
            style: GlassStyle::new(gfx, Backdrop::Solid, scale, Self::shadow(st), edge.inward(-1.0))?,
            wall: None,
            lens: Lens::new(gfx)?,
            thumbs: Thumbs::new(show),
            thumbs_at: None,
            thumbs_for: vec![],
            strip: None,
            strip_tries: 0,
            bar: vec![],
            widths: Default::default(),
            follow_input: false,
            carriers: vec![],
            joints: vec![],
            parted: vec![],
            flows: vec![],
            streams: false,
            on_pointer: vec![],
            united: false,
            pop: None,
            sheet: None,
            menu: None,
            note: None,
            tip: None,
            cargo: None,
            target: None,
            leaving: vec![],
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            side: if covered { Side::Gone } else { Side::Here },
            alone: false,
            unseen: false,
            kept_off: covered,
            covers: false,
            spared: 0,
            guest: 0,
            capture: 0,
            hide_at: None,
            out: false,
        };
        if !covered {
            win::visible(show, true);
        }
        if !game {
            win::visible(input, true);
        }
        Ok(o)
    }
    /// Where the icon of an app rests, in pixels of the desktop.
    pub fn icon(&self, id: &str) -> Option<[i16; 4]> {
        let bar = self.surface(Slot::Bar(Island::Apps)).filter(|_| self.side.shows(Island::Apps))?;
        let r = bar.page.out.sprites.iter().find(|s| s.key == id)?.r.offset(bar.rect.x, bar.rect.y);
        pixels(r, self.scale, (self.m.x, self.m.y))
    }
    /// How strong the shadows are, and how round.
    fn shadow(st: &State) -> (f32, f32) {
        (if st.pal.edge.is_some() { 0.0 } else { st.cfg.look.shadows / 100.0 } * if st.pal.dark { 1.0 } else { 0.55 }, st.cfg.look.corners / 100.0)
    }
    fn glow(st: &State) -> Color {
        st.pal.accent.alpha(0.55)
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }
    /// The keyboard on the screen covers this part of the desktop: everything moves above it.
    pub fn make_room(&mut self, keyboard: Option<(i32, i32, i32, i32)>) {
        let m = &self.m;
        let free = keyboard.map_or(m.h, |r| smooth_core::layout::above_keyboard((m.x, m.y, m.x + m.w, m.y + m.h), r));
        self.ctx.h = free as f32 / self.scale;
    }
    fn whole_screen(&self) -> (f32, f32) {
        (self.m.w as f32, self.m.h as f32)
    }
    /// A place on this screen as the bar sees it, in units of the interface.
    pub fn seat(&self, r: Rect) -> Seat {
        self.edge.seat((self.ctx.w, self.ctx.h), r)
    }
    /// Pixels of the desktop as units of the interface on this screen.
    pub fn desktop_point(&self, sx: i32, sy: i32) -> (f32, f32) {
        self.point(sx - self.m.x, sy - self.m.y)
    }
    /// Where along the bar a place on the desktop is.
    pub fn along(&self, (sx, sy): (i32, i32)) -> f32 {
        self.edge.turn(self.desktop_point(sx, sy)).0
    }
    /// How many pixels a place on the desktop is away from the edge of the bar.
    pub fn off_edge(&self, (sx, sy): (i32, i32)) -> i32 {
        self.edge.seat(self.whole_screen(), rect((sx - self.m.x) as f32, (sy - self.m.y) as f32, 0.0, 0.0)).off as i32
    }
    /// The other way round: a point, and the rectangle it is in.
    pub fn on_desktop(&self, at: (f32, f32), r: Rect) -> (i32, i32, RECT) {
        let point = |x: f32, y: f32| (self.m.x + (x * self.scale).round() as i32, self.m.y + (y * self.scale).round() as i32);
        let ((x, y), (left, top), (right, bottom)) = (point(at.0, at.1), point(r.x, r.y), point(r.right(), r.bottom()));
        (x, y, RECT { left, top, right, bottom })
    }

    /// Glass made of a blurred picture of the wallpaper; `None` for live blur or a plain colour.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<()> {
        let backdrop = match wall {
            _ if solid => Backdrop::Solid,
            Some(b) => {
                let l = self.gfx.layer()?;
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let brush = l.brush().cast()?;
                self.wall = Some(l);
                Backdrop::Wallpaper(brush)
            }
            None => Backdrop::Live,
        };
        self.style = GlassStyle::new(&self.gfx, backdrop, self.scale, Self::shadow(st), self.edge.inward(-1.0))?;
        self.feel(st)?;
        let mut done = Ok(());
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        for s in self.bar.iter_mut().map(|b| &mut b.1).chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.note, &mut self.tip, &mut self.cargo].into_iter().flatten()) {
            // As in `refresh`, one that fails does not keep the others from it.
            done = done.and(s.redo(&cx, &self.style));
        }
        if let Some(b) = &self.band {
            b.style(&self.style, &st.pal)?;
        }
        for j in &self.joints {
            j.glass.style(&self.style, &st.pal)?;
        }
        // What still flows does so in the new look from the next time on.
        self.freeze(st)?;
        self.target = None;
        if let Some((l, _)) = self.line.take() {
            self.bars.Children()?.Remove(&l.visual)?;
        }
        done.and(self.touch.tint(Self::glow(st)))
    }

    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        if !on {
            self.forget_strip();
            return;
        }
        let deep = (layout::strip(st) * self.scale).round() as i32;
        self.strip.get_or_insert_with(|| Strip::new(self.show, win::STRIP)).set(&self.m, self.edge, deep);
    }
    /// Reserve the strip again if Explorer dropped it from this screen's work area. As a new one, since the old one may still
    /// be on Explorer's list without counting.
    pub fn check_strip(&mut self, st: &State) {
        // With several screens Explorer takes seconds for all of them. A strip it has not come to yet is not lost.
        if self.strip.is_none() || !smooth_platform::taskbar::calm(Duration::from_secs(1)) {
            return;
        }
        let deep = (layout::strip(st) * self.scale).round() as i32;
        let Some(work) = smooth_platform::taskbar::work_area(self.m.id) else { return };
        if ask_again(&mut self.strip_tries, smooth_platform::taskbar::strip_uncovered(work, &self.m, self.edge, deep)) {
            self.strip = None;
            self.reserve(st, true);
        }
    }
    /// The part of the monitor the bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State) -> (i32, i32, i32, i32) {
        let r = strip_rect(&self.m, self.edge, (layout::bar_depth(st) * self.scale).round() as i32);
        (r.left, r.top, r.right, r.bottom)
    }
    pub fn forget_strip(&mut self) {
        self.strip = None;
        self.strip_tries = 0;
    }

    /// The bar is one piece now. What is full screen has nothing of the kind next to it.
    fn whole(&self, st: &State) -> bool {
        let wanted = match st.cfg.bar.backing {
            Backing::Off => false,
            Backing::Filled => self.filled,
            Backing::Always => !self.kept_off,
        };
        wanted && self.side == Side::Here
    }
    /// All that is kept free for the bar, in pixels: exactly as deep as `reserve` has it, or a line of the desktop would show.
    /// `over`: so much larger on all sides but the one towards the windows.
    fn band_place(&self, st: &State, over: f32) -> Rect {
        let (all, deep) = (self.whole_screen(), (layout::strip(st) * self.scale).round());
        self.edge.place(all, Seat { at: -over, len: self.edge.turn(all).0 + 2.0 * over, off: -over, deep: deep + over })
    }
    /// Is this point, in units of the interface, on the bar while that is one piece? There may be no island there.
    pub fn on_band(&self, st: &State, x: f32, y: f32) -> bool {
        self.whole(st) && self.band_place(st, 0.0).contains(x * self.scale, y * self.scale)
    }
    /// Live glass is blurred together with what lies around it, but only as far as there is glass in the same window. The
    /// islands would get brighter or darker whenever something opens above them, so a point of it lies there at all times.
    fn feel(&self, st: &State) -> Result<()> {
        let live = matches!(self.style.backdrop, Backdrop::Live) && self.side == Side::Here;
        if live {
            let (all, off) = (self.whole_screen(), (layout::strip(st) + REACH - 2.0) * self.scale);
            let r = self.edge.place(all, Seat { at: self.edge.turn(all).0 / 2.0, off, ..Default::default() });
            self.feeler.SetOffset(Vector3 { X: r.x.round(), Y: r.y.round(), Z: 0.0 })?;
            if let (Err(_), Ok(b)) = (self.feeler.Brush(), self.gfx.compositor.CreateHostBackdropBrush()) {
                self.feeler.SetBrush(&b)?;
            }
        }
        self.feeler.SetIsVisible(live)
    }
    /// One strip of glass with everything on it, or a piece for each island.
    fn unite(&mut self, st: &State, motion: Motion, first: bool) -> Result<()> {
        let (whole, time) = (self.whole(st), motion.popover());
        if whole && self.band.is_none() {
            let b = Glass::new(&self.gfx, (self.m.w as f32, self.m.h as f32))?;
            b.style(&self.style, &st.pal)?;
            b.flat()?;
            self.bars.Children()?.InsertAtBottom(&b.root)?;
            self.band = Some(b);
        }
        if let Some(b) = &self.band {
            // Past the edges of the screen, so that its rim only shows towards the windows.
            b.move_to(Shape { rect: self.band_place(st, 4.0), radius: 0.0 }, None)?;
            match (whole, b.visible()) {
                (true, false) => b.fade_in(time)?,
                (false, true) => b.fade_out(time)?,
                _ => {}
            }
        }
        // Islands that are leaving stay as they are.
        if self.side != Side::Gone || st.cfg.bar.backing == Backing::Off {
            self.united = whole;
            self.dress(st, if first { Duration::ZERO } else { time })?;
        }
        Ok(())
    }

    /// Glass under the islands that are one piece: who they are, and where it is.
    fn fuse(&mut self, st: &State, motion: Motion, pieces: Vec<(Vec<Island>, Rect)>, held: &[Island], jump: bool) -> Result<()> {
        // The strip is glass for all, and stays that on its way out.
        if self.side == Side::Gone && st.cfg.bar.backing != Backing::Off {
            return Ok(());
        }
        let (whole, time, all) = (self.whole(st), motion.popover(), self.bars.Children()?);
        let mut old = std::mem::take(&mut self.joints);
        let now = Instant::now();
        for (who, r) in pieces.into_iter().filter(|p| !whole || held.contains(&p.0[0])) {
            let on = held.contains(&who[0]);
            let shape = Shape { rect: px(r, self.scale), radius: views::radius(st, &What::Island(who[0]), (r.w, r.h)) * self.scale };
            // The one it has most in common with goes on as this one.
            let common = |j: &Joint| j.who.iter().filter(|i| who.contains(i)).count();
            let mut j = match (0..old.len()).filter(|n| common(&old[*n]) > 0).max_by_key(|n| common(&old[*n])) {
                Some(n) => {
                    let j = old.remove(n);
                    let less = (r.w <= j.rect.w && r.h <= j.rect.h) || (j.who == who && held.is_empty());
                    j.glass.move_to(shape, if on || jump { None } else { motion.retreat().filter(|_| less).or(motion.panel()) })?;
                    j
                }
                None => {
                    let glass = Glass::new(&self.gfx, (self.m.w as f32, self.m.h as f32))?;
                    glass.style(&self.style, &st.pal)?;
                    let (ax, ay) = self.edge.anchor();
                    glass.set_anchor(ax, ay)?;
                    // It begins as what they are now.
                    let from = self.loose(&who, now).filter(|_| self.side == Side::Here && !jump && !on);
                    glass.move_to(from.unwrap_or(shape), None)?;
                    glass.move_to(shape, motion.panel().filter(|_| from.is_some()))?;
                    let carrier = Carrier::new(&self.gfx, &glass)?;
                    all.InsertAtBottom(&carrier.visual)?;
                    if self.side != Side::Here {
                        carrier.stow()?;
                        glass.show()?;
                    } else if jump {
                        glass.show()?;
                    } else {
                        glass.fade_in(time)?;
                    }
                    Joint { who: vec![], rect: r, glass, carrier, raised: false }
                }
            };
            (j.who, j.rect) = (who, r);
            self.joints.push(j);
        }
        for j in old {
            // The one that is left of it begins as large as all of them were.
            let mut left = self.bar.iter().filter(|b| j.who.contains(&b.0) && !held.contains(&b.0));
            if let (Some((i, s)), None, false) = (left.next(), left.next(), jump) {
                if self.side == Side::Here && !self.joints.iter().any(|j| j.who.contains(i)) {
                    let to = s.glass.target();
                    s.glass.move_to(j.glass.shape(now), None)?;
                    s.glass.move_to(to, motion.panel())?;
                }
            }
            j.glass.fade_out(time)?;
            self.parted.push(j);
        }
        for j in &mut self.joints {
            let on = held.contains(&j.who[0]);
            if on || j.raised {
                all.Remove(&j.carrier.visual)?;
                if on {
                    all.InsertAtTop(&j.carrier.visual)?;
                    for (_, c) in self.carriers.iter().filter(|c| j.who.contains(&c.0)) {
                        all.Remove(&c.visual)?;
                        all.InsertAtTop(&c.visual)?;
                    }
                } else {
                    all.InsertAtBottom(&j.carrier.visual)?;
                }
                j.raised = on;
            }
        }
        Ok(())
    }
    /// Where the glass around some islands is right now, in pixels.
    fn body(&self, who: &[Island], now: Instant) -> Option<Shape> {
        let joint = self.joints.iter().find(|j| who.iter().all(|i| j.who.contains(i)));
        joint.map(|j| j.glass.shape(now)).or_else(|| self.loose(who, now))
    }
    /// Where they are themselves.
    fn loose(&self, who: &[Island], now: Instant) -> Option<Shape> {
        let all: Vec<_> = self.bar.iter().filter(|b| who.contains(&b.0)).map(|(i, s)| (*i, s.glass.shape(now))).collect();
        let rect = layout::around(&all.iter().map(|(i, s)| (*i, s.rect)).collect::<Vec<_>>(), who)?;
        Some(Shape { rect, radius: all.iter().map(|s| s.1.radius).fold(0.0, f32::max) })
    }
    /// Along the bar, how far apart two bodies are, in pixels. Below zero they lie on each other.
    fn apart(&self, a: Rect, b: Rect) -> f32 {
        let span = |r: Rect| (self.edge.turn((r.x, r.y)).0, self.edge.turn((r.right(), r.bottom())).0);
        let (a, b) = (span(a), span(b));
        (a.0 - b.1).max(b.0 - a.1)
    }
    /// What these on the pointer touch without being joined to it.
    fn beside(&self, pieces: &[Vec<Island>], held: &[Island], now: Instant) -> Option<Vec<Island>> {
        let me = self.loose(held, now)?.rect;
        let clings = |p: &[Island]| self.flows.iter().any(|f| matches!(&f.what, Flows::With { with, .. } if with == held) && f.who == p);
        // Those that are one piece with nobody are not among the pieces.
        let alone = self.bar.iter().filter(|b| matches!(b.1.what, What::Island(_)) && !pieces.iter().any(|p| p.contains(&b.0))).map(|b| vec![b.0]);
        let all: Vec<_> = pieces.iter().cloned().chain(alone).collect();
        let near = all.iter().filter(|p| !p.iter().any(|i| held.contains(i))).filter_map(|p| {
            let d = self.apart(me, self.body(p, now)?.rect) / self.scale;
            // Whom it clings to it stays with, until there is a gap.
            match clings(p) {
                true => (d < CLING).then_some((f32::MIN, p)),
                false => (d < 0.0).then_some((d, p)),
            }
        });
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|p| p.1.clone())
    }
    /// Begin and end what flows: what is held flows together with what it is joined to or touches, and comes off it again.
    fn flow(&mut self, st: &State, motion: Motion, pieces: &[Vec<Island>], held: &[Island], jump: bool) -> Result<()> {
        if jump || self.side != Side::Here || self.whole(st) {
            return self.freeze(st);
        }
        let touch = |a: &[Island], b: &[Island]| a.iter().any(|i| b.contains(i));
        let rest = pieces.iter().find(|p| p.len() > held.len() && touch(p, held)).map(|p| p.iter().copied().filter(|i| !held.contains(i)).collect::<Vec<_>>());
        let (one, now) = (rest.is_some(), Instant::now());
        let rest = rest.or_else(|| self.beside(pieces, held, now).filter(|_| !motion.reduced));
        let was = self.flows.iter().position(|f| matches!(f.what, Flows::With { .. }));
        let (gfx, size) = (self.gfx.clone(), self.whole_screen());
        let skin = |s: &GlassStyle| Liquid::new(&gfx, size, s, &st.pal);
        match (rest, was) {
            (Some(rest), Some(n)) if touch(&rest, &self.flows[n].who) && matches!(&self.flows[n].what, Flows::With { with, .. } if with == held) => {
                self.flows[n].who = rest;
                if let Flows::With { open, one: o, .. } = &mut self.flows[n].what {
                    (*open, *o) = (true, one);
                }
            }
            (Some(rest), was) => {
                let mut round = Animated::new(0.0);
                round.go(now, 1.0, motion.follow());
                let new = Flow { who: rest, what: Flows::With { with: held.to_vec(), open: true, one, round }, skin: skin(&self.style)? };
                // From one to the next: the first one swings back alone.
                let mut left = None;
                if let Some(n) = was {
                    let old = &self.flows[n];
                    if let Flows::With { with, open: true, one, .. } = &old.what {
                        if with == held && !motion.reduced && !touch(&old.who, &new.who) {
                            let middle = |i: &[Island]| self.loose(i, now).map(|s| self.edge.turn(s.rect.center_point()).0);
                            left = middle(&old.who).zip(middle(held)).map(|(x, y)| Flows::Drop { right: y > x, since: now, held: false, len: drop_len(*one) });
                        }
                    }
                    let who = self.dry(n)?;
                    if let Some(what) = left {
                        self.flows.push(Flow { who, what, skin: skin(&self.style)? });
                    }
                }
                while let Some(n) = self.flows.iter().position(|f| touch(&f.who, &new.who) || touch(&f.who, held)) {
                    self.dry(n)?;
                }
                self.flows.push(new);
            }
            (None, Some(n)) if !held.is_empty() => {
                let len = drop_len(matches!(self.flows[n].what, Flows::With { one: true, .. }));
                let drops = if motion.reduced { None } else { Some((skin(&self.style)?, skin(&self.style)?)) };
                let who = self.dry(n)?;
                let middle = |i: &[Island]| self.loose(i, now).map(|s| self.edge.turn(s.rect.center_point()).0);
                if let (Some((a, b)), Some(x), Some(y)) = (drops, middle(&who), middle(held)) {
                    let end = |right, held| Flows::Drop { right, since: now, held, len };
                    self.flows.push(Flow { who, what: end(y > x, false), skin: a });
                    self.flows.push(Flow { who: held.to_vec(), what: end(y < x, true), skin: b });
                }
            }
            (None, Some(n)) => {
                // Let go in it: it goes to its place, and the glass is one again when it is there.
                let f = &mut self.flows[n];
                f.who = pieces.iter().find(|p| touch(p, &f.who)).unwrap_or(&f.who).clone();
                if let Flows::With { with, open, one, round } = &mut f.what {
                    (*open, *one) = (false, touch(&f.who, with));
                    // Beside it: what is between them goes back.
                    if !*one && round.target() > 0.0 {
                        round.go(now, 0.0, motion.follow());
                    }
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// Take a skin away. Whoever calls this gives everything its own glass back.
    fn dry(&mut self, n: usize) -> Result<Vec<Island>> {
        let f = self.flows.remove(n);
        let all = self.bars.Children()?;
        all.Remove(&f.skin.body)?;
        all.Remove(&f.skin.rim)?;
        Ok(f.who)
    }
    /// Nothing flows any more, at once.
    fn freeze(&mut self, st: &State) -> Result<()> {
        if self.flows.is_empty() {
            return Ok(());
        }
        while !self.flows.is_empty() {
            self.dry(0)?;
        }
        self.dress(st, Duration::ZERO)
    }
    /// What is under all that flows comes first, then what is in it, then its rim.
    fn stack(&self) -> Result<()> {
        let all = self.bars.Children()?;
        let raise = |v: &Visual| -> Result<()> {
            // One that is new is in there yet.
            let _ = all.Remove(v);
            all.InsertAtTop(v)
        };
        let of = |who: &[Island]| -> Result<()> {
            for j in self.joints.iter().filter(|j| j.who == who) {
                raise(&j.carrier.visual.cast()?)?;
            }
            for i in who {
                if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                    raise(&c.visual.cast()?)?;
                }
            }
            Ok(())
        };
        for last in [false, true] {
            for f in self.flows.iter().filter(|f| matches!(f.what, Flows::Drop { held: true, .. }) == last) {
                raise(&f.skin.body.cast()?)?;
                match &f.what {
                    Flows::With { with, .. } => {
                        of(&f.who.iter().copied().filter(|i| !with.contains(i)).collect::<Vec<_>>())?;
                        of(with)?;
                    }
                    _ => of(&f.who)?,
                }
                raise(&f.skin.rim.cast()?)?;
            }
        }
        Ok(())
    }
    /// Who has glass of its own, who only a body, and who lies on something else.
    fn dress(&self, st: &State, time: Duration) -> Result<()> {
        // `None`: nothing flows around them.
        let flowing = |who: &[Island]| {
            let has = |a: &[Island]| who.iter().all(|i| a.contains(i));
            self.flows.iter().find_map(|f| match &f.what {
                Flows::With { with, open, one, .. } if has(with) && (*open || !one) => Some(Dress::Body),
                Flows::Drop { held: true, .. } if has(&f.who) => Some(Dress::Body),
                _ => has(&f.who).then_some(Dress::Bare),
            })
        };
        for j in &self.joints {
            j.glass.dress(flowing(&j.who).unwrap_or(Dress::Full), Duration::ZERO)?;
        }
        for (i, s) in &self.bar {
            // A panel, a message that reaches out of the strip and what hangs on the pointer have glass of their own.
            let flat = matches!(s.what, What::Island(_)) && self.edge.turn((s.rect.w, s.rect.h)).1 <= views::bar::pill_h(st) && !self.on_pointer.contains(i);
            let (joined, flow) = (self.joints.iter().any(|j| j.who.contains(i)), flowing(&[*i]));
            // What was held still covers the others while they make room for it.
            let lands = self.flows.iter().any(|f| matches!(&f.what, Flows::With { with, open: false, one: true, .. } if with.contains(i)));
            match flow {
                _ if joined || self.united && flat => s.glass.dress(Dress::Bare, if flow.is_some() && !lands { Duration::ZERO } else { time })?,
                Some(d) => s.glass.dress(d, Duration::ZERO)?,
                None => s.glass.dress(Dress::Full, time)?,
            }
        }
        Ok(())
    }
    /// Draw what flows the way it is now.
    fn stream(&mut self, st: &State, now: Instant) -> Result<()> {
        self.streams = false;
        let upright = self.edge.upright();
        let turn = |r: Rect| if upright { rect(r.y, r.x, r.h, r.w) } else { r };
        let mut done = vec![];
        for (n, f) in self.flows.iter().enumerate() {
            let Some(a) = self.body(&f.who, now) else {
                done.push(n);
                continue;
            };
            let deep = self.edge.turn((a.rect.w, a.rect.h)).1;
            match &f.what {
                Flows::With { with, open, one, round } => {
                    let b = self.loose(with, now);
                    let shapes: Vec<_> = [Some(a), b].into_iter().flatten().map(|s| (s.rect, s.radius)).collect();
                    let len = b.map_or(0.0, |b| neck(self.apart(a.rect, b.rect) / self.scale, *one));
                    let full = liquid::drop_round(deep, a.radius, len * self.scale);
                    let changed = f.skin.draw(&shapes, full * round.value(now).max(0.0), upright)?;
                    let joint = self.joints.iter().filter(|j| f.who.iter().all(|i| j.who.contains(i))).map(|j| &j.glass);
                    let own = self.bar.iter().filter(|b| with.contains(&b.0) || f.who.contains(&b.0)).map(|b| &b.1.glass);
                    let moves = !round.settled(now) || joint.chain(own).any(|g| !g.left(now).is_zero());
                    if !open && !moves {
                        done.push(n);
                    }
                    self.streams |= changed || moves;
                }
                Flows::Drop { right, since, len, .. } => match liquid::recoil(len * self.scale, now.saturating_duration_since(*since).as_secs_f32()) {
                    Some(len) => {
                        let (shapes, round) = liquid::dropping(turn(a.rect), a.radius, *right, len);
                        let shapes: Vec<_> = shapes.into_iter().map(|(r, radius)| (turn(r), radius)).collect();
                        f.skin.draw(&shapes, round, upright)?;
                        self.streams = true;
                    }
                    None => done.push(n),
                },
            }
        }
        if done.is_empty() {
            return Ok(());
        }
        for n in done.into_iter().rev() {
            self.dry(n)?;
        }
        self.dress(st, Duration::ZERO)
    }
    /// Does it need to be asked for every picture on the screen?
    pub fn flowing(&self) -> bool {
        self.streams && !self.flows.is_empty()
    }

    /// Leave a thin line where the bar went, or take it away. The window stays with it.
    fn trace(&mut self, st: &State, motion: Motion) -> Result<()> {
        let (wanted, time) = (st.cfg.bar.line && !self.kept_off, motion.popover());
        if self.side == Side::Gone {
            if !wanted {
                self.hide_at = self.hide_at.or((!self.out).then(|| Instant::now() + time));
            } else if self.out {
                self.wake();
            } else {
                self.hide_at = None;
            }
        }
        if !wanted || self.side == Side::Here {
            return self.line.as_ref().map_or(Ok(()), |l| l.0.hide(time));
        }
        // The island that would turn amber is away, so the line does.
        let color = if st.alerts(self.m.id) { st.pal.warn } else { st.pal.accent.alpha(0.8) };
        if self.line.is_none() {
            let f = Frame::new(&self.gfx, (self.m.w as f32, self.m.h as f32), 0.0, color)?;
            self.bars.Children()?.InsertAtBottom(&f.visual)?;
            self.line = Some((f, color));
        }
        let Some((line, was)) = &mut self.line else { return Ok(()) };
        if std::mem::replace(was, color) != color {
            line.color(&self.gfx, color)?;
        }
        // Always centred along the bar's edge, regardless of where the pill sits.
        let (r, thick) = hidden_line(self.edge, (self.ctx.w, self.ctx.h));
        line.go(px(r, self.scale), thick * self.scale / 2.0, None, time)
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let sh = self.gfx.shared.clone();
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        let (panel, menu, tip) = (mine(&shown.panel), mine(&shown.menu), mine(&shown.picker).or_else(|| mine(&shown.tip)));
        let card = self.card(st).map(|c| Panel { what: What::Note, monitor: self.m.id, from: layout::corner(st, self.ctx, c, views::size(st, &sh, self.ctx, &What::Note)) });
        // On a screen where its island is left out, a panel floats.
        let owner = |w: &What| grows_from(st, w).filter(|o| st.islands_on(self.m.id).any(|i| i == *o));
        let grown = panel.as_ref().and_then(|p| Some((owner(&p.what)?, views::size(st, &sh, self.ctx, &p.what))));
        let edge = self.edge;
        let mut places = arrange_live(st, &sh, &mut self.ctx, panel.as_ref(), grown, &mut self.widths);
        // Adding a pin changes the width of the whole bar. Keep the switches under the pointer.
        if let Some(what @ What::Quick(Quick::Tray | Quick::Main)) = panel.as_ref().map(|p| &p.what) {
            let from = panel_owner(st, what).unwrap_or(Island::Status);
            if let Some(x) = self.surface(Slot::Bar(from)).filter(|s| s.what == *what).map(|s| s.rect.x) {
                layout::hold(st, self.ctx, &mut places, from, x);
            }
        }
        if self.alone {
            if let Some(p) = places.iter_mut().find(|p| p.0 == Island::Pill) {
                p.1 = edge.slide(p.1, layout::alone(st, self.ctx, edge.turn((p.1.w, p.1.h)).0));
            }
        }
        // The pill alone is on nobody's glass.
        let row: Vec<_> = places.iter().filter(|p| !self.alone || p.0 != Island::Pill).copied().collect();
        let pieces: Vec<_> = layout::pieces(st, self.ctx, &row).into_iter().map(|p| p.0).collect();
        let moving = shown.held.as_ref().filter(|h| h.monitor == self.m.id);
        let held: &[Island] = moving.map_or(&[], |h| &h.who);
        self.on_pointer = held.to_vec();
        let slot = layout::around(&places, held);
        if let Some((h, r)) = moving.zip(slot) {
            let (s, all) = (self.seat(r), edge.turn((self.ctx.w, self.ctx.h)).0);
            let (x, y) = edge.turn(((h.at - s.len / 2.0).clamp(0.0, (all - s.len).max(0.0)) - s.at, 0.0));
            places.iter_mut().filter(|p| held.contains(&p.0)).for_each(|p| p.1 = p.1.offset(x, y));
        }
        let mut glass = vec![];
        for who in &pieces {
            let (on, rest): (Vec<_>, Vec<_>) = who.iter().copied().partition(|i| held.contains(i));
            let (Some(all), Some(r)) = (layout::around(&places, who), layout::around(&places, &rest)) else {
                glass.extend(layout::around(&places, who).map(|r| (who.clone(), r)));
                continue;
            };
            let Some((slot, on_it)) = slot.filter(|_| !on.is_empty()).zip(layout::around(&places, &on)) else {
                glass.push((who.clone(), all));
                continue;
            };
            // On its way out over the end, what is held leaves its place open. Anywhere else that belongs to the piece.
            let (s, m, all) = (self.seat(slot), self.seat(on_it).at, self.seat(r));
            let out = s.at >= all.end() - 1.0 && m >= s.at || s.end() <= all.at + 1.0 && m <= s.at;
            let whole = layout::around(&[(who[0], r), (who[0], slot)], &who[..1]).filter(|_| !out);
            glass.push((rest, whole.unwrap_or(r)));
            if on.len() > 1 {
                glass.push((on, on_it));
            }
        }
        self.depth = layout::strip(st);
        if self.whole(st) {
            let (x, y) = edge.inward(-layout::sink(st));
            for (_, r) in places.iter_mut().filter(|p| !held.contains(&p.0) && (edge.upright() || p.1.h <= views::bar::pill_h(st))) {
                *r = r.offset(x, y);
            }
        }
        // The point of a place that is closest to the edge.
        let grow = edge.anchor();
        let foot = |r: Rect| (r.x + r.w * grow.0, r.y + r.h * grow.1);
        // Beside an upright bar a panel comes out of its island and goes back into it.
        let (side, scale) = (self.side, self.scale);
        let source = |w: &What, bar: &[(Island, Surface)]| {
            let i = panel_owner(st, w).filter(|i| edge.upright() && *w != What::Start && side.shows(*i))?;
            let r = bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)?;
            Some(Shape { rect: px(r, scale), radius: views::radius(st, &What::Island(i), (r.w, r.h)) * scale })
        };
        let source_was = panel.as_ref().and_then(|p| source(&p.what, &self.bar));
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        let unseen = std::mem::take(&mut self.unseen);

        // One island that cannot be painted must not take the others with it: each one stays known, or it could never be
        // taken away again. The first thing that went wrong is told at the end.
        let mut failed = Ok(());
        let mut note = |r: Result<()>| {
            if failed.is_ok() {
                failed = r;
            }
        };
        let mut shut = false;
        let mut old = std::mem::take(&mut self.bar);
        for (i, r) in &places {
            let what = panel.as_ref().map(|p| &p.what).filter(|_| grown.is_some_and(|(owner, _)| owner == *i)).cloned().unwrap_or(What::Island(*i));
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = held.contains(i);
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    shut |= !matches!(s.what, What::Island(_)) && matches!(what, What::Island(_));
                    // Growing swings a little, going back does not.
                    let same_group = pieces.iter().any(|who| who.contains(i) && self.joints.iter().any(|j| j.who == *who));
                    let spring = match panel {
                        _ if held || unseen => None,
                        None if same_group && moving.is_none() => motion.retreat(),
                        None if r.w <= s.rect.w && r.h <= s.rect.h => motion.retreat(),
                        _ => motion.panel(),
                    };
                    let mut update = || -> Result<()> {
                        // It is raised in any case: when painting is tried again, it counts as open already.
                        let painted = s.update(&cx, &what, *r, dirty, spring);
                        if opens || held {
                            s.glass.lift((0.0, 0.0), motion.feedback())?;
                            // Panels lie above the other islands.
                            if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                                self.bars.Children()?.Remove(&c.visual)?;
                                self.bars.Children()?.InsertAtTop(&c.visual)?;
                            }
                        }
                        if *i == Island::Apps {
                            s.page.turn(&cx, panel.as_ref().is_some_and(|p| p.what == What::Start))?;
                        }
                        painted
                    };
                    note(update());
                    self.bar.push((*i, s));
                }
                None => {
                    // Over the edge, as when it comes alone, once the others have begun to make room.
                    let slides = *i == Island::Pill && what == What::Island(*i);
                    let make = || -> Result<(Surface, Carrier)> {
                        let s = Surface::new(&cx, &self.style, size, &what, *r, grow)?;
                        let c = Carrier::new(&self.gfx, &s.glass)?;
                        self.bars.Children()?.InsertAtTop(&c.visual)?;
                        Ok((s, c))
                    };
                    let enter = |s: &Surface, c: &Carrier| -> Result<()> {
                        if first || slides || !self.side.shows(*i) {
                            c.stow()?;
                            s.glass.show()?;
                            if !first && self.side.shows(*i) {
                                c.enter(self.away(st, *r, 0.0, 0.5), motion.emerge(0.4), motion.content_out(), motion.content_out())?;
                            }
                            return Ok(());
                        }
                        // Taken out of something else, it has been there all along.
                        if held.contains(i) {
                            return s.glass.show();
                        }
                        let from = if *i == Island::Pill { (foot(*r).0 * self.scale, foot(*r).1 * self.scale) } else { px(*r, self.scale).center_point() };
                        s.glass.pop_in(from, motion.popover())
                    };
                    match make() {
                        Ok((s, c)) => {
                            note(enter(&s, &c));
                            self.carriers.push((*i, c));
                            self.bar.push((*i, s));
                        }
                        Err(e) => note(Err(e)),
                    }
                }
            }
        }
        if shut {
            self.freshen();
        }
        for (i, s) in old {
            note(s.glass.pop_out(motion.popover()));
            let c = self.carriers.iter().position(|c| c.0 == i).map(|k| self.carriers.remove(k).1);
            if let (Island::Pill, Some(c)) = (i, &c) {
                note(c.leave(self.away(st, s.rect, 0.0, 0.72), motion.sink(), Duration::ZERO, motion.popover(), None));
            }
            self.leaving.push((s, c));
        }

        self.fuse(st, motion, glass, held, first || unseen)?;
        self.flow(st, motion, &pieces, held, first || unseen)?;
        self.unite(st, motion, first)?;
        self.stack()?;
        self.trace(st, motion)?;
        self.feel(st)?;
        if first {
            self.carry(st, motion, None, |i| self.side.shows(i).then_some(true));
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };

        // What floats: at most one popover, one sheet, one menu, one tooltip.
        let floating =
            |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| grown.is_none() && in_the_middle(&p.what) == sheet).map(|p| Panel { from: layout::anchored(st, &p.what, p.from, &places), ..p });
        let apps = places.iter().find(|i| i.0 == Island::Apps && st.cfg.bar.magnify).map(|i| i.1);
        let at_bar = st.cfg.switcher.place == SwitcherAt::Bar && panel.as_ref().is_some_and(|p| p.what == What::Switcher);
        let rect_of = |p: &Panel| place_of(st, &sh, cx.ctx, p, apps);
        // Start itself stays in the bar or the popover. Its folder gets the sheet above it.
        let mut sheet = floating(&panel, true);
        let mut folder_icon = None;
        if let Some(p) = panel.as_ref().filter(|p| p.what == What::Start) {
            if let Some(f) = st.start_folder() {
                let from = grown.and_then(|(i, _)| self.island(i)).unwrap_or_else(|| rect_of(p));
                sheet = Some(Panel { what: What::StartFolder(f.id), monitor: p.monitor, from });
            }
            // On close, the state no longer carries the id but the retiring sheet still does.
            let change = sheet.as_ref().map(|p| &p.what).xor(self.sheet.as_ref().map(|s| &s.what));
            if let Some(What::StartFolder(id)) = change {
                let parent = self.surface(grown.map_or(Slot::Pop, |(i, _)| Slot::Bar(i)));
                folder_icon = parent.and_then(|s| s.folder_icon(*id, self.scale));
            }
        }
        let popover = floating(&panel, false);
        let grows = popover.as_ref().map_or(grow, |p| popover_anchor(st, &p.what, grow));
        let slots = [
            (&mut self.pop, popover, grows),
            (&mut self.sheet, sheet, if at_bar { grow } else { (0.5, 0.5) }),
            // It opens to where one reads on.
            (&mut self.menu, menu, (st.rtl as u8 as f32, 0.0)),
            (&mut self.note, card, (0.5, 0.5)),
            (&mut self.tip, tip, grow),
        ];
        for (slot, want, anchor) in slots {
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    let jump = matches!(p.what, What::Menu(_)) && s.what != p.what;
                    // From one app to the next the pointer is waiting for the pictures.
                    let quick = s.what == p.what || matches!((&s.what, &p.what), (What::Windows(_), What::Windows(_)));
                    note(s.update(&cx, &p.what, r, dirty, if jump { None } else { motion.follow().filter(|_| quick).or(motion.panel()) }));
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    if matches!(p.what, What::StartFolder(_)) {
                        let mut make = || -> Result<Surface> {
                            let s = match self.leaving.iter().position(|(s, _)| s.what == p.what) {
                                Some(i) => {
                                    let mut s = self.leaving.remove(i).0;
                                    self.panels.Children()?.Remove(&s.glass.root)?;
                                    s.update(&cx, &p.what, r, views::topic::ALL, motion.panel())?;
                                    s
                                }
                                None => Surface::new(&cx, &self.style, size, &p.what, r, anchor)?,
                            };
                            self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                            s.unfold(&cx, folder_icon)?;
                            Ok(s)
                        };
                        match make() {
                            Ok(s) => *slot = Some(s),
                            Err(e) => note(Err(e)),
                        }
                        continue;
                    }
                    let make = || -> Result<Surface> {
                        let s = Surface::new(&cx, &self.style, size, &p.what, r, anchor)?;
                        // A notification must not cover what somebody has opened.
                        let all = self.panels.Children()?;
                        if p.what == What::Note {
                            all.InsertAtBottom(&s.glass.root)?
                        } else {
                            all.InsertAtTop(&s.glass.root)?
                        }
                        Ok(s)
                    };
                    let s = match make() {
                        Ok(s) => s,
                        Err(e) => {
                            note(Err(e));
                            continue;
                        }
                    };
                    if let Some(from) = source_was.filter(|_| panel.as_ref().is_some_and(|open| open.what == p.what)) {
                        note(s.unfold(&cx, Some(from)));
                        *slot = Some(s);
                        continue;
                    }
                    let at = match &p.what {
                        What::Menu(_) => (p.from.x, p.from.y),
                        _ if anchor == (0.5, 0.5) => (r.cx(), r.cy()),
                        What::Switcher => foot(r),
                        _ => edge.turn((edge.turn(p.from.center_point()).0, edge.turn(foot(r)).1)),
                    };
                    // Alt+Tab has waited already, and somebody is waiting for it.
                    let time = if p.what == What::Switcher { motion.popover().mul_f32(0.4) } else { motion.popover() };
                    note(s.glass.pop_in((at.0 * self.scale, at.1 * self.scale), time));
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    note(match s.what {
                        What::StartFolder(_) => s.fold(motion, folder_icon),
                        _ => match source(&s.what, &self.bar) {
                            Some(to) => s.fold(motion, Some(to)),
                            None => s.glass.pop_out(motion.popover().mul_f32(0.8)),
                        },
                    });
                    self.leaving.push((s, None));
                }
                (None, None) => {}
            }
        }
        note(self.haul(st, motion, shown.cargo.as_ref(), dirty));
        if self.cargo.is_none() {
            self.pictures(motion);
        }
        self.mask(st);
        failed
    }

    /// Take the settings along with the pointer, without a spring. Returns how far from the middle they are now.
    pub fn move_settings(&mut self, st: &State, motion: Motion, by: (f32, f32)) -> (f32, f32) {
        let Some(s) = self.sheet.as_mut().filter(|s| matches!(s.what, What::Settings(_))) else { return by };
        let (r, by) = layout::aside(self.ctx, (s.rect.w, s.rect.h), by);
        if r != s.rect {
            let what = s.what.clone();
            let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
            let _ = s.update(&cx, &what, r, 0, None);
            self.mask(st);
        }
        by
    }

    /// The corner of this screen that a notification shows in now, if it has a card.
    pub fn card(&self, st: &State) -> Option<Corner> {
        st.card(self.m.id).filter(|_| !self.kept_off || st.cfg.alerts.over_full)
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn carried(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let (w, h) = views::widgets::PREVIEW;
        let r = rect(x - c.grip.0, y - c.grip.1, w, h);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.carried(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Result<()> {
        if cargo.is_none() && self.cargo.is_none() && self.target.is_none() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.carried(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                let shown = s.glass.show();
                self.cargo = Some(s);
                shown?;
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                let gone = s.glass.pop_out(motion.popover());
                self.leaving.push((s, None));
                self.thumbs.clear();
                self.thumbs_for.clear();
                gone?;
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            self.thumbs_at = None;
            self.thumbs_for.clear();
            let list = self.wanted_pictures();
            self.thumbs.show(&list, 9.0 * self.scale);
        }

        let k = self.scale;
        let to = cargo.and_then(|c| c.to).filter(|l| l.monitor == self.m.id).map(|l| l.seen.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
        match (to, &self.target) {
            (Some(to), t) => {
                if t.is_none() {
                    let accent = st.pal.accent;
                    let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                    for f in &f {
                        self.panels.Children()?.InsertAtBottom(&f.visual)?;
                    }
                    self.target = Some(f);
                }
                for f in self.target.iter().flatten() {
                    // It opens out of the picture.
                    if let (None, Some((_, r))) = (f.at(), &card) {
                        f.go(px(*r, k), 15.0 * k, None, motion.popover())?;
                    }
                    f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                }
            }
            (None, Some(t)) => {
                for f in t {
                    f.hide(motion.popover())?;
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// The open popover and what is between it and the edge, on the desktop.
    pub fn nest(&self) -> Option<Rect> {
        let s = self.seat(self.pop.as_ref()?.rect);
        let r = self.edge.place((self.ctx.w, self.ctx.h), Seat { off: 0.0, deep: s.far(), ..s });
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Drop the thumbnail composition device after a display or graphics reset and refresh any open preview.
    pub fn recover_thumbs(&mut self) {
        self.thumbs.recover();
        self.thumbs_for.clear();
        let list = self.wanted_pictures();
        if list.is_empty() {
            self.thumbs_at = None;
        } else {
            self.thumbs_for = list;
            self.thumbs_at = Some(Instant::now());
        }
    }
    /// After the screen was off: nothing may be left halfway.
    pub fn settle(&self) {
        for s in self.bar.iter().map(|b| &b.1).chain([&self.pop, &self.sheet, &self.menu, &self.note, &self.tip, &self.cargo].into_iter().flatten()) {
            let _ = s.glass.settle().and_then(|()| s.page.settle(self.scale));
        }
        for (_, c) in &self.carriers {
            let _ = c.settle();
        }
        for j in &self.joints {
            let _ = j.glass.settle();
        }
    }
    /// Rebuild thumbnails only when their composition device has been lost.
    pub fn check_thumbs(&mut self) {
        if !self.thumbs.healthy() {
            self.recover_thumbs();
        }
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand. They
    /// cannot travel with it: they go when it sets out, and come when it is there.
    fn pictures(&mut self, motion: Motion) {
        let list = self.wanted_pictures();
        let now = Instant::now();
        let there = self.pop.as_ref().map_or(Duration::ZERO, |s| s.glass.left(now));
        let delay = if self.sheet.is_some() { motion.content_out() / 2 } else { motion.popover().max(there) };
        match plan_thumbs(&list, self.thumbs.shows(&list), self.thumbs_at, &self.thumbs_for, now, delay) {
            ThumbPlan::Clear => {
                self.thumbs.clear();
                self.thumbs_at = None;
                self.thumbs_for.clear();
            }
            ThumbPlan::Shown => {
                self.thumbs_at = None;
                self.thumbs_for.clear();
            }
            ThumbPlan::Keep => {}
            ThumbPlan::Wait(at) => {
                if !self.thumbs.any(&list) {
                    // The windows of another app, whose panel this was a moment ago.
                    self.thumbs.clear();
                }
                self.thumbs_for = list;
                self.thumbs_at = Some(at);
            }
        }
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo].into_iter().flatten().flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k)))).collect()
    }

    /// How thick the part of a hidden bar is that waits for the pointer.
    fn strip(&self) -> i32 {
        (2.0 * self.scale).round().max(2.0) as i32
    }

    // Contents are pinned to an anchor, not scaled with the glass. Project both
    // the moving border and the fixed-size page from a single compositor sample.
    fn motion_geometry(&self, s: &Surface, now: Instant) -> (Rect, Rect) {
        let r = s.rect;
        if !self.follow_input || !matches!(s.what, What::Island(_)) || s.glass.settled(now) {
            return (r, r);
        }
        let target = s.glass.target().rect;
        let shape = s.glass.shape(now).rect;
        let k = self.scale;
        let (ax, ay) = s.glass.anchor();
        let (dx, dy) = ((shape.x - target.x) / k, (shape.y - target.y) / k);
        let (dw, dh) = ((shape.w - target.w) / k, (shape.h - target.h) / k);
        // A panel folding back into an island must not cover neighbours with
        // an oversized input region. Only follow motion along the bar.
        if self.edge.upright() {
            let h = (r.h + dh).clamp(1.0, r.h + 16.0);
            let page = r.offset(0.0, dy + dh * ay);
            (rect(r.x, page.y + (r.h - h) * ay, r.w, h), page)
        } else {
            let w = (r.w + dw).clamp(1.0, r.w + 16.0);
            let page = r.offset(dx + dw * ax, 0.0);
            (rect(page.x + (r.w - w) * ax, r.y, w, r.h), page)
        }
    }
    pub(crate) fn input_geometry(&self, s: &Surface, now: Instant) -> (Rect, Rect) {
        let (mut r, page) = self.motion_geometry(s, now);
        if !self.follow_input {
            return (r, page);
        }
        let What::Island(i) = s.what else { return (r, page) };
        let Some(j) = self.joints.iter().find(|j| j.who.contains(&i)) else { return (r, page) };
        // The two springs can be a fraction of a pixel apart. Share exactly
        // one seam during a resize, without stretching the underlying text.
        let seat = self.seat(s.rect);
        let here = self.seat(r);
        let (mut lo, mut hi) = (here.at, here.end());
        for (other, f) in &self.bar {
            if *other == i || !j.who.contains(other) {
                continue;
            }
            let adjacent = self.seat(f.rect);
            let left = (adjacent.end() - seat.at).abs() < 0.01;
            let right = (adjacent.at - seat.end()).abs() < 0.01;
            if !left && !right {
                continue;
            }
            let neighbour = self.seat(self.motion_geometry(f, now).0);
            if left && (neighbour.end() - here.at).abs() <= 8.0 {
                lo = (neighbour.end() + here.at) * 0.5;
            }
            if right && (neighbour.at - here.end()).abs() <= 8.0 {
                hi = (neighbour.at + here.end()) * 0.5;
            }
        }
        if hi > lo {
            if self.edge.upright() {
                r.y = lo;
                r.h = hi - lo
            } else {
                r.x = lo;
                r.w = hi - lo
            }
        }
        (r, page)
    }
    pub fn follow_motion(&mut self, st: &State) -> bool {
        if self.follow_input {
            self.mask(st);
        }
        self.follow_input
    }

    /// Take clicks exactly where there is glass.
    fn mask(&mut self, st: &State) {
        let now = Instant::now();
        self.follow_input = self.side == Side::Here && !st.cfg.bar.joined.is_empty() && self.bar.iter().any(|(_, s)| matches!(s.what, What::Island(_)) && !s.glass.settled(now));
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        if self.covers {
            v.push((0, 0, self.m.w, self.m.h, 0));
        }
        if self.side != Side::Here && !self.kept_off {
            // A thread at the edge brings the bar back.
            let r = strip_rect(&Monitor { x: 0, y: 0, ..self.m.clone() }, self.edge, self.strip());
            v.push(match self.edge {
                Edge::Right => (r.left, r.top + self.spared, r.right, r.bottom, 0),
                _ => (r.left, r.top, r.right - self.spared, r.bottom, 0),
            });
        }
        if self.whole(st) {
            let r = self.band_place(st, 0.0);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        let resting: Vec<Rect> = self.bar.iter().filter(|b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_))).map(|b| self.to_the_edge(st, b.0, self.input_geometry(&b.1, now).0)).collect();
        for r in resting {
            let r = px(r, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        for j in self.joints.iter().filter(|_| self.side == Side::Here) {
            let r = if self.follow_input { j.glass.shape(now).rect } else { px(j.rect, k) };
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(st, &What::Island(j.who[0]), (j.rect.w, j.rect.h)) * k) as i32));
        }
        for s in self.bar.iter().filter(|b| self.side.shows(b.0)).map(|b| &b.1).chain([&self.pop, &self.sheet, &self.note, &self.menu].into_iter().flatten()) {
            let r = px(self.input_geometry(s, now).0, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(st, &s.what, (s.rect.w, s.rect.h)) * k) as i32));
        }
        if v != self.region {
            let bounds = smooth_core::layout::input_bounds(&v, self.m.w, self.m.h);
            if bounds != self.input_bounds {
                win::place(self.input, self.m.x + bounds.0, self.m.y + bounds.1, bounds.2, bounds.3);
                self.input_bounds = bounds;
            }
            win::region(self.input, (bounds.0, bounds.1), &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar. The first and the last one
    /// have all of their corner.
    fn to_the_edge(&self, st: &State, i: Island, r: Rect) -> Rect {
        let (screen, margin) = ((self.ctx.w, self.ctx.h), st.cfg.bar.distance + 1.0);
        let (s, whole) = (self.seat(r), self.edge.turn(screen).0);
        let (mut from, mut to, mut deep) = (s.at, s.end(), s.off + s.deep / 2.0);
        if i == Island::Pill && self.edge.upright() {
            // All of its place in the column, or the pill would lie down and get up again under a pointer that is still.
            let half = views::bar::pill_slot(st, &self.gfx.shared) / 2.0;
            (from, to, deep) = (from.min(s.middle() - half), to.max(s.middle() + half), s.off.min(st.cfg.bar.distance) + views::bar::pill_h(st));
        }
        if from < margin {
            from = 0.0;
        }
        if to > whole - margin {
            to = whole;
        }
        self.edge.place(screen, Seat { at: from, len: to - from, off: 0.0, deep })
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Sheet, &mut self.sheet), (Slot::Menu, &mut self.menu), (Slot::Note, &mut self.note)] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        for s in [&mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.swapped = false;
        }
        out
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Note => self.note.as_ref(),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Note => self.note.as_mut(),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
        }?;
        Some(f(&cx, surface))
    }
    /// Where a tray icon goes that is let go at this point. `pinned`: it was taken from the bar.
    pub fn tray_drop(&self, st: &State, (x, y): (f32, f32), key: &str, pinned: bool) -> TrayDrop {
        // Open panels are not the bar, even where they lie on it.
        let panels = [&self.menu, &self.sheet, &self.pop].into_iter().flatten().chain(self.bar.iter().map(|b| &b.1).filter(|s| !matches!(s.what, What::Island(_))));
        if let Some(s) = panels.into_iter().find(|s| s.rect.contains(x, y)) {
            let over = s.page.out.spots.iter().find(|p| p.drag.is_some() && p.r.inset(-2.0, -2.0).offset(s.rect.x, s.rect.y).contains(x, y));
            return over.and_then(|p| p.drag.clone()).map_or(TrayDrop::Keep, TrayDrop::Among);
        }
        let islands = self.bar.iter().filter(|b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_))).map(|b| b.1.rect);
        let Some(all) = islands.reduce(|a, r| rect(a.x.min(r.x), a.y.min(r.y), a.right().max(r.right()) - a.x.min(r.x), a.bottom().max(r.bottom()) - a.y.min(r.y))) else { return TrayDrop::Keep };
        if !all.inset(-12.0, -12.0).contains(x, y) {
            return if pinned { TrayDrop::Out } else { TrayDrop::Keep };
        }
        let others: Vec<&String> = st.cfg.bar.tray_pins.iter().filter(|k| *k != key && st.tray.iter().any(|t| t.available() && t.pin_key == **k)).collect();
        // Without pins there is no place of their own yet, so the whole bar takes it.
        if others.is_empty() {
            return if pinned { TrayDrop::Keep } else { TrayDrop::Pin(None) };
        }
        let Some(tray) = self.surface(Slot::Bar(Island::Tray)).filter(|s| s.rect.inset(-14.0, -14.0).contains(x, y)) else { return TrayDrop::Keep };
        // The gap for the one on the pointer does not count.
        let along = |p: (f32, f32)| self.edge.turn(p).0 * if layout::mirrored(st) { -1.0 } else { 1.0 };
        let centres = tray.page.out.spots.iter().filter_map(|p| Some((p.drag.as_ref()?, along(p.r.offset(tray.rect.x, tray.rect.y).center_point())))).filter(|p| p.0 != key);
        TrayDrop::Pin(centres.filter(|p| p.1 > along((x, y))).map(|p| p.0.clone()).next())
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        self.hit_at(st, x, y, Instant::now())
    }
    fn hit_at(&self, st: &State, x: f32, y: f32, now: Instant) -> Option<(Slot, Option<Place>)> {
        let mut slots = vec![Slot::Menu, Slot::Sheet, Slot::Pop, Slot::Note];
        // An open panel covers its neighbours.
        let (open, rest): (Vec<_>, Vec<_>) = self.bar.iter().filter(|b| self.side.shows(b.0)).partition(|b| !matches!(b.1.what, What::Island(_)));
        slots.extend(open.into_iter().chain(rest).map(|b| Slot::Bar(b.0)));
        slots.into_iter().find_map(|s| {
            let f = self.surface(s)?;
            let (visible, page) = self.input_geometry(f, now);
            let below = || {
                let What::Island(i) = f.what else { return None };
                if !self.to_the_edge(st, i, visible).contains(x, y) {
                    return None;
                }
                // Out in the corner it is the button next to it that is meant.
                let ((at, _), (len, deep)) = (self.edge.turn((x - page.x, y - page.y)), self.edge.turn((page.w, page.h)));
                let inside = if self.edge.upright() { deep.min(views::bar::pill_h(st)) } else { deep } / 2.0;
                let at = if (0.0..len).contains(&at) { at } else { at.clamp(inside, (len - inside).max(inside)) };
                let r = self.edge.place((f.rect.w, f.rect.h), Seat { at, off: inside, ..Default::default() });
                Some((r.x, r.y))
            };
            // What is drawn can be another size than the page for a moment.
            let same = visible == f.rect && page == f.rect;
            let fit = |(u, v): (f32, f32)| if same { (u, v) } else { (u.clamp(0.0, (page.w - 0.01).max(0.0)), v.clamp(0.0, (page.h - 0.01).max(0.0))) };
            let local = if same { f.local(x, y) } else { visible.contains(x, y).then(|| fit((x - page.x, y - page.y))) };
            let below = || below().map(fit);
            let (lx, ly) = local.or_else(below)?;
            // Keep the actual action first. A small empty border within a joined
            // island can belong to its own nearest control, never to the next island.
            let exact = smooth_core::layout::bar_hit(local, below, |x, y| f.page.hit(x, y)).flatten();
            let place = exact.or_else(|| {
                let What::Island(i) = f.what else { return None };
                if !self.joints.iter().any(|g| g.who.contains(&i)) {
                    return None;
                }
                let axis = |v: f32, a: f32, b: f32| (a - v).max(v - b).max(0.0);
                f.page
                    .out
                    .spots
                    .iter()
                    .enumerate()
                    .filter_map(|(n, spot)| {
                        if !matches!(spot.act, Act::Toggle(_) | Act::Open(What::Menu(_))) {
                            return None;
                        }
                        let r = spot.r;
                        let distance = axis(lx, r.x, r.right()).hypot(axis(ly, r.y, r.bottom()));
                        (distance <= 8.0).then_some((n, distance))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(n, _)| Place::Chrome(n))
            });
            Some((s, place))
        })
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        let (_, page) = self.input_geometry(f, Instant::now());
        Some((f.page.spot(p)?, f.page.place(p)?.offset(page.x, page.y)))
    }
    /// Whether a list can be dragged by its edge there, and how far down the mark that is.
    pub fn edge(&self, s: Slot, x: f32, y: f32) -> Option<f32> {
        let f = self.surface(s)?;
        f.page.edge(x - f.rect.x, y - f.rect.y)
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }
    /// Where an island goes once no panel is open on the bar.
    pub fn resting_island(&self, st: &State, i: Island) -> Option<Rect> {
        let mut ctx = self.ctx;
        layout::live_islands(st, &self.gfx.shared, &mut ctx, None, Some(&mut self.widths.clone())).into_iter().find(|(k, _)| *k == i).map(|(_, r)| r)
    }

    /// The pill, or its place at the edge while it is not on the bar.
    pub fn anchor(&self, st: &State) -> Rect {
        let nothing = Seat { at: layout::alone(st, self.ctx, 0.0), off: st.cfg.bar.distance, ..Default::default() };
        self.island(Island::Pill).unwrap_or_else(|| self.edge.place((self.ctx.w, self.ctx.h), nothing))
    }

    /// The pointer is over the apps, there on the screen in units of the interface, or no longer.
    pub fn magnify(&self, at: Option<(f32, f32)>, motion: Motion) {
        if let Some(at) = at {
            self.lens_to(at);
        }
        let _ = self.lens.strength(at.is_some() as u8 as f32, motion.popover());
    }
    pub fn lens_to(&self, (x, y): (f32, f32)) {
        let r = self.island(Island::Apps).unwrap_or_default();
        let _ = self.lens.follow(self.edge.turn((x - r.x, y - r.y)).0 * self.scale);
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.bar.iter().any(|b| self.side.shows(b.0) && b.1.page.has_wave())
    }

    /// Where an island goes to be over the edge of the screen, `pull` pixels to the side. A pill that lies on an upright bar
    /// is deeper than all others.
    fn away(&self, st: &State, r: Rect, pull: f32, scale: f32) -> Away {
        let far = if self.edge.upright() { r.w.max(views::bar::pill_h(st)) + 22.0 } else { 68.0 } + st.cfg.bar.distance;
        let ((x, y), (dx, dy)) = (self.edge.inward(-far * self.scale), self.edge.turn((pull, 0.0)));
        Away { x: x + dx, y: y + dy, scale }
    }
    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let x = from.unwrap_or(self.edge.turn((self.ctx.w, self.ctx.h)).0 / 2.0);
        // The pill alone comes out from below itself.
        let far = |s: Seat| if self.alone { 0.0 } else { (s.at - x).max(x - s.end()).max(0.0) };
        // Those on one piece of glass go as one with that.
        let joint = |i: Island| self.joints.iter().find(|j| j.who.contains(&i));
        let single = self.bar.iter().filter_map(|(i, s)| Some((Some((*i, s)), joint(*i).map(|j| j.rect), s.rect, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?)));
        let under = self.joints.iter().filter_map(|j| Some((None, Some(j.rect), j.rect, &j.carrier, which(*j.who.iter().find(|i| **i != Island::Pill)?)?)));
        let list: Vec<_> = under.chain(single).collect();
        let (first, last) = list.iter().map(|l| far(self.seat(l.1.unwrap_or(l.2)))).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
        let mut longest = Duration::ZERO;
        for (island, joint, r, c, on) in list {
            let place = self.seat(joint.unwrap_or(r));
            let small = |scale: f32| if joint.is_some() { 1.0 } else { scale };
            let f = far(place);
            // Gathered under the pointer, from where they spread out.
            let pull = if self.alone { 0.0 } else { ((x - place.middle()) * 0.24).clamp(-150.0, 150.0) * self.scale };
            let near = (1.0 - f / 600.0).max(0.0);
            let _ = if on {
                let after = motion.wave(f - first);
                if let Some((_, s)) = island.filter(|i| i.0 == Island::Apps) {
                    let _ = s.page.emerge(&cx, x - self.seat(r).at, after);
                }
                // What grows from less swings further, so the place of the pointer stands out.
                c.enter(self.away(st, r, pull, small(0.66 - 0.36 * near)), motion.emerge(near), after, motion.content_out())
            } else {
                // The furthest go first, the last one is where the pointer was.
                let after = motion.wave((last - f) * 0.4);
                longest = longest.max(after);
                // Not beside something full screen, which is to have the edge at once.
                let run_up = motion.run_up(near).filter(|_| !self.alone && !self.kept_off);
                c.leave(self.away(st, r, pull * 0.6, small(0.72)), motion.sink(), after, motion.sinking(), run_up)
            };
        }
        longest + motion.sinking()
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, from: Option<f32>) {
        let was = std::mem::replace(&mut self.side, side);
        if was == side {
            return;
        }
        let _ = self.freeze(st);
        if side.shows(Island::Pill) {
            let alone = side == Side::Pill;
            self.unseen |= !was.shows(Island::Pill) && self.alone != alone;
            self.alone = alone;
        }
        let time = self.carry(st, motion, from, |i| Some(side.shows(i)).filter(|on| *on != was.shows(i)));
        if side == Side::Gone {
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            self.hide_at = Some(Instant::now() + time + Duration::from_millis(60));
            if !self.kept_off {
                self.lift_up(self.input);
            }
        } else if was == Side::Gone {
            self.wake();
        }
        self.mask(st);
    }
    fn wake(&mut self) {
        self.hide_at = None;
        self.out = false;
        win::visible(self.show, true);
        self.lift_up(self.show);
        self.lift_up(self.input);
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there.
    /// Returns whether that is news.
    pub fn keep_off(&mut self, st: &State, on: bool) -> bool {
        let news = std::mem::replace(&mut self.kept_off, on) != on;
        if news {
            self.mask(st);
        }
        news
    }
    /// Take the clicks of the whole screen, or only those on what is there. At once, and not with the next picture: what
    /// lies below must never be out of reach for longer than there is something to close.
    pub fn cover(&mut self, st: &State, on: bool) {
        if std::mem::replace(&mut self.covers, on) != on {
            if on {
                self.lift_up(self.input);
            }
            self.mask(st);
        }
    }
    /// The part of the strip that lies over the buttons of a window in the upper right corner.
    pub fn corner(&self) -> (i32, i32, i32, i32) {
        let (m, right) = (&self.m, self.m.x + self.m.w);
        match self.edge {
            Edge::Right => (right - self.strip(), m.y, right, m.y + buttons(self.edge, m.scale, m.h)),
            _ => (right - buttons(self.edge, m.scale, m.w), m.y, right, m.y + self.strip()),
        }
    }
    /// Leave that corner to the window there, so its buttons can be pointed at and clicked.
    pub fn spare(&mut self, st: &State, on: bool) {
        let w = if on { buttons(self.edge, self.m.scale, self.m.w.min(self.m.h)) } else { 0 };
        if std::mem::replace(&mut self.spared, w) != w {
            self.mask(st);
        }
    }
    /// Is this point of the desktop in a corner that was left? A bar that is out has all of its edge.
    pub fn spares(&self, (x, y): (i32, i32)) -> bool {
        self.side != Side::Here && if self.edge == Edge::Right { y < self.m.y + self.spared } else { x >= self.m.x + self.m.w - self.spared }
    }
    /// The pointer touches the edge where the bar is hidden: answer at once. `at`: where along the edge.
    pub fn touched(&mut self, motion: Motion, at: f32) {
        let time = motion.bloom();
        if time.is_zero() || self.side == Side::Here {
            return;
        }
        // With a line there the window is up anyway, and stays.
        if self.side == Side::Gone && (self.out || self.hide_at.is_some()) {
            self.wake();
            self.hide_at = Some(Instant::now() + time);
        }
        let r = self.edge.place(self.whole_screen(), Seat { at: at * self.scale, ..Default::default() });
        let _ = self.touch.at(r.x, r.y, time);
    }
    /// An island rises to meet the pointer.
    pub fn lift(&self, i: Island, up: bool, motion: Motion) {
        let Some(s) = self.surface(Slot::Bar(i)).filter(|s| i != Island::Apps && (!up || matches!(s.what, What::Island(_)))) else { return };
        let by = self.edge.inward(if up && !motion.reduced { (3.0 * self.scale).round() } else { 0.0 });
        let Some(j) = self.joints.iter().find(|j| j.who.contains(&i)) else {
            let _ = s.glass.lift(by, motion.follow());
            return;
        };
        // One piece rises as one. With the apps in it, it stays where it is, as they do.
        if j.who.contains(&Island::Apps) && up {
            return;
        }
        for g in self.bar.iter().filter(|b| j.who.contains(&b.0)).map(|b| &b.1.glass).chain([&j.glass]) {
            let _ = g.lift(by, motion.follow());
        }
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something of the stash hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, b: &Bitmap, size: (f32, f32), at: (i32, i32), lean: f32) -> Result<()> {
        let k = self.scale;
        if self.held.is_none() {
            if !self.touches(size, at) {
                return Ok(());
            }
            let (w, h) = ((size.0 * k).round(), (size.1 * k).round());
            // By its lower part, so that the place it goes to can be seen.
            let v = Held::new(&self.gfx, b, (w, h), (w / 2.0, h * 0.86), k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_ref().unwrap();
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(lean, motion.swing())
    }
    /// The button is up. What was held goes into the program below, or is gone at once.
    pub fn let_go(&mut self, motion: Motion, gently: bool) {
        let Some(v) = self.held.take() else { return };
        let time = if gently { motion.popover() } else { Duration::ZERO };
        if !time.is_zero() {
            let _ = v.leave(motion.retreat(), time);
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) -> bool {
        let Some(v) = self.shot_flight.take() else { return false };
        let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        true
    }
    /// The picture of a screenshot flies from the pointer into the pill. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        // On an upright bar it is not on the pill while that says little.
        if st.pill(self.m.id) != Pill::Shot || self.edge.upright() && !st.pill_lies(self.m.id) {
            return None;
        }
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let pill = self.surface(Slot::Bar(Island::Pill)).filter(|s| !time.is_zero() && self.side.shows(Island::Pill) && matches!(s.what, What::Island(_)))?.rect;
        let place = views::bar::shot_place(st)?;
        let to = px(if st.rtl { place.mirror(pill.w) } else { place }.offset(pill.x, pill.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        Some(time)
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, i: Island, motion: Motion) {
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.side.shows(i)) {
            let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
        }
    }
    /// For games: not even the thread at the edge stays.
    pub fn vanish(&self, gone: bool) {
        win::visible(self.input, !gone);
    }

    /// Windows may move or resize our windows while the session is locked. Then the bar is seen in one place and takes its clicks
    /// in another.
    pub fn put_back(&self) {
        let r = strip_rect(&self.m, self.edge, self.reach);
        let b = self.input_bounds;
        for (h, x, y, w, deep) in [(self.show, r.left, r.top, r.right - r.left, r.bottom - r.top), (self.input, self.m.x + b.0, self.m.y + b.1, b.2, b.3)] {
            if win::bounds(h).is_some_and(|now| now != (x, y, w, deep)) {
                win::place(h, x, y, w, deep);
            }
        }
    }
    fn span(&mut self, deep: i32) {
        if deep != self.reach {
            self.reach = deep;
            let r = strip_rect(&self.m, self.edge, deep);
            win::place(self.show, r.left, r.top, r.right - r.left, r.bottom - r.top);
        }
    }
    /// Cover no more of the screen than what is drawn needs. Whoever lets you pick a window, like the Snipping Tool,
    /// takes the topmost one under the pointer, and would find nothing but ours. Returns when to look again.
    fn fit(&mut self, now: Instant) -> Option<Instant> {
        let open = [&self.pop, &self.sheet, &self.menu, &self.note, &self.tip, &self.cargo].into_iter().any(|s| s.is_some())
            || self.bar.iter().any(|b| !matches!(b.1.what, What::Island(_)))
            || !self.leaving.is_empty()
            || !self.fading_drags.is_empty()
            || self.shot_flight.is_some()
            || self.held.is_some()
            || self.target.iter().flatten().any(|f| f.at().is_some());
        let furthest = self.bar.iter().map(|b| self.seat(b.1.rect).far()).fold(self.depth, f32::max);
        let rest = (!open).then(|| ((furthest + REACH) * self.scale).ceil() as i32);
        let full = if self.edge.upright() { self.m.w } else { self.m.h };
        let left = self.bar.iter().map(|b| b.1.glass.left(now)).chain(self.joints.iter().map(|j| j.glass.left(now))).max().unwrap_or_default();
        let h = |still| smooth_core::layout::show_height(self.reach, rest, full, still);
        let (to, then) = (h(left.is_zero()), h(true));
        self.span(to);
        (to != then).then(|| now + left)
    }

    /// What was open is gone, but the blur of the islands may still be the one from before.
    fn freshen(&self) {
        if matches!(self.style.backdrop, Backdrop::Live) {
            for g in self.bar.iter().map(|b| &b.1.glass).chain(self.joints.iter().map(|j| &j.glass)) {
                let _ = g.freshen();
            }
        }
    }
    /// Finish what was scheduled. Returns when to look again.
    pub fn tick(&mut self, st: &State, now: Instant) -> Option<Instant> {
        if !self.flows.is_empty() {
            let _ = self.stream(st, now);
        }
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        for s in self.bar.iter_mut().map(|b| &mut b.1).chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.note, &mut self.tip, &mut self.cargo].into_iter().flatten()) {
            soon(s.tick(now));
        }
        soon(self.band.as_ref().and_then(|b| b.tick(now).ok().flatten()));
        let bars = &self.bars;
        self.parted.retain(|j| {
            soon(j.glass.tick(now).ok().flatten());
            if !j.glass.leaving() {
                let _ = bars.Children().and_then(|c| c.Remove(&j.carrier.visual));
            }
            j.glass.leaving()
        });
        let mut gone = false;
        self.leaving.retain_mut(|(s, c)| {
            let t = s.tick(now);
            soon(t);
            // A surface on its way out lives until its glass is hidden.
            let keep = s.glass.leaving();
            if !keep {
                // Tips come and go all the time, and are too small for it.
                gone |= !matches!(s.what, What::Tip(_));
                let _ = match c {
                    Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                    None => self.panels.Children().and_then(|k| k.Remove(&s.glass.root)),
                };
            }
            keep
        });
        if gone {
            self.freshen();
        }
        if self.thumbs_at.is_some_and(|t| now >= t) {
            self.thumbs_at = None;
            self.thumbs_for.clear();
            let list = self.wanted_pictures();
            self.thumbs.show(&list, 9.0 * self.scale);
        }
        soon(self.thumbs_at);
        let panels = &self.panels;
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        if self.hide_at.is_some_and(|t| now >= t) {
            self.hide_at = None;
            self.out = true;
            win::visible(self.show, false);
        }
        soon(self.hide_at);
        soon(self.fit(now));
        next
    }
    pub fn raise(&self) {
        if !self.out {
            self.lift_up(self.show);
        }
        if self.side != Side::Gone || !self.kept_off {
            self.lift_up(self.input);
        }
    }
    fn lift_up(&self, h: isize) {
        if smooth_platform::wins::captures(self.capture, self.m.id) {
            win::behind(h, self.capture);
        } else if self.guest != 0 && smooth_platform::wins::exists(self.guest) {
            win::below(h, self.guest);
        } else {
            win::raise(h);
        }
    }
    /// A screenshot tool has covered a screen. Nothing has to be done when it is gone again: we are still above all others.
    pub fn go_below(&mut self, capture: isize) {
        if smooth_platform::wins::captures(capture, self.m.id) {
            self.capture = capture;
            self.raise();
        }
    }
    /// Stay below this window, or go on top again (0).
    pub fn make_way(&mut self, guest: isize) {
        if std::mem::replace(&mut self.guest, guest) != guest {
            self.raise();
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.thumbs.clear();
        self.strip = None;
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

#[derive(Debug, PartialEq)]
enum ThumbPlan {
    Clear,
    Shown,
    Keep,
    Wait(Instant),
}

/// Decide whether live window previews need a new reveal timer. Repeated refreshes while a popover
/// is still opening must keep the first deadline instead of pushing it forward indefinitely.
fn plan_thumbs(list: &[(isize, Rect)], shown: bool, pending_at: Option<Instant>, pending_for: &[(isize, Rect)], now: Instant, delay: Duration) -> ThumbPlan {
    if list.is_empty() {
        return ThumbPlan::Clear;
    }
    if shown {
        return ThumbPlan::Shown;
    }
    if pending_at.is_some() && pending_for == list {
        return ThumbPlan::Keep;
    }
    ThumbPlan::Wait(now + delay)
}

/// A place on a screen as pixels of the desktop, the short numbers Windows wants for it.
fn pixels(r: Rect, scale: f32, (x, y): (i32, i32)) -> Option<[i16; 4]> {
    let at = |from: i32, v: f32| i16::try_from(from + (v * scale).round() as i32).ok();
    Some([at(x, r.x)?, at(y, r.y)?, at(x, r.right())?, at(y, r.bottom())?])
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// A screen far away from all others, so that nobody sees anything of it. `play` gets it with something to show.
    fn far_away(edge: Edge, play: impl FnOnce(&mut Overlay, &mut State)) {
        away_scaled(edge, 1.0, play)
    }
    pub(crate) fn away_scaled(edge: Edge, k: f32, play: impl FnOnce(&mut Overlay, &mut State)) {
        let easel = crate::ui::tests::Easel::new();
        let _ = win::register();
        let mut st = crate::render::demo(true, None, None);
        st.cfg.bar.edge = edge;
        let m = Monitor { id: 0, name: String::new(), x: -31000, y: -31000, w: (1920.0 * k) as i32, h: (1080.0 * k) as i32, scale: k, primary: false };
        let mut o = Overlay::new(&easel.gfx, &st, &m, false, false).unwrap();
        play(&mut o, &mut st);
        smooth_compose::let_go();
    }
    /// What the compositor has been told is sent from inside of this.
    fn frame() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let mut m = MSG::default();
        unsafe {
            SetTimer(None, 0, 10, None);
            let _ = GetMessageW(&mut m, None, 0, 0);
            DispatchMessageW(&m);
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
    }
    #[test]
    fn steady_dynamic_group() {
        use Island::*;
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            away_scaled(Edge::Top, scale, |o, st| {
                let motion = Motion { style: smooth_motion::Style::Springy, speed: smooth_motion::Speed::Normal, reduced: false };
                st.cfg.bar.meters = smooth_core::config::Meters::Compact;
                st.cfg.bar.left.clear();
                st.cfg.bar.right.clear();
                st.stats.mem_total = 100;
                st.stats.mem_used = 53;
                st.cfg.bar.bits = false;
                o.side = Side::Here;
                for group in [vec![Network, Memory, Status, Ai, Cpu], vec![Network, Memory, Status, Disk, Ai, Gpu, Github, Cpu, ScreenTime]] {
                    st.cfg.bar.order = [vec![Apps, Pill], group.clone()].concat();
                    st.cfg.bar.joined = group[1..].to_vec();
                    let draw = |o: &mut Overlay, st: &mut State, down, reduce| {
                        st.stats.up = 2048.0;
                        st.stats.down = down;
                        o.refresh(st, Motion { reduced: reduce, ..motion }, &Shown::default(), views::topic::ALL).unwrap();
                    };
                    draw(o, st, 43008.0, true);
                    let short = o.island(Network).unwrap();
                    let start = Instant::now();
                    draw(o, st, 93100000.0, false);
                    let long = o.island(Network).unwrap();
                    assert!(long.w > short.w && o.follow_input);
                    let seam = short.right() + 2.0;
                    assert_eq!(o.hit_at(st, seam, short.cy(), start).unwrap().0, Slot::Bar(Memory));
                    let refreshed = Instant::now();
                    for frame in 0..25 {
                        let now = refreshed + Duration::from_millis(10 * frame);
                        for &i in &group {
                            let f = o.surface(Slot::Bar(i)).unwrap();
                            let (r, page) = o.input_geometry(f, now);
                            for (k, b) in f.page.out.spots.iter().enumerate() {
                                let (x, y) = b.r.offset(page.x, page.y).center_point();
                                assert_eq!(o.hit_at(st, x, y, now), Some((Slot::Bar(i), Some(Place::Chrome(k)))), "{i:?} {scale}");
                            }
                            if i == Network || i == Memory {
                                for n in -3..=3 {
                                    let hit = o.hit_at(st, r.right() + (n as f32 + 0.5) / scale, r.cy(), now);
                                    assert!(matches!(hit, Some((_, Some(_)))), "{i:?} seam {n} {scale} {hit:?}");
                                }
                            }
                        }
                    }
                    // Without a pointer move the seam has now passed this pixel.
                    assert_eq!(o.hit_at(st, seam, short.cy(), refreshed + Duration::from_secs(1)).unwrap().0, Slot::Bar(Network));
                    draw(o, st, 43008.0, true);
                    assert_eq!(o.island(Network).unwrap(), long);
                    assert!(o.widths.deadline().is_some());
                    draw(o, st, 93100000.0, true);
                    assert!(o.widths.deadline().is_none());
                    st.cfg.bar.joined.clear();
                    draw(o, st, 43008.0, true);
                    assert!(o.widths.deadline().is_none());
                }
            });
        }
    }
    #[test]
    fn spacing_mouse_targets_follow_content() {
        use Island::*;
        let motion = Motion { style: smooth_motion::Style::Springy, speed: smooth_motion::Speed::Normal, reduced: true };
        for edge in [Edge::Top, Edge::Left] {
            far_away(edge, |o, st| {
                st.cfg.bar.meters = smooth_core::config::Meters::Compact;
                st.cfg.bar.left.clear();
                st.cfg.bar.right.clear();
                o.side = Side::Here;
                for group in [vec![Network, Memory, Status], vec![Disk, Cpu, Network, Memory], vec![Status, Memory, Network], vec![Weather, Sound, Connection, Clock], vec![Gpu, Ai, Cpu]] {
                    st.cfg.bar.order = [vec![Apps, Pill], group.clone()].concat();
                    for joined in [false, true, false, true] {
                        st.cfg.bar.joined = if joined { group[1..].to_vec() } else { vec![] };
                        for (v, up) in [(53, 2048.0), (100, 1234567890.0), (7, 0.0)] {
                            st.stats.mem_total = 100;
                            st.stats.mem_used = v;
                            st.stats.up = up;
                            o.refresh(st, motion, &Shown::default(), views::topic::ALL).unwrap();
                            for &kind in &group {
                                let slot = Slot::Bar(kind);
                                let surface = o.surface(slot).unwrap();
                                let r = surface.rect;
                                for (index, spot) in surface.page.out.spots.iter().enumerate() {
                                    let (x, y) = spot.r.offset(r.x, r.y).center_point();
                                    let hit = o.hit(st, x, y);
                                    assert_eq!(hit, Some((slot, Some(Place::Chrome(index)))), "{kind:?} {edge:?} {}", spot.label);
                                    assert!(!matches!(spot.act, Act::None));
                                }
                                if !joined {
                                    continue;
                                }
                                let len = edge.turn((r.w, r.h)).0;
                                for j in 0..len as usize {
                                    let (x, y) = if edge.upright() { (r.cx(), r.y + j as f32 + 0.5) } else { (r.x + j as f32 + 0.5, r.cy()) };
                                    let (owner, where_at) = o.hit(st, x, y).expect("no owner");
                                    assert_eq!(owner, slot, "{kind:?} {edge:?} {j}");
                                    let (spot, _) = o.spot(owner, where_at.unwrap_or_else(|| panic!("no action {kind:?} {edge:?} {j} / {len}"))).unwrap();
                                    if matches!(kind, Network | Memory | Disk | Cpu | Gpu | Ai) {
                                        assert!(matches!(spot.act,Act::Toggle(What::Widget(k)) if k==kind));
                                        assert!(matches!(spot.alt, Act::Open(What::Menu(_))));
                                    }
                                }
                            }
                        }
                    }
                }
            });
        }
    }
    #[test]
    fn glass_flows_together_and_comes_apart() {
        let motion = Motion { style: smooth_motion::Style::Springy, speed: smooth_motion::Speed::Normal, reduced: false };
        for edge in [Edge::Top, Edge::Left] {
            far_away(edge, |o, st| {
                use Island::*;
                st.cfg.bar.join(Memory, Cpu, true);
                let mut shown = Shown::default();
                let mut show = |o: &mut Overlay, st: &State, held: Option<(Island, f32)>| {
                    shown.held = held.map(|(i, at)| Moving { monitor: 0, who: vec![i], at });
                    o.refresh(st, motion, &shown, views::topic::ALL).unwrap();
                    let start = Instant::now();
                    while start.elapsed() < Duration::from_millis(40) {
                        o.tick(st, Instant::now());
                        frame();
                    }
                };
                let settle = |o: &mut Overlay, st: &State| {
                    let start = Instant::now();
                    while o.flowing() {
                        o.tick(st, Instant::now());
                        frame();
                        assert!(start.elapsed() < Duration::from_secs(4), "it never comes to rest");
                    }
                };
                let dress = |o: &Overlay, i: Island| o.surface(Slot::Bar(i)).unwrap().glass.is_bare();
                show(o, st, None);
                assert!(o.flows.is_empty() && dress(o, Memory) && dress(o, Cpu) && !dress(o, Status));
                // Out over the end, on a neck.
                let at = o.seat(o.island(Memory).unwrap()).middle();
                show(o, st, Some((Memory, at + 6.0)));
                show(o, st, Some((Memory, at + 14.0)));
                show(o, st, Some((Memory, at + 26.0)));
                // Held still, nothing is drawn any more, and it stays as it is.
                settle(o, st);
                assert!(matches!(&o.flows[..], [Flow { what: Flows::With { open: true, .. }, .. }]) && !dress(o, Memory) && dress(o, Cpu));
                st.cfg.bar.part(&[Memory], true);
                show(o, st, Some((Memory, at + 32.0)));
                assert!(o.flows.len() == 2 && o.flowing() && o.joints.is_empty());
                show(o, st, Some((Memory, at + 32.0)));
                settle(o, st);
                // What it came off has swung back, and it touches the next one by now.
                assert!(matches!(&o.flows[..], [Flow { what: Flows::With { one: false, .. }, .. }]) && !dress(o, Cpu) && dress(o, Status));
                let place = o.seat(o.island(Status).unwrap()).at - 8.0 - o.seat(o.island(Memory).unwrap()).len / 2.0;
                show(o, st, Some((Memory, place)));
                settle(o, st);
                assert!(o.flows.is_empty() && !dress(o, Memory) && !dress(o, Cpu) && !dress(o, Status));
                // Into the next one, and let go there.
                let to = o.seat(o.island(Status).unwrap());
                let len = o.seat(o.island(Memory).unwrap()).len;
                // It clings to it as soon as they touch, and comes off again if it is taken away.
                show(o, st, Some((Memory, to.at - len / 2.0 - 2.0)));
                assert!(o.flows.is_empty());
                show(o, st, Some((Memory, to.at - len / 2.0 + 3.0)));
                assert!(matches!(&o.flows[..], [Flow { what: Flows::With { open: true, one: false, .. }, .. }]) && dress(o, Status) && !dress(o, Memory));
                show(o, st, Some((Memory, to.at - len / 2.0 - 4.0)));
                assert_eq!(o.flows.len(), 1);
                show(o, st, Some((Memory, to.at - len / 2.0 - 8.0)));
                assert!(matches!(&o.flows[..], [Flow { what: Flows::Drop { .. }, .. }, Flow { what: Flows::Drop { .. }, .. }]));
                settle(o, st);
                // Let go while they touch, but beside it.
                show(o, st, Some((Memory, to.at - len / 2.0 + 10.0)));
                show(o, st, None);
                assert!(!dress(o, Memory) || !o.flows.is_empty());
                settle(o, st);
                assert!(o.flows.is_empty() && o.joints.is_empty() && !dress(o, Memory) && !dress(o, Status));
                let to = o.seat(o.island(Status).unwrap());
                show(o, st, Some((Memory, to.at - len / 2.0 + 20.0)));
                st.cfg.bar.join(Memory, Status, false);
                show(o, st, Some((Memory, to.at - len / 2.0 + 34.0)));
                assert!(o.flows.len() == 1 && dress(o, Status) && !dress(o, Memory));
                show(o, st, None);
                settle(o, st);
                show(o, st, None);
                assert!(o.flows.is_empty() && o.joints.len() == 1 && dress(o, Memory) && dress(o, Status) && !dress(o, Cpu));
                // Hidden in the middle of it, nothing is left over.
                show(o, st, Some((Memory, to.at - 40.0)));
                assert!(!o.flows.is_empty());
                o.step_aside(st, motion, Side::Gone, None);
                assert!(o.flows.is_empty());
            });
        }
    }
    #[test]
    fn an_icon_has_a_place_on_the_desktop() {
        let icon = rect(300.0, 20.0, 24.0, 24.0);
        assert_eq!(pixels(icon, 1.25, (-1920, 120)), Some([-1545, 145, -1515, 175]));
        assert_eq!(pixels(icon, 1.5, (0, -1080)), Some([450, -1050, 486, -1014]));
        assert_eq!(pixels(icon, 1.0, (32700, 0)), None, "never at the other end of the desktop");
    }
    #[test]
    fn a_lost_strip_is_asked_for_a_few_times_only() {
        let mut tries = 0;
        assert!(!ask_again(&mut tries, false));
        let asked = (0..600).filter(|_| ask_again(&mut tries, true)).count();
        assert_eq!(asked, STRIP_TRIES as usize);
        // It is back, so the next loss is a new one.
        assert!(!ask_again(&mut tries, false));
        assert!(ask_again(&mut tries, true));
    }
    #[test]
    fn the_buttons_of_a_window_follow_the_scaling_of_its_screen() {
        assert_eq!([1.0, 1.25, 1.5, 2.0].map(|k| buttons(Edge::Top, k, 3840)), [138, 173, 207, 276]);
        assert_eq!(buttons(Edge::Top, 2.0, 200), 200);
        assert_eq!(buttons(Edge::Right, 1.5, 2160), 72, "an upright bar only leaves their height");
    }
    #[test]
    fn refreshes_do_not_starve_pending_window_previews() {
        let t0 = Instant::now();
        let delay = Duration::from_millis(180);
        let a = [(1, rect(10.0, 20.0, 160.0, 90.0))];
        let b = [(2, rect(10.0, 20.0, 160.0, 90.0))];

        assert_eq!(plan_thumbs(&a, false, None, &[], t0, delay), ThumbPlan::Wait(t0 + delay));
        // Another refresh arrives before the reveal deadline: keep the original deadline.
        assert_eq!(plan_thumbs(&a, false, Some(t0 + delay), &a, t0 + Duration::from_millis(80), delay), ThumbPlan::Keep);
        // Once shown on a healthy device, no extra timer is armed.
        assert_eq!(plan_thumbs(&a, true, None, &[], t0 + delay, delay), ThumbPlan::Shown);
        // Switching to another app reschedules for the new target.
        assert_eq!(plan_thumbs(&b, false, Some(t0 + delay), &a, t0 + Duration::from_millis(100), delay), ThumbPlan::Wait(t0 + Duration::from_millis(100) + delay));
        // If the preview device is lost (`shown == false`), a refresh schedules recovery immediately.
        assert_eq!(plan_thumbs(&a, false, None, &[], t0 + Duration::from_secs(5), delay), ThumbPlan::Wait(t0 + Duration::from_secs(5) + delay));
        assert_eq!(plan_thumbs(&[], false, Some(t0 + delay), &a, t0, delay), ThumbPlan::Clear);
    }
    #[test]
    fn floating_panels_leave_their_islands_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for floating in [false, true, false] {
            st.cfg.bar.floating_panels = floating;
            for what in [What::Start, What::Home, What::Player, What::Clips, What::Code, What::Shot, What::Update] {
                assert_eq!(grows_from(&st, &what), (!floating).then_some(Island::Pill));
            }
            for what in [What::Quick(Quick::Main), What::Weather] {
                assert_eq!(grows_from(&st, &what), (!floating).then_some(Island::Status));
            }
            for i in [Island::Memory, Island::Cpu, Island::Gpu, Island::Disk, Island::Network, Island::Ai, Island::Github, Island::ScreenTime, Island::Wallpaper] {
                assert_eq!(grows_from(&st, &What::Widget(i)), (!floating).then_some(i), "{i:?}");
            }
            assert_eq!(grows_from(&st, &What::Widget(Island::Apps)), None);
            assert_eq!(grows_from(&st, &What::Windows("app".into())), None);
        }
        // An upright bar is too narrow to grow into a panel.
        for edge in [Edge::Left, Edge::Right] {
            st.cfg.bar.edge = edge;
            assert_eq!([What::Home, What::Quick(Quick::Main), What::Widget(Island::Cpu)].map(|w| grows_from(&st, &w)), [None; 3]);
        }
    }
    #[test]
    fn a_floating_home_panel_lies_in_the_middle_of_the_screen() {
        let sh = Gfx::fonts().unwrap();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.floating_panels = true;
        let ctx = Ctx { offsets: Default::default(), apps: 4, monitor: 0, w: 1920.0, h: 1080.0 };
        let from = rect(200.0, 1040.0, 120.0, 40.0);
        let r = place_of(&st, &sh, ctx, &Panel { what: What::Home, monitor: 0, from }, None);
        assert!((r.x + r.w / 2.0 - ctx.w / 2.0).abs() <= 1.0, "{r:?}");
    }
    #[test]
    fn a_pill_never_lies_on_what_is_open_beside_an_upright_bar() {
        let sh = Gfx::fonts().unwrap();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        for (edge, w, h) in [(Edge::Left, 1920.0, 1080.0), (Edge::Right, 1920.0, 1080.0), (Edge::Left, 1366.0, 768.0), (Edge::Right, 1080.0, 1920.0)] {
            let mut st = State::new(Default::default(), look);
            let mut ctx = Ctx { offsets: Default::default(), apps: 0, monitor: 0, w, h };
            st.cfg.bar.edge = edge;
            st.volume_until = Some(Instant::now() + Duration::from_secs(60));
            let place = |all: &[(Island, Rect)], i: Island| all.iter().find(|p| p.0 == i).map(|p| p.1).unwrap();
            let free = arrange(&st, &sh, &mut ctx, None, None);
            assert!(st.pill_lies(0) && place(&free, Island::Pill).w > views::bar::pill_h(&st), "it has room");
            for (what, i) in [(What::Home, Island::Pill), (What::Start, Island::Pill), (What::Quick(Quick::Main), Island::Status), (What::Weather, Island::Status)] {
                let open = Panel { what, monitor: 0, from: place(&free, i) };
                let now = arrange(&st, &sh, &mut ctx, Some(&open), None);
                let (a, b) = (place_of(&st, &sh, ctx, &Panel { from: layout::anchored(&st, &open.what, open.from, &now), ..open.clone() }, None), place(&now, Island::Pill));
                assert!(a.x >= b.right() || b.x >= a.right() || a.y >= b.bottom() || b.y >= a.bottom(), "{edge:?} {w}x{h} {:?}: {a:?} {b:?}", open.what);
                // The others do not care what it says.
                assert!(now.iter().zip(&free).all(|(n, f)| n.0 == Island::Pill || n == f));
            }
            // It says everything again when that is closed.
            assert_eq!(arrange(&st, &sh, &mut ctx, None, None), free);
        }
    }
    #[test]
    fn start_opens_where_it_is_told_to() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for (floating, edge) in [(false, Edge::Bottom), (true, Edge::Bottom), (true, Edge::Left)] {
            (st.cfg.bar.floating_panels, st.cfg.bar.edge) = (floating && !edge.upright(), edge);
            for at in [StartAt::Pill, StartAt::Middle, StartAt::Button] {
                st.cfg.search.start_at = at;
                assert_eq!(floats(&st, &What::Start), floating || at != StartAt::Pill);
                assert_eq!(floats(&st, &What::Home), floating, "the others do not care");
            }
        }
    }
    #[test]
    fn centered_start_resize_keeps_its_top_center_anchored() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let grow = (0.0, 1.0);
        st.cfg.search.start_at = StartAt::Middle;
        let anchor = popover_anchor(&st, &What::Start, grow);
        assert_eq!(anchor, (0.5, 0.0));
        assert_eq!(popover_anchor(&st, &What::Home, grow), grow, "other panels keep their anchor");

        let (small, large) = (rect(100.0, 60.0, 640.0, 400.0), rect(20.0, 60.0, 800.0, 560.0));
        let point = |r: Rect| (r.x + r.w * anchor.0, r.y + r.h * anchor.1);
        assert_eq!(point(small), point(large), "resizing preserves the top-center anchor point");
        assert_ne!(small.h, large.h);

        st.cfg.search.start_at = StartAt::Button;
        assert_eq!(popover_anchor(&st, &What::Start, grow), grow, "Start elsewhere keeps its anchor");
    }
    #[test]
    fn the_hidden_line_is_always_centred_along_its_edge() {
        for screen in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (1281.0, 721.0)] {
            for edge in Edge::ALL.iter().copied() {
                let (r, thick) = hidden_line(edge, screen);
                let seat = edge.seat(screen, r);
                assert_eq!((seat.len, seat.off, seat.deep, thick), (120.0, 3.0, 3.0, 3.0), "{edge:?} on {screen:?}");
                let whole = edge.turn(screen).0;
                assert!((seat.middle() - whole / 2.0).abs() <= 0.5, "{edge:?} on {screen:?}: {seat:?}");
            }
        }
    }
    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { news: true, middle: true, ..away }), Side::Pill);
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Panel);
        assert!(Side::Pill.shows(Island::Pill) && !Side::Pill.shows(Island::Apps));
    }
}
