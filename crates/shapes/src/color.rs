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
    /// As style sheets write it: `rgb(47, 124, 246)`.
    pub fn css_rgb(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("rgb({}, {}, {})", q(self.r), q(self.g), q(self.b))
    }
    /// As style sheets write it: `hsl(217, 92%, 57%)`.
    pub fn css_hsl(self) -> String {
        let (h, s, l) = self.hsl();
        // A hue of 359.6 is a red again.
        format!("hsl({}, {}%, {}%)", h.round() as u32 % 360, (s * 100.0).round() as u32, (l * 100.0).round() as u32)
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
    for _ in 0..16 {
        if out.contrast(rgb(0x131318)) >= 5.0 {
            break;
        }
        out = out.mix(Color::WHITE, 0.08);
    }
    out
}

/// The colours of a contrast theme of Windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contrast {
    pub window: Color,
    pub text: Color,
    pub highlight: Color,
    pub highlight_text: Color,
    pub link: Color,
}

/// The pixel that looks like `seen` when it lies on `ground`: three premultiplied channels and the alpha. ClearType covers each channel of a
/// pixel differently, while a surface has one alpha for all three, so what the ground adds too much or too little is put into the channels.
/// `full` is how the letter looks where it covers the ground, and `most` the alpha it has there.
pub fn lift(seen: [u8; 3], ground: [u8; 3], full: [u8; 3], most: f32) -> [u8; 4] {
    // The edge of a clip is mixed with the ground and may be off by one. On a dark ground that would become a shadow.
    if (0..3).all(|i| seen[i].abs_diff(ground[i]) <= 1) {
        return [0; 4];
    }
    let mut a = 0f32;
    for i in 0..3 {
        let (s, g, f) = (seen[i] as f32, ground[i] as f32, full[i] as f32);
        // Where the colours are nearly the same, a rounding would count as a lot.
        if (f - g).abs() >= 24.0 {
            a = a.max(((s - g) / (f - g)).min(1.0) * most);
        }
        // With less than this no colour gets there. It matters for signs with colours of their own.
        a = a.max(if s > g {
            (s - g) / (255.0 - g)
        } else if s < g {
            (g - s) / g
        } else {
            0.0
        });
    }
    let a = (a * 255.0).ceil().min(255.0);
    let on = |i: usize| (seen[i] as f32 - ground[i] as f32 * (1.0 - a / 255.0)).round().clamp(0.0, a) as u8;
    [on(0), on(1), on(2), a as u8]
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
    /// The border of the glass, top and bottom.
    pub rim: (Color, Color),
    /// Set in a contrast theme: shapes get this outline, because a faint fill does not show them there.
    pub edge: Option<Color>,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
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
                faint: Color::WHITE.alpha(0.48),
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
                rim: (Color::WHITE.alpha(0.16), Color::WHITE.alpha(0.048)),
                edge: None,
                good: rgb(0x4ade80),
                warn: rgb(0xfbbf24),
                bad: rgb(0xf87171),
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
                dim: Color::BLACK.alpha(0.68),
                faint: Color::BLACK.alpha(0.56),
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
                rim: (Color::WHITE.alpha(0.7), Color::WHITE.alpha(0.21)),
                edge: None,
                good: rgb(0x16a34a),
                warn: rgb(0xb45309),
                bad: rgb(0xdc2626),
            }
        }
    }
    /// The colour behind the text, which ClearType has to know. Solid glass has only one, halfway down here. What shines through other glass
    /// nobody tells us, but the tint covers most of it, so with a middle grey behind it the guess is never far off. `None` when too much shines through.
    pub fn ground(&self, solid: bool) -> Option<Color> {
        if !solid && self.tint.0.a < 0.55 {
            return None;
        }
        let behind = if solid { self.solid } else { rgb(0x808080) };
        let on = |t: Color| behind.mix(t.alpha(1.0), t.a);
        Some(on(self.tint.0).mix(on(self.tint.1), 0.5).alpha(1.0))
    }
    /// Only the colours of the theme, and nothing that lets the desktop shine through.
    pub fn contrast(c: Contrast) -> Self {
        // People can put together themes of their own, also ones where the highlight is lost on the background.
        let (accent, on_accent) = if c.highlight.contrast(c.window) >= 3.0 { (c.highlight, c.highlight_text) } else { (c.text, c.window) };
        let warn = if c.link.contrast(c.window) >= 4.5 { c.link } else { c.text };
        Self {
            dark: c.window.luminance() < c.text.luminance(),
            text: c.text,
            dim: c.text,
            faint: c.text,
            card: c.window,
            track: c.window.mix(c.text, 0.25),
            well: c.window,
            raised: c.window,
            glow: accent.alpha(0.3),
            line: c.text,
            accent,
            on_accent,
            tint: (c.window, c.window),
            solid: c.window,
            rim: (c.text, c.text),
            edge: Some(c.text),
            good: c.text,
            warn,
            bad: warn,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn written_for_style_sheets() {
        for (c, in_rgb, in_hsl) in [(0x2f7cf6, "rgb(47, 124, 246)", "hsl(217, 92%, 57%)"), (0xffffff, "rgb(255, 255, 255)", "hsl(0, 0%, 100%)"), (0xff0001, "rgb(255, 0, 1)", "hsl(0, 100%, 50%)")] {
            assert_eq!((rgb(c).css_rgb().as_str(), rgb(c).css_hsl().as_str()), (in_rgb, in_hsl));
        }
    }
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
        assert!(readable(Color::BLACK).contrast(rgb(0x131318)) >= 5.0);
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
    /// WCAG AA for small text, on panels without glass and on what lies on them. On glass the wallpaper has a say too.
    #[test]
    fn small_grey_text_is_readable() {
        for h in (0..360).step_by(15) {
            for dark in [true, false] {
                let p = Palette::new(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.7);
                let on = |c: Color, below: Color| below.mix(c.alpha(1.0), c.a);
                for below in [p.solid, on(p.card, p.solid), on(p.well, p.solid)] {
                    let (dim, faint) = (on(p.dim, below).contrast(below), on(p.faint, below).contrast(below));
                    assert!(faint >= 4.5, "hue {h} dark {dark}: {faint}");
                    assert!(dim >= faint * 1.4, "the two greys can be told apart: {dim} {faint}");
                }
            }
        }
    }
    #[test]
    fn a_contrast_theme_stays_readable() {
        let theme = |[window, text, highlight, highlight_text, link]: [u32; 5]| Contrast {
            window: rgb(window),
            text: rgb(text),
            highlight: rgb(highlight),
            highlight_text: rgb(highlight_text),
            link: rgb(link),
        };
        // The four that come with Windows 11.
        for t in [
            [0x2d3236, 0xffffff, 0xa1bfde, 0x212d3b, 0x70ebde],
            [0x000000, 0xffffff, 0xd6b4fd, 0x2b2b2b, 0x8080ff],
            [0x202020, 0xffffff, 0x8ee3f0, 0x263b50, 0x75e9fc],
            [0xfffaef, 0x3d3d3d, 0x903909, 0xfff5e3, 0x1c5e75],
        ] {
            let p = Palette::contrast(theme(t));
            assert_eq!((p.text, p.solid, p.accent), (rgb(t[1]), rgb(t[0]), rgb(t[2])), "colours of the theme, not ours");
            for ink in [p.text, p.dim, p.faint, p.good, p.warn, p.bad] {
                assert!(ink.contrast(p.solid) >= 4.5, "{t:x?}: {}", ink.contrast(p.solid));
            }
            assert!(p.text.contrast(p.track) >= 4.5 && p.on_accent.contrast(p.accent) >= 4.5, "{t:x?}");
            assert!([p.tint.0, p.tint.1, p.rim.0, p.rim.1, p.card, p.track].iter().all(|c| c.a == 1.0), "nothing shines through");
        }
        // One made by hand, with a highlight and links nobody could see.
        let p = Palette::contrast(theme([0x000000, 0xffffff, 0x101010, 0x202020, 0x000033]));
        assert_eq!((p.accent, p.on_accent, p.warn), (Color::WHITE, Color::BLACK, Color::WHITE));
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
    /// What the compositor makes of a pixel.
    fn over(p: [u8; 4], ground: [u8; 3]) -> [f32; 3] {
        std::array::from_fn(|i| p[i] as f32 + ground[i] as f32 * (1.0 - p[3] as f32 / 255.0))
    }
    #[test]
    fn letters_look_the_same_when_they_are_lifted_off_their_ground() {
        // How much of each channel is covered: the edges of ClearType, and all or nothing.
        let edges = [[0.0, 0.0, 0.0], [0.0, 0.2, 0.7], [0.9, 0.5, 0.1], [0.3, 1.0, 0.3], [1.0, 1.0, 1.0]];
        for dark in [true, false] {
            let p = Palette::new(dark, rgb(0x4c8dff), 0.62);
            let g = p.ground(true).unwrap();
            let bytes = |c: Color| [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8);
            for col in [p.text, p.dim, p.faint, p.accent, p.bad] {
                let full = bytes(g.mix(col.alpha(1.0), col.a));
                for e in edges {
                    let seen: [u8; 3] = std::array::from_fn(|i| (bytes(g)[i] as f32 + (full[i] as f32 - bytes(g)[i] as f32) * e[i]).round() as u8);
                    let out = lift(seen, bytes(g), full, col.a);
                    assert!(out[..3].iter().all(|v| *v <= out[3]), "not premultiplied: {out:?}");
                    for (a, b) in over(out, bytes(g)).into_iter().zip(seen) {
                        assert!((a - b as f32).abs() <= 1.0, "dark {dark} {e:?}: {a} is not {b}");
                    }
                }
            }
        }
    }
    #[test]
    fn solid_glass_is_known_and_other_glass_is_guessed() {
        let bytes = |c: Color| [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8);
        for (dark, strength) in [true, false].into_iter().flat_map(|d| [0.3, 0.55, 0.62, 0.95].map(|s| (d, s))) {
            let p = Palette::new(dark, rgb(0x4c8dff), strength);
            // From top to bottom solid glass is what was counted on, but for what no eye sees.
            let g = bytes(p.ground(true).unwrap());
            for t in [p.tint.0, p.tint.1] {
                let real = bytes(p.solid.mix(t.alpha(1.0), t.a));
                assert!((0..3).all(|i| real[i].abs_diff(g[i]) <= 8), "dark {dark} {strength}: {real:?} is not {g:?}");
            }
            // Text stands out from the guess as it does from the glass.
            if let Some(g) = p.ground(false) {
                assert!(p.text.contrast(g) > 7.0 && p.on_accent.contrast(g) < 2.0, "dark {dark} {strength}");
            }
        }
        assert_eq!(Palette::new(true, rgb(0x4c8dff), 0.4).ground(false), None);
        let c = Palette::contrast(Contrast { window: Color::BLACK, text: Color::WHITE, highlight: Color::WHITE, highlight_text: Color::BLACK, link: Color::WHITE });
        assert_eq!(c.ground(true), Some(Color::BLACK));
    }
    #[test]
    fn nothing_is_lifted_where_no_letter_is() {
        assert_eq!(lift([20, 21, 22], [20, 21, 22], [255; 3], 1.0), [0; 4]);
        assert_eq!(lift([9, 11, 10], [10; 3], [255; 3], 1.0), [0; 4]);
        assert_eq!(lift([255; 3], [20, 21, 22], [255; 3], 1.0), [255; 4]);
    }
    #[test]
    fn signs_with_colours_of_their_own_stay_as_they_are() {
        let (g, white) = ([20, 21, 22], [246, 246, 248]);
        for seen in [[250, 200, 10], [0, 0, 0], [3, 90, 255]] {
            let out = lift(seen, g, white, 0.5);
            assert!(over(out, g).into_iter().zip(seen).all(|(a, b)| (a - b as f32).abs() <= 1.0), "{seen:?}: {out:?}");
        }
    }
}
