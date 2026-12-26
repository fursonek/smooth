//! Arranging the bars: how large they are, when they hide, and what is on neither of them.
use super::settings::island_name;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Bar, Config, Edge, Fit, Hide, Island};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use std::rc::Rc;

const W: f32 = 1136.0;
const PAD: f32 = 24.0;
const HINT: f32 = 34.0;
const BARS: f32 = 168.0;
const TILE: f32 = 46.0;
const COLUMNS: usize = 3;

fn unused(st: &State) -> Vec<Island> {
    Island::ALL.iter().copied().filter(|i| st.cfg.bar.zone_of(*i).is_none()).collect()
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let rows = unused(st).len().div_ceil(COLUMNS) as f32;
    (W.min(ctx.w - 32.0), PAD * 2.0 + 40.0 + HINT + BARS + 40.0 + if rows > 0.0 { rows * (TILE + 8.0) } else { 30.0 } + 46.0)
}

pub fn glyph(i: Island) -> char {
    match i {
        Island::Pill => g::PLAY,
        Island::Apps => g::APPS,
        Island::Quick => g::WIFI[4],
        Island::Clock => g::CLOCK,
        Island::Weather => g::SUN,
        Island::Tray => g::MORE,
        Island::Memory => g::MEMORY,
        Island::Cpu => g::CPU,
        Island::Disk => g::DISK,
        Island::Network => g::NETWORK,
        Island::Ai => g::BOLT,
        Island::Github => g::CODE,
        Island::ScreenTime => g::SCREEN,
        Island::Wallpaper => g::PICTURE,
    }
}
/// What an island is called while it hangs on the pointer.
pub fn drag_key(i: Island) -> String {
    format!("island:{i:?}")
}
pub fn dragged(key: &str) -> Option<Island> {
    Island::ALL.iter().copied().find(|i| drag_key(*i) == key)
}
pub fn hide_name(h: Hide) -> &'static str {
    match h {
        Hide::Never => tr("Never"),
        Hide::Covered => tr("When in the way"),
        Hide::Always => tr("Always"),
    }
}
pub fn set_hide(e: Edge, h: Hide) -> Change {
    Rc::new(move |c: &mut Config| match e {
        Edge::Bottom => c.bar.dock_hide = h,
        Edge::Top => c.bar.top_hide = h,
    })
}
/// The size of a bar as the value of a slider, and back.
pub fn to_slide(size: f32) -> f32 {
    (size - Bar::SIZES.0) / (Bar::SIZES.1 - Bar::SIZES.0)
}
pub fn from_slide(v: f32) -> f32 {
    // In steps of a twentieth, so that the usual size can be found again.
    ((Bar::SIZES.0 + (Bar::SIZES.1 - Bar::SIZES.0) * v) * 20.0).round() / 20.0
}

