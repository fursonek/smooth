//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_compose::Painter;
use smooth_core::config::{folder_id, folder_key, StartFolder};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const MAIN_W: f32 = 640.0;
const PHONE_GAP: f32 = 24.0;
const PHONE_W: f32 = 264.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

fn show_phone(st: &State, ctx: Ctx) -> bool {
    st.cfg.search.phone_link && st.phone.connected && !searching(st) && ctx.w >= 940.0
}

/// What is pinned in Start: the user's choice, native Windows Start pins/folders, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None if !st.native_start_pins.is_empty() => st.native_start_pins.clone(),
        None => st.pins().to_vec(),
    }
}
/// Folders in Start: the user's folders once edited, or those imported from Windows 11 Start.
pub fn folders(st: &State) -> &[StartFolder] {
    if st.cfg.bar.start_pins.is_some() || !st.cfg.bar.start_folders.is_empty() {
        &st.cfg.bar.start_folders
    } else {
        &st.native_start_folders
    }
}
/// Whether an app is pinned in Start (either directly or inside a folder).
pub fn has_app(st: &State, id: &str) -> bool {
    pinned(st).iter().any(|p| p == id) || folders(st).iter().any(|f| f.apps.iter().any(|a| a == id))
}
fn open_folder(st: &State) -> Option<&StartFolder> {
    let fid = st.start_folder.as_deref()?;
    folders(st).iter().find(|f| f.id == fid)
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

fn folder_body_height(st: &State, f: &StartFolder) -> f32 {
    let mut h = 52.0;
    if f.apps.is_empty() && !st.folder_adding {
        h += 120.0;
    } else {
        h += f.apps.len().div_ceil(COLS) as f32 * TILE;
    }
    if st.folder_adding {
        h += 12.0 + 34.0 + st.apps.len().div_ceil(COLS).max(1) as f32 * TILE;
    }
    h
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
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = 30.0 + pins * TILE + if recent > 0.0 { 34.0 + recent * 48.0 } else { 0.0 } + apps;
    let phone = show_phone(st, ctx);
    let w = if phone { (MAIN_W + PHONE_GAP + PHONE_W).min(ctx.w - 24.0) } else { MAIN_W };
    let min_h = if phone { 490.0 } else { 0.0 };
    (w, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).max(min_h).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    if searching(st) {
        let top = a.cut_top(48.0);
        ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
        a.cut_top(12.0);
        return results(ui, a);
    }
    if show_phone(st, ui.ctx) {
        let phone = a.cut_right(PHONE_W);
        let sep = a.cut_right(PHONE_GAP);
        ui.p.fill(rect(sep.cx(), sep.y + 4.0, 1.0, sep.h - 8.0), 0.5, c.line);
        phone_pane(ui, phone);
    }
    let top = a.cut_top(48.0);
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let list = if let Some(f) = open_folder(st) {
        folder_body_height(st, f)
    } else {
        30.0 + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE
            + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 }
            + if listed(st).is_empty() { 0.0 } else { 34.0 + listed(st).len().div_ceil(COLS) as f32 * TILE }
    };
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

fn phone_pane(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let p = &st.phone;

    // Footer aligned with Start's bottom bar.
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let set_btn = foot.cut_right(36.0).center(34.0, 34.0);
    ui.icon_button(set_btn, g::SETTINGS, tr("Phone Link settings"), Act::Url(p.settings_url.clone())).tip = Some(tr("Phone Link settings").into());
    if let Some(screen_url) = &p.screen_url {
        foot.cut_right(4.0);
        let scr_btn = foot.cut_right(36.0).center(34.0, 34.0);
        ui.icon_button(scr_btn, g::CAST, tr("Phone screen"), Act::Url(screen_url.clone())).tip = Some(tr("Phone screen").into());
    }
    foot.cut_right(6.0);
    ui.button(foot.inset(0.0, 3.0), Some(g::MOBILE), tr("Phone Link"), Kind::Normal, Act::Url(p.open_url.clone())).tip = Some(tr("Open Phone Link").into());

    // Header card: phone screen preview, device name, status and battery.
    let head = a.cut_top(86.0);
    ui.card(head);
    let head_url = p.screen_url.clone().unwrap_or_else(|| p.open_url.clone());
    let head_tip = if p.screen_url.is_some() { tr("Phone screen") } else { tr("Open Phone Link") };
    ui.spot(head, head_tip, 16.0, Act::Url(head_url)).tip = Some(head_tip.into());
    let mut inner = head.inset(12.0, 11.0);
    let bezel = inner.cut_left(38.0).center(38.0, 64.0);
    ui.p.fill(bezel, 9.0, c.well);
    ui.p.stroke(bezel, 9.0, 1.0, c.line);
    if let Some(bmp) = &p.screen_thumb {
        ui.p.image(bmp, bezel.inset(2.0, 2.0), 7.0, 1.0);
    } else {
        ui.p.icon(g::MOBILE, bezel, 20.0, c.accent);
    }
    inner.cut_left(12.0);
    let title = if p.device_name.is_empty() { tr("Phone Link") } else { p.device_name.as_str() };
    ui.text(title, inner.cut_top(22.0), 14.0, 600, c.text);
    let mut st_row = inner.cut_top(18.0);
    let dot_col = if p.connected { c.good } else { c.faint };
    ui.p.circle(st_row.x + 4.0, st_row.cy(), 3.5, dot_col);
    st_row.cut_left(13.0);
    let st_label = if p.connected { tr("Connected") } else { tr("Not connected") };
    ui.text(st_label, st_row, 11.5, 400, c.dim);
    inner.cut_top(4.0);
    let mut badges = inner.cut_top(20.0);
    if let Some(pct) = p.battery {
        let idx = ((pct as usize + 5) / 10).min(10);
        let bcol = if pct <= 15 {
            c.bad
        } else if pct >= 80 {
            c.good
        } else {
            c.dim
        };
        let pct_s = format!("{pct}%");
        let bw = ui.p.measure(&pct_s, 11.5, 600).ceil() + 38.0;
        let pill = badges.cut_left(bw.min(badges.w));
        ui.p.fill(pill, 7.0, c.well);
        let mut pr = pill.inset(6.0, 0.0);
        ui.p.icon(g::BATTERY[idx], pr.cut_left(15.0), 13.0, bcol);
        pr.cut_left(4.0);
        ui.text(&pct_s, pr, 11.5, 600, c.text);
        badges.cut_left(6.0);
    }
    if p.bluetooth && badges.w >= 24.0 {
        let bt = badges.cut_left(24.0);
        ui.p.fill(bt, 7.0, c.well);
        ui.p.icon(g::BLUETOOTH, bt, 12.0, c.accent);
    }

    // 2x2 Quick Actions grid (Calls, Messages, Photos, Send files).
    a.cut_top(10.0);
    let actions = [
        (g::PHONE, tr("Calls"), tr("Open dialer and calls"), &p.calls_url),
        (g::MESSAGE, tr("Messages"), tr("View and send messages"), &p.messages_url),
        (g::PICTURE, tr("Photos"), tr("Browse recent photos"), &p.photos_url),
        (g::SHARE, tr("Send files"), tr("Send files to your phone"), &p.files_url),
    ];
    for (row_idx, pair) in actions.chunks(2).enumerate() {
        if row_idx > 0 {
            a.cut_top(8.0);
        }
        let row = a.cut_top(58.0);
        for ((gl, label, tip, url), cell) in pair.iter().zip(row.columns(2, 8.0)) {
            ui.card(cell);
            let sp = ui.spot(cell, label, 14.0, Act::Url((*url).clone()));
            sp.tip = Some((*tip).into());
            ui.p.icon(*gl, rect(cell.x, cell.y + 8.0, cell.w, 24.0), 17.0, c.accent);
            ui.center(label, rect(cell.x + 6.0, cell.bottom() - 22.0, cell.w - 12.0, 16.0), 11.5, 500, c.text);
        }
    }

    // Recent phone activity (messages, calls, photos).
    a.cut_top(12.0);
    ui.text(tr("Recent activity"), a.cut_top(24.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    if p.recent.is_empty() {
        ui.para(tr("Open Phone Link to see recent calls, messages and photos"), a.inset(4.0, 6.0), 11.5, c.faint);
        return;
    }
    for item in &p.recent {
        if a.h < 46.0 {
            break;
        }
        let row = a.cut_top(48.0).inset(0.0, 2.0);
        let sp = ui.spot(row, &item.title, 12.0, Act::Url(item.url.clone()));
        if !item.tip.is_empty() {
            sp.tip = Some(item.tip.clone());
        }
        let mut r = row.inset(6.0, 0.0);
        let thumb_r = r.cut_left(34.0).center(34.0, 34.0);
        if let Some(bmp) = &item.thumb {
            ui.p.image(bmp, thumb_r, if item.round { 17.0 } else { 8.0 }, 1.0);
        } else {
            ui.p.fill(thumb_r, if item.round { 17.0 } else { 8.0 }, c.track);
            let gl = match item.kind {
                crate::phone::RecentKind::Message => g::MESSAGE,
                crate::phone::RecentKind::Call => g::PHONE,
                crate::phone::RecentKind::Photo => g::PICTURE,
                crate::phone::RecentKind::Other => g::MOBILE,
            };
            ui.p.icon(gl, thumb_r, 15.0, c.dim);
        }
        r.cut_left(10.0);
        if item.sub.is_empty() {
            ui.text(&item.title, r, 12.5, 600, c.text);
        } else {
            ui.text(&item.title, rect(r.x, r.y + 5.0, r.w, 18.0), 12.5, 600, c.text);
            ui.text(&item.sub, rect(r.x, r.y + 23.0, r.w, 16.0), 11.5, 400, c.dim);
        }
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

fn tile(ui: &mut Ui, r: Rect, id: &str, drag: Option<String>) {
    tile_with(ui, r, id, Act::Launch(id.into()), Act::Open(What::Menu(Menu::StartApp(id.into()))), false, drag);
}

fn tile_with(ui: &mut Ui, r: Rect, id: &str, act: Act, alt: Act, checked: bool, drag: Option<String>) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    let is_source = drag.is_some() && ui.st.start_drag.as_ref().is_some_and(|d| d.key == id);
    let is_merge = drag.is_some() && ui.st.start_drag.as_ref().is_some_and(|d| matches!(&d.target, Some(StartDrop::MergeApps(t)) if t == id));
    if checked {
        ui.p.fill(q, 16.0, ui.c.accent.alpha(0.18));
        ui.p.stroke(q, 16.0, 1.4, ui.c.accent);
    } else if is_merge {
        ui.p.fill(q, 16.0, ui.c.accent.alpha(0.16));
        ui.p.stroke(q, 16.0, 1.8, ui.c.accent);
    } else if is_source {
        ui.p.fill(q, 16.0, ui.c.card.alpha(0.45));
        ui.p.stroke(q, 16.0, 1.0, ui.c.line);
    }
    let spot = ui.spot(q, &name, 16.0, act);
    spot.alt = alt;
    spot.drag = drag;
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    if is_merge {
        let box_r = rect(q.cx() - 24.0, q.y + 8.0, 48.0, 48.0);
        ui.p.fill(box_r, 13.0, ui.c.card);
        ui.p.stroke(box_r, 13.0, 1.5, ui.c.accent);
        ui.picture(&IconRef::App(key.into()), rect(q.cx() - 18.0, q.y + 14.0, 36.0, 36.0));
        let badge = rect(box_r.right() - 13.0, box_r.y - 3.0, 16.0, 16.0);
        ui.p.fill(badge, 8.0, ui.c.accent);
        ui.p.icon(g::ADD, badge, 9.0, ui.c.on_accent);
    } else {
        ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    }
    if checked {
        let badge = rect(q.right() - 20.0, q.y + 6.0, 15.0, 15.0);
        ui.p.fill(badge, 7.5, ui.c.accent);
        ui.p.icon(g::CHECK, badge, 9.0, ui.c.on_accent);
    }
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, if is_source { ui.c.faint } else { ui.c.text });
    if is_source {
        ui.p.fill(q, 16.0, ui.c.solid.alpha(0.45));
    }
}

fn folder_tile(ui: &mut Ui, r: Rect, f: &StartFolder, entry: &str) {
    let c = ui.c;
    let q = r.inset(4.0, 3.0);
    let is_source = ui.st.start_drag.as_ref().is_some_and(|d| d.key == entry);
    let is_target = ui.st.start_drag.as_ref().is_some_and(|d| matches!(&d.target, Some(StartDrop::IntoFolder(fid)) if fid == &f.id));
    if is_target {
        ui.p.fill(q, 16.0, c.accent.alpha(0.20));
        ui.p.stroke(q, 16.0, 2.0, c.accent);
    } else if is_source {
        ui.p.fill(q, 16.0, c.card.alpha(0.45));
        ui.p.stroke(q, 16.0, 1.0, c.line);
    }
    let spot = ui.spot(q, &f.name, 16.0, Act::FolderOpen(Some(f.id.clone())));
    spot.alt = Act::Open(What::Menu(Menu::StartFolder(f.id.clone())));
    spot.drag = Some(entry.to_string());
    let (bs, top_y) = if is_target { (48.0, q.y + 8.0) } else { (44.0, q.y + 10.0) };
    let box_r = rect(q.cx() - bs / 2.0, top_y, bs, bs);
    ui.p.fill(box_r, 12.0, if is_target { c.accent.alpha(0.22) } else { c.card });
    ui.p.stroke(box_r, 12.0, if is_target { 1.6 } else { 1.0 }, if is_target { c.accent } else { c.line });
    if f.apps.is_empty() {
        ui.p.icon(g::FOLDER, box_r, 18.0, if is_target { c.accent } else { c.dim });
    } else {
        let pad = (bs - 34.0) / 2.0;
        for (idx, app_id) in f.apps.iter().take(4).enumerate() {
            let col = (idx % 2) as f32;
            let row = (idx / 2) as f32;
            let icon_r = rect(box_r.x + pad + col * 19.0, box_r.y + pad + row * 19.0, 15.0, 15.0);
            let key = ui.st.cfg.bar.icons.get(app_id).map_or(app_id.as_str(), |s| s.as_str());
            ui.picture(&IconRef::App(key.into()), icon_r);
        }
    }
    ui.center(&f.name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, if is_source { c.faint } else { c.text });
    if is_source {
        ui.p.fill(q, 16.0, c.solid.alpha(0.45));
    }
}

fn drop_marker(ui: &mut Ui, r: Rect, right_side: bool) {
    let x = if right_side { r.right() - 2.0 } else { r.x - 1.5 };
    ui.p.fill(rect(x, r.y + 14.0, 3.5, r.h - 28.0), 1.75, ui.c.accent);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if let Some(f) = open_folder(st) {
        return folder_body(ui, a, f);
    }
    let mut head = a.cut_top(30.0);
    let new_label = tr("New folder");
    let new_w = ui.p.measure(new_label, 13.0, 600) + 46.0;
    ui.button(head.cut_right(new_w).inset(2.0, 2.0), Some(g::ADD), new_label, Kind::Quiet, Act::FolderNew(None));
    ui.text(tr("Pinned"), head.inset(6.0, 0.0), 13.0, 600, c.dim);
    let pins = pinned(st);
    let f_list = folders(st);
    let move_idx = st.start_drag.as_ref().and_then(|d| match d.target {
        Some(StartDrop::Move(i)) if d.from_folder.is_none() => Some(i),
        _ => None,
    });
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    let mut idx = 0usize;
    let mut last_rect = None;
    for row in pins.chunks(COLS) {
        for (entry, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            if let Some(fid) = folder_id(entry) {
                if let Some(f) = f_list.iter().find(|f| f.id == fid) {
                    folder_tile(ui, r, f, entry);
                }
            } else {
                tile(ui, r, entry, Some(entry.clone()));
            }
            if move_idx == Some(idx) {
                drop_marker(ui, r, false);
            }
            last_rect = Some(r);
            idx += 1;
        }
    }
    if let (Some(to), Some(last)) = (move_idx, last_rect) {
        if to >= idx {
            drop_marker(ui, last, true);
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

fn folder_body(ui: &mut Ui, mut a: Rect, f: &StartFolder) {
    let (st, c) = (ui.st, ui.c);
    let out_target = st.start_drag.as_ref().is_some_and(|d| d.from_folder.as_deref() == Some(f.id.as_str()) && d.target == Some(StartDrop::OutOfFolder));
    let mut head = a.cut_top(42.0);
    a.cut_top(10.0);
    let back_box = head.cut_left(36.0).center(34.0, 34.0);
    if out_target {
        ui.p.fill(back_box.inset(-3.0, -3.0), 12.0, c.accent.alpha(0.24));
        ui.p.stroke(back_box.inset(-3.0, -3.0), 12.0, 1.8, c.accent);
    }
    ui.icon_button(back_box, g::BACK, tr("Back"), Act::FolderOpen(None));
    head.cut_left(8.0);
    ui.icon_button(head.cut_right(36.0).center(34.0, 34.0), g::DELETE, tr("Delete folder"), Act::FolderDelete(f.id.clone())).tip = Some(tr("Delete folder").into());
    head.cut_right(6.0);
    let (add_gl, add_label, add_kind) = if st.folder_adding { (Some(g::CHECK), tr("Done"), Kind::Primary) } else { (Some(g::ADD), tr("Add apps"), Kind::Normal) };
    let add_w = ui.p.measure(add_label, 13.0, 600) + 46.0;
    ui.button(head.cut_right(add_w).inset(0.0, 3.0), add_gl, add_label, add_kind, Act::FolderToggleAdd);
    head.cut_right(10.0);
    ui.field(head.inset(0.0, 3.0), Field::FolderName, tr("Folder name"), None, 14.5);

    let move_idx = st.start_drag.as_ref().and_then(|d| match d.target {
        Some(StartDrop::Move(i)) if d.from_folder.as_deref() == Some(f.id.as_str()) => Some(i),
        _ => None,
    });
    if f.apps.is_empty() && !st.folder_adding {
        ui.empty(a.cut_top(120.0), g::FOLDER, tr("Empty folder"), tr("Add apps using the button above"));
    } else {
        let mut idx = 0usize;
        let mut last_rect = None;
        for row in f.apps.chunks(COLS) {
            for (app_id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                tile_with(ui, r, app_id, Act::Launch(app_id.clone()), Act::Open(What::Menu(Menu::StartFolderApp(f.id.clone(), app_id.clone()))), false, Some(app_id.clone()));
                if move_idx == Some(idx) {
                    drop_marker(ui, r, false);
                }
                last_rect = Some(r);
                idx += 1;
            }
        }
        if let (Some(to), Some(last)) = (move_idx, last_rect) {
            if to >= idx {
                drop_marker(ui, last, true);
            }
        }
    }

    if st.folder_adding {
        a.cut_top(12.0);
        ui.p.fill(rect(a.x + 6.0, a.y - 6.0, a.w - 12.0, 1.0), 0.0, c.line);
        ui.text(tr("Add apps"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.apps.chunks(COLS) {
            for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                let inside = f.apps.iter().any(|x| x == &app.id);
                tile_with(ui, r, &app.id, Act::FolderPickApp(f.id.clone(), app.id.clone()), Act::None, inside, None);
            }
        }
    }
}

/// Paint a floating dragged Start tile (app or folder) for the compositor drag preview.
pub fn paint_drag_tile(p: &mut Painter, st: &State, key: &str, w: f32, h: f32) {
    let mut ui = Ui::new(p, st, Ctx { apps: 0, monitor: st.monitor, w, h, docked: false });
    let c = ui.c;
    let q = ui.p.area().inset(2.0, 2.0);
    ui.p.fill(q, 16.0, if c.dark { smooth_core::color::rgb(0x28282f).alpha(0.94) } else { smooth_core::color::rgb(0xf6f6fa).alpha(0.95) });
    ui.p.stroke(q, 16.0, 1.2, c.accent.alpha(0.75));
    if let Some(fid) = folder_id(key) {
        if let Some(f) = folders(st).iter().find(|f| f.id == fid) {
            let box_r = rect(q.cx() - 22.0, q.y + 10.0, 44.0, 44.0);
            ui.p.fill(box_r, 12.0, c.card);
            ui.p.stroke(box_r, 12.0, 1.0, c.line);
            if f.apps.is_empty() {
                ui.p.icon(g::FOLDER, box_r, 18.0, c.dim);
            } else {
                for (idx, app_id) in f.apps.iter().take(4).enumerate() {
                    let col = (idx % 2) as f32;
                    let row = (idx / 2) as f32;
                    let icon_r = rect(box_r.x + 5.0 + col * 19.0, box_r.y + 5.0 + row * 19.0, 15.0, 15.0);
                    let ikey = st.cfg.bar.icons.get(app_id).map_or(app_id.as_str(), |s| s.as_str());
                    ui.picture(&IconRef::App(ikey.into()), icon_r);
                }
            }
            ui.center(&f.name, rect(q.x + 5.0, q.bottom() - 26.0, q.w - 10.0, 20.0), 12.0, 500, c.text);
        }
    } else {
        let name = st.app_name(key);
        let ikey = st.cfg.bar.icons.get(key).map_or(key, |s| s.as_str());
        ui.picture(&IconRef::App(ikey.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
        ui.center(&name, rect(q.x + 5.0, q.bottom() - 26.0, q.w - 10.0, 20.0), 12.0, 500, c.text);
    }
    ui.out = Default::default();
}

/// Resolve what happens if the dragged Start tile is released at `(x, y)` (in screen DIPs).
pub fn resolve_drop(key: &str, from_folder: Option<&str>, tiles: &[(String, Rect)], back_rect: Option<Rect>, body_rect: Option<Rect>, x: f32, y: f32) -> Option<StartDrop> {
    let from_idx = tiles.iter().position(|(k, _)| k == key);
    let move_target = |to: usize| {
        if from_idx.is_some_and(|f| to == f || to == f + 1) {
            None
        } else {
            Some(StartDrop::Move(to))
        }
    };
    if from_folder.is_some() {
        let above_grid = tiles.first().is_some_and(|(_, r)| y < r.y - 4.0);
        let outside = body_rect.is_some_and(|b| !b.contains(x, y));
        if back_rect.is_some_and(|r| r.inset(-10.0, -8.0).contains(x, y)) || above_grid || outside {
            return Some(StartDrop::OutOfFolder);
        }
        for (i, (tk, r)) in tiles.iter().enumerate() {
            let hit = r.inset(-4.0, -3.0);
            if hit.contains(x, y) {
                if tk == key {
                    return None;
                }
                return move_target(if x < hit.cx() { i } else { i + 1 });
            }
        }
        if let Some((_, last)) = tiles.last() {
            if y >= last.y && y <= last.bottom() + TILE * 0.5 && x >= last.right() - 8.0 {
                return move_target(tiles.len());
            }
        }
        return None;
    }

    let dragging_folder = folder_id(key).is_some();
    for (i, (tk, r)) in tiles.iter().enumerate() {
        let hit = r.inset(-4.0, -3.0);
        if hit.contains(x, y) {
            if tk == key {
                return None;
            }
            let rel_x = (x - hit.x) / hit.w.max(1.0);
            let rel_y = (y - hit.y) / hit.h.max(1.0);
            if !dragging_folder {
                if let Some(fid) = folder_id(tk) {
                    if (0.175..=0.825).contains(&rel_x) {
                        return Some(StartDrop::IntoFolder(fid.to_string()));
                    }
                } else if (0.24..=0.76).contains(&rel_x) && (0.10..=0.88).contains(&rel_y) {
                    return Some(StartDrop::MergeApps(tk.clone()));
                }
            }
            return move_target(if rel_x < 0.5 { i } else { i + 1 });
        }
    }
    if let Some((_, last)) = tiles.last() {
        if y >= last.y - 6.0 && y <= last.bottom() + 12.0 && x >= last.right() - 4.0 && body_rect.is_none_or(|b| x <= b.right()) {
            return move_target(tiles.len());
        }
    }
    None
}

fn reorder_entry(list: &mut Vec<String>, key: &str, to: usize) -> bool {
    let Some(from) = list.iter().position(|x| x == key) else { return false };
    let mut dst = to.min(list.len());
    if dst == from || dst == from + 1 {
        return false;
    }
    let item = list.remove(from);
    if from < dst {
        dst -= 1;
    }
    list.insert(dst.min(list.len()), item);
    true
}

/// Apply a completed Start drag-and-drop operation to `pins` and `folders`.
/// Returns `(changed, close_folder)`.
pub fn apply_drop(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>, drag: &StartDrag, default_folder_name: &str) -> (bool, bool) {
    let Some(target) = &drag.target else { return (false, false) };
    match (&drag.from_folder, target) {
        (None, StartDrop::Move(to)) => (reorder_entry(pins, &drag.key, *to), false),
        (Some(fid), StartDrop::Move(to)) => {
            let Some(f) = folders.iter_mut().find(|f| f.id == *fid) else { return (false, false) };
            (reorder_entry(&mut f.apps, &drag.key, *to), false)
        }
        (None, StartDrop::IntoFolder(fid)) => {
            if folder_id(&drag.key).is_some() {
                return (false, false);
            }
            let Some(f) = folders.iter_mut().find(|f| f.id == *fid) else { return (false, false) };
            pins.retain(|p| p != &drag.key);
            if !f.apps.iter().any(|a| a == &drag.key) {
                f.apps.push(drag.key.clone());
            }
            (true, false)
        }
        (None, StartDrop::MergeApps(other)) => {
            if folder_id(&drag.key).is_some() || folder_id(other).is_some() || drag.key == *other {
                return (false, false);
            }
            if !pins.iter().any(|p| p == other) {
                return (false, false);
            }
            let mut n = folders.len() + 1;
            let id = loop {
                let candidate = format!("f{n}");
                if !folders.iter().any(|f| f.id == candidate) {
                    break candidate;
                }
                n += 1;
            };
            let key = folder_key(&id);
            pins.retain(|p| p != &drag.key);
            if let Some(pos) = pins.iter().position(|p| p == other) {
                pins[pos] = key;
            } else {
                pins.push(key);
            }
            folders.push(StartFolder { id, name: default_folder_name.to_string(), apps: vec![other.clone(), drag.key.clone()] });
            (true, false)
        }
        (Some(fid), StartDrop::OutOfFolder) => {
            let Some(fidx) = folders.iter().position(|f| f.id == *fid) else { return (false, false) };
            let before = folders[fidx].apps.len();
            folders[fidx].apps.retain(|a| a != &drag.key);
            if folders[fidx].apps.len() == before {
                return (false, false);
            }
            let fkey = folder_key(fid);
            let empty = folders[fidx].apps.is_empty();
            if empty {
                folders.remove(fidx);
                if let Some(pos) = pins.iter().position(|p| *p == fkey) {
                    pins[pos] = drag.key.clone();
                } else if !pins.contains(&drag.key) {
                    pins.push(drag.key.clone());
                }
                (true, true)
            } else {
                if !pins.contains(&drag.key) {
                    let at = pins.iter().position(|p| *p == fkey).map_or(pins.len(), |p| p + 1);
                    pins.insert(at, drag.key.clone());
                }
                (true, false)
            }
        }
        _ => (false, false),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn row_tiles(keys: &[&str]) -> Vec<(String, Rect)> {
        keys.iter().enumerate().map(|(i, k)| (k.to_string(), rect(i as f32 * TILE, 30.0, TILE, TILE))).collect()
    }

    #[test]
    fn drag_app_onto_app_merges_into_new_folder() {
        let tiles = row_tiles(&["a", "b", "c"]);
        let target = resolve_drop("a", None, &tiles, None, None, TILE + TILE * 0.5, 30.0 + TILE * 0.5);
        assert_eq!(target, Some(StartDrop::MergeApps("b".into())));
        let mut pins = vec!["a".into(), "b".into(), "c".into()];
        let mut folders = vec![];
        let drag = StartDrag { key: "a".into(), from_folder: None, target };
        let (changed, close) = apply_drop(&mut pins, &mut folders, &drag, "New folder");
        assert!(changed && !close);
        assert_eq!(pins, vec!["folder:f1", "c"]);
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].apps, vec!["b", "a"]);
    }

    #[test]
    fn drag_app_onto_edge_reorders_without_merging() {
        let tiles = row_tiles(&["a", "b", "c"]);
        let target = resolve_drop("a", None, &tiles, None, None, 2.0 * TILE + TILE * 0.9, 30.0 + TILE * 0.5);
        assert_eq!(target, Some(StartDrop::Move(3)));
        let mut pins = vec!["a".into(), "b".into(), "c".into()];
        let mut folders = vec![];
        let drag = StartDrag { key: "a".into(), from_folder: None, target };
        let (changed, _) = apply_drop(&mut pins, &mut folders, &drag, "New folder");
        assert!(changed);
        assert_eq!(pins, vec!["b", "c", "a"]);
        assert!(folders.is_empty());
    }

    #[test]
    fn drag_app_into_existing_folder_and_back_out() {
        let tiles = row_tiles(&["a", "folder:f1", "c"]);
        let into = resolve_drop("a", None, &tiles, None, None, TILE + TILE * 0.5, 30.0 + TILE * 0.5);
        assert_eq!(into, Some(StartDrop::IntoFolder("f1".into())));
        // Dragging a folder over an app only reorders, never merges.
        let folder_over_app = resolve_drop("folder:f1", None, &tiles, None, None, 2.0 * TILE + TILE * 0.6, 30.0 + TILE * 0.5);
        assert_eq!(folder_over_app, Some(StartDrop::Move(3)));

        let mut pins = vec!["a".into(), "folder:f1".into(), "c".into()];
        let mut folders = vec![StartFolder { id: "f1".into(), name: "Work".into(), apps: vec!["x".into()] }];
        let (changed, _) = apply_drop(&mut pins, &mut folders, &StartDrag { key: "a".into(), from_folder: None, target: into }, "New folder");
        assert!(changed);
        assert_eq!(pins, vec!["folder:f1", "c"]);
        assert_eq!(folders[0].apps, vec!["x", "a"]);

        // Drag "a" out of folder, then drag "x" out (emptying and removing the folder).
        let out_a = apply_drop(&mut pins, &mut folders, &StartDrag { key: "a".into(), from_folder: Some("f1".into()), target: Some(StartDrop::OutOfFolder) }, "New folder");
        assert_eq!(out_a, (true, false));
        assert_eq!(pins, vec!["folder:f1", "a", "c"]);
        let out_x = apply_drop(&mut pins, &mut folders, &StartDrag { key: "x".into(), from_folder: Some("f1".into()), target: Some(StartDrop::OutOfFolder) }, "New folder");
        assert_eq!(out_x, (true, true));
        assert_eq!(pins, vec!["x", "a", "c"]);
        assert!(folders.is_empty());
    }
}
