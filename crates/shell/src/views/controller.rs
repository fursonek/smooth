//! Smooth Controller dashboard panel — reuses Smooth's native Glass design system.
use crate::state::*;
use crate::ui::*;
use controller_core::{btn, GamepadState};
use controller_profiles::{DRIVING_PROFILE_ID, STANDARD_PROFILE_ID};
use smooth_core::color::rgb;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::controller_backend::{DeviceStatus, DriverStatus};
use smooth_platform::controller_host::{HostSnapshot, QrMatrix, ServerPhase};

pub const W: f32 = 468.0;
pub const H: f32 = 588.0;

pub fn size(ctx: Ctx) -> (f32, f32) {
    (W.min((ctx.w - 24.0).max(320.0)), H.min((ctx.h - 90.0).max(360.0)))
}

pub fn draw(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    let ctrl = &ui.st.controller;

    // Header: icon, title, and live phase badge.
    let mut head = a.cut_top(28.0);
    a.cut_top(8.0);
    let (badge_txt, badge_col) = phase_badge(&ctrl.phase, c);
    let bw = ui.p.measure(badge_txt, 11.5, 600) + 22.0;
    let badge = head.cut_right(bw).center(bw, 22.0);
    ui.p.fill(badge, 11.0, badge_col.alpha(0.18));
    ui.p.circle(badge.x + 9.0, badge.cy(), 3.2, badge_col);
    ui.text(badge_txt, rect(badge.x + 16.0, badge.y, badge.w - 20.0, badge.h), 11.5, 600, badge_col);

    ui.p.icon(g::GAMEPAD, head.cut_left(20.0), 16.0, c.accent);
    head.cut_left(8.0);
    ui.text(tr("Controller"), head, 15.5, 600, c.text);

    // Top row: Pairing QR + PIN (left) and Connection / Profile controls (right).
    let pair_h = 196.0;
    let pair_rect = a.cut_top(pair_h);
    a.cut_top(10.0);
    let cols = pair_rect.columns(2, 10.0);
    draw_qr_card(ui, cols[0], ctrl);
    draw_session_card(ui, cols[1], ctrl);

    // Pending approval banner when a phone attempts to pair.
    if let ServerPhase::PendingApproval { device_name, device_model, remote_addr } = &ctrl.phase {
        let banner = a.cut_top(66.0);
        a.cut_top(10.0);
        ui.p.fill(banner, 14.0, c.warn.alpha(0.14));
        let mut bi = banner.inset(12.0, 9.0);
        let btns = bi.cut_right(148.0);
        let bcols = btns.columns(2, 6.0);
        ui.button(bcols[0].center(bcols[0].w, 30.0), None, tr("Approve"), Kind::Primary, Act::ControllerApprove);
        ui.button(bcols[1].center(bcols[1].w, 30.0), None, tr("Reject"), Kind::Normal, Act::ControllerReject);
        bi.cut_right(8.0);
        ui.text(tr("Approval needed"), bi.cut_top(18.0), 12.5, 600, c.warn);
        let sub = if device_model.is_empty() { format!("{device_name} · {remote_addr}") } else { format!("{device_name} ({device_model}) · {remote_addr}") };
        ui.text(&sub, bi, 11.5, 400, c.text);
    }

    // Profile selector segmented bar.
    let prof_row = a.cut_top(38.0);
    a.cut_top(10.0);
    ui.segments(
        prof_row,
        &[
            (tr("Standard").into(), ctrl.active_profile_id == STANDARD_PROFILE_ID, Act::ControllerProfile(STANDARD_PROFILE_ID.into())),
            (tr("Driving").into(), ctrl.active_profile_id == DRIVING_PROFILE_ID, Act::ControllerProfile(DRIVING_PROFILE_ID.into())),
        ],
    );

    // Metrics row: Latency, Input rate, Virtual pad / XInput slot.
    let metrics = a.cut_top(62.0);
    a.cut_top(10.0);
    let mcols = metrics.columns(3, 8.0);
    let lat = ctrl.latency_ms.map_or_else(|| "—".into(), |ms| format!("{ms:.1} ms"));
    let rate = if ctrl.input_rate_hz > 0.5 { format!("{:.0} Hz", ctrl.input_rate_hz) } else { "—".into() };
    let (pad_val, pad_col) = match ctrl.device {
        DeviceStatus::Ready { xinput_slot: Some(i) } => (format!("{} {}", tr("Slot"), i + 1), c.good),
        DeviceStatus::Ready { xinput_slot: None } => (tr("Ready").into(), c.good),
        DeviceStatus::Plugging => (tr("Starting…").into(), c.warn),
        DeviceStatus::Failed => ("Error".into(), c.bad),
        DeviceStatus::Unplugged => (tr("Unplugged").into(), c.dim),
    };
    metric_card(ui, mcols[0], tr("Latency"), &lat, c.text);
    metric_card(ui, mcols[1], tr("Input rate"), &rate, c.text);
    metric_card(ui, mcols[2], tr("Virtual pad"), &pad_val, pad_col);

    // Driver & XInput Diagnostics card.
    let diag_h = 66.0;
    let diag = a.cut_top(diag_h);
    a.cut_top(10.0);
    ui.card(diag);
    let mut di = diag.inset(12.0, 9.0);
    let ref_btn = di.cut_right(72.0).center(72.0, 28.0);
    ui.button(ref_btn, Some(g::REFRESH), "", Kind::Quiet, Act::ControllerRefreshDiag).tip = Some(tr("Refresh").into());
    let (drv_txt, drv_col) = match &ctrl.driver {
        DriverStatus::Available { name, version, .. } => {
            let v = version.as_deref().unwrap_or("");
            (format!("{name} {v}").trim().to_string(), c.good)
        }
        DriverStatus::Missing { .. } => (tr("Not installed").into(), c.warn),
        DriverStatus::Error(e) => (e.clone(), c.bad),
    };
    let mut dline = di.cut_top(19.0);
    let dl = ui.p.measure(tr("Driver"), 12.0, 600) + 8.0;
    ui.text(tr("Driver"), dline.cut_left(dl), 12.0, 600, c.dim);
    ui.text(&drv_txt, dline, 12.0, 600, drv_col);
    let note = if !ctrl.status_note.is_empty() { ctrl.status_note.as_str() } else { ctrl.diagnostics.note.as_str() };
    ui.para(note, di, 11.0, c.faint);

    // Live controller state visualizer (interactive / test view).
    if a.h >= 62.0 {
        let vis = a.cut_top(a.h.min(96.0));
        ui.card(vis);
        draw_visualizer(ui, vis.inset(12.0, 10.0), &ctrl.last_state, ctrl.test_mode);
    }
}

