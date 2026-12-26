//! Start and search are one panel: typing turns the first into the second. Start has three columns:
//! every app by its first letter, the pinned ones, and whose computer this is.
use super::bar::greeting;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::Edge;
use smooth_core::date::{span, Date};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::apps::App;

const PAD: f32 = 18.0;
const W: f32 = 1060.0;
const H: f32 = 640.0;
const FIELD: f32 = 46.0;
const GAP: f32 = 14.0;
/// The columns at the sides; the pinned apps have the rest.
const LIST: f32 = 246.0;
const ME: f32 = 272.0;
const COLS: usize = 5;
const TILE: f32 = 92.0;
/// An app in the list, and the letter above those that begin with it.
const LINE_H: f32 = 40.0;
const LETTER: f32 = 32.0;
const PICTURE: f32 = 104.0;
/// A heading in the last column, and how many apps are under the second one.
const HEAD: f32 = 28.0;
const APPS: usize = 8;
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
    // It stands on the dock.
    let room = ctx.h - crate::layout::strip(st, Edge::Bottom) - 24.0;
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), (PAD + FIELD + GAP + list + 12.0 + 20.0 + PAD).min(room));
    }
    let list = if listed(st).is_empty() { 0.0 } else { LIST + GAP };
    ((W - LIST - GAP + list).min(ctx.w - 24.0), H.min(room))
}

/// What an app is listed under.
fn letter_of(name: &str) -> String {
    match name.chars().next().map(smooth_core::search::fold) {
        Some(c) if c.is_alphabetic() => c.to_uppercase().collect(),
        _ => "#".into(),
    }
}
/// The apps with the letters in front of the first of each.
fn lines(st: &State) -> Vec<Result<&App, String>> {
    let mut out: Vec<Result<&App, String>> = vec![];
    let mut now = String::new();
    for a in listed(st) {
        let l = letter_of(&a.name);
        if l != now {
            out.push(Err(l.clone()));
            now = l;
        }
        out.push(Ok(a));
    }
    out
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(FIELD);
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(GAP);
    if searching(st) {
        return results(ui, a);
    }
    // In the order of `body`. The list takes a moment after the start.
    if !listed(st).is_empty() {
        let mut list = a.cut_left(LIST.min(a.w * 0.28));
        a.cut_left(GAP);
        ui.text(tr("All apps"), list.cut_top(30.0).inset(10.0, 0.0), 14.0, 600, c.text);
        ui.scrolls(list, lines(st).iter().map(|l| if l.is_ok() { LINE_H } else { LETTER }).sum());
    }
    let side = a.cut_right(ME.min(a.w * 0.42));
    a.cut_right(GAP);
    pins(ui, a);
    let rest = me(ui, side);
    if rest.h > HEAD + LINE_H {
        ui.scrolls(rest, used(st).iter().map(|l| if l.is_ok() { LINE_H } else { HEAD }).sum());
    }
}

fn pins(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.p.fill(r, 18.0, c.card);
    let mut a = r.inset(12.0, 12.0);
    ui.text(tr("Pinned"), a.cut_top(28.0).inset(8.0, 0.0), 14.0, 600, c.text);
    let n = pinned(st).len();
    if n == 0 {
        ui.para(tr("Right-click an app to pin it here"), a.inset(8.0, 6.0), 13.0, c.faint);
    }
    // Into the margin of the card, where the mark is out of the way of the last column.
    a.w += 8.0;
    ui.scrolls(a, n.div_ceil(COLS) as f32 * TILE);
}
fn tiles(ui: &mut Ui) {
    let pins = pinned(ui.st);
    let mut a = ui.p.area();
    a.cut_right(8.0);
    for row in pins.chunks(COLS) {
        for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, id);
        }
    }
}

