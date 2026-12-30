//! The letters of a title on the desktop. Broad, with parts left out where strokes would meet; drawn here, so no
//! typeface has to come with the program. Only A to Z: anything else is set in the typeface of the interface.
//!
//! Brought over from Desktopsoftware by rafatahmed210907 (github.com/rafatahmed210907/desktopsoftware-claude, GPL-3.0).
use smooth_compose::Painter;
use smooth_core::color::Color;
use smooth_core::rect;

/// Thickness of a stroke, and the room between two letters and in place of a blank, in heights of a letter.
const T: f32 = 0.15;
const H: f32 = T / 2.0;
const SPACE: f32 = 0.40;
const BLANK: f32 = 0.50;

/// Part of a letter one high; y goes down.
enum Stroke {
    /// Between two points, cut off level. Flat ones are cut off upright.
    Line(f32, f32, f32, f32),
    /// Of an ellipse around x, y with the radii of the middle of the stroke, in turns from the right, clockwise.
    Arc(f32, f32, f32, f32, f32, f32),
}
use Stroke::{Arc, Line};

/// Strokes that go on in another one reach a little into it, or a fine line would show between them.
const LAP: f32 = 0.02;

const fn bar(y: f32, from: f32, to: f32) -> Stroke {
    Line(from, y, to, y)
}
const fn stem(x: f32, from: f32, to: f32) -> Stroke {
    Line(x, from, x, to)
}

/// How wide a letter is, and what it is made of.
fn letter(c: char) -> Option<(f32, Vec<Stroke>)> {
    const W: f32 = 0.72;
    const R: f32 = W - H;
    const END: f32 = 1.0 - H;
    // The bowl of B, P and R, and the ring of O.
    let bowl = |cy: f32| Arc(W - 0.2375 - H, cy, 0.2375, 0.2125, 0.75, 1.25);
    let ring = |from: f32, to: f32| Arc(0.45, 0.5, 0.45 - H, 0.5 - H, from, to);
    let (top, low) = (0.2875, 0.7125);
    let x = W - 0.2375 - H;
    Some(match c {
        'A' => (0.90, vec![Line(0.09, 1.0, 0.45, 0.0), Line(0.45, 0.0, 0.69, 0.667), Line(0.735, 0.79, 0.81, 1.0)]),
        'B' => (W, vec![bar(H, 0.0, x + LAP), bowl(top), bar(0.5, 0.0, x + LAP), bowl(low), bar(END, 0.0, x + LAP), stem(H, 0.5, 1.0)]),
        'C' => (0.80, vec![ring(0.11, 0.89)]),
        'D' => (0.76, vec![bar(H, 0.0, 0.30 + LAP), Arc(0.30, 0.5, 0.46 - H, 0.5 - H, 0.75, 1.25), bar(END, 0.0, 0.30 + LAP), stem(H, 0.34, 1.0)]),
        'E' => (0.66, vec![bar(H, 0.0, 0.66), bar(0.5, 0.0, 0.56), bar(END, 0.0, 0.66), stem(H, 0.5, 1.0)]),
        'F' => (0.66, vec![bar(H, 0.0, 0.66), bar(0.5, 0.0, 0.56), stem(H, 0.5, 1.0)]),
        'G' => (0.90, vec![ring(0.02, 0.88), bar(0.54, 0.50, 0.89)]),
        'H' => (W, vec![stem(H, 0.0, 1.0), bar(0.5, 0.25, R), stem(R, 0.0, 1.0)]),
        'I' => (T, vec![stem(H, 0.0, 1.0)]),
        'J' => (0.60, vec![stem(0.60 - H, 0.0, 0.70 + LAP), Arc(0.30, 0.70, 0.30 - H, 0.30 - H, 0.0, 0.42)]),
        'K' => (W, vec![stem(H, 0.0, 1.0), Line(0.62, 0.0, 0.33, 0.47), Line(0.33, 0.47, 0.62, 1.0)]),
        'L' => (0.60, vec![stem(H, 0.0, 0.76), bar(END, 0.0, 0.60)]),
        'M' => (0.96, vec![stem(H, 0.30, 1.0), Line(0.09, 0.0, 0.48, 0.66), Line(0.48, 0.66, 0.87, 0.0), stem(0.96 - H, 0.30, 1.0)]),
        'N' => (0.80, vec![stem(H, 0.30, 1.0), Line(0.10, 0.0, 0.70, 1.0), stem(0.80 - H, 0.0, 0.70)]),
        'O' => (0.90, vec![ring(0.16, 0.60), ring(0.66, 1.10)]),
        'P' => (W, vec![bar(H, 0.0, x + LAP), bowl(top), bar(0.5, 0.0, x + LAP), stem(H, 0.5, 1.0)]),
        'Q' => (0.92, vec![ring(0.18, 0.60), ring(0.66, 1.08), Line(0.56, 0.62, 0.80, 1.0)]),
        'R' => (W, vec![bar(H, 0.0, x + LAP), bowl(top), bar(0.5, 0.22, x + LAP), Line(0.36, 0.5, 0.62, 1.0), stem(H, 0.34, 1.0)]),
        'S' => {
            (W, vec![bar(H, 0.29 - LAP, W), Arc(0.29, top, 0.29 - H, 0.2125, 0.25, 0.75), bar(0.5, 0.29 - LAP, 0.43 + LAP), Arc(0.43, low, 0.29 - H, 0.2125, 0.75, 1.25), bar(END, 0.0, 0.43 + LAP)])
        }
        'T' => (W, vec![bar(H, 0.0, W), stem(W / 2.0, 0.26, 1.0)]),
        'U' => (0.78, vec![stem(H, 0.0, 0.62 + LAP), Arc(0.39, 0.62, 0.39 - H, 0.38 - H, 0.07, 0.5), stem(0.78 - H, 0.0, 0.56)]),
        'V' => (0.90, vec![Line(0.09, 0.0, 0.45, 1.0), Line(0.45, 1.0, 0.81, 0.0)]),
        'W' => (1.24, vec![Line(0.09, 0.0, 0.36, 1.0), Line(0.36, 1.0, 0.62, 0.24), Line(0.62, 0.24, 0.88, 1.0), Line(0.88, 1.0, 1.15, 0.0)]),
        'X' => (0.82, vec![Line(0.10, 0.0, 0.72, 1.0), Line(0.72, 0.0, 0.52, 0.32), Line(0.30, 0.68, 0.10, 1.0)]),
        'Y' => (0.84, vec![Line(0.74, 0.0, 0.28, 1.0), Line(0.10, 0.0, 0.34, 0.46)]),
        'Z' => (0.76, vec![bar(H, 0.0, 0.76), Line(0.64, 0.24, 0.12, 0.92), bar(END, 0.0, 0.76)]),
        _ => return None,
    })
}

