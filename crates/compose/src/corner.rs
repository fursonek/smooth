//! Corners whose bend grows evenly, runs along a circle and fades again, instead of setting in all at once.
//!
//! The compositor can stretch a path but not change it, so glass is cut four times with one corner of size 1. Round ends stay
//! halves of a circle, and `along` says how far a corner is from one.
use crate::gfx::Gfx;
use smooth_shapes::Rect;
use std::time::Duration;
use windows::core::*;
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::{IGeometrySource2DInterop, IGeometrySource2DInterop_Impl};
use windows::UI::Composition::*;
use windows_numerics::Vector2;

/// How far the growing and the fading turn: 60 % of the corner together.
const TURN: f32 = 0.6 * std::f32::consts::FRAC_PI_4;
/// Further than any screen reaches, in sizes of the corner.
const FAR: f32 = 1e4;

fn v2((x, y): (f32, f32)) -> Vector2 {
    Vector2 { X: x, Y: y }
}

type Point = (f32, f32);
type Bend = [Point; 4];

/// Half a corner from the top side on, in sizes of the radius. It is as deep as a circle.
struct Ease {
    extent: f32,
    curve: Bend,
    /// How far the handles of the piece of a circle reach.
    reach: f32,
}
fn ease() -> Ease {
    let (a, (sin, cos)) = (TURN, TURN.sin_cos());
    // A bend that grows evenly to that of a circle of 1 gets this far along the side and away from it.
    let (x, y) = (2.0 * a * (1.0 - a * a / 10.0), 2.0 * a * (a / 3.0 - a.powi(3) / 42.0));
    let center = y + cos;
    let radius = (std::f32::consts::SQRT_2 - 1.0) / (center * std::f32::consts::SQRT_2 - 1.0);
    let (joint, l) = (center - sin, y / sin);
    let second = joint + l * cos;
    let curve = [(joint + x, 0.0), (second + 1.5 * l * l / sin, 0.0), (second, 0.0), (joint, y)];
    Ease { extent: (joint + x) * radius, curve: curve.map(|(x, y)| (x * radius, y * radius)), reach: arc() * radius }
}
/// A circle in the same parts, so that one can go over into the other.
fn round() -> Ease {
    let (sin, cos) = TURN.sin_cos();
    let h = 4.0 / 3.0 * (TURN / 4.0).tan();
    let curve = [(1.0, 0.0), (1.0 - h, 0.0), (1.0 - sin + h * cos, 1.0 - cos - h * sin), (1.0 - sin, 1.0 - cos)];
    Ease { extent: 1.0, curve, reach: arc() }
}
fn arc() -> f32 {
    4.0 / 3.0 * ((std::f32::consts::FRAC_PI_2 - 2.0 * TURN) / 4.0).tan()
}
impl Ease {
    fn corner(&self) -> [Bend; 3] {
        let up = self.curve.map(|(x, y)| (x / self.extent, y / self.extent));
        let other = |(x, y): Point| (y, x);
        let (to, r) = (up[3], self.reach / self.extent);
        let from = other(to);
        let (sin, cos) = TURN.sin_cos();
        let first = up.map(other);
        let last = [up[3], up[2], up[1], up[0]];
        [first, [from, (from.0 + r * sin, from.1 - r * cos), (to.0 - r * cos, to.1 + r * sin), to], last]
    }
}
/// 0 for a round end, 1 where there is all the room a soft corner wants.
fn along(radius: f32, half: f32) -> f32 {
    ((1.0 - radius / half) / (1.0 - 1.0 / ease().extent)).clamp(0.0, 1.0)
}
fn bend(t: f32) -> [Bend; 3] {
    let (a, b) = (round().corner(), ease().corner());
    let mix = |a: f32, b: f32| a + (b - a) * t;
    std::array::from_fn(|i| std::array::from_fn(|k| (mix(a[i][k].0, b[i][k].0), mix(a[i][k].1, b[i][k].1))))
}
fn curve([_, a, b, c]: Bend) -> D2D1_BEZIER_SEGMENT {
    D2D1_BEZIER_SEGMENT { point1: v2(a), point2: v2(b), point3: v2(c) }
}
fn around(a: Rect, radius: f32) -> [[Bend; 3]; 4] {
    let half = a.w.min(a.h) / 2.0;
    let (one, e) = (bend(along(radius, half)), (radius * ease().extent).min(half));
    let mut back = one.map(|[a, b, c, d]| [d, c, b, a]);
    back.reverse();
    let (l, t, r, b) = (a.x, a.y, a.right(), a.bottom());
    let to = |all: [Bend; 3], f: &dyn Fn(Point) -> Point| all.map(|c| c.map(|(x, y)| f((x * e, y * e))));
    [to(one, &|(x, y)| (l + x, t + y)), to(back, &|(x, y)| (r - x, t + y)), to(one, &|(x, y)| (r - x, b - y)), to(back, &|(x, y)| (l + x, b - y))]
}
/// A box with soft corners, or `None` where a rounded rectangle is the same.
pub fn outline(gfx: &Gfx, a: Rect, radius: f32) -> Option<ID2D1PathGeometry1> {
    let half = a.w.min(a.h) / 2.0;
    if !gfx.soft.get() || radius < 0.5 || radius >= half {
        return None;
    }
    unsafe {
        let g = gfx.factory.CreatePathGeometry().ok()?;
        let s = g.Open().ok()?;
        let all = around(a, radius);
        s.BeginFigure(v2(all[0][0][0]), D2D1_FIGURE_BEGIN_FILLED);
        for corner in all {
            s.AddLine(v2(corner[0][0]));
            corner.into_iter().for_each(|c| s.AddBezier(&curve(c)));
        }
        s.EndFigure(D2D1_FIGURE_END_CLOSED);
        s.Close().ok()?;
        Some(g)
    }
}

