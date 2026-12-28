//! Small things that move on top of painted content. The compositor runs all of them; once
//! started they cost the program nothing. Sizes are physical pixels.
use crate::gfx::{Gfx, Layer};
use crate::glass::{fade, go, put, span, ui_color};
use crate::painter::TextStyle;
use smooth_motion::Spring;
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// Move a visual to a place, on a spring or at once.
pub fn glide(v: &impl Interface, x: f32, y: f32, on: Option<Spring>) -> Result<()> {
    let v: Visual = v.cast()?;
    match on {
        Some(s) => {
            go(&v, h!("Offset.X"), None, x, Some(s), Duration::ZERO)?;
            go(&v, h!("Offset.Y"), None, y, Some(s), Duration::ZERO)
        }
        None => {
            v.SetOffset(v3(x, y))?;
            put(&v, h!("Offset.X"), x)?;
            put(&v, h!("Offset.Y"), y)
        }
    }
}

/// A rounded outline or highlight that glides from place to place.
pub struct Frame {
    pub visual: ShapeVisual,
    geo: CompositionRoundedRectangleGeometry,
    shape: CompositionSpriteShape,
    line: f32,
    at: Cell<Option<Rect>>,
    /// Holds its place while a lens decides how much larger it is drawn.
    base: Option<CompositionPropertySet>,
}
const PLACE: [&HSTRING; 4] = [h!("Offset.X"), h!("Offset.Y"), h!("Size.X"), h!("Size.Y")];
const BASE: [&HSTRING; 4] = [h!("x"), h!("y"), h!("w"), h!("h")];
const ROUND: &HSTRING = h!("q");

