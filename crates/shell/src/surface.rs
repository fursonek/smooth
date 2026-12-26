//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::state::{Field, State, What};
use crate::ui::{draw_sprite, Ctx, Drawn, Fold, Out, Spot, Sprite, Ui};
use crate::views;
use smooth_compose::glass::{fade, go, put, scale, zoom};
use smooth_compose::parts::{glide, soft_edges, Caret, Frame, Lens, Marquee, Roller, Spinner, Wave};
use smooth_compose::play;
use smooth_compose::{Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_core::color::{Color, Palette};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// What painting needs to know.
#[derive(Clone, Copy)]
pub struct Cx<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub st: &'a State,
    /// The colours on the glass that is painted; not the same on every bar.
    pub pal: Palette,
    pub motion: Motion,
    pub ctx: Ctx,
    pub scale: f32,
    pub lens: &'a Lens,
}

const TILE: f32 = 480.0;
/// How a list is pulled along: the spring, and how fast it sets out.
type Pull = (Option<Spring>, f32);
const STILL: Pull = (None, 0.0);
/// How much an icon grows right under the pointer.
const GROWTH: f32 = 1.4;
/// The mark at a list that can be scrolled: how thick it is, and how much of it is seen while nothing moves.
const BAR: f32 = 4.0;
const REST: f32 = 0.55;
/// How far beside it the mark can still be taken hold of.
const REACH: f32 = 5.0;

pub fn px(r: Rect, k: f32) -> Rect {
    let (x, y) = ((r.x * k).round(), (r.y * k).round());
    rect(x, y, (r.right() * k).round() - x, (r.bottom() * k).round() - y)
}

/// One of the clickable places of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chrome(usize),
    /// Which of the scrolled parts, and which place in it.
    Body(usize, usize),
}

type Spinners = Vec<(Rect, Color, Spinner)>;
/// Have these rings turn and no others. One that stays goes on where it is.
fn spin(cx: &Cx, kids: &VisualCollection, all: &mut Spinners, want: &[(Rect, Color)]) -> Result<()> {
    let want: Vec<_> = want.iter().map(|(r, c)| (px(*r, cx.scale), *c)).collect();
    for (.., s) in all.extract_if(.., |s| !want.contains(&(s.0, s.1))) {
        kids.Remove(&s.visual)?;
    }
    for (r, c) in want {
        if !all.iter().any(|s| (s.0, s.1) == (r, c)) {
            let s = Spinner::new(cx.gfx, r, c, !cx.motion.reduced)?;
            kids.InsertAtTop(&s.visual)?;
            all.push((r, c, s));
        }
    }
    Ok(())
}

/// A scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    /// Which one of the page.
    n: usize,
    /// Holds the window onto the list and, next to it, the mark.
    frame: ContainerVisual,
    window: ContainerVisual,
    scroller: ContainerVisual,
    strips: BTreeMap<i32, Layer>,
    hover: Frame,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    spins: Spinners,
    thumb: SpriteVisual,
    /// Where the mark is, from the left edge of the area, and how long.
    edge: f32,
    long: f32,
    folding: Option<Folding>,
    area: Rect,
    total: f32,
    scroll: f32,
    /// Moves the list and its mark, in pixels.
    roller: Roller,
    out: Out,
}

/// The pieces that move while something unfolds. They cover the strips until everything is in its place.
struct Folding {
    host: ContainerVisual,
    _pieces: [Layer; 3],
    until: Instant,
}

