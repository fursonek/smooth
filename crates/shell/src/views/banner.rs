//! A message that has just come, in the corner below the menu bar.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::i18n::tr;
use smooth_core::rect;

const W: f32 = 348.0;
/// Where the words begin, and how much is left free on the right for the button that dismisses it.
const LEFT: f32 = 62.0;
const RIGHT: f32 = 40.0;
/// Three lines. The rest is read where it came from.
const MOST: f32 = 51.0;

fn body(t: &Toast) -> String {
    if t.note.body.is_empty() {
        t.note.app.clone()
    } else {
        t.note.body.replace('\n', " ")
    }
}
fn words(sh: &Shared, t: &Toast) -> f32 {
    sh.measure(&body(t), 12.5, 400, Some(W - LEFT - RIGHT)).1.min(MOST).ceil()
}

pub fn size(st: &State, sh: &Shared) -> (f32, f32) {
    // On its way out it keeps the size of one line.
    (W, 44.0 + st.toast.as_ref().map_or(17.0, |t| words(sh, t)))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let (Some(t), Some((label, act))) = (&st.toast, super::bar::message(st)) else { return };
    let (a, n) = (ui.p.area(), &t.note);
    ui.spot(a, &label, 18.0, act);
    let icon = rect(a.x + 14.0, a.cy() - 18.0, 36.0, 36.0);
    match smooth_core::color::Color::parse(&n.body) {
        _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, icon),
        Some(picked) => ui.p.fill(icon, 9.0, picked),
        None if n.app == smooth_core::APP => super::welcome::mark(ui, icon.center(28.0, 28.0)),
        None => ui.p.icon(g::BELL, icon, 20.0, c.dim),
    }
    let w = a.w - LEFT - RIGHT;
    ui.headline(if n.title.is_empty() { &n.app } else { &n.title }, n.source.as_deref(), rect(a.x + LEFT, a.y + 11.0, w, 19.0), 13.0);
    let high = words(ui.p.shared(), t);
    ui.para(&body(t), rect(a.x + LEFT, a.y + 31.0, w, high), 12.5, c.dim);
    ui.icon_button(rect(a.right() - 34.0, a.y + 8.0, 26.0, 26.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_message_is_said_in_one_place() {
        let mut st = crate::ui::tests::state();
        let note =
            smooth_platform::notify::Note { id: 1, app: "Mail".into(), aumid: String::new(), title: "Ada".into(), body: "Lunch? ".repeat(60), at: 0, face: None, link: None, source: None, tray: None };
        st.toast = Some(Toast { note, until: Instant::now() + Duration::from_secs(9), to: To::Sender });
        assert!(st.banner().is_none() && st.pill() == Pill::Toast);
        st.cfg.bar.menubar = true;
        assert!(st.banner().is_some() && st.pill() != Pill::Toast);
        let sh = smooth_compose::gfx::Gfx::fonts().unwrap();
        assert_eq!(size(&st, &sh).1, 44.0 + MOST, "however long it is");
    }
}
