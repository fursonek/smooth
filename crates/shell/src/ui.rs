//! The controls. A view is a function that draws itself and says what can be clicked;
//! anything that has to move is declared here and carried out by the compositor.
use crate::state::*;
use smooth_compose::reading::starts_rtl;
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_core::color::{Color, Palette};
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub mod g {
    //! Glyphs of Segoe Fluent Icons.
    pub const SETTINGS: char = '\u{E713}';
    pub const SEARCH: char = '\u{E721}';
    pub const REFRESH: char = '\u{E72C}';
    pub const WIFI: [char; 5] = ['\u{EB5E}', '\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'];
    pub const ETHERNET: char = '\u{E839}';
    pub const OFFLINE: char = '\u{F384}';
    pub const BLUETOOTH: char = '\u{E702}';
    pub const VOLUME: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];
    pub const MUTE: char = '\u{E74F}';
    pub const POWER: char = '\u{E7E8}';
    pub const LOCK: char = '\u{E72E}';
    pub const MOON: char = '\u{E708}';
    pub const HIBERNATE: char = '\u{E917}';
    pub const RESTART: char = '\u{E777}';
    pub const SIGN_OUT: char = '\u{F3B1}';
    pub const PLAY: char = '\u{F5B0}';
    pub const PAUSE: char = '\u{F8AE}';
    pub const NEXT: char = '\u{F8AD}';
    pub const PREV: char = '\u{F8AC}';
    pub const BELL: char = '\u{EA8F}';
    pub const CALENDAR: char = '\u{E787}';
    pub const ADD: char = '\u{E710}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const DELETE: char = '\u{E74D}';
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const CLOSE: char = '\u{E711}';
    pub const CHECK: char = '\u{E73E}';
    pub const RIGHT: char = '\u{E76C}';
    pub const LEFT: char = '\u{E76B}';
    pub const DOWN: char = '\u{E70D}';
    pub const UP: char = '\u{E70E}';
    pub const BACK: char = '\u{E72B}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const FILE: char = '\u{E8A5}';
    pub const GLOBE: char = '\u{E774}';
    pub const CALC: char = '\u{E8EF}';
    pub const COPY: char = '\u{E8C8}';
    pub const PASTE: char = '\u{E77F}';
    pub const CAMERA: char = '\u{E722}';
    pub const MIC: char = '\u{E720}';
    pub const MIC_OFF: char = '\u{EC54}';
    pub const SUN: char = '\u{E706}';
    pub const NIGHT: char = '\u{F08C}';
    pub const TIMER: char = '\u{E916}';
    pub const CLOCK: char = '\u{E823}';
    pub const CPU: char = '\u{E950}';
    pub const MEMORY: char = '\u{EEA0}';
    pub const DISK: char = '\u{EDA2}';
    pub const USB: char = '\u{E88E}';
    pub const NETWORK: char = '\u{E968}';
    pub const HOTSPOT: char = '\u{E88A}';
    pub const VPN: char = '\u{E705}';
    pub const AIRPLANE: char = '\u{E709}';
    pub const CONTRAST: char = '\u{E793}';
    pub const SLIDERS: char = '\u{E9E9}';
    pub const HEADPHONES: char = '\u{E7F6}';
    pub const SPEAKER: char = '\u{E7F5}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const MOUSE: char = '\u{E962}';
    pub const GAMEPAD: char = '\u{E7FC}';
    pub const PHONE: char = '\u{E8EA}';
    pub const PERSON: char = '\u{E77B}';
    pub const BRUSH: char = '\u{E771}';
    pub const APPS: char = '\u{E71D}';
    pub const TASK_VIEW: char = '\u{E7C4}';
    pub const BAR: char = '\u{E90E}';
    pub const ISLANDS: char = '\u{F246}';
    pub const INFO: char = '\u{E946}';
    pub const LINK: char = '\u{E71B}';
    pub const SHIELD: char = '\u{EA18}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const TEXT: char = '\u{E8D2}';
    pub const MORE: char = '\u{E712}';
    pub const LEAF: char = '\u{EC0A}';
    pub const SPEED: char = '\u{EC4A}';
    pub const CODE: char = '\u{E943}';
    pub const HOME: char = '\u{E80F}';
    pub const SEE: char = '\u{E7B3}';
    pub const HIDE: char = '\u{ED1A}';
    pub const WINDOW: char = '\u{E8A7}';
    pub const FOCUS: char = '\u{F272}';
    pub const TODO: char = '\u{E9D5}';
    pub const STASH: char = '\u{F0E3}';
    pub const BOLT: char = '\u{E945}';
    pub const SCREEN: char = '\u{E7F4}';
    pub const PLACE: char = '\u{E707}';
    pub const CAST: char = '\u{EC15}';
    pub const PICKER: char = '\u{EF3C}';
    pub const ACCESS: char = '\u{E776}';
    pub const EDIT: char = '\u{E70F}';
    pub const QR: char = '\u{ED14}';
    pub const KEY: char = '\u{E8D7}';
    pub const STOP: char = '\u{E71A}';
    pub const BATTERY: [char; 11] = ['\u{E850}', '\u{E851}', '\u{E852}', '\u{E853}', '\u{E854}', '\u{E855}', '\u{E856}', '\u{E857}', '\u{E858}', '\u{E859}', '\u{E83F}'];
    pub const SAVER: [char; 11] = ['\u{E863}', '\u{E864}', '\u{E865}', '\u{E866}', '\u{E867}', '\u{E868}', '\u{E869}', '\u{E86A}', '\u{E86B}', '\u{EA94}', '\u{EA95}'];
    pub const CHARGING: [char; 11] = ['\u{E85A}', '\u{E85B}', '\u{E85C}', '\u{E85D}', '\u{E85E}', '\u{E85F}', '\u{E860}', '\u{E861}', '\u{E862}', '\u{E83E}', '\u{EA93}'];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    Toggle(bool),
    Radio(bool),
    Slider,
    /// Work that goes on by itself.
    Progress,
    Field,
}

