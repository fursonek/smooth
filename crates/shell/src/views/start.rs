//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::apps::{self, AppInfo, Category};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
const PILL_H: f32 = 30.0;
const PILL_GAP: f32 = 6.0;
const HEAD: f32 = 34.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    let mut v = match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    };
    v.retain(|id| !st.cfg.search.hidden_apps.iter().any(|h| h == id));
    v
}

fn app_infos(st: &State) -> Vec<AppInfo<'_>> {
    st.apps.iter().map(|a| AppInfo { id: &a.id, name: &a.name, target: &a.target, remove: &a.remove }).collect()
}

/// Visible apps grouped by category, omitting empty categories.
fn groups(st: &State) -> (Vec<usize>, Vec<(Category, Vec<usize>)>) {
    if !st.cfg.search.all_apps {
        return (vec![], vec![]);
    }
    let infos = app_infos(st);
    let vis = apps::visible(&infos, st.cfg.search.installed_only, &st.cfg.search.hidden_apps);
    let grouped = if st.cfg.search.grouped { apps::grouped(&infos, &vis) } else { vec![] };
    (vis, grouped)
}

fn category_name(c: Category) -> &'static str {
    match c {
        Category::All => tr("All"),
        Category::Creative => tr("Creative"),
        Category::Browsers => tr("Browsers"),
        Category::Social => tr("Social"),
        Category::Dev => tr("Dev"),
        Category::Work => tr("Work"),
        Category::Games => tr("Games"),
        Category::Tools => tr("Tools"),
        Category::Other => tr("Other"),
    }
}

fn active_category(st: &State, g: &[(Category, Vec<usize>)]) -> Category {
    if st.start_cat != Category::All && g.iter().any(|(c, _)| *c == st.start_cat) {
        st.start_cat
    } else {
        Category::All
    }
}

fn pill_categories(g: &[(Category, Vec<usize>)]) -> Vec<Category> {
    if g.len() <= 1 {
        return vec![];
    }
    let mut out = Vec::with_capacity(g.len() + 1);
    out.push(Category::All);
    out.extend(g.iter().map(|(c, _)| *c));
    out
}

/// Lays out wrapped filter pills inside `max_w`, returning `(category, relative rect)` and total height.
fn layout_pills(cats: &[Category], max_w: f32, measure: impl Fn(&str) -> f32) -> (Vec<(Category, Rect)>, f32) {
    if cats.is_empty() {
        return (vec![], 0.0);
    }
    let mut out = Vec::with_capacity(cats.len());
    let (mut x, mut y) = (0.0f32, 0.0f32);
    for &cat in cats {
        let w = (measure(category_name(cat)) + 24.0).ceil().min(max_w);
        if x > 0.0 && x + w > max_w {
            x = 0.0;
            y += PILL_H + PILL_GAP;
        }
        out.push((cat, rect(x, y, w, PILL_H)));
        x += w + PILL_GAP;
    }
    (out, y + PILL_H)
}

fn in_system(st: &State) -> bool {
    st.cfg.search.system_apps && st.start_system
}

fn system_list(st: &State) -> Vec<usize> {
    let infos = app_infos(st);
    apps::system_apps(&infos, &st.cfg.search.hidden_apps)
}

fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    let w = 640.0f32.min(ctx.w - 24.0);
    let inner_w = w - 2.0 * PAD;
    let (vis, g) = groups(st);
    let cats = pill_categories(&g);
    let (_, pills_h) = layout_pills(&cats, inner_w, |s| sh.measure(s, 12.5, 600, None).0);
    let pills_block = if pills_h > 0.0 { pills_h + 10.0 } else { 0.0 };

    // Keep panel height steady across category switches and pin-mode toggles so controls never jump.
    let pins = pinned(st).len().div_ceil(COLS).clamp(1, 2) as f32;
    let recent = if st.cfg.search.recent { st.recent.len().min(6).div_ceil(2) as f32 } else { 0.0 };
    let apps = if vis.is_empty() {
        0.0
    } else if g.len() > 1 {
        HEAD + 2.7 * TILE
    } else {
        HEAD + 2.4 * TILE
    };
    let list = 30.0 + pins * TILE + if recent > 0.0 { HEAD + recent * 48.0 } else { 0.0 } + apps;
    (w, (PAD + 48.0 + 12.0 + pills_block + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

fn body_height(st: &State, vis: &[usize], g: &[(Category, Vec<usize>)], active: Category) -> f32 {
    if in_system(st) {
        let count = system_list(st).len();
        return 30.0 + count.div_ceil(COLS).max(1) as f32 * TILE;
    }
    if active != Category::All {
        let count = g.iter().find(|(c, _)| *c == active).map_or(0, |(_, list)| list.len());
        return 30.0 + count.div_ceil(COLS).max(1) as f32 * TILE;
    }
    let mut h = 0.0;
    let pins = pinned(st);
    if !pins.is_empty() || vis.is_empty() || st.start_pin_mode {
        h += 30.0 + pins.len().div_ceil(COLS).max(1) as f32 * TILE;
    }
    if recent(st) > 0 && !st.start_pin_mode {
        h += HEAD + recent(st).div_ceil(2) as f32 * 48.0;
    }
    if g.len() > 1 {
        for (_, list) in g {
            h += HEAD + list.len().div_ceil(COLS) as f32 * TILE;
        }
    } else if !vis.is_empty() {
        h += HEAD + vis.len().div_ceil(COLS) as f32 * TILE;
    }
    h
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut top = a.cut_top(48.0);
    if !searching(st) {
        let label = if st.start_pin_mode { tr("Done") } else { tr("Pin apps") };
        let pin_btn = if st.start_pin_mode {
            let w = (ui.p.measure(label, 13.0, 600) + 42.0).max(86.0);
            top.cut_right(w)
        } else {
            top.cut_right(48.0)
        };
        top.cut_right(8.0);
        if st.start_pin_mode {
            ui.button(pin_btn, Some(g::CHECK), label, Kind::Primary, Act::StartPinMode).role = Role::Toggle(true);
        } else {
            ui.p.fill(pin_btn, 14.0, c.well);
            ui.p.icon(g::PIN, pin_btn, 16.0, c.dim);
            let s = ui.spot(pin_btn, label, 14.0, Act::StartPinMode);
            s.role = Role::Toggle(false);
            s.tip = Some(label.into());
        }
        if st.cfg.search.system_apps {
            let sys = in_system(st);
            let tabs = [(tr("Apps").to_string(), !sys, Act::StartSystem(false)), (tr("System").to_string(), sys, Act::StartSystem(true))];
            let w = tabs.iter().map(|t| ui.p.measure(&t.0, 12.5, 600) + 26.0).fold(0.0, f32::max) * 2.0;
            ui.segments(top.cut_right(w.min(top.w * 0.44)), &tabs);
            top.cut_right(8.0);
        }
    }
    let long = tr("Search apps, files and the web");
    let placeholder = if ui.p.measure(long, 15.0, 400) + 54.0 <= top.w { long } else { tr("Search") };
    ui.field(top, Field::Search, placeholder, Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }

    let (vis, g) = groups(st);
    let active = active_category(st, &g);
    let cats = pill_categories(&g);
    if !in_system(st) && !cats.is_empty() {
        let (placed, pills_h) = layout_pills(&cats, a.w, |s| ui.p.measure(s, 12.5, 600));
        let strip = a.cut_top(pills_h);
        for (cat, rel) in placed {
            let r = rect(strip.x + rel.x, strip.y + rel.y, rel.w, rel.h);
            let on = cat == active;
            let radius = r.h / 2.0;
            ui.p.fill(r, radius, if on { c.accent } else { c.well });
            let label = category_name(cat);
            ui.center(label, r.inset(6.0, 0.0), 12.5, if on { 600 } else { 400 }, if on { c.on_accent } else { c.dim });
            let s = ui.spot(r, label, radius, Act::StartCategory(cat));
            s.role = Role::Radio(on);
        }
        a.cut_top(10.0);
    }

    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let list = body_height(st, &vis, &g, active);
    ui.out.body = Some((a, list));

    if st.start_pin_mode {
        let hint = foot.cut_left(a.w - 130.0);
        ui.p.icon(g::PIN, rect(hint.x + 2.0, hint.y, 18.0, hint.h), 13.5, c.accent);
        ui.text(tr("Click apps to pin or unpin them"), rect(hint.x + 26.0, hint.y, hint.w - 26.0, hint.h), 12.5, 400, c.dim);
    } else {
        let me = foot.cut_left(260.0);
        let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
        ui.p.fill(pic, 15.0, c.accent);
        let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
        let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
        ui.center(&initial, pic, 13.5, 600, c.on_accent);
        ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
        ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    }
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

fn tile(ui: &mut Ui, r: Rect, section: &str, id: &str, is_pinned: bool) {
    let (st, c) = (ui.st, ui.c);
    let name = st.app_name(id);
    let q = r.inset(4.0, 3.0);
    let label_box = rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0);
    let clipped = ui.p.measure(&name, 12.0, 400) > label_box.w;
    let pic_key = format!("start:{section}:{id}");

    let (act, label) = if st.start_pin_mode {
        let action_label = if is_pinned { tr("Unpin from Start") } else { tr("Pin to Start") };
        (Act::StartPin(id.into(), !is_pinned), format!("{name}, {action_label}"))
    } else {
        (Act::Launch(id.into()), name.clone())
    };
    let s = ui.spot(q, &label, 16.0, act);
    s.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    s.pic = Some(pic_key.clone());
    if st.start_pin_mode {
        s.role = Role::Toggle(is_pinned);
    }
    if clipped {
        s.tip = Some(name.clone());
    }
    if !ui.p.sees(q) {
        return;
    }

    if st.start_pin_mode {
        if is_pinned {
            ui.p.fill(q, 16.0, c.accent.alpha(if c.dark { 0.14 } else { 0.11 }));
            ui.p.stroke(q, 16.0, 1.0, c.accent.alpha(0.45));
        } else {
            ui.p.fill(q, 16.0, c.well);
        }
        let badge = rect(q.right() - 23.0, q.y + 5.0, 18.0, 18.0);
        ui.p.fill(badge, 9.0, if is_pinned { c.accent } else { c.track });
        ui.p.icon(if is_pinned { g::CHECK } else { g::PIN }, badge, 9.5, if is_pinned { c.on_accent } else { c.dim });
    }

    let key = st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    let draw = match st.icon(key) {
        Some(bmp) => Drawn::Icon(bmp, 8.0),
        None => Drawn::Letter(name.clone()),
    };
    ui.out.sprites.push(Sprite { key: pic_key, r: rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0), draw, magnify: false });
    ui.center(&name, label_box, 12.0, 400, c.text);
}

fn section_head(ui: &Ui, r: Rect, title: &str, count: usize) {
    if !ui.p.sees(r) {
        return;
    }
    let mut row = r.inset(6.0, 0.0);
    let w = ui.p.measure(title, 13.0, 600) + 8.0;
    ui.text(title, row.cut_left(w.min(row.w - 28.0)), 13.0, 600, ui.c.dim);
    ui.text(&count.to_string(), row, 12.0, 400, ui.c.faint);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let pins = pinned(st);
    let is_pinned = |id: &str| pins.iter().any(|p| p == id);

    if in_system(st) {
        let sys = system_list(st);
        section_head(ui, a.cut_top(30.0), tr("System"), sys.len());
        for row in sys.chunks(COLS) {
            for (&idx, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                let id = &st.apps[idx].id;
                tile(ui, r, "sys", id, is_pinned(id));
            }
        }
        return;
    }

    let (vis, g) = groups(st);
    let active = active_category(st, &g);

    if active != Category::All {
        if let Some((_, list)) = g.iter().find(|(cat, _)| *cat == active) {
            section_head(ui, a.cut_top(30.0), category_name(active), list.len());
            for row in list.chunks(COLS) {
                for (&idx, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                    let id = &st.apps[idx].id;
                    tile(ui, r, active.key(), id, is_pinned(id));
                }
            }
        }
        return;
    }

    if !pins.is_empty() || vis.is_empty() || st.start_pin_mode {
        ui.text(tr("Pinned"), a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        if pins.is_empty() {
            ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
        }
        for row in pins.chunks(COLS) {
            for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                tile(ui, r, "pin", id, true);
            }
        }
    }

    if recent(st) > 0 && !st.start_pin_mode {
        ui.text(tr("Recent"), a.cut_top(HEAD).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                if !ui.p.sees(r) {
                    continue;
                }
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }

    if g.len() > 1 {
        for (cat, list) in &g {
            section_head(ui, a.cut_top(HEAD), category_name(*cat), list.len());
            for row in list.chunks(COLS) {
                for (&idx, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                    let id = &st.apps[idx].id;
                    tile(ui, r, cat.key(), id, is_pinned(id));
                }
            }
        }
    } else if !vis.is_empty() {
        section_head(ui, a.cut_top(HEAD), tr("Apps"), vis.len());
        for row in vis.chunks(COLS) {
            for (&idx, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                let id = &st.apps[idx].id;
                tile(ui, r, "all", id, is_pinned(id));
            }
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
