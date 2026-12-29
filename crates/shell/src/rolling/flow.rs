//! Carry each place to its new centre. A missing place opens from, or
//! collapses into, the next surviving neighbour, including punctuation.
use super::{Digit, Key, Slot};
use smooth_motion::{digit_phase, digit_width};
use std::collections::HashMap;
use std::time::Duration;
use windows::core::{h, Result, HSTRING};
use windows::UI::Composition::{AnimationDelayBehavior, ContainerVisual, InsetClip};
use windows_numerics::Vector3;

#[derive(Clone, Copy)]
pub(super) struct Shift {
    start: f32,
    end: f32,
    scale: f32,
    shrink: bool,
    pub edge: Option<bool>,
    pub up: bool,
}

fn anchor(d: &Digit, own: &[&Digit], other: &[&Digit]) -> f32 {
    let mut left = None;
    for &item in own {
        let Some(matched) = other.iter().find(|a| a.key == item.key) else { continue };
        if item.r.cx() > d.r.cx() {
            return matched.r.x;
        }
        left = Some(matched.r.right());
    }
    left.unwrap_or(d.r.cx())
}

fn span(cells: &[&Digit]) -> f32 {
    match (cells.first(), cells.last()) {
        (Some(a), Some(b)) => b.r.right() - a.r.x,
        _ => 0.,
    }
}

pub(super) fn plan(mut before: Vec<&Digit>, after: &[Digit], moves: &mut HashMap<Key, Shift>) {
    if before.is_empty() || after.is_empty() || !after.iter().any(|d| matches!(d.key.1, Slot::Digit(_)) && before.iter().any(|a| a.key == d.key)) {
        return;
    }
    let mut next: Vec<_> = after.iter().collect();
    before.sort_unstable_by(|a, b| a.r.x.total_cmp(&b.r.x));
    next.sort_unstable_by(|a, b| a.r.x.total_cmp(&b.r.x));
    let up = next[0].value >= before[0].value;
    let shrink = span(&next) < span(&before);
    for d in &next {
        let old = before.iter().find(|a| a.key == d.key);
        let (start, scale, edge) = match old {
            Some(a) if a.r.cx() == d.r.cx() && a.style.size == d.style.size => continue,
            Some(a) => (a.r.cx(), a.style.size / d.style.size, None),
            None => (anchor(d, &next, &before), 1., Some(true)),
        };
        moves.insert(d.key.clone(), Shift { start, end: d.r.cx(), scale, shrink, edge, up });
    }
    for d in &before {
        if !next.iter().any(|a| a.key == d.key) {
            moves.insert(d.key.clone(), Shift { start: d.r.cx(), end: anchor(d, &before, &next), scale: 1., shrink, edge: Some(false), up });
        }
    }
}

impl Shift {
    /// The same normalised timeline drives the centre, the clipping aperture
    /// and any type-size change (for instance 99 → 100 in a small ring).
    pub fn apply(self, clip: &ContainerVisual, mask: &InsetClip, k: f32, time: Duration, wait: Duration) -> Result<()> {
        let size = clip.Size()?;
        let c = clip.Compositor()?;
        let linear = c.CreateLinearEasingFunction()?;
        let animate = |property: &HSTRING, from: f32, to: f32, masking: bool| -> Result<()> {
            if from == to {
                return Ok(());
            }
            let a = c.CreateScalarKeyFrameAnimation()?;
            for i in 0..=24 {
                let t = i as f32 / 24.;
                a.InsertKeyFrameWithEasingFunction(t, from + (to - from) * digit_width(t, self.shrink), &linear)?;
            }
            a.SetDuration(smooth_compose::glass::span(time))?;
            a.SetDelayTime(smooth_compose::glass::span(wait))?;
            a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
            if masking {
                mask.StartAnimation(property, &a)
            } else {
                clip.StartAnimation(property, &a)
            }
        };
        let x = |v: f32| (k * v - size.X / 2.).round();
        animate(h!("Offset.X"), x(self.start), x(self.end), false)?;
        if self.scale != 1. {
            clip.SetCenterPoint(Vector3 { X: size.X / 2., Y: size.Y / 2., Z: 0. })?;
            animate(h!("Scale.X"), self.scale, 1., false)?;
            animate(h!("Scale.Y"), self.scale, 1., false)?;
        }
        if let Some(enter) = self.edge {
            let (from, to) = if enter { (size.X / 2., 0.) } else { (0., size.X / 2.) };
            for property in [h!("LeftInset"), h!("RightInset")] {
                animate(property, from, to, true)?;
            }
        }
        Ok(())
    }
}

