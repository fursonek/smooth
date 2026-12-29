//! Small things that move on top of painted content. The compositor runs all of them; once
//! started they cost the program nothing. Sizes are physical pixels.
use crate::gfx::{Gfx, Layer};
use crate::glass::{drive, fade, go, go_at, put, single, span, ui_color};
use crate::painter::{Align, TextStyle};
use crate::play::light;
use smooth_motion::{Animated, Spring};
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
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

/// Let a visual go on up or down as fast as it was pushed, in pixels per second.
pub fn push(v: &impl Interface, y: f32, speed: f32, s: Spring) -> Result<()> {
    let v: CompositionObject = v.cast()?;
    let a = v.Compositor()?.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetInitialVelocity(speed)?;
    a.SetFinalValue(&single(y)?)?;
    v.StartAnimation(h!("Offset.Y"), &a)
}

/// A rounded outline or highlight that glides from place to place.
pub struct Frame {
    pub visual: ShapeVisual,
    geo: CompositionRoundedRectangleGeometry,
    shape: CompositionSpriteShape,
    line: f32,
    /// Where it stands, and until when it can be seen if it is on its way out.
    at: Cell<Option<(Rect, Option<Instant>)>>,
}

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
        let f = Frame { visual, geo, shape, line, at: Cell::new(None) };
        f.color(gfx, col)?;
        Ok(f)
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
        self.at.get().filter(|a| a.1.is_none()).map(|a| a.0)
    }
    /// The same, or where it is just fading.
    pub fn seen(&self) -> Option<Rect> {
        self.at.get().filter(|a| a.1.is_none_or(|end| Instant::now() < end)).map(|a| a.0)
    }
    /// Glides when it can be seen, otherwise appears in place.
    pub fn go(&self, r: Rect, radius: f32, on: Option<Spring>, time: Duration) -> Result<()> {
        let (was, shown) = (self.seen(), self.at().is_some());
        self.at.set(Some((r, None)));
        if !shown {
            fade(&self.visual, None, 1.0, time, Duration::ZERO)?;
        }
        if was == Some(r) {
            return Ok(());
        }
        let i = self.line / 2.0;
        let a = r.inset(i, i);
        let q = (radius - i).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        self.geo.SetCornerRadius(v2(q, q))?;
        match on.filter(|_| was.is_some()) {
            Some(k) => self.shape_to(a, k)?,
            None => {
                self.geo.SetOffset(v2(a.x, a.y))?;
                self.geo.SetSize(v2(a.w, a.h))?;
                Self::parts(a).into_iter().try_for_each(|(n, v)| put(&self.geo, n, v))?;
            }
        }
        Ok(())
    }
    fn shape_to(&self, a: Rect, on: Spring) -> Result<()> {
        Self::parts(a).into_iter().try_for_each(|(n, v)| go(&self.geo, n, None, v, Some(on), Duration::ZERO))
    }
    fn parts(a: Rect) -> [(&'static HSTRING, f32); 4] {
        [(h!("Offset.X"), a.x), (h!("Offset.Y"), a.y), (h!("Size.X"), a.w), (h!("Size.Y"), a.h)]
    }
    /// Draw in by `by` under a finger, and out again with 0.
    pub fn squeeze(&self, by: f32, on: Option<Spring>) -> Result<()> {
        let i = self.line / 2.0 + by;
        match (self.at(), on) {
            (Some(r), Some(s)) => self.shape_to(r.inset(i, i), s),
            _ => Ok(()),
        }
    }
    pub fn hide(&self, time: Duration) -> Result<()> {
        self.hide_after(time, Duration::ZERO)
    }
    /// Wait a little before it fades: on the way over the gap to the next place it should not blink.
    pub fn hide_after(&self, time: Duration, wait: Duration) -> Result<()> {
        let Some((r, end)) = self.at.get() else { return Ok(()) };
        let gone = Instant::now() + wait + time;
        if end.is_some_and(|t| t <= gone) {
            return Ok(());
        }
        self.at.set(Some((r, Some(gone))));
        fade(&self.visual, None, 0.0, time, wait)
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
    _text: Layer,
    _mask: Layer,
}
impl Marquee {
    /// `rtl`: the text is read from right to left, so it begins there and passes the other way.
    pub fn new(gfx: &Rc<Gfx>, r: Rect, scale: f32, text: &str, style: TextStyle, rtl: bool) -> Result<Marquee> {
        let c = &gfx.compositor;
        // The edge where it begins lies before the text, so its first letter is whole at rest.
        const SOFT: f32 = 8.0;
        let r = rect(if rtl { r.x } else { r.x - SOFT * scale }, r.y, r.w + SOFT * scale, r.h);
        let one = gfx.shared.measure(text, style.size, style.weight, None).0.ceil() + 36.0;
        let (w, h) = (r.w / scale, r.h / scale);
        let line = gfx.layer()?;
        line.paint(one + w, h, scale, |p| {
            p.mirror(rtl);
            p.text(text, rect(SOFT, 0.0, one, h), style);
            p.text(text, rect(SOFT + one, 0.0, one, h), style);
        })?;
        let mask = gfx.layer()?;
        mask.paint(w, h, scale, |p| {
            let white = Color::WHITE;
            p.mirror(rtl);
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
        let away = -(one * scale).round();
        let (from, to) = if rtl { (away, 0.0) } else { (0.0, away) };
        a.InsertKeyFrame(0.0, from)?;
        a.InsertKeyFrame(rest / (rest + go), from)?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &linear)?;
        a.SetDuration(span(Duration::from_secs_f32(rest + go)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        line.brush().StartAnimation(h!("Offset.X"), &a)?;
        Ok(Marquee { visual, _text: line, _mask: mask })
    }
}

/// One line of text that gives way to the next: the old one rises and fades while the new one comes up into its place.
pub struct Verse {
    pub visual: ContainerVisual,
    line: Option<Layer>,
    /// The one on its way out, kept until the next takes its turn.
    gone: Option<Layer>,
}
impl Verse {
    pub fn new(gfx: &Gfx, r: Rect) -> Result<Verse> {
        let c = &gfx.compositor;
        let visual = c.CreateContainerVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        visual.SetClip(&c.CreateInsetClip()?)?;
        Ok(Verse { visual, line: None, gone: None })
    }
    /// `on` and `time` are the way it moves and fades; without a spring the text is simply replaced. `rtl`: as `Painter::mirror`.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, gfx: &Rc<Gfx>, scale: f32, text: &str, style: TextStyle, rtl: bool, on: Option<Spring>, time: Duration) -> Result<()> {
        let size = self.visual.Size()?;
        let kids = self.visual.Children()?;
        let new = gfx.layer()?;
        new.paint(size.X / scale, size.Y / scale, scale, |p| {
            p.mirror(rtl);
            p.text(text, p.area(), style)
        })?;
        if let Some(old) = self.gone.take() {
            kids.Remove(&old.visual)?;
        }
        let far = (size.Y * 0.7).round();
        let moves = on.filter(|_| self.line.is_some());
        if let Some(old) = self.line.take() {
            if moves.is_some() {
                go(&old.visual, h!("Offset.Y"), None, -far, moves, Duration::ZERO)?;
                fade(&old.visual, None, 0.0, time, Duration::ZERO)?;
                self.gone = Some(old);
            } else {
                kids.Remove(&old.visual)?;
            }
        }
        kids.InsertAtTop(&new.visual)?;
        if moves.is_some() {
            go(&new.visual, h!("Offset.Y"), Some(far), 0.0, moves, Duration::ZERO)?;
            fade(&new.visual, Some(0.0), 1.0, time, Duration::ZERO)?;
        }
        self.line = Some(new);
        Ok(())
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

/// How far the pointer reaches: icons near it grow. One per bar.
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
    /// Let a visual centred at `x` (in the lens' coordinates) grow up to `max` times. `down`: the icons stand below each
    /// other, and `x` is a height.
    pub fn attach(&self, v: &Visual, reach: f32, max: f32, down: bool) -> Result<()> {
        let c = v.Compositor()?;
        let d = if down { 'Y' } else { 'X' };
        let near = format!("Max(0, 1 - Abs(this.Target.Offset.{d} + this.Target.Size.{d} / 2 - l.x) / r)");
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1)")))?;
        e.SetReferenceParameter(h!("l"), &self.props)?;
        e.SetScalarParameter(h!("r"), reach)?;
        e.SetScalarParameter(h!("m"), max - 1.0)?;
        v.StartAnimation(h!("Scale"), &e)
    }
    pub fn follow(&self, x: f32) -> Result<()> {
        self.props.InsertScalar(h!("x"), x)
    }
    /// 1 while the pointer is over the bar, 0 otherwise.
    pub fn strength(&self, k: f32, time: Duration) -> Result<()> {
        let c = self.props.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, k)?;
        a.SetDuration(span(time.max(Duration::from_millis(1))))?;
        self.props.StartAnimation(h!("k"), &a)
    }
}

/// Visual palette for the inline GPU volume ribbon and its floating level capsule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RibbonStyle {
    pub accent: Color,
    pub solid: Color,
    pub text: Color,
    pub dim: Color,
    pub rim: Color,
    pub dark: bool,
}

const RIBBON_BAR_H: f32 = 4.5;
const RIBBON_SCRIM_H: f32 = 7.0;
const RIBBON_SCRIM_PAD: f32 = 2.5;
const RIBBON_BEAD_D: f32 = 5.6;
const RIBBON_GLOW_D: f32 = 14.0;
const CHIP_W: f32 = 62.0;
const CHIP_H: f32 = 23.0;
const CHIP_GAP: f32 = 6.0;
const CHIP_DRIFT: f32 = 7.0;

/// Snappy springs tuned independently of Calm mode so wheel feedback feels instant and fluid.
const RIBBON_VALUE_SPRING: Spring = Spring::new(34.0, 0.84);
const RIBBON_MORPH_SPRING: Spring = Spring::new(36.0, 0.78);
const RIBBON_EDGE_SPRING: Spring = Spring::new(38.0, 0.54);
const RIBBON_BEAD_SPRING: Spring = Spring::new(32.0, 0.56);

fn ease_out(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(v2(0.16, 1.0), v2(0.3, 1.0))
}
fn ease_in(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(v2(0.4, 0.0), v2(0.8, 1.0))
}

fn anim_to(o: &impl Interface, name: &HSTRING, to: f32, time: Duration, ease: CubicBezierEasingFunction) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    if time.is_zero() {
        return put(&o, name, to);
    }
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
    a.SetDuration(span(time))?;
    o.StartAnimation(name, &a)
}

