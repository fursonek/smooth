//! Who is in the call: small on the bar, and by name on a panel.
use crate::state::*;
use crate::ui::*;
use smooth_core::discord::Person;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::discord::Stand;

/// So many have room on the bar; the others are a number.
const MOST: usize = 5;
const ROW: f32 = 48.0;
const W: f32 = 320.0;
/// The row with what can be done.
const KEYS: f32 = 52.0;

/// A picture of somebody, with a ring while they talk, and a mark if they cannot be heard or do not hear.
fn face(ui: &Ui, p: &Person, r: Rect) {
    let c = ui.c;
    let size = r.w.min(r.h);
    let pic = r.center(size - 4.0, size - 4.0);
    let calm = if p.muted { 0.55 } else { 1.0 };
    match ui.st.talks.face(p) {
        Some(b) => ui.p.image(&b, pic, pic.h / 2.0, calm),
        None => {
            ui.p.fill(pic, pic.h / 2.0, c.track);
            let first: String = p.name.chars().next().unwrap_or('?').to_uppercase().collect();
            ui.center(&first, pic, pic.h * 0.46, 600, if p.muted { c.dim } else { c.text });
        }
    }
    if p.talks {
        ui.p.ring(r.cx(), r.cy(), size / 2.0 - 1.0, 2.0, 1.0, c.good, c.good);
    }
}
fn mark(p: &Person) -> Option<(char, &'static str)> {
    if p.deaf {
        Some((g::MUTE, "deafened"))
    } else if p.muted {
        Some((g::MIC_OFF, "muted"))
    } else {
        None
    }
}
fn words(p: &Person) -> String {
    match mark(p) {
        _ if p.talks => format!("{} is talking", p.name),
        Some((_, w)) => format!("{} ({w})", p.name),
        None => p.name.clone(),
    }
}
pub fn aloud(st: &State) -> String {
    st.talks.people().iter().map(words).collect::<Vec<_>>().join(", ")
}

pub(super) fn island(f: &mut super::bar::Flow, st: &State) {
    let (c, all) = (f.c, st.talks.people());
    if all.is_empty() {
        return;
    }
    // A number in place of a single one takes the same room.
    let n = if all.len() > MOST { MOST - 1 } else { all.len() };
    f.gap(6.0);
    for (i, p) in all[..n].iter().enumerate() {
        f.gap(if i > 0 { 5.0 } else { 0.0 });
        f.add(30.0, |ui, r| {
            let r = r.center(30.0, 30.0);
            face(ui, p, r);
            if let Some((gl, _)) = mark(p) {
                let m = rect(r.right() - 13.0, r.bottom() - 13.0, 14.0, 14.0);
                ui.p.fill(m, 7.0, c.warn);
                ui.p.icon(gl, m, 8.5, c.on_accent);
            }
        });
    }
    if n < all.len() {
        f.step(6.0);
        // Somebody of them talks.
        let talks = all[n..].iter().any(|p| p.talks);
        f.sized(&format!("+{}", all.len() - n), "", 12.5, 600, if talks { c.good } else { c.dim });
    }
    f.gap(if f.down || n == all.len() { 6.0 } else { 11.0 });
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = st.talks.people().len();
    let keys = if st.talks.wishes().is_empty() { 0.0 } else { KEYS };
    (W, (36.0 + 30.0 + keys + if n == 0 { 110.0 } else { n as f32 * ROW }).min(ctx.h - 90.0))
}
pub fn draw(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut h = a.cut_top(24.0);
    a.cut_top(6.0);
    ui.icon_button(h.cut_right(32.0).center(30.0, 30.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Discord))).tip = Some(tr("Settings").into());
    ui.icon_button(h.cut_right(32.0).center(30.0, 30.0), g::WINDOW, "Open Discord", Act::Url("discord://-/".into())).tip = Some("Open Discord".into());
    if st.pc.call_behind {
        ui.icon_button(h.cut_right(32.0).center(30.0, 30.0), g::SCREEN, "Show the picture", Act::Talk(crate::call::Do::Picture)).tip = Some("Show the picture".into());
    }
    let name = st.talks.call.as_ref().map(|c| c.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("Call");
    ui.text(name, h, 15.0, 600, c.text);
    let n = st.talks.people().len();
    if n == 0 {
        return ui.empty(a, g::HEADPHONES, "You are not in a call", "Whoever is with you in Discord is shown here");
    }
    let all = st.talks.wishes();
    if !all.is_empty() {
        let mut row = a.cut_bottom(KEYS);
        row.cut_top(10.0);
        let each = (row.w - 8.0 * (all.len() - 1) as f32) / all.len() as f32;
        for (w, glyph, label, on) in all {
            let r = row.cut_left(each);
            row.cut_left(8.0);
            ui.button(r, Some(glyph), "", if on { Kind::Primary } else { Kind::Normal }, Act::Talk(crate::call::Do::Wish(w))).tip = Some(label.into());
        }
    }
    ui.out.body = Some((a, n as f32 * ROW));
}
pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for p in st.talks.people() {
        let mut q = a.cut_top(ROW).inset(4.0, 0.0);
        face(ui, p, q.cut_left(38.0).center(38.0, 38.0));
        q.cut_left(10.0);
        if let Some((gl, w)) = mark(p) {
            ui.p.icon(gl, q.cut_right(24.0), 15.0, c.warn);
            let wide = ui.p.measure(w, 12.0, 400) + 8.0;
            ui.right(w, q.cut_right(wide), 12.0, 400, c.dim);
            q.cut_right(6.0);
        } else if p.talks {
            let wide = ui.p.measure("talking", 12.0, 600) + 8.0;
            ui.right("talking", q.cut_right(wide), 12.0, 600, c.good);
        }
        ui.text(&p.name, q, 13.5, 600, if p.muted { c.dim } else { c.text });
    }
}

/// How it stands between us, for the settings: in short, and what can be done.
pub fn stands(s: &Stand) -> (&'static str, String) {
    match s {
        Stand::In => ("Connected to Discord", "The bar shows a call as soon as you are in one".into()),
        Stand::Away => ("Waiting for Discord", "It is not running at the moment".into()),
        Stand::Asks => ("Discord asks you", "Choose “Authorize” in the window of Discord".into()),
        Stand::Ask => ("Discord has to ask you once", "It opens a window for that. Uni Launcher can see your calls and mute you, but not others, and read no messages".into()),
        Stand::Wrong(e) => ("Discord said no", e.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    #[test]
    fn everybody_is_named_with_what_they_do() {
        let mut st = state();
        assert_eq!(aloud(&st), "");
        crate::call::sample(&mut st.talks);
        assert_eq!(aloud(&st), "Mia is talking, Ben (muted), Ada (deafened), Yusuf");
        assert_eq!(crate::call::who_talks(st.talks.call.as_ref().unwrap()), "Mia is talking");
        // Whatever is in a name, drawing it does no harm.
        st.talks.call.as_mut().unwrap().people[3].name = String::new();
        Easel::new().draw(&st, screen(900.0), (W, 300.0), body);
        assert!(size(&st, screen(900.0)).1 < size(&st, screen(200.0)).1 + 300.0);
    }
}
