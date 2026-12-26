//! One screen: its two windows, the islands and whatever is open above them.
use crate::clips::Flight;
use crate::layout;
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::{Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Shape, Thumbs};
use smooth_core::color::Palette;
use smooth_core::config::{Edge, Island, Skin};
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform::taskbar::Strip;
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
}
impl Panel {
    /// Which island it grows out of, if it does.
    pub fn root(&self, st: &State) -> Option<Island> {
        grows_from(st, &self.what)
    }
    /// The bar it belongs to.
    pub fn edge(&self, st: &State, ctx: Ctx) -> Edge {
        panel_owner(&self.what).and_then(|i| st.cfg.bar.edge_of(i)).unwrap_or(layout::side_of(ctx, self.from))
    }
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
    if st.cfg.bar.floating_panels {
        None
    } else {
        panel_owner(w)
    }
}

/// The island that normally expands, even when the panel is set to float.
pub fn panel_owner(w: &What) -> Option<Island> {
    match w {
        What::Home | What::Code | What::Clips | What::Shot | What::Update => Some(Island::Pill),
        What::Day => Some(Island::Clock),
        What::Quick(_) => Some(Island::Quick),
        _ => None,
    }
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Welcome(_) | What::Switcher | What::Arrange)
}

/// How much of a bar a screen shows.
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

/// An island that hangs on the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lifted {
    pub island: Island,
    pub monitor: isize,
    /// The middle of it.
    pub at: (f32, f32),
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    pub held: Option<Lifted>,
    pub cargo: Option<Cargo>,
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    Sheet,
    Pop,
    Bar(Island),
}

pub struct Overlay {
    pub m: Monitor,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    pub input: isize,
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    /// The islands, and what opens above them.
    bars: ContainerVisual,
    panels: ContainerVisual,
    touch: Touch,
    style: GlassStyle,
    /// That of the top bar, which may be made of something else.
    top: GlassStyle,
    low: GlassStyle,
    /// This is no screen but the window of the settings, open at that page.
    pub desk: Option<Page>,
    /// What is behind everything there.
    ground: Option<SpriteVisual>,
    wall: Option<Layer>,
    lens: Lens,
    thumbs: Thumbs,
    thumbs_at: Option<Instant>,
    /// What keeps windows off the dock and off the top bar.
    strips: [Option<Strip>; 2],
    pub bar: Vec<(Island, Surface)>,
    /// Those of them that are in the dock.
    dock: Vec<Island>,
    /// The glass under the islands at the top, where that is one piece, and its place.
    slab: Option<(Glass, Carrier)>,
    base: Option<layout::Base>,
    /// The islands lie above the panels, for one of them is being carried around.
    over: bool,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    pop: Option<Surface>,
    /// The bar that one belongs to.
    pop_edge: Edge,
    sheet: Option<Surface>,
    menu: Option<Surface>,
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
    /// How much there is of the dock and of the top bar.
    sides: [Side; 2],
    /// The pill is out without the others, so it takes the middle of the screen.
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    hide_at: Option<Instant>,
}