#[derive(Clone)]
pub struct Spot {
    pub r: Rect,
    pub act: Act,
    /// Right click.
    pub alt: Act,
    /// For screen readers.
    pub label: String,
    /// What it shows at the moment, also for them; may change while the button is held.
    pub detail: String,
    pub role: Role,
    /// Corner radius of the hover highlight; `None`: no highlight.
    pub glow: Option<f32>,
    /// A slider's value.
    pub value: f32,
    /// Shown in a bubble while hovering.
    pub tip: Option<String>,
    /// Can be dragged along the bar.
    pub drag: Option<String>,
    /// Something of the stash that can be dragged into other programs.
    pub take: Option<u64>,
    /// The sprite that gives way when this is pressed.
    pub pic: Option<String>,
}

/// A picture that keeps its identity between redraws, so it can glide to its new place.
#[derive(Clone)]
pub struct Sprite {
    pub key: String,
    pub r: Rect,
    pub draw: Drawn,
    /// On its upper right corner.
    pub badge: Option<Badge>,
    /// Grows when the pointer comes near.
    pub magnify: bool,
}
/// What an app wants to say on its icon.
#[derive(Clone)]
pub enum Badge {
    /// Painted by the program.
    Picture(Rc<Bitmap>),
    /// To be painted by us; empty for a plain dot.
    Number(String),
}
impl PartialEq for Badge {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Badge::Picture(a), Badge::Picture(b)) => Rc::ptr_eq(a, b),
            (Badge::Number(a), Badge::Number(b)) => a == b,
            _ => false,
        }
    }
}
impl Badge {
    /// Where it goes on an icon: over the upper right corner and a little beyond, large enough to read a number, small
    /// enough to leave the icon recognisable.
    pub fn place(&self, icon: Rect) -> Rect {
        let n = (icon.w * 0.48).round().max(13.0);
        let (w, h) = match self {
            Badge::Number(t) if t.is_empty() => (n * 0.62, n * 0.62),
            Badge::Number(t) => (n * [1.0, 1.0, 1.25, 1.6][t.len().min(3)], n),
            Badge::Picture(_) => (n, n),
        };
        rect((icon.right() + icon.w * 0.14 - w).round(), (icon.y - icon.w * 0.12).round(), w.round(), h.round())
    }
    pub fn draw(&self, p: &Painter, r: Rect) {
        match self {
            Badge::Picture(b) => p.image_fit(b, r, 1.0),
            Badge::Number(t) => {
                p.fill(r, r.h / 2.0, BADGE);
                p.text(t, r, Ui::style(r.h * 0.66, 700, Color::WHITE, Align::Center));
            }
        }
    }
}
/// The red that programs use for theirs, dark enough for white letters.
const BADGE: Color = smooth_core::color::rgb(0xd92d3a);

#[derive(Clone)]
pub enum Drawn {
    Icon(Rc<Bitmap>, f32),
    /// Name to take a letter from while there is no icon.
    Letter(String),
    Dot(Color),
    /// Text that glides together with its icon.
    Label(String, u16, Color),
    /// The mark of Start.
    Mark,
    /// The same as four plain squares.
    Squares,
    /// Framed inside a 3D Liquid Glass squircle tile (top, bottom, padding ratio).
    Tile(Box<Drawn>, Color, Color, f32),
    /// A miniature 2x2 grid of app icons inside a rounded folder plate.
    Folder(Vec<Option<Rc<Bitmap>>>),
}
impl Drawn {
    /// Whether it is the sign of Start, which turns while that is open.
    pub fn turns(&self) -> bool {
        matches!(self, Drawn::Mark | Drawn::Squares)
    }
}
impl PartialEq for Drawn {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Drawn::Icon(a, x), Drawn::Icon(b, y)) => Rc::ptr_eq(a, b) && x == y,
            (Drawn::Letter(a), Drawn::Letter(b)) => a == b,
            (Drawn::Dot(a), Drawn::Dot(b)) => a == b,
            (Drawn::Label(a, aw, ac), Drawn::Label(b, bw, bc)) => a == b && aw == bw && ac == bc,
            (Drawn::Mark, Drawn::Mark) | (Drawn::Squares, Drawn::Squares) => true,
            (Drawn::Tile(a, t1, b1, p1), Drawn::Tile(b, t2, b2, p2)) => a == b && t1 == t2 && b1 == b2 && p1 == p2,
            (Drawn::Folder(a), Drawn::Folder(b)) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.as_ref().zip(y.as_ref()).map_or(x.is_none() && y.is_none(), |(x, y)| Rc::ptr_eq(x, y))),
            _ => false,
        }
    }
}

/// Everything a view declares besides what it paints.
#[derive(Default, Clone)]
pub struct Out {
    pub spots: Vec<Spot>,
    /// Full cells, including the spaces between shortcuts and the end of the last row.
    pub pin_cells: Vec<Rect>,
    /// Where the scrolled part goes and how tall it is.
    pub body: Option<(Rect, f32)>,
    /// The same for the list of the day.
    pub day: Option<(Rect, f32)>,
    /// Where the wheel turns the leaves of the calendar.
    pub leaves: Option<Rect>,
    pub caret: Option<Rect>,
    /// The selection frame; it glides between places.
    pub ring: Option<(Rect, f32)>,
    pub sprites: Vec<Sprite>,
    pub wave: Option<(Rect, Color)>,
    pub thumbs: Vec<(isize, Rect)>,
    /// Text too long for its place: it scrolls by.
    pub marquee: Option<(Rect, String, TextStyle)>,
    /// A line that changes now and then, as the words of a song do: each gives way to the next.
    pub verse: Option<(Rect, String, TextStyle)>,
    /// What belongs in the middle of the scrolled part.
    pub centre: Option<Rect>,
    /// Text fields: where the text starts, how wide it is, its size.
    pub edits: Vec<(Field, Rect, f32)>,
}
impl Out {
    /// The same on a page of width `w` that is laid out from right to left.
    fn mirror(&mut self, w: f32) {
        let flip = |r: &mut Rect| *r = r.mirror(w);
        self.spots.iter_mut().for_each(|s| flip(&mut s.r));
        self.sprites.iter_mut().for_each(|s| flip(&mut s.r));
        self.thumbs.iter_mut().for_each(|t| flip(&mut t.1));
        self.edits.iter_mut().for_each(|e| flip(&mut e.1));
        self.pin_cells.iter_mut().chain(&mut self.leaves).chain(&mut self.caret).chain(&mut self.centre).for_each(flip);
        self.body.iter_mut().chain(&mut self.day).chain(&mut self.ring).for_each(|b| flip(&mut b.0));
        self.wave.iter_mut().for_each(|w| flip(&mut w.0));
        self.marquee.iter_mut().chain(&mut self.verse).for_each(|t| flip(&mut t.0));
    }
}

