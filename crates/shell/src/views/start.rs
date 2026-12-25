//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::start2::{self, StartItem};
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
pub const MIN_HEIGHT: f32 = 380.0;
pub const MAX_HEIGHT: f32 = 920.0;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;
const FOLDER_HEAD: f32 = 36.0;
const FOLDER_PAD: f32 = 14.0;

/// What is pinned in Start (apps and folders): the user's edited layout, legacy flat override,
/// Windows Start's own `start2.bin` layout, or taskbar pins when unavailable.
pub fn pinned_items(st: &State) -> Vec<StartItem> {
    if let Some(layout) = &st.cfg.bar.start_layout {
        return layout.clone();
    }
    match &st.cfg.bar.start_pins {
        Some(p) => p.iter().cloned().map(StartItem::app).collect(),
        None if !st.start_layout.is_empty() => st.start_layout.clone(),
        None => st.pins().iter().cloned().map(StartItem::app).collect(),
    }
}
/// Flattened list of all pinned app ids (including those inside folders).
pub fn pinned(st: &State) -> Vec<String> {
    start2::flatten(&pinned_items(st))
}
fn find_folder<'a>(st: &'a State, id: &str) -> Option<(&'a str, &'a [String])> {
    let layout = st.cfg.bar.start_layout.as_deref().unwrap_or(st.start_layout.as_slice());
    layout.iter().find_map(|item| match item {
        StartItem::Folder { id: fid, name, items } if fid == id => Some((name.as_str(), items.as_slice())),
        _ => None,
    })
}
fn folder_cols(n: usize) -> usize {
    match n {
        0..=2 => 2,
        3 => 3,
        4 => 2,
        5..=9 => 3,
        _ => 4,
    }
}
pub fn folder_title<'a>(st: &'a State, id: &str) -> &'a str {
    find_folder(st, id).map(|(n, _)| n).filter(|n| !n.is_empty()).unwrap_or_else(|| tr("Folder"))
}
pub fn folder_size(st: &State, ctx: Ctx, id: &str) -> (f32, f32) {
    let n = find_folder(st, id).map_or(0, |(_, items)| items.len());
    let cols = folder_cols(n);
    let rows = n.div_ceil(cols).clamp(1, 4) as f32;
    let w = (FOLDER_PAD * 2.0 + cols as f32 * TILE).max(248.0).min(ctx.w - 24.0);
    let h = (FOLDER_PAD * 2.0 + FOLDER_HEAD + 6.0 + rows * TILE).min(ctx.h - 24.0);
    (w, h)
}
pub fn folder_draw(ui: &mut Ui, id: &str) {
    let c = ui.c;
    let mut a = ui.p.area().inset(FOLDER_PAD, FOLDER_PAD);
    let mut head = a.cut_top(FOLDER_HEAD);
    ui.icon_button(head.cut_right(32.0).center(30.0, 30.0), g::CLOSE, tr("Close"), Act::StartFolder(None)).tip = Some(tr("Close").into());
    let items = find_folder(ui.st, id).map_or(&[][..], |(_, items)| items);
    let count = format!("{}", items.len());
    let cw = ui.p.measure(&count, 12.0, 400) + 10.0;
    ui.right(&count, head.cut_right(cw), 12.0, 400, c.faint);
    let title = folder_title(ui.st, id);
    let title_w = ui.p.measure(title, 15.0, 600).min((head.w - 38.0).max(20.0));
    let title_r = head.cut_left(title_w + 8.0);
    ui.text(title, title_r.inset(4.0, 0.0), 15.0, 600, c.text);
    ui.icon_button(head.cut_left(28.0).center(26.0, 26.0), g::EDIT, tr("Rename folder"), Act::Open(What::RenameFolder(id.into()))).tip = Some(tr("Rename folder").into());
    ui.p.fill(rect(a.x + 4.0, a.y, a.w - 8.0, 1.0), 0.0, c.line);
    a.cut_top(6.0);
    let cols = folder_cols(items.len());
    let list = items.len().div_ceil(cols).max(1) as f32 * TILE;
    ui.out.body = Some((a, list));
}
pub fn folder_body(ui: &mut Ui, id: &str) {
    let mut a = ui.p.area();
    let Some((_, items)) = find_folder(ui.st, id) else { return };
    let cols = folder_cols(items.len());
    let mut idx = 0;
    for row in items.chunks(cols) {
        for (app_id, r) in row.iter().zip(a.cut_top(TILE).columns(cols, 0.0)) {
            let held = ui.st.dragging.as_ref().is_some_and(|(f, i)| f.as_deref() == Some(id) && *i == idx);
            tile(ui, r, app_id, held).drag = Some(format!("folder:{id}:{idx}"));
            idx += 1;
        }
    }
}
pub fn new_folder_size() -> (f32, f32) {
    (360.0, 186.0)
}
pub fn new_folder_draw(ui: &mut Ui, app_id: &str) {
    folder_dialog(ui, tr("New folder"), &ui.st.app_name(app_id), tr("Create"), Act::NewFolder(app_id.into()));
}
pub fn rename_folder_draw(ui: &mut Ui, folder_id: &str) {
    folder_dialog(ui, tr("Rename folder"), folder_title(ui.st, folder_id), tr("Rename"), Act::RenameFolder(folder_id.into()));
}
fn folder_dialog(ui: &mut Ui, heading: &str, sub: &str, ok_label: &str, ok_act: Act) {
    let c = ui.c;
    let mut a = ui.p.area().inset(18.0, 16.0);
    let mut head = a.cut_top(28.0);
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Close"), Act::StartFolder(None)).tip = Some(tr("Close").into());
    ui.text(heading, head, 16.0, 600, c.text);
    ui.text(sub, a.cut_top(20.0), 12.0, 400, c.dim);
    a.cut_top(10.0);
    let field_r = a.cut_top(40.0);
    ui.field(field_r, Field::FolderName, tr("Folder name"), Some(g::FOLDER), 13.5);
    if let Some(err) = ui.st.folder_err {
        ui.text(err, a.cut_top(20.0).inset(4.0, 0.0), 11.5, 400, c.bad);
    }
    let mut foot = a.cut_bottom(34.0);
    ui.button(foot.cut_right(96.0), None, ok_label, Kind::Primary, ok_act);
    foot.cut_right(8.0);
    ui.button(foot.cut_right(92.0), None, tr("Cancel"), Kind::Normal, Act::StartFolder(None));
}
/// The apps listed below the pins.
fn listed(st: &State) -> &[smooth_platform::apps::App] {
    if st.cfg.search.all_apps {
        &st.apps
    } else {
        &[]
    }
}
fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    let pins = pinned_items(st).len().div_ceil(COLS).clamp(1, 3) as f32;
    let recent = if st.cfg.search.recent { st.recent.len().min(6).div_ceil(2) as f32 } else { 0.0 };
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = 30.0 + pins * TILE + if recent > 0.0 { 34.0 + recent * 48.0 } else { 0.0 } + apps;
    let default_h = (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0);
    let max_h = MAX_HEIGHT.min(ctx.h - 24.0).max(MIN_HEIGHT);
    let h = st.cfg.search.start_height.map_or(default_h, |v| v.clamp(MIN_HEIGHT, max_h));
    (640.0, h)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(48.0);
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let list = 30.0
        + pinned_items(st).len().div_ceil(COLS).max(1) as f32 * TILE
        + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 }
        + if listed(st).is_empty() { 0.0 } else { 34.0 + listed(st).len().div_ceil(COLS) as f32 * TILE };
    ui.out.body = Some((a, list));

    let me = foot.cut_left(260.0);
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = if st.cfg.general.name.trim().is_empty() { &st.user } else { st.cfg.general.name.trim() };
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
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