impl Overlay {
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        let o = Self::inside(gfx, st, m, show, input).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })?;
        win::visible(show, true);
        win::visible(input, true);
        Ok(o)
    }
    /// The window of the settings, used like a screen of its own that has nothing but them.
    pub fn window(gfx: &Rc<Gfx>, st: &State, win: isize, page: Page) -> Result<Overlay> {
        let m = win::inside(win).ok_or_else(Error::from_thread)?;
        let mut o = Self::inside(gfx, st, &m, win, win).inspect_err(|_| win::destroy(win))?;
        // As large as the window at any moment, also while that is being resized.
        let all = Vector2 { X: 1.0, Y: 1.0 };
        let v = gfx.compositor.CreateSpriteVisual()?;
        o.root.SetRelativeSizeAdjustment(all)?;
        v.SetRelativeSizeAdjustment(all)?;
        o.root.Children()?.InsertAtBottom(&v)?;
        (o.ground, o.desk) = (Some(v), Some(page));
        Ok(o)
    }
    /// It was moved or resized, or everything has another size now.
    pub fn place(&mut self, st: &State) {
        let Some(m) = win::inside(self.input) else { return };
        let scale = m.scale * st.cfg.general.size.factor();
        if scale != self.scale {
            if let Some(s) = self.sheet.take() {
                let _ = self.panels.Children().and_then(|c| c.Remove(&s.glass.root));
            }
        }
        self.scale = scale;
        self.ctx = Ctx { apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale };
        self.m = m;
    }
    /// The colours in that window: one ground, without glass.
    fn plain(st: &State) -> Palette {
        let p = st.pal;
        let ground = p.solid.mix(p.tint.0.alpha(1.0), p.tint.0.a);
        Palette { tint: (ground, ground), solid: ground, rim: ground.alpha(0.0), ..p }
    }
    fn fill(&mut self, st: &State, motion: Motion, page: Page, dirty: u32) -> Result<()> {
        let (what, size) = (What::Settings(page), (self.m.w as f32, self.m.h as f32));
        let r = rect(0.0, 0.0, self.ctx.w, self.ctx.h);
        let cx = Cx { gfx: &self.gfx, st, pal: Self::plain(st), motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        match &mut self.sheet {
            Some(s) => {
                s.glass.resize_overlay(size.0, size.1)?;
                s.update(&cx, &what, r, dirty, None)
            }
            None => {
                let s = Surface::new(&cx, &self.style, size, &what, r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                s.glass.show()?;
                self.sheet = Some(s);
                Ok(())
            }
        }
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, show: isize, input: isize) -> Result<Overlay> {
        let scale = m.scale * st.cfg.general.size.factor();
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let (bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let glow = st.pal.accent;
        let touch = Touch::new(gfx, (620.0 * scale, 150.0 * scale), glow.alpha(0.55))?;
        root.Children()?.InsertAtTop(&touch.visual)?;
        root.Children()?.InsertAtTop(&bars)?;
        root.Children()?.InsertAtTop(&panels)?;
        let style = GlassStyle::new(gfx, Backdrop::Solid, scale, Self::shadow(st))?;
        Ok(Overlay {
            ctx: Ctx { apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            show,
            input,
            gfx: gfx.clone(),
            _target: target,
            root,
            bars,
            panels,
            touch,
            top: Self::dress(st, &style, Edge::Top),
            low: Self::dress(st, &style, Edge::Bottom),
            style,
            desk: None,
            ground: None,
            wall: None,
            lens: Lens::new(gfx)?,
            thumbs: Thumbs::new(show),
            thumbs_at: None,
            strips: [None, None],
            bar: vec![],
            dock: st.cfg.bar.dock.clone(),
            slab: None,
            base: None,
            over: false,
            carriers: vec![],
            pop: None,
            pop_edge: Edge::Bottom,
            sheet: None,
            menu: None,
            tip: None,
            cargo: None,
            target: None,
            leaving: vec![],
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            sides: [Side::Here; 2],
            alone: false,
            unseen: false,
            kept_off: false,
            hide_at: None,
        })
    }
    /// What a bar is made of, where everything else is made of `s`.
    fn dress(st: &State, s: &GlassStyle, e: Edge) -> GlassStyle {
        let b = &st.cfg.bar;
        let (skin, shade) = if e == Edge::Top { (b.top_skin, b.top_shadow) } else { (Skin::Glass, true) };
        let backdrop = match skin {
            Skin::Clear => Backdrop::None,
            // Without glass there is only the screen itself to be seen through it.
            _ if b.clear(e) > 0.0 && matches!(s.backdrop, Backdrop::Solid) => Backdrop::None,
            Skin::Glass => s.backdrop.clone(),
            _ if b.clear(e) > 0.0 => s.backdrop.clone(),
            _ => Backdrop::Solid,
        };
        // It would show through.
        let shade = shade && !matches!(backdrop, Backdrop::None);
        GlassStyle { backdrop, shade, ..s.clone() }
    }
    /// The colours and the glass of something on a bar.
    fn worn<'a>(st: &State, style: &'a GlassStyle, [top, low]: [&'a GlassStyle; 2], e: Edge, w: &What) -> (Palette, &'a GlassStyle) {
        let own = match e {
            Edge::Top if st.bare(w) || st.cfg.bar.top_skin != Skin::Clear => top,
            Edge::Bottom if st.bare(w) => low,
            _ => style,
        };
        (st.wears(e, w), own)
    }
    fn shadow(st: &State) -> f32 {
        if st.pal.dark {
            1.0
        } else {
            0.55
        }
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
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
        self.style = GlassStyle::new(&self.gfx, backdrop, self.scale, Self::shadow(st))?;
        self.top = Self::dress(st, &self.style, Edge::Top);
        self.low = Self::dress(st, &self.style, Edge::Bottom);
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        if let Some(v) = &self.ground {
            let pal = Self::plain(st);
            (self.style.backdrop, self.style.shade) = (Backdrop::Solid, false);
            v.SetBrush(&self.gfx.compositor.CreateColorBrushWithColor(smooth_compose::glass::ui_color(pal.solid))?)?;
            win::dye(self.input, pal.dark, pal.solid);
            return match &mut self.sheet {
                Some(s) => s.redo(&Cx { pal, ..cx }, &self.style),
                None => Ok(()),
            };
        }
        for (i, s) in &mut self.bar {
            let e = if self.dock.contains(i) { Edge::Bottom } else { Edge::Top };
            let (pal, style) = Self::worn(st, &self.style, [&self.top, &self.low], e, &s.what);
            s.redo(&Cx { pal, ..cx }, style)?;
        }
        if let Some(s) = &mut self.pop {
            s.redo(&Cx { pal: st.wears(self.pop_edge, &s.what), ..cx }, &self.style)?;
        }
        for s in [&mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.redo(&cx, &self.style)?;
        }
        if let Some((g, _)) = &self.slab {
            g.style(&self.top, &st.wears(Edge::Top, &What::Island(Island::Clock)))?;
        }
        self.target = None;
        Ok(())
    }

    /// Bring the glass under the top bar in line with the settings.
    fn lay(&mut self, st: &State, motion: Motion, first: bool) -> Result<()> {
        self.base = layout::base(st, &self.gfx.shared, self.ctx);
        let Some(b) = self.base else {
            return match &self.slab {
                Some((g, _)) if g.visible() => g.pop_out(motion.popover()),
                _ => Ok(()),
            };
        };
        let shape = Shape { rect: px(b.glass, self.scale), radius: b.radius * self.scale };
        let here = self.side(Edge::Top) == Side::Here;
        if self.slab.is_none() {
            let g = Glass::new(&self.gfx, (self.m.w as f32, self.m.h as f32))?;
            g.style(&self.top, &st.wears(Edge::Top, &What::Island(Island::Clock)))?;
            g.set_anchor(0.5, 0.0)?;
            let c = Carrier::new(&self.gfx, &g)?;
            self.bars.Children()?.InsertAtBottom(&c.visual)?;
            if !here {
                c.stow()?;
            }
            self.slab = Some((g, c));
        }
        let (g, _) = self.slab.as_ref().unwrap();
        if g.visible() {
            return g.move_to(shape, motion.retreat());
        }
        g.move_to(shape, None)?;
        if first || !here {
            g.show()
        } else {
            g.pop_in((shape.rect.cx(), shape.rect.y), motion.popover())
        }
    }
    /// Whether a point is on that glass.
    pub fn on_base(&self, x: f32, y: f32) -> bool {
        self.side(Edge::Top) == Side::Here && self.base.is_some_and(|b| b.seen.contains(x, y))
    }

    /// How much of a bar is on this screen.
    pub fn side(&self, e: Edge) -> Side {
        self.sides[e as usize]
    }
    /// The bar an island is on.
    fn edge(&self, i: Island) -> Edge {
        if self.dock.contains(&i) {
            Edge::Bottom
        } else {
            Edge::Top
        }
    }
    /// Whether an island can be seen.
    pub fn shows(&self, i: Island) -> bool {
        self.side(self.edge(i)).shows(i)
    }
    fn gone(&self) -> bool {
        self.sides == [Side::Gone; 2]
    }

    /// Keep maximised windows off the bars.
    pub fn reserve(&mut self, st: &State, on: bool) {
        if self.desk.is_some() {
            return;
        }
        // Windows knows one strip for each window, and we happen to have two of them.
        for (e, h) in [(Edge::Bottom, self.show), (Edge::Top, self.input)] {
            let strip = &mut self.strips[e as usize];
            if on && st.cfg.bar.reserves(e) {
                let height = (layout::strip(st, e) * self.scale).round() as i32;
                strip.get_or_insert_with(|| Strip::new(h, win::STRIP)).set(&self.m, e == Edge::Top, height);
            } else {
                *strip = None;
            }
        }
    }
    /// The part of the monitor a bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State, e: Edge) -> (i32, i32, i32, i32) {
        let (m, h) = (&self.m, (layout::strip(st, e) * self.scale).round() as i32);
        match e {
            Edge::Bottom => (m.x, m.y + m.h - h, m.x + m.w, m.y + m.h),
            Edge::Top => (m.x, m.y, m.x + m.w, m.y + h),
        }
    }
    pub fn forget_strips(&mut self) {
        self.strips = [None, None];
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        if let Some(page) = self.desk {
            return self.fill(st, motion, page, dirty);
        }
        let sh = self.gfx.shared.clone();
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        let (panel, menu, tip) = (mine(&shown.panel), mine(&shown.menu), mine(&shown.picker).or_else(|| mine(&shown.tip)));
        let root = panel.as_ref().and_then(|p| p.root(st));
        let grown = panel.as_ref().and_then(|p| Some((root?, views::size(st, &sh, self.ctx, &p.what))));
        let mut places = layout::islands(st, &sh, &mut self.ctx, grown);
        let seen: Vec<Island> = self.bar.iter().map(|b| b.0).filter(|i| self.shows(*i)).collect();
        self.dock.clone_from(&st.cfg.bar.dock);
        // Adding a pin changes the width of the whole dock. Keep the switches under the pointer.
        if matches!(panel.as_ref().map(|p| &p.what), Some(What::Quick(Quick::Tray))) && self.edge(Island::Quick) == Edge::Bottom {
            let old = self.surface(Slot::Bar(Island::Quick)).filter(|s| s.what == What::Quick(Quick::Tray));
            if let (Some(old), Some((_, new))) = (old, places.iter().find(|p| p.0 == Island::Quick)) {
                let dx = old.rect.x - new.x;
                places.retain_mut(|(i, r)| {
                    if self.edge(*i) == Edge::Top {
                        return true;
                    }
                    r.x += dx;
                    *i == Island::Quick || (r.x >= layout::MARGIN && r.right() <= self.ctx.w - layout::MARGIN)
                });
            }
        }
        if self.alone {
            if let Some(p) = places.iter_mut().find(|p| p.0 == Island::Pill) {
                p.1.x = ((self.ctx.w - p.1.w) / 2.0).round();
            }
        }
        let held = shown.held.filter(|h| h.monitor == self.m.id);
        if let Some(h) = held {
            let (w, tall) = views::size(st, &sh, self.ctx, &What::Island(h.island));
            let r = rect(h.at.0 - w / 2.0, h.at.1 - tall / 2.0, w, tall);
            match places.iter_mut().find(|p| p.0 == h.island) {
                Some(p) => p.1 = r,
                // On neither of the bars, unless it is let go over one.
                None => places.push((h.island, r)),
            }
        }
        if held.is_some() != self.over {
            self.over = held.is_some();
            let kids = self.root.Children()?;
            kids.Remove(&self.bars)?;
            if self.over {
                kids.InsertAbove(&self.bars, &self.panels)?;
            } else {
                kids.InsertBelow(&self.bars, &self.panels)?;
            }
        }
        // The point that stays while glass grows.
        let ground = |e: Edge| if e == Edge::Bottom { (0.5, 1.0) } else { (0.5, 0.0) };
        self.lay(st, motion, self.bar.is_empty())?;
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        let unseen = std::mem::take(&mut self.unseen);

        let mut old = std::mem::take(&mut self.bar);
        let known: Vec<Island> = old.iter().map(|b| b.0).collect();
        for (i, r) in &places {
            let what = panel.as_ref().filter(|_| root == Some(*i)).map_or(What::Island(*i), |p| p.what.clone());
            let anchor = ground(self.edge(*i));
            let (pal, style) = Self::worn(st, &self.style, [&self.top, &self.low], self.edge(*i), &what);
            let cx = Cx { pal, ..cx };
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = held.is_some_and(|h| h.island == *i);
                    s.glass.set_anchor(anchor.0, anchor.1)?;
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    // Growing swings a little, going back does not.
                    let spring = match panel {
                        _ if held || unseen => None,
                        None if r.w <= s.rect.w && r.h <= s.rect.h => motion.retreat(),
                        _ => motion.panel(),
                    };
                    let other = s.dress(&cx, style)?;
                    s.update(&cx, &what, *r, if other { views::topic::ALL } else { dirty }, spring)?;
                    if opens || held {
                        s.glass.lift(0.0, motion.feedback())?;
                        // Panels lie above the other islands.
                        if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                            self.bars.Children()?.Remove(&c.visual)?;
                            self.bars.Children()?.InsertAtTop(&c.visual)?;
                        }
                    }
                    if *i == Island::Apps {
                        s.page.turn(&cx, panel.as_ref().is_some_and(|p| p.what == What::Start))?;
                    }
                    self.bar.push((*i, s));
                }
                None => {
                    let s = Surface::new(&cx, style, size, &what, *r, anchor)?;
                    let c = Carrier::new(&self.gfx, &s.glass)?;
                    self.bars.Children()?.InsertAtTop(&c.visual)?;
                    if first || !self.shows(*i) {
                        c.stow()?;
                        s.glass.show()?;
                    } else {
                        s.glass.pop_in(px(*r, self.scale).center_point(), motion.popover())?;
                    }
                    self.carriers.push((*i, c));
                    self.bar.push((*i, s));
                }
            }
        }
        for (i, s) in old {
            s.glass.pop_out(motion.popover())?;
            let c = self.carriers.iter().position(|c| c.0 == i).map(|k| self.carriers.remove(k).1);
            self.leaving.push((s, c));
        }

        // On the common glass they need none of their own, except to grow, to be carried, or to come out alone.
        let common = self.base.is_some() && self.side(Edge::Top) != Side::Pill;
        for (i, s) in &self.bar {
            let on = common && self.edge(*i) == Edge::Top && matches!(s.what, What::Island(_)) && held.is_none_or(|h| h.island != *i) && !(*i == Island::Pill && matches!(st.pill(), Pill::Toast));
            let time = if known.contains(i) && self.shows(*i) { motion.popover() } else { Duration::ZERO };
            s.glass.strip(on, time)?;
            if on {
                s.glass.lift(0.0, None)?;
            }
        }

        if first {
            self.carry(st, motion, None, |i| self.shows(i).then_some(true));
        } else {
            // Moved to a bar that is away while the other is not, or the other way round.
            self.carry(st, motion, None, |i| Some(self.shows(i)).filter(|on| known.contains(&i) && *on != seen.contains(&i)));
        }
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };

        // What floats: at most one popover, one sheet, one menu, one tooltip.
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| root.is_none() && in_the_middle(&p.what) == sheet);
        let apps = places.iter().find(|i| i.0 == Island::Apps && st.cfg.bar.magnify).map(|i| i.1);
        let rect_of = |p: &Panel| {
            let s = views::size(st, &sh, cx.ctx, &p.what);
            match &p.what {
                w if in_the_middle(w) => layout::middle(cx.ctx, s),
                What::Menu(_) => layout::at(st, cx.ctx, p.from.x, p.from.y, s),
                // Magnified apps reach above the bar.
                What::Tip(_) => layout::above(st, cx.ctx, p.from, s, if apps.is_some_and(|a| a.contains(p.from.cx(), p.from.cy())) { 19.0 } else { 9.0 }),
                w if st.cfg.bar.floating_panels && panel_owner(w).is_some() => layout::popover(st, cx.ctx, p.from, s),
                _ => layout::above(st, cx.ctx, p.from, s, 10.0),
            }
        };
        let side = |p: &Option<Panel>| p.as_ref().map_or(Edge::Bottom, |p| layout::side_of(cx.ctx, p.from));
        let (pop, pop_edge, tip_edge) = (floating(&panel, false), side(&panel), side(&tip));
        if pop.is_some() {
            self.pop_edge = pop_edge;
        }
        // What opens at the top has the colours of that bar.
        let dyed = pop.as_ref().map_or(st.pal, |p| st.wears(pop_edge, &p.what));
        let slots = [
            (&mut self.pop, pop, ground(pop_edge), dyed),
            (&mut self.sheet, floating(&panel, true), (0.5, 0.5), st.pal),
            (&mut self.menu, menu, (0.0, 0.0), st.pal),
            (&mut self.tip, tip, ground(tip_edge), st.pal),
        ];
        for (slot, want, anchor, pal) in slots {
            let cx = Cx { pal, ..cx };
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    let jump = matches!(p.what, What::Menu(_)) && s.what != p.what;
                    s.glass.set_anchor(anchor.0, anchor.1)?;
                    let dirty = if s.dress(&cx, &self.style)? { views::topic::ALL } else { dirty };
                    s.update(&cx, &p.what, r, dirty, if jump { None } else { motion.follow().filter(|_| s.what == p.what).or(motion.panel()) })?;
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    let s = Surface::new(&cx, &self.style, size, &p.what, r, anchor)?;
                    self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                    let at = match &p.what {
                        What::Menu(_) => (p.from.x, p.from.y),
                        _ if anchor == (0.5, 0.5) => (r.cx(), r.cy()),
                        _ => (p.from.cx(), if anchor.1 == 1.0 { r.bottom() } else { r.y }),
                    };
                    let time = if p.what == What::Switcher { motion.popover().mul_f32(0.6) } else { motion.popover() };
                    s.glass.pop_in((at.0 * self.scale, at.1 * self.scale), time)?;
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    s.glass.pop_out(motion.popover().mul_f32(0.8))?;
                    self.leaving.push((s, None));
                }
                (None, None) => {}
            }
        }
        self.haul(st, motion, shown.cargo.as_ref(), dirty)?;
        if self.cargo.is_none() {
            self.pictures(motion);
        }
        self.mask();
        Ok(())
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn card(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let (w, h) = views::widgets::PREVIEW;
        let r = rect(x - c.grip.0, y - c.grip.1, w, h);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.card(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Result<()> {
        if cargo.is_none() && self.cargo.is_none() && self.target.is_none() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.card(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                s.glass.show()?;
                self.cargo = Some(s);
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                s.glass.pop_out(motion.popover())?;
                self.leaving.push((s, None));
                self.thumbs.clear();
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            self.thumbs_at = None;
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
        let r = self.pop.as_ref()?.rect;
        let r = if self.pop_edge == Edge::Bottom { rect(r.x, r.y, r.w, self.ctx.h - r.y) } else { rect(r.x, 0.0, r.w, r.bottom()) };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand.
    fn pictures(&mut self, motion: Motion) {
        let list = self.wanted_pictures();
        if list.is_empty() {
            self.thumbs.clear();
            self.thumbs_at = None;
        } else {
            self.thumbs_at = Some(Instant::now() + if self.sheet.is_some() { motion.content_out() / 2 } else { motion.popover() });
        }
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo].into_iter().flatten().flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k)))).collect()
    }

    /// Take clicks exactly where there is glass.
    fn mask(&mut self) {
        if self.desk.is_some() {
            return;
        }
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        let strip = (2.0 * k).round().max(2.0) as i32;
        for (e, y) in [(Edge::Bottom, self.m.h - strip), (Edge::Top, 0)] {
            // A thread at the edge brings the bar back.
            if self.side(e) != Side::Here && !self.kept_off && self.has(e) {
                v.push((0, y, self.m.w, y + strip, 0));
            }
        }
        if let Some(b) = self.base.filter(|_| self.side(Edge::Top) == Side::Here) {
            let r = px(b.glass, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (b.radius * k) as i32));
        }
        for (i, s) in self.bar.iter().filter(|b| self.shows(b.0) && matches!(b.1.what, What::Island(_))) {
            let r = px(self.to_the_edge(*i, s.rect), k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        for s in self.bar.iter().filter(|b| self.shows(b.0)).map(|b| &b.1).chain([&self.pop, &self.sheet, &self.menu].into_iter().flatten()) {
            let r = px(s.rect, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(&s.what, s.rect.h) * k) as i32));
        }
        if v != self.region {
            win::region(self.input, &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar.
    fn to_the_edge(&self, i: Island, r: Rect) -> Rect {
        match self.edge(i) {
            Edge::Bottom => rect(r.x, r.cy(), r.w, self.ctx.h - r.cy()),
            // On the common glass, all of it above and below.
            Edge::Top if self.bare(i) => rect(r.x, 0.0, r.w, self.base.map_or(r.cy(), |b| b.seen.bottom())),
            Edge::Top => rect(r.x, 0.0, r.w, r.cy()),
        }
    }
    fn bare(&self, i: Island) -> bool {
        self.surface(Slot::Bar(i)).is_some_and(|s| s.glass.bare())
    }

    /// Whether there is anything on that bar.
    pub fn has(&self, e: Edge) -> bool {
        self.bar.iter().any(|b| self.edge(b.0) == e)
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Sheet, &mut self.sheet), (Slot::Menu, &mut self.menu)] {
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
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let what = &self.surface(s)?.what;
        let pal = match s {
            _ if self.desk.is_some() => Self::plain(st),
            Slot::Bar(i) => st.wears(self.edge(i), what),
            Slot::Pop => st.wears(self.pop_edge, what),
            _ => st.pal,
        };
        let cx = Cx { gfx: &self.gfx, st, pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
        }?;
        Some(f(&cx, surface))
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        let mut slots = vec![Slot::Menu, Slot::Sheet, Slot::Pop];
        // An open panel covers its neighbours.
        let (open, rest): (Vec<_>, Vec<_>) = self.bar.iter().filter(|b| self.shows(b.0)).partition(|b| !matches!(b.1.what, What::Island(_)));
        slots.extend(open.into_iter().chain(rest).map(|b| Slot::Bar(b.0)));
        slots.into_iter().find_map(|s| {
            let f = self.surface(s)?;
            let below = || match s {
                Slot::Bar(i) if matches!(f.what, What::Island(_)) => self.to_the_edge(i, f.rect).contains(x, y).then_some((x - f.rect.x, f.rect.h / 2.0)),
                _ => None,
            };
            let on_base = matches!(s, Slot::Bar(i) if self.bare(i));
            let (lx, ly) = f.local(x, y).filter(|_| !on_base).or_else(below)?;
            Some((s, f.page.hit(lx, ly)))
        })
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.page.place(p)?.offset(f.rect.x, f.rect.y)))
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }

    /// The pointer is over the apps, at `x` in units of the interface, or no longer there.
    pub fn magnify(&self, x: Option<f32>, motion: Motion) {
        let _ = match x {
            Some(x) => {
                let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
                self.lens.follow((x - left) * self.scale)
            }
            None => Ok(()),
        }
        .and_then(|_| self.lens.strength(x.is_some() as u8 as f32, motion.popover()));
    }
    pub fn lens_to(&self, x: f32) {
        let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
        let _ = self.lens.follow((x - left) * self.scale);
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.bar.iter().any(|b| self.shows(b.0) && b.1.page.has_wave())
    }

    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let cx = Cx { gfx: &self.gfx, st, pal: st.pal, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let x = from.unwrap_or(self.ctx.w / 2.0);

        // The pill alone comes out from below itself.
        let far = |r: Rect| if self.alone { 0.0 } else { (r.x - x).max(x - r.right()).max(0.0) };
        let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
        let (first, last) = list.iter().map(|l| far(l.1.rect)).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
        let mut longest = Duration::ZERO;
        for (i, s, c, on) in list {
            let f = far(s.rect);
            if self.base.is_some() && !(self.alone && i == Island::Pill) && self.edge(i) == Edge::Top {
                // They go with the glass they lie on, all at once.
                let _ = Self::shift(c, on, self.beyond(), motion);
                continue;
            }
            // As far as the bar is deep.
            let deep = (76.0 * views::bar::zoom(st, i).max(1.0) * self.scale).round();
            let dy = if self.edge(i) == Edge::Bottom { deep } else { -deep };
            // Gathered under the pointer, from where they spread out.
            let pull = if self.alone { 0.0 } else { ((x - s.rect.cx()) * 0.24).clamp(-150.0, 150.0) * self.scale };
            let _ = if on {
                let after = motion.wave(f - first);
                if i == Island::Apps {
                    let _ = s.page.emerge(&cx, x - s.rect.x, after);
                }
                // What grows from less swings further, so the place of the pointer stands out.
                let near = (1.0 - f / 600.0).max(0.0);
                c.enter(Away { x: pull, y: dy, scale: 0.66 - 0.36 * near }, motion.emerge(near), after, motion.content_out())
            } else {
                // The furthest go first, the last one is where the pointer was.
                let after = motion.wave((last - f) * 0.4);
                longest = longest.max(after);
                c.leave(Away { x: pull * 0.6, y: dy, scale: 0.72 }, motion.sink(), after, motion.popover())
            };
        }
        longest + motion.popover()
    }

    /// Where the top bar in one piece goes when it leaves.
    fn beyond(&self) -> f32 {
        -self.base.map_or(0.0, |b| (b.seen.bottom() + 24.0) * self.scale).round()
    }
    fn shift(c: &Carrier, on: bool, dy: f32, motion: Motion) -> Result<()> {
        let to = Away { x: 0.0, y: dy, scale: 1.0 };
        if on {
            c.enter(to, motion.emerge(0.0), Duration::ZERO, motion.content_out())
        } else {
            c.leave(to, motion.sink(), Duration::ZERO, motion.popover())
        }
    }

    /// One of the bars steps aside, or comes back. `from`: where along it the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, e: Edge, side: Side, from: Option<f32>) {
        let nothing = self.gone();
        let was = std::mem::replace(&mut self.sides[e as usize], side);
        if was == side {
            return;
        }
        if side.shows(Island::Pill) && self.edge(Island::Pill) == e {
            let alone = side == Side::Pill;
            self.unseen |= !was.shows(Island::Pill) && self.alone != alone;
            self.alone = alone;
        }
        if let Some((_, c)) = self.slab.as_ref().filter(|_| e == Edge::Top && (was == Side::Here) != (side == Side::Here)) {
            let _ = Self::shift(c, side == Side::Here, self.beyond(), motion);
        }
        let time = self.carry(st, motion, from, |i| Some(side.shows(i)).filter(|on| self.edge(i) == e && *on != was.shows(i)));
        if self.gone() {
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            self.hide_at = Some(Instant::now() + time + Duration::from_millis(60));
            if !self.kept_off && self.desk.is_none() {
                win::raise(self.input);
            }
        } else if nothing {
            self.wake();
        }
        self.mask();
    }
    fn wake(&mut self) {
        self.hide_at = None;
        win::visible(self.show, true);
        win::raise(self.show);
        win::raise(self.input);
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there.
    pub fn keep_off(&mut self, on: bool) {
        if std::mem::replace(&mut self.kept_off, on) != on {
            self.mask();
        }
    }
    /// The pointer touches the edge where a bar is hidden: answer at once.
    pub fn touched(&mut self, motion: Motion, e: Edge, x: f32) {
        let time = motion.bloom();
        if time.is_zero() || self.side(e) == Side::Here {
            return;
        }
        if self.gone() {
            self.wake();
            self.hide_at = Some(Instant::now() + time);
        }
        let _ = self.touch.at(x * self.scale, if e == Edge::Bottom { self.m.h as f32 } else { 0.0 }, time);
    }
    /// An island rises to meet the pointer.
    pub fn lift(&self, i: Island, up: bool, motion: Motion) {
        let Some(s) = self.surface(Slot::Bar(i)).filter(|s| i != Island::Apps && !s.glass.bare() && (!up || matches!(s.what, What::Island(_)))) else { return };
        let dy = if self.edge(i) == Edge::Bottom { -3.0 } else { 3.0 } * self.scale;
        let _ = s.glass.lift(if up && !motion.reduced { dy.round() } else { 0.0 }, motion.follow());
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        self.desk.is_none() && x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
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
        if st.pill() != Pill::Shot {
            return None;
        }
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let pill = self.surface(Slot::Bar(Island::Pill)).filter(|s| !time.is_zero() && self.shows(Island::Pill) && matches!(s.what, What::Island(_)))?.rect;
        let z = views::bar::zoom(st, Island::Pill);
        let to = px(views::bar::shot_place(st)?.scale(z).offset(pill.x, pill.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * z * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        Some(time)
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, i: Island, motion: Motion) {
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.shows(i)) {
            let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
        }
    }
    /// For games: not even the thread at the edge stays.
    pub fn vanish(&self, gone: bool) {
        if self.desk.is_none() {
            win::visible(self.input, !gone);
        }
    }

    /// Finish what was scheduled. Returns when to look again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        for s in self.bar.iter_mut().map(|b| &mut b.1).chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten()) {
            soon(s.tick(now));
        }
        soon(self.slab.as_ref().and_then(|s| s.0.tick(now).ok().flatten()));
        self.leaving.retain_mut(|(s, c)| {
            let t = s.tick(now);
            soon(t);
            // A surface on its way out lives until its glass is hidden.
            let keep = s.glass.leaving();
            if !keep {
                let _ = match c {
                    Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                    None => self.panels.Children().and_then(|k| k.Remove(&s.glass.root)),
                };
            }
            keep
        });
        if self.thumbs_at.is_some_and(|t| now >= t) {
            self.thumbs_at = None;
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
            win::visible(self.show, false);
        }
        soon(self.hide_at);
        next
    }
    pub fn raise(&self) {
        if !self.gone() && self.desk.is_none() {
            win::raise(self.show);
            win::raise(self.input);
        } else if !self.kept_off && self.desk.is_none() {
            win::raise(self.input);
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.thumbs.clear();
        self.forget_strips();
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        if self.show != self.input {
            win::destroy(self.show);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floating_panels_leave_their_islands_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        for floating in [false, true, false] {
            st.cfg.bar.floating_panels = floating;
            for what in [What::Home, What::Clips, What::Code, What::Shot, What::Update] {
                assert_eq!(grows_from(&st, &what), (!floating).then_some(Island::Pill));
            }
            assert_eq!(grows_from(&st, &What::Quick(Quick::Main)), (!floating).then_some(Island::Quick));
            assert_eq!(grows_from(&st, &What::Day), (!floating).then_some(Island::Clock));
            assert_eq!(grows_from(&st, &What::Widget(Island::Github)), None);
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