pub struct Ui<'a, 'p> {
    pub p: &'a mut Painter<'p>,
    pub st: &'a State,
    pub c: Palette,
    pub out: Out,
    pub ctx: Ctx,
}

/// What depends on the screen the view is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ctx {
    /// How many app buttons fit in the bar.
    pub apps: usize,
    pub monitor: isize,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Normal,
    Quiet,
}

impl<'a, 'p> Ui<'a, 'p> {
    pub fn new(p: &'a mut Painter<'p>, st: &'a State, ctx: Ctx) -> Self {
        p.mirror(st.rtl);
        Ui { p, st, c: st.pal, out: Out::default(), ctx }
    }
    /// What the view declared, where it really is on the page. Until then all places count from the side where one begins to
    /// read; whoever paints afterwards means the real ones too.
    pub fn done(self) -> Out {
        let mut out = self.out;
        if self.p.mirrored() {
            out.mirror(self.p.size.0);
            self.p.mirror(false);
        }
        out
    }
    /// A place inside of `all` that is the same in every language: the digits of a code, the keys of a player.
    pub fn fixed(&self, r: Rect, all: Rect) -> Rect {
        if self.p.mirrored() {
            rect(all.x + all.right() - r.right(), r.y, r.w, r.h)
        } else {
            r
        }
    }
    pub fn style(size: f32, weight: u16, color: Color, align: Align) -> TextStyle {
        TextStyle { size, weight, align, color, wrap: false }
    }
    pub fn text(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Left));
    }
    pub fn center(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Center));
    }
    pub fn right(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Right));
    }
    /// Wrapped text. Returns its height.
    pub fn para(&self, s: &str, r: Rect, size: f32, color: Color) -> f32 {
        let h = self.p.shared().measure(s, size, 400, Some(r.w)).1;
        self.p.text(s, rect(r.x, r.y, r.w, h.min(r.h) + 1.0), TextStyle { size, weight: 400, align: Align::Left, color, wrap: true });
        h
    }
    pub fn card(&self, r: Rect) {
        self.plate(r, 16.0, self.c.card);
    }
    /// A shape with a faint fill: a card, a field, a key.
    pub fn plate(&self, r: Rect, radius: f32, col: Color) {
        plate(self.p, &self.c, r, radius, col);
    }
    /// The same for the one that is on.
    pub fn chosen(&self, r: Rect, radius: f32, strength: f32) {
        match self.c.edge {
            Some(_) => self.p.stroke(r.inset(1.0, 1.0), radius - 1.0, 2.0, self.c.accent),
            None => self.p.fill(r, radius, self.c.accent.alpha(strength)),
        }
    }
    /// The same in the colour of a song, fading towards the end of the line.
    pub fn wash(&self, r: Rect, radius: f32, tint: Color, to: f32) {
        match self.c.edge {
            Some(_) => self.plate(r, radius, self.c.card),
            None => self.p.fill_gradient(r, radius, &[(0.0, tint.alpha(0.26)), (1.0, tint.alpha(to))], true),
        }
    }
    /// Make an area clickable.
    pub fn spot(&mut self, r: Rect, label: &str, glow: f32, act: Act) -> &mut Spot {
        self.out.spots.push(Spot {
            r,
            act,
            alt: Act::None,
            label: label.into(),
            detail: String::new(),
            role: Role::Button,
            glow: Some(glow),
            value: 0.0,
            tip: None,
            drag: None,
            take: None,
            pic: None,
        });
        self.out.spots.last_mut().unwrap()
    }
    pub fn icon_button(&mut self, r: Rect, glyph: char, label: &str, act: Act) -> &mut Spot {
        self.p.icon(glyph, r, 15.0, self.c.dim);
        let s = self.spot(r, label, r.h / 2.0, act);
        // Without words on it, it says them when pointed at.
        s.tip = Some(label.into());
        s
    }
    pub fn button(&mut self, r: Rect, glyph: Option<char>, label: &str, kind: Kind, act: Act) -> &mut Spot {
        let (bg, fg) = match kind {
            Kind::Primary => (self.c.accent, self.c.on_accent),
            Kind::Normal => (self.c.track, self.c.text),
            Kind::Quiet => (Color::BLACK.alpha(0.0), self.c.dim),
        };
        let q = (r.h / 2.0).min(14.0);
        if kind == Kind::Normal {
            self.plate(r, q, bg);
        } else {
            self.p.fill(r, q, bg);
        }
        match glyph {
            Some(gl) if label.is_empty() => self.p.icon(gl, r, 14.0, fg),
            Some(gl) => {
                let w = self.p.measure(label, 13.0, 600) + 22.0;
                let mut row = r.center(w.min(r.w - 12.0), r.h);
                self.p.icon(gl, row.cut_left(16.0), 14.0, fg);
                row.cut_left(6.0);
                self.text(label, row, 13.0, 600, fg);
            }
            None => self.center(label, r.inset(8.0, 0.0), 13.0, 600, fg),
        }
        self.spot(r, label, q, act)
    }
    /// The whole row is interactive. Padding positions only the switch itself.
    pub fn toggle(&mut self, r: Rect, pad: f32, radius: f32, on: bool, label: &str, act: Act) {
        self.draw_toggle(r, pad, on);
        self.spot(r, label, radius, act).role = Role::Toggle(on);
    }
    fn draw_toggle(&self, r: Rect, pad: f32, on: bool) {
        let t = rect(r.right() - pad - 42.0, r.cy() - 12.0, 42.0, 24.0);
        if on {
            self.p.fill(t, 12.0, self.c.accent);
        } else {
            self.plate(t, 12.0, self.c.track);
        }
        let x = if on { t.right() - 12.0 } else { t.x + 12.0 };
        self.p.circle(x, t.cy(), 8.5, if on { self.c.on_accent } else { self.c.dim });
    }
    /// A thick slider with an icon inside.
    pub fn slider(&mut self, r: Rect, value: f32, glyph: Option<char>, label: &str, slide: Slide) -> &mut Spot {
        let v = value.clamp(0.0, 1.0);
        let q = r.h / 2.0;
        self.plate(r, q, self.c.track);
        let fill = rect(r.x, r.y, (r.h + (r.w - r.h) * v).max(r.h), r.h);
        self.p.fill(fill, q, self.c.accent);
        if let Some(gl) = glyph {
            self.p.icon(gl, rect(r.x, r.y, r.h, r.h), (r.h * 0.44).min(17.0), self.c.on_accent);
        }
        let s = self.spot(r, label, q, Act::Slide(slide));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
        s
    }
    pub fn segments(&mut self, r: Rect, items: &[(String, bool, Act)]) {
        self.plate(r, 12.0, self.c.well);
        let (back, ink) = if self.c.edge.is_some() { (self.c.accent, self.c.on_accent) } else { (self.c.raised, self.c.text) };
        // Equal parts, unless one of the texts needs more. Then the others give of what they have to spare.
        let mut left = r.inset(3.0, 3.0);
        let need: Vec<f32> = items.iter().map(|i| self.p.measure(&i.0, 12.5, 600) + 10.0).collect();
        let n = items.len() as f32;
        let even = (left.w - 3.0 * (n - 1.0)) / n;
        let spare = even - need.iter().sum::<f32>() / n;
        let fair = spare < 0.0 || need.iter().all(|w| *w <= even);
        for ((label, on, act), need) in items.iter().zip(need) {
            let cell = left.cut_left(if fair { even } else { need + spare });
            left.cut_left(3.0);
            if *on {
                self.p.fill(cell, 9.5, back);
            }
            self.center(label, cell.inset(4.0, 0.0), 12.5, if *on { 600 } else { 400 }, if *on { ink } else { self.c.dim });
            let s = self.spot(cell, label, 9.5, act.clone());
            s.role = Role::Radio(*on);
        }
    }
    pub fn field(&mut self, r: Rect, f: Field, placeholder: &str, glyph: Option<char>, size: f32) {
        let on = self.st.field == Some(f);
        let q = (r.h / 2.0).min(14.0);
        self.plate(r, q, if on { self.c.raised } else { self.c.well });
        if on && self.c.edge.is_some() {
            self.chosen(r, q, 0.0);
        }
        let mut a = r.inset(14.0, 0.0);
        if let Some(gl) = glyph {
            self.p.icon(gl, a.cut_left(18.0), 15.0, self.c.dim);
            a.cut_left(8.0);
        }
        let s = self.spot(r, placeholder, 14.0, Act::Field(f));
        s.role = Role::Field;
        s.glow = None;
        // A plus adds what was typed, like Enter. An input method has to finish its word first.
        if glyph == Some(g::ADD) && self.st.drafts.get(&f).is_some_and(|t| !t.text.trim().is_empty() && !t.composing()) {
            let side = r.h - 8.0;
            self.spot(rect(r.x + 23.0, r.cy(), 0.0, 0.0).center(side, side), placeholder, side / 2.0, Act::Submit(f));
        }
        self.edit(a, f, placeholder, size);
    }
    /// The text of a field, its selection, inline IME composition and caret.
    pub fn edit(&mut self, mut a: Rect, f: Field, placeholder: &str, size: f32) {
        let empty = Default::default();
        let t = self.st.drafts.get(&f).unwrap_or(&empty);
        let on = self.st.field == Some(f);
        let secret = self.st.masked(f);
        let mask = |s: String| if secret { "•".repeat(s.chars().count()) } else { s };
        let shown = mask(if on { t.display_text() } else { t.text.clone() });
        // Keep the folder title centred during edits, including selection and IME text.
        let (sh, rtl) = (self.p.shared(), starts_rtl(&shown));
        let wide = sh.typed(&shown, size, 400, rtl);
        if f == Field::FolderName {
            let pad = ((a.w - if shown.is_empty() { self.p.measure(placeholder, size, 400) } else { wide }) / 2.0).max(0.0);
            a.cut_left(pad);
        }
        if shown.is_empty() {
            self.text(placeholder, a, size, 400, self.c.faint);
        }
        // From where the text begins in the field, which is its right edge in a mirrored layout.
        let mirrored = self.p.mirrored();
        let left = sh.caret_at(&shown, size, 400, if on { t.display_caret() } else { t.caret }, rtl);
        let caret = if mirrored { wide - left } else { left };
        let pieces = |range| {
            let all = sh.pieces(&shown, size, 400, range, rtl).into_iter();
            all.map(|(l, r)| if mirrored { (wide - r, wide - l) } else { (l, r) }).collect::<Vec<_>>()
        };
        let preedit = on.then(|| t.preedit_range()).flatten();
        let marked = if on && preedit.is_none() { pieces(t.selection()) } else { vec![] };
        // Keep the caret in view.
        let shift = (caret - a.w + 4.0).max(0.0);
        self.out.edits.push((f, rect(a.x - shift, a.y, a.w + shift, a.h), size));
        self.p.clip(a.inset(-1.0, 0.0));
        for (l, r) in marked {
            self.p.fill(rect(a.x + l - shift, a.cy() - size * 0.75, r - l, size * 1.5), 4.0, self.c.accent.alpha(0.35));
        }
        if !shown.is_empty() {
            self.p.typed(&shown, rect(a.x - shift, a.y, wide, a.h), size, 400, self.c.text, rtl);
        }
        for (l, r) in preedit.map(pieces).unwrap_or_default() {
            let y = a.cy() + size * 0.65;
            self.p.fill(rect(a.x + l - shift, y, (r - l).max(2.0), 1.5), 0.75, self.c.accent.alpha(0.85));
        }
        self.p.unclip();
        if on {
            self.out.caret = Some(rect(a.x + caret - shift, a.cy() - size * 0.7, 1.6, size * 1.4));
        }
    }
    /// Draw an app or file picture, or its first letter until it arrives.
    pub fn picture(&self, i: &IconRef, r: Rect) {
        // Out of sight there is no need to load anything either.
        if !self.p.sees(r) {
            return;
        }
        let (k, b) = match i {
            IconRef::Glyph(gl) => return self.p.icon(*gl, r, r.h * 0.56, self.c.text),
            IconRef::App(k) => (k, self.st.app_icon(k)),
            IconRef::File(k) => (k, self.st.icon(k)),
        };
        match b {
            Some(b) => self.p.image_fit(&b, r, 1.0),
            None => letter(self.p, &self.c, &self.st.app_name(k), r),
        }
    }
    /// The title of a notification, and the website it comes from. A website writes the title itself, but not its address, so
    /// a long title never pushes that out.
    pub fn headline(&self, title: &str, site: Option<&str>, r: Rect, size: f32) {
        let Some(site) = site else { return self.text(title, r, size, 600, self.c.text) };
        let wide = |s: &str| self.p.measure(s, 11.5, 400).ceil() + 2.0;
        let w = wide(site).min(r.w * 0.5);
        let mut site = site.to_string();
        // The end of an address tells whose it is.
        while wide(&site) > w && !site.contains(' ') && site.chars().count() > 2 {
            site = format!("…{}", site.chars().skip(2).collect::<String>());
        }
        let t = (self.p.measure(title, size, 600).ceil() + 2.0).min(r.w - w - 8.0);
        self.text(title, rect(r.x, r.y, t, r.h), size, 600, self.c.text);
        self.text(&site, rect(r.x + t + 8.0, r.y + 1.0, w, r.h), 11.5, 400, self.c.dim);
    }
    /// Who a notification is from: their picture with the app in the corner, or just the app.
    pub fn sender(&self, n: &smooth_platform::notify::Note, r: Rect) {
        let draw = |r: Rect| {
            if !self.p.sees(r) {
                return;
            }
            if n.aumid.is_empty() {
                return self.p.icon(g::BELL, r, r.h * 0.56, self.c.text);
            }
            let k = self.st.sender(n);
            match self.st.app_icon(&k) {
                Some(b) => self.p.image_fit(&b, r, 1.0),
                None => {
                    let name = if n.app.is_empty() { self.st.app_name(&k) } else { n.app.clone() };
                    letter(self.p, &self.c, &name, r)
                }
            }
        };
        match n.face.as_ref().filter(|_| self.p.sees(r)).and_then(|f| Some((self.st.icon(&format!("{}{}", crate::icons::FACE, f.path))?, f.round))) {
            Some((b, round)) => {
                self.p.image(&b, r, if round { r.h / 2.0 } else { r.h * 0.26 }, 1.0);
                if !n.aumid.is_empty() {
                    let s = (r.h * 0.5).round();
                    draw(rect(r.right() - s + 3.0, r.bottom() - s + 3.0, s, s));
                }
            }
            None => draw(r),
        }
    }
    pub fn empty(&self, r: Rect, glyph: char, title: &str, sub: &str) {
        let a = r.center(r.w - 40.0, 78.0);
        self.p.icon(glyph, rect(a.x, a.y, a.w, 26.0), 22.0, self.c.faint);
        self.center(title, rect(a.x, a.y + 32.0, a.w, 20.0), 13.0, 600, self.c.dim);
        self.center(sub, rect(a.x, a.y + 52.0, a.w, 18.0), 12.0, 400, self.c.faint);
    }
}