/// Whose computer this is and how to leave. Returns the room in between, for what was used last.
fn me(ui: &mut Ui, mut a: Rect) -> Rect {
    let (st, c, who) = (ui.st, ui.c, &ui.st.me);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let mut foot = a.cut_bottom(44.0);
    a.cut_bottom(10.0);
    let machine = if who.computer.is_empty() { who.login.clone() } else { format!("{} · {}", who.login, who.computer) };
    let on = format!("{} · {} {}", who.windows, tr("on for"), span(st.up as i64));
    let facts: Vec<String> = [who.mail.clone(), machine, on].into_iter().filter(|s| !s.is_empty()).collect();
    let card = a.cut_top(20.0 + PICTURE + 12.0 + 20.0 + 28.0 + facts.len() as f32 * 19.0 + 16.0);
    ui.p.fill(card, 18.0, c.card);
    ui.spot(card, &format!("{name}. {}", tr("Account settings")), 18.0, Act::Url("ms-settings:yourinfo".into())).detail = facts.join(", ");
    let mut q = card.inset(14.0, 0.0);
    q.cut_top(20.0);
    let pic = q.cut_top(PICTURE).center(PICTURE, PICTURE);
    let face = if who.picture.is_empty() { None } else { st.icon(&format!("{}{}", crate::icons::ME, who.picture)) };
    match face {
        Some(b) => ui.p.image(&b, pic, PICTURE / 2.0, 1.0),
        None => {
            ui.p.fill(pic, PICTURE / 2.0, c.accent);
            let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
            ui.center(&initial, pic, 44.0, 600, c.on_accent);
        }
    }
    ui.p.ring(pic.cx(), pic.cy(), PICTURE / 2.0 + 4.0, 2.0, 1.0, c.accent, c.accent);
    q.cut_top(12.0);
    ui.center(&greeting(st), q.cut_top(20.0), 12.5, 400, c.dim);
    ui.center(name, q.cut_top(28.0), 19.0, 600, c.text);
    for f in &facts {
        ui.center(f, q.cut_top(19.0), 12.0, 400, c.dim);
    }

    ui.p.fill(foot, 14.0, c.card);
    let wide = foot.w / 3.0;
    for (gl, l, act) in [
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
    ] {
        let b = foot.cut_left(wide);
        ui.icon_button(b.inset(4.0, 4.0), gl, l, act).tip = Some(l.into());
    }

    a.cut_top(10.0);
    a
}
type Used = (String, IconRef, Act, Menu);
/// The files opened last and the apps used most today, each under its heading.
fn used(st: &State) -> Vec<Result<Used, &'static str>> {
    // Windows may be told not to remember files.
    let files = if st.cfg.search.recent { &st.recent[..] } else { &[] };
    let files = files.iter().map(|(name, path)| (name.clone(), IconRef::File(path.clone()), Act::Url(path.clone()), Menu::File(path.clone())));
    let apps = st.screen.top(Date::of(st.now), 20).into_iter().filter(|(id, _)| st.apps.iter().any(|a| a.id == *id)).take(APPS);
    let apps = apps.map(|(id, _)| (st.app_name(&id), IconRef::App(id.clone()), Act::Launch(id.clone()), Menu::StartApp(id)));
    let mut out = vec![];
    for (head, list) in [(tr("Recent"), files.collect::<Vec<_>>()), (tr("Used most today"), apps.collect())] {
        if !list.is_empty() {
            out.push(Err(head));
            out.extend(list.into_iter().map(Ok));
        }
    }
    out
}
fn last_used(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for l in used(st) {
        let (name, icon, act, menu) = match l {
            Err(head) => {
                ui.text(head, a.cut_top(HEAD).inset(8.0, 0.0), 14.0, 600, c.text);
                continue;
            }
            Ok(x) => x,
        };
        let mut r = a.cut_top(LINE_H).inset(0.0, 1.0);
        r.cut_right(8.0);
        ui.spot(r, &name, 12.0, act).alt = Act::Open(What::Menu(menu));
        r.cut_left(8.0);
        ui.picture(&icon, r.cut_left(26.0).center(24.0, 24.0));
        r.cut_left(10.0);
        r.cut_right(6.0);
        ui.text(&name, r, 12.5, 400, c.text);
    }
}

fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r.inset(2.0, 3.0);
    ui.spot(q, &name, 14.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    app_picture(ui, id, rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 4.0, q.bottom() - 28.0, q.w - 8.0, 20.0), 12.0, 400, ui.c.text);
}
fn app_picture(ui: &Ui, id: &str, r: Rect) {
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), r);
}

/// The three columns, each scrolled by itself.
pub fn body(ui: &mut Ui, n: usize) {
    match n + listed(ui.st).is_empty() as usize {
        0 => every_app(ui),
        1 => tiles(ui),
        _ => last_used(ui),
    }
}
/// Every app, by its first letter.
fn every_app(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for l in lines(st) {
        match l {
            Err(letter) => ui.text(&letter, a.cut_top(LETTER).inset(12.0, 0.0), 12.5, 600, c.accent),
            Ok(app) => {
                // Clear of the mark that shows how far it is scrolled.
                let mut r = a.cut_top(LINE_H).inset(0.0, 1.0);
                r.cut_right(8.0);
                ui.spot(r, &app.name, 11.0, Act::Launch(app.id.clone())).alt = Act::Open(What::Menu(Menu::StartApp(app.id.clone())));
                r.cut_left(10.0);
                app_picture(ui, &app.id, r.cut_left(26.0).center(26.0, 26.0));
                r.cut_left(12.0);
                r.cut_right(6.0);
                ui.text(&app.name, r, 13.0, 400, c.text);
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

#[cfg(test)]
mod tests {
    #[test]
    fn apps_are_found_under_their_letter() {
        let of = super::letter_of;
        assert_eq!((of("steam"), of("Łazik"), of("7-Zip"), of("")), ("S".into(), "L".into(), "#".into(), "#".into()));
    }
}
