//! Cards under a piece of glass, looking out from below it like the rest of a stack.
use super::{go, ui_color, Glass};
use smooth_motion::Spring;
use smooth_shapes::color::Color;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

pub(super) struct Card {
    fill: CompositionSpriteShape,
    line: CompositionBrush,
    color: Option<Color>,
}

impl Glass {
    /// One card for each colour, the upper one first; without a colour it slides back under the glass.
    /// `step`: how far each looks out below the one on it, in pixels; less than 0 to look out above it.
    /// `inset`: how much narrower it is on each side.
    pub fn cards(&self, colors: &[Color], step: f32, inset: f32, spring: Option<Spring>) -> Result<()> {
        let mut cards = self.cards.borrow_mut();
        while cards.len() < colors.len() {
            let n = cards.len() + 1;
            cards.push(self.card(n, step, inset)?);
        }
        for (i, card) in cards.iter_mut().enumerate() {
            let want = colors.get(i).copied();
            if card.color == want {
                continue;
            }
            if let Some(c) = want {
                card.fill.SetFillBrush(&self.shaded(c, step)?)?;
                card.fill.SetStrokeBrush(&card.line)?;
            }
            // Out and back; a change of colour alone moves nothing.
            if card.color.is_some() != want.is_some() {
                go(&self.props, &name(i + 1), None, want.is_some() as u8 as f32, spring, Duration::ZERO)?;
            }
            card.color = want;
        }
        Ok(())
    }

    fn card(&self, n: usize, step: f32, inset: f32) -> Result<Card> {
        let c = &self.gfx.compositor;
        let out = name(n);
        self.props.InsertScalar(&out, 0.0)?;
        let (dx, dy) = (inset * n as f32, step * n as f32);
        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.StartAnimation(h!("Offset"), &self.expr(&HSTRING::from(format!("Vector2(g.px - g.w * g.ax + {dx} * g.{out} + 0.5, g.py - g.h * g.ay + {dy} * g.{out} + 0.5)")))?)?;
        geo.StartAnimation(h!("Size"), &self.expr(&HSTRING::from(format!("Vector2(Max(g.w - 2 * {dx} * g.{out} - 1, 0), Max(g.h - 1, 0))")))?)?;
        geo.StartAnimation(h!("CornerRadius"), &self.expr(h!("Vector2(Min(g.r, g.h / 2) - 0.5, Min(g.r, g.h / 2) - 0.5)"))?)?;
        let fill = c.CreateSpriteShapeWithGeometry(&geo)?;
        fill.SetStrokeThickness(1.0)?;
        let v = c.CreateShapeVisual()?;
        v.SetSize(self.rim.Size()?)?;
        v.Shapes()?.Append(&fill)?;
        // Nothing of it may shine through at the edge of the glass while it is put away.
        v.StartAnimation(h!("Opacity"), &self.expr(&HSTRING::from(format!("Clamp(g.{out} * 4, 0, 1)")))?)?;
        // Below the glass and the cards before it, but not in the shadow, which would swallow it.
        self.root.Children()?.InsertAbove(&v, &self.shadow)?;
        let line = c.CreateColorBrushWithColor(ui_color(Color::WHITE.alpha(0.16)))?.cast()?;
        Ok(Card { fill, line, color: None })
    }

    /// Darker where the glass lies on it, so that it looks further down.
    fn shaded(&self, c: Color, step: f32) -> Result<CompositionLinearGradientBrush> {
        let b = self.gfx.compositor.CreateLinearGradientBrush()?;
        let (from, to) = if step < 0.0 { (0.3, 0.0) } else { (0.7, 1.0) };
        b.SetStartPoint(Vector2 { X: 0.0, Y: from })?;
        b.SetEndPoint(Vector2 { X: 0.0, Y: to })?;
        for (at, dark) in [(0.0, 0.6), (0.45, 0.45), (0.8, 0.0)] {
            b.ColorStops()?.Append(&self.gfx.compositor.CreateColorGradientStopWithOffsetAndColor(at, ui_color(c.mix(Color::BLACK, dark)))?)?;
        }
        Ok(b)
    }
}

/// How far a card is out: 0 to 1, or a little more while it swings.
fn name(n: usize) -> HSTRING {
    HSTRING::from(format!("card{n}"))
}
