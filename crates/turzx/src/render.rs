//! The picture on the TURZX display, drawn entirely in Rust with GDI/Direct2D's GDI surface and GDI text.
use smooth_core::config::{Turzx, TurzxWidgets};
use smooth_core::feeds::{Sky, Weather};
use smooth_core::i18n::tr;
use smooth_platform::image::Pixels;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;

// Material colours. Values are RGB; the framebuffer itself is BGRA.
const TEXT: [u8; 3] = [241, 245, 249];
const SUB: [u8; 3] = [148, 163, 184];
const FAINT: [u8; 3] = [100, 116, 139];
const TRACK: [u8; 3] = [35, 48, 68];
const CARD: [u8; 3] = [12, 20, 36];
const EDGE: [u8; 3] = [100, 116, 139];

const CPU: [u8; 3] = [56, 189, 248];
const GPU: [u8; 3] = [167, 139, 250];
const RAM: [u8; 3] = [52, 211, 153];
const SSD: [u8; 3] = [251, 191, 36];
const LAN: [u8; 3] = [45, 212, 191];
const SUN: [u8; 3] = [251, 146, 60];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuReading {
    pub load: f32,
    pub used: u64,
    pub total: u64,
    pub celsius: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiskReading {
    pub letter: char,
    pub used: u64,
    pub total: u64,
    pub busy: f32,
}

/// Everything the small display may show. There is deliberately no field for media, messages or accounts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameData {
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub gpu: Option<GpuReading>,
    /// At most two selected disks, in the order they were chosen.
    pub disks: Vec<DiskReading>,
    pub down: f64,
    pub up: f64,
    pub weather: Option<Weather>,
    pub town: Option<String>,
    pub weather_loading: bool,
    pub fahrenheit: bool,
    /// Local time, seconds since the Unix epoch as Windows local time counts it.
    pub local_time: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Cpu,
    Gpu,
    Ram,
    Disk,
    Lan,
    Weather,
}

fn kinds(w: &TurzxWidgets) -> Vec<Kind> {
    let mut out = vec![];
    if w.cpu {
        out.push(Kind::Cpu);
    }
    if w.gpu {
        out.push(Kind::Gpu);
    }
    if w.ram {
        out.push(Kind::Ram);
    }
    if w.disk {
        out.push(Kind::Disk);
    }
    if w.lan {
        out.push(Kind::Lan);
    }
    if w.weather {
        out.push(Kind::Weather);
    }
    out
}

