//! Brought over from Desktopsoftware by rafatahmed210907 (github.com/rafatahmed210907/desktopsoftware-claude, GPL-3.0).
//! The panel of the downloads island. One download in full, or several in a list with what they add up to.
use super::bar::percent;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::DownloadSource;
use smooth_core::i18n::{plural, span, tr};
use smooth_core::{rect, Rect};
use smooth_platform::loads::{Download, State as Doing, Sum, HISTORY};

fn speed(st: &crate::state::State, v: f64) -> String {
    super::bar::speed(&st.cfg.bar, v)
}

const WIDTH: f32 = 304.0;
const PAD: f32 = 16.0;
/// The shape of the wide pictures of Steam.
const COVER: f32 = (WIDTH - PAD * 2.0) * 215.0 / 460.0;
const ROW: f32 = 58.0;
const BACK: f32 = 34.0;
const TOTAL: f32 = 24.0 + 10.0 + 44.0 + 10.0 + 76.0 + 8.0;

pub fn size(st: &crate::state::State, max: f32) -> (f32, f32) {
    let h = match st.download_shown() {
        Some(d) => {
            let back = if st.downloads.len() > 1 { BACK } else { 0.0 };
            let cover = if d.picture.is_some() { COVER + 12.0 } else { 0.0 };
            back + cover + 22.0 + 8.0 + 46.0 + 10.0 + 92.0 + 10.0 + 56.0 + 10.0 + 34.0
        }
        None if st.downloads.is_empty() => 96.0,
        None => TOTAL + st.downloads.len() as f32 * ROW,
    };
    (WIDTH, (h + PAD * 2.0).min(max))
}

pub fn several(n: usize) -> String {
    plural(n as u64, "download", "downloads")
}
pub fn state_name(s: Doing) -> &'static str {
    match s {
        Doing::Running => tr("Downloading"),
        Doing::Paused => tr("Paused"),
        Doing::Queued => tr("Waiting"),
        Doing::Verifying => tr("Checking files"),
        Doing::Installing => tr("Installing"),
    }
}
/// What the island says, in words.
pub fn words(st: &crate::state::State) -> String {
    match st.downloads.as_slice() {
        [] => String::new(),
        [d] => format!("{}, {}, {}", d.name, d.share().map_or_else(|| bytes(d.done), percent), if d.state == Doing::Running { speed(st, d.speed) } else { state_name(d.state).into() }),
        all => {
            let s = Sum::of(all);
            let share = s.share().map_or(String::new(), |v| format!("{}, ", percent(v)));
            format!("{}, {share}{}", several(all.len()), speed(st, s.speed))
        }
    }
}
/// Where the downloads of a program are to be seen.
pub fn place(s: DownloadSource) -> String {
    match s {
        DownloadSource::Steam => "steam://open/downloads",
        DownloadSource::Epic => "com.epicgames.launcher://",
        DownloadSource::Ea => "origin2://",
        DownloadSource::Ubisoft => "uplay://",
        DownloadSource::BattleNet => "battlenet://",
        DownloadSource::Gog => "goggalaxy://",
        DownloadSource::Store => "ms-windows-store://downloadsandupdates",
        DownloadSource::Browsers => return smooth_platform::loads::folder(),
    }
    .into()
}

/// A thin line of how far it is, with a dot where it has got to.
pub fn line(ui: &mut Ui, r: Rect, v: f32) {
    let c = ui.c;
    let v = v.clamp(0.0, 1.0);
    ui.p.fill(r, r.h / 2.0, c.track);
    let x = r.x + r.h + (r.w - r.h * 2.0) * v;
    ui.p.fill(rect(r.x, r.y, x - r.x, r.h), r.h / 2.0, c.accent);
    ui.p.circle(x, r.cy(), r.h * 0.95, c.accent);
}

