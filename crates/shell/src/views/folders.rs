//! A curved fan of separate icon and label pairs for small folders, a scrollable
//! panel for larger ones. Both use the ordinary panel hit tests and keyboard focus.
use crate::state::*;
use crate::ui::*;
use smooth_compose::{Align, Bitmap, Painter};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::Edge;
use smooth_core::folders::{self, View, FAN_WIDTH, PITCH, ROW};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

pub fn size(st: &State, ctx: Ctx, view: View) -> (f32, f32) {
    let n = st.folder.items.len();
    if matches!(view, View::Fan { .. }) {
        return (FAN_WIDTH, (n + 1) as f32 * PITCH);
    }
    let width = (28. + n.clamp(4, 6) as f32 * 104.).min(ctx.w - 24.).max(100.);
    let rows = n.div_ceil(folders::cols(width)).clamp(1, 4);
    (width, (82. + rows as f32 * ROW).min(ctx.h - 100.).max(100.))
}

pub fn draw(ui: &mut Ui, path: &str, view: View) {
    let st = ui.st;
    if let View::Fan { icons_left: left } = view {
        let n = st.folder.items.len();
        for i in 0..=n {
            let item = st.folder.items.get(i);
            let (name, target) = item.map(|e| (e.name.as_str(), e.path.as_str())).unwrap_or((tr("Open in File Explorer"), path));
            let icon = folders::fan_icon(i, n, left, st.cfg.bar.edge == Edge::Bottom);
            let width = (ui.p.measure(name, 13., 600) + 28.).clamp(64., 198.) + 56.;
            let r = rect(if left { icon.x } else { icon.right() - width }, icon.y, width, icon.h);
            let s = ui.spot(r, name, 14., Act::Url(target.into()));
            s.alt = Act::Open(What::Menu(Menu::File(target.into())));
            s.tip = Some(name.into());
            let draw = Drawn::Fan { name: name.into(), icon: item.and_then(|e| st.icon(&e.path)), left, dir: item.is_some_and(|e| e.dir), index: i, explorer: item.is_none() };
            ui.out.sprites.push(Sprite { key: format!("entry:{i}"), r, draw, magnify: false });
        }
        return;
    }
    let c = ui.c;
    let mut a = ui.p.area();
    if !c.dark {
        ui.p.fill(a, 24., rgb(0xf0f4fb).alpha(0.88));
    }
    let mut head = a.cut_top(66.).inset(16., 0.);
    ui.icon_button(head.cut_right(34.).center(32., 32.), g::CLOSE, tr("Close"), Act::Close);
    let w = ui.p.measure(tr("Open in File Explorer"), 13., 600) + 32.;
    if head.w > w + 145. {
        ui.button(head.cut_right(w).center(w, 32.), None, tr("Open in File Explorer"), Kind::Normal, Act::Url(path.into()));
    } else {
        ui.icon_button(head.cut_right(34.), g::WINDOW, tr("Open in File Explorer"), Act::Url(path.into()));
    }
    ui.picture(&IconRef::File(path.into()), head.cut_left(40.).center(34., 34.));
    head = head.inset(8., 0.);
    ui.text(folders::title(path), rect(head.x, head.y + 10., head.w, 23.), 16., 600, c.text);
    let sub = if st.folder.more {
        tr("Showing the first 4096 items").to_string()
    } else if st.folder.failed {
        tr("Some items could not be read").to_string()
    } else {
        smooth_core::i18n::plural(st.folder.items.len() as u64, "item", "items")
    };
    ui.text(&sub, rect(head.x, head.y + 33., head.w, 20.), 12.5, 400, c.dim);
    ui.p.fill(rect(a.x + 16., a.y, a.w - 32., 1.), 0., c.line);
    a = a.inset(14., 8.);
    if st.folder.items.is_empty() {
        let title = if st.folder.failed { tr("Folder unavailable") } else { tr("This folder is empty") };
        ui.empty(a, g::FOLDER, title, "");
    } else {
        let rows = st.folder.items.len().div_ceil(folders::cols(a.w + 28.));
        ui.out.body = Some((a, rows as f32 * ROW));
    }
}

pub fn body(ui: &mut Ui) {
    let a = ui.p.area();
    let cols = folders::cols(a.w + 28.);
    let w = a.w / cols as f32;
    for (i, entry) in ui.st.folder.items.iter().enumerate() {
        let cell = rect(a.x + (i % cols) as f32 * w, a.y + (i / cols) as f32 * ROW, w, ROW).inset(3., 3.);
        let icon = rect(cell.cx() - 23., cell.y + 7., 46., 46.);
        if ui.p.sees(cell) {
            if let Some(b) = ui.st.icon(&entry.path) {
                ui.p.image_fit(&b, icon, 1.);
            } else if entry.dir {
                ui.p.icon(g::FOLDER, icon, 34., ui.c.accent);
            } else {
                letter(ui.p, &ui.c, &entry.name, icon);
            }
            let label = rect(cell.x + 2., cell.y + 57., cell.w - 4., 33.);
            ui.p.text(&entry.name, label, smooth_compose::TextStyle { wrap: true, ..Ui::style(12.5, 400, ui.c.text, Align::Center) });
        }
        let s = ui.spot(cell, &entry.name, 13., Act::Url(entry.path.clone()));
        s.alt = Act::Open(What::Menu(Menu::File(entry.path.clone())));
        s.tip = Some(entry.name.clone());
    }
}

pub fn paint_row(p: &Painter, c: &Palette, r: Rect, name: &str, icon: Option<&Bitmap>, left: bool, (dir, explorer): (bool, bool)) {
    let mut row = r;
    let icon_box = if left { row.cut_left(56.) } else { row.cut_right(56.) };
    let tile = rect(if left { icon_box.x } else { icon_box.right() - 46. }, r.y, 46., 46.);
    let label = row.center(row.w - 2., 31.);
    let plate = if c.dark { rgb(0x181e2b) } else { rgb(0xf8faff) };
    for (area, radius) in [(label, 15.5), (tile.inset(1.5, 1.5), 13.)] {
        p.fill(area.offset(0., 1.5), radius, Color::BLACK.alpha(0.23));
        p.fill(area, radius, plate.alpha(0.97));
        p.stroke(area.inset(0.5, 0.5), radius - 0.5, 1., c.line);
    }
    let color = if explorer { c.accent } else { c.text };
    p.text(name, label.inset(9., 0.), Ui::style(13., 600, color, Align::Center));
    if let Some(icon) = icon {
        p.image_fit(icon, tile.inset(5., 5.), 1.)
    } else if dir || explorer {
        p.icon(if explorer { g::WINDOW } else { g::FOLDER }, tile, 23., c.accent)
    } else {
        letter(p, c, name, tile.inset(6., 6.))
    }
}