/// In a contrast theme the outline shows the shape, and the fill is the background text is meant for.
fn plate(p: &Painter, c: &Palette, r: Rect, radius: f32, col: Color) {
    match c.edge {
        Some(e) => {
            p.fill(r, radius, c.solid);
            p.stroke(r, radius, 1.0, e);
        }
        None => p.fill(r, radius, col),
    }
}

pub fn letter(p: &Painter, c: &Palette, name: &str, r: Rect) {
    plate(p, c, r, r.h * 0.26, c.track);
    let l: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
    p.text(&l, r, Ui::style(r.h * 0.5, 600, c.dim, Align::Center));
}

/// Samples the outer opaque edge of a smooth circular/rounded icon (such as
/// Discord, Spotify, Slack, etc.) so unknown icons fill the squircle cleanly.
/// Returns `None` for irregular shapes (gears, stars, triangles, diamonds) so
/// their silhouettes never disappear into the tile background.
pub fn icon_tile(img: &Bitmap) -> Option<(Color, Color, f32)> {
    let (w, h) = (img.w, img.h);
    if w < 8 || h < 8 || img.bgra.len() != (w * h * 4) as usize {
        return None;
    }
    let (cx, cy) = ((w - 1) as f32 * 0.5, (h - 1) as f32 * 0.5);
    let mut top_samples: Vec<(u8, u8, u8)> = Vec::with_capacity(16);
    let mut bot_samples: Vec<(u8, u8, u8)> = Vec::with_capacity(16);
    let mut all_samples: Vec<(u8, u8, u8)> = Vec::with_capacity(32);
    let (mut t_min, mut t_max) = (1.0_f32, 0.0_f32);
    for i in 0..32 {
        let ang = i as f32 * std::f32::consts::TAU / 32.0;
        let (dx, dy) = (ang.cos() * cx, ang.sin() * cy);
        for step in 0..=24 {
            let t = 0.98 - step as f32 * 0.02;
            let x = (cx + dx * t).round().clamp(0.0, (w - 1) as f32) as u32;
            let y = (cy + dy * t).round().clamp(0.0, (h - 1) as f32) as u32;
            let idx = ((y * w + x) * 4) as usize;
            let a = img.bgra[idx + 3];
            if a >= 210 {
                let af = a as f32 / 255.0;
                let col = (
                    (img.bgra[idx + 2] as f32 / af).clamp(0.0, 255.0).round() as u8,
                    (img.bgra[idx + 1] as f32 / af).clamp(0.0, 255.0).round() as u8,
                    (img.bgra[idx] as f32 / af).clamp(0.0, 255.0).round() as u8,
                );
                t_min = t_min.min(t);
                t_max = t_max.max(t);
                all_samples.push(col);
                if ang.sin() < 0.0 {
                    top_samples.push(col);
                } else {
                    bot_samples.push(col);
                }
                break;
            }
        }
    }
    // Reject icons that don't fill a smooth, consistent circular/rounded outline (e.g. gears, triangles, logos).
    if all_samples.len() < 28 || (t_max - t_min) > 0.12 {
        return None;
    }
    let dominant = |samples: &[(u8, u8, u8)], min_num: u32, min_den: u32| -> Option<Color> {
        let mut clusters: Vec<(u32, u32, u32, u32)> = Vec::new();
        for (r, g, b) in samples {
            let mut matched = false;
            for c in &mut clusters {
                let (mr, mg, mb) = (c.0 / c.3, c.1 / c.3, c.2 / c.3);
                if mr.abs_diff(*r as u32).max(mg.abs_diff(*g as u32)).max(mb.abs_diff(*b as u32)) <= 36 {
                    c.0 += *r as u32;
                    c.1 += *g as u32;
                    c.2 += *b as u32;
                    c.3 += 1;
                    matched = true;
                    break;
                }
            }
            if !matched {
                clusters.push((*r as u32, *g as u32, *b as u32, 1));
            }
        }
        let best = clusters.into_iter().max_by_key(|c| c.3)?;
        if best.3 * min_den < samples.len() as u32 * min_num {
            return None;
        }
        Some(Color { r: (best.0 / best.3) as f32 / 255.0, g: (best.1 / best.3) as f32 / 255.0, b: (best.2 / best.3) as f32 / 255.0, a: 1.0 })
    };
    if let Some(c) = dominant(&all_samples, 3, 4) {
        return Some((c, c, 0.0));
    }
    let (top, bot) = (dominant(&top_samples, 3, 4)?, dominant(&bot_samples, 3, 4)?);
    Some((top, bot, 0.0))
}