/// GPU-composited volume ribbon riding along the bottom of the media pill with a magnetic
/// floating percentage capsule driven by the same compositor spring.
pub struct VolRibbon {
    /// Mounted inside the pill's clipped content container.
    pub ribbon: ContainerVisual,
    /// Mounted inside the pill's unclipped above container.
    pub chip: ContainerVisual,
    props: CompositionPropertySet,
    value: Animated,
    bar: ContainerVisual,
    scrim_shape: CompositionSpriteShape,
    track_shape: CompositionSpriteShape,
    fill_shape: CompositionSpriteShape,
    glow: SpriteVisual,
    bead: ShapeVisual,
    bead_shape: CompositionSpriteShape,
    chip_layer: Layer,
    chip_key: Option<(i32, char, Color, bool)>,
    style: RibbonStyle,
    scale: f32,
    pill_w: f32,
    pill_h: f32,
    span_x0: f32,
    span_x1: f32,
    chip_above: bool,
    shown: bool,
}

impl VolRibbon {
    #[allow(clippy::too_many_arguments)]
    pub fn new(gfx: &Rc<Gfx>, pill_w: f32, pill_h: f32, span_x0: f32, span_x1: f32, scale: f32, chip_above: bool, style: RibbonStyle) -> Result<VolRibbon> {
        let c = &gfx.compositor;
        let k = scale;
        let cy = (pill_h - 3.5) * k;
        let x0 = span_x0 * k;
        let pw = pill_w * k;
        let track_w = (span_x1 - span_x0).max(24.0) * k;
        let center_x = ((span_x0 + span_x1) * 0.5) * k;
        let bar_h = RIBBON_BAR_H * k;
        let bar_r = bar_h / 2.0;
        let scrim_h = RIBBON_SCRIM_H * k;
        let scrim_r = scrim_h / 2.0;
        let scrim_pad = RIBBON_SCRIM_PAD * k;
        let bead_d = RIBBON_BEAD_D * k;
        let bead_r = bead_d / 2.0;
        let glow_d = RIBBON_GLOW_D * k;
        let glow_r = glow_d / 2.0;
        let chip_w = CHIP_W * k;
        let chip_h = CHIP_H * k;

        let props = c.CreatePropertySet()?;
        props.InsertScalar(h!("v"), 0.0)?;
        props.InsertScalar(h!("x0"), x0)?;
        props.InsertScalar(h!("w"), track_w)?;
        props.InsertScalar(h!("pw"), pw)?;
        props.InsertScalar(h!("nudge"), 0.0)?;

        let ribbon = c.CreateContainerVisual()?;
        ribbon.SetSize(v2(pw, pill_h * k))?;
        ribbon.SetOpacity(0.0)?;

        let scrim_vis = c.CreateShapeVisual()?;
        scrim_vis.SetSize(v2(pw, pill_h * k))?;
        let scrim_geo = c.CreateRoundedRectangleGeometry()?;
        scrim_geo.SetOffset(v2(x0 - scrim_pad, cy - scrim_h / 2.0))?;
        scrim_geo.SetSize(v2(track_w + scrim_pad * 2.0, scrim_h))?;
        scrim_geo.SetCornerRadius(v2(scrim_r, scrim_r))?;
        let scrim_off = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector2(p.x0 - {scrim_pad}, {})", cy - scrim_h / 2.0)))?;
        scrim_off.SetReferenceParameter(h!("p"), &props)?;
        scrim_geo.StartAnimation(h!("Offset"), &scrim_off)?;
        let scrim_sz = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector2(p.w + {}, {scrim_h})", scrim_pad * 2.0)))?;
        scrim_sz.SetReferenceParameter(h!("p"), &props)?;
        scrim_geo.StartAnimation(h!("Size"), &scrim_sz)?;
        let scrim_shape = c.CreateSpriteShapeWithGeometry(&scrim_geo)?;
        scrim_vis.Shapes()?.Append(&scrim_shape)?;
        ribbon.Children()?.InsertAtTop(&scrim_vis)?;

        let bar = c.CreateContainerVisual()?;
        bar.SetSize(v2(pw, pill_h * k))?;
        bar.SetCenterPoint(v3(center_x, cy))?;
        bar.SetScale(Vector3 { X: 1.0, Y: 0.45, Z: 1.0 })?;
        ribbon.Children()?.InsertAtTop(&bar)?;

        let track_vis = c.CreateShapeVisual()?;
        track_vis.SetSize(v2(pw, pill_h * k))?;
        let track_geo = c.CreateRoundedRectangleGeometry()?;
        track_geo.SetOffset(v2(x0, cy - bar_h / 2.0))?;
        track_geo.SetSize(v2(track_w, bar_h))?;
        track_geo.SetCornerRadius(v2(bar_r, bar_r))?;
        let track_off = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector2(p.x0, {})", cy - bar_h / 2.0)))?;
        track_off.SetReferenceParameter(h!("p"), &props)?;
        track_geo.StartAnimation(h!("Offset"), &track_off)?;
        let track_sz = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector2(p.w, {bar_h})")))?;
        track_sz.SetReferenceParameter(h!("p"), &props)?;
        track_geo.StartAnimation(h!("Size"), &track_sz)?;
        let track_shape = c.CreateSpriteShapeWithGeometry(&track_geo)?;
        track_vis.Shapes()?.Append(&track_shape)?;
        bar.Children()?.InsertAtTop(&track_vis)?;

        let fill_vis = c.CreateShapeVisual()?;
        fill_vis.SetSize(v2(pw, pill_h * k))?;
        let fill_geo = c.CreateRoundedRectangleGeometry()?;
        fill_geo.SetOffset(v2(x0, cy - bar_h / 2.0))?;
        fill_geo.SetSize(v2(0.0, bar_h))?;
        fill_geo.SetCornerRadius(v2(bar_r, bar_r))?;
        let fill_off = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector2(p.x0, {})", cy - bar_h / 2.0)))?;
        fill_off.SetReferenceParameter(h!("p"), &props)?;
        fill_geo.StartAnimation(h!("Offset"), &fill_off)?;
        let fill_expr = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector2(Clamp(p.w * p.v, 0, p.w), {bar_h})")))?;
        fill_expr.SetReferenceParameter(h!("p"), &props)?;
        fill_geo.StartAnimation(h!("Size"), &fill_expr)?;
        let fill_shape = c.CreateSpriteShapeWithGeometry(&fill_geo)?;
        fill_vis.Shapes()?.Append(&fill_shape)?;
        bar.Children()?.InsertAtTop(&fill_vis)?;

        let glow = c.CreateSpriteVisual()?;
        glow.SetSize(v2(glow_d, glow_d))?;
        glow.SetCenterPoint(v3(glow_r, glow_r))?;
        glow.SetScale(Vector3 { X: 0.0, Y: 0.0, Z: 1.0 })?;
        let glow_expr = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(p.x0 + Clamp(p.w * p.v, 0, p.w) - {glow_r}, {}, 0)", cy - glow_r)))?;
        glow_expr.SetReferenceParameter(h!("p"), &props)?;
        glow.StartAnimation(h!("Offset"), &glow_expr)?;
        bar.Children()?.InsertAtTop(&glow)?;

        let bead = c.CreateShapeVisual()?;
        bead.SetSize(v2(bead_d, bead_d))?;
        bead.SetCenterPoint(v3(bead_r, bead_r))?;
        bead.SetScale(Vector3 { X: 0.0, Y: 0.0, Z: 1.0 })?;
        let bead_geo = c.CreateEllipseGeometry()?;
        bead_geo.SetCenter(v2(bead_r, bead_r))?;
        bead_geo.SetRadius(v2(bead_r, bead_r))?;
        let bead_shape = c.CreateSpriteShapeWithGeometry(&bead_geo)?;
        bead.Shapes()?.Append(&bead_shape)?;
        let bead_expr = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(p.x0 + Clamp(p.w * p.v, 0, p.w) - {bead_r}, {}, 0)", cy - bead_r)))?;
        bead_expr.SetReferenceParameter(h!("p"), &props)?;
        bead.StartAnimation(h!("Offset"), &bead_expr)?;
        bar.Children()?.InsertAtTop(&bead)?;

        let chip = c.CreateContainerVisual()?;
        chip.SetSize(v2(chip_w, chip_h))?;
        chip.SetCenterPoint(v3(chip_w / 2.0, chip_h / 2.0))?;
        chip.SetOpacity(0.0)?;
        chip.SetScale(Vector3 { X: 0.86, Y: 0.86, Z: 1.0 })?;
        let rest_y = chip_rest_y(pill_h, chip_above, k);
        let drift = if chip_above { CHIP_DRIFT * k } else { -CHIP_DRIFT * k };
        chip.SetOffset(v3(0.0, rest_y + drift))?;
        let chip_x_expr = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Clamp(p.x0 + p.w * p.v - {}, 0, Max(0, p.pw - {chip_w})) + p.nudge", chip_w / 2.0)))?;
        chip_x_expr.SetReferenceParameter(h!("p"), &props)?;
        chip.StartAnimation(h!("Offset.X"), &chip_x_expr)?;

        let chip_layer = gfx.layer()?;
        let shadow = c.CreateDropShadow()?;
        shadow.SetMask(chip_layer.brush())?;
        shadow.SetBlurRadius(11.0 * k)?;
        shadow.SetOffset(v3(0.0, 3.0 * k))?;
        shadow.SetOpacity(if style.dark { 0.42 } else { 0.24 })?;
        chip_layer.visual.SetShadow(&shadow)?;
        chip.Children()?.InsertAtTop(&chip_layer.visual)?;

        let mut r = VolRibbon {
            ribbon,
            chip,
            props,
            value: Animated::new(0.0),
            bar,
            scrim_shape,
            track_shape,
            fill_shape,
            glow,
            bead,
            bead_shape,
            chip_layer,
            chip_key: None,
            style,
            scale: k,
            pill_w,
            pill_h,
            span_x0,
            span_x1,
            chip_above,
            shown: false,
        };
        r.apply_style(c, style)?;
        Ok(r)
    }