impl Body {
    /// `wide`: how far to the right there is room for the mark.
    fn new(cx: &Cx, host: &ContainerVisual, n: usize, area: Rect, total: f32, wide: f32) -> Result<Body> {
        let c = &cx.gfx.compositor;
        let k = cx.scale;
        let a = px(area, k);
        let (frame, window) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        frame.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        frame.Children()?.InsertAtTop(&window)?;
        window.SetSize(Vector2 { X: a.w, Y: a.h })?;
        window.SetClip(&c.CreateInsetClip()?)?;
        let scroller = c.CreateContainerVisual()?;
        window.Children()?.InsertAtTop(&scroller)?;
        let hover = Frame::new(cx.gfx, (a.w, total * k), 0.0, cx.pal.glow)?;
        scroller.Children()?.InsertAtTop(&hover.visual)?;
        let thumb = c.CreateSpriteVisual()?;
        thumb.SetBrush(&c.CreateColorBrushWithColor(smooth_compose::glass::ui_color(cx.pal.faint))?)?;
        thumb.SetOpacity(if total > area.h { REST } else { 0.0 })?;
        frame.Children()?.InsertAtTop(&thumb)?;
        host.Children()?.InsertAtTop(&frame)?;
        // At the edge of the glass, where it covers nothing, if there is any room.
        let room = wide - area.right();
        let edge = area.w + if room >= 10.0 { room - BAR - 4.0 } else { -BAR };
        let long = (area.h * area.h / total.max(1.0)).max(24.0);
        thumb.SetSize(Vector2 { X: (BAR * k).round(), Y: long * k })?;
        put(&thumb, h!("Offset.X"), (edge * k).round())?;
        let roller = Roller::new(cx.gfx)?;
        roller.carry(&scroller, 1.0)?;
        roller.carry(&thumb, (long - area.h) / (total - area.h).max(1.0))?;
        Ok(Body {
            n,
            frame,
            window,
            scroller,
            strips: BTreeMap::new(),
            hover,
            ring: None,
            focus: None,
            caret: None,
            spins: vec![],
            thumb,
            edge,
            long,
            folding: None,
            area,
            total,
            scroll: 0.0,
            roller,
            out: Out::default(),
        })
    }
    /// A point of the page as a point of the list.
    fn inner(&self, x: f32, y: f32) -> (f32, f32) {
        (x - self.area.x, y - self.area.y + self.scroll)
    }
    /// Where something in the list is on the page.
    fn outer(&self, r: Rect) -> Rect {
        r.offset(self.area.x, self.area.y - self.scroll)
    }
    /// Whether this is on the mark or above or below it.
    fn on_bar(&self, x: f32, y: f32) -> bool {
        let bar = rect(self.area.x + self.edge, self.area.y, BAR, self.area.h);
        self.limit() > 0.0 && x >= bar.x - REACH && x < bar.right() + REACH && y >= bar.y && y < bar.bottom()
    }
    /// How far the list goes when the mark moves by one.
    fn gear(&self) -> f32 {
        self.limit() / (self.area.h - self.long).max(1.0)
    }
    fn paint(&mut self, cx: &Cx, w: &What, again: bool) -> Result<()> {
        let k = cx.scale;
        let last = ((self.total / TILE).ceil() as i32 - 1).max(0);
        // Some way ahead of the scrolling, which must never arrive at an empty place.
        let ahead = TILE * if again { 0.5 } else { 1.0 };
        let from = (((self.scroll - ahead) / TILE).floor() as i32).clamp(0, last);
        let to = (((self.scroll + self.area.h + ahead) / TILE).floor() as i32).clamp(0, last);
        let kids = self.scroller.Children()?;
        self.strips.retain(|i, l| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
        for i in from..=to {
            if self.strips.contains_key(&i) && !again {
                continue;
            }
            let y = i as f32 * TILE;
            let h = TILE.min(self.total - y).max(1.0);
            let fresh = !self.strips.contains_key(&i);
            if fresh {
                self.strips.insert(i, cx.gfx.layer()?);
            }
            let l = &self.strips[&i];
            let out = &mut self.out;
            l.paint(self.area.w, h, k, |p| {
                p.inner(rect(0.0, -y, self.area.w, self.total), |p| {
                    let mut ui = Ui::new(p, cx.st, cx.ctx).wearing(cx.pal);
                    views::body(&mut ui, w, self.n);
                    *out = ui.out;
                })
            })?;
            if fresh {
                l.visual.SetIsVisible(self.folding.is_none())?;
                let top = (y * k).round();
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, l, &self.scroller.cast()?, top, self.area.h * k, self.total * k, 26.0 * k)?;
                }
                kids.InsertAtBottom(&l.visual)?;
            }
        }
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, (self.area.w * k, self.total * k), (2.0 * k).round(), cx.pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, cx.motion.follow(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    kids.Remove(&f.visual)?;
                }
            }
        }
        match (self.out.caret, &self.caret) {
            (Some(r), Some(c)) => c.place(px(r, k))?,
            (Some(r), None) => {
                let c = Caret::new(cx.gfx, cx.pal.accent)?;
                kids.InsertAtTop(&c.visual)?;
                c.place(px(r, k))?;
                self.caret = Some(c);
            }
            (None, _) => {
                if let Some(c) = self.caret.take() {
                    kids.Remove(&c.visual)?;
                }
            }
        }
        spin(cx, &kids, &mut self.spins, &self.out.spins)
    }
    /// Scroll no further than it takes to see all of `r`.
    fn show(&mut self, cx: &Cx, w: &What, r: Rect) -> Result<()> {
        let spring = (cx.motion.follow().map(|s| Spring::new(s.omega, 1.0)), 0.0);
        // Clear of the edges, where everything fades. At the top the heading above it comes along.
        const EDGE: f32 = 24.0;
        if r.y < 60.0 {
            self.go(cx, w, 0.0, spring)
        } else if r.y - EDGE < self.scroll {
            self.go(cx, w, r.y - EDGE, spring)
        } else if r.bottom() + EDGE > self.scroll + self.area.h {
            self.go(cx, w, r.bottom() + EDGE - self.area.h, spring)
        } else {
            Ok(())
        }
    }
    fn limit(&self) -> f32 {
        (self.total - self.area.h).max(0.0)
    }
    fn place(&mut self, k: f32, spring: Pull) -> Result<()> {
        self.roller.go(-(self.scroll * k).round(), spring)
    }
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Pull) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.paint(cx, w, false)?;
        self.place(cx.scale, spring)?;
        // Show for a moment where we are.
        let a = cx.gfx.compositor.CreateScalarKeyFrameAnimation()?;
        for (t, v) in [(0.1, 1.0), (0.6, 1.0), (1.0, REST)] {
            a.InsertKeyFrame(t, v)?;
        }
        a.SetDuration(smooth_compose::glass::span(Duration::from_millis(900)))?;
        self.thumb.StartAnimation(h!("Opacity"), &a)
    }

    /// Something in the list has opened or closed. The list is painted once with all of it, in three pieces: what is
    /// above, the part itself behind a window that grows or shrinks, and what is below, which is pushed along.
    /// `was`: how high the view and where the list was before.
    fn unfold(&mut self, cx: &Cx, w: &What, f: Fold, was: (f32, f32)) -> Result<()> {
        let Some(spring) = cx.motion.panel() else { return Ok(()) };
        let (k, c) = (cx.scale, &cx.gfx.compositor);
        let gap = f.full - f.part.1;
        let total = if f.open { self.total } else { self.total + gap };
        let low = f.y + f.full;
        let piece = |from: f32, to: f32| -> Result<Layer> {
            let l = cx.gfx.layer()?;
            l.paint(self.area.w, (to - from).max(1.0), k, |p| {
                p.inner(rect(0.0, -from, self.area.w, total), |p| {
                    let mut ui = Ui::new(p, cx.st, cx.ctx).wearing(cx.pal);
                    ui.unfold = true;
                    views::body(&mut ui, w, self.n);
                })
            })?;
            l.visual.SetOffset(Vector3 { X: 0.0, Y: (from * k).round(), Z: 0.0 })?;
            Ok(l)
        };
        // Only what can come into view; a list above it may be very long.
        let top = (self.scroll.min(was.1) - self.area.h).clamp(0.0, f.y);
        let (above, part, below) = (piece(top, f.y)?, piece(f.y, low)?, piece(low, total)?);
        let (host, window, clip) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateInsetClip()?);
        window.SetOffset(Vector3 { X: 0.0, Y: (f.y * k).round(), Z: 0.0 })?;
        window.SetSize(Vector2 { X: self.area.w * k, Y: f.full * k })?;
        window.SetClip(&clip)?;
        window.Children()?.InsertAtTop(&part.visual)?;
        for v in [above.visual.cast::<Visual>()?, window.cast()?, below.visual.cast()?] {
            host.Children()?.InsertAtTop(&v)?;
        }
        // 1 is closed, 0 is open.
        let (from, to) = if f.open { (1.0, 0.0) } else { (0.0, 1.0) };
        let moves = |o: &IInspectable, name: &HSTRING, open: f32, closed: f32| {
            let at = |x: f32| (open + (closed - open) * x) * k;
            go(o, name, Some(at(from)), at(to), Some(spring), Duration::ZERO)
        };
        moves(&clip.cast()?, h!("BottomInset"), 0.0, gap)?;
        moves(&part.visual.cast()?, h!("Offset.Y"), 0.0, -f.part.0)?;
        moves(&below.visual.cast()?, h!("Offset.Y"), low, low - gap)?;
        for l in self.strips.values() {
            l.visual.SetIsVisible(false)?;
        }
        self.scroller.Children()?.InsertAtBottom(&host)?;
        // The glass is still larger while it shrinks.
        self.window.SetSize(Vector2 { X: self.area.w * k, Y: self.area.h.max(was.0) * k })?;
        self.folding = Some(Folding { host, _pieces: [above, part, below], until: Instant::now() + Duration::from_secs_f32(spring.settle(0.002)) });
        self.roller.go(-(was.1 * k).round(), STILL)?;
        self.place(k, (Some(spring), 0.0))?;
        if f.open {
            // With the heading above it.
            let head = f.y.min(60.0);
            self.show(cx, w, rect(0.0, f.y - head, self.area.w, f.full + head))?;
        }
        Ok(())
    }
    fn tick(&mut self, now: Instant, k: f32) -> Option<Instant> {
        let f = self.folding.take_if(|f| now >= f.until);
        if let Some(f) = f {
            for l in self.strips.values() {
                let _ = l.visual.SetIsVisible(true);
            }
            let _ = self.scroller.Children().and_then(|c| c.Remove(&f.host));
            let _ = self.window.SetSize(Vector2 { X: self.area.w * k, Y: self.area.h * k });
        }
        self.folding.as_ref().map(|f| f.until)
    }
}

