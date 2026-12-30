//! Offline converters for the Start search box: colours and Unix timestamps.
use smooth_shapes::color::{rgb, Color};

/// A parsed colour with its three CSS string forms: `#rrggbb`, `rgb(...)`, `hsl(...)`.
#[derive(Clone, Debug, PartialEq)]
pub struct ConvertedColor {
    pub color: Color,
    pub hex: String,
    pub rgb: String,
    pub hsl: String,
}

/// Parse `#rrggbb`, `#rgb`, `rgb(r, g, b)` or `hsl(h, s%, l%)` into all three formats.
pub fn parse_color(input: &str) -> Option<ConvertedColor> {
    let s = input.trim();
    let color = if let Some(h) = s.strip_prefix('#') {
        if h.len() == 3 && h.bytes().all(|b| b.is_ascii_hexdigit()) {
            let mut full = String::with_capacity(7);
            full.push('#');
            for ch in h.chars() {
                full.push(ch);
                full.push(ch);
            }
            Color::parse(&full)?
        } else {
            Color::parse(s)?
        }
    } else if let Some(inner) = strip_call(s, "rgb") {
        let parts: Vec<f32> = inner.split(',').map(|p| p.trim().parse::<f32>().ok()).collect::<Option<_>>()?;
        if parts.len() != 3 || parts.iter().any(|v| !v.is_finite() || *v < 0.0 || *v > 255.0) {
            return None;
        }
        let r = parts[0].round() as u32;
        let g = parts[1].round() as u32;
        let b = parts[2].round() as u32;
        rgb((r << 16) | (g << 8) | b)
    } else {
        let inner = strip_call(s, "hsl")?;
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() != 3 {
            return None;
        }
        let h = parts[0].trim_end_matches("deg").parse::<f32>().ok()?;
        let sat = parts[1].strip_suffix('%').unwrap_or(parts[1]).parse::<f32>().ok()?;
        let lum = parts[2].strip_suffix('%').unwrap_or(parts[2]).parse::<f32>().ok()?;
        if !h.is_finite() || !(0.0..=100.0).contains(&sat) || !(0.0..=100.0).contains(&lum) {
            return None;
        }
        Color::from_hsl(h, sat / 100.0, lum / 100.0)
    };
    Some(ConvertedColor { color, hex: color.hex(), rgb: color.css_rgb(), hsl: color.css_hsl() })
}

fn strip_call<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let inner = s.strip_suffix(')')?;
    let (head, rest) = inner.split_once('(')?;
    head.trim().eq_ignore_ascii_case(name).then_some(rest)
}

/// A converted Unix timestamp (seconds or milliseconds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvertedTime {
    pub seconds: i64,
    pub utc: String,
    pub local: String,
}

/// Parse a 10-digit (seconds) or 13-digit (milliseconds) Unix timestamp, or `now`/`unix` keywords.
pub fn parse_timestamp(input: &str, now_utc: i64, local_offset_secs: i64) -> Option<ConvertedTime> {
    let s = input.trim();
    let low = s.to_ascii_lowercase();
    let seconds = if matches!(low.as_str(), "unix" | "timestamp" | "epoch" | "now unix") {
        now_utc
    } else if s.len() == 10 && s.bytes().all(|b| b.is_ascii_digit()) {
        s.parse::<i64>().ok()?
    } else if s.len() == 13 && s.bytes().all(|b| b.is_ascii_digit()) {
        s.parse::<i64>().ok()? / 1000
    } else {
        return None;
    };
    // Keep within reasonable calendar bounds (1970..=2500).
    if !(0..=16_756_723_200).contains(&seconds) {
        return None;
    }
    Some(ConvertedTime { seconds, utc: format_epoch(seconds, "UTC"), local: format_epoch(seconds + local_offset_secs, "Local") })
}

fn format_epoch(secs: i64, zone: &str) -> String {
    let d = crate::date::Date::of(secs);
    let day_secs = secs.rem_euclid(86_400);
    let hh = day_secs / 3600;
    let mm = (day_secs % 3600) / 60;
    let ss = day_secs % 60;
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} {zone}", d.y, d.m, d.d, hh, mm, ss)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_colors() {
        let c = parse_color("#7aa2f7").unwrap();
        assert_eq!(c.hex, "#7aa2f7");
        assert_eq!(c.rgb, "rgb(122, 162, 247)");
        assert!(c.hsl.starts_with("hsl("));

        let short = parse_color("#f0a").unwrap();
        assert_eq!(short.hex, "#ff00aa");

        let from_rgb = parse_color("rgb(255, 0, 170)").unwrap();
        assert_eq!(from_rgb.hex, "#ff00aa");

        let from_hsl = parse_color("hsl(0, 100%, 50%)").unwrap();
        assert_eq!(from_hsl.hex, "#ff0000");

        assert!(parse_color("rgb(300, 0, 0)").is_none());
        assert!(parse_color("#12345").is_none());
        assert!(parse_color("hello").is_none());
    }

    #[test]
    fn converts_timestamps() {
        let t = parse_timestamp("1700000000", 1_700_000_000, 3 * 3600 + 1800).unwrap();
        assert_eq!(t.seconds, 1_700_000_000);
        assert_eq!(t.utc, "2023-11-14 22:13:20 UTC");
        assert_eq!(t.local, "2023-11-15 01:43:20 Local");

        let ms = parse_timestamp("1700000000000", 0, 0).unwrap();
        assert_eq!(ms.seconds, 1_700_000_000);

        let now = parse_timestamp("unix", 1_700_000_000, 0).unwrap();
        assert_eq!(now.seconds, 1_700_000_000);

        assert!(parse_timestamp("12345", 0, 0).is_none());
        assert!(parse_timestamp("99999999999999", 0, 0).is_none());
    }
}