    fn apply_style(&mut self, c: &Compositor, style: RibbonStyle) -> Result<()> {
        self.style = style;
        let scrim = style.solid.alpha(if style.dark { 0.80 } else { 0.86 });
        let track = if style.dark { Color::WHITE.alpha(0.20) } else { Color::BLACK.alpha(0.14) };
        let bead_col = if style.dark { Color::WHITE.alpha(0.96) } else { Color::WHITE };
        self.scrim_shape.SetFillBrush(&c.CreateColorBrushWithColor(ui_color(scrim))?)?;
        self.track_shape.SetFillBrush(&c.CreateColorBrushWithColor(ui_color(track))?)?;
        self.fill_shape.SetFillBrush(&c.CreateColorBrushWithColor(ui_color(style.accent))?)?;
        self.glow.SetBrush(&light(c, style.accent.alpha(if style.dark { 0.56 } else { 0.40 }))?)?;
        self.bead_shape.SetFillBrush(&c.CreateColorBrushWithColor(ui_color(bead_col))?)?;
        if !style.dark {
            self.bead_shape.SetStrokeBrush(&c.CreateColorBrushWithColor(ui_color(style.accent.alpha(0.55)))?)?;
            self.bead_shape.SetStrokeThickness(1.0 * self.scale)?;
        } else {
            self.bead_shape.SetStrokeThickness(0.0)?;
        }
        Ok(())
    }