/// A sprite on screen. A picture has two parts: the outer one glides to its place and grows under
/// the pointer, the picture inside gives way and hops.
struct Live {
    sprite: Sprite,
    pic: Option<(ContainerVisual, Layer)>,
    dot: Option<Frame>,
}

/// What can happen to a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Poke {
    Down,
    Up,
    /// So many units high.
    Hop(f32),
    Dip,
}
/// How far a hop goes when something opens, and when it only comes to the front.
pub const LEAP: f32 = 15.0;
pub const STEP: f32 = 6.0;

/// One content of the glass. Another panel is a new page fading in; another list under the
/// same chrome keeps this page and cross-fades only the list.
pub struct Page {
    root: ContainerVisual,
    above: ContainerVisual,
    chrome: Layer,
    size: Rect,
    scale: f32,
    bodies: Vec<Body>,
    /// Where the scrolled parts begin when they are made.
    start: Vec<f32>,
    hover: Option<Frame>,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    spins: Spinners,
    wave: Option<(Rect, Color, Wave)>,
    marquee: Option<(Rect, String, Marquee)>,
    sprites: HashMap<String, Live>,
    /// On their way out: from where to take them, and when.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    turned: bool,
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    pub out: Out,
}

impl Page {
    fn new(cx: &Cx, glass: &Glass) -> Result<Page> {
        let c = &cx.gfx.compositor;
        let (root, above) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let chrome = cx.gfx.layer()?;
        root.Children()?.InsertAtTop(&chrome.visual)?;
        glass.content.Children()?.InsertAtTop(&root)?;
        glass.above.Children()?.InsertAtTop(&above)?;
        Ok(Page {
            root,
            above,
            chrome,
            size: Rect::default(),
            scale: cx.scale,
            bodies: vec![],
            start: vec![],
            hover: None,
            ring: None,
            focus: None,
            caret: None,
            spins: vec![],
            wave: None,
            marquee: None,
            sprites: HashMap::new(),
            gone: vec![],
            turned: false,
            held: None,
            out: Out::default(),
        })
    }

