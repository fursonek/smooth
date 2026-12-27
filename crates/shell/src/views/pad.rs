//! Launchpad: the apps and folders in Start, an open folder, and the list to choose apps from.
use super::start::{tile, TILE};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Bitmap;
use smooth_core::i18n::tr;
use smooth_core::pad::{self, Drop, Folder, Held, Item};
use smooth_core::{rect, Rect};
use std::rc::Rc;

/// How wide a place is, in a folder and in Start.
const CELL: f32 = 98.0;
const WIDE: f32 = 604.0 / 6.0;
const TITLE: f32 = 44.0;
/// The list of all apps.
const ROW: f32 = 44.0;
/// The picture of a folder.
const BOX: f32 = 46.0;

pub fn on(st: &State) -> bool {
    st.cfg.search.launchpad
}
/// Whether it opens in the middle of the screen.
pub fn middle(st: &State) -> bool {
    on(st) && st.cfg.search.pad_middle
}
/// How much bigger everything in it is: there is room for that in the middle.
pub fn unit(st: &State) -> f32 {
    if middle(st) {
        1.3
    } else {
        1.0
    }
}
/// How far from the middle of a tile letting go means "together with this one".
pub fn near(st: &State) -> f32 {
    26.0 * unit(st)
}
/// The panel in the middle: a part of the screen, not much wider than high on a very wide one.
pub fn share(st: &State, ctx: Ctx) -> (f32, f32) {
    let (w, h) = st.cfg.search.pad_size.share();
    let h = (ctx.h * h).max(480.0).min(ctx.h - 24.0);
    ((ctx.w * w).max(560.0).min(h * 2.0).min(ctx.w - 24.0).round(), h.round())
}
/// How many go next to each other. A small screen has less room than was asked for.
pub fn columns(st: &State, ctx: Ctx) -> usize {
    if middle(st) {
        return (((share(st, ctx).0 - 36.0) / (WIDE * unit(st))) as usize).max(4);
    }
    st.cfg.search.pad_size.grid().0.min(((ctx.w - 60.0) / WIDE) as usize).max(4)
}
/// The width of all of them.
pub fn width(st: &State, ctx: Ctx) -> f32 {
    (columns(st, ctx) as f32 * WIDE).round()
}
fn across(st: &State, ctx: Ctx) -> usize {
    st.cfg.search.pad_size.folder().0.min(((ctx.w - 52.0) / (CELL * unit(st))) as usize).max(3)
}
fn row(st: &State) -> f32 {
    (TILE * unit(st)).round()
}
/// What is in it: the user's choice, or else what was pinned in Start before.
pub fn items(st: &State) -> Vec<Item> {
    match &st.cfg.search.pad {
        Some(v) => v.clone(),
        None => {
            let mut v = super::start::pinned(st).into_iter().map(Item::App).collect();
            pad::tidy(&mut v);
            v
        }
    }
}
fn folder(st: &State, at: usize) -> Option<Folder> {
    match items(st).into_iter().nth(at) {
        Some(Item::Folder(f)) => Some(f),
        _ => None,
    }
}
fn called(f: &Folder) -> &str {
    if f.name.is_empty() {
        tr("Folder")
    } else {
        &f.name
    }
}
pub fn folder_name(st: &State, at: usize) -> String {
    folder(st, at).map_or(String::new(), |f| called(&f).to_string())
}
/// The apps to choose from, the best match first.
pub fn found(st: &State) -> Vec<&smooth_platform::apps::App> {
    let q = st.draft(Field::PadFind).trim();
    if q.is_empty() {
        return st.apps.iter().collect();
    }
    let mut v: Vec<_> = st.apps.iter().filter_map(|a| Some((smooth_core::search::score(q, &a.name)?, a))).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.len().cmp(&b.1.name.len())));
    v.into_iter().map(|x| x.1).collect()
}

pub fn height(st: &State, ctx: Ctx) -> f32 {
    34.0 + items(st).len().div_ceil(columns(st, ctx)).max(1) as f32 * row(st)
}
/// So much of it is seen without scrolling.
pub fn seen(st: &State, ctx: Ctx) -> f32 {
    34.0 + items(st).len().div_ceil(columns(st, ctx)).clamp(1, st.cfg.search.pad_size.grid().1) as f32 * row(st)
}