    /// Resize smoothly whenever the media pill expands or collapses (for example on hover keys).
    pub fn layout(&mut self, pill_w: f32, pill_h: f32, span_x0: f32, span_x1: f32, chip_above: bool, spring: Option<Spring>) -> Result<()> {
        if (self.pill_w - pill_w).abs() < 0.25 && (self.pill_h - pill_h).abs() < 0.25 && (self.span_x0 - span_x0).abs() < 0.25 && (self.span_x1 - span_x1).abs() < 0.25 && self.chip_above == chip_above
        {
            return Ok(());
        }
        self.pill_w = pill_w;
        self.pill_h = pill_h;
        self.span_x0 = span_x0;
        self.span_x1 = span_x1;
        self.chip_above = chip_above;
        let k = self.scale;
        let pw = pill_w * k;
        let x0 = span_x0 * k;
        let track_w = (span_x1 - span_x0).max(24.0) * k;
        let center_x = ((span_x0 + span_x1) * 0.5) * k;
        let cy = (pill_h - 3.5) * k;
        self.ribbon.SetSize(v2(pw, pill_h * k))?;
        self.bar.SetSize(v2(pw, pill_h * k))?;
        self.bar.SetCenterPoint(v3(center_x, cy))?;
        let follow = spring.filter(|_| self.shown);
        match follow {
            Some(s) => {
                go(&self.props, h!("x0"), None, x0, Some(s), Duration::ZERO)?;
                go(&self.props, h!("w"), None, track_w, Some(s), Duration::ZERO)?;
                go(&self.props, h!("pw"), None, pw, Some(s), Duration::ZERO)?;
            }
            None => {
                self.props.InsertScalar(h!("x0"), x0)?;
                self.props.InsertScalar(h!("w"), track_w)?;
                self.props.InsertScalar(h!("pw"), pw)?;
                put(&self.props, h!("x0"), x0)?;
                put(&self.props, h!("w"), track_w)?;
                put(&self.props, h!("pw"), pw)?;
            }
        }
        let rest_y = chip_rest_y(pill_h, chip_above, k);
        let drift = if chip_above { CHIP_DRIFT * k } else { -CHIP_DRIFT * k };
        go(&self.chip, h!("Offset.Y"), None, if self.shown { rest_y } else { rest_y + drift }, follow, Duration::ZERO)
    }

