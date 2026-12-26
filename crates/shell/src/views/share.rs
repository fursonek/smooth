//! Handing something to a phone: which one, and how far it has got.
use super::clips;
use crate::state::*;
use crate::ui::*;
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::{plural, tr};
use smooth_core::qr::SIDE;
use smooth_core::share::{Load, Why, MOST};
use smooth_core::{rect, Rect};

const W: f32 = 440.0;
const PAD: f32 = 18.0;
const HEAD: f32 = 44.0;
const DOT: f32 = 4.0;
/// The white around the code belongs to it.
const EDGE: f32 = 14.0;
const CODE: f32 = SIDE as f32 * DOT + 2.0 * EDGE;
const ROW: f32 = 44.0;

pub fn size(st: &State) -> (f32, f32) {
    match st.share.as_ref().map(|s| &s.step) {
        Some(Step::Looking) => (W, PAD + HEAD + 14.0 + CODE + 12.0 + 18.0 + PAD - 4.0),
        _ => (400.0, 96.0),
    }
}

/// How far it is, 0–1.
pub fn part(s: &Share) -> f32 {
    match s.step {
        Step::Sending(n, of) if of > 0 => n as f32 / of as f32,
        Step::Sending(..) | Step::Done => 1.0,
        _ => 0.0,
    }
}
pub fn glyph(kind: u8) -> char {
    match kind {
        2 => g::TABLET,
        3 => g::LAPTOP,
        _ => g::PHONE,
    }
}
pub fn headline(s: &Share) -> String {
    let name = s.to.as_ref().map_or("", |p| p.name.as_str());
    match s.step {
        Step::Done => tr("Sent to {}").replace("{}", name),
        Step::Failed(_) => tr("Not sent").into(),
        _ => name.into(),
    }
}
/// What is happening, or what went wrong.
pub fn word(s: &Share) -> String {
    match &s.step {
        Step::Looking => tr("Send to a phone").into(),
        Step::Calling => tr("Connecting…").into(),
        Step::Asking(_) => tr("Accept it on the phone").into(),
        Step::Sending(n, of) => tr("{} of {}").replacen("{}", &bytes(*n), 1).replacen("{}", &bytes(*of), 1),
        Step::Done => clips::load_title(&s.load),
        Step::Failed(w) => match w {
            Why::Unreachable => tr("The phone does not answer. Is it on the same network?").into(),
            Why::Refused => tr("It was declined on the phone").into(),
            Why::NoSpace => tr("There is not enough space on the phone").into(),
            Why::NoAnswer => tr("Nobody accepted it on the phone").into(),
            Why::Unsupported => tr("The phone cannot take this").into(),
            Why::Stopped => tr("It was stopped on the phone").into(),
            Why::Broken => tr("The connection was lost").into(),
            Why::File(f) => tr("Cannot read {}").replace("{}", f),
            Why::TooMany => tr("More than {} files at once").replace("{}", &MOST.to_string()),
            Why::Nothing => tr("There are no files in it").into(),
        },
    }
}

pub fn draw(ui: &mut Ui) {
    let Some(s) = &ui.st.share else { return };
    match s.step {
        Step::Looking => looking(ui, s),
        _ => under_way(ui, s),
    }
}