#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Source(ID2D1Geometry);
impl IGeometrySource2D_Impl for Source_Impl {}
impl IGeometrySource2DInterop_Impl for Source_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }
    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}
fn path(g: &ID2D1PathGeometry1) -> Result<CompositionPath> {
    let source: IGeometrySource2D = Source(g.cast()?).into();
    CompositionPath::Create(&source)
}
pub fn clip(gfx: &Gfx, a: Rect, radius: f32) -> Result<Option<CompositionGeometricClip>> {
    let Some(g) = outline(gfx, a, radius) else { return Ok(None) };
    let c = &gfx.compositor;
    Ok(Some(c.CreateGeometricClipWithGeometry(&c.CreatePathGeometryWithPath(&path(&g)?)?)?))
}

fn unit(gfx: &Gfx, line: bool, all: [Bend; 3]) -> Result<CompositionPath> {
    unsafe {
        let g = gfx.factory.CreatePathGeometry()?;
        let s = g.Open()?;
        s.BeginFigure(v2(all[0][0]), if line { D2D1_FIGURE_BEGIN_HOLLOW } else { D2D1_FIGURE_BEGIN_FILLED });
        all.into_iter().for_each(|c| s.AddBezier(&curve(c)));
        if !line {
            s.AddLines(&[(FAR, 0.0), (FAR, FAR), (0.0, FAR)].map(v2));
        }
        s.EndFigure(if line { D2D1_FIGURE_END_OPEN } else { D2D1_FIGURE_END_CLOSED });
        s.Close()?;
        path(&g)
    }
}

const CORNERS: [(f32, f32); 4] = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];