/// Curated tile background colours for well-known apps.
pub fn known_tile(id: &str, name: &str) -> Option<(Color, Color, f32)> {
    use smooth_core::color::rgb;
    let key = format!("{id} {name}").to_ascii_lowercase();
    if key.contains("claude") {
        Some((rgb(0xd97757), rgb(0xc86443), 0.0))
    } else if key.contains("whatsapp") {
        Some((rgb(0x25d366), rgb(0x17a84e), 0.0))
    } else if key.contains("illustrator") {
        Some((rgb(0x330000), rgb(0x1a0000), 0.0))
    } else if key.contains("photoshop") {
        Some((rgb(0x001e36), rgb(0x001020), 0.0))
    } else if key.contains("premiere") || key.contains("after effects") || key.contains("aftereffects") || key.contains("media encoder") {
        Some((rgb(0x00005b), rgb(0x000038), 0.0))
    } else if key.contains("creative cloud") {
        Some((rgb(0xff2b6a), rgb(0x7a3eff), 0.0))
    } else if key.contains("spotify") {
        Some((rgb(0x1ed760), rgb(0x1ed760), 0.0))
    } else if key.contains("discord") {
        Some((rgb(0x5865f2), rgb(0x5865f2), 0.0))
    } else if key.contains("slack") {
        Some((rgb(0xffffff), rgb(0xffffff), 0.0))
    } else if key.contains("skype") {
        Some((rgb(0x00aff0), rgb(0x0093d5), 0.0))
    } else if key.contains("telegram") {
        Some((rgb(0x29a9eb), rgb(0x1b8ec9), 0.0))
    } else if key.contains("steam") {
        // Matches Steam's vertical gradient: deep navy on top, bright teal-blue on bottom.
        Some((rgb(0x0b1628), rgb(0x137bb5), 0.0))
    } else if key.contains("xbox") {
        Some((rgb(0x1ee61e), rgb(0x10a810), 0.0))
    } else if key.contains("notion") {
        Some((rgb(0xffffff), rgb(0xf4f4f4), 0.04))
    } else if key.contains("chatgpt") || key.contains("codex") || key.contains("openai") {
        Some((rgb(0x080808), rgb(0x000000), 0.12))
    } else if key.contains("antigravity") {
        Some((rgb(0x1d2233), rgb(0x10131d), 0.15))
    } else if key.contains("edge") || key.contains("msedge") || key.contains("chrome") || key.contains("google drive") || key.contains("copilot") {
        Some((rgb(0xffffff), rgb(0xf0f4f8), 0.14))
    } else if key.contains("diagnóstico") || key.contains("memory diagnostic") {
        Some((rgb(0xf4f6f9), rgb(0xe2e7ee), 0.12))
    } else if key.contains("microsoft store") || key.contains("icloud") && !key.contains("password") && !key.contains("senha") {
        Some((rgb(0xffffff), rgb(0xf2f4f8), 0.0))
    } else if key.contains("icloud") {
        Some((rgb(0x1a1a1d), rgb(0x0c0c0e), 0.0))
    } else if key.contains("bitwarden") {
        Some((rgb(0x175ddc), rgb(0x1149b5), 0.06))
    } else if key.contains("blip") {
        Some((rgb(0x6814ff), rgb(0x5200e0), 0.0))
    } else if key.contains("click to do") {
        Some((rgb(0x0e86e8), rgb(0x0762ba), 0.0))
    } else if key.contains("counter-strike") {
        Some((rgb(0xe38717), rgb(0xc46d0c), 0.0))
    } else if key.contains("curseforge") || key.contains("yourbrain") || key.contains("slick") || key.contains("perssua") || key.contains("among us") {
        Some((rgb(0x0a0a0a), rgb(0x040404), 0.0))
    } else if key.contains("epic games") || key.contains("medal") || key.contains("tailscale") || key.contains("artlist") {
        Some((rgb(0x1a1a1c), rgb(0x0f0f11), 0.0))
    } else if key.contains("obs studio") || key.contains("droidcam") {
        Some((rgb(0x161618), rgb(0x0a0a0c), 0.0))
    } else if key.contains("teamspeak") || key.contains("dead by daylight") {
        Some((rgb(0x162030), rgb(0x0c121c), 0.0))
    } else if key.contains("disney") {
        Some((rgb(0x041226), rgb(0x086070), 0.0))
    } else if key.contains("flow download") {
        Some((rgb(0x5345a8), rgb(0x3b2f80), 0.0))
    } else if key.contains("malwarebytes") {
        Some((rgb(0x0a53f2), rgb(0x0638c7), 0.0))
    } else if key.contains("minecraft") {
        Some((rgb(0x56a82d), rgb(0x418820), 0.0))
    } else if key.contains("op.gg") {
        Some((rgb(0x6b2cf5), rgb(0x5018cf), 0.0))
    } else if key.contains("streamlabs") {
        Some((rgb(0x80f5d2), rgb(0x5ee0ba), 0.0))
    } else if key.contains("sticky notes") || key.contains("notas autoadesivas") {
        Some((rgb(0xf5d400), rgb(0xe0bc00), 0.0))
    } else if key.contains("powershell") || key.contains("debuggable") {
        Some((rgb(0x2472e6), rgb(0x0d3c88), 0.14))
    } else if key.contains("terminal") {
        Some((rgb(0x2d2d2d), rgb(0x1e1e1e), 0.0))
    } else if key.contains("explorer") || key.contains("explorador") {
        Some((rgb(0xf6f8fb), rgb(0xe1e7ef), 0.14))
    } else if key.contains("settings") || key.contains("immersivecontrolpanel") || key.contains("configurações") {
        Some((rgb(0x555a66), rgb(0x2e323b), 0.14))
    } else {
        None
    }
}

