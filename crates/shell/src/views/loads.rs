//! Downloads, one line each: on a panel of their own, in Start and in the settings.
use crate::loads::{folder, opens, Do};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::Island;
use smooth_core::fetch::{Download, State as Stands};
use smooth_core::i18n::{percent, span, tr};
use smooth_core::{rect, Rect};

pub const ROW: f32 = 62.0;
const HEAD: f32 = 34.0;
/// So many are in Start; the rest is behind a click.
const IN_START: usize = 4;
pub const W: f32 = 470.0;

fn speed(v: f64) -> String {
    format!("{}/s", bytes(v as u64))
}
/// What there is to say about one.
pub fn words(st: &State, d: &Download) -> String {
    let of = || match d.size {
        Some(s) => format!("{} of {}", bytes(d.have()), bytes(s)),
        None => bytes(d.have()),
    };
    let many = (d.others > 0).then(|| format!("from {} {}", d.others, if d.others == 1 { "person" } else { "people" }));
    let all: Vec<String> = match &d.state {
        Stands::Waits => vec!["Waits for its turn".into()],
        Stands::Runs if d.checks => vec!["Checking what is here already".into()],
        Stands::Runs if !d.torrent.is_empty() && (d.size.is_none() || d.others == 0) => vec!["Looking for people who have it".into()],
        Stands::Runs if d.parts.is_empty() => vec!["Asking the website".into()],
        Stands::Runs => {
            let (v, left) = st.loads.pace(d);
            [Some(of()), (v > 0.0).then(|| speed(v)), left.map(|s| format!("{} left", if s < 60 { format!("{s} s") } else { span(s) })), many].into_iter().flatten().collect()
        }
        Stands::Paused => vec!["Paused".into(), of()],
        Stands::Failed(e) => vec![e.clone()],
        Stands::Done => {
            let ago = match smooth_platform::util::now() - d.ended {
                s if s < 60 => "just now".into(),
                s => format!("{} ago", span(s)),
            };
            [Some(bytes(d.size.unwrap_or_default())), Some(ago), d.programs.then(|| "has a program in it".to_string())].into_iter().flatten().collect()
        }
    };
    all.join(" · ")
}
pub fn row(ui: &mut Ui, r: Rect, d: &Download) {
    let (st, c) = (ui.st, ui.c);
    let r = r.inset(0.0, 2.0);
    let name = if d.name.is_empty() { d.url.as_str() } else { &d.name };
    let sub = words(st, d);
    let act = opens(d);
    if !matches!(act, Act::None) {
        ui.spot(r, name, 12.0, act).detail = sub.clone();
    }
    let mut q = r.inset(8.0, 0.0);
    let pic = q.cut_left(32.0);
    if d.state == Stands::Done {
        ui.picture(&IconRef::File(d.path()), pic.center(28.0, 28.0));
    } else {
        let run = d.state == Stands::Runs;
        let wrong = matches!(d.state, Stands::Failed(_));
        ui.p.ring(pic.cx(), pic.cy(), 14.0, 2.6, d.part().unwrap_or(0.0), if run { c.accent } else { c.dim }, c.track);
        ui.p.icon(if wrong { g::INFO } else { g::DOWNLOAD }, pic, 13.0, if wrong { c.warn } else { c.text });
    }
    q.cut_left(10.0);
    let mut button = |ui: &mut Ui, gl, label: &str, act| {
        let b = q.cut_right(32.0);
        let s = ui.icon_button(b.center(30.0, 30.0), gl, label, act);
        (s.tip, s.detail) = (Some(label.into()), name.into());
    };
    if d.state == Stands::Done {
        button(ui, g::CLOSE, tr("Remove from the list"), Act::Load(Do::Drop(d.id)));
        button(ui, g::FOLDER, tr("Show in folder"), Act::Reveal(d.path()));
    } else {
        button(ui, g::CLOSE, tr("Cancel"), Act::Load(Do::Drop(d.id)));
        match d.state {
            Stands::Runs | Stands::Waits => button(ui, g::PAUSE, tr("Pause"), Act::Load(Do::Pause(d.id))),
            Stands::Failed(_) => button(ui, g::RESTART, tr("Try again"), Act::Load(Do::Go(d.id))),
            _ => button(ui, g::PLAY, tr("Continue"), Act::Load(Do::Go(d.id))),
        }
    }
    q.cut_right(6.0);
    let color = if matches!(d.state, Stands::Failed(_)) { c.warn } else { c.dim };
    ui.text(name, rect(q.x, q.cy() - 19.0, q.w, 19.0), 13.0, 600, c.text);
    ui.text(&sub, rect(q.x, q.cy() + 1.0, q.w, 17.0), 11.5, 400, color);
}