/// Whether all of a text can be drawn with these.
pub fn can(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().all(|c| c == ' ' || c.is_ascii_alphabetic())
}
/// How wide it gets with letters one high.
pub fn width(text: &str) -> f32 {
    let mut w = 0.0;
    for c in text.trim().chars() {
        w += SPACE + letter(c.to_ascii_uppercase()).map_or(BLANK, |l| l.0);
    }
    (w - SPACE).max(0.0)
}
/// `x`, `y`: the left upper corner of the first letter.
pub fn draw(p: &Painter, text: &str, mut x: f32, y: f32, high: f32, col: Color) {
    for c in text.trim().chars() {
        let Some((w, strokes)) = letter(c.to_ascii_uppercase()) else {
            x += (BLANK + SPACE) * high;
            continue;
        };
        for s in strokes {
            let points: Vec<(f32, f32)> = outline(&s).into_iter().map(|(a, b)| (a * high, b * high)).collect();
            p.contours(&[points], rect(x, y, w * high, high), col);
        }
        x += (w + SPACE) * high;
    }
}
fn outline(s: &Stroke) -> Vec<(f32, f32)> {
    match *s {
        Line(x0, y0, x1, y1) if y0 == y1 => vec![(x0, y0 - H), (x1, y0 - H), (x1, y0 + H), (x0, y0 + H)],
        Line(x0, y0, x1, y1) => {
            // As thick across as an upright one.
            let half = H * (x1 - x0).hypot(y1 - y0) / (y1 - y0).abs();
            vec![(x0 - half, y0), (x0 + half, y0), (x1 + half, y1), (x1 - half, y1)]
        }
        Arc(cx, cy, rx, ry, from, to) => {
            const STEPS: usize = 40;
            let at = |r: f32, k: usize| {
                let (s, c) = ((from + (to - from) * k as f32 / STEPS as f32) * std::f32::consts::TAU).sin_cos();
                (cx + (rx + r) * c, cy + (ry + r) * s)
            };
            (0..=STEPS).map(|k| at(H, k)).chain((0..=STEPS).rev().map(|k| at(-H, k))).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_stays_in_its_box() {
        for c in 'A'..='Z' {
            let (w, strokes) = letter(c).unwrap();
            for (x, y) in strokes.iter().flat_map(outline) {
                assert!((-0.02..=w + 0.02).contains(&x) && (-0.001..=1.001).contains(&y), "{c}: {x} {y} of {w}");
            }
        }
        assert!(can("Friday") && can("My desk") && !can("Środa") && !can("4 pm") && !can(" "));
        assert!(width("Friday") > width("Frida") && width("") == 0.0);
    }
}
