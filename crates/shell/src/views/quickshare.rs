//! Quick Share panel: PC-to-phone local Wi-Fi file transfer with QR code pairing.
//! Reuses Smooth's glass, cards, typography, palette, and motion conventions verbatim.
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use smooth_core::quickshare::{format_bytes, format_duration_mmss, format_speed, DeviceStatus, QuickSharePhase};
use smooth_core::{rect, Rect};

const W: f32 = 432.0;
const PAD: f32 = 22.0;
const HEAD: f32 = 46.0;
const QR_BOX: f32 = 176.0;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let qs = &st.quick_share;
    let body = match qs.phase {
        QuickSharePhase::Idle => 184.0,
        QuickSharePhase::Ready => {
            let file_rows = qs.files.len().clamp(1, 3) as f32 * 30.0 + if qs.files.len() > 3 { 20.0 } else { 0.0 };
            let warn = if qs.local_only { 36.0 } else { 0.0 };
            QR_BOX + 14.0 + 54.0 + 10.0 + file_rows + 14.0 + warn + 38.0 + 28.0
        }
        QuickSharePhase::Connected => {
            let approve_h = if qs.device.as_ref().is_some_and(|d| d.status == DeviceStatus::Pending) { 114.0 } else { 0.0 };
            let prog_h = if qs.total > 0 { 96.0 } else { 62.0 };
            let file_rows = qs.files.len().clamp(1, 2) as f32 * 28.0;
            approve_h + prog_h + 12.0 + file_rows + 14.0 + 38.0
        }
        QuickSharePhase::Completed => {
            let rows = qs.completed_files.len().clamp(1, 4) as f32 * 34.0;
            94.0 + rows + 18.0 + 38.0
        }
        QuickSharePhase::Expired | QuickSharePhase::Error => 182.0,
    };
    let h = (PAD + HEAD + 12.0 + body + PAD).min((ctx.h - 32.0).max(240.0));
    (W.min((ctx.w - 24.0).max(260.0)), h)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let qs = &st.quick_share;
    let mut a = ui.p.area().inset(PAD, PAD);

    // Header
    let mut head = a.cut_top(HEAD);
    ui.icon_button(rect(head.right() - 28.0, head.y + 4.0, 30.0, 30.0), g::CLOSE, tr("Close"), Act::Close);
    head.cut_right(36.0);
    let badge = head.cut_left(40.0).center(38.0, 38.0);
    ui.p.fill(badge, 12.0, c.accent.alpha(0.18));
    ui.p.icon(g::PHONE, badge, 19.0, c.accent);
    head.cut_left(12.0);
    ui.text(tr("Send to Phone"), rect(head.x, head.y + 2.0, head.w, 24.0), 18.0, 600, c.text);
    let sub = match qs.phase {
        QuickSharePhase::Idle => tr("Local Wi-Fi transfer"),
        QuickSharePhase::Ready | QuickSharePhase::Connected => tr("Direct local Wi-Fi transfer"),
        QuickSharePhase::Completed => tr("Local Wi-Fi transfer"),
        QuickSharePhase::Expired => tr("Session expired"),
        QuickSharePhase::Error => tr("Transfer stopped"),
    };
    ui.text(sub, rect(head.x, head.y + 26.0, head.w, 17.0), 12.0, 400, c.dim);
    a.cut_top(12.0);

    match qs.phase {
        QuickSharePhase::Idle => draw_idle(ui, a),
        QuickSharePhase::Ready => draw_ready(ui, a),
        QuickSharePhase::Connected => draw_connected(ui, a),
        QuickSharePhase::Completed => draw_completed(ui, a),
        QuickSharePhase::Expired => draw_expired(ui, a),
        QuickSharePhase::Error => draw_error(ui, a),
    }
}

fn draw_idle(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    let card = a.cut_top(128.0);
    ui.card(card);
    let inner = card.inset(20.0, 18.0);
    ui.p.icon(g::SHARE, rect(inner.x, inner.y, inner.w, 28.0), 22.0, c.accent);
    ui.center(tr("Share files with any phone on your Wi-Fi"), rect(inner.x, inner.y + 34.0, inner.w, 20.0), 13.5, 600, c.text);
    ui.p.text(
        tr("No app, account or cloud required. Scan a QR code with your phone camera and download straight from your PC."),
        rect(inner.x + 8.0, inner.y + 58.0, inner.w - 16.0, 44.0),
        smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Center, color: c.dim, wrap: true },
    );
    a.cut_top(16.0);
    ui.button(a.cut_top(38.0), Some(g::FOLDER), tr("Select files…"), Kind::Primary, Act::QuickShareSelect);
}

