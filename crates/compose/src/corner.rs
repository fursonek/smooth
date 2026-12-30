//! Corners that begin softly: the bend sets in little by little, where a piece of a circle bends all at once.
//!
//! The compositor knows no such shape that changes its size, but it can stretch a path. So there is one corner of size 1, which
//! never changes, and every piece of glass is cut with it four times. Where it lies and how large it is are expressions again.
use crate::gfx::Gfx;
use windows::core::*;
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::{IGeometrySource2DInterop, IGeometrySource2DInterop_Impl};
use windows::UI::Composition::CompositionPath;
use windows_numerics::Vector2;

/// How much earlier than a circle it sets in. Then `POWER` has it cut off as much as the circle would.
pub const EARLIER: f32 = 1.6;
const POWER: f32 = 3.4;
/// The other sides are this far away, in sizes of the corner: further than any screen reaches.
const FAR: f32 = 1e4;
const STEPS: usize = 40;

/// From where the bend sets in on the left to where it ends at the top.
fn bend() -> impl Iterator<Item = (f32, f32)> {
    (0..=STEPS).map(|i| {
        let (sin, cos) = (i as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
        let of = |v: f32| 1.0 - v.max(0.0).powf(2.0 / POWER);
        (of(cos), of(sin))
    })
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

/// The corner at the top left: all that lies within it, or only its line.
pub fn path(gfx: &Gfx, line: bool) -> Result<CompositionPath> {
    let at = |(x, y): (f32, f32)| Vector2 { X: x, Y: y };
    unsafe {
        let g = gfx.factory.CreatePathGeometry()?;
        let s = g.Open()?;
        let mut all = bend().map(at);
        s.BeginFigure(all.next().unwrap_or_default(), if line { D2D1_FIGURE_BEGIN_HOLLOW } else { D2D1_FIGURE_BEGIN_FILLED });
        s.AddLines(&all.collect::<Vec<_>>());
        if !line {
            s.AddLines(&[(FAR, 0.0), (FAR, FAR), (0.0, FAR)].map(at));
        }
        s.EndFigure(if line { D2D1_FIGURE_END_OPEN } else { D2D1_FIGURE_END_CLOSED });
        s.Close()?;
        let source: IGeometrySource2D = Source(g.cast()?).into();
        CompositionPath::Create(&source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_soft_corner_cuts_off_as_much_as_a_round_one() {
        let all: Vec<_> = bend().collect();
        assert_eq!((all[0], all[STEPS].1), ((0.0, 1.0), 0.0));
        assert!((all[STEPS].0 - 1.0).abs() < 1e-3, "{:?}", all[STEPS]);
        let (x, y) = all[STEPS / 2];
        let round = 1.0 - std::f32::consts::FRAC_1_SQRT_2;
        assert!((x - y).abs() < 1e-5 && (x * EARLIER - round).abs() < 0.01, "{x} {y} {round}");
    }
}