/// Separators and units travel with the number but do not roll themselves.
pub(super) fn reveal(v: &windows::UI::Composition::SpriteVisual, enter: bool, time: Duration, wait: Duration) -> Result<()> {
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    let linear = c.CreateLinearEasingFunction()?;
    for i in 0..=16 {
        let t = i as f32 / 16.;
        let p = digit_phase(t).0;
        a.InsertKeyFrameWithEasingFunction(t, if enter { p } else { 1. - p }, &linear)?;
    }
    a.SetDuration(smooth_compose::glass::span(time))?;
    a.SetDelayTime(smooth_compose::glass::span(wait))?;
    a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    v.StartAnimation(h!("Opacity"), &a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Ui;
    use smooth_compose::Align;
    use smooth_core::{color::Color, rect};

    fn cell(slot: Slot, x: f32, size: f32, value: f64) -> Digit {
        Digit { key: ("net".into(), slot), glyph: "0".into(), r: rect(x, 0., size * 0.5, size), style: Ui::style(size, 600, Color::WHITE, Align::Center), value }
    }

    #[test]
    fn decimal_mark_and_unit_follow_the_carry_in_both_directions() {
        let fields = [Slot::Digit(0), Slot::Mark('.', 0), Slot::Digit(-1), Slot::Unit];
        let short: Vec<_> = fields.iter().enumerate().map(|(i, &slot)| cell(slot, i as f32 * 10., 20., 9.9)).collect();
        let long: Vec<_> = std::iter::once(Slot::Digit(1)).chain(fields).enumerate().map(|(i, slot)| cell(slot, i as f32 * 10., 20., 10.)).collect();
        let mut moves = HashMap::new();
        plan(short.iter().collect(), &long, &mut moves);
        assert_eq!(moves.len(), 5);
        let head = moves[&long[0].key];
        assert!(head.up && !head.shrink);
        assert_eq!((head.start, head.end, head.edge), (0., 5., Some(true)));
        for d in &short {
            let m = moves[&d.key];
            assert_eq!((m.end - m.start, m.edge), (10., None));
        }
        moves.clear();
        plan(long.iter().collect(), &short, &mut moves);
        let head = moves[&long[0].key];
        assert!(!head.up && head.shrink);
        assert_eq!((head.start, head.end, head.edge), (5., 0., Some(false)));
        assert_eq!(moves[&short[3].key].end, 35.);
    }

    #[test]
    fn three_digits_can_shrink_the_type_without_losing_a_wheel() {
        let old = [cell(Slot::Digit(1), 4., 12., 99.), cell(Slot::Digit(0), 10., 12., 99.)];
        let new = [cell(Slot::Digit(2), 2.5, 10., 100.), cell(Slot::Digit(1), 7.5, 10., 100.), cell(Slot::Digit(0), 12.5, 10., 100.)];
        let mut shifts = HashMap::new();
        plan(old.iter().collect(), &new, &mut shifts);
        assert_eq!(shifts[&new[1].key].scale, 1.2);
        assert_eq!(shifts[&new[2].key].scale, 1.2);
        assert_eq!(shifts[&new[0].key].start, 4.);
        shifts.clear();
        plan(new.iter().collect(), &new, &mut shifts);
        assert!(shifts.is_empty());
        plan(Vec::new(), &new, &mut shifts);
        assert!(shifts.is_empty());
    }
}
