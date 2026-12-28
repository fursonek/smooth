//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Edge, Island, StartPlace};
use smooth_core::i18n::tr;
use smooth_core::layout::fit_apps;
use smooth_core::start_grid::StartGrid;
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const RAIL: f32 = 48.0;
const LEFT: f32 = 272.0;
const APP_ROW: f32 = 36.0;
const HEADING: f32 = 30.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
const LINE: f32 = 34.0;

/// Groups start with the previous pin list, or the taskbar pins on a fresh install.
pub fn groups(st: &State) -> Vec<smooth_core::config::StartGroup> {
    use smooth_core::config::StartGroup;
    st.cfg.bar.start_groups.clone().unwrap_or_else(|| vec![StartGroup { name: tr("Pinned").into(), apps: st.cfg.bar.start_pins.clone().unwrap_or_else(|| st.pins().to_vec()) }])
}

pub fn pinned(st: &State) -> Vec<String> {
    groups(st).into_iter().flat_map(|g| g.apps).collect()
}

/// Stable alphabetical order, with the same name used for the heading and row.
fn listed(st: &State) -> Vec<&smooth_platform::apps::App> {
    if !st.cfg.search.all_apps {
        return vec![];
    }
    let mut apps: Vec<_> = st.apps.iter().collect();
    apps.sort_by_cached_key(|a| a.name.to_lowercase());
    apps
}

fn initial(name: &str) -> String {
    name.chars().next().map(|c| if c.is_alphabetic() { c.to_uppercase().collect() } else { "#".into() }).unwrap_or_else(|| "#".into())
}

fn apps_height(st: &State) -> f32 {
    let apps = listed(st);
    let mut last = String::new();
    let mut left = HEADING + suggested(st).len() as f32 * APP_ROW;
    if st.cfg.search.recent && !st.recent.is_empty() {
        left += HEADING + st.recent.len().min(3) as f32 * APP_ROW;
    }
    if !apps.is_empty() {
        left += HEADING;
        for app in apps {
            let ch = initial(&app.name);
            if ch != last {
                left += 24.0;
                last = ch;
            }
            left += APP_ROW;
        }
    }
    left
}

const TILE_MARGIN: f32 = 3.0;

fn grid(st: &State, width: f32) -> StartGrid {
    StartGrid::new(width - 2.0 * TILE_MARGIN, st.cfg.bar.start_tile_scale, st.cfg.bar.start_tile_gap)
}

fn tiles_height(st: &State, width: f32) -> f32 {
    let grid = grid(st, width);
    groups(st).iter().map(|g| HEADING + grid.height(g.apps.len().div_ceil(grid.columns).max(1)) + 10.0).sum::<f32>() + 38.0
}

fn suggested(st: &State) -> Vec<String> {
    let mut ids = Vec::new();
    for id in st.tasks.iter().map(|t| &t.id).chain(st.pins()) {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
        if ids.len() == 5 {
            break;
        }
    }
    ids
}

fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    // Keep the panel in place when search starts or its results change.
    let band = if st.cfg.bar.start_place == StartPlace::Apps { super::bar::H } else { 0.0 };
    (st.cfg.bar.start_width.min((ctx.w - 24.0).max(320.0)), (680.0 + band).min((ctx.h - 24.0).max(240.0)))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut area = ui.p.area();
    if st.cfg.bar.start_place == StartPlace::Apps {
        let band = match st.cfg.bar.edge {
            Edge::Bottom => area.cut_bottom(super::bar::H),
            Edge::Top => area.cut_top(super::bar::H),
        };
        apps_band(ui, band);
    }
    if !searching(st) {
        let rail = area.cut_left(RAIL);
        sidebar(ui, rail);
    }
    let mut a = area.inset(PAD, PAD);
    let top = a.cut_top(48.0);
    if st.start_edit_group.is_some() {
        let mut name = top;
        let save = name.cut_right(42.0);
        ui.field(name, Field::StartGroup, tr("Group name"), Some(g::EDIT), 15.0);
        ui.icon_button(save.center(36.0, 36.0), g::CHECK, tr("Save"), Act::Submit(Field::StartGroup));
    } else {
        ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    }
    a.cut_top(12.0);
    if searching(st) && st.start_edit_group.is_none() {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let left = a.cut_left(LEFT.min(a.w * 0.4));
    let divider = a.cut_left(14.0);
    ui.p.fill(rect(divider.cx(), divider.y + 4.0, 1.0, (divider.h - 8.0).max(0.0)), 0.0, c.line);
    ui.out.body = Some((left, apps_height(st)));
    ui.out.side = Some((a, tiles_height(st, a.w)));
    let me = foot.cut_left(260.0);
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
    ui.center(&initial, pic, 13.5, 600, c.on_accent);
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
    ] {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}