fn draw_qr_card(ui: &mut Ui, r: Rect, ctrl: &HostSnapshot) {
    let c = ui.c;
    ui.card(r);
    let inner = r.inset(12.0, 12.0);
    if let Some(qr) = &ctrl.qr {
        let side = inner.w.min(inner.h - 18.0).floor();
        let box_r = rect(inner.cx() - side * 0.5, inner.y, side, side);
        draw_qr(ui, box_r, qr);
        let foot = rect(inner.x, box_r.bottom() + 4.0, inner.w, 16.0);
        ui.center(&format!("{}:{}", ctrl.host_ip, ctrl.port), foot, 11.0, 400, c.dim);
    } else {
        ui.p.icon(g::GAMEPAD, inner.inset(0.0, 26.0), 34.0, c.faint);
        ui.center(tr("Host stopped"), rect(inner.x, inner.bottom() - 40.0, inner.w, 18.0), 12.0, 600, c.dim);
        ui.center(tr("Ready to pair"), rect(inner.x, inner.bottom() - 22.0, inner.w, 18.0), 10.5, 400, c.faint);
    }
}

fn draw_qr(ui: &mut Ui, r: Rect, qr: &QrMatrix) {
    // High-contrast white quiet zone ensures reliable mobile camera scanning in both themes.
    ui.p.fill(r, 10.0, rgb(0xFFFFFF));
    let pad = 8.0;
    let grid = r.inset(pad, pad);
    let n = qr.width.max(1) as f32;
    let cell = (grid.w.min(grid.h) / n).max(1.0);
    let ox = grid.cx() - cell * n * 0.5;
    let oy = grid.cy() - cell * n * 0.5;
    let dark = rgb(0x0B0E14);
    for y in 0..qr.width {
        for x in 0..qr.width {
            if qr.is_dark(x, y) {
                ui.p.fill(rect(ox + x as f32 * cell, oy + y as f32 * cell, cell + 0.35, cell + 0.35), 0.0, dark);
            }
        }
    }
}

