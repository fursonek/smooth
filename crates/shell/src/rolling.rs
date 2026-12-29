//! One compositor layer per moving place, including the separators and
//! units which move sideways as a number gets wider or narrower.
use crate::surface::Cx;
use crate::ui::Ui;
use smooth_compose::{Align, Layer, TextStyle};
use smooth_core::{rect, Rect};
use smooth_motion::DigitTiming;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::UI::Composition::{ContainerVisual, InsetClip};
use windows_numerics::{Vector2, Vector3};

mod flow;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Slot {
    Digit(i32),
    Mark(char, i32),
    Unit,
}

type Key = (String, Slot);
#[derive(Clone)]
pub struct Digit {
    key: Key,
    glyph: String,
    value: f64,
    r: Rect,
    style: TextStyle,
}

impl Digit {
    fn digit(&self) -> bool {
        matches!(self.key.1, Slot::Digit(_))
    }
}

// Align places on the local decimal mark. Colons, grouping marks and
// percent signs do not change the identity of a place.
fn units(text: &str, comma: bool) -> i32 {
    text.split(if comma { ',' } else { '.' }).next().unwrap_or_default().bytes().filter(u8::is_ascii_digit).count() as i32
}
fn value(text: &str, comma: bool) -> f64 {
    let point = if comma { ',' } else { '.' };
    text.chars()
        .filter_map(|c| match c {
            '0'..='9' => Some(c),
            '-' | '−' => Some('-'),
            c if c == point => Some('.'),
            _ => None,
        })
        .collect::<String>()
        .parse()
        .unwrap_or(0.)
}

impl Ui<'_, '_> {
    pub fn number(&mut self, field: &str, text: &str, r: Rect, style: TextStyle) {
        if !self.roll || field.is_empty() || !text.bytes().any(|b| b.is_ascii_digit()) {
            return self.p.text(text, r, style);
        }
        let comma = smooth_core::i18n::decimal_comma();
        let value = value(text, comma);
        let mut remaining = units(text, comma);
        let style_cell = TextStyle { align: Align::Center, ..style };
        for (glyph, r, digit) in self.p.number(text, r, style) {
            let slot = if digit {
                remaining -= 1;
                Slot::Digit(remaining)
            } else if glyph.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') {
                Slot::Unit
            } else {
                let c = glyph.chars().next().unwrap_or_default();
                Slot::Mark(c, if matches!(c, ':' | '.' | ',') { remaining } else { 0 })
            };
            self.out.digits.push(Digit { key: (field.into(), slot), glyph, value, r, style: style_cell });
        }
    }
}

struct Wheel {
    clip: ContainerVisual,
    mask: InsetClip,
    face: Layer,
    back: Option<Layer>,
    last: Digit,
    scale: f32,
    replace_until: Option<Instant>,
}

impl Wheel {
    fn fits(&self, k: f32) -> bool {
        self.scale == k && !self.face.stale()
    }

    fn new(cx: &Cx, d: &Digit, host: &ContainerVisual) -> Result<Self> {
        let clip = cx.gfx.compositor.CreateContainerVisual()?;
        let mask = cx.gfx.compositor.CreateInsetClip()?;
        clip.SetClip(&mask)?;
        let face = cx.gfx.layer()?;
        clip.Children()?.InsertAtTop(&face.visual)?;
        host.Children()?.InsertAtTop(&clip)?;
        Ok(Self { clip, mask, face, back: None, last: d.clone(), scale: cx.scale, replace_until: None })
    }

    fn edge(&self, cx: &Cx, m: flow::Shift, wait: Duration) -> Result<()> {
        let Some(enter) = m.edge else { return Ok(()) };
        let time = cx.motion.digit_edge(enter);
        if let Some(b) = &self.back {
            b.visual.SetOpacity(0.)?;
        }
        if self.last.digit() {
            let height = self.clip.Size()?.Y;
            self.face.roll_digit(if m.up { height } else { -height }, enter, time, wait, blur(cx, &self.last))?;
        } else {
            flow::reveal(&self.face.visual, enter, time, wait)?;
        }
        Ok(())
    }
}

fn blur(cx: &Cx, d: &Digit) -> f32 {
    (d.style.size * 0.069).clamp(0.72, 1.36) * cx.scale
}

#[derive(Default)]
pub struct Wheels {
    live: HashMap<Key, Wheel>,
    // Keep departing visuals until their compositor animation finishes. They
    // cost no wake-ups and are collected on the next sample or when hidden.
    leaving: Vec<(Key, ContainerVisual, Instant)>,
}

