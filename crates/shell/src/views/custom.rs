//! The island of one's own: a glyph, a name, and where a click goes.
use super::widgets;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::i18n::tr;
use smooth_core::rect;

/// The panel a click opens while no address is set: what is missing, and a way to the settings.
pub const SIZE: (f32, f32) = (340.0, 192.0);
/// How much room the name gets on the bar; what is longer is cut and said in a bubble.
pub const NAME_MAX: f32 = 150.0;

/// The name the island shows.
pub fn label(st: &State) -> &str {
    st.cfg.custom.label(tr("Custom island"))
}

/// The glyph it shows: a character or two, or the first letter of the name.
pub fn glyph(st: &State) -> String {
    st.cfg.custom.icon(tr("Custom island"))
}

/// Whether the name is too long for its place on the bar.
pub fn cut(st: &State, sh: &Shared) -> bool {
    sh.measure(label(st), 13.0, 600, None).0 > NAME_MAX
}

/// What the panel shows while no address is set.
pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(widgets::PAD, widgets::PAD);
    widgets::title(ui, &mut a, label(st), "");
    a.cut_top(4.0);
    let foot = a.cut_bottom(36.0);
    a.cut_bottom(10.0);
    ui.p.text(&glyph(st), rect(a.x, a.y, a.w, 40.0), Ui::style(26.0, 400, c.dim, Align::Center));
    ui.center(tr("Set a name and where it opens"), rect(a.x, a.y + 46.0, a.w, 18.0), 12.0, 400, c.faint);
    ui.button(foot, None, tr("Open settings"), Kind::Normal, Act::Open(What::Settings(Page::Bar)));
}