fn draw_ready(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let qs = &st.quick_share;

    let mut top = a.cut_top(QR_BOX);
    let qr_rect = top.cut_left(QR_BOX);
    draw_qr(ui, qr_rect, qs.qr_side, &qs.qr_modules);
    top.cut_left(16.0);

    // Connection details beside QR
    let base_net = if qs.wireless { "Wi-Fi" } else { "LAN" };
    let net_label = if qs.local_only {
        tr("No local network").to_string()
    } else if !qs.adapter_name.is_empty() && !qs.adapter_name.eq_ignore_ascii_case(base_net) {
        format!("{base_net} · {}", qs.adapter_name)
    } else {
        base_net.to_string()
    };
    ui.text(&net_label, top.cut_top(16.0), 11.5, 600, if qs.local_only { c.warn } else { c.dim });
    ui.text(&qs.host_label, top.cut_top(20.0), 13.5, 600, c.text);
    top.cut_top(8.0);
    ui.text(tr("Pairing code"), top.cut_top(15.0), 11.0, 400, c.faint);
    let code_fmt = if qs.pair_code.len() == 6 { format!("{} {}", &qs.pair_code[..3], &qs.pair_code[3..]) } else { qs.pair_code.clone() };
    ui.text(&code_fmt, top.cut_top(26.0), 20.0, 600, c.accent);
    top.cut_top(8.0);
    ui.text(tr("Waiting for phone"), top.cut_top(17.0), 12.0, 400, c.dim);
    let left_s = qs.secs_left();
    let timer_r = top.cut_top(26.0);
    ui.p.fill(rect(timer_r.x, timer_r.y + 2.0, 96.0, 22.0), 11.0, c.well);
    ui.center(&format!("{} {}", tr("Expires"), format_duration_mmss(left_s)), rect(timer_r.x, timer_r.y + 2.0, 96.0, 22.0), 11.0, 600, if left_s < 60 { c.warn } else { c.dim });
    top.cut_top(10.0);
    ui.p.text(
        tr("Approval required on this PC before downloading."),
        rect(top.x, top.y, top.w, 34.0),
        smooth_compose::TextStyle { size: 11.0, weight: 400, align: Align::Left, color: c.faint, wrap: true },
    );

    a.cut_top(14.0);
    // Security & encryption transparency note
    let mut file_card = a.cut_top(54.0 + qs.files.len().clamp(1, 3) as f32 * 30.0 + if qs.files.len() > 3 { 20.0 } else { 0.0 });
    ui.card(file_card);
    file_card = file_card.inset(14.0, 10.0);
    let count_lbl = format!("{} {}", qs.files.len(), if qs.files.len() == 1 { tr("file") } else { tr("files") });
    let total_bytes: u64 = qs.files.iter().map(|f| f.size).sum();
    let mut fhead = file_card.cut_top(20.0);
    ui.right(&format_bytes(total_bytes), fhead.cut_right(80.0), 11.5, 600, c.dim);
    ui.text(&count_lbl, fhead, 11.5, 600, c.dim);
    file_card.cut_top(6.0);
    for f in qs.files.iter().take(3) {
        let mut row = file_card.cut_top(28.0);
        ui.right(&format_bytes(f.size), row.cut_right(66.0), 11.5, 400, c.faint);
        ui.p.icon(g::FILE, row.cut_left(18.0), 13.0, c.dim);
        row.cut_left(6.0);
        ui.text(&f.name, row, 12.5, 400, c.text);
    }
    if qs.files.len() > 3 {
        ui.text(&format!("+{} {}", qs.files.len() - 3, tr("more")), file_card.cut_top(18.0), 11.5, 400, c.faint);
    }
    a.cut_top(10.0);

    if qs.local_only {
        ui.para(tr("No active Wi-Fi or LAN address detected. Connect to the same network as your phone."), a.cut_top(34.0), 11.5, c.warn);
    }
    let foot = a.cut_top(38.0);
    ui.button(foot, Some(g::STOP), tr("Stop sharing"), Kind::Normal, Act::QuickShareStop);
    a.cut_top(8.0);
    ui.center(tr("Unencrypted local HTTP · Use only on trusted Wi-Fi"), a.cut_top(18.0), 10.5, 400, c.faint);
}