impl Wheels {
    pub fn sync(&mut self, cx: &Cx, host: &ContainerVisual, items: &[Digit]) -> Result<()> {
        if items.is_empty() && self.live.is_empty() && self.leaving.is_empty() {
            return Ok(());
        }
        let now = Instant::now();
        let mut old = std::mem::take(&mut self.live);
        let kids = host.Children()?;
        let k = cx.scale;
        let time = cx.motion.digit_reflow();
        for i in (0..self.leaving.len()).rev() {
            let (key, _, end) = &self.leaving[i];
            if now >= *end || time.is_zero() || !items.iter().any(|d| d.key.0 == key.0) || items.iter().any(|d| d.key == *key) {
                kids.Remove(&self.leaving.swap_remove(i).1)?;
            }
        }
        // Plan before taking any wheels out of the old layout. A repaint of
        // the same sample must not restart or stop an animation in flight.
        let mut shifts = HashMap::new();
        if !time.is_zero() && !old.is_empty() {
            for group in items.chunk_by(|a, b| a.key.0 == b.key.0) {
                let mut before = Vec::new();
                for w in old.values().filter(|w| w.last.key.0 == group[0].key.0 && w.fits(k)) {
                    before.push(&w.last);
                }
                if before.len() != group.len() || group.iter().any(|d| old.get(&d.key).is_none_or(|w| w.last.r.x != d.r.x || w.last.r.w != d.r.w || w.last.style.size != d.style.size)) {
                    flow::plan(before, group, &mut shifts);
                }
            }
        }
        // Each changing field gets one start time for both axes, including
        // trailing places present only in the previous sample.
        let mut delays = HashMap::new();
        for d in items {
            if shifts.contains_key(&d.key) || old.get(&d.key).is_some_and(|w| w.last.glyph != d.glyph) {
                let delay = cx.motion.next_number(delays.len());
                delays.entry(d.key.0.as_str()).or_insert(delay);
            }
        }
        let wait = |key: &Key| delays.get(key.0.as_str()).copied().unwrap_or_default();
        let mut index = 0;
        let mut current = None;
        for d in items {
            if self.live.contains_key(&d.key) {
                continue;
            }
            let width = (d.r.w * k).ceil() + 2.0;
            let height = (d.r.h * k).ceil().max(1.0) + 2.;
            // Round the layer once. Restore its fractional origin inside
            // the texture, so static and animated baselines are identical.
            let top = d.r.cy() * k - height / 2.;
            let dy = (top - top.round()) / k;
            let existing = old.remove(&d.key);
            let reuse = existing.as_ref().is_some_and(|w| w.fits(k));
            let mut wheel = match existing {
                Some(w) if reuse => w,
                other => {
                    if let Some(w) = other {
                        kids.Remove(&w.clip)?;
                    }
                    Wheel::new(cx, d, host)?
                }
            };
            let previous = &wheel.last;
            let changed = previous.glyph != d.glyph;
            let resized = previous.r.w != d.r.w || previous.r.h != d.r.h;
            let shift = shifts.get(&d.key).copied();
            if !reuse || previous.r != d.r {
                wheel.clip.SetSize(Vector2 { X: width, Y: height })?;
                wheel.clip.SetOffset(Vector3 { X: (d.r.cx() * k - width / 2.).round(), Y: top.round(), Z: 0. })?;
            }
            let timing = if d.digit() && changed && !time.is_zero() && wheel.replace_until.is_none_or(|at| now >= at) {
                if current != Some(&d.key.0) {
                    index = 0;
                    current = Some(&d.key.0);
                }
                let mut t = cx.motion.digit(index);
                t.delay += wait(&d.key);
                index += 1;
                Some(t)
            } else {
                None
            };
            let paint = |layer: &Layer, glyph: &str, style: TextStyle| {
                layer.paint((width - 0.01) / k, (height - 0.01) / k, k, |p| {
                    p.verbatim(|| p.text(glyph, rect(-1., dy, width / k + 2., height / k), style));
                })
            };
            if timing.is_some() && reuse {
                if wheel.back.is_none() {
                    let back = cx.gfx.layer()?;
                    wheel.clip.Children()?.InsertAtTop(&back.visual)?;
                    wheel.back = Some(back);
                }
                if resized {
                    paint(&wheel.face, &previous.glyph, TextStyle { color: previous.style.color, ..d.style })?;
                }
                std::mem::swap(&mut wheel.face, wheel.back.as_mut().unwrap());
            }
            if !reuse || resized || changed || previous.style != d.style || previous.r.y != d.r.y {
                paint(&wheel.face, &d.glyph, d.style)?;
            }
            if let Some(m) = shift {
                m.apply(&wheel.clip, &wheel.mask, k, time, wait(&d.key))?;
                wheel.edge(cx, m, wait(&d.key))?;
            }
            if let Some(DigitTiming { delay, duration }) = timing {
                if let Some(back) = &wheel.back {
                    let up = d.value >= previous.value || d.key.0.starts_with("clock");
                    let travel = if up { height } else { -height };
                    wheel.replace_until = Some(now + delay);
                    let peak = blur(cx, d);
                    wheel.face.roll_digit(travel, true, duration, delay, peak)?;
                    back.roll_digit(travel, false, duration, delay, peak)?;
                }
            }
            wheel.last = d.clone();
            self.live.insert(d.key.clone(), wheel);
        }
        for (key, w) in old {
            if let Some(m) = shifts.get(&key).copied().filter(|m| m.edge == Some(false)) {
                let delay = wait(&key);
                m.apply(&w.clip, &w.mask, k, time, delay)?;
                w.edge(cx, m, delay)?;
                self.leaving.push((key, w.clip, now + time + delay));
            } else {
                kids.Remove(&w.clip)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_digits_survive_changes_in_precision_or_length() {
        let slots = |s: &str, comma: bool| {
            let n = units(s, comma);
            s.bytes().filter(u8::is_ascii_digit).zip(1..).map(|(_, i)| n - i).collect::<Vec<_>>()
        };
        assert_eq!(slots("9,9 MB/s", true), [0, -1]);
        assert_eq!(slots("10.0 MB/s", false), [1, 0, -1]);
        assert_eq!(slots("%100", false), [2, 1, 0]);
        assert_eq!(slots("9:59:59 AM", false), [4, 3, 2, 1, 0]);
        assert_eq!(slots("1,000.0", false), [3, 2, 1, 0, -1]);
        assert_eq!(slots("1.000,0", true), [3, 2, 1, 0, -1]);
        assert_eq!(value("1.000,5 MB/s", true), 1000.5);
        assert_eq!(value("-12.5 °C", false), -12.5);
    }
}
