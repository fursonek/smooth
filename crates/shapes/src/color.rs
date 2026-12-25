//! Colours: the accent taken from the wallpaper and the palettes built from it.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const fn rgb(hex: u32) -> Color {
    Color { r: ((hex >> 16) & 255) as f32 / 255.0, g: ((hex >> 8) & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a: 1.0 }
}

impl Color {
    pub const WHITE: Color = rgb(0xffffff);
    pub const BLACK: Color = rgb(0);
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a: m(self.a, o.a) }
    }
    pub fn luminance(self) -> f32 {
        let f = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }
    pub fn contrast(self, o: Color) -> f32 {
        let (a, b) = (self.luminance(), o.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    pub fn hsl(self) -> (f32, f32, f32) {
        let (mx, mn) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let (l, d) = ((mx + mn) / 2.0, mx - mn);
        if d < 1e-5 {
            return (0.0, 0.0, l);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
        let h = if mx == self.r {
            ((self.g - self.b) / d).rem_euclid(6.0)
        } else if mx == self.g {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        (h * 60.0, s.min(1.0), l)
    }
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Color {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hp = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
        let (r, g, b) = match hp as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Color { r: r + m, g: g + m, b: b + m, a: 1.0 }
    }
    pub fn hex(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", q(self.r), q(self.g), q(self.b))
    }
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.trim().trim_start_matches('#');
        (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(rgb)
    }
}

/// The hue covering the most of an image, weighted towards colours that read as colours.
/// `None` for a grey image.
pub fn accent(rgba: &[u8]) -> Option<Color> {
    let mut w = [0f32; 36];
    let mut sum = [(0f32, 0f32, 0f32); 36];
    let mut n = 0f32;
    for p in rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 128) {
        let c = Color { r: p[0] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[2] as f32 / 255.0, a: 1.0 };
        let (h, s, l) = c.hsl();
        n += 1.0;
        let k = s * (1.0 - (2.0 * l - 1.0).abs()).powf(0.7);
        if k < 0.06 {
            continue;
        }
        let i = (h / 10.0) as usize % 36;
        w[i] += k;
        sum[i].0 += c.r * k;
        sum[i].1 += c.g * k;
        sum[i].2 += c.b * k;
    }
    let smooth = |i: usize| w[i] + 0.6 * (w[(i + 1) % 36] + w[(i + 35) % 36]);
    let i = (0..36).max_by(|&a, &b| smooth(a).total_cmp(&smooth(b)))?;
    if w[i] < n * 0.004 || w[i] == 0.0 {
        return None;
    }
    let c = Color { r: sum[i].0 / w[i], g: sum[i].1 / w[i], b: sum[i].2 / w[i], a: 1.0 };
    Some(vivid(c))
}

/// Same hue, in the range where it works as an accent on dark and light glass.
pub fn vivid(c: Color) -> Color {
    let (h, s, l) = c.hsl();
    readable(Color::from_hsl(h, s.clamp(0.55, 0.85), l.clamp(0.58, 0.68)))
}
/// Same colour, only lighter where it would be lost on dark glass. A grey one stays grey.
pub fn readable(mut out: Color) -> Color {
    // Blues and violets look darker than their lightness says.
    for _ in 0..8 {
        if out.contrast(rgb(0x131318)) >= 5.0 {
            break;
        }
        out = out.mix(Color::WHITE, 0.08);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub card: Color,
    /// Buttons and the empty part of sliders, rings and switches.
    pub track: Color,
    /// What fields and pickers sit in, and what lies on top there: the chosen item.
    pub well: Color,
    pub raised: Color,
    /// Under the pointer.
    pub glow: Color,
    pub line: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// Glass tint, top and bottom.
    pub tint: (Color, Color),
    /// The opaque fallback when Windows' transparency effects are off.
    pub solid: Color,
    pub rim: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    /// The neutral glass theme: glass bends what is behind it and catches a specular rim.
    pub glass: bool,
}

impl Palette {
    pub fn new(dark: bool, accent: Color, strength: f32) -> Self {
        let (h, _, _) = accent.hsl();
        let strength = strength.clamp(0.3, 0.95);
        let on_accent = if accent.contrast(rgb(0x101014)) >= accent.contrast(Color::WHITE) { rgb(0x101014) } else { Color::WHITE };
        if dark {
            let base = Color::from_hsl(h, 0.16, 0.075);
            let deep = Color::from_hsl(h, 0.20, 0.055);
            Self {
                dark,
                text: rgb(0xf6f6f8),
                dim: Color::WHITE.alpha(0.66),
                faint: Color::WHITE.alpha(0.42),
                card: Color::WHITE.alpha(0.065),
                track: Color::WHITE.alpha(0.12),
                well: Color::WHITE.alpha(0.065),
                raised: Color::WHITE.alpha(0.17),
                glow: Color::WHITE.alpha(0.065),
                line: Color::WHITE.alpha(0.09),
                accent,
                on_accent,
                tint: (base.alpha(strength), deep.alpha((strength + 0.08).min(0.97))),
                solid: Color::from_hsl(h, 0.10, 0.09),
                rim: Color::WHITE.alpha(0.16),
                good: rgb(0x4ade80),
                warn: rgb(0xfbbf24),
                bad: rgb(0xf87171),
                glass: false,
            }
        } else {
            // White glass needs more body than black, or a dark wallpaper makes it look dirty.
            let strength = 1.0 - (1.0 - strength) * 0.62;
            let base = Color::from_hsl(h, 0.30, 0.97);
            let mut accent = accent;
            while accent.contrast(Color::WHITE) < 4.5 {
                accent = accent.mix(Color::BLACK, 0.06);
            }
            Self {
                dark,
                text: rgb(0x16161a),
                dim: Color::BLACK.alpha(0.62),
                faint: Color::BLACK.alpha(0.44),
                card: Color::WHITE.alpha(0.46),
                track: Color::BLACK.alpha(0.08),
                well: Color::BLACK.alpha(0.055),
                raised: Color::WHITE.alpha(0.88),
                glow: Color::BLACK.alpha(0.045),
                line: Color::BLACK.alpha(0.08),
                accent,
                on_accent: Color::WHITE,
                tint: (base.alpha(strength), base.mix(Color::from_hsl(h, 0.35, 0.9), 0.6).alpha((strength + 0.06).min(0.97))),
                solid: Color::from_hsl(h, 0.16, 0.95),
                rim: Color::WHITE.alpha(0.7),
                good: rgb(0x16a34a),
                warn: rgb(0xb45309),
                bad: rgb(0xdc2626),
                glass: false,
            }
        }
    }
}

impl Palette {
    /// The neutral glass palette, ported from the Nex glass theme's design tokens.
    /// No hue of the wallpaper enters it: greys, white-alpha inks and a near-white accent.
    pub fn glass(dark: bool, strength: f32) -> Self {
        let strength = strength.clamp(0.3, 0.95);
        if dark {
            let base = rgb(0x121212);
            Self {
                dark,
                text: rgb(0xc8c8c8),
                dim: rgb(0xb0b0b0),
                faint: rgb(0x888888),
                card: Color::WHITE.alpha(0.06),
                track: Color::WHITE.alpha(0.12),
                well: Color::WHITE.alpha(0.06),
                raised: Color::WHITE.alpha(0.13),
                glow: Color::WHITE.alpha(0.045),
                line: Color::WHITE.alpha(0.08),
                accent: rgb(0xededed),
                on_accent: base,
                tint: (base.alpha(strength), base.alpha((strength + 0.08).min(0.97))),
                solid: base,
                rim: Color::WHITE.alpha(0.32),
                good: rgb(0x4ade80),
                warn: rgb(0xfbbf24),
                bad: rgb(0xe06a6a),
                glass: true,
            }
        } else {
            let base = rgb(0xfafafa);
            Self {
                dark,
                text: rgb(0x373737),
                dim: rgb(0x525252),
                faint: rgb(0x737373),
                card: Color::WHITE.alpha(0.46),
                track: Color::BLACK.alpha(0.10),
                well: Color::BLACK.alpha(0.045),
                raised: Color::WHITE.alpha(0.88),
                glow: Color::BLACK.alpha(0.035),
                line: Color::BLACK.alpha(0.08),
                accent: rgb(0x171717),
                on_accent: base,
                tint: (base.alpha(strength), rgb(0xededed).alpha((strength + 0.06).min(0.97))),
                solid: base,
                rim: Color::WHITE.alpha(0.65),
                good: rgb(0x16a34a),
                warn: rgb(0xb45309),
                bad: rgb(0xb4342f),
                glass: true,
            }
        }
    }

    /// Push the text inks toward white on dark glass or black on light glass,
    /// as Nex's `--glass-ink` does: primary text at `amount`, dim at 95% and
    /// faint at 92%. `0` keeps the palette's base tones. The dim/faint weights
    /// are slightly stronger than Nex's 90/85% so all three clear 4.5:1 even
    /// at the lowest allowed tint strength.
    pub fn with_glass_ink(mut self, amount: f32) -> Self {
        let amount = amount.clamp(0.0, 1.0);
        let target = if self.dark { Color::WHITE } else { Color::BLACK };
        self.text = self.text.mix(target, amount);
        self.dim = self.dim.mix(target, amount * 0.95);
        self.faint = self.faint.mix(target, amount * 0.92);
        self
    }

    /// The subtle wash the live glass lens puts over its backdrop for this
    /// palette. Much lighter than the legacy panel tint, especially on light
    /// glass: a heavy white film was visible during a palette change on open.
    /// The lower bounds keep text at 4.5:1 across the allowed tint range.
    pub fn lens_wash(&self) -> Color {
        let a = if self.dark {
            (self.tint.0.a * 0.16).clamp(0.08, 0.12)
        } else {
            (self.tint.0.a * 0.10).clamp(0.06, 0.10)
        };
        self.tint.0.alpha(a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hsl_round_trip() {
        for c in [0x336699, 0xffcc00, 0x10ff80, 0x7f7f7f, 0xd76689] {
            let (h, s, l) = rgb(c).hsl();
            assert_eq!(Color::from_hsl(h, s, l).hex(), rgb(c).hex());
        }
    }
    #[test]
    fn a_dull_colour_becomes_readable_and_keeps_its_hue() {
        let c = readable(rgb(0x7b797d));
        assert!(c.contrast(rgb(0x131318)) >= 5.0);
        assert!(c.hsl().1 < 0.1, "grey stays grey");
        assert_eq!(readable(Color::WHITE), Color::WHITE);
    }
    #[test]
    fn accent_follows_the_image() {
        let img = |hex: u32, n: usize| [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255].repeat(n);
        let mut px = img(0x808080, 600);
        px.extend(img(0xd05070, 300));
        px.extend(img(0x3060c0, 100));
        let (h, ..) = accent(&px).unwrap().hsl();
        assert!(!(20.0..=330.0).contains(&h), "{h}");
        assert_eq!(accent(&img(0x404040, 100)), None);
        assert_eq!(accent(&[]), None);
    }
    #[test]
    fn glass_palette_keeps_its_neutral_ink_and_readable_contrast() {
        for dark in [true, false] {
            let p = Palette::glass(dark, 0.62);
            assert!(p.text.contrast(p.solid) > 7.0);
            assert!(p.on_accent.contrast(p.accent) > 3.0);
            // The accent is neutral: its channels differ by nothing, unlike the tinted palette.
            assert!((p.accent.r - p.accent.b).abs() < 1e-6);
        }
        let d = Palette::glass(true, 0.62);
        assert_eq!(d.accent.hex(), "#ededed");
        assert_eq!(d.on_accent.hex(), "#121212");
        assert_eq!(d.text.hex(), "#c8c8c8");
        let l = Palette::glass(false, 0.62);
        assert_eq!(l.accent.hex(), "#171717");
        assert_eq!(l.text.hex(), "#373737");
        // The tint strength still moves the glass tint.
        assert!(Palette::glass(true, 0.4).tint.0.a < Palette::glass(true, 0.8).tint.0.a);
    }

    #[test]
    fn glass_ink_follows_the_backdrop_with_readable_text() {
        for dark in [true, false] {
            let base = Palette::glass(dark, 0.62);
            assert_eq!(base.with_glass_ink(0.0), base);
            let inked = base.with_glass_ink(1.0);
            assert_eq!(inked.text, if dark { Color::WHITE } else { Color::BLACK });
            assert!(inked.dim.contrast(inked.solid) > base.dim.contrast(base.solid));
            assert!(inked.faint.contrast(inked.solid) > base.faint.contrast(base.solid));
        }
        let over = |bg: Color, top: Color| Color { r: top.r * top.a + bg.r * (1.0 - top.a), g: top.g * top.a + bg.g * (1.0 - top.a), b: top.b * top.a + bg.b * (1.0 - top.a), a: 1.0 };
        for strength in [0.3, 0.62, 0.95] {
            let glass = |dark: bool| {
                let p = Palette::glass(dark, strength).with_glass_ink(1.0);
                let tint = p.lens_wash();
                (p, tint)
            };
            let (dark, dark_tint) = glass(true);
            for i in 0..=47 {
                let v = i as f32 / 100.0;
                let surface = over(Color { r: v, g: v, b: v, a: 1.0 }, dark_tint);
                for ink in [dark.text, dark.dim, dark.faint] {
                    assert!(ink.contrast(surface) >= 4.5, "dark glass ink at strength {strength} backdrop {v}: {}", ink.contrast(surface));
                }
            }
            let (light, light_tint) = glass(false);
            for i in 47..=100 {
                let v = i as f32 / 100.0;
                let surface = over(Color { r: v, g: v, b: v, a: 1.0 }, light_tint);
                for ink in [light.text, light.dim, light.faint] {
                    assert!(ink.contrast(surface) >= 4.5, "light glass ink at strength {strength} backdrop {v}: {}", ink.contrast(surface));
                }
            }
        }
    }

    #[test]
    fn text_is_readable_on_every_accent() {
        for h in (0..360).step_by(15) {
            for dark in [true, false] {
                let p = Palette::new(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.7);
                assert!(p.text.contrast(p.solid) > 7.0);
                assert!(p.on_accent.contrast(p.accent) > 3.0, "hue {h} dark {dark}: {}", p.on_accent.contrast(p.accent));
            }
        }
    }
}