/// Keep the Start button and app shortcuts usable along the edge of the open panel.
fn apps_band(ui: &mut Ui, band: Rect) {
    let st = ui.st;
    let mut ctx = ui.ctx;
    let band = band.inset(10.0, 0.0);
    let count = st.tasks_on(ctx.monitor).len();
    ctx.apps = fit_apps(count, super::bar::SLOT, 10.0 + super::bar::SLOT, band.w);
    let mut out = Out::default();
    ui.p.inner(band, |p| {
        let mut child = Ui::new(p, st, ctx);
        super::bar::draw(&mut child, Island::Apps);
        out = child.out;
    });
    for mut spot in out.spots {
        spot.r = spot.r.offset(band.x, band.y);
        ui.out.spots.push(spot);
    }
    for mut sprite in out.sprites {
        sprite.r = sprite.r.offset(band.x, band.y);
        ui.out.sprites.push(sprite);
    }
}
fn sidebar(ui: &mut Ui, mut rail: Rect) {
    let st = ui.st;
    let c = ui.c;
    let x = rail.x;
    ui.p.fill(rect(rail.right() - 1.0, rail.y + 12.0, 1.0, rail.h - 24.0), 0.0, c.line);
    rail.cut_top(16.0);
    let visible = ((rail.h - 90.0).max(0.0) / 40.0) as usize;
    for id in st.cfg.bar.start_sidebar.iter().take(visible.min(12)) {
        let r = rail.cut_top(40.0).center(36.0, 36.0);
        let name = st.app_name(id);
        let spot = ui.spot(r, &name, 12.0, Act::Launch(id.clone()));
        spot.alt = Act::Open(What::Menu(Menu::StartApp(id.clone())));
        spot.tip = Some(name);
        let key = st.cfg.bar.icons.get(id).unwrap_or(id);
        ui.picture(&IconRef::App(key.clone()), r.center(24.0, 24.0));
    }
    if rail.h > 38.0 {
        ui.icon_button(rail.cut_top(38.0).center(34.0, 34.0), g::ADD, tr("Add sidebar shortcut"), Act::Open(What::Menu(Menu::StartSidebar))).tip = Some(tr("Add sidebar shortcut").into());
    }
    if rail.h > 42.0 {
        let r = rect(x, rail.bottom() - 40.0, RAIL, 40.0).center(34.0, 34.0);
        ui.icon_button(r, g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    }
}

fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r;
    let radius = 12.0f32.min(q.w / 2.0) * ui.st.cfg.look.roundness;
    ui.p.fill(q, radius, ui.c.card);
    let spot = ui.spot(q, &name, 12.0f32.min(q.w / 2.0), Act::Launch(id.into()));
    spot.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    spot.drag = Some(id.into());
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    let inset = (q.w * 0.10).min(14.0);
    let font = ui.st.cfg.bar.start_tile_font.min(q.w * 0.35);
    let text_height = (font * 1.6).min(q.h * 0.42);
    let icon = (q.w * 0.40).min(52.0).min((q.h - 2.0 * inset - text_height - 2.0).max(0.0));
    ui.picture(&IconRef::App(key.into()), rect(q.x + inset, q.y + inset, icon, icon));
    ui.text(&name, rect(q.x + inset, q.bottom() - inset - text_height, (q.w - 2.0 * inset).max(0.0), text_height), font, 500, ui.c.text);
}