// On a panel.
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = st.loads.all.len();
    (W, (36.0 + 30.0 + if n == 0 { 130.0 } else { n.min(8) as f32 * ROW }).min(ctx.h - 90.0))
}
pub fn draw(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let l = &st.loads;
    let mut h = a.cut_top(24.0);
    a.cut_top(6.0);
    let mut button = |ui: &mut Ui, gl, label: &str, act| {
        ui.icon_button(h.cut_right(32.0).center(30.0, 30.0), gl, label, act).tip = Some(label.into());
    };
    button(ui, g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Downloads)));
    button(ui, g::FOLDER, tr("Open folder"), Act::Url(folder(&st.cfg)));
    if l.all.iter().any(|d| !d.open()) {
        button(ui, g::CHECK, "Take those that are done off the list", Act::Load(Do::Tidy));
    }
    if l.busy() > 1 {
        button(ui, g::PAUSE, "Pause all", Act::Load(Do::PauseAll));
    } else if l.busy() == 0 && l.open().count() > 1 {
        button(ui, g::PLAY, "Continue all", Act::Load(Do::GoAll));
    }
    let v = l.speed();
    if v > 0.0 {
        ui.right(&speed(v), h.cut_right(90.0).inset(6.0, 0.0), 12.5, 400, c.dim);
    }
    ui.text(tr("Downloads"), h, 15.0, 600, c.text);
    if l.all.is_empty() {
        return ui.empty(a, g::DOWNLOAD, "No downloads yet", "Copy a link into the search, or connect your browser in the settings");
    }
    ui.out.body = Some((a, l.all.len() as f32 * ROW));
}
pub fn body(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area();
    for d in &st.loads.all {
        row(ui, a.cut_top(ROW), d);
    }
}

// In Start.
fn in_start(st: &State) -> Vec<&Download> {
    if st.cfg.downloads.in_start {
        st.loads.lately(smooth_platform::util::now(), IN_START)
    } else {
        vec![]
    }
}
pub fn start_height(st: &State) -> f32 {
    match in_start(st).len() {
        0 => 0.0,
        n => HEAD + n as f32 * ROW,
    }
}
pub fn start(ui: &mut Ui, a: &mut Rect) {
    let st = ui.st;
    let all = in_start(st);
    if all.is_empty() {
        return;
    }
    let mut top = a.cut_top(HEAD).inset(6.0, 0.0);
    let label = match st.loads.all.len() {
        n if n > all.len() => format!("All {n}"),
        _ => tr("Open").into(),
    };
    let w = ui.p.measure(&label, 12.0, 600) + 20.0;
    let more = top.cut_right(w).center(w, 24.0);
    ui.spot(more, &label, 9.0, Act::Open(What::Widget(Island::Downloads))).detail = tr("Downloads").into();
    ui.center(&label, more, 12.0, 600, ui.c.dim);
    ui.text(tr("Downloads"), top, 13.0, 600, ui.c.dim);
    for d in all {
        row(ui, a.cut_top(ROW), d);
    }
}

// On the bar.
/// What the island says: how far it is, or how many there are if nobody knows.
pub fn short(st: &State) -> String {
    match st.loads.part() {
        Some(p) => percent((p * 100.0) as u8),
        None => st.loads.open().count().to_string(),
    }
}
pub fn aloud(st: &State) -> String {
    let l = &st.loads;
    let n = l.open().count();
    let what = if l.busy() > 0 { "under way" } else { "stopped" };
    let v = l.speed();
    [Some(format!("{n} {what}")), l.part().map(|p| percent((p * 100.0) as u8)), (v > 0.0).then(|| speed(v))].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    fn with() -> State {
        let mut st = state();
        crate::loads::sample(&mut st.loads);
        st
    }
    #[test]
    fn each_can_be_held_gone_on_with_and_dropped() {
        let (e, st) = (Easel::new(), with());
        let out = e.draw(&st, screen(900.0), (W, 400.0), body);
        let has = |a: Do| out.spots.iter().any(|s| matches!(&s.act, Act::Load(x) if *x == a));
        assert!(has(Do::Pause(5)) && has(Do::Go(4)) && has(Do::Go(3)) && has(Do::Drop(2)) && !has(Do::Go(5)) && !has(Do::Pause(2)));
    }
    #[test]
    fn start_has_them_only_while_there_are_some() {
        let mut st = with();
        assert_eq!(start_height(&st), HEAD + 4.0 * ROW);
        st.cfg.downloads.in_start = false;
        assert_eq!(start_height(&st), 0.0);
        st.cfg.downloads.in_start = true;
        st.loads.all.clear();
        assert_eq!(start_height(&st), 0.0);
    }
    #[test]
    fn says_how_far_it_is() {
        let mut st = with();
        let w = words(&st, &st.loads.all[0]);
        assert!(w.contains("/s") && w.contains("left") && w.contains("23 people"), "{w}");
        assert_eq!(short(&st), percent(45));
        st.loads.all[0].size = None;
        assert_eq!(short(&st), "3");
    }
}