fn graph(ui: &mut Ui, r: Rect, history: &[f32]) {
    let c = ui.c;
    ui.card(r);
    let peak = history.iter().copied().fold(64.0 * 1024.0, f32::max);
    let mut h: Vec<f32> = history.iter().map(|v| v / peak).collect();
    while h.len() < HISTORY {
        h.insert(0, 0.0);
    }
    ui.p.chart(rect(r.x + 10.0, r.y + 22.0, r.w - 20.0, r.h - 32.0), &h, 2.0, c.accent, true);
    ui.right(&speed(ui.st, history.iter().copied().fold(0.0, f32::max) as f64), rect(r.x, r.y + 6.0, r.w - 10.0, 14.0), 10.5, 400, c.faint);
}

/// The big number, the bytes next to it and the line under them.
fn amount(ui: &mut Ui, r: Rect, share: Option<f32>, done: u64, total: Option<u64>) {
    let c = ui.c;
    match share.zip(total) {
        Some((v, t)) => {
            let p = percent(v);
            let w = ui.p.measure(&p, 26.0, 600).max(58.0) + 12.0;
            ui.text(&p, rect(r.x, r.y + 6.0, w, 34.0), 26.0, 600, c.text);
            ui.right(&format!("{} / {}", bytes(done), bytes(t)), rect(r.x + w, r.y + 6.0, r.w - w, 16.0), 11.5, 400, c.dim);
            line(ui, rect(r.x + w, r.y + 31.0, r.w - w, 5.0), v);
        }
        // Nobody says how much there is to come.
        None => ui.text(&bytes(done), rect(r.x, r.y + 6.0, r.w, 34.0), 26.0, 600, c.text),
    }
}

