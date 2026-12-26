//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::start::{Page as StartPage, Target, Tile};
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> &[String] {
    st.cfg.bar.start_pins.as_deref().unwrap_or_else(|| st.pins())
}
/// The apps listed below the pins.
fn listed(st: &State) -> &[smooth_platform::apps::App] {
    if st.start_page == StartPage::Main && st.cfg.search.all_apps {
        &st.apps
    } else {
        &[]
    }
}
fn pin_rows(st: &State) -> usize {
    st.cfg.bar.start_tiles(pinned(st), &st.start_page).len().div_ceil(COLS).max(1)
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
    let pins = pin_rows(st).min(3) as f32;
    let recent = recent(st).div_ceil(2) as f32;
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = 30.0 + pins * TILE + if recent > 0.0 { 34.0 + recent * 48.0 } else { 0.0 } + apps;
    (640.0, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

pub fn header(width: f32) -> Rect {
    rect(PAD, PAD, width - PAD * 2.0, 48.0)
}

fn draw_header(ui: &mut Ui, mut top: Rect) {
    let st = ui.st;
    if let Some(drag) = st.start_drag {
        if matches!(st.start_page, StartPage::Folder(_)) {
            let kind = if drag.to == Some(Target::Out) { Kind::Primary } else { Kind::Normal };
            ui.button(top, Some(g::BACK), tr("Drop here to remove from folder"), kind, Act::StartPage(StartPage::Main));
        } else {
            let tiles = st.cfg.bar.start_tiles(pinned(st), &st.start_page);
            let hint = match drag.to {
                Some(Target::Into(i)) if matches!(tiles.get(i), Some(Tile::Folder(_))) => tr("Drop in folder"),
                Some(Target::Into(_)) => tr("Drop on an app to create a folder"),
                _ => tr("Drop at an edge to reorder"),
            };
            ui.center(hint, top, 14.0, 600, ui.c.accent);
        }
        return;
    }
    if st.start_page != StartPage::Main && !searching(st) {
        ui.icon_button(top.cut_left(46.0).center(36.0, 36.0), g::BACK, tr("Back"), Act::StartPage(st.start_page.back()));
        if let StartPage::Folder(name) = &st.start_page {
            let label = tr("Rename folder");
            ui.icon_button(top.cut_right(46.0).center(36.0, 36.0), g::EDIT, label, Act::StartPage(StartPage::Rename(name.clone()))).tip = Some(label.into());
        }
    }
    if st.start_page.editing() {
        let label = if matches!(st.start_page, StartPage::Rename(_)) { tr("Rename folder") } else { tr("Move to folder") };
        ui.icon_button(top.cut_right(46.0).center(36.0, 36.0), g::CHECK, label, Act::Submit(Field::Folder));
        ui.field(top, Field::Folder, tr("New folder name"), Some(g::FOLDER), 15.0);
    } else {
        ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = header(ui.p.area().w);
    a.cut_top(top.h);
    draw_header(ui, top);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let list = 30.0
        + pin_rows(st) as f32 * TILE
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
    if st.start_page == StartPage::Main && st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

fn tile(ui: &mut Ui, r: Rect, id: &str, pin: Option<usize>) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    let spot = ui.spot(if pin.is_some() { r } else { q }, &name, 16.0, Act::Launch(id.into()));
    spot.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    spot.pin = pin;
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let title = match &st.start_page {
        StartPage::Main => tr("Pinned").to_string(),
        StartPage::Folder(name) => name.clone(),
        StartPage::Rename(old) => {
            let new = st.draft(Field::Folder).trim();
            if new != old && st.cfg.bar.start_folders.values().any(|s| s.trim() == new) {
                tr("A folder with this name already exists").into()
            } else {
                tr("Rename folder").into()
            }
        }
        StartPage::Move(id) => tr("Choose a folder for {}").replace("{}", &st.app_name(id)),
    };
    ui.text(&title, a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    let tiles = st.cfg.bar.start_tiles(pinned(st), &st.start_page);
    if tiles.is_empty() {
        let hint = if matches!(st.start_page, StartPage::Move(_)) { tr("Type a name and press Enter to create a folder") } else { tr("Right-click an app to pin it here") };
        ui.text(hint, a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    for (row_index, row) in tiles.chunks(COLS).enumerate() {
        for (col, (item, r)) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)).enumerate() {
            let i = row_index * COLS + col;
            let pin = (!st.start_page.editing()).then_some(i);
            if let Some(drag) = st.start_drag {
                if drag.from == i {
                    ui.p.fill(r.inset(4.0, 3.0), 16.0, c.accent.alpha(0.14));
                }
                match drag.to {
                    Some(Target::Into(k)) if k == i => ui.p.stroke(r.inset(3.0, 2.0), 16.0, 2.0, c.accent),
                    Some(Target::Before(k) | Target::After(k)) if k == i => {
                        let x = if drag.to == Some(Target::Before(i)) { r.x } else { r.right() - 3.0 };
                        ui.p.fill(rect(x, r.y + 10.0, 3.0, r.h - 20.0), 1.5, c.accent);
                    }
                    _ => {}
                }
            }
            match *item {
                Tile::App(id) => tile(ui, r, id, pin),
                Tile::Folder(name) => {
                    let q = r.inset(4.0, 3.0);
                    let act = match &st.start_page {
                        StartPage::Move(id) => Act::MovePin(id.clone(), name.into()),
                        _ => Act::StartPage(StartPage::Folder(name.into())),
                    };
                    let spot = ui.spot(r, &format!("{}: {name}", tr("Folder")), 16.0, act);
                    spot.tip = Some(name.into());
                    spot.pin = pin;
                    if pin.is_some() {
                        spot.alt = Act::StartPage(StartPage::Rename(name.into()));
                    }
                    ui.p.icon(g::FOLDER, rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0), 32.0, c.accent);
                    ui.center(name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, c.text);
                }
            }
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
            tile(ui, r, &app.id, None);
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
