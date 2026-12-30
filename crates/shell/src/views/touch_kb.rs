//! Built-in focus-free touch keyboard view (QWERTY / AZERTY / QWERTZ).
//! Supports bottom full-width, left/right docked and floating modes, Spacebar trackpad,
//! long-press diacritics, and quick clipboard paste.
use crate::state::*;
use crate::ui::{g, Ctx, Ui};
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use smooth_core::touch_kb::{self, KeyAction, KeyMap, ShiftState};
use smooth_core::{rect, Rect};
use std::time::Instant;

const GAP_X_FULL: f32 = 8.0;
const GAP_Y_FULL: f32 = 9.0;
const GAP_X_COMPACT: f32 = 6.0;
const GAP_Y_COMPACT: f32 = 7.0;
const PAD_X_FULL: f32 = 16.0;
const PAD_X_COMPACT: f32 = 11.0;
const PAD_TOP: f32 = 7.0;
const PAD_BOT: f32 = 11.0;
const HEADER_H: f32 = 30.0;
const KEY_H_FULL: f32 = 54.0;
const KEY_H_COMPACT: f32 = 46.0;

pub fn active_map(st: &State) -> KeyMap {
    st.touch_kb.map.unwrap_or_else(|| {
        let lang: &str = match st.keyboard.layout() {
            Some(l) => l.language.as_str(),
            None => smooth_core::i18n::language_code(),
        };
        KeyMap::for_language(lang)
    })
}

pub fn effective_dock(st: &State) -> TouchKbDock {
    st.touch_kb.dock
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let kb = &st.touch_kb;
    let (w, key_h, gap_y) = if kb.floating {
        ((ctx.w - 32.0).clamp(430.0, 560.0), KEY_H_COMPACT, GAP_Y_COMPACT)
    } else {
        match effective_dock(st) {
            TouchKbDock::Full => ((ctx.w - 16.0).clamp(520.0, 1180.0), KEY_H_FULL, GAP_Y_FULL),
            TouchKbDock::Left | TouchKbDock::Right => ((ctx.w * 0.44).clamp(440.0, 580.0).min((ctx.w - 24.0).max(360.0)), KEY_H_COMPACT, GAP_Y_COMPACT),
        }
    };
    let h = PAD_TOP + HEADER_H + 6.0 + key_h * 4.0 + gap_y * 3.0 + PAD_BOT;
    (w.round(), h.min((ctx.h - 24.0).max(210.0)).round())
}

pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let c = ui.c;
    let kb = &st.touch_kb;
    let area = ui.p.area();
    let full = !kb.floating && effective_dock(st) == TouchKbDock::Full;
    let pad_x = if full { PAD_X_FULL } else { PAD_X_COMPACT };
    let gap_x = if full { GAP_X_FULL } else { GAP_X_COMPACT };
    let gap_y = if full { GAP_Y_FULL } else { GAP_Y_COMPACT };
    let dark = c.dark;
    let map = active_map(st);

    // Header: top drag handle + Undo/Ctrl on left + hide icon on right (or accents / clipboard strip).
    let header_r = rect(pad_x, PAD_TOP, (area.w - pad_x * 2.0).max(1.0), HEADER_H);
    draw_header(ui, header_r, dark);

    // Keyboard grid — always LTR regardless of UI reading direction.
    let was_mirrored = ui.p.mirrored();
    ui.p.mirror(false);

    let grid_y = header_r.bottom() + 6.0;
    let grid_h = (area.h - grid_y - PAD_BOT).max(120.0);
    let key_h = ((grid_h - gap_y * 3.0) / 4.0).floor().max(26.0);
    let all_rows = touch_kb::rows(map, kb.layer);
    let now = Instant::now();
    let flashed = kb.flash.filter(|(_, until)| now < *until).map(|(a, _)| a);
    let upper = kb.shift.upper();

    let key_bg = if dark { Color::WHITE.alpha(0.085) } else { Color::WHITE.alpha(0.68) };
    let mod_bg = if dark { Color::WHITE.alpha(0.05) } else { Color::BLACK.alpha(0.055) };
    let pressed_bg = if dark { Color::WHITE.alpha(0.22) } else { Color::BLACK.alpha(0.14) };
    let enter_bg = c.accent.alpha(if dark { 0.82 } else { 0.90 });

    let mut y = grid_y;
    for row in all_rows {
        let total_w: f32 = row.iter().map(|k| k.weight).sum();
        let avail_w = (area.w - pad_x * 2.0 - gap_x * (row.len().saturating_sub(1) as f32)).max(1.0);
        let mut x = pad_x;

        // Center 9-key middle rows slightly (as in QWERTY/QWERTZ).
        let row_offset = if row.len() == 9 { (avail_w / 10.0) * 0.48 } else { 0.0 };
        let row_avail = (avail_w - row_offset * 2.0).max(1.0);
        x += row_offset;

        for (i, key) in row.iter().enumerate() {
            let kw = if i + 1 == row.len() { (area.w - pad_x - row_offset - x).max(20.0) } else { (row_avail * (key.weight / total_w)).round() };
            let r = rect(x, y, kw, key_h);
            let is_pressed = flashed == Some(key.action) || (key.action == KeyAction::Space && kb.trackpad);
            let is_enter = key.action == KeyAction::Enter;
            let is_active_shift = key.action == KeyAction::Shift && kb.shift != ShiftState::Off;
            let is_active_clips = key.action == KeyAction::Clips && kb.show_clips;
            let is_mod = !matches!(key.action, KeyAction::Char(_) | KeyAction::Space);

            let rad = if full { 12.0 } else { 10.0 };
            let fill = if is_pressed {
                pressed_bg
            } else if is_enter {
                enter_bg
            } else if is_active_shift || is_active_clips {
                if dark {
                    Color::WHITE.alpha(0.24)
                } else {
                    c.accent.alpha(0.20)
                }
            } else if is_mod {
                mod_bg
            } else {
                key_bg
            };

            ui.p.fill(r, rad, fill);
            if let Some(edge) = c.edge {
                ui.p.stroke(r, rad, 1.0, edge);
            } else {
                let rim = if dark { Color::WHITE.alpha(0.08) } else { Color::BLACK.alpha(0.08) };
                ui.p.stroke(r, rad, 0.75, rim);
            }

            let ink = if is_enter {
                Color::WHITE
            } else if is_mod && !is_active_shift && !is_active_clips {
                c.text.alpha(0.84)
            } else {
                c.text
            };

            let font_sz = if full { 19.0 } else { 17.0 };
            let mod_sz = if full { 13.5 } else { 12.5 };

            match key.action {
                KeyAction::Char(ch) => {
                    let c_out = touch_kb::apply_case(ch, upper);
                    let mut buf = [0u8; 4];
                    let s = c_out.encode_utf8(&mut buf);
                    ui.center(s, r.offset(0.0, -0.5), font_sz, 400, ink);
                }
                KeyAction::Shift => {
                    draw_shift_glyph(ui, r, ink, kb.shift == ShiftState::Locked);
                }
                KeyAction::Backspace => {
                    draw_backspace_glyph(ui, r, ink);
                }
                KeyAction::Enter => {
                    draw_enter_glyph(ui, r, ink);
                }
                KeyAction::Layer(target) => {
                    let txt = match target {
                        touch_kb::KeyLayer::Numbers => "123",
                        touch_kb::KeyLayer::Symbols => "#+=",
                        touch_kb::KeyLayer::Letters => "ABC",
                    };
                    ui.center(txt, r, mod_sz, 500, ink);
                }
                KeyAction::Globe => {
                    ui.p.icon(g::GLOBE, r, if full { 16.0 } else { 14.5 }, ink);
                }
                KeyAction::Clips => {
                    ui.p.icon(g::PASTE, r, if full { 15.0 } else { 14.0 }, ink);
                }
                KeyAction::Space => {
                    if kb.trackpad {
                        ui.center(tr("Move cursor"), r, 12.0, 500, c.accent);
                    } else {
                        let tag = map.code();
                        let tw = ui.p.measure(tag, 10.0, 500) + 12.0;
                        ui.center(tag, rect(r.right() - tw - 4.0, r.bottom() - 18.0, tw, 14.0), 10.0, 500, c.dim.alpha(0.65));
                    }
                }
                _ => {}
            }

            let label: String = match key.action {
                KeyAction::Char(ch) => touch_kb::apply_case(ch, upper).to_string(),
                KeyAction::Space => tr("Space").into(),
                KeyAction::Backspace => tr("Backspace").into(),
                KeyAction::Enter => tr("Enter").into(),
                KeyAction::Shift => tr("Shift").into(),
                KeyAction::Layer(_) => "123".into(),
                KeyAction::Globe => tr("Keyboard language").into(),
                KeyAction::Clips => tr("Clipboard").into(),
                _ => String::new(),
            };
            let s = ui.spot(r, &label, rad, Act::KeyTap(key.action));
            s.glow = None;

            x += kw + gap_x;
        }
        y += key_h + gap_y;
    }

    ui.p.mirror(was_mirrored);
}

