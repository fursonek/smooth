//! Alt+Tab: a carousel of live pictures of every window, the selected one in front.
use crate::state::*;
use crate::ui::*;
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

/// How many previews a page of the carousel holds at rest.
const VISIBLE: usize = 5;
/// How far from the centre a preview can be and still show while the wheel turns.
const REACH: f32 = 2.5;
const PAD: f32 = 12.0;
const FILTER_H: f32 = 40.0;
const LABEL_GAP: f32 = 12.0;
const LABEL_H: f32 = 30.0;
const DOTS_H: f32 = 10.0;

/// Width and height of the selected window's preview. Most normal and
/// maximized windows measure 16:9 (the live sample ranged 1.59-1.87).
fn cards(ctx: Ctx) -> (f32, f32) {
    let w = (ctx.w * 0.20).min(ctx.h * 0.36).clamp(220.0, 560.0);
    (w, w * 9.0 / 16.0)
}

/// Size of the switcher surface for `n` windows.
fn panel_size(n: usize, filter: bool, ctx: Ctx) -> (f32, f32) {
    let extra = if filter { FILTER_H } else { 0.0 };
    if n == 0 {
        return (420.0f32.min(ctx.w - 24.0), 130.0 + extra);
    }
    let (bw, bh) = cards(ctx);
    let w = (bw * 2.96 + 2.0 * PAD).min(ctx.w - 24.0);
    let h = extra + PAD + bh + LABEL_GAP + LABEL_H + DOTS_H + PAD;
    (w, h)
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    panel_size(st.switch.len(), !st.draft(Field::Filter).is_empty(), ctx)
}

/// The windows shown around the continuous wheel position `pos`, with their
/// signed offset from the centre (-2..2 at rest, fractional while moving).
fn around(n: usize, pos: f32, selected: usize, dir: f32) -> Vec<(usize, f32)> {
    let mut out = vec![];
    if n == 0 {
        return out;
    }
    let span = n as f32;
    let half = span / 2.0;
    let moving = (pos - selected as f32).abs() > 1e-4;
    for i in 0..n {
        let raw = (i as f32 - pos).rem_euclid(span);
        let off = if (raw - half).abs() < 1e-4 {
            // On an even ring the opposite card is a tie. Keep it on the side
            // it is travelling from; at rest put it on the side left behind.
            if moving {
                if pos < selected as f32 {
                    half
                } else {
                    -half
                }
            } else if dir >= 0.0 {
                -half
            } else {
                half
            }
        } else if raw < half {
            raw
        } else {
            raw - span
        };
        if off.abs() <= REACH + 1e-4 {
            out.push((i, off));
        }
    }
    // Furthest first, closest last, so the central card and its picture lie on top.
    out.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()).then(a.1.total_cmp(&b.1)));
    out
}

