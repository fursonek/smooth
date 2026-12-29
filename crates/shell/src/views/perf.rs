//! Floating top-center Performance Island: compact pill and expanded detail view.
//! Reuses Smooth's glass, typography, palette, icons, and chart primitives verbatim.
use super::bar::load_color;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::color::{Color, Palette};
use smooth_core::config::PerfMode;
use smooth_core::i18n::tr;
use smooth_core::perf::{format_adapter_luid, format_fps, format_percent, format_speed, FpsStatus};
use smooth_core::{rect, Rect};
use std::collections::VecDeque;

pub const H: f32 = 38.0;
const DETAIL_W: f32 = 368.0;
const PAD: f32 = 16.0;

struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    x: f32,
    h: f32,
}

impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn divider(&mut self, col: Color) {
        self.gap(10.0);
        self.add(1.0, |ui, r| {
            ui.p.fill(rect(r.x, 10.0, 1.0, r.h - 20.0), 0.5, col);
        });
        self.gap(10.0);
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0.max(self.sh.measure(like, size, weight, None).0).ceil() + 1.0;
        self.add(w, |ui, r| ui.text(s, r, size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r, size, col));
    }
}

fn ram_ratio(st: &State) -> Option<f32> {
    (st.stats.mem_total > 0).then(|| (st.stats.mem_used as f32 / st.stats.mem_total as f32).clamp(0.0, 1.0))
}

fn metric_color(c: &Palette, v: Option<f32>) -> Color {
    match v {
        Some(p) if p > 0.8 => load_color(c, p),
        Some(_) => c.text,
        None => c.faint,
    }
}

fn fps_status_text(st: &State) -> &'static str {
    match st.perf_status {
        FpsStatus::Active if st.perf_fps.is_some() => tr("Foreground app"),
        FpsStatus::Active => tr("No frames detected"),
        FpsStatus::NeedsAccess => tr("Requires Performance Log Users or admin rights"),
        FpsStatus::Unavailable | FpsStatus::Off => tr("FPS telemetry is unavailable on this system"),
    }
}

pub fn compact_size(st: &State, sh: &Shared) -> (f32, f32) {
    let mut f = Flow { ui: None, sh, x: 0.0, h: H };
    compact_layout(&mut f, st);
    (f.x.ceil(), H)
}

pub fn detail_size(st: &State, ctx: Ctx) -> (f32, f32) {
    let gpu_rows = if st.stats.gpus.len() > 1 { st.stats.gpus.len() as f32 * 26.0 + 8.0 } else { 0.0 };
    let h = PAD * 2.0 + 28.0 + 8.0 + 32.0 + 10.0 + 78.0 + 10.0 + 82.0 + 10.0 + gpu_rows + 92.0;
    (DETAIL_W.min((ctx.w - 24.0).max(200.0)), h.min((ctx.h - 110.0).max(200.0)))
}

pub fn draw_compact(ui: &mut Ui) {
    let st = ui.st;
    let sh = ui.p.shared();
    let a = ui.p.area();
    let s = ui.spot(a, tr("Performance island"), a.h / 2.0, Act::PerfToggle);
    s.alt = Act::Open(What::Settings(Page::Bar));
    s.detail = format!(
        "{} {} · CPU {} · GPU {} · RAM {} · ↓ {} · ↑ {}",
        format_fps(st.perf_fps),
        tr("FPS"),
        format_percent(Some(st.stats.cpu)),
        format_percent(st.stats.gpus.first().map(|g| g.load)),
        format_percent(ram_ratio(st)),
        format_speed(st.stats.down),
        format_speed(st.stats.up)
    );
    compact_layout(&mut Flow { ui: Some(ui), sh, x: 0.0, h: a.h }, st);
}

