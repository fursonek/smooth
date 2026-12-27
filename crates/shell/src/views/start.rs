//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{AppLayout, AppScope};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
const APP_ROW: f32 = 46.0;
const DETAILS_HEAD: f32 = 28.0;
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
/// The apps listed below the pins.
fn has_apps(st: &State) -> bool {
    st.cfg.search.all_apps && !st.apps.is_empty()
}
fn system_tool(app: &smooth_platform::apps::App) -> bool {
    let name = app.name.to_lowercase();
    let id = app.id.to_lowercase();
    let target = app.target.to_lowercase();
    let paths = [&id, &target];
    let uninstaller = paths.iter().any(|path| {
        let leaf = path.rsplit(['\\', '/']).next().unwrap_or_default();
        ["unins", "uninst", "uninstall"].iter().any(|prefix| leaf.starts_with(prefix)) || ["unins", "uninst", "uninstall"].iter().any(|word| path.contains(word))
    }) || ["uninstall", "uninstaller", "desinstal"].iter().any(|word| name.contains(word));
    let admin_tool = paths.iter().any(|path| {
        path.split_whitespace().any(|part| {
            let part = part.trim_matches('"');
            [".msc", ".cpl"].iter().any(|ext| part.ends_with(ext))
        })
    }) || ["dfrgui.exe", "defrag", "desfragment", "optimize drives", "optimizar unidades"].iter().any(|word| paths.iter().any(|path| path.contains(word)) || name.contains(word))
        || ["services", "servicios", "component services", "servicios de componentes"].iter().any(|word| name == *word || name.starts_with(&format!("{word} ")))
        || ["windows tools", "herramientas de windows", "administrative tools", "herramientas administrativas"].iter().any(|word| name.contains(word));
    uninstaller || admin_tool
}
fn listed(st: &State) -> Vec<&smooth_platform::apps::App> {
    if !has_apps(st) {
        return vec![];
    }
    let scope = st.cfg.search.app_scope;
    let mut apps: Vec<_> = st
        .apps
        .iter()
        .filter(|app| {
            let system = system_tool(app);
            match scope {
                AppScope::Apps => !system,
                AppScope::Desktop => !system && !app.id.contains('!'),
                AppScope::Store => !system && app.id.contains('!'),
                AppScope::System => system,
            }
        })
        .collect();
    apps.sort_by_cached_key(|app| app.name.to_lowercase());
    apps
}
fn app_rows(layout: AppLayout, count: usize) -> f32 {
    if count == 0 {
        return APP_ROW;
    }
    match layout {
        AppLayout::Tiles => count.div_ceil(COLS) as f32 * TILE,
        AppLayout::List => count as f32 * APP_ROW,
        AppLayout::Details => DETAILS_HEAD + count as f32 * APP_ROW,
    }
}
fn app_library_height(st: &State, count: usize) -> f32 {
    34.0 + app_rows(st.cfg.search.app_layout, count)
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
    let pins = pinned(st).len().div_ceil(COLS).clamp(1, 3) as f32;
    let recent = if st.cfg.search.recent { st.recent.len().min(6).div_ceil(2) as f32 } else { 0.0 };
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if has_apps(st) { app_library_height(st, listed(st).len()) } else { 0.0 };
    let list = 30.0 + pins * TILE + if recent > 0.0 { 34.0 + recent * 48.0 } else { 0.0 } + apps;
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
    let list = 30.0
        + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE
        + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 }
        + if has_apps(st) { app_library_height(st, listed(st).len()) } else { 0.0 };
    ui.out.body = Some((a, list));

    let me = foot.cut_left(260.0);
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    let picture = st.account_picture.as_ref().and_then(|path| st.icon(&format!("account:{path}")));
    if let Some(picture) = picture {
        ui.p.image(&picture, pic, 15.0, 1.0);
    } else {
        ui.p.fill(pic, 15.0, c.accent);
        let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
        let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
        ui.center(&initial, pic, 13.5, 600, c.on_accent);
    }
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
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

fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    ui.spot(q, &name, 16.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    let label = rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0);
    ui.center(&fit_label(ui, &name, label.w, 12.0, 400), label, 12.0, 400, ui.c.text);
}