fn accent(kind: Kind) -> [u8; 3] {
    match kind {
        Kind::Cpu => CPU,
        Kind::Gpu => GPU,
        Kind::Ram => RAM,
        Kind::Disk => SSD,
        Kind::Lan => LAN,
        Kind::Weather => SUN,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct R {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl R {
    fn new(x: i32, y: i32, w: i32, h: i32) -> R {
        R { x, y, w, h }
    }
    #[cfg(test)]
    fn overlaps(self, o: R) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
}

fn weight(kind: Kind, cfg: &Turzx) -> i32 {
    match kind {
        Kind::Weather => 142,
        // Two disk lines need a little more height, especially at the larger disk-font sizes.
        Kind::Disk if cfg.disks.len() >= 2 => 112,
        _ => 100,
    }
}

fn layout(w: i32, h: i32, cfg: &Turzx, order: &[Kind]) -> Vec<(Kind, R)> {
    let n = order.len();
    if n == 0 {
        return vec![];
    }
    let (margin, top, bottom, gap) = (10, 40, 10, 6);
    let (content_y, content_h) = (top, h - top - bottom);
    let mut out = Vec::with_capacity(n);
    if cfg.rotation.landscape() {
        let content_w = w - 2 * margin;
        let col_gap = 8;
        let rows = n.div_ceil(2) as i32;
        let height = (((content_h - gap * (rows - 1)) as f32 / rows as f32).floor() as i32).min(134);
        let total = rows * height + gap * (rows - 1);
        let mut y = content_y + (content_h - total).max(0) / 2;
        for row in 0..rows {
            let at = row as usize * 2;
            let count = (n - at).min(2);
            let cw = if count == 1 { content_w } else { (content_w - col_gap) / 2 };
            for col in 0..count {
                out.push((order[at + col], R::new(margin + col as i32 * (cw + col_gap), y, cw, height)));
            }
            y += height + gap;
        }
    } else {
        {
            let content_w = w - 2 * margin;
            let gap_total = gap * (n as i32 - 1);
            let weights: i32 = order.iter().map(|k| weight(*k, cfg)).sum();
            // A full screen of all six readings is about 62 px per meter and 89 px for weather. With fewer selected
            // readings the cards stay comfortably sized and the block is centred instead of becoming empty towers.
            let base = ((content_h - gap_total) * 100 / weights).min(96);
            let heights: Vec<i32> = order.iter().map(|k| base * weight(*k, cfg) / 100).collect();
            let total = heights.iter().sum::<i32>() + gap_total;
            let mut y = content_y + (content_h - total).max(0) / 2;
            for (k, ch) in order.iter().zip(heights) {
                out.push((*k, R::new(margin, y, content_w, ch)));
                y += ch + gap;
            }
        }
    }
    out
}

pub fn render(cfg: &Turzx, data: &FrameData, background: Option<&Pixels>) -> Result<Pixels, String> {
    let (w, h) = if cfg.rotation.landscape() { (480i32, 320i32) } else { (320i32, 480i32) };
    let base = background_pixels(w, h, background);
    let mut canvas = Canvas::new(w, h, &base, cfg)?;
    draw_header(&canvas, w, data);
    let order = kinds(&cfg.widgets);
    if order.is_empty() {
        canvas.text(tr("Choose what to show in Smooth"), R::new(16, h / 2 - 20, w - 32, 40), canvas.font.detail, SUB, Align::Center);
    } else {
        for (kind, r) in layout(w, h, cfg, &order) {
            draw_card(&mut canvas, kind, r, data);
        }
    }
    let mut out = Pixels { w: w as u32, h: h as u32, bgra: vec![0; w as usize * h as usize * 4] };
    unsafe {
        std::ptr::copy_nonoverlapping(canvas.bits, out.bgra.as_mut_ptr(), out.bgra.len());
    }
    // GDI text does not maintain the alpha byte of a 32-bit DIB. The screen ignores it and RGB565 drops it, but
    // PNG previews of the same frame should be opaque too.
    for p in out.bgra.as_chunks_mut::<4>().0 {
        p[3] = 255;
    }
    Ok(out)
}

fn background_pixels(w: i32, h: i32, background: Option<&Pixels>) -> Vec<u8> {
    let (uw, uh) = (w as usize, h as usize);
    let mut out = vec![0u8; uw * uh * 4];
    match background.filter(|p| p.w > 0 && p.h > 0) {
        Some(p) => {
            let scale = (uw as f32 / p.w as f32).max(uh as f32 / p.h as f32);
            let (sx0, sy0) = ((p.w as f32 - uw as f32 / scale) * 0.5, (p.h as f32 - uh as f32 / scale) * 0.5);
            for y in 0..uh {
                for x in 0..uw {
                    let sx = sx0 + (x as f32 + 0.5) / scale - 0.5;
                    let sy = sy0 + (y as f32 + 0.5) / scale - 0.5;
                    let p = bilinear(p, sx, sy);
                    // Keep the wallpaper recognisable but dark and cool enough for small white text.
                    let (r, g, b) = (p[0] * 0.40 + 4.0, p[1] * 0.40 + 7.0, p[2] * 0.40 + 15.0);
                    let i = (y * uw + x) * 4;
                    out[i] = b as u8;
                    out[i + 1] = g as u8;
                    out[i + 2] = r as u8;
                    out[i + 3] = 255;
                }
            }
        }
        None => {
            for y in 0..uh {
                for x in 0..uw {
                    let px = x as f32 / (uw - 1).max(1) as f32;
                    let py = y as f32 / (uh - 1).max(1) as f32;
                    let t = (px * 0.42 + py * 0.58).clamp(0.0, 1.0);
                    let mut r = 10.0 + 8.0 * t;
                    let mut g = 17.0 + 23.0 * t;
                    let mut b = 36.0 + 33.0 * t;
                    // A soft cyan glow behind the top-right corner, like a lit pane of smoked glass.
                    let dx = (px - 0.86) / 0.48;
                    let dy = (py - 0.08) / 0.44;
                    let glow = (-(dx * dx + dy * dy) * 1.8).exp();
                    r += glow * 8.0;
                    g += glow * 57.0;
                    b += glow * 66.0;
                    let v = 1.0 - 0.26 * ((px - 0.5).powi(2) + (py - 0.5).powi(2)).sqrt();
                    let i = (y * uw + x) * 4;
                    out[i] = (b * v).clamp(0.0, 255.0) as u8;
                    out[i + 1] = (g * v).clamp(0.0, 255.0) as u8;
                    out[i + 2] = (r * v).clamp(0.0, 255.0) as u8;
                    out[i + 3] = 255;
                }
            }
        }
    }
    out
}

/// Bilinear sample of a BGRA image in RGB channel order. Out-of-range pixels are clamped to an edge.
fn bilinear(p: &Pixels, sx: f32, sy: f32) -> [f32; 3] {
    let x = sx.max(0.0).min(p.w.saturating_sub(1) as f32);
    let y = sy.max(0.0).min(p.h.saturating_sub(1) as f32);
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(p.w - 1);
    let y1 = (y0 + 1).min(p.h - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let at = |xx: u32, yy: u32| {
        let i = ((yy * p.w + xx) * 4) as usize;
        [p.bgra[i + 2] as f32, p.bgra[i + 1] as f32, p.bgra[i] as f32]
    };
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    let mut out = [0.0f32; 3];
    for k in 0..3 {
        out[k] = (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy;
    }
    out
}

fn draw_header(c: &Canvas, w: i32, data: &FrameData) {
    // A fine start marker and the product name are the only chrome; every reading is drawn below.
    let title = format!("{}  /  {}", smooth_core::APP.to_uppercase(), tr("Performance").to_uppercase());
    c.text(&title, R::new(14, 6, w - 100, 28), c.font.header, TEXT, Align::Left);
    let minute = (data.local_time.rem_euclid(86_400) / 60) as u32;
    let clock = format!("{:02}:{:02}", minute / 60, minute % 60);
    c.text(&clock, R::new(w - 88, 6, 74, 28), c.font.header, SUB, Align::Right);
    // Tiny accent underline: enough structure without eating a row.
    let buf = unsafe { std::slice::from_raw_parts_mut(c.bits, c.w as usize * c.h as usize * 4) };
    fill_round_rect(buf, c.w as usize, c.h as usize, 14.0, 34.0, 32.0, 2.0, 1.0, CPU, 0.95);
}

fn draw_card(c: &mut Canvas, kind: Kind, r: R, data: &FrameData) {
    let ac = accent(kind);
    {
        let buf = unsafe { std::slice::from_raw_parts_mut(c.bits, c.w as usize * c.h as usize * 4) };
        let (w, h) = (c.w as usize, c.h as usize);
        // A border, then a slightly translucent pane of glass. The rounded corners are antialiased in software, so
        // they look smooth even though GDI's own primitives do not antialias.
        fill_round_rect(buf, w, h, r.x as f32, r.y as f32, r.w as f32, r.h as f32, 14.0, EDGE, 0.34);
        fill_round_rect(buf, w, h, r.x as f32 + 1.0, r.y as f32 + 1.0, r.w as f32 - 2.0, r.h as f32 - 2.0, 13.0, CARD, 0.86);
        // The little coloured rail at the left is the reading's signature.
        let rail = (r.h as f32 - 26.0).max(6.0);
        fill_round_rect(buf, w, h, r.x as f32 + 1.0, r.y as f32 + (r.h as f32 - rail) / 2.0, 3.0, rail, 1.5, ac, 0.95);
    }

    let pad = 14;
    let compact = r.h < 78;
    let top = r.y + if compact { 7 } else { 11 };
    if kind == Kind::Weather {
        c.text(&tr("Weather").to_uppercase(), R::new(r.x + pad, top, r.w - 2 * pad, 16), c.font.label, ac, Align::Left);
        let temp_h = c.sizes.big + 2;
        let temp_rc = R::new(r.x + r.w - 118, r.y + 2, 104, temp_h);
        let temp_bottom = r.y + 2 + temp_h;
        let detail_h = c.sizes.detail + 2;
        if let Some(w) = &data.weather {
            c.text(&format!("{}°", shown(data, w.temp)), temp_rc, c.font.big, TEXT, Align::Right);
            let line1 = format!("{} · {}", sky_name(w.sky), data.town.as_deref().unwrap_or(""));
            let bottom = r.y + r.h - 7;
            let y1 = (bottom - 2 * detail_h).max(temp_bottom + 1);
            c.text(&line1, R::new(r.x + pad, y1, r.w - 2 * pad, detail_h), c.font.detail, SUB, Align::Left);
            let line2 = format!("{} {}° · {:.0}%", tr("Feels like"), shown(data, w.feels), w.humidity);
            c.text(&line2, R::new(r.x + pad, y1 + detail_h, r.w - 2 * pad, detail_h), c.font.detail, FAINT, Align::Left);
        } else {
            c.text("--", temp_rc, c.font.big, TEXT, Align::Right);
            let msg = if data.town.is_none() {
                tr("Choose a town in Smooth")
            } else if data.weather_loading {
                tr("Waiting for weather")
            } else {
                tr("No weather data")
            };
            let y = (temp_bottom + 2).max(top + 18);
            c.text(msg, R::new(r.x + pad, y, r.w - 2 * pad, detail_h), c.font.detail, SUB, Align::Left);
        }
        return;
    }
    if kind == Kind::Disk && data.disks.len() >= 2 {
        draw_disks(c, r, &data.disks);
        return;
    }

    let (detail_font, detail_px) = if kind == Kind::Disk { (c.font.disk, c.sizes.disk) } else { (c.font.detail, c.sizes.detail) };
    let (label, value, detail, fraction) = match kind {
        Kind::Cpu => ("CPU", format!("{:.0}%", (data.cpu * 100.0).clamp(0.0, 100.0)), String::new(), Some(data.cpu)),
        Kind::Gpu => match &data.gpu {
            Some(g) => {
                let temp = g.celsius.map(|t| format!(" · {t:.0}°C")).unwrap_or_default();
                let detail = format!("{} / {} GB{}", gb(g.used), gb(g.total), temp);
                ("GPU", format!("{:.0}%", (g.load * 100.0).clamp(0.0, 100.0)), detail, Some(g.load))
            }
            None => ("GPU", "--".into(), tr("No graphics card found").into(), None),
        },
        Kind::Ram => (
            "RAM",
            format!("{:.0}%", if data.mem_total > 0 { data.mem_used as f32 / data.mem_total as f32 * 100.0 } else { 0.0 }),
            format!("{} / {} GB", gb(data.mem_used), gb(data.mem_total)),
            Some(if data.mem_total > 0 { data.mem_used as f32 / data.mem_total as f32 } else { 0.0 }),
        ),
        Kind::Disk => match data.disks.first() {
            Some(d) => ("SSD", format!("{:.0}%", (d.busy * 100.0).clamp(0.0, 100.0)), format!("{}: · {} / {} GB", d.letter, gb(d.used), gb(d.total)), Some(d.busy)),
            None => ("SSD", "--".into(), String::new(), None),
        },
        Kind::Lan => ("LAN", format!("↓ {}", speed(data.down)), format!("↑ {}", speed(data.up)), None),
        Kind::Weather => unreachable!(),
    };
    c.text(label, R::new(r.x + pad, top, 86, 16), c.font.label, ac, Align::Left);
    let value_font = if kind == Kind::Lan { c.font.net } else { c.font.value };
    let value_px = if kind == Kind::Lan { c.sizes.net } else { c.sizes.value };
    c.text(&value, R::new(r.x + 54, r.y + if compact { 0 } else { 2 }, r.w - 54 - pad, value_px + 4), value_font, TEXT, Align::Right);
    if !detail.is_empty() {
        let line_h = detail_px + 3;
        let dy = if compact {
            let below_label = top + 16;
            if fraction.is_some() {
                (r.y + r.h - 13 - 2 - line_h).max(below_label)
            } else {
                (r.y + value_px + 5).max(below_label)
            }
        } else {
            (r.y + value_px + 10).max(top + 18)
        };
        c.text(&detail, R::new(r.x + pad, dy, r.w - 2 * pad, line_h), detail_font, SUB, Align::Left);
    }
    if let Some(fraction) = fraction {
        let by = r.y + r.h - if compact { 13 } else { 15 };
        let (bx, bw) = (r.x + pad, r.w - 2 * pad - 4);
        let buf = unsafe { std::slice::from_raw_parts_mut(c.bits, c.w as usize * c.h as usize * 4) };
        fill_round_rect(buf, c.w as usize, c.h as usize, bx as f32, by as f32, bw as f32, 6.0, 3.0, TRACK, 0.96);
        let f = fraction.clamp(0.0, 1.0);
        if f > 0.005 {
            fill_round_rect(buf, c.w as usize, c.h as usize, bx as f32, by as f32, (bw as f32 * f).max(6.0), 6.0, 3.0, ac, 0.98);
        }
    }
}

/// Two chosen disks share one card as two compact lines: load and used/total for each drive. The letter is in the
/// card's amber accent, the figures in the ordinary text colour.
fn draw_disks(c: &Canvas, r: R, disks: &[DiskReading]) {
    let pad = 14;
    let top = r.y + if r.h < 78 { 7 } else { 11 };
    c.text("SSD", R::new(r.x + pad, top, 86, 16), c.font.label, SSD, Align::Left);
    let line_h = c.sizes.disk + 3;
    let y0 = top + 18;
    let bottom = r.y + r.h - 5;
    let avail = (bottom - y0).max(2 * line_h);
    let extra = (avail - 2 * line_h).max(0);
    let gap = (extra / 3).min(6);
    let start = y0 + (extra - gap).max(0) / 2;
    for (i, d) in disks.iter().take(2).enumerate() {
        let y = start + i as i32 * (line_h + gap);
        let letter = format!("{}:", d.letter);
        let letter_w = c.measure(&letter, c.font.disk).max(1) + 2;
        c.text(&letter, R::new(r.x + pad, y, letter_w, line_h), c.font.disk, SSD, Align::Left);
        let rest = format!("{:.0}% · {} / {} GB", (d.busy * 100.0).clamp(0.0, 100.0), gb(d.used), gb(d.total));
        let x = r.x + pad + letter_w + 3;
        c.text(&rest, R::new(x, y, r.x + r.w - pad - x, line_h), c.font.disk, TEXT, Align::Left);
    }
}

fn shown(data: &FrameData, celsius: f32) -> i32 {
    if data.fahrenheit {
        (celsius * 1.8 + 32.0).round() as i32
    } else {
        celsius.round() as i32
    }
}

fn sky_name(s: Sky) -> &'static str {
    match s {
        Sky::Clear => tr("Clear"),
        Sky::Partly => tr("Partly cloudy"),
        Sky::Cloudy => tr("Cloudy"),
        Sky::Fog => tr("Fog"),
        Sky::Rain => tr("Rain"),
        Sky::Snow => tr("Snow"),
        Sky::Storm => tr("Storm"),
    }
}

fn gb(bytes: u64) -> String {
    let n = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if n >= 100.0 {
        format!("{n:.0}")
    } else {
        format!("{n:.1}")
    }
}

fn speed(bytes: f64) -> String {
    let v = bytes.max(0.0);
    let (k, name) = if v >= 1024.0 * 1024.0 * 1024.0 {
        (1024.0 * 1024.0 * 1024.0, "GB/s")
    } else if v >= 1024.0 * 1024.0 {
        (1024.0 * 1024.0, "MB/s")
    } else if v >= 1024.0 {
        (1024.0, "KB/s")
    } else {
        (1.0, "B/s")
    };
    let x = v / k;
    if x >= 100.0 || k == 1.0 {
        format!("{x:.0} {name}")
    } else {
        format!("{x:.1} {name}")
    }
}

/// Blend one antialiased source-over pixel into the opaque BGRA framebuffer.
fn blend(buf: &mut [u8], at: usize, rgb: [u8; 3], alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    buf[at] = (buf[at] as f32 * inv + rgb[2] as f32 * a).round().clamp(0.0, 255.0) as u8;
    buf[at + 1] = (buf[at + 1] as f32 * inv + rgb[1] as f32 * a).round().clamp(0.0, 255.0) as u8;
    buf[at + 2] = (buf[at + 2] as f32 * inv + rgb[0] as f32 * a).round().clamp(0.0, 255.0) as u8;
    buf[at + 3] = 255;
}

/// Antialiased rounded rectangle in the framebuffer. Coordinates are floats so half-pixel placement stays crisp.
#[allow(clippy::too_many_arguments)]
fn fill_round_rect(buf: &mut [u8], w: usize, h: usize, x: f32, y: f32, rw: f32, rh: f32, radius: f32, rgb: [u8; 3], alpha: f32) {
    if rw <= 0.0 || rh <= 0.0 {
        return;
    }
    let x0 = x.floor().max(0.0) as usize;
    let y0 = y.floor().max(0.0) as usize;
    let x1 = (x + rw).ceil().min(w as f32).max(0.0) as usize;
    let y1 = (y + rh).ceil().min(h as f32).max(0.0) as usize;
    let radius = radius.min(rw * 0.5).min(rh * 0.5);
    let (hw, hh) = (rw * 0.5, rh * 0.5);
    let (cx, cy) = (x + hw, y + hh);
    for py in y0..y1 {
        for px in x0..x1 {
            let qx = (px as f32 + 0.5 - cx).abs() - (hw - radius);
            let qy = (py as f32 + 0.5 - cy).abs() - (hh - radius);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let inside = qx.max(qy).min(0.0);
            let d = outside + inside - radius;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend(buf, (py * w + px) * 4, rgb, alpha * cov);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Right,
    Center,
}

struct Fonts {
    label: HFONT,
    value: HFONT,
    net: HFONT,
    detail: HFONT,
    disk: HFONT,
    header: HFONT,
    big: HFONT,
}

#[derive(Clone, Copy)]
struct Sizes {
    value: i32,
    net: i32,
    detail: i32,
    disk: i32,
    big: i32,
}

struct Canvas {
    hdc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
    font: Fonts,
    sizes: Sizes,
}
impl Canvas {
    fn new(w: i32, h: i32, base: &[u8], cfg: &Turzx) -> Result<Canvas, String> {
        unsafe {
            let hdc = CreateCompatibleDC(None);
            if hdc.is_invalid() {
                return Err("TURZX: cannot create the drawing surface".into());
            }
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // top-down, the same order the display wants
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;
            let mut bits = std::ptr::null_mut::<std::ffi::c_void>();
            let dib = match CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(d) => d,
                Err(e) => {
                    let _ = DeleteDC(hdc);
                    return Err(format!("TURZX: cannot create the bitmap: {}", e.message()));
                }
            };
            let bits = bits.cast::<u8>();
            let len = w as usize * h as usize * 4;
            std::ptr::copy_nonoverlapping(base.as_ptr(), bits, len);
            let old = SelectObject(hdc, dib.into());
            SetBkMode(hdc, TRANSPARENT);
            // 0 is the original design. Value levels are 3 px apart; details and disk lines are 2 px apart.
            let detail_base = if w >= 480 { 11 } else { 10 };
            let sizes = Sizes {
                value: 28 + i32::from(cfg.value_size) * 3,
                net: 22 + i32::from(cfg.value_size) * 2,
                detail: detail_base + i32::from(cfg.detail_size) * 2,
                disk: detail_base + i32::from(cfg.disk_size) * 2,
                big: 34 + i32::from(cfg.value_size) * 2,
            };
            let font = Fonts {
                label: font(11, 600),
                value: font(sizes.value, 600),
                net: font(sizes.net, 600),
                detail: font(sizes.detail, 400),
                disk: font(sizes.disk, 400),
                header: font(11, 600),
                big: font(sizes.big, 600),
            };
            Ok(Canvas { hdc, dib, old, bits, w, h, font, sizes })
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text(&self, s: &str, r: R, font: HFONT, color: [u8; 3], align: Align) {
        if s.is_empty() || r.w <= 0 {
            return;
        }
        let mut wide: Vec<u16> = s.encode_utf16().collect();
        let mut rc = RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h };
        let mut flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
        flags |= match align {
            Align::Left => DT_LEFT,
            Align::Right => DT_RIGHT,
            Align::Center => DT_CENTER,
        };
        unsafe {
            let old = SelectObject(self.hdc, font.into());
            SetTextColor(self.hdc, COLORREF(color[0] as u32 | (color[1] as u32) << 8 | (color[2] as u32) << 16));
            DrawTextW(self.hdc, &mut wide, &mut rc, flags);
            SelectObject(self.hdc, old);
        }
    }

    fn measure(&self, s: &str, font: HFONT) -> i32 {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let mut size = windows::Win32::Foundation::SIZE::default();
        unsafe {
            let old = SelectObject(self.hdc, font.into());
            let ok = GetTextExtentPoint32W(self.hdc, &wide, &mut size).as_bool();
            SelectObject(self.hdc, old);
            if ok {
                size.cx
            } else {
                0
            }
        }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.hdc, self.old);
            for f in [self.font.label, self.font.value, self.font.net, self.font.detail, self.font.disk, self.font.header, self.font.big] {
                let _ = DeleteObject(f.into());
            }
            let _ = DeleteObject(self.dib.into());
            let _ = DeleteDC(self.hdc);
        }
    }
}

fn font(px: i32, weight: i32) -> HFONT {
    unsafe { CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::{Turzx, TurzxRotation};
    use smooth_core::date::Date;
    use smooth_core::feeds::{Day, Hour};

    fn all_widgets(mask: u32) -> TurzxWidgets {
        TurzxWidgets { cpu: mask & 1 != 0, gpu: mask & 2 != 0, ram: mask & 4 != 0, disk: mask & 8 != 0, lan: mask & 16 != 0, weather: mask & 32 != 0 }
    }

    #[test]
    fn every_subset_fits_either_orientation_without_overlapping() {
        for rotation in [TurzxRotation::Rotate90, TurzxRotation::Rotate180, TurzxRotation::Rotate270, TurzxRotation::Rotate360] {
            let (w, h) = if rotation.landscape() { (480, 320) } else { (320, 480) };
            for mask in 1..64u32 {
                let order = kinds(&all_widgets(mask));
                let cfg = Turzx { rotation, ..Default::default() };
                let cards = layout(w, h, &cfg, &order);
                assert_eq!(cards.len(), order.len());
                for (i, (_, r)) in cards.iter().enumerate() {
                    assert!(r.x >= 0 && r.y >= 40 && r.x + r.w <= w && r.y + r.h <= h - 9, "{rotation:?} {mask:#x} {r:?}");
                    for (_, other) in cards.iter().skip(i + 1) {
                        assert!(!r.overlaps(*other), "{rotation:?} {mask:#x}: {r:?} / {other:?}");
                    }
                }
            }
        }
    }

    fn sample() -> FrameData {
        let date = Date::new(2027, 1, 1);
        FrameData {
            cpu: 0.37,
            mem_used: 12_100_000_000,
            mem_total: 31_900_000_000,
            gpu: Some(GpuReading { load: 0.64, used: 3_100_000_000, total: 8_100_000_000, celsius: Some(56.0) }),
            disks: vec![DiskReading { letter: 'C', used: 274_000_000_000, total: 476_000_000_000, busy: 0.22 }],
            down: 18_600_000.0,
            up: 720_000.0,
            weather: Some(Weather {
                at: (date, 900),
                temp: 4.2,
                feels: 2.1,
                wind: 8.0,
                humidity: 83.0,
                sky: Sky::Cloudy,
                day: true,
                air: None,
                hours: vec![Hour { date, hour: 15, temp: 4.0, sky: Sky::Cloudy, rain: 10.0, light: true }],
                days: vec![Day { date, low: 1.0, high: 6.0, sky: Sky::Cloudy, rain: 10.0, uv: None, sun: None }],
            }),
            town: Some("Москва".into()),
            weather_loading: false,
            fahrenheit: false,
            local_time: 1_798_764_900,
        }
    }

    #[test]
    fn both_geometries_render_a_full_opaque_frame() {
        let data = sample();
        for (rotation, w, h) in [(TurzxRotation::Rotate90, 480, 320), (TurzxRotation::Rotate180, 320, 480), (TurzxRotation::Rotate270, 480, 320), (TurzxRotation::Rotate360, 320, 480)] {
            let cfg = Turzx { rotation, ..Default::default() };
            let p = render(&cfg, &data, None).expect("GDI rendering works on a desktop");
            assert_eq!((p.w, p.h), (w, h));
            assert!(p.bgra.as_chunks::<4>().0.iter().all(|q| q[3] == 255));
            assert!(p.bgra.as_chunks::<4>().0.iter().any(|q| q[0] > 100 || q[1] > 100 || q[2] > 100), "the frame has content");
        }
    }

    #[test]
    fn an_empty_selection_still_renders() {
        let cfg = Turzx { widgets: all_widgets(0), ..Default::default() };
        let p = render(&cfg, &FrameData::default(), None).expect("empty screen");
        assert_eq!((p.w, p.h), (480, 320));
    }

    #[test]
    fn every_font_extreme_and_two_disks_render() {
        let mut data = sample();
        data.disks.push(DiskReading { letter: 'D', used: 640_000_000_000, total: 1_900_000_000_000, busy: 0.41 });
        for (value_size, detail_size, disk_size) in [(-1, -1, -1), (3, 3, 3), (3, -1, 0), (0, 3, 1)] {
            for rotation in [TurzxRotation::Rotate90, TurzxRotation::Rotate360] {
                let cfg = Turzx { rotation, value_size, detail_size, disk_size, disks: vec!["C".into(), "D".into()], ..Default::default() };
                let p = render(&cfg, &data, None).expect("scaled layout renders");
                assert_eq!(p.w, if rotation.landscape() { 480 } else { 320 });
                assert!(p.bgra.as_chunks::<4>().0.iter().all(|q| q[3] == 255));
            }
        }
    }

    #[test]
    fn a_second_disk_gets_more_room_in_the_portrait_column() {
        let style = Turzx { rotation: TurzxRotation::Rotate360, value_size: 3, detail_size: 3, disk_size: 3, ..Default::default() };
        let one = style.clone();
        let two = Turzx { disks: vec!["C".into(), "D".into()], ..style };
        let height = |cfg: &Turzx| layout(320, 480, cfg, &kinds(&cfg.widgets)).into_iter().find(|(k, _)| *k == Kind::Disk).unwrap().1.h;
        assert!(height(&two) >= 66, "two large disk lines need room: {}", height(&two));
        assert!(height(&two) > height(&one));
    }
}