fn compact_layout(f: &mut Flow, st: &State) {
    let c = f.ui.as_ref().map_or(st.pal, |u| u.c);
    let cpu = Some(st.stats.cpu);
    let gpu = st.stats.gpus.first().map(|g| g.load);
    let ram = ram_ratio(st);

    f.gap(14.0);
    // Prominent FPS readout
    let fps_col = if st.perf_fps.is_some() { c.accent } else { c.faint };
    f.sized(&format_fps(st.perf_fps), "144", 14.5, 700, if st.perf_fps.is_some() { c.text } else { c.faint });
    f.gap(4.0);
    f.text(tr("FPS"), 11.0, 600, fps_col);

    f.divider(c.line);

    // Compact CPU / GPU / RAM indicators
    for (glyph, label, val) in [(g::CPU, "CPU", cpu), (g::SPEED, tr("GPU"), gpu), (g::MEMORY, tr("RAM"), ram)] {
        f.icon(glyph, 12.5, c.dim);
        f.gap(4.0);
        f.text(label, 11.0, 400, c.faint);
        f.gap(3.0);
        f.sized(&format_percent(val), "100%", 12.5, 600, metric_color(&c, val));
        if label != tr("RAM") {
            f.gap(10.0);
        }
    }

    f.divider(c.line);

    // Download and upload speeds
    for (arrow, col, bps) in [('↓', c.accent, st.stats.down), ('↑', c.good, st.stats.up)] {
        f.text(&arrow.to_string(), 12.5, 600, col);
        f.gap(3.0);
        f.sized(&format_speed(bps), "88.8 MB/s", 12.0, 400, c.text);
        if arrow == '↓' {
            f.gap(8.0);
        }
    }
    f.gap(14.0);
}

fn history_slice(src: &VecDeque<f32>, len: usize) -> Vec<f32> {
    let mut v: Vec<f32> = src.iter().copied().collect();
    while v.len() < len {
        v.insert(0, 0.0);
    }
    v.split_off(v.len().saturating_sub(len))
}

