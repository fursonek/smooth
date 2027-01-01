//! Record upstream view drawing operations in logical coordinates. The shell
//! paints these lists with Cairo and Pango, and owns native icons and clones.
use serde_json::{json, Value};
use smooth_core::{color::Color, rect, Rect};
use std::{
    cell::RefCell,
    ffi::{c_void, CString},
    ptr::NonNull,
    rc::Rc,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub align: Align,
    pub color: Color,
    pub wrap: bool,
}
#[derive(Clone, Debug)]
pub struct Bitmap {
    pub key: String,
    pub w: u32,
    pub h: u32,
}
impl Bitmap {
    #[cfg(test)]
    pub fn new(w: u32, h: u32, _data: Vec<u8>) -> Rc<Self> {
        Self::named("test", w, h)
    }
    pub fn named(key: &str, w: u32, h: u32) -> Rc<Self> {
        Rc::new(Self { key: key.into(), w, h })
    }
}

// Only runtime libraries are required. Reuse a private Pango layout on the
// daemon thread, at the same absolute font sizes used by the shell.
type P = *mut c_void;
#[link(name = "libpangocairo-1.0.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn pango_cairo_font_map_get_default() -> P;
}
#[link(name = "libgobject-2.0.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn g_object_unref(p: P);
}
#[link(name = "libpango-1.0.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn pango_font_map_add_font_file(map: P, path: *const libc::c_char, error: P) -> libc::c_int;
    fn pango_context_set_round_glyph_positions(context: P, round: libc::c_int);
    fn pango_font_map_create_context(p: P) -> P;
    fn pango_layout_new(context: P) -> P;
    fn pango_font_description_new() -> P;
    fn pango_font_description_free(p: P);
    fn pango_font_description_set_family(p: P, name: *const libc::c_char);
    fn pango_font_description_set_weight(p: P, weight: i32);
    fn pango_font_description_set_absolute_size(p: P, size: f64);
    fn pango_layout_set_font_description(layout: P, d: P);
    fn pango_layout_set_text(layout: P, text: *const u8, n: i32);
    fn pango_layout_set_width(layout: P, w: i32);
    fn pango_layout_set_wrap(layout: P, mode: i32);
    fn pango_layout_get_baseline(layout: P) -> i32;
    fn pango_layout_get_size(layout: P, w: *mut i32, h: *mut i32);
}
// Keep registration private to the two renderers. A cached older Shell
// module has no bundled fonts and must use the same system face for metrics.
pub fn bundled_fonts() -> bool {
    static READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *READY.get_or_init(|| {
        if std::env::var_os("SMOOTH_NATIVE_TYPE").is_none() {
            return false;
        }
        let Ok(exe) = std::env::current_exe() else { return false };
        ["selawk.ttf", "selawksb.ttf", "selawkb.ttf"].iter().all(|file| {
            let path = exe.with_file_name(file);
            let Ok(name) = CString::new(path.as_os_str().as_encoded_bytes()) else { return false };
            // SAFETY: Pango borrows the live NUL-terminated path for this call.
            unsafe { pango_font_map_add_font_file(pango_cairo_font_map_get_default(), name.as_ptr(), std::ptr::null_mut()) != 0 }
        })
    })
}

pub fn family_name(requested: &str) -> &str {
    if !requested.is_empty() {
        requested
    } else if bundled_fonts() {
        "Selawik"
    } else {
        "Ubuntu Sans"
    }
}