fn app_row(ui: &mut Ui, mut r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let s = ui.spot(r.inset(1.0, 1.0), &name, 8.0, Act::Launch(id.into()));
    s.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    r.cut_left(8.0);
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), r.cut_left(28.0).center(24.0, 24.0));
    r.cut_left(8.0);
    ui.text(&name, r, 13.0, 400, ui.c.text);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut left = ui.p.area();
    let head = left.cut_top(HEADING);
    ui.text(tr("Suggested"), head.inset(6.0, 0.0), 13.0, 600, c.dim);
    for id in suggested(st) {
        app_row(ui, left.cut_top(APP_ROW), &id);
    }
    if st.cfg.search.recent && !st.recent.is_empty() {
        ui.text(tr("Recent"), left.cut_top(HEADING).inset(6.0, 0.0), 13.0, 600, c.dim);
        for (name, path) in st.recent.iter().take(3) {
            let mut r = left.cut_top(APP_ROW).inset(1.0, 1.0);
            ui.spot(r, name, 8.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
            r.cut_left(8.0);
            ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(24.0, 24.0));
            r.cut_left(8.0);
            ui.text(name, r, 13.0, 400, c.text);
        }
    }
    if st.cfg.search.all_apps {
        ui.text(tr("All apps"), left.cut_top(HEADING).inset(6.0, 0.0), 13.0, 600, c.dim);
        let mut last = String::new();
        for app in listed(st) {
            let ch = initial(&app.name);
            if ch != last {
                ui.text(&ch, left.cut_top(24.0).inset(8.0, 0.0), 12.0, 600, c.faint);
                last = ch;
            }
            app_row(ui, left.cut_top(APP_ROW), &app.id);
        }
    }
}

pub fn tiles(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let grid = grid(st, a.w);
    for (index, group) in groups(st).iter().enumerate() {
        let mut head = a.cut_top(HEADING);
        let more = head.cut_right(32.0);
        ui.spot(head, &group.name, 8.0, Act::Open(What::Menu(Menu::StartGroup(index))));
        ui.text(&group.name, head.inset(5.0, 0.0), 14.0, 600, c.text);
        ui.icon_button(more.center(28.0, 28.0), g::MORE, tr("Group options"), Act::Open(What::Menu(Menu::StartGroup(index))));
        if group.apps.is_empty() {
            let mut row = a.cut_top(grid.side);
            row.cut_left(TILE_MARGIN);
            let r = row.cut_left(grid.side);
            ui.p.fill(r, 12.0 * st.cfg.look.roundness, c.card);
            ui.spot(r, &group.name, 12.0, Act::Open(What::Menu(Menu::StartGroup(index))));
            ui.center(tr("Right-click an app to pin it here"), r.inset(8.0, 0.0), 12.0, 400, c.dim);
        }
        for (row_index, row) in group.apps.chunks(grid.columns).enumerate() {
            if row_index > 0 {
                a.cut_top(grid.gap);
            }
            let mut line = a.cut_top(grid.side).inset(TILE_MARGIN, 0.0);
            ui.spot(line, &group.name, 6.0, Act::StartGroupTarget(index)).glow = None;
            for (col, id) in row.iter().enumerate() {
                if col > 0 {
                    line.cut_left(grid.gap);
                }
                tile(ui, line.cut_left(grid.side), id);
            }
        }
        a.cut_top(10.0);
    }
    let add = a.cut_top(38.0).inset(3.0, 2.0);
    ui.spot(add, tr("Add group"), 12.0, Act::StartGroupNew(None));
    ui.p.icon(g::ADD, rect(add.x + 3.0, add.y, 18.0, add.h), 14.0, c.dim);
    let mut label = add;
    label.cut_left(24.0);
    ui.text(tr("Add group"), label, 13.0, 400, c.dim);
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = a.cut_bottom(20.0);
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))] {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.p.fill(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(12.0);
    let mut side = a.cut_right(a.w * 0.4);
    a.cut_right(14.0);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }
    for (i, h) in st.results.iter().take(ROWS).enumerate() {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        let mut r = q.inset(10.0, 0.0);
        ui.picture(&h.icon, r.cut_left(30.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, c.faint);
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
        }
    }
    let Some(h) = st.results.get(st.selected) else { return };
    let mut card = side.cut_top(164.0 + h.more.len() as f32 * 34.0);
    ui.card(card);
    card = card.inset(14.0, 16.0);
    let file = matches!(h.icon, IconRef::File(_));
    let pic = card.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    card.cut_top(10.0);
    ui.center(&h.title, card.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, card.cut_top(20.0), 12.0, 400, c.dim);
    card.cut_top(12.0);
    ui.button(card.cut_top(36.0), None, tr("Open"), Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if card.h < LINE {
            break;
        }
        card.cut_top(2.0);
        let mut r = card.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}