    /// Show or retarget the ribbon and magnetic capsule. `bump`: `1` up, `-1` down, `0` silent sync.
    pub fn show(&mut self, gfx: &Rc<Gfx>, v: f32, glyph: char, style: RibbonStyle, reduced: bool, bump: i32, edge_hit: i32) -> Result<()> {
        let v = v.clamp(0.0, 1.0);
        let c = gfx.compositor.clone();
        if self.style != style {
            self.apply_style(&c, style)?;
        }
        let pct = (v * 100.0).round() as i32;
        if self.chip_key != Some((pct, glyph, style.accent, style.dark)) || self.chip_layer.stale() {
            paint_chip(&self.chip_layer, self.scale, pct, glyph, style)?;
            self.chip_key = Some((pct, glyph, style.accent, style.dark));
        }

        let now = Instant::now();
        let was_shown = self.shown;
        self.shown = true;
        let k = self.scale;
        let rest_y = chip_rest_y(self.pill_h, self.chip_above, k);
        let val_spring = (!reduced && was_shown).then_some(RIBBON_VALUE_SPRING);

        // First appearance snaps the fill to the true level so it never sweeps from 0% unnecessarily.
        if !was_shown || reduced {
            self.value = Animated::new(v);
            self.props.InsertScalar(h!("v"), v)?;
            put(&self.props, h!("v"), v)?;
        } else {
            drive(&c, &self.props, h!("v"), &mut self.value, v, val_spring, now)?;
        }

        let bead_target = if v > 0.004 { 1.0 } else { 0.0 };
        if !was_shown {
            if reduced {
                put(&self.ribbon, h!("Opacity"), 1.0)?;
                put(&self.bar, h!("Scale.Y"), 1.0)?;
                put(&self.chip, h!("Opacity"), 1.0)?;
                put(&self.chip, h!("Offset.Y"), rest_y)?;
                for s in [h!("Scale.X"), h!("Scale.Y")] {
                    put(&self.chip, s, 1.0)?;
                    put(&self.bead, s, bead_target)?;
                    put(&self.glow, s, bead_target)?;
                }
            } else {
                let drift = if self.chip_above { CHIP_DRIFT * k } else { -CHIP_DRIFT * k };
                anim_to(&self.ribbon, h!("Opacity"), 1.0, Duration::from_millis(95), ease_out(&c)?)?;
                go(&self.bar, h!("Scale.Y"), Some(0.45), 1.0, Some(RIBBON_MORPH_SPRING), Duration::ZERO)?;
                anim_to(&self.chip, h!("Opacity"), 1.0, Duration::from_millis(110), ease_out(&c)?)?;
                go(&self.chip, h!("Offset.Y"), Some(rest_y + drift), rest_y, Some(RIBBON_MORPH_SPRING), Duration::ZERO)?;
                for s in [h!("Scale.X"), h!("Scale.Y")] {
                    go(&self.chip, s, Some(0.86), 1.0, Some(RIBBON_MORPH_SPRING), Duration::ZERO)?;
                    go(&self.bead, s, Some(0.25 * bead_target), bead_target, Some(RIBBON_MORPH_SPRING), Duration::ZERO)?;
                    go(&self.glow, s, Some(0.25 * bead_target), bead_target, Some(RIBBON_MORPH_SPRING), Duration::ZERO)?;
                }
            }
        } else if !reduced {
            let pop = (bump != 0 && bead_target > 0.5).then_some(3.8);
            for s in [h!("Scale.X"), h!("Scale.Y")] {
                go_at(&self.bead, s, None, bead_target, Some(RIBBON_BEAD_SPRING), Duration::ZERO, pop)?;
                go_at(&self.glow, s, None, bead_target, Some(RIBBON_BEAD_SPRING), Duration::ZERO, pop.map(|p| p * 0.7))?;
            }
            if bump != 0 {
                for s in [h!("Scale.X"), h!("Scale.Y")] {
                    go_at(&self.chip, s, None, 1.0, Some(RIBBON_BEAD_SPRING), Duration::ZERO, Some(1.1))?;
                }
            }
        } else {
            for s in [h!("Scale.X"), h!("Scale.Y")] {
                put(&self.bead, s, bead_target)?;
                put(&self.glow, s, bead_target)?;
            }
        }

        if edge_hit != 0 && !reduced {
            let kick = edge_hit as f32 * 185.0 * k;
            go_at(&self.props, h!("nudge"), None, 0.0, Some(RIBBON_EDGE_SPRING), Duration::ZERO, Some(kick))?;
            go_at(&self.bar, h!("Scale.X"), None, 1.0, Some(RIBBON_EDGE_SPRING), Duration::ZERO, Some(0.55))?;
        }
        Ok(())
    }