fn draw_header(ui: &mut Ui, r: Rect, dark: bool) {
    let st = ui.st;
    let c = ui.c;
    let kb = &st.touch_kb;

    if let Some(accents) = kb.accents {
        let count = accents.len().min(9);
        let close_w = 28.0;
        let btn_w = ((r.w - close_w - 6.0) / count.max(1) as f32).min(46.0);
        let total = btn_w * count as f32;
        let mut ax = r.x + ((r.w - close_w - total) / 2.0).max(0.0);
        let upper = kb.shift.upper();
        for &ch in accents.iter().take(count) {
            let c_out = touch_kb::apply_case(ch, upper);
            let br = rect(ax, r.y + 1.0, btn_w - 4.0, r.h - 2.0);
            let bg = if dark { Color::WHITE.alpha(0.11) } else { Color::WHITE.alpha(0.75) };
            ui.p.fill(br, 8.0, bg);
            let mut buf = [0u8; 4];
            let s_txt = c_out.encode_utf8(&mut buf);
            ui.center(s_txt, br, 15.0, 500, c.text);
            ui.spot(br, s_txt, 8.0, Act::KeyAccent(c_out)).glow = None;
            ax += btn_w;
        }
        let cr = rect(r.right() - close_w, r.y + 1.0, close_w, r.h - 2.0);
        ui.p.icon(g::CLOSE, cr, 12.0, c.dim);
        ui.spot(cr, tr("Close"), 8.0, Act::KeyDismissAccents).glow = None;
        return;
    }

    if kb.show_clips {
        let texts: Vec<&str> = st
            .stash
            .items
            .iter()
            .filter_map(|i| match &i.kind {
                smooth_core::stash::StashKind::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .filter(|t| !t.trim().is_empty())
            .take(3)
            .collect();
        let close_w = 28.0;
        if texts.is_empty() {
            ui.center(tr("Nothing copied yet"), rect(r.x, r.y, r.w - close_w, r.h), 12.0, 400, c.dim);
        } else {
            let avail = r.w - close_w - 6.0;
            let gap = 6.0;
            let cw = ((avail - gap * (texts.len().saturating_sub(1) as f32)) / texts.len() as f32).floor();
            let mut cx = r.x;
            for txt in texts {
                let cr = rect(cx, r.y + 2.0, cw, r.h - 4.0);
                let bg = if dark { Color::WHITE.alpha(0.08) } else { Color::WHITE.alpha(0.65) };
                ui.p.fill(cr, 8.0, bg);
                let preview = txt.trim().replace(['\n', '\r'], " ");
                ui.text(&preview, cr.inset(9.0, 0.0), 11.5, 400, c.text);
                ui.spot(cr, &preview, 8.0, Act::KeyPaste(txt.to_string())).glow = None;
                cx += cw + gap;
            }
        }
        let cr = rect(r.right() - close_w, r.y + 1.0, close_w, r.h - 2.0);
        ui.p.icon(g::CLOSE, cr, 12.0, c.dim);
        ui.spot(cr, tr("Close"), 8.0, Act::KeyClips).glow = None;
        return;
    }

    // Default chrome: Undo + Ctrl on left, centered drag handle, hide keyboard icon on right.
    let mut lx = r.x;
    let undo_r = rect(lx, r.y + 1.0, 32.0, r.h - 2.0);
    ui.p.icon('\u{E7A7}', undo_r, 13.5, c.dim);
    ui.spot(undo_r, tr("Undo"), 8.0, Act::KeyTap(KeyAction::Undo)).glow = None;
    lx += 36.0;

    let ctrl_r = rect(lx, r.y + 3.0, 36.0, r.h - 6.0);
    if kb.ctrl {
        ui.p.fill(ctrl_r, 7.0, c.accent.alpha(0.24));
    }
    ui.center("Ctrl", ctrl_r, 11.5, if kb.ctrl { 600 } else { 400 }, if kb.ctrl { c.accent } else { c.dim });
    ui.spot(ctrl_r, "Ctrl", 7.0, Act::KeyTap(KeyAction::Ctrl)).glow = None;
    lx += 42.0;

    let right_w = 36.0;
    let hide_r = rect(r.right() - right_w, r.y, right_w, r.h);
    draw_keyboard_dismiss_glyph(ui, hide_r, c.dim);
    ui.spot(hide_r, tr("Hide keyboard"), 8.0, Act::KeyTap(KeyAction::Close)).glow = None;

    let drag_r = rect(lx + 4.0, r.y, (r.right() - right_w - 4.0 - lx).max(36.0), r.h);
    let pill_w = if kb.dragging { 56.0 } else { 40.0 };
    let pill_col = if kb.dragging { c.accent.alpha(0.85) } else { c.dim.alpha(0.45) };
    ui.p.fill(rect(r.cx() - pill_w / 2.0, r.cy() - 2.0, pill_w, 4.0), 2.0, pill_col);
    ui.spot(drag_r, tr("Move keyboard"), 8.0, Act::KeyDrag).glow = None;
}

fn draw_shift_glyph(ui: &mut Ui, r: Rect, col: Color, locked: bool) {
    let (cx, cy) = (r.cx(), r.cy() - if locked { 1.5 } else { 0.0 });
    let pts = [(cx, cy - 7.5), (cx + 7.0, cy - 0.5), (cx + 3.2, cy - 0.5), (cx + 3.2, cy + 5.5), (cx - 3.2, cy + 5.5), (cx - 3.2, cy - 0.5), (cx - 7.0, cy - 0.5)];
    ui.p.polyline(&pts, 1.5, col, true);
    if locked {
        ui.p.fill(rect(cx - 3.5, cy + 8.0, 7.0, 1.6), 0.8, col);
    }
}

fn draw_backspace_glyph(ui: &mut Ui, r: Rect, col: Color) {
    let (cx, cy) = (r.cx(), r.cy());
    let body = [(cx - 9.0, cy), (cx - 3.5, cy - 6.0), (cx + 8.5, cy - 6.0), (cx + 8.5, cy + 6.0), (cx - 3.5, cy + 6.0)];
    ui.p.polyline(&body, 1.45, col, true);
    ui.p.polyline(&[(cx + 0.0, cy - 2.6), (cx + 5.2, cy + 2.6)], 1.45, col, false);
    ui.p.polyline(&[(cx + 5.2, cy - 2.6), (cx + 0.0, cy + 2.6)], 1.45, col, false);
}

fn draw_enter_glyph(ui: &mut Ui, r: Rect, col: Color) {
    let (cx, cy) = (r.cx(), r.cy());
    ui.p.polyline(&[(cx + 6.5, cy - 4.5), (cx + 6.5, cy + 2.0), (cx - 6.0, cy + 2.0)], 1.6, col, false);
    ui.p.polyline(&[(cx - 2.2, cy - 1.6), (cx - 6.0, cy + 2.0), (cx - 2.2, cy + 5.6)], 1.6, col, false);
}

fn draw_keyboard_dismiss_glyph(ui: &mut Ui, r: Rect, col: Color) {
    let (cx, cy) = (r.cx(), r.cy() - 2.2);
    ui.p.stroke(rect(cx - 9.0, cy - 5.5, 18.0, 11.0), 2.8, 1.4, col);
    for dx in [-4.5, 0.0, 4.5] {
        ui.p.circle(cx + dx, cy - 1.6, 0.95, col);
    }
    ui.p.fill(rect(cx - 4.0, cy + 1.5, 8.0, 1.3), 0.65, col);
    ui.p.polyline(&[(cx - 3.2, cy + 8.0), (cx, cy + 11.0), (cx + 3.2, cy + 8.0)], 1.4, col, false);
}
