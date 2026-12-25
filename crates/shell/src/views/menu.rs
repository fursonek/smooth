//! Right-click menus, dropdowns, and the custom gradient colour picker popover.
use crate::search;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Bitmap;
use smooth_core::color::{rgb, Color};
use smooth_core::config::Lang;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::removal::{self, Remove};
use smooth_core::stash::StashKind;
use std::rc::Rc;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
    active: bool,
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';

pub const PICKER_W: f32 = 256.0;
pub const PICKER_H: f32 = 292.0;

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}

fn items(st: &State, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false, active: false });
    let pick = |label: &str, active: bool, act| Some(Item { glyph: if active { g::CHECK } else { QUESTION }, label: label.into(), act, bad: false, active });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true, active: false });
    match m {
        Menu::Language => Lang::ALL
            .iter()
            .copied()
            .map(|l| {
                let name = if l == Lang::Auto { tr("Automatic") } else { l.name() };
                pick(name, st.cfg.general.language == l, Act::Set(Rc::new(move |c| c.general.language = l)))
            })
            .collect(),
        Menu::Media => {
            let Some(t) = &st.track else { return vec![] };
            t.players
                .iter()
                .map(|p| {
                    let app = st.app_name(&p.id);
                    let label = if p.title.is_empty() {
                        app
                    } else {
                        let short: String = p.title.chars().take(26).collect();
                        let suffix = if p.title.chars().count() > 26 { "…" } else { "" };
                        format!("{app} — {short}{suffix}")
                    };
                    let active = p.id == t.app;
                    let glyph = if active {
                        g::CHECK
                    } else if p.playing {
                        g::PLAY
                    } else {
                        QUESTION
                    };
                    Some(Item { glyph, label, act: Act::Media(smooth_platform::media::Cmd::Select(p.id.clone())), bad: false, active })
                })
                .collect()
        }
        Menu::ColorPicker(_) => vec![],
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let open = t.is_some_and(|t| !t.windows.is_empty());
            let game = id.starts_with("steam:");
            let mut v = vec![];
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if t.is_some_and(|t| t.windows.len() > 1) {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                let many = t.is_some_and(|t| t.windows.len() > 1);
                v.push(i(g::CLOSE, if many { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false, active: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]
        }
        Menu::Bar => {
            let mut v = vec![];
            if st.update.newer().is_some() {
                v = vec![i(g::DOWNLOAD, tr("Update Smooth"), Act::Open(What::Update)), None];
            }
            v.extend([
                i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
                i(g::APPS, tr("What is on the bar"), Act::Open(What::Settings(Page::Bar))),
                None,
                i(g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into())),
                i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                None,
                i(g::CLOSE, tr("Quit"), Act::Quit),
            ]);
            v
        }
        Menu::Power => vec![
            i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
            i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
            None,
            i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
            i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
        ],
        Menu::Tray(pid) => vec![bad(g::STOP, tr("End task"), Act::EndProcess(*pid))],
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

pub fn size(st: &State, sh: &Shared, m: &Menu) -> (f32, f32) {
    if matches!(m, Menu::ColorPicker(_)) {
        return (PICKER_W, PICKER_H);
    }
    let v = items(st, m);
    let w = v.iter().flatten().map(|i| {
        sh.measure(&i.label, 13.0, if i.active || i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION && !matches!(m, Menu::Language | Menu::Media) { 28.0 } else { 0.0 }
    });
    let w = w.fold(120.0, f32::max).min(340.0);
    (w.ceil() + 68.0, v.iter().map(|i| if i.is_some() { ROW } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    if let Menu::ColorPicker(first) = *m {
        return draw_color_picker(ui, first);
    }
    let c = ui.c;
    let mut a = ui.p.area().inset(7.0, 7.0);
    for i in items(ui.st, m) {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(ROW);
        if i.glyph == QUESTION && !matches!(m, Menu::Language | Menu::Media) {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        ui.spot(r, &i.label, 11.0, i.act);
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        if i.glyph != QUESTION {
            ui.p.icon(
                i.glyph,
                q.cut_left(16.0),
                14.0,
                if i.bad {
                    c.bad
                } else if i.active {
                    c.accent
                } else {
                    c.dim
                },
            );
        } else {
            q.cut_left(16.0);
        }
        q.cut_left(12.0);
        ui.text(&i.label, q, 13.0, if i.active { 600 } else { 400 }, col);
    }
}

pub fn hsv_to_color(h: f32, s: f32, v: f32) -> Color {
    let h = h.rem_euclid(360.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color { r: (r + m).clamp(0.0, 1.0), g: (g + m).clamp(0.0, 1.0), b: (b + m).clamp(0.0, 1.0), a: 1.0 }
}

pub fn color_to_hsv(c: Color) -> (f32, f32, f32) {
    let (mx, mn) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let d = mx - mn;
    let h = if d < 1e-5 {
        0.0
    } else if mx == c.r {
        ((c.g - c.b) / d).rem_euclid(6.0) * 60.0
    } else if mx == c.g {
        ((c.b - c.r) / d + 2.0) * 60.0
    } else {
        ((c.r - c.g) / d + 4.0) * 60.0
    };
    let s = if mx < 1e-5 { 0.0 } else { d / mx };
    (h, s, mx)
}

fn draw_color_picker(ui: &mut Ui, first: bool) {
    let (st, c) = (ui.st, ui.c);
    let hex = if first { &st.cfg.look.custom_a } else { &st.cfg.look.custom_b };
    let cur = Color::parse(hex).unwrap_or(rgb(0x6366f1));
    let (_, cur_s, cur_v) = color_to_hsv(cur);
    let hue = st.picker_hue[if first { 0 } else { 1 }];

    let mut a = ui.p.area().inset(14.0, 12.0);
    let mut head = a.cut_top(26.0);
    ui.p.circle(head.x + 10.0, head.cy(), 8.5, cur);
    ui.p.ring(head.x + 10.0, head.cy(), 9.2, 1.2, 1.0, c.line, c.line);
    head.cut_left(24.0);
    ui.right(&cur.hex(), head.cut_right(62.0), 12.0, 600, c.dim);
    ui.text(if first { tr("Start colour") } else { tr("End colour") }, head, 13.0, 600, c.text);
    a.cut_top(8.0);

    // 2D Saturation / Value spectrum rectangle (match aspect ratio so Painter::image does not crop).
    let sv_r = a.cut_top(148.0);
    let (sw, sh) = (114u32, 74u32);
    let mut px = Vec::with_capacity((sw * sh * 4) as usize);
    for y in 0..sh {
        let v = 1.0 - y as f32 / (sh - 1) as f32;
        for x in 0..sw {
            let s = x as f32 / (sw - 1) as f32;
            let col = hsv_to_color(hue, s, v);
            px.push((col.b * 255.0).round() as u8);
            px.push((col.g * 255.0).round() as u8);
            px.push((col.r * 255.0).round() as u8);
            px.push(255);
        }
    }
    ui.p.image(&Bitmap::new(sw, sh, px), sv_r, 10.0, 1.0);
    ui.p.stroke(sv_r, 10.0, 1.0, c.line);
    let cx = sv_r.x + cur_s * sv_r.w;
    let cy = sv_r.y + (1.0 - cur_v) * sv_r.h;
    ui.p.ring(cx, cy, 7.0, 2.0, 1.0, Color::WHITE, Color::WHITE);
    ui.p.ring(cx, cy, 8.2, 1.0, 1.0, Color::BLACK.alpha(0.5), Color::BLACK.alpha(0.5));
    let sp = ui.spot(sv_r, tr("Choose colour"), 10.0, Act::PickSv(first));
    sp.glow = None;
    a.cut_top(10.0);

    // Horizontal rainbow Hue slider bar (match aspect ratio 228:16 so Painter::image keeps the full spectrum).
    let hue_r = a.cut_top(16.0);
    let (hw, hh) = (228u32, 16u32);
    let mut hpx = Vec::with_capacity((hw * hh * 4) as usize);
    for _ in 0..hh {
        for x in 0..hw {
            let col = hsv_to_color(x as f32 / (hw - 1) as f32 * 359.9, 1.0, 1.0);
            hpx.push((col.b * 255.0).round() as u8);
            hpx.push((col.g * 255.0).round() as u8);
            hpx.push((col.r * 255.0).round() as u8);
            hpx.push(255);
        }
    }
    ui.p.image(&Bitmap::new(hw, hh, hpx), hue_r, 8.0, 1.0);
    let hx = hue_r.x + (hue / 360.0).clamp(0.0, 1.0) * hue_r.w;
    ui.p.circle(hx, hue_r.cy(), 8.0, hsv_to_color(hue, 1.0, 1.0));
    ui.p.ring(hx, hue_r.cy(), 8.5, 2.0, 1.0, Color::WHITE, Color::WHITE);
    let hs = ui.spot(hue_r, tr("Choose colour"), 8.0, Act::PickHue(first));
    hs.glow = None;
    a.cut_top(10.0);

    // Quick curated preset swatches.
    let presets = ["#6366f1", "#ec4899", "#3b82f6", "#14b8a6", "#22c55e", "#f59e0b", "#ef4444", "#000000"];
    let chip_row = a.cut_top(24.0);
    let step = chip_row.w / presets.len() as f32;
    for (i, phex) in presets.iter().enumerate() {
        let col = Color::parse(phex).unwrap_or(rgb(0x6366f1));
        let cr = rect(chip_row.x + i as f32 * step + (step - 20.0) / 2.0, chip_row.y + 2.0, 20.0, 20.0);
        ui.p.circle(cr.cx(), cr.cy(), 9.0, col);
        if phex.eq_ignore_ascii_case(hex) {
            ui.p.ring(cr.cx(), cr.cy(), 10.6, 1.6, 1.0, c.text, c.text);
        }
        ui.spot(cr, phex, 10.0, Act::SetCustomColor(first, (*phex).into()));
    }
    a.cut_top(10.0);
    ui.button(a.cut_top(30.0), None, tr("Done"), Kind::Primary, Act::None);
}