    pub fn hide(&mut self, reduced: bool) -> Result<()> {
        if !self.shown {
            return Ok(());
        }
        self.shown = false;
        let k = self.scale;
        let rest_y = chip_rest_y(self.pill_h, self.chip_above, k);
        let drift = if self.chip_above { CHIP_DRIFT * k } else { -CHIP_DRIFT * k };
        if reduced {
            put(&self.ribbon, h!("Opacity"), 0.0)?;
            put(&self.chip, h!("Opacity"), 0.0)?;
            put(&self.chip, h!("Offset.Y"), rest_y + drift)?;
            return Ok(());
        }
        let c = self.ribbon.Compositor()?;
        let out = Duration::from_millis(230);
        anim_to(&self.ribbon, h!("Opacity"), 0.0, out, ease_in(&c)?)?;
        anim_to(&self.bar, h!("Scale.Y"), 0.45, out, ease_in(&c)?)?;
        anim_to(&self.chip, h!("Opacity"), 0.0, out, ease_in(&c)?)?;
        anim_to(&self.chip, h!("Offset.Y"), rest_y + drift, out, ease_in(&c)?)?;
        for s in [h!("Scale.X"), h!("Scale.Y")] {
            anim_to(&self.chip, s, 0.88, out, ease_in(&c)?)?;
        }
        Ok(())
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }
}

