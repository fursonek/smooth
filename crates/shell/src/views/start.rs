//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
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

/// The companion only joins Start on a screen wide enough for both, and
/// only while a phone is actually connected.
fn show_phone(st: &State, ctx: Ctx) -> bool {
    st.cfg.search.phone_link && st.phone.connected && !searching(st) && ctx.w >= 940.0
}

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    }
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
    let list = 30.0
        + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE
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
    // Short tips only: the pane sits at Start's right edge, where a long
    // tooltip would run past the panel and get clipped.
    let actions = [(g::PHONE, tr("Calls"), &p.calls_url), (g::MESSAGE, tr("Messages"), &p.messages_url), (g::PICTURE, tr("Photos"), &p.photos_url), (g::SHARE, tr("Send files"), &p.files_url)];
    for (row_idx, pair) in actions.chunks(2).enumerate() {
        if row_idx > 0 {
            a.cut_top(8.0);
        }
        let row = a.cut_top(58.0);
        for ((gl, label, url), cell) in pair.iter().zip(row.columns(2, 8.0)) {
            ui.card(cell);
            let sp = ui.spot(cell, label, 14.0, Act::Url((*url).clone()));
            sp.tip = Some((*label).into());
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
        if !item.tip.is_empty() && item.tip.chars().count() <= 48 {
            sp.tip = Some(item.tip.clone());
        }
        let mut r = row.inset(6.0, 0.0);
        let thumb_r = r.cut_left(34.0).center(34.0, 34.0);
        if let Some(bmp) = &item.thumb {
            ui.p.image(bmp, thumb_r, if item.round { 17.0 } else { 8.0 }, 1.0);
        } else {
            ui.p.fill(thumb_r, if item.round { 17.0 } else { 8.0 }, c.track);
            let gl = match item.kind {
                smooth_core::phone::RecentKind::Message => g::MESSAGE,
                smooth_core::phone::RecentKind::Call => g::PHONE,
                smooth_core::phone::RecentKind::Photo => g::PICTURE,
                smooth_core::phone::RecentKind::Other => g::MOBILE,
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

fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    ui.spot(q, &name, 16.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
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
    if !listed(st).is_empty() {
        ui.text(tr("All apps"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    }
    for row in listed(st).chunks(COLS) {
        for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, &app.id);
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
