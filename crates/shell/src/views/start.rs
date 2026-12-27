//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::applist;
use smooth_core::color::{Color, Palette};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
const LETTER_HEAD: f32 = 32.0;
const APP_ROW: f32 = 40.0;
const APP_ICON: f32 = 26.0;
const APP_GAP: f32 = 8.0;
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
fn sections(st: &State) -> Vec<applist::Section> {
    applist::sections(listed(st).iter().map(|a| a.name.as_str()))
}
/// Height of the whole All apps list, heading included, for the current column setting.
fn apps_list_height(st: &State) -> f32 {
    if listed(st).is_empty() {
        return 0.0;
    }
    let cols = st.cfg.search.apps_columns.count();
    34.0 + sections(st).iter().map(|s| LETTER_HEAD + s.apps.len().div_ceil(cols) as f32 * APP_ROW).sum::<f32>()
}
/// Which of `#` and `A`–`Z` are present in the current All apps list.
pub fn present_letters(st: &State) -> [bool; 27] {
    let mut out = [false; 27];
    for s in sections(st) {
        if let Some(i) = applist::LETTERS.iter().position(|&l| l == s.letter) {
            out[i] = true;
        }
    }
    out
}
/// The top of a letter's heading inside the scrolled body of Start.
pub fn letter_y(st: &State, target: char) -> f32 {
    let mut y = 30.0 + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE;
    let rec = recent(st);
    if rec > 0 {
        y += 34.0 + rec.div_ceil(2) as f32 * 48.0;
    }
    y += 34.0;
    let cols = st.cfg.search.apps_columns.count();
    for (letter, at) in applist::offsets(&sections(st), LETTER_HEAD, APP_ROW, cols) {
        if letter == target {
            y += at;
            break;
        }
    }
    y
}
/// Background, letter, rule and count colours of the letter headings.
fn heading_style(st: &State, c: Palette) -> (Option<Color>, Color, Color, Color) {
    let Some(bg) = Color::parse(&st.cfg.search.letter_bg) else {
        return (None, c.dim, c.line, c.faint);
    };
    let fg = if bg.luminance() > 0.45 { Color::BLACK.alpha(0.68) } else { Color::WHITE.alpha(0.94) };
    (Some(bg), fg, fg.alpha(0.22), fg.alpha(0.65))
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
    let full = apps_list_height(st);
    let apps = if full == 0.0 { 0.0 } else { full.min(34.0 + LETTER_HEAD + 2.4 * APP_ROW) };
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
    let list = 30.0 + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 } + apps_list_height(st);
    // Room after the last group so that its heading can reach the top like any other.
    let list = if list > a.h {
        let cols = st.cfg.search.apps_columns.count();
        let sections = sections(st);
        let tail = if sections.len() > 1 {
            let last = sections.last().unwrap();
            let last_h = LETTER_HEAD + last.apps.len().div_ceil(cols) as f32 * APP_ROW;
            (a.h - last_h).max(0.0)
        } else {
            0.0
        };
        list + tail
    } else {
        list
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

fn app_item(ui: &mut Ui, r: Rect, app: &smooth_platform::apps::App) {
    let q = r.inset(2.0, 1.0);
    let s = ui.spot(q, &app.name, 9.0, Act::Launch(app.id.clone()));
    s.alt = Act::Open(What::Menu(Menu::StartApp(app.id.clone())));
    let key = ui.st.cfg.bar.icons.get(&app.id).map_or(app.id.as_str(), |s| s.as_str());
    let pic = rect(q.x + 7.0, q.cy() - APP_ICON / 2.0, APP_ICON, APP_ICON);
    ui.picture(&IconRef::App(key.into()), pic);
    ui.text(&app.name, rect(pic.right() + 10.0, q.y, (q.right() - pic.right() - 16.0).max(0.0), q.h), 13.0, 400, ui.c.text);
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
    let cols = st.cfg.search.apps_columns.count();
    let (bg, fg, rule, count_col) = heading_style(st, c);
    for section in sections(st) {
        let head = a.cut_top(LETTER_HEAD);
        let letter = section.letter.to_string();
        if let Some(bg) = bg {
            ui.p.fill(rect(head.x + 2.0, head.y + 2.0, head.w - 4.0, head.h - 4.0), 8.0, bg);
        }
        ui.spot(head, &format!("{} {}", tr("All apps"), letter), 8.0, Act::Open(What::Menu(Menu::StartLetters(section.letter))));
        let h = head.inset(10.0, 0.0);
        ui.text(&letter, rect(h.x, h.y, 22.0, h.h), 13.0, 600, fg);
        let line = h.x + 26.0;
        ui.p.fill(rect(line, head.cy(), (h.right() - 30.0 - line).max(0.0), 1.0), 0.0, rule);
        ui.right(&section.apps.len().to_string(), rect(h.right() - 26.0, h.y, 22.0, h.h), 10.5, 500, count_col);
        for row in section.apps.chunks(cols) {
            let cells = a.cut_top(APP_ROW).columns(cols, APP_GAP);
            for (index, cell) in row.iter().zip(cells) {
                app_item(ui, cell, &listed(st)[*index]);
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
    use super::*;

    fn state(names: &[&str]) -> State {
        let look = smooth_platform::util::SystemLook { dark: false, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(smooth_core::config::Config::default(), look);
        st.apps = names.iter().enumerate().map(|(i, name)| smooth_platform::apps::App { id: format!("app{i}"), name: (*name).into(), ..Default::default() }).collect();
        st
    }

    #[test]
    fn letter_y_follows_headings_and_columns() {
        let mut st = state(&["7-Zip", "Argus", "Ant", "Beta"]);
        let base = 30.0 + TILE + 34.0;
        assert_eq!(letter_y(&st, '#'), base);
        assert_eq!(letter_y(&st, 'A'), base + LETTER_HEAD + APP_ROW);
        assert_eq!(letter_y(&st, 'B'), base + LETTER_HEAD + APP_ROW + LETTER_HEAD + 2.0 * APP_ROW);
        st.cfg.search.apps_columns = smooth_core::config::AppsColumns::Two;
        assert_eq!(letter_y(&st, 'B'), base + LETTER_HEAD + APP_ROW + LETTER_HEAD + APP_ROW);
    }

    #[test]
    fn present_letters_are_only_the_groups_listed() {
        let mut st = state(&["7-Zip", "Argus", "Beta"]);
        let p = present_letters(&st);
        assert!(p[0] && p[1] && p[2] && !p[3]);
        st.cfg.search.all_apps = false;
        assert!(!present_letters(&st).iter().any(|&x| x));
    }
}