fn chip_rest_y(pill_h: f32, above: bool, k: f32) -> f32 {
    if above {
        -(CHIP_H + CHIP_GAP) * k
    } else {
        (pill_h + CHIP_GAP) * k
    }
}

fn paint_chip(layer: &Layer, scale: f32, pct: i32, glyph: char, style: RibbonStyle) -> Result<()> {
    layer.paint(CHIP_W, CHIP_H, scale, |p| {
        let a = rect(0.5, 0.5, CHIP_W - 1.0, CHIP_H - 1.0);
        let r = (CHIP_H - 1.0) / 2.0;
        p.fill(a, r, style.solid.alpha(if style.dark { 0.88 } else { 0.92 }));
        p.fill_gradient(a, r, &[(0.0, Color::WHITE.alpha(if style.dark { 0.13 } else { 0.45 })), (0.48, Color::WHITE.alpha(0.0))], false);
        p.stroke(a, r, 1.0, style.rim.alpha(if style.dark { 0.45 } else { 0.65 }));
        let icon_col = if pct <= 0 { style.dim } else { style.accent };
        let text_col = if pct <= 0 { style.dim } else { style.text };
        p.icon(glyph, rect(6.5, 0.0, 16.0, CHIP_H), 11.5, icon_col);
        p.text(&format!("{pct}%"), rect(21.5, 0.0, CHIP_W - 28.0, CHIP_H), TextStyle { size: 11.5, weight: 600, color: text_col, align: Align::Center, wrap: false });
    })
}