fn icon(st: &State, id: &str) -> IconRef {
    IconRef::App(st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str()).into())
}
/// One place of the grid. What is on the pointer leaves a hollow.
fn place(ui: &mut Ui, r: Rect, held: &Held, draw: impl FnOnce(&mut Ui)) {
    if ui.st.pad_held.as_ref().is_some_and(|h| h.0 == *held) {
        let q = r.inset(4.0, 3.0);
        let k = unit(ui.st);
        ui.p.fill(rect(q.cx() - 20.0 * k, q.y + 12.0 * k, 40.0 * k, 40.0 * k), 12.0 * k, ui.c.well);
        ui.spot(q, "", 16.0, Act::None).glow = None;
    } else {
        draw(ui);
    }
    if let Some(s) = ui.out.spots.last_mut() {
        s.carry = Some(held.clone());
    }
}
fn app(ui: &mut Ui, r: Rect, id: &str) {
    place(ui, r, &Held::App(id.into()), |ui| {
        tile(ui, r, id);
        if let Some(s) = ui.out.spots.last_mut() {
            s.alt = Act::Open(What::Menu(Menu::PadApp(id.into())));
        }
    });
}
fn closed(ui: &mut Ui, r: Rect, at: usize, f: &Folder) {
    place(ui, r, &Held::Folder(at), |ui| {
        let q = r.inset(4.0, 3.0);
        let name = called(f);
        let s = ui.spot(q, name, 16.0, Act::Open(What::Menu(Menu::Folder(at))));
        s.alt = Act::Open(What::Menu(Menu::PadFolder(at)));
        let k = unit(ui.st);
        let b = box_of(ui.st, q);
        ui.p.fill(b, 14.0 * k, ui.c.raised);
        ui.p.stroke(b.inset(0.5, 0.5), 14.0 * k - 0.5, 1.0, ui.c.line);
        for (i, id) in f.apps.iter().take(4).enumerate() {
            let (x, y) = ((i % 2) as f32, (i / 2) as f32);
            ui.picture(&icon(ui.st, id), rect(b.x + (5.0 + x * 19.0) * k, b.y + (5.0 + y * 19.0) * k, 17.0 * k, 17.0 * k));
        }
        ui.center(name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
    });
}
/// The picture of a folder within its tile.
pub fn box_of(st: &State, q: Rect) -> Rect {
    let k = unit(st);
    rect(q.cx() - BOX * k / 2.0, q.y + 9.0 * k, BOX * k, BOX * k)
}
/// The line where it would go in.
fn gap(ui: &mut Ui, cells: &[Rect], at: usize) {
    let (x, r) = match (cells.get(at), cells.last()) {
        (Some(r), _) => (r.x, r),
        (None, Some(r)) => (r.right(), r),
        _ => return,
    };
    let x = x.clamp(1.5, ui.p.area().w - 1.5);
    ui.p.fill(rect(x - 1.5, r.y + 12.0, 3.0, r.h - 38.0), 1.5, ui.c.accent);
}

/// The part of Start below the recent files.
pub fn grid(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.text("Launchpad", a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    let v = items(st);
    if v.is_empty() {
        let r = a.cut_top(row(st));
        let say = tr("Right-click to add apps");
        ui.empty(r, g::APPS, say, "");
        ui.spot(r, say, 16.0, Act::Open(What::Menu(Menu::PadAdd(None)))).alt = Act::Open(What::Menu(Menu::Pad));
        return;
    }
    let cols = columns(st, ui.ctx);
    let mut cells = vec![];
    for (n, line) in v.chunks(cols).enumerate() {
        for ((k, i), r) in line.iter().enumerate().zip(a.cut_top(row(st)).columns(cols, 0.0)) {
            match i {
                Item::App(id) => app(ui, r, id),
                Item::Folder(f) => closed(ui, r, n * cols + k, f),
            }
            cells.push(r);
        }
    }
    match st.pad_held.as_ref().and_then(|h| h.1) {
        Some(Drop::Gap(at)) => gap(ui, &cells, at),
        Some(Drop::Into(at)) => ui.out.ring = cells.get(at).map(|r| (r.inset(4.0, 3.0), 16.0)),
        _ => {}
    }
}

pub fn size(st: &State, ctx: Ctx, m: &Menu) -> (f32, f32) {
    match m {
        Menu::Folder(at) => {
            let cols = across(st, ctx);
            let rows = folder(st, *at).map_or(1, |f| f.apps.len().div_ceil(cols)).clamp(1, st.cfg.search.pad_size.folder().1) as f32;
            (cols as f32 * CELL * unit(st) + 28.0, (14.0 + TITLE + 6.0 + rows * row(st) + 12.0).min(ctx.h - 24.0))
        }
        _ => (380.0f32.min(ctx.w - 24.0), 520.0f32.min(ctx.h - 24.0)),
    }
}
pub fn draw(ui: &mut Ui, m: &Menu) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(14.0, 14.0);
    match m {
        Menu::Folder(at) => {
            let Some(f) = folder(st, *at) else { return };
            let top = a.cut_top(TITLE - 6.0);
            let writing = st.field == Some(Field::Folder);
            if writing {
                ui.p.fill(top, 13.0, c.well);
            }
            let w = (ui.p.measure(if writing { st.draft(Field::Folder) } else { called(&f) }, 16.0, 400) + 12.0).clamp(60.0, top.w - 24.0);
            ui.spot(top, tr("Rename"), 13.0, Act::Field(Field::Folder)).role = Role::Field;
            // In the middle, like the names below.
            ui.edit(rect(top.cx() - w / 2.0, top.y, w, top.h), Field::Folder, tr("Folder"), 16.0);
            a.cut_top(6.0);
            let a = rect(a.x, a.y, a.w, a.h + 2.0);
            ui.out.body = Some((a, f.apps.len().div_ceil(across(st, ui.ctx)) as f32 * row(st)));
        }
        _ => {
            let into = match m {
                Menu::PadAdd(Some(at)) => folder(st, *at).map(|_| *at),
                _ => None,
            };
            if let Some(at) = into {
                // Which folder they go into.
                let name = folder_name(st, at);
                let w = ui.p.measure(&name, 14.0, 600) + 26.0;
                let mut top = a.cut_top(30.0).center(w.min(a.w), 22.0);
                ui.p.icon(g::FOLDER, top.cut_left(18.0), 14.0, c.accent);
                top.cut_left(7.0);
                ui.text(&name, top, 14.0, 600, c.text);
                a.cut_top(4.0);
            }
            ui.button(a.cut_bottom(36.0), Some(g::FOLDER), tr("Choose a file…"), Kind::Normal, Act::PadBrowse(into));
            a.cut_bottom(8.0);
            ui.field(a.cut_top(42.0), Field::PadFind, tr("Find an app"), Some(g::SEARCH), 14.0);
            a.cut_top(8.0);
            let n = found(st).len();
            if n == 0 {
                ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::PadFind));
            } else {
                ui.out.body = Some((a, n as f32 * ROW));
            }
        }
    }
}
pub fn body(ui: &mut Ui, m: &Menu) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if let Menu::Folder(at) = m {
        let Some(f) = folder(st, *at) else { return };
        let mut cells = vec![];
        let cols = across(st, ui.ctx);
        for line in f.apps.chunks(cols) {
            for (id, r) in line.iter().zip(a.cut_top(row(st)).columns(cols, 0.0)) {
                app(ui, r, id);
                cells.push(r);
            }
        }
        if let Some((_, Some(Drop::Inside(f, to)))) = &st.pad_held {
            if f == at {
                gap(ui, &cells, *to);
            }
        }
        return;
    }
    let v = items(st);
    let into = match m {
        Menu::PadAdd(Some(at)) => folder(st, *at),
        _ => None,
    };
    for x in found(st) {
        let q = a.cut_top(ROW).inset(0.0, 1.0);
        let there = match &into {
            Some(f) => f.apps.contains(&x.id),
            None => pad::has(&v, &x.id),
        };
        ui.spot(q, &x.name, 12.0, Act::PadToggle(x.id.clone())).role = Role::Toggle(there);
        let mut r = q.inset(10.0, 0.0);
        ui.picture(&icon(st, &x.id), r.cut_left(28.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let mark = r.cut_right(24.0).center(20.0, 20.0);
        if there {
            ui.p.circle(mark.cx(), mark.cy(), 10.0, c.accent);
            ui.p.icon(g::CHECK, mark, 11.0, c.on_accent);
        } else {
            ui.p.icon(g::ADD, mark, 13.0, c.dim);
        }
        r.cut_right(8.0);
        ui.text(&x.name, r, 13.0, 400, c.text);
    }
}

/// What hangs on the pointer while it is moved.
pub fn picture(st: &State, h: &Held) -> Option<Rc<Bitmap>> {
    let one = |id: &str| match icon(st, id) {
        IconRef::App(k) => st.icon(&k),
        _ => None,
    };
    let at = match h {
        Held::App(id) => return one(id),
        Held::Folder(at) => *at,
    };
    const S: usize = 96;
    const M: usize = 36;
    let mut out = vec![0u8; S * S * 4];
    // The box: a third of white, with round corners.
    let q = 28.0f32;
    for y in 0..S {
        for x in 0..S {
            let far = |v: usize| (q - v as f32 - 0.5).max(v as f32 + 0.5 - (S as f32 - q)).max(0.0);
            let inside = (q + 0.5 - far(x).hypot(far(y))).clamp(0.0, 1.0);
            out[(y * S + x) * 4..][..4].fill((84.0 * inside) as u8);
        }
    }
    for (i, b) in folder(st, at)?.apps.iter().take(4).enumerate().filter_map(|(i, id)| Some((i, one(id)?))) {
        let (left, top) = (10 + i % 2 * 40, 10 + i / 2 * 40);
        shrink(&b, M, |x, y, p| {
            let to = &mut out[((top + y) * S + left + x) * 4..][..4];
            for k in 0..4 {
                to[k] = (p[k] as u32 + to[k] as u32 * (255 - p[3] as u32) / 255).min(255) as u8;
            }
        });
    }
    Some(Bitmap::new(S as u32, S as u32, out))
}
/// A picture in a square of `m` pixels, each the mean of those it stands for.
fn shrink(b: &Bitmap, m: usize, mut put: impl FnMut(usize, usize, [u8; 4])) {
    let (w, h) = (b.w as usize, b.h as usize);
    if w == 0 || h == 0 {
        return;
    }
    for y in 0..m {
        for x in 0..m {
            let (x0, y0) = (x * w / m, y * h / m);
            let (x1, y1) = (((x + 1) * w / m).max(x0 + 1), ((y + 1) * h / m).max(y0 + 1));
            let mut sum = [0u32; 4];
            for v in y0..y1 {
                for u in x0..x1 {
                    for (s, p) in sum.iter_mut().zip(&b.bgra[(v * w + u) * 4..][..4]) {
                        *s += *p as u32;
                    }
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as u32;
            put(x, y, sum.map(|s| (s / n) as u8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam"].iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn it_begins_with_the_pins() {
        let mut st = state();
        st.cfg.bar.start_pins = Some(vec!["steam".into(), "notion".into()]);
        assert_eq!(items(&st), [Item::App("steam".into()), Item::App("notion".into())]);
        st.cfg.search.pad = Some(vec![]);
        assert!(items(&st).is_empty(), "emptied on purpose");
    }
    #[test]
    fn apps_are_found_by_name() {
        let mut st = state();
        assert_eq!(found(&st).len(), 3);
        st.drafts.insert(Field::PadFind, smooth_core::edit::TextBox::new("not"));
        assert_eq!(found(&st).iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["notion", "notepad"]);
    }
    #[test]
    fn a_bigger_one_takes_more_of_the_screen() {
        use smooth_core::config::PadSize;
        let mut st = state();
        (st.cfg.search.launchpad, st.cfg.search.pad_middle) = (true, true);
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1229.0, 691.0), (3440.0, 1440.0), (1080.0, 1920.0)] {
            let ctx = Ctx { apps: 0, monitor: 0, w, h };
            let mut last = (0.0, 0.0);
            for size in [PadSize::Normal, PadSize::Large, PadSize::Larger, PadSize::Largest] {
                st.cfg.search.pad_size = size;
                let s = crate::views::start::size(&st, ctx);
                assert!(s.0 >= last.0 && s.1 >= last.1 && s != last, "{size:?} on {w}x{h}: {s:?} after {last:?}");
                assert!(s.0 <= w - 24.0 && s.1 <= h - 24.0);
                last = s;
                st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("x"));
                assert_eq!(crate::views::start::size(&st, ctx), s, "it does not jump while searching");
                st.drafts.clear();
            }
        }
    }
    #[test]
    fn menus_offer_launchpad_only_when_it_is_on() {
        let mut st = state();
        let offers = |st: &State| crate::search::with_app(st, "steam")[1].iter().any(|m| matches!(&m.2, Act::PadToggle(id) if id == "steam"));
        assert!(!offers(&st));
        st.cfg.search.launchpad = true;
        assert!(offers(&st));
    }
    #[test]
    fn a_folder_has_a_picture_of_its_own() {
        let mut st = state();
        st.cfg.search.pad = Some(vec![Item::Folder(Folder { name: String::new(), apps: vec!["steam".into()] })]);
        st.icons.borrow_mut().insert("steam".into(), Some(Bitmap::new(2, 2, [0, 0, 255, 255].repeat(4))));
        let b = picture(&st, &Held::Folder(0)).unwrap();
        let at = |x: usize, y: usize| &b.bgra[(y * 96 + x) * 4..][..4];
        assert_eq!((at(0, 0), at(20, 20), at(70, 70)), (&[0, 0, 0, 0][..], &[0, 0, 255, 255][..], &[84, 84, 84, 84][..]));
        assert!(picture(&st, &Held::Folder(5)).is_none());
    }
}