fn looking(ui: &mut Ui, s: &Share) {
    let c = ui.c;
    let mut a = ui.p.area().inset(PAD, PAD);
    a.h += 4.0;
    let mut head = a.cut_top(HEAD);
    ui.icon_button(head.cut_right(32.0).center(30.0, 30.0), g::CLOSE, tr("Close"), Act::ShareStop);
    clips::load_tile(ui, &s.load, head.cut_left(HEAD), 12.0);
    head.cut_left(12.0);
    ui.text(tr("Send to a phone"), rect(head.x, head.y + 1.0, head.w, 23.0), 16.0, 600, c.text);
    let sub = match &s.load {
        Load::Files(f) if f.len() > 1 => plural(f.len() as u64, "item", "items", ["rzecz", "rzeczy", "rzeczy"]),
        l => clips::load_title(l),
    };
    ui.text(&sub, rect(head.x, head.y + 24.0, head.w, 18.0), 12.5, 400, c.dim);
    a.cut_top(14.0);

    let foot = a.cut_bottom(18.0);
    ui.p.icon(g::WIFI[4], rect(foot.x, foot.y, 16.0, foot.h), 12.0, c.faint);
    ui.text(tr("The phone and the computer must be on the same network"), rect(foot.x + 22.0, foot.y, foot.w - 22.0, foot.h), 12.0, 400, c.faint);
    let mut a = a.cut_top(CODE);
    let left = a.cut_left(CODE);
    a.cut_left(16.0);
    if let Some(k) = &s.code {
        code(ui, k, left);
    }
    if s.phones.is_empty() {
        let mut a = a.inset(0.0, 10.0);
        ui.p.icon(g::PHONE, rect(a.x, a.y, 24.0, 26.0), 22.0, c.accent);
        a.cut_top(36.0);
        ui.text(tr("Looking for phones…"), a.cut_top(20.0), 13.5, 600, c.text);
        a.cut_top(4.0);
        ui.para(tr("Scan the code with the camera, or open Quick Share on the phone and let everyone see it."), a, 12.5, c.dim);
        return;
    }
    // The newest one is most likely the one that was just taken out of the pocket.
    for p in s.phones.iter().rev().take((CODE / ROW) as usize) {
        let r = a.cut_top(ROW).inset(0.0, 2.0);
        ui.card(r);
        let mut q = r.inset(6.0, 0.0);
        let i = q.cut_left(30.0).center(28.0, 28.0);
        ui.p.fill(i, 14.0, c.accent.alpha(0.2));
        ui.p.icon(glyph(p.kind), i, 14.0, c.accent);
        q.cut_left(10.0);
        ui.p.icon(g::SEND, q.cut_right(24.0), 13.0, c.dim);
        ui.text(&p.name, q, 13.5, 600, c.text);
        ui.spot(r, &tr("Send to {}").replace("{}", &p.name), 16.0, Act::ShareTo(p.id.clone()));
    }
}

/// Dark on white in every theme: some cameras read nothing else.
fn code(ui: &Ui, k: &smooth_core::qr::Code, r: Rect) {
    ui.p.fill(r, 18.0, Color::WHITE);
    let ink = rgb(0x111114);
    for (y, row) in k.iter().enumerate() {
        // Whole runs, so that no light shows between the dots.
        let mut x = 0;
        while x < SIDE {
            let n = row[x..].iter().take_while(|d| **d).count();
            if n > 0 {
                ui.p.fill(rect(r.x + EDGE + x as f32 * DOT, r.y + EDGE + y as f32 * DOT, n as f32 * DOT, DOT), 0.0, ink);
            }
            x += n.max(1);
        }
    }
}

fn under_way(ui: &mut Ui, s: &Share) {
    let c = ui.c;
    let mut a = ui.p.area().inset(PAD, PAD);
    let (col, sign) = match s.step {
        Step::Done => (c.good, g::CHECK),
        Step::Failed(_) => (c.warn, g::CLOSE),
        _ => (c.accent, glyph(s.to.as_ref().map_or(1, |p| p.kind))),
    };
    let r = a.cut_left(60.0).center(60.0, 60.0);
    ui.p.ring(r.cx(), r.cy(), 26.0, 4.0, if matches!(s.step, Step::Failed(_)) { 1.0 } else { part(s) }, col, c.track);
    ui.p.icon(sign, r, 20.0, if s.busy() { c.text } else { col });
    a.cut_left(14.0);
    match &s.step {
        Step::Failed(_) => {
            ui.icon_button(a.cut_right(32.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::ShareStop);
            a.cut_right(4.0);
            let label = tr("Try again");
            let w = ui.p.measure(label, 13.0, 600) + 28.0;
            ui.button(a.cut_right(w).center(w, 34.0), None, label, Kind::Primary, Act::ShareAgain);
        }
        Step::Done => {}
        _ => drop(ui.icon_button(a.cut_right(32.0).center(32.0, 32.0), g::CLOSE, tr("Stop"), Act::ShareStop)),
    }
    a.cut_right(8.0);
    match &s.step {
        Step::Asking(pin) => {
            let b = a.cut_right(74.0).center(74.0, 38.0);
            ui.p.fill(b, 12.0, c.track);
            ui.center(pin, b, 19.0, 600, c.text);
            a.cut_right(10.0);
        }
        Step::Sending(..) => {
            ui.right(&super::bar::percent(part(s)), a.cut_right(52.0), 17.0, 600, c.text);
            a.cut_right(8.0);
        }
        _ => {}
    }
    let word = word(s);
    let h = ui.p.height(&word, 12.5, 400, a.w).min(34.0);
    let mut a = a.center(a.w, 24.0 + h);
    ui.text(&headline(s), a.cut_top(22.0), 15.0, 600, c.text);
    a.cut_top(2.0);
    ui.para(&word, a, 12.5, c.dim);
}