impl Frame {
    /// `line`: thickness of the outline; 0 for a filled highlight.
    pub fn new(gfx: &Gfx, area: (f32, f32), line: f32, col: Color) -> Result<Frame> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(area.0, area.1))?;
        visual.SetOpacity(0.0)?;
        let geo = c.CreateRoundedRectangleGeometry()?;
        let shape = c.CreateSpriteShapeWithGeometry(&geo)?;
        if line > 0.0 {
            shape.SetStrokeThickness(line)?;
        }
        visual.Shapes()?.Append(&shape)?;
        let f = Frame { visual, geo, shape, line, at: Cell::new(None), base: None };
        f.color(gfx, col)?;
        Ok(f)
    }
    /// From now on it grows and moves with what is in it, `pad` away from that on every side. It may get `room`
    /// larger than its area.
    pub fn magnified(mut self, lens: &Lens, by: Growth, pad: f32, room: f32) -> Result<Frame> {
        let c = self.visual.Compositor()?;
        let base = c.CreatePropertySet()?;
        for n in BASE {
            base.InsertScalar(n, 0.0)?;
        }
        base.InsertScalar(ROUND, 0.0)?;
        let area = self.visual.Size()?;
        self.visual.SetOffset(v3(0.0, -room))?;
        self.visual.SetSize(v2(area.X, area.Y + room * 2.0))?;
        let (more, shift) = (by.at("(g.x + g.w / 2)"), by.shift);
        for (name, e) in [
            (h!("Offset"), format!("Vector2(g.x - (g.w - {pad} * 2) * {more} / 2, g.y + {room} + l.k * {shift} - (g.h - {pad} * 2) * {more} / 2)")),
            (h!("Size"), format!("Vector2(g.w + (g.w - {pad} * 2) * {more}, g.h + (g.h - {pad} * 2) * {more})")),
            // As round as it is meant to be when it is large, and a circle as long as it is too small for that.
            (h!("CornerRadius"), format!("Vector2(1, 1) * Min(g.q, Min(g.w + (g.w - {pad} * 2) * {more}, g.h + (g.h - {pad} * 2) * {more}) / 2)")),
        ] {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
            e.SetReferenceParameter(h!("g"), &base)?;
            lens.bind(&e)?;
            self.geo.StartAnimation(name, &e)?;
        }
        self.base = Some(base);
        Ok(self)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        if self.line > 0.0 {
            self.shape.SetStrokeBrush(&b)
        } else {
            self.shape.SetFillBrush(&b)
        }
    }
    pub fn at(&self) -> Option<Rect> {
        self.at.get()
    }
    /// Glides when it is already showing, otherwise appears in place.
    pub fn go(&self, r: Rect, radius: f32, on: Option<Spring>, time: Duration) -> Result<()> {
        let was = self.at.replace(Some(r));
        if was == Some(r) {
            return Ok(());
        }
        let i = self.line / 2.0;
        let a = r.inset(i, i);
        let q = (radius - i).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        match &self.base {
            Some(b) => b.InsertScalar(ROUND, radius)?,
            None => self.geo.SetCornerRadius(v2(q, q))?,
        }
        match on.filter(|_| was.is_some()) {
            Some(k) => self.shape_to(a, k)?,
            None => {
                if self.base.is_none() {
                    self.geo.SetOffset(v2(a.x, a.y))?;
                    self.geo.SetSize(v2(a.w, a.h))?;
                }
                let (o, parts) = self.parts(a)?;
                parts.into_iter().try_for_each(|(n, v)| put(&o, n, v))?;
            }
        }
        if was.is_none() {
            fade(&self.visual, None, 1.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
    fn shape_to(&self, a: Rect, on: Spring) -> Result<()> {
        let (o, parts) = self.parts(a)?;
        parts.into_iter().try_for_each(|(n, v)| go(&o, n, None, v, Some(on), Duration::ZERO))
    }
    /// What holds the four numbers of its place, and their names there.
    fn parts(&self, a: Rect) -> Result<(CompositionObject, [(&'static HSTRING, f32); 4])> {
        let (o, n) = match &self.base {
            Some(b) => (b.cast()?, BASE),
            None => (self.geo.cast()?, PLACE),
        };
        Ok((o, [(n[0], a.x), (n[1], a.y), (n[2], a.w), (n[3], a.h)]))
    }
    /// Draw in by `by` under a finger, and out again with 0.
    pub fn squeeze(&self, by: f32, on: Option<Spring>) -> Result<()> {
        let i = self.line / 2.0 + by;
        match (self.at.get(), on) {
            (Some(r), Some(s)) => self.shape_to(r.inset(i, i), s),
            _ => Ok(()),
        }
    }
    pub fn hide(&self, time: Duration) -> Result<()> {
        if self.at.take().is_some() {
            fade(&self.visual, None, 0.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
}

/// Bars that dance to the music.
pub struct Wave {
    pub visual: ShapeVisual,
    props: CompositionPropertySet,
    shapes: Vec<CompositionSpriteShape>,
}
const BAR: [&HSTRING; 5] = [h!("a"), h!("b"), h!("c"), h!("d"), h!("e")];

impl Wave {
    pub fn new(gfx: &Gfx, r: Rect, col: Color) -> Result<Wave> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        let props = c.CreatePropertySet()?;
        let step = r.w / BAR.len() as f32;
        let w = (step * 0.62).round().max(2.0);
        let mut shapes = vec![];
        for (i, n) in BAR.iter().enumerate() {
            props.InsertScalar(n, 0.0)?;
            let geo = c.CreateRoundedRectangleGeometry()?;
            geo.SetCornerRadius(v2(w / 2.0, w / 2.0))?;
            let x = (i as f32 * step + (step - w) / 2.0).round();
            let tall = format!("({w} + ({} - {w}) * p.{n})", r.h);
            for (name, e) in [(h!("Size"), format!("Vector2({w}, {tall})")), (h!("Offset"), format!("Vector2({x}, ({} - {tall}) / 2)", r.h))] {
                let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
                e.SetReferenceParameter(h!("p"), &props)?;
                geo.StartAnimation(name, &e)?;
            }
            let s = c.CreateSpriteShapeWithGeometry(&geo)?;
            visual.Shapes()?.Append(&s)?;
            shapes.push(s);
        }
        let w = Wave { visual, props, shapes };
        w.color(gfx, col)?;
        Ok(w)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        self.shapes.iter().try_for_each(|s| s.SetFillBrush(&b))
    }
    /// Loudness of each bar, 0–1; it is reached in `time`.
    pub fn set(&self, levels: &[f32; 5], time: Duration) -> Result<()> {
        let c = self.props.Compositor()?;
        for (n, v) in BAR.iter().zip(levels) {
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, v.clamp(0.0, 1.0), &c.CreateLinearEasingFunction()?)?;
            a.SetDuration(span(time))?;
            self.props.StartAnimation(n, &a)?;
        }
        Ok(())
    }
}

/// A line of text too long for its place, passing by with soft edges.
pub struct Marquee {
    pub visual: SpriteVisual,
    text: Layer,
    _mask: Layer,
}
impl Marquee {
    /// Stay where it has got to.
    pub fn stop(&self) -> Result<()> {
        self.text.brush().StopAnimation(h!("Offset.X"))
    }
    pub fn new(gfx: &Rc<Gfx>, r: Rect, scale: f32, text: &str, style: TextStyle) -> Result<Marquee> {
        let c = &gfx.compositor;
        // The edge on the left lies before the text, so its first letter is whole at rest.
        const SOFT: f32 = 8.0;
        let r = rect(r.x - SOFT * scale, r.y, r.w + SOFT * scale, r.h);
        let one = gfx.shared.measure(text, style.size, style.weight, None).0.ceil() + 36.0;
        let (w, h) = (r.w / scale, r.h / scale);
        let line = gfx.layer()?;
        line.paint(one + w, h, scale, |p| {
            p.text(text, rect(SOFT, 0.0, one, h), style);
            p.text(text, rect(SOFT + one, 0.0, one, h), style);
        })?;
        let mask = gfx.layer()?;
        mask.paint(w, h, scale, |p| {
            let white = Color::WHITE;
            p.fill_gradient(p.area(), 0.0, &[(0.0, white.alpha(0.0)), (SOFT / w, white), (0.9, white), (1.0, white.alpha(0.0))], true)
        })?;
        let b = c.CreateMaskBrush()?;
        b.SetSource(line.brush())?;
        b.SetMask(mask.brush())?;
        let visual = c.CreateSpriteVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        visual.SetBrush(&b)?;
        // Rest, pass by, rest again.
        let a = c.CreateScalarKeyFrameAnimation()?;
        let linear = c.CreateLinearEasingFunction()?;
        let (rest, go) = (3.0, one / 32.0);
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrame(rest / (rest + go), 0.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, -(one * scale).round(), &linear)?;
        a.SetDuration(span(Duration::from_secs_f32(rest + go)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        line.brush().StartAnimation(h!("Offset.X"), &a)?;
        Ok(Marquee { visual, text: line, _mask: mask })
    }
}

/// Let a strip of scrolled content fade out at the edges of its view instead of being cut off.
/// `scroller` moves the strips, `y` is the strip's place on it, `view` and `total` are heights.
pub fn soft_edges(gfx: &Gfx, strip: &Layer, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32) -> Result<()> {
    let c = &gfx.compositor;
    let g = c.CreateLinearGradientBrush()?;
    g.SetMappingMode(CompositionMappingMode::Absolute)?;
    g.SetStartPoint(v2(0.0, 0.0))?;
    g.SetEndPoint(v2(0.0, view))?;
    let expr = |e: String| -> Result<ExpressionAnimation> {
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
        e.SetReferenceParameter(h!("s"), scroller)?;
        Ok(e)
    };
    // Nothing fades at an end that has been reached.
    let top = format!("Clamp(-s.Offset.Y, 0, {soft}) / {view}");
    let bottom = format!("1 - Clamp({total} - {view} + s.Offset.Y, 0, {soft}) / {view}");
    for (a, at) in [(0.0, None), (1.0, Some(top)), (1.0, Some(bottom)), (0.0, None)] {
        let last = g.ColorStops()?.Size()? == 3;
        let s = c.CreateColorGradientStopWithOffsetAndColor(last as u8 as f32, ui_color(Color::WHITE.alpha(a)))?;
        if let Some(e) = at {
            s.StartAnimation(h!("Offset"), &expr(e)?)?;
        }
        g.ColorStops()?.Append(&s)?;
    }
    g.StartAnimation(h!("Offset"), &expr(format!("Vector2(0, -s.Offset.Y - {y})"))?)?;
    let b = c.CreateMaskBrush()?;
    b.SetSource(strip.brush())?;
    b.SetMask(&g)?;
    strip.visual.SetBrush(&b)
}

/// The blinking line in a text field.
pub struct Caret {
    pub visual: SpriteVisual,
}
impl Caret {
    pub fn new(gfx: &Gfx, col: Color) -> Result<Caret> {
        let visual = gfx.compositor.CreateSpriteVisual()?;
        visual.SetBrush(&gfx.compositor.CreateColorBrushWithColor(ui_color(col))?)?;
        Ok(Caret { visual })
    }
    /// Every move starts the blink over, so it is always visible while typing.
    pub fn place(&self, r: Rect) -> Result<()> {
        self.visual.SetOffset(v3(r.x.round(), r.y.round()))?;
        self.visual.SetSize(v2(r.w.max(1.0).round(), r.h.round()))?;
        let c = self.visual.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        let step = c.CreateStepEasingFunctionWithStepCount(1)?;
        a.InsertKeyFrame(0.0, 1.0)?;
        a.InsertKeyFrameWithEasingFunction(0.5, 0.0, &step)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &step)?;
        a.SetDuration(span(Duration::from_millis(1060)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        self.visual.StartAnimation(h!("Opacity"), &a)
    }
}

/// What a lens does to things. Sizes are physical pixels.
#[derive(Clone, Copy, Debug)]
pub struct Growth {
    /// So much of their size is added to all of them,
    pub all: f32,
    /// and so much to the one right under the pointer.
    pub more: f32,
    /// How far from the pointer that begins.
    pub reach: f32,
    /// How far down they go meanwhile.
    pub shift: f32,
}
/// Growth falls off from a round top, so that nothing jerks when the pointer passes a middle, and fades out
/// slowly. This part of the reach is round.
const SOFT: f32 = 1.0 / 16.0;
impl Growth {
    /// The same as the formula, for something `far` from the pointer.
    pub fn of(&self, far: f32) -> f32 {
        let soft = self.reach * SOFT;
        let near = (1.0 - (far.hypot(soft) - soft) / self.reach).max(0.0);
        self.all + self.more * near * near
    }
    /// What is added to something with its middle at `x`, as a formula in which `l` is the lens.
    fn at(&self, x: &str) -> String {
        let Growth { all, more, reach, .. } = self;
        let soft = reach * SOFT;
        format!("(l.k * ({all} + {more} * Square(Max(0, 1 - (Sqrt(Square({x} - l.x) + {soft} * {soft}) - {soft}) / {reach}))))")
    }
}

/// While the pointer is over a bar its icons grow, and those near it a little more. One per bar.
pub struct Lens {
    pub props: CompositionPropertySet,
}
impl Lens {
    pub fn new(gfx: &Gfx) -> Result<Lens> {
        let props = gfx.compositor.CreatePropertySet()?;
        props.InsertScalar(h!("x"), 0.0)?;
        props.InsertScalar(h!("k"), 0.0)?;
        Ok(Lens { props })
    }
    /// Let a visual grow around its centre point. Where it is counts in the coordinates of the lens.
    pub fn attach(&self, v: &Visual, by: Growth) -> Result<()> {
        let more = by.at("(this.Target.Offset.X + this.Target.Size.X / 2)");
        let e = v.Compositor()?.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(1 + {more}, 1 + {more}, 1)")))?;
        self.bind(&e)?;
        v.StartAnimation(h!("Scale"), &e)
    }
    /// Let a visual go down by `y` while the lens is at work.
    pub fn shift(&self, v: &Visual, y: f32) -> Result<()> {
        let e = v.Compositor()?.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(0, l.k * {y}, 0)")))?;
        self.bind(&e)?;
        v.StartAnimation(h!("Offset"), &e)
    }
    /// Let `l` in a formula be this lens.
    pub(crate) fn bind(&self, e: &ExpressionAnimation) -> Result<()> {
        e.SetReferenceParameter(h!("l"), &self.props)
    }
    pub fn follow(&self, x: f32) -> Result<()> {
        self.props.InsertScalar(h!("x"), x)
    }
    /// 1 while the pointer is over the bar, 0 otherwise.
    pub fn strength(&self, k: f32, on: Option<Spring>) -> Result<()> {
        go(&self.props, h!("k"), None, k, on, Duration::ZERO)
    }
}