/// Finds the normalized bounding box `(x0, y0, x1, y1)` of opaque pixels so
/// full-bleed Windows icons (like Creative Cloud, CS2, Adobe, etc.) can be
/// trimmed of transparent margins and fill the squircle without double borders.
fn opaque_bounds(img: &Bitmap) -> Option<(f32, f32, f32, f32)> {
    let (w, h) = (img.w, img.h);
    if w < 8 || h < 8 || img.bgra.len() != (w * h * 4) as usize {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0u32, 0u32);
    for y in 0..h {
        let row = (y * w * 4) as usize;
        for x in 0..w {
            if img.bgra[row + (x * 4) as usize + 3] >= 128 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (fx0, fy0) = (x0 as f32 / w as f32, y0 as f32 / h as f32);
    let (fx1, fy1) = ((x1 + 1) as f32 / w as f32, (y1 + 1) as f32 / h as f32);
    // Only trim when there is genuine transparent margin and the shape is roughly square.
    if (fx1 - fx0) < 0.65 || (fy1 - fy0) < 0.65 {
        return None;
    }
    Some((fx0, fy0, fx1, fy1))
}

/// Shared tile resolver used by both the taskbar and Start menu.
pub fn tile_for(id: &str, name: &str, draw: &Drawn, dark: bool) -> (Color, Color, f32) {
    known_tile(id, name)
        .or_else(|| match draw {
            Drawn::Icon(b, _) => icon_tile(b),
            _ => None,
        })
        .unwrap_or_else(|| app_tile(id, name, dark))
}

pub fn app_tile(id: &str, name: &str, _dark: bool) -> (Color, Color, f32) {
    use smooth_core::color::rgb;
    if let Some(t) = known_tile(id, name) {
        return t;
    }
    // Clean macOS-style light glass squircle for transparent icons instead of a heavy dark box.
    (rgb(0xf8fafc), rgb(0xe4e9f0), 0.14)
}

/// Draws a smooth 3D Liquid-Glass-inspired squircle tile matching modern macOS HIG app icons.
pub fn draw_tile(p: &Painter, r: Rect, top: Color, bot: Color, pad: f32, draw_inner: impl FnOnce(Rect, f32)) {
    let rad = (r.h * 0.24).max(4.0);
    p.fill(r.offset(0.0, 0.5), rad, Color::BLACK.alpha(0.08));
    p.fill_gradient(r, rad, &[(0.0, top), (0.5, top.mix(bot, 0.5)), (1.0, bot)], false);
    let inset = r.h * pad;
    let inside = if inset > 0.0 { r.inset(inset, inset) } else { r };
    draw_inner(inside, rad);
    p.fill_gradient(r, rad, &[(0.0, Color::WHITE.alpha(0.10)), (0.36, Color::WHITE.alpha(0.01)), (0.68, Color::BLACK.alpha(0.0)), (1.0, Color::BLACK.alpha(0.10))], false);
    p.stroke(r, rad, 1.0, Color::WHITE.alpha(0.18));
}

pub fn draw_sprite(p: &Painter, c: &Palette, d: &Drawn, r: Rect) {
    match d {
        Drawn::Icon(b, o) => p.image_fit(b, r, *o),
        Drawn::Tile(inner, top, bot, pad) => {
            draw_tile(p, r, *top, *bot, *pad, |inside, rad| match inner.as_ref() {
                Drawn::Icon(b, o) if *pad == 0.0 => match opaque_bounds(b) {
                    Some(bounds) => p.image_crop(b, inside, rad, *o, bounds),
                    None => p.image(b, inside, rad, *o),
                },
                Drawn::Letter(n) => {
                    use smooth_core::color::rgb;
                    let l: String = n.chars().next().unwrap_or('?').to_uppercase().collect();
                    let col = if top.luminance() > 0.45 { rgb(0x181a20) } else { rgb(0xf5f7fa) };
                    p.text(&l, r, Ui::style(r.h * 0.48, 600, col, Align::Center));
                }
                _ => draw_sprite(p, c, inner, inside),
            });
        }
        Drawn::Letter(n) => letter(p, c, n, r),
        Drawn::Folder(icons) => {
            let rad = (r.h * 0.24).max(4.0);
            plate(p, c, r, rad, c.card.mix(c.track, 0.35));
            let s = r.h * 0.34;
            let gap = r.h * 0.08;
            let off = (s + gap) * 0.5;
            let slots = [(-off, -off), (off, -off), (-off, off), (off, off)];
            for (icon, (dx, dy)) in icons.iter().take(4).zip(slots) {
                let q = r.center(s, s).offset(dx, dy);
                match icon {
                    Some(b) => p.image_fit(b, q, 1.0),
                    None => p.fill(q, s * 0.25, c.track),
                }
            }
        }
        Drawn::Dot(col) => p.fill(r, r.h / 2.0, *col),
        Drawn::Label(text, weight, color) => p.text(text, r, Ui::style(12.5, *weight, *color, Align::Left)),
        // Four drops around a point, or four squares; the same in every language.
        Drawn::Mark | Drawn::Squares => {
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let s = r.h * 0.285;
                let q = rect(r.cx() + if dx < 0.0 { -s - 1.0 } else { 1.0 }, r.cy() + if dy < 0.0 { -s - 1.0 } else { 1.0 }, s, s);
                let (round, colour) = match d {
                    Drawn::Squares => (0.0, c.text),
                    _ => (s * 0.38, if (dx * dy > 0.0) != p.mirrored() { c.accent } else { c.accent.mix(c.text, 0.55) }),
                };
                p.fill(q, round, colour);
            }
        }
    }
}

/// `1,5 GB` style, short.
pub fn bytes(n: u64) -> String {
    let n = n as f64;
    let (v, u) = match n {
        n if n >= 1e12 => (n / 1099511627776.0, "TB"),
        n if n >= 1e9 => (n / 1073741824.0, "GB"),
        n if n >= 1e6 => (n / 1048576.0, "MB"),
        _ => (n / 1024.0, "KB"),
    };
    let s = if v >= 100.0 || u == "KB" { format!("{v:.0}") } else { tenths(v) };
    format!("{s} {}", smooth_core::i18n::tr(u))
}
/// With a digit after the point, unless that is a zero: `1.5`, but `80`.
pub fn tenths(v: f64) -> String {
    let s = format!("{v:.1}");
    match s.strip_suffix(".0") {
        Some(whole) => whole.into(),
        None if smooth_core::i18n::decimal_comma() => s.replace('.', ","),
        None => s,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use smooth_core::edit::{Preedit, TextBox};
    use windows::System::DispatcherQueueController;
    use windows::Win32::System::WinRT::*;

    /// Draws views out of sight, to see what they record.
    pub struct Easel {
        pub gfx: Rc<smooth_compose::Gfx>,
        _queue: DispatcherQueueController,
    }
    impl Easel {
        pub fn new() -> Self {
            // Every test has a thread of its own. When the last one that draws ends, Windows unloads the compositor, although some of its
            // own threads are still in it, and a test that takes longer dies with them. Somebody using COM all the time keeps it.
            static STAYS: std::sync::Once = std::sync::Once::new();
            STAYS.call_once(|| {
                let _ = unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() };
            });
            // The compositor wants a queue on its thread.
            let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
            let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
            Self { gfx: smooth_compose::Gfx::new().unwrap(), _queue }
        }
        pub fn draw(&self, st: &State, ctx: Ctx, (w, h): (f32, f32), view: impl FnOnce(&mut Ui)) -> Out {
            let mut out = Out::default();
            let paint = |p: &mut Painter| {
                p.inner(rect(0.0, 0.0, w, h), |p| {
                    let mut ui = Ui::new(p, st, ctx);
                    view(&mut ui);
                    out = ui.done();
                })
            };
            self.gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, paint).unwrap();
            out
        }
    }
    pub fn state() -> State {
        State::new(Default::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None })
    }
    pub fn screen(h: f32) -> Ctx {
        Ctx { apps: 0, monitor: 0, w: 1920.0, h }
    }

    #[test]
    fn the_plus_adds_what_was_typed() {
        let easel = Easel::new();
        let mut st = state();
        // Whether a click on the sign adds, and one on the text beside it.
        let adds = |st: &State, glyph| {
            let out = easel.draw(st, screen(1080.0), (300.0, 40.0), |ui| ui.field(rect(0.0, 0.0, 300.0, 40.0), Field::Agenda, "Add", Some(glyph), 13.0));
            [23.0, 60.0].map(|x| out.spots.iter().rfind(|s| s.r.contains(x, 20.0)).is_some_and(|s| matches!(s.act, Act::Submit(Field::Agenda))))
        };
        assert_eq!(adds(&st, g::ADD), [false, false], "nothing to add yet");
        st.drafts.insert(Field::Agenda, TextBox::new("  "));
        assert_eq!(adds(&st, g::ADD), [false, false]);
        st.drafts.insert(Field::Agenda, TextBox::new("lunch 13:00"));
        assert_eq!(adds(&st, g::ADD), [true, false]);
        assert_eq!(adds(&st, g::SEARCH), [false, false], "only a plus adds");
        // An input method is not done with the word.
        st.drafts.get_mut(&Field::Agenda).unwrap().preedit = Some(Preedit { text: "に".into(), cursor: 1 });
        assert_eq!(adds(&st, g::ADD), [false, false]);
    }
    #[test]
    fn from_right_to_left_all_is_where_it_is_seen() {
        let easel = Easel::new();
        let mut st = state();
        let all = rect(0.0, 0.0, 300.0, 40.0);
        let view = |ui: &mut Ui| {
            let mut a = all;
            ui.spot(a.cut_left(50.0), "first", 8.0, Act::Focus);
            let song = a.cut_right(100.0);
            ui.spot(ui.fixed(rect(song.x, 0.0, 10.0, 40.0), song), "begins", 0.0, Act::Focus);
            ui.out.body = Some((a, 80.0));
        };
        let places = |st: &State| {
            let out = easel.draw(st, screen(1080.0), (300.0, 40.0), view);
            (out.spots[0].r.x, out.spots[1].r.x, out.body.unwrap().0.x)
        };
        assert_eq!(places(&st), (0.0, 200.0, 50.0));
        st.rtl = true;
        assert_eq!(places(&st), (250.0, 0.0, 100.0), "a song still begins on the left of its place");
    }
    #[test]
    fn the_caret_goes_the_way_the_text_is_read() {
        let easel = Easel::new();
        let mut st = state();
        st.field = Some(Field::Agenda);
        let mut caret = |rtl: bool, text: &str, at: usize| {
            let mut t = TextBox::new(text);
            t.place(at, false);
            st.rtl = rtl;
            st.drafts.insert(Field::Agenda, t);
            easel.draw(&st, screen(1080.0), (300.0, 40.0), |ui| ui.edit(rect(0.0, 0.0, 300.0, 40.0), Field::Agenda, "", 13.0)).caret.unwrap()
        };
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.1, "{a} is not {b}");
        for (text, rtl) in [("lunch 13:00", false), ("غداء 13:00", true)] {
            let (n, wide) = (text.chars().count(), sh.typed(text, 13.0, 400, rtl));
            // The first letter is on one side, the end on the other.
            let ends = if rtl { [wide, 0.0] } else { [0.0, wide] };
            near(caret(false, text, 0).x, ends[0]);
            near(caret(false, text, n).x, ends[1]);
            // In a mirrored layout the text stands at the right edge, but is itself what it was.
            near(caret(true, text, 0).right(), 300.0 - wide + ends[0]);
            near(caret(true, text, n).right(), 300.0 - wide + ends[1]);
        }
        // A click puts it back where it stood.
        for (text, rtl) in [("lunch 13:00", false), ("سلام بر همه", true), ("مرحبا", true)] {
            for i in 0..=text.chars().count() {
                assert_eq!(sh.char_at(text, 13.0, 400, sh.caret_at(text, 13.0, 400, i, rtl), rtl), i, "{text}");
            }
            assert_eq!(sh.pieces(text, 13.0, 400, (0, 3), rtl).len(), 1);
        }
        // A name in Latin letters is marked in a piece of its own.
        assert!(sh.pieces("هذا Smooth هنا", 13.0, 400, (2, 6), true).len() > 1);
        assert_eq!(sh.pieces("Smooth", 13.0, 400, (2, 2), false), []);
    }
}