/// Place one preview around the selected card's centre, scaling smoothly as it
/// travels out and back.
fn place(center: (f32, f32), bw: f32, bh: f32, off: f32) -> Rect {
    let a = off.abs();
    let (dx, scale) = if a <= 1.0 {
        (0.82 * a, 1.0 + (0.60 - 1.0) * a)
    } else if a <= 2.0 {
        let t = a - 1.0;
        (0.82 + (1.18 - 0.82) * t, 0.60 + (0.40 - 0.60) * t)
    } else {
        let t = (a - 2.0).min(1.0);
        (1.18 + (1.30 - 1.18) * t, 0.40 + (0.32 - 0.40) * t)
    };
    let (w, h) = (bw * scale, bh * scale);
    let sign = if off < 0.0 { -1.0 } else { 1.0 };
    rect(center.0 - w / 2.0 + dx * bw * sign, center.1 - h / 2.0, w, h)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let area = ui.p.area();
    let filter = !st.draft(Field::Filter).is_empty();
    let mut top = PAD;
    if filter {
        let mut f = rect(area.x + PAD, area.y + 2.0, area.w - 2.0 * PAD, 34.0);
        ui.p.fill(f, 17.0, c.well);
        f = f.inset(12.0, 0.0);
        ui.p.icon(g::SEARCH, f.cut_left(18.0), 13.0, c.dim);
        f.cut_left(6.0);
        ui.edit(f, Field::Filter, "", 14.0);
        top += FILTER_H;
    }
    let n = st.switch.len();
    if n == 0 {
        let a = rect(area.x + PAD, area.y + top, area.w - 2.0 * PAD, area.bottom() - area.y - top - PAD);
        return ui.empty(a, g::WINDOW, tr("No windows"), if filter { tr("Nothing matches") } else { "" });
    }
    let (bw, bh) = cards(ui.ctx);
    let center = (area.cx(), area.y + top + bh / 2.0);
    let mut selected: Option<(usize, Rect, String, String)> = None;
    for (i, off) in around(n, st.switch_pos, st.selected, st.switch_dir) {
        let Some(hwnd) = st.switch.get(i).copied() else { continue };
        let Some(win) = st.wins.iter().find(|x| x.hwnd == hwnd) else { continue };
        let r = place(center, bw, bh, off);
        let id = st.owner.get(&hwnd).cloned().unwrap_or_default();
        // No fill behind a live picture: only a lean, high-contrast border around
        // it, entirely outside the picture so the thumbnail cannot cover it.
        ui.p.stroke(r.inset(-1.5, -1.5), 10.5, 1.5, c.accent.alpha(if i == st.selected { 1.0 } else { 0.40 }));
        if win.minimized {
            // Match the dock's window previews: a minimized window has no reliable
            // live DWM picture, so show its app icon instead of a stale / magnified one.
            let side = (r.h * 0.30).min(r.w * 0.30).max(24.0);
            ui.picture(&IconRef::App(id.clone()), r.center(side, side));
        } else {
            ui.out.thumbs.push((hwnd, r));
        }
        let s = ui.spot(r, &win.title, 12.0, Act::Window(hwnd));
        s.role = Role::Radio(i == st.selected);
        s.glow = None;
        if i == st.selected {
            selected = Some((i, r, id, win.title.clone()));
        }
    }
    let Some((i, r, id, title)) = selected else { return };
    let name = if id.is_empty() { title } else { st.app_name(&id) };
    let tw = ui.p.measure(&name, 13.0, 600).min(area.w * 0.36);
    let icon = 16.0;
    let pw = tw + 10.0 + icon + 6.0 + 12.0;
    let pill = rect(r.cx() - pw / 2.0, r.bottom() + LABEL_GAP, pw, LABEL_H);
    ui.p.fill(pill.inset(-2.0, -2.0), LABEL_H / 2.0 + 2.0, Color::BLACK.alpha(0.12));
    ui.p.fill(pill, LABEL_H / 2.0, c.solid.alpha(if c.dark { 0.86 } else { 0.90 }));
    ui.p.stroke(pill, LABEL_H / 2.0, 1.0, c.line);
    ui.picture(&IconRef::App(id), rect(pill.x + 10.0, pill.cy() - icon / 2.0, icon, icon));
    ui.text(&name, rect(pill.x + 10.0 + icon + 6.0, pill.y, pw - 10.0 - icon - 6.0 - 12.0, LABEL_H), 13.0, 600, c.text);
    let pages = n.div_ceil(VISIBLE);
    if pages > 1 {
        let page = (i / VISIBLE).min(pages - 1);
        let total = pages as f32 * 6.0 + (pages - 1) as f32 * 6.0;
        let y = pill.bottom() + 8.0;
        for p in 0..pages {
            let x = pill.cx() - total / 2.0 + p as f32 * 12.0 + 3.0;
            ui.p.circle(x, y + 3.0, 3.0, if p == page { c.accent } else { c.faint.alpha(0.45) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_windows_follow_the_selection_without_duplicates() {
        assert_eq!(around(1, 0.0, 0, 0.0), [(0, 0.0)]);
        // With two windows the one just left goes to the left when moving forward.
        assert_eq!(around(2, 1.0, 1, 1.0), [(0, -1.0), (1, 0.0)]);
        assert_eq!(around(2, 0.0, 0, -1.0), [(1, 1.0), (0, 0.0)]);
        for n in 2..=30 {
            for selected in 0..n {
                let v = around(n, selected as f32, selected, 1.0);
                assert_eq!(v.len(), n.min(VISIBLE), "{n} around {selected}");
                let mut ids: Vec<usize> = v.iter().map(|x| x.0).collect();
                ids.sort();
                ids.dedup();
                assert_eq!(ids.len(), v.len(), "{n} around {selected}");
                assert_eq!(v.last().map(|x| x.1), Some(0.0), "selected comes last");
            }
            // Halfway between two windows both are near the middle and no card is lost.
            let middle = around(n, 0.5, 1, 1.0);
            assert!(middle.iter().any(|&(_, off)| (off + 0.5).abs() < 1e-4));
            assert!(middle.iter().any(|&(_, off)| (off - 0.5).abs() < 1e-4));
        }
    }

    #[test]
    fn minimized_windows_use_the_dock_fallback() {
        use windows::Win32::System::WinRT::*;
        // The compositor wants one on its thread.
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for (hwnd, minimized) in [(1, false), (2, true)] {
            st.wins.push(smooth_platform::wins::Win { hwnd, title: "Files".into(), aumid: String::new(), exe: String::new(), pid: 1, minimized, monitor: 0 });
            st.switch.push(hwnd);
        }
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let (w, h) = size(&st, ctx);
        let mut shown = vec![];
        let gfx = smooth_compose::Gfx::new().unwrap();
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            p.inner(rect(0.0, 0.0, w, h), |p| {
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui);
                shown = ui.out.thumbs.iter().map(|t| t.0).collect();
            })
        })
        .unwrap();
        assert_eq!(shown, [1], "only the non-minimized window asks DWM for a live picture");
    }

    #[test]
    fn any_number_of_windows_fits_the_screen() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (2560.0, 1440.0)] {
            let ctx = Ctx { apps: 0, monitor: 0, w, h };
            for n in 1..60 {
                for filter in [false, true] {
                    let (pw, ph) = panel_size(n, filter, ctx);
                    assert!(pw <= w - 24.0 && ph < h, "{n} on {w}x{h}: {pw}x{ph}");
                }
            }
        }
    }
}
