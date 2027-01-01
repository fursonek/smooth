//! Optional provider pages for an island. All controls belong to Smooth.
use crate::{state::*, ui::*};
use smooth_core::{
    addons::{Manifest, Widget},
    config::Island,
    i18n::{language_code, tr},
    Rect,
};
use std::rc::Rc;

const ITEM: f32 = 72.;
fn height(m: &Manifest, w: &Widget) -> f32 {
    ITEM * (w.rows.len() + m.options.iter().filter(|o| o.inline).count()) as f32
}

pub fn size(st: &State, ctx: Ctx, id: &str) -> (f32, f32) {
    let h = st.catalog.panel(&st.addons, id).map_or(0., |(m, w, _)| height(m, w));
    (408f32.min(ctx.w - 24.), (188. + h).min(620.).min(ctx.h - 90.))
}
pub fn tabs(ui: &mut Ui, a: &mut Rect, id: &str, slot: Island, selected: bool) {
    let Some((m, _)) = ui.st.catalog.items.get(id) else { return };
    let mut r = a.cut_top(34.);
    a.cut_top(10.);
    if selected {
        let close = r.cut_right(36.);
        ui.icon_button(close.center(32., 32.), g::CLOSE, tr("Close"), Act::Close);
    }
    if slot == Island::Pill {
        ui.text(m.name(), r, 16., 600, ui.c.text);
    } else {
        let panels: Vec<_> = ui.st.catalog.attached(&ui.st.addons, slot).collect();
        let open = |key: &str| Act::Open(What::AddonPanel(key.into(), slot));
        let mut items = vec![(super::settings::island_name(slot).into(), !selected, Act::Open(What::Widget(slot)))];
        if panels.len() > 2 {
            let at = panels.iter().position(|key| *key == id).unwrap_or(0);
            let n = panels.len();
            for (index, glyph, hint) in [((at + 1) % n, g::RIGHT, tr("Next")), ((at + n - 1) % n, g::LEFT, tr("Previous"))] {
                let key = panels[index];
                let name = ui.st.catalog.items[key].0.name();
                ui.icon_button(r.cut_right(32.).center(30., 30.), glyph, hint, open(key)).detail = name.into();
            }
            items.push((m.name().into(), selected, open(id)));
        } else {
            for key in panels {
                items.push((ui.st.catalog.items[key].0.name().into(), selected && key == id, open(key)));
            }
        }
        ui.segments(r, &items);
    }
}
pub fn draw(ui: &mut Ui, id: &str, slot: Island) {
    let st = ui.st;
    let mut a = ui.p.area().inset(18., 18.);
    let Some((m, w, p)) = st.catalog.panel(&st.addons, id) else {
        ui.icon_button(a.cut_top(34.).cut_right(34.), g::CLOSE, tr("Close"), Act::Close);
        return ui.empty(a, g::INFO, tr("Add-ons"), tr("This file cannot be read"));
    };
    tabs(ui, &mut a, id, slot, true);
    let (title, detail, _) = w.text(language_code());
    let mut heading = a.cut_top(25.);
    if !p.pending.is_empty() {
        let mut count = heading.cut_right(74.);
        ui.p.icon(g::CLOCK, count.cut_left(18.), 12., ui.c.dim);
        ui.right(&format!("{} / {}", p.pending.len(), smooth_core::addons::MAX_PENDING), count, 12., 500, ui.c.text);
    }
    ui.text(title, heading, 15., 600, ui.c.text);
    let mut line = a.cut_top(22.);
    if let Some((ok, message)) = w.reply(p, language_code()) {
        ui.p.icon(if ok { g::CHECK } else { g::INFO }, line.cut_left(20.), 13., ui.c.text);
        ui.text(message, line, 12., 500, ui.c.text);
    } else {
        ui.text(detail, line, 12., 400, ui.c.dim);
    }
    a.cut_top(10.);
    if p.accepts_actions() && !w.actions.is_empty() {
        let r = a.cut_bottom(35.);
        a.cut_bottom(10.);
        for (i, (text, act)) in st.provider_buttons(id).into_iter().enumerate() {
            let col = r.columns(w.actions.len(), 8.)[i];
            ui.button(col, None, &text, if i == 0 { Kind::Primary } else { Kind::Normal }, act);
        }
    }
    let h = height(m, w);
    if h > 0. {
        ui.out.body = Some((a, h));
    }
}
pub fn body(ui: &mut Ui, id: &str) {
    let st = ui.st;
    let Some((m, w, p)) = st.catalog.panel(&st.addons, id) else { return };
    let mut a = ui.p.area();
    for row in &w.rows {
        let r = a.cut_top(ITEM).inset(0., 4.);
        ui.card(r);
        let mut q = r.inset(13., 8.);
        let (title, detail) = row.text(language_code());
        if let Some(b) = row.button.as_ref().filter(|_| p.accepts_actions()) {
            let width = (ui.p.measure(b.text(), 12.5, 500) + 28.).min(q.w * 0.42);
            let act = Act::AddonButton(id.to_owned(), w.target.clone(), b.key.clone());
            ui.button(q.cut_right(width).center(width, 32.), None, b.text(), Kind::Normal, act).detail = title.into();
            q.cut_right(10.);
        }
        let mut line = q.cut_top(21.);
        if let Some(v) = row.percent {
            ui.right(&smooth_core::i18n::percent(v), line.cut_right(52.), 12., 600, ui.c.dim);
            let mut rail = q.cut_bottom(4.);
            ui.p.fill(rail, 2., ui.c.track);
            if v != 0 {
                rail.w *= v as f32 / 100.;
                ui.p.fill(rail, 2., ui.c.accent);
            }
        }
        ui.text(title, line, 13., 600, ui.c.text);
        ui.text(detail, q, 12., 400, ui.c.dim);
    }
    for o in m.options.iter().filter(|o| o.inline) {
        let mut r = a.cut_top(ITEM).inset(0., 4.);
        let (label, choices) = m.option(o, language_code());
        let v = o.value(p);
        let set = |value| {
            let (id, key) = (id.to_owned(), o.key.clone());
            Act::Addon(Rc::new(move |s| {
                if let Some(p) = s.items.get_mut(&id).filter(|p| p.enabled && p.panel) {
                    p.options.insert(key.clone(), value);
                }
            }))
        };
        let mut h = r.cut_top(26.);
        if let Some(max) = o.max {
            ui.right(&v.to_string(), h.cut_right(54.), 13., 600, ui.c.dim);
            ui.slider(r, v as f32 / max as f32, None, label, Slide::Addon(id.into(), o.key.clone()));
        } else if choices.is_empty() {
            ui.toggle(h, 0., 12., v == 1, label, set(u8::from(v == 0)));
            h.cut_right(54.);
        } else {
            let items: Vec<_> = choices.iter().enumerate().map(|(i, name)| (name.clone(), i == v as usize, set(i as u8))).collect();
            ui.segments(r, &items);
        }
        ui.text(label, h, 13., 500, ui.c.text);
    }
}
