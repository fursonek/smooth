//! Replayable setup with live previews.
use crate::{
    library::{Action, LAYOUTS, THEMES},
    state::*,
    ui::*,
};
use smooth_core::color::{rgb, Color};
use smooth_core::config::{Edge, Theme};
use smooth_core::{rect, Rect};
use std::rc::Rc;
pub const LAST: u8 = 4;
pub const SIZE: (f32, f32) = (560., 468.);

pub fn themes(ui: &mut Ui, mut a: Rect) {
    let height = a.h / 3.;
    for row in 0..3 {
        for (col, r) in a.cut_top(height).inset(2., 4.).columns(3, 10.).into_iter().enumerate() {
            let i = row * 3 + col;
            let (name, finish, mode, hex, base) = THEMES[i];
            let bg = rgb(base);
            let fg = if mode == Theme::Light { rgb(0x302732) } else { Color::WHITE };
            let accent = Color::parse(hex).unwrap_or(ui.st.accent);
            let selected = ui.st.cfg.look.finish == finish;
            ui.p.fill_gradient(r, 14., &[(0., bg.mix(accent, 0.3)), (1., bg)], true);
            let mut body = r.inset(13., 0.);
            let swatch = body.cut_left(26.).center(18., 18.);
            ui.p.circle(swatch.cx(), swatch.cy(), 9., accent);
            ui.p.circle(swatch.cx() + 5., swatch.cy() - 4., 4., fg.alpha(0.6));
            body.cut_left(5.);
            if selected {
                ui.p.stroke(r.inset(1., 1.), 13., 2., accent);
                ui.p.icon(g::CHECK, body.cut_right(16.), 13., fg);
            }
            ui.text(name, body, 13., 600, fg);
            ui.spot(r, name, 14., Act::Library(Action::Theme(i))).role = Role::Radio(selected);
        }
    }
}
pub fn layouts(ui: &mut Ui, mut a: Rect) {
    let h = a.h / 4.;
    for (i, (name, sub, order)) in LAYOUTS.iter().enumerate() {
        let r = a.cut_top(h).inset(2., 3.);
        let on = ui.st.cfg.bar.order == *order;
        let c = ui.c;
        ui.p.fill(r, 13., if on { c.accent.alpha(0.14) } else { c.well });
        if on {
            ui.p.stroke(r.inset(1., 1.), 12., 1.3, c.accent);
        }
        let mut body = r.inset(15., 0.);
        if on {
            ui.p.icon(g::CHECK, body.cut_right(20.), 15., c.accent);
        }
        let mut dock = body.cut_right(138.);
        let widths: Vec<_> = order
            .iter()
            .map(|w| match w {
                smooth_core::config::Island::Pill => 28.,
                smooth_core::config::Island::Apps => 35.,
                _ => 10.,
            })
            .collect();
        for (j, width) in widths.into_iter().enumerate() {
            let pill = dock.cut_left(width).center(width, 10.);
            ui.p.fill(pill, 5., if order[j] == smooth_core::config::Island::Pill { c.accent } else { c.dim.alpha(0.55) });
            dock.cut_left(4.);
        }
        ui.text(name, rect(body.x, body.cy() - 20., body.w, 20.), 14., 600, c.text);
        ui.text(sub, rect(body.x, body.cy() + 1., body.w, 18.), 12., 400, c.dim);
        ui.spot(r, name, 13., Act::Library(Action::Layout(i))).role = Role::Radio(on);
    }
}