// Layout uses interface units. Rasterize at the final size, including text
// advances, so the compositor never has to stretch an already painted font.
pub fn density(size: f32) -> f32 {
    size / 100.
}
pub struct Shared {
    pub scale: f32,
    layout: NonNull<c_void>,
    font: NonNull<c_void>,
    pub family: String,
}
impl Drop for Shared {
    fn drop(&mut self) {
        unsafe {
            g_object_unref(self.layout.as_ptr());
            pango_font_description_free(self.font.as_ptr());
        }
    }
}
impl Shared {
    pub fn baseline(&self, s: &str, size: f32, weight: u16) -> f32 {
        let (_, h) = self.measure(s, size, weight, None);
        unsafe { pango_layout_get_baseline(self.layout.as_ptr()) as f32 / (1024. * self.scale) - h * 0.5 }
    }
    pub fn typed(&self, s: &str, size: f32, weight: u16, _rtl: bool) -> f32 {
        self.measure(s, size, weight, None).0
    }
    pub fn new(family: &str) -> Self {
        let family = family_name(family).replace('\0', "");
        let name = CString::new(family.clone()).unwrap();
        unsafe {
            let context = pango_font_map_create_context(pango_cairo_font_map_get_default());
            if bundled_fonts() {
                pango_context_set_round_glyph_positions(context, 0);
            }
            let layout = NonNull::new(pango_layout_new(context)).expect("Pango layout");
            g_object_unref(context);
            let font = NonNull::new(pango_font_description_new()).unwrap();
            pango_font_description_set_family(font.as_ptr(), name.as_ptr());
            pango_layout_set_wrap(layout.as_ptr(), 2);
            Self { layout, font, family, scale: 1. }
        }
    }
    pub fn measure(&self, s: &str, size: f32, weight: u16, wrap: Option<f32>) -> (f32, f32) {
        let (mut w, mut h) = (0, 0);
        unsafe {
            let (f, l) = (self.font.as_ptr(), self.layout.as_ptr());
            pango_font_description_set_weight(f, weight.into());
            pango_font_description_set_absolute_size(f, (size * self.scale) as f64 * 1024.);
            pango_layout_set_font_description(l, f);
            pango_layout_set_width(l, wrap.map_or(-1, |x| (x.max(1.) * self.scale * 1024.) as i32));
            pango_layout_set_text(l, s.as_ptr(), s.len() as i32);
            pango_layout_get_size(l, &mut w, &mut h);
        }
        (w as f32 / (1024. * self.scale), h as f32 / (1024. * self.scale))
    }
}
pub fn bounds(r: Rect, k: f32) -> [f32; 4] {
    [r.x * k, r.y * k, r.w * k, r.h * k]
}
// Shell centers a symbol's advance box. The bundled face uses a square
// advance even for narrow, left-aligned outlines (Bluetooth, lock, arrows).
// Move only the drawing origin so the visible ink centers on the target.
fn symbol_offset(g: char, size: f32) -> Option<(f32, f32)> {
    static SYMBOLS: std::sync::LazyLock<ttf_parser::Face<'static>> =
        std::sync::LazyLock::new(|| ttf_parser::Face::parse(include_bytes!("../extension/SmoothSymbols.ttf"), 0).expect("bundled symbol font"));
    let id = SYMBOLS.glyph_index(g)?;
    let ink = SYMBOLS.glyph_bounding_box(id)?;
    let advance = SYMBOLS.glyph_hor_advance(id)? as f32;
    let bearing = SYMBOLS.glyph_hor_side_bearing(id)? as f32;
    // Match the raster size in paint.js. Font coordinates increase upwards.
    let k = (size * 1.08).round() / SYMBOLS.units_per_em() as f32;
    let dx = (advance - ink.width() as f32) * 0.5 - bearing;
    let dy = (ink.y_min + ink.y_max - SYMBOLS.ascender() - SYMBOLS.descender()) as f32 * 0.5;
    Some((dx * k, dy * k))
}

