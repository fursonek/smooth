//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::{plural, tr};
use smooth_core::start::{self as sf, StartFolder};
use smooth_core::{rect, Rect};

pub const PAD: f32 = 18.0;
pub const COLS: usize = 6;
pub const FOLDER_COLS: usize = 4;
pub const TILE: f32 = 92.0;
pub const PINNED_TOP: f32 = 30.0;
pub const FOLDER_PAD: f32 = 14.0;
pub const FOLDER_HEAD: f32 = 40.0;
pub const FOLDER_GAP: f32 = 8.0;
pub const FOLDER_W: f32 = FOLDER_PAD * 2.0 + FOLDER_COLS as f32 * TILE;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    }
}

/// Effective root pins and folders for visual preview during a transactional drag (Config stays untouched).
/// Keeps `hover_slot` frozen during `merge_target` so the merge target never teleports away on dwell confirm.
pub fn preview_root_state(st: &State) -> (Vec<String>, Vec<StartFolder>) {
    let mut pins = pinned(st);
    let mut folders = st.cfg.bar.start_folders.clone();
    if let Some(d) = &st.start_drag {
        match &d.source {
            DragSource::Root => {
                if let Some(slot) = d.hover_slot {
                    sf::reorder_root(&mut pins, &d.item, slot);
                }
            }
            DragSource::Folder(fid) if d.extracted_from_folder => {
                if let Some(slot) = d.hover_slot {
                    sf::remove_from_folder(&mut pins, &mut folders, fid, &d.item, Some(slot));
                } else {
                    for f in folders.iter_mut().filter(|f| f.id == *fid) {
                        f.apps.retain(|a| a != &d.item);
                    }
                    sf::cleanup_folders(&mut pins, &mut folders);
                }
            }
            DragSource::AllApps => {
                if let Some(slot) = d.hover_slot {
                    sf::pin_at(&mut pins, &mut folders, &d.item, slot);
                }
            }
            DragSource::Folder(_) => {}
        }
    }
    (pins, folders)
}

/// Effective app list inside an open folder for visual preview during an in-folder drag.
pub fn preview_folder_apps(st: &State, folder_id: &str) -> Vec<String> {
    let mut apps = st.cfg.bar.start_folders.iter().find(|f| f.id == folder_id).map(|f| f.apps.clone()).unwrap_or_default();
    if let Some(d) = &st.start_drag {
        if d.source == DragSource::Folder(folder_id.to_owned()) && !d.extracted_from_folder {
            if let Some(slot) = d.hover_slot {
                if let Some(from) = apps.iter().position(|a| a == &d.item) {
                    let to = slot.min(apps.len().saturating_sub(1));
                    let item = apps.remove(from);
                    apps.insert(to, item);
                }
            }
        }
    }
    apps
}

/// Sprite key for a root pinned token.
pub fn pin_sprite_key(token: &str) -> String {
    format!("pin:{token}")
}

/// Sprite key for an app inside an open folder.
pub fn folder_sprite_key(folder_id: &str, app_id: &str) -> String {
    format!("fld:{folder_id}:{app_id}")
}

/// Build the `Drawn` tile for the floating drag ghost.
pub fn drag_drawn(st: &State, d: &StartDrag) -> Drawn {
    if d.is_folder {
        if let Some(fid) = sf::folder_id(&d.item) {
            if let Some(f) = st.cfg.bar.start_folders.iter().find(|f| f.id == fid) {
                return folder_drawn(st, f, false, false);
            }
        }
    }
    app_drawn(st, &d.item, false, false)
}

fn app_drawn(st: &State, id: &str, merge_hover: bool, ghosted: bool) -> Drawn {
    let name = st.app_name(id);
    let key = st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    let icon = st.icon(key);
    Drawn::StartApp { icon, name, merge_hover, ghosted }
}

fn folder_drawn(st: &State, f: &StartFolder, merge_hover: bool, ghosted: bool) -> Drawn {
    let icons = f
        .apps
        .iter()
        .take(4)
        .map(|id| {
            let key = st.cfg.bar.icons.get(id).map_or(id.as_str(), |s| s.as_str());
            (st.icon(key), st.app_name(id))
        })
        .collect();
    Drawn::StartFolder { icons, name: st.folder_title(f), merge_hover, ghosted }
}

/// Geometry helper for a grid cell inside `Body` coordinates.
pub fn cell_rect(top: f32, cols: usize, width: f32, index: usize) -> Rect {
    let col = index % cols;
    let row = index / cols;
    let cw = width / cols as f32;
    rect(col as f32 * cw, top + row as f32 * TILE, cw, TILE)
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
    // Size the outer panel from base `pinned(st)` so dragging onto a full row never shifts Start vertically mid-drag.
    let pins_len = pinned(st).len();
    let pins = pins_len.div_ceil(COLS).clamp(1, 3) as f32;
    let recent = if st.cfg.search.recent { st.recent.len().min(6).div_ceil(2) as f32 } else { 0.0 };
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = PINNED_TOP + pins * TILE + if recent > 0.0 { 34.0 + recent * 48.0 } else { 0.0 } + apps;
    (640.0, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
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
    let pins_len = preview_root_state(st).0.len();
    let list = PINNED_TOP
        + pins_len.div_ceil(COLS).max(1) as f32 * TILE
        + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 }
        + if listed(st).is_empty() { 0.0 } else { 34.0 + listed(st).len().div_ceil(COLS) as f32 * TILE };
    ui.out.body = Some((a, list));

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
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

/// Static tile in the "All apps" list (no compositor sprite; draggable into Pinned).
fn all_apps_tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    let spot = ui.spot(q, &name, 16.0, Act::Launch(id.into()));
    spot.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    spot.drag = Some(format!("all:{id}"));
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}