pub fn draw(ui: &mut Ui, step: u8) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(30., 25.);
    let mut top = a.cut_top(30.);
    mark(ui, top.cut_left(26.).center(24., 24.));
    top.cut_left(10.);
    ui.text("Smooth", top, 15., 600, c.text);
    ui.button(top.cut_right(76.), None, "Skip", Kind::Quiet, Act::Close);
    a.cut_top(16.);
    for (n, r) in a.cut_top(4.).columns(5, 5.).into_iter().enumerate() {
        ui.p.fill(r, 2., if n <= step as usize { c.accent } else { c.track });
    }
    a.cut_top(20.);
    let mut foot = a.cut_bottom(40.);
    ui.text(&format!("{} of 5", step + 1), foot.cut_left(80.), 13., 500, c.dim);
    let next = foot.cut_right(138.);
    if step > 0 {
        ui.button(foot.cut_right(95.).inset(5., 0.), None, "Back", Kind::Quiet, Act::Open(What::Welcome(step - 1)));
    }
    if step == LAST {
        ui.button(next, None, "Finish", Kind::Primary, Act::Close);
    } else {
        ui.button(next, None, "Continue", Kind::Primary, Act::Open(What::Welcome(step + 1)));
    }
    let (title, sub) = match step {
        0 => ("Make Smooth yours", "Changes apply immediately. Replay this tour from General settings."),
        1 => ("Choose a theme", "Try a colour palette. Fine-tune the glass and accent in Appearance."),
        2 => ("Choose a dock layout", "Pick a starting point or continue with your current widgets."),
        3 => ("Choose what to remember", "Change these settings any time under Privacy and AI limits."),
        _ => ("Set up Windows integration", "Quit Smooth at any time to bring back the Windows taskbar."),
    };
    ui.text(title, a.cut_top(36.), 24., 600, c.text);
    ui.text(sub, a.cut_top(24.), 13., 400, c.dim);
    a.cut_top(12.);
    match step {
        0 => {
            for (icon, title, sub) in [
                (g::APPS, "Start and search", "Press the Windows key to find apps, files and settings."),
                (g::EDIT, "Quick notes and workspaces", "Click the stacked cards beside Start for your productivity tools."),
                (g::BRUSH, "Themes and widgets", "Right-click the dock to browse, save and share your designs."),
            ] {
                let mut row = a.cut_top(69.);
                let badge = row.cut_left(46.).center(42., 42.);
                ui.p.fill(badge, 13., c.accent.alpha(0.15));
                ui.p.icon(icon, badge, 20., c.accent);
                row.cut_left(13.);
                ui.text(title, rect(row.x, row.cy() - 22., row.w, 21.), 15., 600, c.text);
                ui.text(sub, rect(row.x, row.cy() + 1., row.w, 20.), 12.5, 400, c.dim);
            }
        }
        1 => themes(ui, a.cut_top(210.)),
        2 => layouts(ui, a.cut_top(222.)),
        _ => {
            let cfg = &st.cfg;
            let g = &cfg.general;
            let rows = if step == 3 {
                [
                    ("Clipboard history", "Saved text is encrypted. Images are separate files.", cfg.feeds.clipboard, Act::Set(Rc::new(|c| c.feeds.clipboard ^= true))),
                    ("Notification codes", "Offer sign-in codes from notifications.", cfg.alerts.codes, Act::Set(Rc::new(|c| c.alerts.codes ^= true))),
                    ("Codex usage", "Read recent local sessions for plan limits.", cfg.ai.codex, Act::Set(Rc::new(|c| c.ai.codex ^= true))),
                    ("Save clipboard images", "Keep pictures and screenshots as PNG files.", cfg.feeds.pictures, Act::Set(Rc::new(|c| c.feeds.pictures ^= true))),
                ]
            } else {
                let enable = !(g.win_key && g.alt_tab);
                [
                    ("Replace the taskbar", "Hide the Windows taskbar while Smooth runs.", g.replace_taskbar, Act::Set(Rc::new(|c| c.general.replace_taskbar ^= true))),
                    (
                        "Windows key and Alt+Tab",
                        "Use Smooth for Start and switching windows.",
                        !enable,
                        Act::Set(Rc::new(move |c| {
                            c.general.win_key = enable;
                            c.general.alt_tab = enable
                        })),
                    ),
                    ("Start with Windows", "Open Smooth when you sign in.", st.autostart, Act::Autostart(!st.autostart)),
                    (
                        "Dock at the top",
                        "Switch between the top and bottom edges.",
                        cfg.bar.edge == Edge::Top,
                        Act::Set(Rc::new(|c| c.bar.edge = if c.bar.edge == Edge::Top { Edge::Bottom } else { Edge::Top })),
                    ),
                ]
            };
            for (name, detail, on, act) in rows {
                let r = a.cut_top(55.).inset(0., 2.);
                ui.p.fill(r, 13., c.well);
                let q = r.inset(15., 0.);
                ui.text(name, rect(q.x, q.y + 5., q.w - 58., 21.), 13.5, 600, c.text);
                ui.text(detail, rect(q.x, q.y + 26., q.w - 58., 18.), 12., 400, c.dim);
                ui.toggle(r, 15., 13., on, name, act);
            }
        }
    }
}
/// The mark of the app: four drops around a point.
pub fn mark(ui: &Ui, r: Rect) {
    let c = ui.c;
    let (s, gap) = (r.w * 0.46, r.w * 0.08);
    for (i, col) in [c.accent, c.accent.mix(c.text, 0.55), c.accent.mix(c.text, 0.55), c.accent].into_iter().enumerate() {
        ui.p.fill(rect(r.x + (i % 2) as f32 * (s + gap), r.y + (i / 2) as f32 * (s + gap), s, s), s * 0.38, col);
    }
}