fn draw_connected(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let qs = &st.quick_share;

    if let Some(dev) = &qs.device {
        if dev.status == DeviceStatus::Pending {
            let mut box_r = a.cut_top(104.0);
            a.cut_top(10.0);
            ui.card(box_r);
            box_r = box_r.inset(14.0, 12.0);
            let mut head = box_r.cut_top(20.0);
            ui.p.circle(head.x + 5.0, head.cy(), 4.0, c.warn);
            head.cut_left(14.0);
            ui.text(tr("Phone wants to connect"), head, 13.0, 600, c.text);
            ui.text(&format!("{} ({})", dev.label, dev.ip), box_r.cut_top(20.0), 12.0, 400, c.dim);
            box_r.cut_top(8.0);
            let [deny, allow] = box_r.cut_top(32.0).columns(2, 8.0)[..] else { return };
            ui.button(deny, Some(g::CLOSE), tr("Deny"), Kind::Normal, Act::QuickShareDeny(dev.id.clone()));
            ui.button(allow, Some(g::CHECK), tr("Approve"), Kind::Primary, Act::QuickShareApprove(dev.id.clone()));
        }
    }

    let mut prog = a.cut_top(if qs.total > 0 { 96.0 } else { 62.0 });
    ui.card(prog);
    prog = prog.inset(14.0, 12.0);
    let mut status_row = prog.cut_top(20.0);
    let dev_name = qs.device.as_ref().map_or("Phone", |d| d.label.as_str());
    let dot_col = match qs.device.as_ref().map(|d| d.status) {
        Some(DeviceStatus::Approved) => c.good,
        Some(DeviceStatus::Denied) => c.bad,
        _ => c.warn,
    };
    ui.p.circle(status_row.x + 5.0, status_row.cy(), 4.0, dot_col);
    status_row.cut_left(14.0);
    ui.right(&format_duration_mmss(qs.secs_left()), status_row.cut_right(48.0), 11.5, 600, c.dim);
    ui.text(dev_name, status_row, 13.0, 600, c.text);
    prog.cut_top(6.0);

    if qs.total > 0 {
        ui.text(&qs.active_file_name, prog.cut_top(18.0), 12.0, 400, c.dim);
        let pct = (qs.transferred as f32 / qs.total as f32).clamp(0.0, 1.0);
        let bar = prog.cut_top(12.0);
        let track = rect(bar.x, bar.cy() - 3.0, bar.w, 6.0);
        ui.p.fill(track, 3.0, c.track);
        ui.p.fill(rect(track.x, track.y, (track.w * pct).max(6.0), 6.0), 3.0, c.accent);
        let mut meta = prog.cut_top(18.0);
        ui.right(&format_speed(qs.speed_bps), meta.cut_right(84.0), 11.5, 600, c.accent);
        ui.text(&format!("{} / {}", format_bytes(qs.transferred), format_bytes(qs.total)), meta, 11.5, 400, c.dim);
    } else {
        ui.text(
            if qs.device.as_ref().is_some_and(|d| d.status == DeviceStatus::Approved) { tr("Connected · Ready to download") } else { tr("Waiting for approval") },
            prog.cut_top(18.0),
            12.0,
            400,
            c.dim,
        );
    }
    a.cut_top(12.0);

    for f in qs.files.iter().take(2) {
        let mut row = a.cut_top(26.0);
        ui.right(&format_bytes(f.size), row.cut_right(66.0), 11.5, 400, c.faint);
        ui.p.icon(g::FILE, row.cut_left(18.0), 12.5, c.dim);
        row.cut_left(6.0);
        ui.text(&f.name, row, 12.5, 400, c.text);
    }
    a.cut_top(14.0);
    let [cancel, stop] = a.cut_top(38.0).columns(2, 8.0)[..] else { return };
    ui.button(cancel, None, tr("Cancel transfer"), Kind::Normal, Act::QuickShareCancel);
    ui.button(stop, Some(g::STOP), tr("Stop sharing"), Kind::Normal, Act::QuickShareStop);
}