fn fit_label(ui: &Ui, value: &str, width: f32, size: f32, weight: u16) -> String {
    if ui.p.measure(value, size, weight) <= width {
        return value.into();
    }
    let mut head = String::new();
    for ch in value.chars() {
        let candidate = format!("{head}{ch}…");
        if ui.p.measure(&candidate, size, weight) > width {
            break;
        }
        head.push(ch);
    }
    format!("{head}…")
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    ui.text(tr("Pinned"), a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    let pins = pinned(st);
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    for row in pins.chunks(COLS) {
        for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, id);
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
    if has_apps(st) {
        app_library(ui, &mut a);
    }
}

fn layout_name(layout: AppLayout) -> &'static str {
    match layout {
        AppLayout::Tiles => tr("Tiles"),
        AppLayout::List => tr("List"),
        AppLayout::Details => tr("Details"),
    }
}
fn layout_glyph(ui: &Ui, r: Rect, layout: AppLayout, color: smooth_core::color::Color) {
    match layout {
        AppLayout::Tiles => {
            for y in [-4.0, 3.0] {
                for x in [-4.0, 3.0] {
                    ui.p.fill(rect(r.cx() + x, r.cy() + y, 5.0, 5.0), 1.0, color);
                }
            }
        }
        AppLayout::List | AppLayout::Details => {
            for y in [-5.0, 0.0, 5.0] {
                ui.p.fill(rect(r.cx() - 7.0, r.cy() + y - 1.0, 3.0, 3.0), 1.0, color);
                ui.p.fill(rect(r.cx() - 2.0, r.cy() + y - 0.8, 9.0, 1.6), 0.8, color);
            }
        }
    }
}
fn app_library(ui: &mut Ui, a: &mut Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut head = a.cut_top(34.0).inset(6.0, 0.0);
    let filter = head.cut_right(30.0);
    head.cut_right(6.0);
    let view = head.cut_right(30.0);
    head.cut_right(6.0);
    ui.p.fill(view, 8.0, c.raised);
    layout_glyph(ui, view, st.cfg.search.app_layout, c.text);
    let view_spot = ui.spot(view, layout_name(st.cfg.search.app_layout), 8.0, Act::Open(What::Menu(Menu::AppLayout)));
    view_spot.tip = Some(layout_name(st.cfg.search.app_layout).into());
    ui.p.icon(g::FILTER, filter.center(15.0, 15.0), 15.0, if st.cfg.search.app_scope == AppScope::Apps { c.dim } else { c.accent });
    if st.cfg.search.app_scope != AppScope::Apps {
        ui.p.circle(filter.right() - 4.0, filter.y + 4.0, 2.5, c.accent);
    }
    let filter_spot = ui.spot(filter, tr("Filter"), 8.0, Act::Open(What::Menu(Menu::AppScope)));
    filter_spot.tip = Some(tr("Filter").into());
    ui.text(tr("All apps"), head, 13.0, 600, c.dim);

    let apps = listed(st);
    if apps.is_empty() {
        ui.empty(a.cut_top(APP_ROW), g::APPS, tr("Nothing found"), "");
        return;
    }
    match st.cfg.search.app_layout {
        AppLayout::Tiles => {
            for row in apps.chunks(COLS) {
                for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                    tile(ui, r, &app.id);
                }
            }
        }
        AppLayout::List => {
            for app in apps {
                let r = a.cut_top(APP_ROW);
                let spot = ui.spot(r, &app.name, 16.0, Act::Launch(app.id.clone()));
                spot.alt = Act::Open(What::Menu(Menu::StartApp(app.id.clone())));
                let key = st.cfg.bar.icons.get(&app.id).map_or(app.id.as_str(), |s| s.as_str());
                ui.picture(&IconRef::App(key.into()), r.inset(8.0, 0.0).cut_left(30.0).center(26.0, 26.0));
                let name = r.inset(46.0, 0.0);
                ui.text(&fit_label(ui, &app.name, name.w, 13.0, 500), name, 13.0, 500, c.text);
                ui.right(app_type(app), r.inset(8.0, 0.0).cut_right(150.0), 11.5, 400, c.dim);
            }
        }
        AppLayout::Details => {
            let list = a.cut_top(DETAILS_HEAD + apps.len() as f32 * APP_ROW);
            ui.card(list);
            let mut rows = list.inset(1.0, 0.0);
            app_details_head(ui, rows.cut_top(DETAILS_HEAD));
            for app in apps {
                let row = rows.cut_top(APP_ROW);
                app_details_row(ui, row, app);
                ui.p.fill(rect(row.x + 8.0, row.bottom() - 1.0, row.w - 16.0, 1.0), 0.0, c.track);
            }
        }
    }
}
fn app_type(app: &smooth_platform::apps::App) -> &'static str {
    if app.id.contains('!') {
        tr("Microsoft Store")
    } else {
        tr("Desktop")
    }
}
fn app_location(app: &smooth_platform::apps::App) -> &str {
    if !app.target.is_empty() {
        &app.target
    } else if !app.place.is_empty() {
        &app.place
    } else {
        "-"
    }
}
fn shorten_location(ui: &Ui, value: &str, width: f32) -> String {
    if ui.p.measure(value, 10.5, 400) <= width {
        return value.into();
    }
    let mut tail = String::new();
    for ch in value.chars().rev() {
        let candidate = format!("…{ch}{tail}");
        if ui.p.measure(&candidate, 10.5, 400) > width {
            break;
        }
        tail.insert(0, ch);
    }
    format!("…{tail}")
}
fn app_details_head(ui: &mut Ui, r: Rect) {
    let mut cells = r.inset(8.0, 0.0);
    cells.cut_left(34.0);
    let name = cells.cut_left(cells.w * 0.38);
    cells.cut_left(8.0);
    let kind = cells.cut_left(cells.w * 0.32);
    cells.cut_left(8.0);
    ui.text(tr("Name"), name, 11.0, 600, ui.c.dim);
    ui.text(tr("Type"), kind, 11.0, 600, ui.c.dim);
    ui.text(tr("Location"), cells, 11.0, 600, ui.c.dim);
}
fn app_details_row(ui: &mut Ui, r: Rect, app: &smooth_platform::apps::App) {
    let c = ui.c;
    let spot = ui.spot(r, &app.name, 16.0, Act::Launch(app.id.clone()));
    spot.alt = Act::Open(What::Menu(Menu::StartApp(app.id.clone())));
    let key = ui.st.cfg.bar.icons.get(&app.id).map_or(app.id.as_str(), |s| s.as_str());
    let mut cells = r.inset(8.0, 0.0);
    ui.picture(&IconRef::App(key.into()), cells.cut_left(26.0).center(24.0, 24.0));
    cells.cut_left(8.0);
    let name = cells.cut_left(cells.w * 0.38);
    cells.cut_left(8.0);
    let kind = cells.cut_left(cells.w * 0.32);
    cells.cut_left(8.0);
    ui.text(&fit_label(ui, &app.name, name.w, 12.5, 500), name, 12.5, 500, c.text);
    ui.text(app_type(app), kind, 11.0, 400, c.dim);
    let location = shorten_location(ui, app_location(app), cells.w);
    ui.text(&location, cells, 10.5, 400, c.dim);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> smooth_platform::util::SystemLook {
        smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None }
    }

    #[test]
    fn app_library_keeps_system_tools_out_of_default_apps_and_searches_scopes() {
        let mut st = State::new(Default::default(), look());
        let app = |id: &str, name: &str, target: &str| smooth_platform::apps::App { id: id.into(), name: name.into(), target: target.into(), ..Default::default() };
        st.apps = vec![
            app("paint", "Paint", r"C:\Program Files\Paint\paint.exe"),
            app("Microsoft.WindowsNotepad!app", "Notepad", ""),
            app(r"{tools}\dfrgui.exe", "Defragment and Optimize Drives", ""),
            app(r"{tools}\services.msc", "Services", ""),
            app("", "Component Services", r"C:\Windows\System32\comexp.msc"),
            app("uninstaller", "Uninstall Example", r"C:\Program Files\Example\unins000.exe"),
        ];

        let names: Vec<_> = listed(&st).iter().map(|app| app.name.as_str()).collect();
        assert_eq!(names, ["Notepad", "Paint"]);
        assert_eq!(app_location(&st.apps[1]), "-");

        st.cfg.search.app_scope = AppScope::Store;
        assert_eq!(listed(&st).iter().map(|app| app.name.as_str()).collect::<Vec<_>>(), ["Notepad"]);

        st.cfg.search.app_scope = AppScope::System;
        assert_eq!(listed(&st).len(), 4);
    }
}