    fn drop_part(&self, v: &impl Interface) {
        if let Ok(v) = v.cast::<Visual>() {
            let _ = self.root.Children().and_then(|c| c.Remove(&v));
        }
    }

    /// The list that was there fades out under the new one, then goes.
    fn retire(&mut self, cx: &Cx, old: Body) -> Result<()> {
        let out = cx.motion.content_out();
        fade(&old.frame, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.root.clone(), old.frame.cast()?, Instant::now() + out));
        Ok(())
    }

    /// `at`: the glass' target in units of the interface. `swap`: another list under the same
    /// chrome, so the list cross-fades and starts at its top, however alike the two lists are.
    fn paint(&mut self, cx: &Cx, glass: &Glass, w: &What, at: Rect, swap: bool) -> Result<()> {
        let k = cx.scale;
        let p = px(at, k);
        if (p.w, p.h) != (self.size.w, self.size.h) {
            self.size = p;
            glass.pin(&self.root, p.w, p.h)?;
            glass.pin(&self.above, p.w, p.h)?;
            // These are as large as the page.
            for f in [self.hover.take(), self.ring.take(), self.focus.take()].into_iter().flatten() {
                self.drop_part(&f.visual);
            }
        }
        let mut out = Out::default();
        self.chrome.paint(at.w, at.h, k, |p| {
            let mut ui = Ui::new(p, cx.st, cx.ctx).wearing(cx.pal);
            views::draw(&mut ui, w);
            out = ui.out;
        })?;
        self.out = out;
        self.parts(cx)?;
        self.sprites(cx)?;
        let (want, start) = (self.out.bodies.clone(), std::mem::take(&mut self.start));
        while self.bodies.len() > want.len() {
            match self.bodies.pop() {
                Some(b) if swap => self.retire(cx, b)?,
                Some(b) => self.drop_part(&b.frame),
                None => {}
            }
        }
        for (i, &(area, total)) in want.iter().enumerate() {
            if let Some(b) = self.bodies.get_mut(i).filter(|b| !swap && b.area == area && b.total == total) {
                b.paint(cx, w, true)?;
                continue;
            }
            // A single one has its mark at the edge of the glass; among several each has to have its own.
            let wide = if want.len() == 1 { at.w } else { area.right() };
            let mut b = Body::new(cx, &self.root, i, area, total, wide)?;
            let mut was = (i < self.bodies.len()).then(|| self.bodies.remove(i));
            if swap {
                fade(&b.frame, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                if let Some(o) = was.take() {
                    self.retire(cx, o)?;
                }
            }
            if let Some(o) = &was {
                self.drop_part(&o.frame);
            }
            let from = was.as_ref().map_or(start.get(i).copied().unwrap_or(0.0), |o| o.scroll);
            b.scroll = from.clamp(0.0, b.limit());
            b.place(k, STILL)?;
            b.paint(cx, w, true)?;
            if let Some((o, f)) = was.as_ref().zip(b.out.fold).filter(|(o, f)| o.out.fold.is_some_and(|x| x.open != f.open)) {
                b.unfold(cx, w, f, (o.area.h, from))?;
            }
            self.bodies.insert(i, b);
        }
        if swap {
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, None)?;
            self.focus(cx, w, None)?;
        }
        if swap {
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, None)?;
            self.focus(cx, w, None)?;
        }
        Ok(())
    }

    fn parts(&mut self, cx: &Cx) -> Result<()> {
        let (k, pal, kids) = (cx.scale, &cx.pal, self.root.Children()?);
        let area = (self.size.w, self.size.h);
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, area, (2.0 * k).round(), pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, cx.motion.follow(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    self.drop_part(&f.visual);
                }
            }
        }
        match self.out.wave {
            Some((r, c)) => {
                let r = px(r, k);
                match &mut self.wave {
                    Some((at, col, w)) if *at == r => {
                        if *col != c {
                            *col = c;
                            w.color(cx.gfx, c)?;
                        }
                    }
                    _ => {
                        if let Some(w) = self.wave.take() {
                            self.drop_part(&w.2.visual);
                        }
                        let w = Wave::new(cx.gfx, r, c)?;
                        kids.InsertAtTop(&w.visual)?;
                        self.wave = Some((r, c, w));
                    }
                }
            }
            None => {
                if let Some(w) = self.wave.take() {
                    self.drop_part(&w.2.visual);
                }
            }
        }
        match self.out.marquee.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.marquee.as_ref().is_none_or(|m| m.0 != r || m.1 != t) {
                    if let Some(m) = self.marquee.take() {
                        self.drop_part(&m.2.visual);
                    }
                    let m = Marquee::new(cx.gfx, r, k, &t, s)?;
                    kids.InsertAtTop(&m.visual)?;
                    self.marquee = Some((r, t, m));
                }
            }
            None => {
                if let Some(m) = self.marquee.take() {
                    self.drop_part(&m.2.visual);
                }
            }
        }
        match self.out.caret {
            Some(r) => {
                if self.caret.is_none() {
                    let c = Caret::new(cx.gfx, pal.accent)?;
                    kids.InsertAtTop(&c.visual)?;
                    self.caret = Some(c);
                }
                self.caret.as_ref().unwrap().place(px(r, k))?;
            }
            None => {
                if let Some(c) = self.caret.take() {
                    self.drop_part(&c.visual);
                }
            }
        }
        spin(cx, &kids, &mut self.spins, &self.out.spins)
    }

    /// Match the sprites on screen with the ones the view declared: move, change, add, remove.
    fn sprites(&mut self, cx: &Cx) -> Result<()> {
        let k = cx.scale;
        let kids = self.above.Children()?;
        let list = std::mem::take(&mut self.out.sprites);
        let first = self.sprites.is_empty();
        let mut old = std::mem::take(&mut self.sprites);
        for s in &list {
            let r = px(s.r, k);
            let was = old.remove(&s.key);
            let fresh = was.is_none();
            let mut live = was.unwrap_or(Live { sprite: s.clone(), pic: None, dot: None });
            let q = r.h / 2.0;
            match &s.draw {
                Drawn::Dot(col) => {
                    if live.dot.is_none() {
                        let f = Frame::new(cx.gfx, (self.size.w * 4.0, self.size.h * 2.0), 0.0, *col)?;
                        kids.InsertAtBottom(&f.visual)?;
                        live.dot = Some(f);
                    }
                    let d = live.dot.as_ref().unwrap();
                    if live.sprite.draw != s.draw {
                        d.color(cx.gfx, *col)?;
                    }
                    d.go(r, q, cx.motion.follow(), cx.motion.content_in())?;
                }
                _ => {
                    let changed = live.sprite.draw != s.draw || live.sprite.r.w != s.r.w;
                    if live.pic.is_none() {
                        let (holder, l) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
                        holder.Children()?.InsertAtTop(&l.visual)?;
                        kids.InsertAtTop(&holder)?;
                        live.pic = Some((holder, l));
                    }
                    let (holder, l) = live.pic.as_ref().unwrap();
                    if fresh || changed || l.stale() {
                        // Twice the pixels where the picture may grow.
                        let more = if s.magnify { 2.0 } else { 1.0 };
                        l.paint(s.r.w, s.r.h, k * more, |p| {
                            let a = p.area();
                            draw_sprite(p, &cx.pal, &s.draw, a)
                        })?;
                        l.stretch()?;
                        l.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        holder.SetSize(Vector2 { X: r.w, Y: r.h })?;
                    }
                    if fresh || changed {
                        // It stands on the edge of the screen; the mark turns around its middle.
                        let ground = if s.draw == Drawn::Mark { r.h / 2.0 } else { r.h };
                        l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: ground, Z: 0.0 })?;
                    }
                    if (fresh || changed) && s.magnify {
                        holder.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: r.h, Z: 0.0 })?;
                        if cx.st.cfg.bar.magnify && !cx.motion.reduced {
                            // Three and a half pictures wide, however large the dock is.
                            cx.lens.attach(&holder.cast()?, 3.54 * r.w, GROWTH)?;
                        }
                    }
                    if self.held.as_deref() != Some(&s.key) {
                        glide(holder, r.x, r.y, cx.motion.follow().filter(|_| !fresh))?;
                    }
                    if fresh && !first {
                        fade(holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        scale(&l.visual, Some(0.35), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                    }
                }
            }
            live.sprite = s.clone();
            self.sprites.insert(s.key.clone(), live);
        }
        let out = cx.motion.popover();
        for (_, l) in old {
            let v: Visual = match (&l.pic, &l.dot) {
                (Some((holder, l)), _) => {
                    zoom(&l.visual, None, 0.4, out)?;
                    holder.cast()?
                }
                (_, Some(d)) => d.visual.cast()?,
                _ => continue,
            };
            fade(&v, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.above.clone(), v, Instant::now() + out));
        }
        self.out.sprites = list;
        Ok(())
    }
    /// Put a held sprite under the pointer.
    pub fn carry(&self, key: &str, x: f32, k: f32) -> Result<()> {
        if let Some((l, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            glide(&l.0, ((x - s.r.w / 2.0) * k).round(), (s.r.y * k).round(), None)?;
        }
        Ok(())
    }

    /// Let a picture feel what happened to it.
    pub fn poke(&self, cx: &Cx, key: &str, p: Poke) -> Result<()> {
        let Some((_, l)) = self.sprites.get(key).and_then(|l| l.pic.as_ref()) else { return Ok(()) };
        // Pictures stand in the dock, which is at the bottom.
        let up = cx.scale;
        let v: Visual = l.visual.cast()?;
        match p {
            _ if cx.motion.reduced => Ok(()),
            Poke::Down => scale(&v, None, 0.8, cx.motion.feedback(), Duration::ZERO),
            Poke::Up => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            Poke::Hop(_) if cx.motion.hop().is_zero() => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            // A smaller hop takes less time.
            Poke::Hop(high) => play::hop(&v, high * up, cx.motion.hop().mul_f32((high / LEAP).sqrt().min(1.0))),
            Poke::Dip => play::dip(&v, 7.0 * up, cx.motion.bounce()),
        }
    }
    /// The pictures come out one after another, starting at the pointer. `x` is where that is on the page.
    pub fn emerge(&self, cx: &Cx, x: f32, after: Duration) -> Result<()> {
        let down = 30.0 * cx.scale;
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some((_, p)) = &l.pic else { continue };
            let far = (l.sprite.r.cx() - x).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            go(&p.visual, h!("Offset.Y"), on.map(|_| down), 0.0, on, after)?;
            scale(&p.visual, on.map(|_| 0.3), 1.0, on, after)?;
        }
        Ok(())
    }
    /// The mark lies on its side while Start is open.
    pub fn turn(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.turned, on) == on {
            return Ok(());
        }
        match self.sprites.values().find(|l| l.sprite.draw == Drawn::Mark).and_then(|l| l.pic.as_ref()) {
            Some((_, l)) => go(&l.visual, h!("RotationAngleInDegrees"), None, if on { 90.0 } else { 0.0 }, cx.motion.panel(), Duration::ZERO),
            None => Ok(()),
        }
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        let k = cx.scale;
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            Place::Body(n, _) => self.bodies.get(n).map(|b| &b.hover),
        };
        if let Some(f) = frame {
            let (by, on) = if at.is_some() { (2.0 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(p).and_then(|s| Some((s.r, s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(()) };
        let c = cx.pal.glow;
        let light = c.alpha((c.a * 3.2).min(0.5));
        // Above what is painted, below what moves.
        let (host, above, (x, y)): (_, Visual, _) = match self.body(p) {
            Some(b) => (b.scroller.clone(), b.hover.visual.cast()?, b.inner(x, y)),
            None => (self.root.clone(), self.chrome.visual.cast()?, (x, y)),
        };
        let v = play::bloom(cx.gfx, px(r, k), q * k, (x * k, y * k), light, time)?;
        host.Children()?.InsertAbove(&v, &above)?;
        self.gone.push((host, v.cast()?, Instant::now() + time));
        Ok(())
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        if let Some(w) = &self.wave {
            let _ = w.2.set(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.wave.is_some()
    }

    /// The scrolled part a place is in.
    fn body(&self, p: Place) -> Option<&Body> {
        match p {
            Place::Chrome(_) => None,
            Place::Body(n, _) => self.bodies.get(n),
        }
    }
    /// What is at a point of the page. Later spots lie on top of earlier ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<Place> {
        if let Some(b) = self.bodies.iter().find(|b| b.area.contains(x, y)) {
            let (bx, by) = b.inner(x, y);
            return b.out.spots.iter().rposition(|s| s.r.contains(bx, by)).map(|i| Place::Body(b.n, i));
        }
        self.out.spots.iter().rposition(|s| s.r.contains(x, y)).map(Place::Chrome)
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(n, i) => self.bodies.get(n)?.out.spots.get(i),
        }
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let r = self.spot(p)?.r;
        Some(self.body(p).map_or(r, |b| b.outer(r)))
    }
    /// Whether a place, which is at `r`, is not scrolled out of view.
    pub fn in_view(&self, p: Place, r: Rect) -> bool {
        self.body(p).is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above the scrolled parts, the parts themselves, the rest.
    pub fn order(&self) -> Vec<Place> {
        let chrome = (0..self.out.spots.len()).map(Place::Chrome);
        let Some(b) = self.bodies.first() else { return chrome.collect() };
        let (top, bottom): (Vec<_>, Vec<_>) = chrome.partition(|p| matches!(p, Place::Chrome(i) if self.out.spots[*i].r.y < b.area.y));
        let lists = self.bodies.iter().flat_map(|b| (0..b.out.spots.len()).map(|i| Place::Body(b.n, i)));
        top.into_iter().chain(lists).chain(bottom).collect()
    }
    /// The place of a field's text on the page and the size of its letters.
    pub fn edit(&self, f: Field) -> Option<(Rect, f32)> {
        let find = |o: &Out| o.edits.iter().find(|e| e.0 == f).map(|e| (e.1, e.2));
        find(&self.out).or_else(|| self.bodies.iter().find_map(|b| find(&b.out).map(|(r, s)| (b.outer(r), s))))
    }
    /// The caret on the page, for input methods.
    pub fn caret(&self) -> Option<Rect> {
        self.out.caret.or_else(|| self.bodies.iter().find_map(|b| b.out.caret.map(|r| b.outer(r))))
    }

    pub fn hover(&mut self, cx: &Cx, p: Option<Place>) -> Result<()> {
        let k = cx.scale;
        let glow = p.and_then(|p| self.spot(p).and_then(|s| Some((p, s.r, s.glow?))));
        let (time, spring) = (cx.motion.content_in().mul_f32(0.6), cx.motion.feedback());
        // Within a list the highlight slides, across the page it does not.
        let near = |f: &Frame, r: Rect| {
            spring.filter(|_| {
                f.at().is_some_and(|a| (a.w - r.w).abs() < 1.0 && (a.cx() - r.cx()).abs().min((a.cy() - r.cy()).abs()) < 1.0 && (a.cx() - r.cx()).hypot(a.cy() - r.cy()) < r.w.max(r.h) * 1.6)
            })
        };
        let mut done = None;
        match glow {
            Some((Place::Chrome(_), r, q)) => {
                if self.hover.is_none() {
                    let f = Frame::new(cx.gfx, (self.size.w, self.size.h), 0.0, cx.pal.glow)?;
                    self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                    self.hover = Some(f);
                }
                let f = self.hover.as_ref().unwrap();
                let r = px(r, k);
                f.go(r, q * k, near(f, r), time)?;
            }
            Some((Place::Body(n, _), r, q)) => {
                if let Some(b) = self.bodies.get(n) {
                    let r = px(r, k);
                    b.hover.go(r, q * k, near(&b.hover, r), time)?;
                    done = Some(n);
                }
            }
            None => {}
        }
        if let Some(f) = self.hover.as_ref().filter(|_| !matches!(glow, Some((Place::Chrome(_), ..)))) {
            f.hide(time)?;
        }
        for b in self.bodies.iter().filter(|b| done != Some(b.n)) {
            b.hover.hide(time)?;
        }
        Ok(())
    }

    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        if let Some(f) = &self.focus {
            f.hide(Duration::ZERO)?;
        }
        for f in self.bodies.iter().filter_map(|b| b.focus.as_ref()) {
            f.hide(Duration::ZERO)?;
        }
        let Some((p, r, q)) = p.and_then(|p| self.spot(p).map(|s| (p, s.r, s.glow.unwrap_or(10.0)))) else { return Ok(()) };
        let k = cx.scale;
        let make = |w: f32, h: f32| Frame::new(cx.gfx, (w, h), (2.0 * k).round(), cx.pal.text);
        match p {
            Place::Chrome(_) => {
                if self.focus.is_none() {
                    let f = make(self.size.w, self.size.h)?;
                    self.root.Children()?.InsertAtTop(&f.visual)?;
                    self.focus = Some(f);
                }
                self.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)
            }
            Place::Body(n, _) => {
                let Some(b) = self.bodies.get_mut(n) else { return Ok(()) };
                if b.focus.is_none() {
                    let f = make(b.area.w * k, b.total * k)?;
                    b.scroller.Children()?.InsertAtTop(&f.visual)?;
                    b.focus = Some(f);
                }
                b.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)?;
                b.show(cx, w, r)
            }
        }
    }

    /// Bring what is selected in the scrolled part into view.
    pub fn reveal(&mut self, cx: &Cx, w: &What) -> Result<()> {
        match self.bodies.iter_mut().find_map(|b| Some((b.out.ring?.0, b))) {
            Some((r, b)) => b.show(cx, w, r),
            None => Ok(()),
        }
    }
    /// Returns whether there was anything to scroll. Where there is only one list the pointer may be anywhere on the
    /// page; of several it is the one it is on.
    pub fn scroll(&mut self, cx: &Cx, w: &What, (x, y): (f32, f32), by: f32, pull: Pull) -> Result<bool> {
        let alone = self.bodies.len() == 1;
        match self.bodies.iter_mut().find(|b| b.limit() > 0.0 && (alone || b.area.contains(x, y) || b.on_bar(x, y))) {
            Some(b) => b.go(cx, w, b.scroll + by, pull).map(|_| true),
            None => Ok(false),
        }
    }
    /// The mark beside a list was taken hold of there: which list, and how far below the top of the mark. Next to
    /// the mark it is the middle that comes to the pointer.
    pub fn take_bar(&self, x: f32, y: f32) -> Option<(usize, f32)> {
        let b = self.bodies.iter().find(|b| b.on_bar(x, y))?;
        let grip = y - b.area.y - b.scroll / b.gear().max(0.001);
        Some((b.n, if (0.0..b.long).contains(&grip) { grip } else { b.long / 2.0 }))
    }
    /// Let the list follow its mark.
    pub fn pull_bar(&mut self, cx: &Cx, w: &What, (n, grip): (usize, f32), y: f32) -> Result<()> {
        match self.bodies.get_mut(n) {
            Some(b) => b.go(cx, w, (y - b.area.y - grip) * b.gear(), cx.motion.scroll(false, true)),
            None => Ok(()),
        }
    }

    fn leave(&self, time: Duration) -> Result<()> {
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        fade(&self.above, None, 0.0, time, Duration::ZERO)
    }
    fn remove(&self, glass: &Glass) {
        let _ = glass.content.Children().and_then(|c| c.Remove(&self.root));
        let _ = glass.above.Children().and_then(|c| c.Remove(&self.above));
    }
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        let k = self.scale;
        let folding = self.bodies.iter_mut().filter_map(|b| b.tick(now, k)).min();
        self.gone.iter().map(|g| g.2).chain(folding).min()
    }
}