/// Where a shape is, as expressions of numbers that springs run on, and those numbers.
pub struct Sides<'a> {
    pub x: &'a str,
    pub y: &'a str,
    pub w: &'a str,
    pub h: &'a str,
    pub r: &'a str,
    pub of: &'a CompositionPropertySet,
}
impl Sides<'_> {
    pub fn expr(&self, e: &str) -> Result<ExpressionAnimation> {
        let x = self.of.Compositor()?.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
        x.SetReferenceParameter(h!("g"), self.of)?;
        Ok(x)
    }
    fn half(&self) -> String {
        format!("Max(Min({}, {}) / 2, 0.01)", self.w, self.h)
    }
    /// Never 0, which could not be stretched.
    fn extent(&self, inside: f32) -> String {
        format!("Max(Min({} * {}, {}) - {inside}, 1)", self.r, ease().extent, self.half())
    }
    fn along(&self) -> String {
        format!("Clamp((1 - {} / {}) / {}, 0, 1)", self.r, self.half(), 1.0 - 1.0 / ease().extent)
    }
    fn seat(&self, (x, y): (f32, f32), inside: f32) -> (String, String) {
        let (sx, sy, e) = (1.0 - 2.0 * x, 1.0 - 2.0 * y, self.extent(inside));
        let at = format!("Vector2({} + {} * {x} + {}, {} + {} * {y} + {})", self.x, self.w, inside * sx, self.y, self.h, inside * sy);
        (at, format!("Vector2({e} * {sx}, {e} * {sy})"))
    }
    fn corner(&self, gfx: &Gfx, line: bool) -> Result<CompositionPathGeometry> {
        let c = &gfx.compositor;
        let (round, soft) = (unit(gfx, line, bend(0.0))?, unit(gfx, line, bend(1.0))?);
        let geo = c.CreatePathGeometryWithPath(&soft)?;
        let a = c.CreatePathKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, &round)?;
        a.InsertKeyFrameWithEasingFunction(1.0, &soft, &c.CreateLinearEasingFunction()?)?;
        a.SetDuration(crate::glass::span(Duration::from_secs(1)))?;
        geo.StartAnimation(h!("Path"), &a)?;
        // It does not run on time, but goes as far as the shape says.
        let by = geo.TryGetAnimationController(h!("Path"))?;
        by.Pause()?;
        by.StartAnimation(h!("Progress"), &self.expr(&self.along())?)?;
        Ok(geo)
    }
    /// Each cuts off one corner, so what they cut has to lie in all four.
    pub fn clips(&self, gfx: &Gfx) -> Result<Vec<CompositionGeometricClip>> {
        let geo = self.corner(gfx, false)?;
        let one = |at| -> Result<CompositionGeometricClip> {
            let clip = gfx.compositor.CreateGeometricClipWithGeometry(&geo)?;
            let (at, size) = self.seat(at, 0.0);
            clip.StartAnimation(h!("Offset"), &self.expr(&at)?)?;
            clip.StartAnimation(h!("Scale"), &self.expr(&size)?)?;
            Ok(clip)
        };
        CORNERS.into_iter().map(one).collect()
    }
    /// The line around it. `shade` gets the top and the bottom of the shape in the numbers of each part, which is stretched and mirrored.
    pub fn edging(&self, gfx: &Gfx, inside: f32, wide: f32, shade: impl Fn(String, String) -> Result<CompositionBrush>) -> Result<Vec<CompositionSpriteShape>> {
        let c = &gfx.compositor;
        let (geo, e) = (self.corner(gfx, true)?, self.extent(inside));
        let (near, far) = (format!("-{inside} / {e}"), format!("({} - {inside}) / {e}", self.h));
        let (top, bottom) = (shade(near.clone(), far.clone())?, shade(far, near)?);
        let sides = shade(self.y.into(), format!("{} + {}", self.y, self.h))?;
        // Pieces that met within a pixel would leave a gap, so they meet between two.
        let side = |at: &str, long: &str| {
            let (from, to) = (format!("{at} + {inside}"), format!("{at} + {long} - {inside}"));
            [from.clone(), format!("Round({from} + {e})"), format!("Round({to} - {e})"), to]
        };
        let (across, down) = (side(self.x, self.w), side(self.y, self.h));
        let mut all = vec![];
        for (x, y) in CORNERS {
            let s = c.CreateSpriteShapeWithGeometry(&geo)?;
            s.SetIsStrokeNonScaling(true)?;
            s.SetStrokeThickness(wide)?;
            s.SetStrokeBrush(if y == 0.0 { &top } else { &bottom })?;
            let (at, _) = self.seat((x, y), inside);
            let long = |x: f32, [from, a, b, to]: &[String; 4]| if x == 0.0 { format!("Max({a} - ({from}), 1)") } else { format!("Min({b} - ({to}), -1)") };
            let size = format!("Vector2({}, {})", long(x, &across), long(y, &down));
            s.StartAnimation(h!("Offset"), &self.expr(&at)?)?;
            s.StartAnimation(h!("Scale"), &self.expr(&size)?)?;
            all.push(s);
        }
        let ([l, left, right, r], [t, top, bottom, b]) = (across, down);
        // A mirrored bend can lack its last pixel. Only a wide line may cover it: a thin one is translucent.
        let lap = if wide > 1.0 { 1.0 } else { 0.1 };
        let level = |y: &str| (format!("Vector2({left} - {lap}, {y})"), format!("Vector2({right} + {lap}, {y})"));
        let upright = |x: &str| (format!("Vector2({x}, {top} - {lap})"), format!("Vector2({x}, {bottom} + {lap})"));
        for (from, to) in [level(&t), level(&b), upright(&l), upright(&r)] {
            let line = c.CreateLineGeometry()?;
            line.StartAnimation(h!("Start"), &self.expr(&from)?)?;
            line.StartAnimation(h!("End"), &self.expr(&to)?)?;
            let s = c.CreateSpriteShapeWithGeometry(&line)?;
            s.SetStrokeThickness(wide)?;
            s.SetStrokeBrush(&sides)?;
            all.push(s);
        }
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;

    fn at([a, b, c, d]: Bend, t: f32) -> Point {
        let u = 1.0 - t;
        let of = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * t * (u * b + t * c) + t * t * t * d;
        (of(a.0, b.0, c.0, d.0), of(a.1, b.1, c.1, d.1))
    }
    /// How strongly it bends there; 1 for a circle of 1.
    fn strength([a, b, c, d]: Bend, t: f32) -> f32 {
        let u = 1.0 - t;
        let one = |a: f32, b: f32, c: f32, d: f32| 3.0 * (u * u * (b - a) + 2.0 * u * t * (c - b) + t * t * (d - c));
        let two = |a: f32, b: f32, c: f32, d: f32| 6.0 * (u * (c - 2.0 * b + a) + t * (d - 2.0 * c + b));
        let (x, y) = (one(a.0, b.0, c.0, d.0), one(a.1, b.1, c.1, d.1));
        (x * two(a.1, b.1, c.1, d.1) - y * two(a.0, b.0, c.0, d.0)).abs() / x.hypot(y).powi(3)
    }
    #[test]
    fn a_soft_corner_is_as_deep_as_a_round_one() {
        for half in [1.0f32, 1.1, 1.2, 1.3, 2.0] {
            let (x, y) = at(bend(along(1.0, half))[1], 0.5);
            let deep = x * ease().extent.min(half);
            assert!((x - y).abs() < 1e-4 && (deep - 1.0 + std::f32::consts::FRAC_1_SQRT_2).abs() < 2e-3, "{half}: {x} {y}");
        }
    }
    #[test]
    fn the_bend_grows_without_a_jump() {
        let e = ease();
        let [grow, middle, _] = e.corner().map(|c| c.map(|(x, y)| (x * e.extent, y * e.extent)));
        let steps: Vec<f32> = (0..=20).map(|i| strength(grow, i as f32 / 20.0)).collect();
        assert!(steps[0] < 0.01 && steps.windows(2).all(|w| w[1] > w[0] - 1e-3), "{steps:?}");
        assert!((steps[20] - strength(middle, 0.0)).abs() < 0.02 && strength(middle, 0.5) < 1.14);
    }
    #[test]
    fn half_a_circle_stays_one() {
        assert_eq!([along(20.0, 20.0), along(28.0, 20.0), along(10.0, 16.0), along(10.0, 400.0)], [0.0, 0.0, 1.0, 1.0]);
        for part in around(rect(0.0, 0.0, 200.0, 40.0), 20.0)[0] {
            for i in 0..=10 {
                let (x, y) = at(part, i as f32 / 10.0);
                assert!(((x - 20.0).hypot(y - 20.0) - 20.0).abs() < 0.01, "{x} {y}");
            }
        }
    }
    #[test]
    fn it_goes_all_around_its_box() {
        let all = around(rect(10.0, 20.0, 300.0, 120.0), 20.0).map(|c| [c[0][0], c[2][3]]);
        let e = 20.0 * ease().extent;
        let on = [[(10.0, 20.0 + e), (10.0 + e, 20.0)], [(310.0 - e, 20.0), (310.0, 20.0 + e)], [(310.0, 140.0 - e), (310.0 - e, 140.0)], [(10.0 + e, 140.0), (10.0, 140.0 - e)]];
        for (a, b) in all.iter().flatten().zip(on.iter().flatten()) {
            assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3, "{all:?}");
        }
    }
}
