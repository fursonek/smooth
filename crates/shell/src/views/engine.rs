//! A controller for the user's installed Wallpaper Engine projects. The
//! original Windows background picker stays available on its own tab.
use smooth_core::engine::{Control, Library, Paper, Problem, Tab};
const STEAM: &str = "steam://rungameid/431960";

use crate::state::{Act, Field};
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const ROW: f32 = 108.0;
fn preview(ui: &Ui, paper: &Paper, r: Rect) {
    if !ui.p.sees(r) {
        return;
    }
    if let Some(b) = paper.image().and_then(|k| ui.st.icon(&k)) {
        ui.p.image(&b, r, 12.0, 1.0);
    } else {
        ui.p.fill(r, 12.0, ui.c.well);
        ui.p.icon(g::BRUSH, r, 19.0, ui.c.dim);
    }
}
fn card(ui: &mut Ui, lib: &Library, box_: Rect) {
    let state = &ui.st.engine;
    let c = ui.c;
    ui.card(box_);
    let mut r = box_.inset(9.0, 9.0);
    let picture = r.cut_left((r.w * 0.26).min(119.0));
    let selected = lib.current(ui.ctx.monitor);
    if let Some(paper) = selected {
        preview(ui, paper, picture);
        let s = ui.spot(picture, &paper.title, 12.0, Act::EngineTab(Tab::Recent));
        s.tip = Some(tr("Recent").into());
    } else {
        ui.p.fill(picture, 12.0, c.track);
        ui.p.icon(g::BRUSH, picture, 22.0, c.dim);
    }
    r.cut_left(14.0);
    r.cut_right(4.0);
    let mut top = r.cut_top(31.0);
    let name = selected.map(|p| p.title.as_str()).unwrap_or(tr("Wallpaper"));
    if lib.has_playlist(ui.ctx.monitor) && lib.running() {
        let label = tr("Next wallpaper");
        ui.icon_button(top.cut_right(32.0), g::NEXT, label, Act::Engine(Control::Next)).tip = Some(label.into());
    }
    ui.text(name, top, 14.0, 600, c.text);
    r.cut_top(7.0);
    if !lib.running() {
        ui.text(tr("Start Wallpaper Engine to use these controls"), r, 12.0, 400, c.dim);
        return;
    }
    let actions = [(Control::Play, g::PLAY, tr("Play")), (Control::Pause, g::PAUSE, tr("Pause")), (Control::Mute, g::MUTE, tr("Mute")), (Control::Unmute, g::VOLUME[3], tr("Unmute"))];
    for ((cmd, gl, label), cell) in actions.into_iter().zip(r.columns(4, 5.0)) {
        let active = state.sent.as_ref() == Some(&cmd);
        let bright = if active { c.accent } else { c.dim };
        ui.p.fill(cell, 11.0, if active { c.accent.alpha(0.13) } else { c.track });
        let width = ui.p.measure(label, 11.5, 500);
        if width + 27.0 <= cell.w {
            let mut pair = cell.center(width + 20.0, cell.h);
            ui.p.icon(gl, pair.cut_left(15.0), 13.0, bright);
            pair.cut_left(4.0);
            ui.text(label, pair, 11.5, 500, if active { c.accent } else { c.text });
        } else {
            ui.p.icon(gl, cell, 15.0, bright);
        }
        let s = ui.spot(cell, label, 11.0, Act::Engine(cmd));
        s.tip = Some(label.into());
    }
}
pub fn draw(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let state = &st.engine;
    let Some(lib) = &state.library else {
        return;
    };
    let mut head = a.cut_top(34.0);
    let open = tr("Open");
    let btn = head.cut_right(ui.p.measure(open, 13.0, 600).max(36.0) + 24.0);
    ui.button(btn, None, open, Kind::Normal, Act::Url(STEAM.into())).tip = Some("Wallpaper Engine".into());
    head.cut_right(6.0);
    ui.icon_button(head.cut_right(34.0), g::REFRESH, tr("Refresh"), Act::EngineRefresh).tip = Some(tr("Refresh").into());
    let name = "Wallpaper Engine";
    let w = ui.p.measure(name, 16.0, 600) + 14.0;
    ui.text(name, head.cut_left(w), 16.0, 600, c.text);
    let monitor = ui.ctx.monitor;
    let target = lib.resolution(monitor).map(|(w, h)| format!("{}  ·  {w} × {h}", tr("Connected")));
    let (status, ink) = match (state.pending.as_ref(), state.problem) {
        (Some(_), _) => ("…", c.accent),
        _ if lib.running() && !lib.connected(monitor) => (tr("Display not identified"), c.warn),
        (_, Some(Problem::NotConfirmed)) => (tr("Check the current wallpaper"), c.warn),
        (_, Some(Problem::Failed)) => (tr("Control failed"), c.bad),
        (_, Some(Problem::NotRunning)) => (tr("Not connected"), c.warn),
        _ if !lib.running() => (tr("Not connected"), c.dim),
        _ => (target.as_deref().unwrap_or(tr("Connected")), c.good),
    };
    ui.p.fill(head.cut_left(7.0).center(7.0, 7.0), 3.5, ink);
    head.cut_left(6.0);
    ui.text(status, head, 11.5, 500, c.dim);
    a.cut_top(9.0);
    card(ui, lib, a.cut_top(90.0));
    a.cut_top(12.0);
    let tabs = [(tr("Subscribed"), Tab::Workshop), (tr("Recent"), Tab::Recent), (tr("Local and built-in"), Tab::Local), ("Windows", Tab::Windows)];
    let options = tabs.map(|(name, tab)| (name.to_string(), state.tab == tab, Act::EngineTab(tab)));
    ui.segments(a.cut_top(34.0), &options);
    a.cut_top(10.0);
    if state.tab == Tab::Windows {
        let mut row = a.cut_top(36.0);
        let label = tr("Personalisation");
        let w = (ui.p.measure(label, 13.0, 600) + 28.0).min(row.w * 0.46);
        ui.button(row.cut_right(w), None, label, Kind::Normal, Act::Url("ms-settings:personalization-background".into()));
        row.cut_right(8.0);
        ui.text(tr("Windows backgrounds appear behind live wallpapers"), row, 11.5, 400, c.dim);
        a.cut_top(10.0);
        ui.out.body = Some((a, st.wallpapers.len().div_ceil(3) as f32 * 88.0));
        return;
    }
    let search = st.draft(Field::Wallpaper);
    let entries = lib.matching(state.tab, search, monitor);
    let mut row = a.cut_top(36.0);
    let count = tr("{} wallpapers").replace("{}", &entries.len().to_string());
    let width = (ui.p.measure(&count, 12.0, 500) + 14.0).min(row.w * 0.37);
    ui.right(&count, row.cut_right(width), 12.0, 500, c.dim);
    if !search.is_empty() {
        let clear = tr("Clear search");
        ui.icon_button(row.cut_right(33.0), g::CLOSE, clear, Act::EngineTab(state.tab)).tip = Some(clear.into());
    }
    ui.field(row, Field::Wallpaper, tr("Search wallpapers"), Some(g::SEARCH), 13.0);
    a.cut_top(10.0);
    if entries.is_empty() {
        let text = if search.trim().is_empty() { tr("Nothing here yet") } else { tr("Nothing found") };
        ui.empty(a, g::BRUSH, text, "");
    } else {
        ui.out.body = Some((a, entries.len().div_ceil(3) as f32 * ROW));
    }
}
pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(lib) = &st.engine.library else {
        return;
    };
    let entries = lib.matching(st.engine.tab, st.draft(Field::Wallpaper), ui.ctx.monitor);
    let current = lib.current(ui.ctx.monitor);
    let mut a = ui.p.area();
    for row in entries.chunks(3) {
        for (paper, r) in row.iter().zip(a.cut_top(ROW).columns(3, 10.0)) {
            let tile = r.inset(1.5, 1.5);
            let picture = rect(tile.x, tile.y, tile.w, tile.h - 28.0);
            preview(ui, paper, picture);
            let selected = lib.running() && current.is_some_and(|p| p.key == paper.key);
            if selected {
                ui.p.stroke(picture, 12.0, 2.5, c.accent);
                let badge = rect(picture.right() - 26.0, picture.y + 6.0, 20.0, 20.0);
                ui.p.fill(badge, 10.0, c.accent);
                ui.p.icon(g::CHECK, badge, 11.5, c.on_accent);
            }
            ui.center(&paper.title, rect(tile.x + 3.0, picture.bottom() + 2.0, tile.w - 6.0, 21.0), 11.8, if selected { 600 } else { 400 }, if selected { c.accent } else { c.text });
            if !lib.running() || !lib.connected(ui.ctx.monitor) || st.engine.pending.is_some() {
                continue;
            }
            let command = Act::Engine(Control::Choose(paper.key.clone()));
            let target = ui.spot(tile, &paper.title, 12.0, command);
            target.tip = Some(paper.title.clone());
            target.role = Role::Radio(selected);
        }
    }
}