fn tile<'a, 'p, 'u>(ui: &'u mut Ui<'a, 'p>, r: Rect, id: &str, held: bool) -> &'u mut Spot {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    if held {
        ui.p.fill(q, 16.0, ui.c.raised);
        ui.p.fill(q, 16.0, ui.c.accent.alpha(0.14));
        ui.out.ring = Some((q, 16.0));
    }
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
    let s = ui.spot(q, &name, 16.0, Act::Launch(id.into()));
    s.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    s
}

fn folder_tile<'a, 'p, 'u>(ui: &'u mut Ui<'a, 'p>, r: Rect, id: &str, name: &str, items: &[String], held: bool) -> &'u mut Spot {
    let c = ui.c;
    let q = r.inset(4.0, 3.0);
    if held {
        ui.p.fill(q, 16.0, c.raised);
        ui.p.fill(q, 16.0, c.accent.alpha(0.14));
        ui.out.ring = Some((q, 16.0));
    }
    let label = if name.is_empty() { tr("Folder") } else { name };
    // Glass mini-container holding a 2x2 preview of the folder's first 4 apps.
    let box_r = rect(q.cx() - 22.0, q.y + 10.0, 44.0, 44.0);
    ui.p.fill(box_r, 12.0, c.card);
    ui.p.stroke(box_r, 12.0, 1.0, c.line);
    let inner = box_r.inset(5.0, 5.0);
    for (k, app_id) in items.iter().take(4).enumerate() {
        let col = (k % 2) as f32;
        let row = (k / 2) as f32;
        let key = ui.st.cfg.bar.icons.get(app_id).map_or(app_id.as_str(), |s| s.as_str());
        ui.picture(&IconRef::App(key.into()), rect(inner.x + col * 18.0, inner.y + row * 18.0, 16.0, 16.0));
    }
    ui.center(label, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, c.text);
    let s = ui.spot(q, label, 16.0, Act::StartFolder(Some(id.into())));
    s.alt = Act::Open(What::Menu(Menu::StartFolder(id.into())));
    s.detail = format!("{}", items.len());
    s
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    ui.text(tr("Pinned"), a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    let pins = pinned_items(st);
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    let mut idx = 0;
    for row in pins.chunks(COLS) {
        for (item, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            let held = st.dragging.as_ref().is_some_and(|(f, i)| f.is_none() && *i == idx);
            let s = match item {
                StartItem::App { id } => tile(ui, r, id, held),
                StartItem::Folder { id, name, items } => folder_tile(ui, r, id, name, items, held),
            };
            s.drag = Some(format!("start:{idx}"));
            idx += 1;
        }
    }
    if recent(st) > 0 {
        ui.text(tr("Recent"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    // The list takes a moment after the start.
    if !listed(st).is_empty() {
        ui.text(tr("All apps"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    }
    for row in listed(st).chunks(COLS) {
        for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, &app.id, false);
        }
    }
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
    ui.card(side);
    side = side.inset(14.0, 16.0);
    let file = matches!(h.icon, IconRef::File(_));
    let pic = side.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    ui.button(side.cut_top(36.0), None, tr("Open"), Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        let mut r = if let Act::Open(What::Menu(Menu::StartPin(id))) = act {
            let mut rest = r;
            let arrow = rest.cut_right(36.0);
            ui.p.fill(rect(arrow.x, arrow.y + 7.0, 1.0, arrow.h - 14.0), 0.0, c.line);
            ui.p.icon(g::RIGHT, arrow, 11.0, c.dim);
            ui.spot(rest, l, 10.0, Act::StartPin(id.clone(), true));
            ui.spot(arrow, tr("Pin to folder"), 10.0, act.clone());
            rest
        } else {
            ui.spot(r, l, 10.0, act.clone());
            r
        };
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}