/// Compositor-backed sprite tile for Pinned root items (apps and 2x2 folders).
fn pinned_tile(ui: &mut Ui, r: Rect, token: &str, folders: &[StartFolder]) {
    let st = ui.st;
    let q = r.inset(4.0, 3.0);
    let key = pin_sprite_key(token);
    let drag = st.start_drag.as_ref();
    let merge_hover = drag.is_some_and(|d| d.merge_target.as_ref().is_some_and(|(t, _)| t == token));
    let ghosted = drag.is_some_and(|d| {
        d.item == token
            && match &d.source {
                DragSource::Root => true,
                DragSource::Folder(_) => d.extracted_from_folder,
                DragSource::AllApps => d.hover_slot.is_some(),
            }
    });
    if let Some(fid) = sf::folder_id(token) {
        let Some(f) = folders.iter().find(|f| f.id == fid) else { return };
        let title = st.folder_title(f);
        let count = plural(f.apps.len() as u64, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"]);
        let spot = ui.spot(q, &title, 16.0, Act::OpenFolder(f.id.clone()));
        spot.alt = Act::Open(What::Menu(Menu::StartFolder(f.id.clone())));
        spot.detail = count.clone();
        spot.tip = Some(count);
        spot.drag = Some(token.to_owned());
        spot.pic = Some(key.clone());
        let draw = folder_drawn(st, f, merge_hover, ghosted);
        ui.out.sprites.push(Sprite { key, r, draw, magnify: false });
    } else {
        let name = st.app_name(token);
        let spot = ui.spot(q, &name, 16.0, Act::Launch(token.to_owned()));
        spot.alt = Act::Open(What::Menu(Menu::StartApp(token.to_owned())));
        spot.drag = Some(token.to_owned());
        spot.pic = Some(key.clone());
        let draw = app_drawn(st, token, merge_hover, ghosted);
        ui.out.sprites.push(Sprite { key, r, draw, magnify: false });
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    ui.text(tr("Pinned"), a.cut_top(PINNED_TOP).inset(6.0, 0.0), 13.0, 600, c.dim);
    let (pins, folders) = preview_root_state(st);
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    for row in pins.chunks(COLS) {
        for (tok, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            pinned_tile(ui, r, tok, &folders);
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
            all_apps_tile(ui, r, &app.id);
        }
    }
}

pub fn folder_size(st: &State, id: &str) -> (f32, f32) {
    let count = preview_folder_apps(st, id).len();
    let visible_rows = if count > FOLDER_COLS * 3 { 3.25 } else { count.div_ceil(FOLDER_COLS).clamp(1, 3) as f32 };
    (FOLDER_W, FOLDER_PAD + FOLDER_HEAD + FOLDER_GAP + visible_rows * TILE + FOLDER_PAD)
}

pub fn folder_draw(ui: &mut Ui, id: &str) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(FOLDER_PAD, FOLDER_PAD);
    let head = a.cut_top(FOLDER_HEAD);
    if st.field == Some(Field::FolderName) {
        ui.field(head, Field::FolderName, tr("Folder name"), None, 15.0);
    } else {
        let title = st.cfg.bar.start_folders.iter().find(|f| f.id == id).map_or_else(|| tr("Folder").into(), |f| st.folder_title(f));
        let spot = ui.spot(head, &title, 14.0, Act::RenameFolder(id.to_owned()));
        spot.tip = Some(tr("Rename folder").into());
        ui.text(&title, rect(head.x + 14.0, head.y, head.w - 44.0, head.h), 15.0, 600, c.text);
        ui.p.icon(g::EDIT, rect(head.right() - 28.0, head.y, 18.0, head.h), 14.0, c.dim);
    }
    a.cut_top(FOLDER_GAP);
    let count = preview_folder_apps(st, id).len();
    let total = count.div_ceil(FOLDER_COLS).max(1) as f32 * TILE;
    ui.out.body = Some((a, total));
}

pub fn folder_body(ui: &mut Ui, id: &str) {
    let st = ui.st;
    let mut a = ui.p.area();
    let apps = preview_folder_apps(st, id);
    let drag = st.start_drag.as_ref();
    for row in apps.chunks(FOLDER_COLS) {
        for (app_id, r) in row.iter().zip(a.cut_top(TILE).columns(FOLDER_COLS, 0.0)) {
            let q = r.inset(4.0, 3.0);
            let name = st.app_name(app_id);
            let key = folder_sprite_key(id, app_id);
            let ghosted = drag.is_some_and(|d| d.source == DragSource::Folder(id.to_owned()) && !d.extracted_from_folder && d.item == *app_id);
            let spot = ui.spot(q, &name, 16.0, Act::Launch(app_id.clone()));
            spot.alt = Act::Open(What::Menu(Menu::StartFolderApp { folder: id.to_owned(), app: app_id.clone() }));
            spot.drag = Some(app_id.clone());
            spot.pic = Some(key.clone());
            let draw = app_drawn(st, app_id, false, ghosted);
            ui.out.sprites.push(Sprite { key, r, draw, magnify: false });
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
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}
