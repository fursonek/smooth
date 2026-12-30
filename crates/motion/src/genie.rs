//! 1:1 port of Cove / macOS Dock.app Genie, Scale, and Suck window-warp effects
//! (`DKGenieEffect.c` + `DKGenieOverlayController.m` tessellation). No OS code.

use std::f64::consts::PI;

pub const GENIE_DURATION_MS: f64 = 500.0;
pub const SCALE_DURATION_MS: f64 = 200.0;
pub const SUCK_DURATION_MS: f64 = 400.0;
pub const SHIFT_SLOWMO_FACTOR: f64 = 10.0;
pub const CTRL_SLOWMO_FACTOR: f64 = 2.0;
pub const WARP_MAX_VERTICES: usize = 512;

const GENIE_MAX_SAMPLES: usize = 256;
const GENIE_MIN_SPAN: f64 = 8.0;
const GENIE_MAX_SPAN: f64 = 128.0;
const GENIE_TOLERANCE: f64 = 0.6;
const GENIE_MAX_CALLS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinimizeEffect {
    Genie,
    Scale,
    Suck,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockEdge {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinimizeDirection {
    Top = 1,
    Bottom = 2,
    Right = 3,
    Left = 4,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectF {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl RectF {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct WarpVertex {
    pub local_x: f32,
    pub local_y: f32,
    pub global_x: f32,
    pub global_y: f32,
}

#[derive(Clone, Debug, Default)]
pub struct WarpMesh {
    pub mesh_width: u32,
    pub mesh_height: u32,
    pub vertices: Vec<WarpVertex>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct GpuVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub win_size: [f32; 2],
    pub alpha: f32,
    pub is_shadow: f32,
    /// Corner radius in pixels of the window as it is shown (clips the rounded rectangle).
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FramePasses {
    pub shadow_alpha: f32,
    pub shadow_pad: f32,
    pub shadow_shift_y: f32,
    pub window_alpha: f32,
}

/// Exact Dock.app / Cove duration table (`DKResolveMinimizeDurationForEffectMs`):
/// Base: Genie = 500ms, Scale = 200ms, Suck = 400ms.
/// Shift held (without Alt or Win) => 10x slow-mo; Control held => 2x slow-mo.
pub fn resolve_duration_ms(effect: MinimizeEffect, shift: bool, ctrl: bool, alt: bool, win_key: bool) -> f64 {
    let mut dur = match effect {
        MinimizeEffect::Genie => GENIE_DURATION_MS,
        MinimizeEffect::Scale => SCALE_DURATION_MS,
        MinimizeEffect::Suck => SUCK_DURATION_MS,
    };
    if shift && !win_key && !alt {
        dur *= SHIFT_SLOWMO_FACTOR;
    }
    if ctrl {
        dur *= CTRL_SLOWMO_FACTOR;
    }
    dur
}

/// Exact Dock.app / Cove direction mapping extended cleanly to Top docks as well.
pub fn direction_for_dock(edge: DockEdge, src: RectF, dst: RectF) -> MinimizeDirection {
    match edge {
        DockEdge::Left => MinimizeDirection::Left,
        DockEdge::Right => MinimizeDirection::Right,
        DockEdge::Top => {
            if src.y >= dst.y {
                MinimizeDirection::Top
            } else {
                MinimizeDirection::Bottom
            }
        }
        DockEdge::Bottom => {
            if src.y <= dst.y {
                MinimizeDirection::Bottom
            } else {
                MinimizeDirection::Top
            }
        }
    }
}

#[derive(Clone, Copy)]
struct GenieSample {
    coord: f32,
    d0: f32,
    d1: f32,
}

struct SubdivCtx {
    samples: Vec<GenieSample>,
    call_count: usize,
    curve_origin: f64,
    curve_len: f64,
    cur_dx0: f64,
    cur_dx1: f64,
}

#[inline]
fn genie_s(y: f64, curve_origin: f64, curve_len: f64) -> f64 {
    0.5 - 0.5 * (PI * (y - curve_origin) / curve_len).cos()
}

fn genie_subdivide(ctx: &mut SubdivCtx, y0: f64, y1: f64) {
    ctx.call_count += 1;
    if ctx.call_count > GENIE_MAX_CALLS || ctx.samples.len() >= GENIE_MAX_SAMPLES - 2 {
        return;
    }
    let span = (y1 - y0).abs();
    if span < GENIE_MIN_SPAN {
        return;
    }

    let ym = 0.5 * (y0 + y1);
    let s0 = genie_s(y0, ctx.curve_origin, ctx.curve_len);
    let s1 = genie_s(y1, ctx.curve_origin, ctx.curve_len);
    let sm = genie_s(ym, ctx.curve_origin, ctx.curve_len);

    let l0 = (ctx.cur_dx0 * s0) as f32;
    let r0 = (ctx.cur_dx1 * s0) as f32;
    let l1 = (ctx.cur_dx0 * s1) as f32;
    let r1 = (ctx.cur_dx1 * s1) as f32;
    let lm = (ctx.cur_dx0 * sm) as f32;
    let rm = (ctx.cur_dx1 * sm) as f32;

    if span < GENIE_MAX_SPAN {
        let err_l = (lm as f64 - 0.5 * (l0 as f64 + l1 as f64)).abs();
        let err_r = (rm as f64 - 0.5 * (r0 as f64 + r1 as f64)).abs();
        if err_l < GENIE_TOLERANCE && err_r < GENIE_TOLERANCE {
            return;
        }
    }

    genie_subdivide(ctx, y0, ym);
    if ctx.samples.len() < GENIE_MAX_SAMPLES - 2 {
        ctx.samples.push(GenieSample { coord: ym as f32, d0: lm, d1: rm });
    }
    genie_subdivide(ctx, ym, y1);
}

/// Bit-for-bit port of `DKComputeGenieMesh` (macOS Dock.app `WAGenieAnimation::perform`).
/// `progress`: `0.0` = full window at `src`, `1.0` = minimized inside `dst`.
pub fn compute_genie_mesh(src: RectF, dst: RectF, direction: MinimizeDirection, progress: f32) -> Option<WarpMesh> {
    if src.w < 1.0 || src.h < 1.0 || dst.w < 1.0 || dst.h < 1.0 {
        return None;
    }

    let t = (progress as f64).clamp(0.0, 1.0);

    // 1. Directional geometry decomposition.
    let (dx0, dx1, overlap, total_span, start_edge, win_size, dest_edge, dest_far) = match direction {
        MinimizeDirection::Bottom => {
            let dest_far = dst.y + dst.h;
            let src_bottom = src.y + src.h;
            let dx0 = dst.x - src.x;
            let dx1 = (dst.x + dst.w) - (src.x + src.w);
            let diff = dst.y - src_bottom;
            let overlap = if diff > 0.0 { 0.0 } else { diff };
            let total_span = if overlap < 0.0 { src.h } else { dst.y - src.y };
            (dx0, dx1, overlap, total_span, src.y, src.h, dst.y, dest_far)
        }
        MinimizeDirection::Top => {
            let win_size = -src.h;
            let dest_edge = dst.y + dst.h;
            let start_edge = src.y + src.h;
            let dx0 = dst.x - src.x;
            let dx1 = (dst.x + dst.w) - (src.x + src.w);
            let diff = dest_edge - src.y;
            let overlap = if diff < 0.0 { 0.0 } else { diff };
            let total_span = if overlap > 0.0 { win_size } else { dest_edge - start_edge };
            (dx0, dx1, overlap, total_span, start_edge, win_size, dest_edge, dst.y)
        }
        MinimizeDirection::Right => {
            let dest_far = dst.x + dst.w;
            let src_right = src.x + src.w;
            let dx0 = dst.y - src.y;
            let dx1 = (dst.y + dst.h) - (src.y + src.h);
            let diff = dst.x - src_right;
            let overlap = if diff > 0.0 { 0.0 } else { diff };
            let total_span = if overlap < 0.0 { src.w } else { dst.x - src.x };
            (dx0, dx1, overlap, total_span, src.x, src.w, dst.x, dest_far)
        }
        MinimizeDirection::Left => {
            let win_size = -src.w;
            let dest_edge = dst.x + dst.w;
            let start_edge = src.x + src.w;
            let dx0 = dst.y - src.y;
            let dx1 = (dst.y + dst.h) - (src.y + src.h);
            let diff = dest_edge - src.x;
            let overlap = if diff < 0.0 { 0.0 } else { diff };
            let total_span = if overlap > 0.0 { win_size } else { dest_edge - start_edge };
            (dx0, dx1, overlap, total_span, start_edge, win_size, dest_edge, dst.x)
        }
    };

    // 2. Exact two-phase logarithmic schedule & acos phase overlap.
    let lateral_mag = (2.0 * overlap).abs().max((dx0.abs() + dx1.abs()) * 0.125);
    let pinch_dur = ((lateral_mag * 0.5 + 1.0).ln() as i32) as f64 * 50.0;

    let travel_mag = total_span.abs().max(1.0);
    let mut slide_dur = ((travel_mag * 0.5 + 1.0).ln() as i32) as f64 * 50.0;
    if slide_dur < 1.0 {
        slide_dur = 50.0;
    }

    let delta_len = (total_span - win_size).abs();
    let acos_arg = (1.0 - 2.0 * (delta_len / travel_mag)).clamp(-1.0, 1.0);
    let lead_time = slide_dur * (acos_arg.acos() / PI);

    let slide_delay = if pinch_dur > lead_time { pinch_dur - lead_time } else { 0.0 };
    let mut pinch_span = pinch_dur.max(lead_time);
    if pinch_span < 1e-6 {
        pinch_span = 1.0;
    }
    let total_dur = slide_dur + slide_delay;

    let tau = total_dur * t;
    let u_pinch = tau.clamp(0.0, pinch_span) / pinch_span;
    let u_slide = (tau - slide_delay).clamp(0.0, slide_dur) / slide_dur;

    let pinch_ease = 0.5 - 0.5 * (PI * u_pinch).cos();
    let slide_ease = 0.5 - 0.5 * (PI * u_slide).cos();

    let cur_dx0 = dx0 * pinch_ease;
    let cur_dx1 = dx1 * pinch_ease;
    let cur_overlap = overlap * pinch_ease;
    let slide_dist = total_span * slide_ease;

    let mut curve_len_i = (total_span + 0.5) as i32;
    if curve_len_i == 0 {
        curve_len_i = if total_span >= 0.0 { 1 } else { -1 };
    }
    let curve_len = curve_len_i as f64;

    let curve_origin = start_edge + cur_overlap;
    let slice_start = curve_origin + slide_dist;
    let slice_end_raw = slice_start + win_size;

    let positive_dir = matches!(direction, MinimizeDirection::Bottom | MinimizeDirection::Right);
    let slice_end = if slide_ease <= 0.0 {
        slice_end_raw
    } else if positive_dir {
        slice_end_raw.min(dest_edge)
    } else {
        slice_end_raw.max(dest_edge)
    };

    // 3. Adaptive S-curve sampling.
    let mut ctx = SubdivCtx { samples: Vec::with_capacity(64), call_count: 0, curve_origin, curve_len, cur_dx0, cur_dx1 };

    let s_start = genie_s(slice_start, curve_origin, curve_len);
    ctx.samples.push(GenieSample { coord: slice_start as f32, d0: (cur_dx0 * s_start) as f32, d1: (cur_dx1 * s_start) as f32 });

    genie_subdivide(&mut ctx, slice_start, slice_end);

    let s_end = genie_s(slice_end, curve_origin, curve_len);
    ctx.samples.push(GenieSample { coord: slice_end as f32, d0: (cur_dx0 * s_end) as f32, d1: (cur_dx1 * s_end) as f32 });

    // Straight-sided tail entering the dock icon once the leading edge crosses dest_edge.
    if slide_dist.abs() > delta_len && ctx.samples.len() < GENIE_MAX_SAMPLES {
        let tail_coord = if positive_dir { slice_end_raw.min(dest_far) } else { slice_end_raw.max(dest_far) };
        ctx.samples.push(GenieSample { coord: tail_coord as f32, d0: cur_dx0 as f32, d1: cur_dx1 as f32 });
    }

    let n = ctx.samples.len();
    if n < 2 || n * 2 > WARP_MAX_VERTICES {
        return None;
    }

    // 4. Emit WarpVertex grid matching CGPointWarp layout.
    if matches!(direction, MinimizeDirection::Bottom | MinimizeDirection::Top) {
        let rev = direction == MinimizeDirection::Top;
        let y_first = ctx.samples[if rev { n - 1 } else { 0 }].coord as f64;
        let y_last = ctx.samples[if rev { 0 } else { n - 1 }].coord as f64;
        let denom = y_last - y_first;
        let scale_y = if denom.abs() > 1e-6 { src.h / denom } else { 0.0 };

        let mut vertices = Vec::with_capacity(n * 2);
        for i in 0..n {
            let sp = &ctx.samples[if rev { n - 1 - i } else { i }];
            let ly = ((sp.coord as f64 - y_first) * scale_y) as f32;
            vertices.push(WarpVertex { local_x: 0.0, local_y: ly, global_x: (src.x + sp.d0 as f64) as f32, global_y: sp.coord });
            vertices.push(WarpVertex { local_x: src.w as f32, local_y: ly, global_x: (src.x + src.w + sp.d1 as f64) as f32, global_y: sp.coord });
        }
        Some(WarpMesh { mesh_width: 2, mesh_height: n as u32, vertices })
    } else {
        let rev = direction == MinimizeDirection::Left;
        let x_first = ctx.samples[if rev { n - 1 } else { 0 }].coord as f64;
        let x_last = ctx.samples[if rev { 0 } else { n - 1 }].coord as f64;
        let denom = x_last - x_first;
        let scale_x = if denom.abs() > 1e-6 { src.w / denom } else { 0.0 };

        let mut vertices = vec![WarpVertex::default(); n * 2];
        for i in 0..n {
            let sp = &ctx.samples[if rev { n - 1 - i } else { i }];
            let lx = ((sp.coord as f64 - x_first) * scale_x) as f32;
            vertices[i] = WarpVertex { local_x: lx, local_y: 0.0, global_x: sp.coord, global_y: (src.y + sp.d0 as f64) as f32 };
            vertices[n + i] = WarpVertex { local_x: lx, local_y: src.h as f32, global_x: sp.coord, global_y: (src.y + src.h + sp.d1 as f64) as f32 };
        }
        Some(WarpMesh { mesh_width: n as u32, mesh_height: 2, vertices })
    }
}

/// Exact Dock.app / Cove Scale effect (`DKComputeScaleMesh`): 2x2 cosine-eased linear interpolation.
pub fn compute_scale_mesh(src: RectF, dst: RectF, progress: f32) -> Option<WarpMesh> {
    if src.w < 1.0 || src.h < 1.0 {
        return None;
    }
    let t = (progress as f64).clamp(0.0, 1.0);
    let u = 0.5 - 0.5 * (PI * t).cos();

    let x0 = (src.x + (dst.x - src.x) * u) as f32;
    let y0 = (src.y + (dst.y - src.y) * u) as f32;
    let x1 = ((src.x + src.w) + ((dst.x + dst.w) - (src.x + src.w)) * u) as f32;
    let y1 = ((src.y + src.h) + ((dst.y + dst.h) - (src.y + src.h)) * u) as f32;
    let w = src.w as f32;
    let h = src.h as f32;

    Some(WarpMesh {
        mesh_width: 2,
        mesh_height: 2,
        vertices: vec![
            WarpVertex { local_x: 0.0, local_y: 0.0, global_x: x0, global_y: y0 },
            WarpVertex { local_x: w, local_y: 0.0, global_x: x1, global_y: y0 },
            WarpVertex { local_x: 0.0, local_y: h, global_x: x0, global_y: y1 },
            WarpVertex { local_x: w, local_y: h, global_x: x1, global_y: y1 },
        ],
    })
}

/// Exact Dock.app / Cove Suck effect (`DKComputeSuckMesh`): 70px grid <= 20x20 radial pull.
pub fn compute_suck_mesh(src: RectF, dst: RectF, progress: f32) -> Option<WarpMesh> {
    if src.w < 1.0 || src.h < 1.0 {
        return None;
    }
    let t = (progress as f64).clamp(0.0, 1.0);
    let ease = (0.5 - 0.5 * (PI * t).cos()) as f32;

    let cells_x = ((src.w / 70.0) as i32).clamp(1, 19);
    let cells_y = ((src.h / 70.0) as i32).clamp(1, 19);

    let d_x0 = dst.x as f32;
    let d_y0 = dst.y as f32;
    let d_x1 = (dst.x + dst.w) as f32;
    let d_y1 = (dst.y + dst.h) as f32;

    let s_x0 = src.x as f32;
    let s_y0 = src.y as f32;
    let s_x1 = (src.x + src.w) as f32;
    let s_y1 = (src.y + src.h) as f32;

    let dx_l = d_x0 - s_x0;
    let dx_r = d_x1 - s_x1;
    let dy_t = d_y0 - s_y0;
    let dy_b = d_y1 - s_y1;
    let max_dist = (dx_l * dx_l + dy_t * dy_t).sqrt().max((dx_r * dx_r + dy_t * dy_t).sqrt()).max((dx_l * dx_l + dy_b * dy_b).sqrt()).max((dx_r * dx_r + dy_b * dy_b).sqrt());
    let travel = max_dist * ease;

    let mw = (cells_x + 1) as u32;
    let mh = (cells_y + 1) as u32;
    if (mw * mh) as usize > WARP_MAX_VERTICES {
        return None;
    }

    let mut vertices = Vec::with_capacity((mw * mh) as usize);
    for row in 0..=cells_y {
        let fy = row as f64 / cells_y as f64;
        let gy0 = (src.y + src.h * fy) as f32;
        let dy = (d_y0 + (d_y1 - d_y0) * fy as f32) - gy0;
        let ly = gy0 - s_y0;

        for col in 0..=cells_x {
            let fx = col as f64 / cells_x as f64;
            let gx0 = (src.x + src.w * fx) as f32;
            let dx = (d_x0 + (d_x1 - d_x0) * fx as f32) - gx0;
            let lx = gx0 - s_x0;

            let d2 = dx * dx + dy * dy;
            let (gx, gy) = if d2 > 0.0 {
                let dist = d2.sqrt();
                let rem = (dist - travel).clamp(0.0, max_dist);
                let frac = (dist - rem) / dist;
                (gx0 + dx * frac, gy0 + dy * frac)
            } else {
                (gx0, gy0)
            };
            vertices.push(WarpVertex { local_x: lx, local_y: ly, global_x: gx, global_y: gy });
        }
    }
    Some(WarpMesh { mesh_width: mw, mesh_height: mh, vertices })
}

/// Exact Cove 2-pass shadow + crossfade parameters from `DKGenieOverlayController::renderTick`.
pub fn frame_passes(progress: f32, raw: f64, minimizing: bool, fade_out_at_end: bool) -> FramePasses {
    let p = progress.clamp(0.0, 1.0);
    let shadow_alpha = (1.0 - p) * (1.0 - p) * 0.44;
    let shadow_pad = 26.0 * (1.0 - 0.6 * p);
    let shadow_shift_y = 12.0 * (1.0 - p);

    let mut window_alpha = 1.0f32;
    if minimizing {
        let fade_start = if fade_out_at_end { 0.84 } else { 0.90 };
        if p > fade_start {
            let f = ((p - fade_start) / (1.0 - fade_start)).clamp(0.0, 1.0);
            window_alpha = 1.0 - (f * f * (3.0 - 2.0 * f));
        }
    } else if fade_out_at_end && raw < 0.14 {
        let f = (raw / 0.14).clamp(0.0, 1.0) as f32;
        window_alpha = f * f * (3.0 - 2.0 * f);
    }

    FramePasses { shadow_alpha, shadow_pad, shadow_shift_y, window_alpha }
}

#[inline]
fn to_ndc(gx: f32, gy: f32, canvas: RectF) -> [f32; 2] {
    let nx = ((gx - canvas.x as f32) / canvas.w as f32) * 2.0 - 1.0;
    let ny = 1.0 - ((gy - canvas.y as f32) / canvas.h as f32) * 2.0;
    [nx, ny]
}

/// Cove's tessellator with Cove's own corner radius (10 px).
#[allow(clippy::too_many_arguments)]
pub fn emit_triangles(mesh: &WarpMesh, src: RectF, canvas: RectF, alpha: f32, is_shadow: bool, shadow_pad: f32, shadow_shift_y: f32, out: &mut Vec<GpuVertex>) -> usize {
    emit_triangles_r(mesh, src, canvas, alpha, is_shadow, shadow_pad, shadow_shift_y, 10.0, out)
}

/// Exact Cove GPU tessellator (`DKGenieOverlayController::emitTrianglesForMesh`).
/// Subdivides the cross-axis into 12 smooth segments and radially expands the tapered shadow pass.
/// `radius`: the corner radius of the window on screen, so that it can be shown unchanged.
#[allow(clippy::too_many_arguments)]
pub fn emit_triangles_r(mesh: &WarpMesh, src: RectF, canvas: RectF, alpha: f32, is_shadow: bool, shadow_pad: f32, shadow_shift_y: f32, radius: f32, out: &mut Vec<GpuVertex>) -> usize {
    if mesh.mesh_width < 2 || mesh.mesh_height < 2 || canvas.w < 1.0 || canvas.h < 1.0 {
        return 0;
    }
    let src_w = src.w.max(1.0) as f32;
    let src_h = src.h.max(1.0) as f32;
    let inv_w = 1.0 / src_w;
    let inv_h = 1.0 / src_h;
    let win_size = [src_w, src_h];

    let mw = mesh.mesh_width;
    let mh = mesh.mesh_height;
    let interp_cols = mw == 2 && mh > 2;
    let interp_rows = mh == 2 && mw > 2;
    let sub_cols = if interp_cols { 12 } else { mw - 1 };
    let sub_rows = if interp_rows { 12 } else { mh - 1 };

    let uv_pad_x = if is_shadow { shadow_pad * inv_w } else { 0.0 };
    let uv_pad_y = if is_shadow { shadow_pad * inv_h } else { 0.0 };
    let sh_flag = if is_shadow { 1.0 } else { 0.0 };

    let start_len = out.len();
    out.reserve((sub_rows * sub_cols * 6) as usize);

    for r in 0..sub_rows {
        for c in 0..sub_cols {
            let q: [WarpVertex; 4] = if interp_cols {
                let row0_l = mesh.vertices[(r * 2) as usize];
                let row0_r = mesh.vertices[(r * 2 + 1) as usize];
                let row1_l = mesh.vertices[((r + 1) * 2) as usize];
                let row1_r = mesh.vertices[((r + 1) * 2 + 1) as usize];
                let f0 = c as f32 / sub_cols as f32;
                let f1 = (c + 1) as f32 / sub_cols as f32;
                [
                    WarpVertex {
                        local_x: row0_l.local_x + (row0_r.local_x - row0_l.local_x) * f0,
                        local_y: row0_l.local_y,
                        global_x: row0_l.global_x + (row0_r.global_x - row0_l.global_x) * f0,
                        global_y: row0_l.global_y,
                    },
                    WarpVertex {
                        local_x: row0_l.local_x + (row0_r.local_x - row0_l.local_x) * f1,
                        local_y: row0_l.local_y,
                        global_x: row0_l.global_x + (row0_r.global_x - row0_l.global_x) * f1,
                        global_y: row0_l.global_y,
                    },
                    WarpVertex {
                        local_x: row1_l.local_x + (row1_r.local_x - row1_l.local_x) * f0,
                        local_y: row1_l.local_y,
                        global_x: row1_l.global_x + (row1_r.global_x - row1_l.global_x) * f0,
                        global_y: row1_l.global_y,
                    },
                    WarpVertex {
                        local_x: row1_l.local_x + (row1_r.local_x - row1_l.local_x) * f1,
                        local_y: row1_l.local_y,
                        global_x: row1_l.global_x + (row1_r.global_x - row1_l.global_x) * f1,
                        global_y: row1_l.global_y,
                    },
                ]
            } else if interp_rows {
                let col0_t = mesh.vertices[c as usize];
                let col1_t = mesh.vertices[(c + 1) as usize];
                let col0_b = mesh.vertices[(mw + c) as usize];
                let col1_b = mesh.vertices[(mw + c + 1) as usize];
                let g0 = r as f32 / sub_rows as f32;
                let g1 = (r + 1) as f32 / sub_rows as f32;
                [
                    WarpVertex {
                        local_x: col0_t.local_x,
                        local_y: col0_t.local_y + (col0_b.local_y - col0_t.local_y) * g0,
                        global_x: col0_t.global_x,
                        global_y: col0_t.global_y + (col0_b.global_y - col0_t.global_y) * g0,
                    },
                    WarpVertex {
                        local_x: col1_t.local_x,
                        local_y: col1_t.local_y + (col1_b.local_y - col1_t.local_y) * g0,
                        global_x: col1_t.global_x,
                        global_y: col1_t.global_y + (col1_b.global_y - col1_t.global_y) * g0,
                    },
                    WarpVertex {
                        local_x: col0_t.local_x,
                        local_y: col0_t.local_y + (col0_b.local_y - col0_t.local_y) * g1,
                        global_x: col0_t.global_x,
                        global_y: col0_t.global_y + (col0_b.global_y - col0_t.global_y) * g1,
                    },
                    WarpVertex {
                        local_x: col1_t.local_x,
                        local_y: col1_t.local_y + (col1_b.local_y - col1_t.local_y) * g1,
                        global_x: col1_t.global_x,
                        global_y: col1_t.global_y + (col1_b.global_y - col1_t.global_y) * g1,
                    },
                ]
            } else {
                [mesh.vertices[(r * mw + c) as usize], mesh.vertices[(r * mw + c + 1) as usize], mesh.vertices[((r + 1) * mw + c) as usize], mesh.vertices[((r + 1) * mw + c + 1) as usize]]
            };

            let mut span_x = 1.0f32;
            let mut span_y = 1.0f32;
            if is_shadow {
                let dlx = (q[1].local_x - q[0].local_x).abs();
                let dly = (q[2].local_y - q[0].local_y).abs();
                if dlx > 0.5 {
                    span_x = ((q[1].global_x - q[0].global_x).abs() / dlx).clamp(0.12, 1.0);
                }
                if dly > 0.5 {
                    span_y = ((q[2].global_y - q[0].global_y).abs() / dly).clamp(0.12, 1.0);
                }
            }

            let mut gv = [GpuVertex::default(); 4];
            for k in 0..4 {
                let mut u = q[k].local_x * inv_w;
                let mut v = q[k].local_y * inv_h;
                let mut gx = q[k].global_x;
                let mut gy = q[k].global_y;
                if is_shadow {
                    let sx = (u - 0.5) * 2.0;
                    let sy = (v - 0.5) * 2.0;
                    gx += sx * shadow_pad * span_x;
                    gy += sy * shadow_pad * span_y + shadow_shift_y * span_y;
                    u += sx * uv_pad_x;
                    v += sy * uv_pad_y;
                }
                gv[k] = GpuVertex { pos: to_ndc(gx, gy, canvas), uv: [u, v], win_size, alpha, is_shadow: sh_flag, radius };
            }

            out.push(gv[0]);
            out.push(gv[1]);
            out.push(gv[2]);
            out.push(gv[1]);
            out.push(gv[3]);
            out.push(gv[2]);
        }
    }

    out.len() - start_len
}

#[cfg(test)]
#[allow(clippy::excessive_precision)]
mod tests {
    use super::*;

    fn assert_vertex_near(actual: WarpVertex, expected: (f32, f32, f32, f32), label: &str) {
        let eps = 1e-3;
        assert!(
            (actual.local_x - expected.0).abs() < eps && (actual.local_y - expected.1).abs() < eps && (actual.global_x - expected.2).abs() < eps && (actual.global_y - expected.3).abs() < eps,
            "{label}: got ({:.5}, {:.5}, {:.5}, {:.5}) expected ({:.5}, {:.5}, {:.5}, {:.5})",
            actual.local_x,
            actual.local_y,
            actual.global_x,
            actual.global_y,
            expected.0,
            expected.1,
            expected.2,
            expected.3
        );
    }

    fn assert_mesh_matches(label: &str, mesh: Option<WarpMesh>, dims: (u32, u32), v0: (f32, f32, f32, f32), vmid: (f32, f32, f32, f32), vlast: (f32, f32, f32, f32)) {
        let m = mesh.unwrap_or_else(|| panic!("{label}: expected Some(WarpMesh)"));
        assert_eq!((m.mesh_width, m.mesh_height), dims, "{label}: mesh dims");
        let n = (m.mesh_width * m.mesh_height) as usize;
        assert_eq!(m.vertices.len(), n, "{label}: vertex count");
        assert_vertex_near(m.vertices[0], v0, &format!("{label}.v0"));
        assert_vertex_near(m.vertices[n / 2], vmid, &format!("{label}.vmid"));
        assert_vertex_near(m.vertices[n - 1], vlast, &format!("{label}.vlast"));
    }

    #[test]
    fn duration_matches_cove_table_and_slowmo_modifiers() {
        assert_eq!(resolve_duration_ms(MinimizeEffect::Genie, false, false, false, false), 500.0);
        assert_eq!(resolve_duration_ms(MinimizeEffect::Scale, false, false, false, false), 200.0);
        assert_eq!(resolve_duration_ms(MinimizeEffect::Suck, false, false, false, false), 400.0);
        assert_eq!(resolve_duration_ms(MinimizeEffect::Genie, true, false, false, false), 5000.0);
        assert_eq!(resolve_duration_ms(MinimizeEffect::Genie, false, true, false, false), 1000.0);
        assert_eq!(resolve_duration_ms(MinimizeEffect::Genie, true, true, false, false), 10000.0);
        assert_eq!(resolve_duration_ms(MinimizeEffect::Genie, true, false, true, false), 500.0);
        assert_eq!(resolve_duration_ms(MinimizeEffect::Genie, true, false, false, true), 500.0);
    }

    #[test]
    fn dock_edge_direction_matches_cove() {
        let s = RectF::new(200.0, 100.0, 900.0, 620.0);
        let d_bottom = RectF::new(1200.0, 1360.0, 48.0, 48.0);
        let d_top = RectF::new(1200.0, 12.0, 48.0, 48.0);
        assert_eq!(direction_for_dock(DockEdge::Bottom, s, d_bottom), MinimizeDirection::Bottom);
        assert_eq!(direction_for_dock(DockEdge::Bottom, RectF::new(200.0, 1400.0, 300.0, 200.0), d_top), MinimizeDirection::Top);
        assert_eq!(direction_for_dock(DockEdge::Top, s, d_top), MinimizeDirection::Top);
        assert_eq!(direction_for_dock(DockEdge::Left, s, d_bottom), MinimizeDirection::Left);
        assert_eq!(direction_for_dock(DockEdge::Right, s, d_bottom), MinimizeDirection::Right);
    }

    #[test]
    fn genie_bottom_matches_cove_c_reference_exactly() {
        let s = RectF::new(200.0, 100.0, 900.0, 620.0);
        let d = RectF::new(1200.0, 1360.0, 48.0, 48.0);
        assert_mesh_matches("bottom_0.00", compute_genie_mesh(s, d, MinimizeDirection::Bottom, 0.0), (2, 9), (0.0, 0.0, 200.0, 100.0), (900.0, 310.0, 1100.0, 410.0), (900.0, 620.0, 1100.0, 720.0));
        assert_mesh_matches(
            "bottom_0.25",
            compute_genie_mesh(s, d, MinimizeDirection::Bottom, 0.25),
            (2, 13),
            (0.0, 0.0, 201.60454, 150.86732),
            (900.0, 232.49998, 1107.07739, 383.36731),
            (900.0, 620.0, 1132.57324, 770.86731),
        );
        assert_mesh_matches(
            "bottom_0.50",
            compute_genie_mesh(s, d, MinimizeDirection::Bottom, 0.50),
            (2, 15),
            (0.0, 0.0, 495.40079, 571.77893),
            (900.0, 348.75, 1203.49255, 920.52893),
            (900.0, 620.0, 1235.86987, 1191.77893),
        );
        assert_mesh_matches(
            "bottom_0.75",
            compute_genie_mesh(s, d, MinimizeDirection::Bottom, 0.75),
            (2, 10),
            (0.0, 0.0, 1109.93335, 1115.50012),
            (0.0, 323.91013, 1186.99146, 1268.31250),
            (900.0, 620.0, 1248.0, 1408.0),
        );
        assert_mesh_matches("bottom_1.00", compute_genie_mesh(s, d, MinimizeDirection::Bottom, 1.0), (2, 3), (0.0, 0.0, 1200.0, 1360.0), (900.0, 0.0, 1248.0, 1360.0), (900.0, 620.0, 1248.0, 1408.0));
    }

    #[test]
    fn genie_top_left_right_and_overlap_match_cove_c_reference() {
        assert_mesh_matches(
            "top_0.50",
            compute_genie_mesh(RectF::new(300.0, 200.0, 800.0, 500.0), RectF::new(1000.0, 12.0, 48.0, 48.0), MinimizeDirection::Top, 0.5),
            (2, 23),
            (0.0, 0.0, 1000.0, 20.85292),
            (800.0, 183.16362, 1054.16663, 204.01654),
            (800.0, 500.0, 1090.55066, 520.85291),
        );
        assert_mesh_matches(
            "left_0.50",
            compute_genie_mesh(RectF::new(400.0, 200.0, 900.0, 600.0), RectF::new(12.0, 600.0, 48.0, 48.0), MinimizeDirection::Left, 0.5),
            (15, 2),
            (0.0, 0.0, 12.0, 600.0),
            (0.0, 600.0, 12.0, 648.0),
            (900.0, 600.0, 823.93219, 751.03473),
        );
        assert_mesh_matches(
            "right_0.50",
            compute_genie_mesh(RectF::new(200.0, 150.0, 900.0, 600.0), RectF::new(2480.0, 700.0, 48.0, 48.0), MinimizeDirection::Right, 0.5),
            (12, 2),
            (0.0, 0.0, 1340.0, 415.50732),
            (0.0, 600.0, 1340.0, 749.03455),
            (900.0, 600.0, 2240.0, 748.12134),
        );
        assert_mesh_matches(
            "overlap_0.35",
            compute_genie_mesh(RectF::new(200.0, 850.0, 800.0, 600.0), RectF::new(1200.0, 1360.0, 48.0, 48.0), MinimizeDirection::Bottom, 0.35),
            (2, 31),
            (0.0, 0.0, 200.0, 769.66077),
            (800.0, 300.0, 1110.68970, 1069.66077),
            (800.0, 600.0, 1221.37927, 1369.66077),
        );
    }

    #[test]
    fn scale_and_suck_meshes_match_cove_c_reference() {
        let s = RectF::new(200.0, 100.0, 900.0, 620.0);
        let d = RectF::new(1200.0, 1360.0, 48.0, 48.0);
        assert_mesh_matches("scale_0.50", compute_scale_mesh(s, d, 0.5), (2, 2), (0.0, 0.0, 700.0, 730.0), (0.0, 620.0, 700.0, 1064.0), (900.0, 620.0, 1174.0, 1064.0));
        assert_mesh_matches("suck_0.50", compute_suck_mesh(s, d, 0.5), (13, 9), (0.0, 0.0, 700.0, 730.0), (450.0, 310.0, 1058.35620, 1102.92505), (900.0, 620.0, 1248.0, 1408.0));
    }

    #[test]
    fn tessellation_and_frame_passes_match_cove_overlay() {
        let s = RectF::new(200.0, 100.0, 900.0, 620.0);
        let d = RectF::new(1200.0, 1360.0, 48.0, 48.0);
        let canvas = RectF::new(0.0, 0.0, 2560.0, 1440.0);
        let mesh = compute_genie_mesh(s, d, MinimizeDirection::Bottom, 0.5).unwrap();
        let mut verts = Vec::new();
        let count = emit_triangles(&mesh, s, canvas, 1.0, false, 0.0, 0.0, &mut verts);
        assert_eq!(count, 14 * 12 * 6);
        assert_eq!(verts.len(), count);
        assert_eq!(verts[0].is_shadow, 0.0);

        let mut sh = Vec::new();
        let sc = emit_triangles(&mesh, s, canvas, 0.2, true, 18.2, 6.0, &mut sh);
        assert_eq!(sc, count);
        assert_eq!(sh[0].is_shadow, 1.0);
        assert!((sh[0].alpha - 0.2).abs() < 1e-6);

        let p0 = frame_passes(0.0, 0.0, true, true);
        assert!((p0.shadow_alpha - 0.44).abs() < 1e-5);
        assert!((p0.shadow_pad - 26.0).abs() < 1e-5);
        assert!((p0.shadow_shift_y - 12.0).abs() < 1e-5);
        assert_eq!(p0.window_alpha, 1.0);

        let p_end = frame_passes(1.0, 1.0, true, true);
        assert_eq!(p_end.shadow_alpha, 0.0);
        assert_eq!(p_end.window_alpha, 0.0);

        let p_open_start = frame_passes(1.0, 0.07, false, true);
        assert!((p_open_start.window_alpha - 0.5).abs() < 1e-5);
    }

    #[test]
    fn degenerate_rects_return_none() {
        let valid = RectF::new(100.0, 100.0, 500.0, 400.0);
        let tiny = RectF::new(0.0, 0.0, 0.5, 100.0);
        assert!(compute_genie_mesh(tiny, valid, MinimizeDirection::Bottom, 0.5).is_none());
        assert!(compute_genie_mesh(valid, tiny, MinimizeDirection::Bottom, 0.5).is_none());
        assert!(compute_scale_mesh(tiny, valid, 0.5).is_none());
        assert!(compute_suck_mesh(tiny, valid, 0.5).is_none());
    }
}