fn draw_session_card(ui: &mut Ui, r: Rect, ctrl: &HostSnapshot) {
    let c = ui.c;
    ui.card(r);
    let mut a = r.inset(12.0, 12.0);
    let running = !matches!(ctrl.phase, ServerPhase::Stopped | ServerPhase::Error(_));

    // PIN display
    ui.text(tr("Pairing PIN"), a.cut_top(16.0), 11.5, 400, c.dim);
    let pin_str = if ctrl.pin.is_empty() {
        "— — —  — — —".into()
    } else if ctrl.pin.len() == 6 {
        format!("{}  {}", &ctrl.pin[0..3], &ctrl.pin[3..6])
    } else {
        ctrl.pin.clone()
    };
    ui.text(&pin_str, a.cut_top(30.0), 21.0, 600, if ctrl.pin.is_empty() { c.faint } else { c.text });

    // Connected device summary
    let dev_line = match &ctrl.phase {
        ServerPhase::Connected { device_name, .. } => device_name.clone(),
        ServerPhase::PendingApproval { device_name, .. } => format!("{device_name}…"),
        ServerPhase::WaitingForPhone => tr("Waiting for phone").into(),
        _ => tr("No device connected").into(),
    };
    ui.text(&dev_line, a.cut_top(20.0), 12.0, 400, c.dim);
    a.cut_top(8.0);

    // Primary actions
    if !running {
        ui.button(a.cut_top(34.0), Some(g::PLAY), tr("Start host"), Kind::Primary, Act::ControllerStart);
    } else if matches!(ctrl.phase, ServerPhase::Connected { .. }) {
        ui.button(a.cut_top(34.0), Some(g::CLOSE), tr("Disconnect"), Kind::Normal, Act::ControllerDisconnect);
        a.cut_top(6.0);
        ui.button(a.cut_top(30.0), Some(g::STOP), tr("Stop host"), Kind::Quiet, Act::ControllerStop);
    } else {
        ui.button(a.cut_top(34.0), Some(g::STOP), tr("Stop host"), Kind::Normal, Act::ControllerStop);
        a.cut_top(6.0);
        ui.button(a.cut_top(30.0), Some(g::REFRESH), tr("Regenerate"), Kind::Quiet, Act::ControllerRegenerate);
    }

    if a.h >= 28.0 {
        a.cut_top(4.0);
        ui.button(a.cut_top(26.0), None, tr("Test controller"), if ctrl.test_mode { Kind::Primary } else { Kind::Quiet }, Act::ControllerTest);
    }
}

fn metric_card(ui: &mut Ui, r: Rect, label: &str, value: &str, col: smooth_core::color::Color) {
    ui.card(r);
    let mut a = r.inset(11.0, 9.0);
    ui.text(label, a.cut_top(16.0), 11.0, 400, ui.c.dim);
    ui.text(value, a, 15.0, 600, col);
}