pub struct Surface {
    pub what: What,
    key: views::Key,
    /// The list under the chrome changed since anyone asked: places have new numbers.
    pub swapped: bool,
    pub glass: Glass,
    pub page: Page,
    worn: Palette,
    old: Vec<(Page, Instant)>,
    /// Where it is or is heading, in units of the interface.
    pub rect: Rect,
}

impl Surface {
    /// `anchor`: the point that stays while the glass grows.
    pub fn new(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), what: &What, r: Rect, anchor: (f32, f32)) -> Result<Surface> {
        let glass = Glass::new(cx.gfx, overlay)?;
        if matches!(what, What::Menu(_)) {
            glass.over()?;
        }
        glass.style(style, &cx.pal)?;
        glass.set_anchor(anchor.0, anchor.1)?;
        let mut s = Surface { what: what.clone(), key: views::key(cx.st, what), swapped: false, page: Page::new(cx, &glass)?, worn: cx.pal, glass, old: vec![], rect: r };
        s.glass.move_to(s.shape(cx, r), None)?;
        s.page.paint(cx, &s.glass, what, r, false)?;
        Ok(s)
    }
    fn shape(&self, cx: &Cx, r: Rect) -> Shape {
        Shape { rect: px(r, cx.scale), radius: views::radius(&self.what, r.h) * cx.scale }
    }
    /// Put on the colours of `cx`, if they are not the ones it has. An island that grows into a panel may need others.
    pub fn dress(&mut self, cx: &Cx, style: &GlassStyle) -> Result<bool> {
        let other = self.worn != cx.pal;
        if other {
            self.worn = cx.pal;
            self.glass.style(style, &cx.pal)?;
        }
        Ok(other)
    }
    /// Show `what` at `r`. Paints only when `dirty` touches what is shown.
    pub fn update(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32, spring: Option<Spring>) -> Result<()> {
        let key = views::key(cx.st, what);
        let mut change = views::change(&self.key, &key);
        let other = self.what != *what;
        if change == views::Change::InPlace && other && !views::flows(&self.what, what) {
            change = views::Change::Page;
        }
        self.what = what.clone();
        let sized = (px(r, cx.scale).w, px(r, cx.scale).h) != (self.page.size.w, self.page.size.h);
        if change == views::Change::Content {
            // The chrome is painted again where it stands; only the list cross-fades.
            self.key = key;
            self.swapped = true;
            self.page.paint(cx, &self.glass, what, r, true)?;
        } else if change == views::Change::Page {
            self.key = key;
            let ring = self.page.ring.as_ref().and_then(|f| f.at());
            let mut next = Page::new(cx, &self.glass)?;
            // The selection frame crosses over from the old page.
            if let Some(at) = ring {
                let f = Frame::new(cx.gfx, (px(r, cx.scale).w, px(r, cx.scale).h), (2.0 * cx.scale).round(), cx.pal.accent)?;
                f.go(at, 12.0 * cx.scale, None, Duration::ZERO)?;
                next.root.Children()?.InsertAtTop(&f.visual)?;
                next.size = px(r, cx.scale);
                self.glass.pin(&next.root, next.size.w, next.size.h)?;
                self.glass.pin(&next.above, next.size.w, next.size.h)?;
                next.ring = Some(f);
            }
            next.paint(cx, &self.glass, what, r, false)?;
            let (out, into) = (cx.motion.content_out(), cx.motion.content_in());
            if !into.is_zero() {
                let (ax, ay) = self.glass.anchor();
                for v in [&next.root, &next.above] {
                    fade(v, Some(0.0), 1.0, into, out.mul_f32(0.5))?;
                    // It opens up together with the glass.
                    v.SetCenterPoint(Vector3 { X: next.size.w * ax, Y: next.size.h * ay, Z: 0.0 })?;
                    zoom(v, Some(0.95), 1.0, into * 3)?;
                }
            }
            let was = std::mem::replace(&mut self.page, next);
            was.leave(out)?;
            self.old.push((was, Instant::now() + out));
        } else if sized || other || dirty & views::topics(what) != 0 {
            self.page.paint(cx, &self.glass, what, r, false)?;
        }
        self.rect = r;
        self.glass.move_to(self.shape(cx, r), spring)
    }
    /// Colours or sizes changed: start over, without a transition.
    pub fn redo(&mut self, cx: &Cx, style: &GlassStyle) -> Result<()> {
        self.worn = cx.pal;
        self.glass.style(style, &cx.pal)?;
        for (p, _) in self.old.drain(..) {
            p.remove(&self.glass);
        }
        let mut next = Page::new(cx, &self.glass)?;
        next.start = self.page.bodies.iter().map(|b| b.scroll).collect();
        next.paint(cx, &self.glass, &self.what, self.rect, false)?;
        std::mem::replace(&mut self.page, next).remove(&self.glass);
        Ok(())
    }
    /// A point of the overlay as a point of the page, if it is on this glass.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        self.rect.contains(x, y).then_some((x - self.rect.x, y - self.rect.y))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let glass = &self.glass;
        self.old.retain(|(p, t)| {
            if now >= *t {
                p.remove(glass);
            }
            now < *t
        });
        let a = self.glass.tick(now).ok().flatten();
        let b = self.page.tick(now);
        self.old.iter().map(|o| o.1).chain(a).chain(b).min()
    }
}