pub fn draw_detail(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);

    // Header
    let mut head = a.cut_top(28.0);
    ui.icon_button(head.cut_right(26.0).center(24.0, 24.0), g::CLOSE, tr("Close"), Act::PerfToggle);
    ui.text(tr("Performance island"), head, 15.0, 600, c.text);
    a.cut_top(8.0);

    // Full-width mode selector so English and Polish labels never truncate
    let modes = [
        (tr("Off").to_string(), st.cfg.perf.mode == PerfMode::Off, Act::PerfMode(PerfMode::Off)),
        (tr("Everywhere").to_string(), st.cfg.perf.mode == PerfMode::Everywhere, Act::PerfMode(PerfMode::Everywhere)),
        (tr("Full-screen").to_string(), st.cfg.perf.mode == PerfMode::Fullscreen, Act::PerfMode(PerfMode::Fullscreen)),
    ];
    ui.segments(a.cut_top(32.0), &modes);
    a.cut_top(10.0);

    // FPS card
    let mut fps_card = a.cut_top(78.0);
    a.cut_top(10.0);
    ui.card(fps_card);
    fps_card = fps_card.inset(14.0, 10.0);
    let mut left = fps_card.cut_left(138.0);
    let top_row = left.cut_top(30.0);
    let fps_str = format_fps(st.perf_fps);
    let num_w = ui.p.measure(&fps_str, 24.0, 600) + 6.0;
    ui.text(&fps_str, rect(top_row.x, top_row.y, num_w, top_row.h), 24.0, 600, if st.perf_fps.is_some() { c.text } else { c.faint });
    ui.text(tr("FPS"), rect(top_row.x + num_w, top_row.y + 8.0, 36.0, 18.0), 12.0, 600, c.accent);
    ui.text(fps_status_text(st), left, 11.0, 400, c.dim);
    let max_fps = st.fps_history.iter().copied().fold(60.0f32, f32::max).max(1.0);
    let fps_norm: Vec<f32> = history_slice(&st.fps_history, 40).into_iter().map(|v| (v / max_fps).clamp(0.0, 1.0)).collect();
    ui.p.chart(fps_card.inset(4.0, 4.0), &fps_norm, 1.8, if st.perf_fps.is_some() { c.accent } else { c.track }, st.perf_fps.is_some());

    // CPU / GPU / RAM cards
    let cols = a.cut_top(82.0).columns(3, 8.0);
    a.cut_top(10.0);
    let cpu_v = Some(st.stats.cpu);
    let gpu_v = st.stats.gpus.first().map(|g| g.load);
    let ram_v = ram_ratio(st);
    for (r, (label, val, sub, hist)) in cols.into_iter().zip([
        ("CPU", cpu_v, String::new(), Some(history_slice(&st.cpu, 30))),
        (tr("GPU"), gpu_v, String::new(), st.stats.gpus.first().map(|g| history_slice(st.gpu.of(g.id), 30))),
        (tr("RAM"), ram_v, if st.stats.mem_total > 0 { format!("{} / {}", bytes(st.stats.mem_used), bytes(st.stats.mem_total)) } else { String::new() }, None),
    ]) {
        ui.card(r);
        let mut q = r.inset(11.0, 9.0);
        ui.text(label, q.cut_top(15.0), 11.0, 600, c.dim);
        ui.text(&format_percent(val), q.cut_top(24.0), 18.0, 600, metric_color(&c, val));
        if let Some(h) = hist {
            let col = val.map_or(c.track, |v| load_color(&c, v));
            ui.p.chart(q.inset(0.0, 2.0), &h, 1.6, col, true);
        } else if !sub.is_empty() {
            ui.text(&sub, q, 10.0, 400, c.faint);
        }
    }

    // Extra adapters when multiple GPUs are present
    if st.stats.gpus.len() > 1 {
        for (i, adapter) in st.stats.gpus.iter().enumerate() {
            let mut row = a.cut_top(22.0);
            a.cut_top(4.0);
            let label = if adapter.name.is_empty() { format_adapter_luid(i as u64, i) } else { adapter.name.clone() };
            ui.text(&label, row.cut_left(140.0), 11.5, 400, c.dim);
            ui.right(&format_percent(Some(adapter.load)), row.cut_right(42.0), 11.5, 600, c.text);
            let bar = rect(row.x + 6.0, row.cy() - 2.5, (row.w - 12.0).max(1.0), 5.0);
            ui.p.fill(bar, 2.5, c.track);
            ui.p.fill(rect(bar.x, bar.y, (bar.w * adapter.load).max(if adapter.load > 0.0 { 5.0 } else { 0.0 }), bar.h), 2.5, load_color(&c, adapter.load));
        }
        a.cut_top(8.0);
    }

    // Network card
    let net_card = a.cut_top(92.0);
    ui.card(net_card);
    let inner = net_card.inset(12.0, 10.0);
    let peak = st.traffic.iter().flat_map(|t| [t.0, t.1]).chain([st.stats.down as f32, st.stats.up as f32]).fold(64.0 * 1024.0, f32::max);
    let mut left_col = inner;
    let chart_r = left_col.cut_right(inner.w - 128.0).inset(6.0, 4.0);
    for (k, col) in [(0, c.accent), (1, c.good)] {
        let mut h: Vec<f32> = st.traffic.iter().map(|t| if k == 0 { t.0 } else { t.1 } / peak).collect();
        while h.len() < 40 {
            h.insert(0, 0.0);
        }
        ui.p.chart(chart_r, &h[h.len() - 40..], 1.6, col, k == 0);
    }
    ui.right(&format_speed(peak as f64), rect(chart_r.x, chart_r.y - 4.0, chart_r.w, 12.0), 10.0, 400, c.faint);
    for (label, bps, col) in [(tr("Download"), st.stats.down, c.accent), (tr("Upload"), st.stats.up, c.good)] {
        let row = left_col.cut_top(34.0);
        ui.p.circle(row.x + 5.0, row.y + 10.0, 3.5, col);
        ui.text(label, rect(row.x + 14.0, row.y + 2.0, row.w - 14.0, 15.0), 11.0, 400, c.dim);
        ui.text(&format_speed(bps), rect(row.x + 14.0, row.y + 16.0, row.w - 14.0, 18.0), 13.0, 600, c.text);
    }
}