pub struct Painter<'a> {
    shared: &'a Shared,
    area: Rect,
    pub size: (f32, f32),
    mirrored: bool,
    verbatim: std::cell::Cell<bool>,
    visible: Rect,
    clips: Vec<Rect>,
    ops: RefCell<Vec<Value>>,
}
impl<'a> Painter<'a> {
    pub fn new(shared: &'a Shared, w: f32, h: f32, visible: Rect) -> Self {
        Self { shared, size: (w, h), mirrored: false, verbatim: false.into(), area: rect(0., 0., w, h), visible, clips: vec![], ops: RefCell::default() }
    }
    pub fn mirror(&mut self, on: bool) {
        self.mirrored = on
    }
    pub fn mirrored(&self) -> bool {
        self.mirrored
    }
    fn at(&self, a: Rect) -> Rect {
        if self.mirrored {
            a.mirror(self.size.0)
        } else {
            a
        }
    }
    pub fn verbatim(&self, draw: impl FnOnce()) {
        let old = self.verbatim.replace(true);
        draw();
        self.verbatim.set(old)
    }
    pub fn typed(&self, s: &str, a: Rect, size: f32, weight: u16, color: Color, _rtl: bool) {
        self.verbatim(|| self.text(s, a, TextStyle { size, weight, color, align: Align::Left, wrap: false }))
    }
    pub fn contours(&self, lines: &[Vec<(f32, f32)>], a: Rect, c: Color) {
        let k = self.shared.scale;
        let a = self.at(a);
        let coords = lines.iter().map(|line| line.iter().map(|(x, y)| [(x + a.x) * k, (y + a.y) * k]).collect::<Vec<_>>()).collect::<Vec<_>>();
        self.push(json!(["contours", coords, c]))
    }
    pub fn finish(self) -> Vec<Value> {
        self.ops.into_inner()
    }
    pub fn area(&self) -> Rect {
        self.area
    }
    pub fn shared(&self) -> &'a Shared {
        self.shared
    }
    pub fn sees(&self, a: Rect) -> bool {
        let b = self.visible;
        a.x < b.right() && a.y < b.bottom() && a.right() > b.x && a.bottom() > b.y
    }
    fn push(&self, op: Value) {
        self.ops.borrow_mut().push(op)
    }
    pub fn fill(&self, a: Rect, q: f32, c: Color) {
        if self.sees(a) && c.a > 0. {
            self.push(json!(["fill", bounds(self.at(a), self.shared.scale), q * self.shared.scale, c]))
        }
    }
    pub fn fill_gradient(&self, a: Rect, q: f32, stops: &[(f32, Color)], horizontal: bool) {
        if self.sees(a) {
            self.push(json!(["gradient", bounds(self.at(a), self.shared.scale), q * self.shared.scale, stops, horizontal]))
        }
    }
    pub fn stroke(&self, a: Rect, q: f32, w: f32, c: Color) {
        if self.sees(a) {
            self.push(json!(["stroke", bounds(self.at(a), self.shared.scale), q * self.shared.scale, c, w * self.shared.scale]))
        }
    }
    pub fn circle(&self, x: f32, y: f32, r: f32, c: Color) {
        self.fill(rect(x - r, y - r, 2. * r, 2. * r), r, c)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&self, x: f32, y: f32, r: f32, w: f32, from: f32, to: f32, c: Color) {
        if to - from > 0.002 && self.sees(rect(x - r, y - r, 2. * r, 2. * r)) {
            self.push(json!(["arc", ([if self.mirrored { self.size.0 - x } else { x }, y, r, w].map(|v| v * self.shared.scale)), from, to, c]))
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn ring(&self, x: f32, y: f32, r: f32, w: f32, value: f32, c: Color, track: Color) {
        self.arc(x, y, r, w, 0., 1., track);
        self.arc(x, y, r, w, 0., value.clamp(0., 1.), c)
    }
    pub fn chart(&self, a: Rect, values: &[f32], w: f32, c: Color, fill: bool) {
        if values.len() > 1 && self.sees(a) {
            self.push(json!(["chart", bounds(self.at(a), self.shared.scale), values, w * self.shared.scale, c, fill]))
        }
    }
    pub fn text(&self, s: &str, a: Rect, t: TextStyle) {
        if self.sees(a) && !s.is_empty() {
            let s = crate::reading::shown(s, if self.verbatim.get() { '0' } else { smooth_core::i18n::zero() }, crate::reading::reads_rtl(s));
            let align = if self.mirrored { 2 - t.align as u8 } else { t.align as u8 };
            self.push(json!(["text", bounds(self.at(a), self.shared.scale), s, t.size * self.shared.scale, t.weight, t.color, align, t.wrap]))
        }
    }
    pub fn measure(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.shared.measure(s, size, weight, None).0
    }
    pub fn height(&self, s: &str, size: f32, weight: u16, w: f32) -> f32 {
        self.shared.measure(s, size, weight, Some(w)).1
    }
    pub fn icon(&self, g: char, a: Rect, size: f32, c: Color) {
        if self.sees(a) {
            let size = size * self.shared.scale;
            let mut target = bounds(self.at(a), self.shared.scale);
            if bundled_fonts() {
                if let Some((dx, dy)) = symbol_offset(g, size) {
                    target[0] += dx;
                    target[1] += dy;
                }
            }
            self.push(json!(["icon", target, g as u32, size, c]))
        }
    }
    pub fn image(&self, b: &Bitmap, a: Rect, q: f32, opacity: f32) {
        if self.sees(a) {
            self.push(json!(["image", bounds(self.at(a), self.shared.scale), b.key, q * self.shared.scale, opacity]))
        }
    }
    pub fn image_fit(&self, b: &Bitmap, a: Rect, opacity: f32) {
        self.image(b, a, 0., opacity)
    }
    pub fn inner(&mut self, r: Rect, draw: impl FnOnce(&mut Painter)) {
        let mut p = Painter::new(self.shared, r.w, r.h, self.visible.offset(-r.x, -r.y));
        draw(&mut p);
        self.push(json!(["inner", bounds(self.at(r), self.shared.scale), p.finish()]));
    }
    pub fn clip(&mut self, a: Rect) {
        let b = self.visible;
        let (x, y) = (b.x.max(a.x), b.y.max(a.y));
        self.clips.push(b);
        self.visible = rect(x, y, (a.right().min(b.right()) - x).max(0.), (a.bottom().min(b.bottom()) - y).max(0.));
        self.push(json!(["clip", bounds(self.at(a), self.shared.scale)]))
    }
    pub fn unclip(&mut self) {
        if let Some(b) = self.clips.pop() {
            self.visible = b;
            self.push(json!(["pop"]))
        }
    }
}

#[cfg(test)]
pub struct Gfx(Shared);
#[cfg(test)]
impl Gfx {
    pub fn fonts() -> Result<Shared, String> {
        Ok(Shared::new(""))
    }
    pub fn new() -> Result<Self, String> {
        Self::fonts().map(Self)
    }
    pub fn offscreen(&self, w: u32, h: u32, _k: f32, draw: impl FnOnce(&mut Painter)) -> Result<Vec<Value>, String> {
        let mut p = Painter::new(&self.0, w as f32, h as f32, rect(0., 0., w as f32, h as f32));
        draw(&mut p);
        Ok(p.finish())
    }
}
