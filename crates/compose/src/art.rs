//! A picture in the glass of the bar, under everything that stands on it. It may change many times a second.
use crate::gfx::{Gfx, Layer};
use smooth_shapes::Rect;
use std::rc::Rc;
use windows::core::*;
use windows::UI::Composition::*;

/// What is painted once and lies in any number of pieces of glass.
pub struct Art(Layer);

impl Art {
    pub fn new(gfx: &Rc<Gfx>) -> Result<Art> {
        Ok(Art(gfx.layer()?))
    }
    /// Show this from now on, premultiplied BGRA. It covers each place it lies in; `at` says which part is seen where not
    /// all of it fits, from 0 (left, top) to 1.
    pub fn paint(&self, w: u32, h: u32, bgra: &[u8], at: (f32, f32)) -> Result<()> {
        self.0.paint(w as f32, h as f32, 1.0, |p| p.raw(w, h, bgra))?;
        let b = self.0.brush();
        b.SetStretch(CompositionStretch::UniformToFill)?;
        b.SetHorizontalAlignmentRatio(at.0)?;
        b.SetVerticalAlignmentRatio(at.1)
    }
    pub fn stale(&self) -> bool {
        self.0.stale()
    }
    pub fn brush(&self) -> Result<CompositionBrush> {
        self.0.brush().cast()
    }
}

/// How it lies in the glass.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub brush: CompositionBrush,
    /// From 0, where nothing of it is left, to 1.
    pub light: f32,
    /// Where all of it would be, in pixels of the overlay: each piece of glass shows what is behind it. `None`: each has
    /// one for itself.
    pub place: Option<Rect>,
    /// It is all there is in this glass, and stays when that lies on other glass and cannot be seen itself.
    pub alone: bool,
}