fn draw_completed(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let qs = &st.quick_share;

    let mut card = a.cut_top(78.0);
    ui.card(card);
    card = card.inset(16.0, 14.0);
    let badge = card.cut_left(44.0).center(42.0, 42.0);
    ui.p.circle(badge.cx(), badge.cy(), 20.0, c.good.alpha(0.18));
    ui.p.icon(g::CHECK, badge, 19.0, c.good);
    card.cut_left(12.0);
    ui.text(tr("Transfer complete"), card.cut_top(24.0), 15.0, 600, c.text);
    ui.text(&format!("{} {}", qs.completed_files.len(), if qs.completed_files.len() == 1 { tr("file sent") } else { tr("files sent") }), card.cut_top(18.0), 12.0, 400, c.dim);
    a.cut_top(14.0);

    for (name, bytes) in qs.completed_files.iter().take(4) {
        let mut row = a.cut_top(32.0);
        ui.right(&format_bytes(*bytes), row.cut_right(72.0), 11.5, 400, c.dim);
        ui.p.icon(g::CHECK, row.cut_left(18.0), 12.5, c.good);
        row.cut_left(6.0);
        ui.text(name, row, 12.5, 400, c.text);
    }
    a.cut_top(16.0);
    let [more, done] = a.cut_top(38.0).columns(2, 8.0)[..] else { return };
    ui.button(more, Some(g::FOLDER), tr("Send more files"), Kind::Primary, Act::QuickShareSelect);
    ui.button(done, None, tr("Done"), Kind::Normal, Act::QuickShareReset);
}

fn draw_expired(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    let card = a.cut_top(126.0);
    ui.card(card);
    let inner = card.inset(18.0, 18.0);
    ui.p.icon(g::CLOCK, rect(inner.x, inner.y, inner.w, 28.0), 22.0, c.warn);
    ui.center(tr("Session expired"), rect(inner.x, inner.y + 34.0, inner.w, 20.0), 14.0, 600, c.text);
    ui.p.text(
        tr("The local sharing server has stopped automatically. Select files to start a new session."),
        rect(inner.x + 8.0, inner.y + 60.0, inner.w - 16.0, 40.0),
        smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Center, color: c.dim, wrap: true },
    );
    a.cut_top(16.0);
    ui.button(a.cut_top(38.0), Some(g::FOLDER), tr("Select files…"), Kind::Primary, Act::QuickShareSelect);
}

fn draw_error(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let card = a.cut_top(126.0);
    ui.card(card);
    let inner = card.inset(18.0, 18.0);
    ui.p.icon(g::SHIELD, rect(inner.x, inner.y, inner.w, 28.0), 22.0, c.bad);
    ui.center(tr("Could not start Quick Share"), rect(inner.x, inner.y + 34.0, inner.w, 20.0), 14.0, 600, c.text);
    let msg = st.quick_share.error.as_deref().unwrap_or(tr("Allow Smooth through Windows Firewall on your private Wi-Fi network."));
    ui.p.text(msg, rect(inner.x + 8.0, inner.y + 60.0, inner.w - 16.0, 42.0), smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Center, color: c.dim, wrap: true });
    a.cut_top(16.0);
    ui.button(a.cut_top(38.0), Some(g::FOLDER), tr("Try again"), Kind::Primary, Act::QuickShareSelect);
}

fn draw_qr(ui: &mut Ui, r: Rect, side: usize, modules: &[bool]) {
    // High-contrast white quiet zone ensures reliable mobile camera lock in dark and light themes.
    ui.p.fill(r, 14.0, Color::WHITE);
    if side == 0 || modules.len() != side * side {
        ui.p.icon(g::PHONE, r, 32.0, Color::BLACK.alpha(0.35));
        return;
    }
    let quiet = 3.0;
    let total = side as f32 + quiet * 2.0;
    let cell = r.w.min(r.h) / total;
    let ox = r.x + (r.w - total * cell) * 0.5 + quiet * cell;
    let oy = r.y + (r.h - total * cell) * 0.5 + quiet * cell;
    for y in 0..side {
        for x in 0..side {
            if modules[y * side + x] {
                ui.p.fill(rect(ox + x as f32 * cell, oy + y as f32 * cell, cell + 0.25, cell + 0.25), 0.0, Color::BLACK);
            }
        }
    }
}
