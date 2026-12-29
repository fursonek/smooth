//! What has just happened to the battery: the word the bar puts after its number, and the pill that
//! says it while the bar cannot.
use super::bar::{battery_glyph, PILL_H};
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::color::{Color, Palette};
use smooth_core::i18n::{pair, percent, tr};
use smooth_core::rect;
use smooth_platform::power::{Battery, News};

const SIGN: f32 = 18.0;
/// The sign is in the middle while the pill is a circle, and stays there as it opens.
const X: f32 = (PILL_H - SIGN) / 2.0;
const GAP: f32 = 7.0;
const AFTER: f32 = 18.0;

pub fn word(news: News, b: &Battery) -> String {
    match news {
        News::Mains(_) => super::quick::battery(b),
        News::Full => tr("Fully charged").into(),
        News::Low => tr("Battery low").into(),
        News::VeryLow => tr("Battery very low").into(),
        News::Saver(on) => pair(tr("Battery saver"), tr(if on { "On" } else { "Off" })),
    }
}

/// The colour of the sign while there is news.
pub fn color(news: News, b: &Battery, c: &Palette) -> Color {
    match news {
        News::Full => c.good,
        News::Mains(true) if b.charging => c.good,
        News::Low | News::Saver(true) => c.warn,
        News::VeryLow => c.bad,
        _ => c.text,
    }
}

fn now(st: &State) -> Option<(News, Battery)> {
    Some((st.battery_news?.news, st.battery?))
}

fn number_width(sh: &Shared, b: &Battery) -> f32 {
    sh.measure(&percent(b.percent), 12.5, 400, None).0.ceil() + 1.0
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let Some((news, b)) = now(st).filter(|_| st.battery_open()) else { return (PILL_H, PILL_H) };
    let word = sh.measure(&word(news, &b), 13.0, 600, None).0.ceil() + 1.0;
    // A long word on a narrow screen is cut short rather than running off it.
    let all = X + SIGN + GAP + number_width(sh, &b) + GAP + word + AFTER;
    (all.min(ctx.w - 2.0 * GAP), PILL_H)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    // It goes with what it said.
    let Some((news, b)) = now(st) else { return };
    let a = ui.p.area();
    ui.p.icon(battery_glyph(&b), rect(X, a.y, SIGN, a.h), 17.0, color(news, &b, &c));
    if a.w <= PILL_H {
        return;
    }
    let number = rect(X + SIGN + GAP, a.y, number_width(ui.p.shared(), &b), a.h);
    ui.text(&percent(b.percent), number, 12.5, 400, c.dim);
    let x = number.right() + GAP;
    ui.text(&word(news, &b), rect(x, a.y, a.w - x - AFTER / 2.0, a.h), 13.0, 600, c.text);
}
