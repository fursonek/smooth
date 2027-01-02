//! Glass that flows: one body and one rim around several shapes. Its outline is worked out for every picture on the
//! screen, so it is only there while pieces come together or apart.
use super::{fall, Backdrop, GlassStyle};
use crate::gfx::Gfx;
use smooth_shapes::color::Palette;
use smooth_shapes::{liquid, rect, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::*;
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED};
use windows::Win32::Graphics::Direct2D::{ID2D1Factory, ID2D1Geometry};
use windows::Win32::System::WinRT::Graphics::Direct2D::{IGeometrySource2DInterop, IGeometrySource2DInterop_Impl};
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// The way to hand a shape of Direct2D to the compositor.
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Outline(ID2D1Geometry);
impl IGeometrySource2D_Impl for Outline_Impl {}
impl IGeometrySource2DInterop_Impl for Outline_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }
    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}

pub struct Liquid {
    gfx: Rc<Gfx>,
    /// Belongs under what is in the pieces, and the rim above that.
    pub body: ContainerVisual,
    pub rim: ShapeVisual,
    sheets: [SpriteVisual; 2],
    /// The wallpaper stays where it is, whatever the shape.
    whole: Option<Vector2>,
    shape: CompositionPathGeometry,
    line: CompositionPathGeometry,
    /// One for each piece. They lie under the body, so only their outer part can be seen.
    shadows: Vec<SpriteVisual>,
    fall: (f32, (f32, f32)),
    /// What has been drawn last.
    was: RefCell<(Vec<(Rect, f32)>, f32)>,
}

impl Liquid {
    pub fn new(gfx: &Rc<Gfx>, (w, h): (f32, f32), s: &GlassStyle, p: &Palette) -> Result<Liquid> {
        let (c, size) = (&gfx.compositor, Vector2 { X: w, Y: h });
        let (body, inner) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let shape = c.CreatePathGeometry()?;
        inner.SetSize(size)?;
        inner.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        let sheets = [c.CreateSpriteVisual()?, c.CreateSpriteVisual()?];
        sheets[0].SetBrush(&s.behind(c, p)?)?;
        sheets[1].SetBrush(&fall(c, p.tint)?)?;
        for v in &sheets {
            inner.Children()?.InsertAtTop(v)?;
        }
        let mut shadows = vec![];
        if let Some(b) = &s.shadow {
            for _ in 0..2 {
                let v = c.CreateSpriteVisual()?;
                v.SetBrush(b)?;
                body.Children()?.InsertAtTop(&v)?;
                shadows.push(v);
            }
        }
        body.Children()?.InsertAtTop(&inner)?;
        let rim = c.CreateShapeVisual()?;
        rim.SetSize(size)?;
        let line = c.CreatePathGeometry()?;
        let stroke = c.CreateSpriteShapeWithGeometry(&line)?;
        stroke.SetStrokeBrush(&fall(c, p.rim)?)?;
        stroke.SetStrokeThickness(if p.edge.is_some() { 2.0 } else { 1.0 })?;
        rim.Shapes()?.Append(&stroke)?;
        let whole = matches!(s.backdrop, Backdrop::Wallpaper(_)).then_some(size);
        Ok(Liquid { gfx: gfx.clone(), body, rim, sheets, whole, shape, line, shadows, fall: (s.shadow_reach, s.shadow_drop), was: Default::default() })
    }
    /// Flow around these, in pixels. `round`: see `liquid::outline`. `upright`: they are below each other. Tells whether
    /// anything has changed.
    pub fn draw(&self, shapes: &[(Rect, f32)], round: f32, upright: bool) -> Result<bool> {
        let now = (shapes.to_vec(), round);
        if *self.was.borrow() == now {
            return Ok(false);
        }
        self.was.replace(now);
        let turn = |r: Rect| if upright { rect(r.y, r.x, r.h, r.w) } else { r };
        // The rim lies inside, like that of other glass.
        for (geo, by) in [(&self.shape, 0.0), (&self.line, 0.5)] {
            let all: Vec<_> = shapes.iter().map(|(r, radius)| (Some(turn(*r)).filter(|r| r.w <= 0.0).unwrap_or(turn(*r).inset(by, by)), (radius - by).max(0.0))).collect();
            geo.SetPath(&self.path(&liquid::outline(&all, round), upright)?)?;
        }
        let solid: Vec<Rect> = shapes.iter().map(|s| s.0).filter(|r| r.w > 0.0).collect();
        let bounds = shapes.iter().map(|s| s.0).reduce(|a, r| rect(a.x.min(r.x), a.y.min(r.y), a.right().max(r.right()) - a.x.min(r.x), a.bottom().max(r.bottom()) - a.y.min(r.y)));
        let set = |v: &SpriteVisual, r: Rect| -> Result<()> {
            v.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
            v.SetSize(Vector2 { X: r.w, Y: r.h })
        };
        let bounds = bounds.unwrap_or_default();
        set(&self.sheets[0], self.whole.map_or(bounds, |s| rect(0.0, 0.0, s.X, s.Y)))?;
        set(&self.sheets[1], bounds)?;
        let (reach, (dx, dy)) = self.fall;
        for (i, v) in self.shadows.iter().enumerate() {
            v.SetIsVisible(i < solid.len())?;
            if let Some(r) = solid.get(i) {
                set(v, rect(r.x - reach + dx, r.y - reach + dy, r.w + reach * 2.0, r.h + reach * 2.0))?;
            }
        }
        Ok(true)
    }
    fn path(&self, outlines: &[Vec<(f32, f32)>], upright: bool) -> Result<CompositionPath> {
        unsafe {
            let g = self.gfx.factory.CreatePathGeometry()?;
            let sink = g.Open()?;
            let at = |(x, y): (f32, f32)| if upright { Vector2 { X: y, Y: x } } else { Vector2 { X: x, Y: y } };
            for o in outlines {
                let points: Vec<_> = o.iter().map(|p| at(*p)).collect();
                sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&points[1..]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            }
            sink.Close()?;
            let source: IGeometrySource2D = Outline(g.cast()?).into();
            CompositionPath::Create(&source)
        }
    }
}