fn draw_visualizer(ui: &mut Ui, r: Rect, st: &GamepadState, test_mode: bool) {
    let c = ui.c;
    let cols = r.columns(4, 8.0);

    // Left stick
    stick_viz(ui, cols[0], "L", st.left_x, st.left_y);
    // Right stick
    stick_viz(ui, cols[1], "R", st.right_x, st.right_y);

    // Triggers (LT / RT)
    let mut tr_a = cols[2].inset(0.0, 6.0);
    trigger_bar(ui, tr_a.cut_top(22.0), "LT", st.left_trigger, rgb(0xF87171));
    tr_a.cut_top(6.0);
    trigger_bar(ui, tr_a.cut_top(22.0), "RT", st.right_trigger, c.accent);

    // ABXY face buttons matching reference color coding: A green, B red, X blue, Y yellow
    let abxy = cols[3];
    let cx = abxy.cx();
    let cy = abxy.cy();
    let d = 16.0;
    face_dot(ui, cx, cy - d, "Y", rgb(0xFACC15), st.is_pressed(btn::Y) || test_mode);
    face_dot(ui, cx - d, cy, "X", rgb(0x38BDF8), st.is_pressed(btn::X));
    face_dot(ui, cx + d, cy, "B", rgb(0xEF4444), st.is_pressed(btn::B));
    face_dot(ui, cx, cy + d, "A", rgb(0x4ADE80), st.is_pressed(btn::A) || test_mode);
}

fn stick_viz(ui: &mut Ui, r: Rect, label: &str, x: f32, y: f32) {
    let c = ui.c;
    let rad = (r.w.min(r.h) * 0.42).max(16.0);
    let cx = r.cx();
    let cy = r.cy();
    ui.p.circle(cx, cy, rad, c.well);
    ui.p.ring(cx, cy, rad, 1.4, 1.0, c.line, c.line);
    let px = cx + x.clamp(-1.0, 1.0) * (rad - 6.0);
    let py = cy - y.clamp(-1.0, 1.0) * (rad - 6.0);
    ui.p.circle(px, py, 7.0, if x.abs() > 0.05 || y.abs() > 0.05 { c.accent } else { c.dim });
    ui.center(label, rect(px - 7.0, py - 7.0, 14.0, 14.0), 9.5, 600, c.on_accent);
}

fn trigger_bar(ui: &mut Ui, r: Rect, label: &str, v: f32, col: smooth_core::color::Color) {
    let c = ui.c;
    ui.text(label, rect(r.x, r.y, 20.0, r.h), 10.5, 600, c.dim);
    let bar = rect(r.x + 22.0, r.cy() - 4.0, (r.w - 22.0).max(10.0), 8.0);
    ui.p.fill(bar, 4.0, c.track);
    let fw = bar.w * v.clamp(0.0, 1.0);
    if fw > 1.0 {
        ui.p.fill(rect(bar.x, bar.y, fw.max(6.0), bar.h), 4.0, col);
    }
}

fn face_dot(ui: &mut Ui, cx: f32, cy: f32, label: &str, col: smooth_core::color::Color, on: bool) {
    let r = 9.0;
    ui.p.circle(cx, cy, r, if on { col } else { col.alpha(0.24) });
    ui.center(label, rect(cx - r, cy - r, r * 2.0, r * 2.0), 9.5, 600, if on { rgb(0x0B0E14) } else { col });
}

fn phase_badge(phase: &ServerPhase, c: smooth_core::color::Palette) -> (&'static str, smooth_core::color::Color) {
    match phase {
        ServerPhase::Stopped => (tr("Stopped"), c.dim),
        ServerPhase::Starting => (tr("Starting…"), c.warn),
        ServerPhase::WaitingForPhone => (tr("Waiting for phone"), c.accent),
        ServerPhase::PendingApproval { .. } => (tr("Approval needed"), c.warn),
        ServerPhase::Connected { .. } => (tr("Connected"), c.good),
        ServerPhase::Error(_) => ("Error", c.bad),
    }
}