pub fn length(v: f32) -> f32 {
    ((Bar::LENGTHS.0 + (Bar::LENGTHS.1 - Bar::LENGTHS.0) * v) * 100.0).round() / 100.0
}
pub fn height(v: f32) -> f32 {
    (Bar::HEIGHTS.0 + (Bar::HEIGHTS.1 - Bar::HEIGHTS.0) * v).round()
}
/// The two sliders of the bar in one piece: what they are called, what they say, and where they are.
pub fn measures(b: &Bar) -> [(&'static str, String, f32, Slide); 2] {
    let part = |v: f32, (from, to): (f32, f32)| (v - from) / (to - from);
    [
        (tr("Length"), super::bar::percent_of(b.top_length), part(b.top_length, Bar::LENGTHS), Slide::Length),
        (tr("Height"), format!("{}", b.top_height), part(b.top_height, Bar::HEIGHTS), Slide::Height),
    ]
}
pub fn fits(b: &Bar) -> [(&'static str, bool, Change); 3] {
    [(tr("Floating"), Fit::Float), (tr("At the edge"), Fit::Edge), (tr("Whole width"), Fit::Full)].map(|(l, f)| (l, b.top_fit == f, Rc::new(move |c: &mut Config| c.bar.top_fit = f) as Change))
}

/// All of the top bar on one piece of glass: whether, where, and how large.
fn piece(ui: &mut Ui, r: Rect) {
    let (b, c) = (&ui.st.cfg.bar, ui.c);
    ui.card(r);
    let mut a = r.inset(14.0, 13.0);
    let head = a.cut_top(26.0);
    let name = tr("Everything on one bar");
    ui.text(name, head, 13.5, 600, c.text);
    ui.toggle(head, 0.0, 12.0, b.top_one, name, Act::Set(Rc::new(|c| c.bar.top_one ^= true)));
    a.cut_top(8.0);
    if !b.top_one {
        ui.para(tr("One long bar in the middle of the screen, as long and as high as you like."), a, 12.5, c.dim);
        return;
    }
    let items: Vec<_> = fits(b).into_iter().map(|(l, on, f)| (l.to_string(), on, Act::Set(f))).collect();
    ui.segments(a.cut_top(34.0), &items);
    a.cut_top(10.0);
    for (label, now, v, slide) in measures(b) {
        let mut line = a.cut_top(28.0);
        a.cut_top(8.0);
        ui.text(label, line.cut_left(66.0), 12.5, 400, c.dim);
        // All along the edge there is no length to choose.
        if slide == Slide::Length && b.top_fit == Fit::Full {
            ui.right(&super::bar::percent_of(1.0), line, 12.5, 400, c.dim);
            continue;
        }
        ui.right(&now, line.cut_right(44.0), 12.5, 400, c.dim);
        ui.slider(line, v, None, &format!("{}: {label}", tr("Top bar")), slide);
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    ui.text(tr("Arrange the bars"), a.cut_top(40.0), 20.0, 600, c.text);
    ui.para(tr("Drag anything on the two bars to where you want it: left, middle or right at the top, or into the dock. Drop it here to take it off. Turn the mouse wheel over one to make it larger or smaller."), a.cut_top(HINT), 13.0, c.dim);
    let bars = a.cut_top(BARS);
    for (n, r) in bars.columns(COLUMNS, 12.0).into_iter().enumerate() {
        match n {
            0 => piece(ui, r),
            1 => bar(ui, r, Edge::Top),
            _ => bar(ui, r, Edge::Bottom),
        }
    }
    a.cut_top(12.0);
    ui.text(tr("Not on a bar"), a.cut_top(28.0), 12.5, 600, c.dim);
    let list = unused(st);
    if list.is_empty() {
        ui.text(tr("Everything is in use."), a.cut_top(30.0), 13.0, 400, c.faint);
    }
    for pair in list.chunks(COLUMNS) {
        for (i, r) in pair.iter().zip(a.cut_top(TILE).columns(COLUMNS, 12.0)) {
            tile(ui, r, *i);
        }
        a.cut_top(8.0);
    }
    let mut foot = a.cut_bottom(36.0);
    ui.button(foot.cut_right(130.0), None, tr("Done"), Kind::Primary, Act::Close);
    foot.cut_right(8.0);
    let label = tr("Original layout");
    let w = ui.p.measure(label, 13.0, 600) + 32.0;
    ui.button(foot.cut_left(w), None, label, Kind::Normal, Act::Set(Rc::new(|c| c.bar.tidy())));
}

fn bar(ui: &mut Ui, r: Rect, e: Edge) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(14.0, 13.0);
    let (name, size) = (if e == Edge::Top { tr("Top bar") } else { tr("Dock") }, st.cfg.bar.size(e));
    let mut head = a.cut_top(22.0);
    ui.right(&super::bar::percent_of(size), head.cut_right(60.0), 12.5, 400, c.dim);
    ui.text(name, head, 13.5, 600, c.text);
    a.cut_top(6.0);
    ui.slider(a.cut_top(28.0), to_slide(size), None, &format!("{name}: {}", tr("Size")), Slide::Bar(e));
    a.cut_top(10.0);
    ui.text(tr("Hide by itself"), a.cut_top(22.0), 12.5, 400, c.dim);
    a.cut_top(4.0);
    let items: Vec<_> = Hide::ALL.iter().map(|h| (hide_name(*h).to_string(), st.cfg.bar.hide(e) == *h, Act::Set(set_hide(e, *h)))).collect();
    let from = ui.out.spots.len();
    ui.segments(a.cut_top(34.0), &items);
    ui.out.spots[from..].iter_mut().for_each(|s| s.detail = format!("{name}: {}", tr("Hide by itself")));
}

/// An island on neither bar: to be dragged there, or sent with a click.
fn tile(ui: &mut Ui, r: Rect, i: Island) {
    let c = ui.c;
    ui.p.fill(r, 14.0, c.card);
    let name = island_name(i);
    // Dragging works from anywhere on it; clicked, it goes to the top.
    let to = |e| Act::Set(Rc::new(move |c: &mut Config| c.bar.send(i, Some(e))));
    ui.spot(r, &format!("{name}: {}", tr("Top bar")), 14.0, to(Edge::Top)).drag = Some(drag_key(i));
    let mut a = r.inset(14.0, 0.0);
    ui.p.icon(glyph(i), a.cut_left(18.0), 15.0, c.dim);
    a.cut_left(10.0);
    for (e, label) in [(Edge::Bottom, tr("Dock")), (Edge::Top, tr("Top bar"))] {
        let w = ui.p.measure(label, 12.0, 600) + 20.0;
        let b = a.cut_right(w).center(w, 28.0);
        a.cut_right(6.0);
        ui.p.fill(b, 10.0, c.track);
        ui.center(label, b, 12.0, 600, c.text);
        ui.spot(b, &format!("{name}: {label}"), 10.0, to(e)).drag = Some(drag_key(i));
    }
    ui.text(name, rect(a.x, a.y, a.w, a.h), 13.0, 400, c.text);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_slider_finds_every_size() {
        assert_eq!((length(0.0), length(1.0), height(0.0), height(1.0)), (0.3, 1.0, 24.0, 72.0));
        assert_eq!((from_slide(0.0), from_slide(1.0), from_slide(to_slide(1.0)), from_slide(to_slide(0.85))), (0.6, 1.6, 1.0, 0.85));
        assert!(Island::ALL.iter().all(|i| dragged(&drag_key(*i)) == Some(*i)) && dragged("Notes").is_none());
    }
}