fn detail(ui: &mut Ui, mut a: Rect, d: &Download, back: bool) {
    let (st, c) = (ui.st, ui.c);
    if back {
        let r = a.cut_top(BACK).inset(0.0, 3.0);
        let label = tr("All downloads");
        let w = ui.p.measure(label, 12.5, 600) + 34.0;
        let r = rect(r.x, r.y, w, r.h);
        ui.p.fill(r, r.h / 2.0, c.track);
        ui.p.icon(g::LEFT, rect(r.x + 6.0, r.y, 16.0, r.h), 10.0, c.text);
        ui.text(label, rect(r.x + 25.0, r.y, r.w - 25.0, r.h), 12.5, 600, c.text);
        ui.spot(r, label, r.h / 2.0, Act::DownloadShow(None));
    }
    if let Some(p) = &d.picture {
        let r = a.cut_top(COVER);
        a.cut_top(12.0);
        match ui.st.icon(&format!("{}{}", crate::icons::BIG, p.to_string_lossy())) {
            Some(b) => ui.p.image(&b, r, 12.0, 1.0),
            None => ui.p.fill(r, 12.0, c.track),
        }
    }
    let mut h = a.cut_top(22.0);
    a.cut_top(8.0);
    let from = if d.from == d.name { state_name(d.state) } else { d.from };
    let w = ui.p.measure(from, 12.0, 400) + 4.0;
    ui.right(from, h.cut_right(w), 12.0, 400, c.dim);
    h.cut_right(8.0);
    ui.text(&d.name, h, 13.5, 600, c.text);
    amount(ui, a.cut_top(46.0), d.share(), d.done, d.total);
    a.cut_top(10.0);
    graph(ui, a.cut_top(92.0), &d.history);
    a.cut_top(10.0);
    let now = if d.state == Doing::Running { speed(st, d.speed) } else { "–".into() };
    let left = match d.left() {
        Some(s) => (tr("Time left"), span(s)),
        None if d.state == Doing::Running => (tr("Time left"), "–".into()),
        None => (tr("Status"), state_name(d.state).into()),
    };
    let cards = a.cut_top(56.0).columns(2, 10.0);
    for (r, (label, value)) in cards.into_iter().zip([(if d.disk { tr("Writing to disk") } else { tr("Speed") }, now), left]) {
        ui.card(r);
        ui.text(label, rect(r.x + 12.0, r.y + 9.0, r.w - 18.0, 16.0), 11.5, 400, c.dim);
        ui.text(&value, rect(r.x + 12.0, r.y + 28.0, r.w - 18.0, 20.0), 14.0, 600, c.text);
    }
    a.cut_top(10.0);
    let row = a.cut_top(34.0);
    let open = if d.source == DownloadSource::Browsers { tr("Open folder").to_string() } else { tr("Open {}").replace("{}", d.from) };
    let go = Act::Url(place(d.source));
    if d.can_pause {
        let two = row.columns(2, 10.0);
        let paused = d.state == Doing::Paused;
        let (gl, label) = if paused { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.button(two[0], Some(gl), label, Kind::Normal, Act::DownloadPause(d.key.clone(), !paused));
        ui.button(two[1], None, &open, Kind::Normal, go);
    } else {
        ui.button(row, None, &open, Kind::Normal, go);
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    if let Some(d) = st.download_shown() {
        return detail(ui, a, d, st.downloads.len() > 1);
    }
    if st.downloads.is_empty() {
        return ui.empty(a, g::DOWNLOAD, tr("Nothing is downloading"), tr("Games and files show up here"));
    }
    let sum = Sum::of(&st.downloads);
    let mut h = a.cut_top(24.0);
    a.cut_top(10.0);
    let now = speed(st, sum.speed);
    let w = ui.p.measure(&now, 12.5, 400) + 4.0;
    ui.right(&now, h.cut_right(w), 12.5, 400, c.dim);
    ui.text(&several(st.downloads.len()), h, 15.0, 600, c.text);
    amount(ui, a.cut_top(44.0), sum.share(), if sum.total.is_some() { sum.known } else { sum.done }, sum.total);
    a.cut_top(10.0);
    graph(ui, a.cut_top(76.0), &sum.history);
    a.cut_top(8.0);
    ui.out.body = Some((a, st.downloads.len() as f32 * ROW));
}

/// The list, which scrolls when it is long.
pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    if st.download_shown().is_some() {
        return;
    }
    let mut a = ui.p.area();
    for d in &st.downloads {
        let r = a.cut_top(ROW).inset(0.0, 3.0);
        ui.card(r);
        let mut q = r.inset(10.0, 8.0);
        let pic = q.cut_left(36.0).center(36.0, 36.0);
        match d.picture.as_ref().and_then(|p| st.icon(&format!("{}{}", crate::icons::FACE, p.to_string_lossy()))) {
            Some(b) => ui.p.image(&b, pic, 9.0, 1.0),
            None => {
                ui.p.fill(pic, 9.0, c.track);
                ui.p.icon(g::DOWNLOAD, pic, 15.0, c.dim);
            }
        }
        q.cut_left(10.0);
        let right = d.share().map_or_else(|| bytes(d.done), percent);
        let w = ui.p.measure(&right, 12.5, 600) + 4.0;
        let mut top = rect(q.x, q.y - 1.0, q.w, 17.0);
        ui.right(&right, top.cut_right(w), 12.5, 600, c.text);
        top.cut_right(8.0);
        ui.text(&d.name, top, 12.5, 600, c.text);
        let what = if d.state == Doing::Running { speed(st, d.speed) } else { state_name(d.state).into() };
        let sub = if d.from == d.name { what } else { format!("{} · {what}", d.from) };
        ui.text(&sub, rect(q.x, q.y + 16.0, q.w, 15.0), 11.0, 400, c.dim);
        if let Some(v) = d.share() {
            line(ui, rect(q.x, q.bottom() - 4.0, q.w, 4.0), v);
        }
        ui.spot(r, &format!("{}, {sub}, {right}", d.name), 16.0, Act::DownloadShow(Some(d.key.clone())));
    }
}
