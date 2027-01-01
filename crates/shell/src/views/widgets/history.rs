//! The selected limit replaces the list inside the same AI panel.
use super::*;
use smooth_core::color::Color;
use smooth_core::date::minutes;
use smooth_core::usage::history::{nearest, Timeline, RECENT};
use smooth_platform::util::to_local;

// The graph uses the system accent. Lift the contrast of small labels on glass.
fn ink(st: &State) -> Color {
    let c = st.pal;
    let mut col = c.accent;
    for _ in 0..8 {
        if col.contrast(c.solid.mix(c.text, 0.14)) >= 4.5 {
            break;
        }
        col = col.mix(c.text, 0.15);
    }
    col
}

fn weekly_only(p: &Plan, w: &Window) -> bool {
    p.windows.len() == 1 && w.length == 7 * DAY
}

#[test]
fn gemini_history_offers_zoom_for_a_single_week_with_a_label() {
    let source = r#"{"name":"Gemini","windows":[{"label":"Week","minutes":10080,"used":67}]}"#;
    let mut p = smooth_core::usage::own(source, "gemini-limits.json", 10).remove(0);
    assert!(weekly_only(&p, &p.windows[0]));
    p.windows.push(Window { length: RECENT, label: "Session".into(), ..p.windows[0].clone() });
    assert!(!weekly_only(&p, &p.windows[0]));
}

fn time(st: &State, local: i64, precise: bool) -> String {
    let mut time = st.clock(minutes(local));
    if precise {
        let end = time.find(' ').unwrap_or(time.len());
        time.insert_str(end, &format!(":{:02}", local.rem_euclid(60)));
    }
    time
}

fn stamp(st: &State, at: i64, precise: bool) -> String {
    let t = to_local(at);
    let date = Date::of(t);
    format!("{} {}  ·  {}", weekday_short(date.weekday()), date.d, time(st, t, precise))
}

fn header(ui: &mut Ui, mut h: Rect, p: &Plan, w: &Window, col: Color, recent: bool) {
    let c = ui.c;
    ui.icon_button(h.cut_left(28.), g::BACK, tr("Back"), Act::UsageHistory(None));
    h.cut_left(6.);
    plan_icon(ui, &p.maker, h.cut_left(22.).center(22., 22.));
    h.cut_left(8.);
    let mut periods: Vec<_> = p.windows.iter().collect();
    periods.sort_by_key(|s| s.length);
    if periods.len() > 2 {
        periods.retain(|s| *s == w);
    }
    let mut tabs: Vec<_> = periods.into_iter().map(|period| (window_name(period), HistoryView::new(p, period), period == w && !recent)).collect();
    if weekly_only(p, w) {
        tabs.insert(0, (tr("Last 5h").to_string(), HistoryView { recent: true, ..HistoryView::new(p, w) }, recent));
    }
    let width = tabs.iter().map(|(label, _, _)| ui.p.measure(label, 12., 600) + 18.).fold(75., f32::max);
    let multiple = tabs.len() > 1;
    let bar = h.cut_right(if multiple { (width * 2. + 8.).min(232.) } else { width.clamp(104., 158.) });
    ui.p.fill(bar, 15., c.card);
    let slots = bar.inset(3., 3.).columns(tabs.len(), 2.);
    for ((label, view, selected), r) in tabs.into_iter().zip(slots) {
        if selected {
            ui.p.fill(r, 12., col.alpha(0.16));
        }
        ui.center(&label, r, 12., 600, if selected { col } else { c.dim });
        if multiple {
            ui.spot(r, &label, 12., Act::UsageHistory(Some(view))).role = Role::Radio(selected);
        }
    }
    h.cut_right(6.);
    ui.text(&p.name, h, 15., 600, c.text);
}

fn amount(v: f32) -> String {
    let rounded = (v * 10.).round() / 10.;
    if rounded.fract() == 0. {
        return percent(rounded / 100.);
    }
    let mut num = format!("{rounded:.1}");
    if smooth_core::i18n::decimal_comma() {
        num = num.replace('.', ",");
    }
    smooth_core::i18n::percent(num)
}

fn time_axis(ui: &Ui, graph: Rect, labels: Rect, axis: Timeline, reset: bool, col: Color) {
    let (st, c) = (ui.st, ui.c);
    let span = axis.end - axis.start;
    if span == 0 {
        ui.center(tr("Waiting for more readings"), labels, 12., 400, c.dim);
        return;
    }
    if reset {
        // The dashed edge belongs to the reset. The solid dot stays at the latest observation.
        let mut y = graph.y;
        while y < graph.bottom() {
            ui.p.fill(rect(graph.right() - 0.5, y, 1., 3.), 0.5, col.alpha(0.48));
            y += 6.;
        }
    }
    for (at, precise) in axis.ticks(st.h24(), to_local) {
        let local = to_local(at);
        let date = Date::of(local);
        let end = reset && at == axis.end;
        let label = if let Some(t) = axis.break_at {
            if end && date != Date::of(to_local(t)) {
                format!("{} {}", weekday_short(date.weekday()), date.d)
            } else {
                time(st, local, precise)
            }
        } else if span >= 3 * DAY {
            format!("{} {}", weekday_short(date.weekday()), date.d)
        } else if span >= DAY {
            format!("{} {}", weekday_short(date.weekday()), st.clock(minutes(local)))
        } else {
            time(st, local, precise)
        };
        let x = graph.x + graph.w * axis.fraction(at);
        let weight = if end { 600 } else { 400 };
        let width = ui.p.measure(&label, 11., weight) + 2.;
        let x = (x - width / 2.).clamp(graph.x - 2., (graph.right() + 5. - width).max(graph.x - 2.));
        let r = rect(x, labels.y + 3., width, labels.h);
        if end {
            ui.p.icon(g::CLOCK, rect(x - 14., r.y, 12., r.h), 10.5, col);
        }
        ui.center(&label, r, 11., weight, if end { col } else { c.dim });
    }
}

pub(super) fn draw(ui: &mut Ui, mut a: Rect, p: &Plan, w: &Window) {
    let (st, c, now) = (ui.st, ui.c, utc(ui.st));
    let col = ink(st);
    let line = c.accent;
    let view = st.history_open.as_ref().unwrap();
    let recent = view.recent && weekly_only(p, w);
    header(ui, a.cut_top(30.), p, w, col, recent);
    let w = &Window { resets_at: st.history.deadline(p, w, st.found.codex_since, now), ..w.clone() };
    a.cut_top(14.);
    if w.resets_at > 0 {
        let mut footer = a.cut_bottom(20.).inset(3., 0.);
        a.cut_bottom(12.);
        ui.p.icon(g::CLOCK, footer.cut_left(15.), 13., c.dim);
        footer.cut_left(7.);
        if w.resets_at > now {
            let when = stamp(st, w.resets_at, false);
            let width = ui.p.measure(&when, 12., 500) + 3.;
            ui.right(&when, footer.cut_right(width), 12., 500, c.dim);
            ui.text(&tr("resets in {}").replace("{}", &span(w.resets_at - now)), footer, 12.5, 500, c.text);
        } else {
            ui.text(tr("just reset"), footer, 12.5, 500, c.dim);
        }
    }
    ui.card(a);
    let mut inner = a.inset(16., 12.);
    let points = st.history.points(p, w, st.found.codex_since, now);
    let points = if recent { &points[points.partition_point(|p| p.0 < now - RECENT)..] } else { points };
    let Some(&(last, _)) = points.last() else {
        ui.empty(inner, g::CLOCK, tr("No numbers yet"), tr("Waiting for more readings"));
        return;
    };
    let first = points[0].0;
    let timeline = Timeline::new(w, now, first, last, recent);
    let dur = last - first;
    let hover = view.hover.filter(|t| dur > 0 && (first..=last).contains(t));
    let (at, value) = nearest(points, hover.unwrap_or(last)).unwrap();
    let mut top = inner.cut_top(36.);
    let number = amount(value);
    // Keep the translator's word order while emphasizing only the value.
    let used = if recent { tr("{} of weekly limit used") } else { tr("{} used") };
    let (before, after) = used.split_once("{}").unwrap_or(("", ""));
    let width = |s: &str| if s.is_empty() { 0. } else { ui.p.measure(s.trim(), 13., 500) + 6. };
    let number_width = ui.p.measure(&number, 28., 600) + 3.;
    let left = tr("{} left").replace("{}", &amount(100. - value));
    let badge_width = ui.p.measure(&left, 12., 600) + 22.;
    if width(before) + number_width + width(after) + badge_width + 5. <= top.w {
        let badge = top.cut_right(badge_width).inset(0., 6.);
        ui.p.fill(badge, 12., col.alpha(0.12));
        ui.center(&left, badge, 12., 600, col);
    }
    if !before.is_empty() {
        ui.text(before.trim(), top.cut_left(width(before)).offset(0., 4.), 13., 500, c.dim);
    }
    ui.text(&number, top.cut_left(number_width), 28., 600, c.text);
    if !after.is_empty() {
        top.cut_left(4.);
        ui.text(after.trim(), top.offset(0., 4.), 13., 500, c.dim);
    }
    let mut caption = inner.cut_top(19.);
    ui.p.circle(caption.x + 4., caption.cy(), 3., col);
    caption.cut_left(14.);
    let when = stamp(st, at, (1..240).contains(&dur));
    ui.text(&when, caption, 12., 400, c.dim);
    if dur == 0 && timeline.end > timeline.start {
        let wait = tr("Waiting for more readings");
        if ui.p.measure(&when, 12., 400) + ui.p.measure(wait, 11.5, 400) + 10. < caption.w {
            ui.right(wait, caption, 11.5, 400, c.dim);
        }
    }
    inner.cut_top(15.);
    let labels = inner.cut_bottom(22.);
    let axis = inner.cut_left(38.);
    inner.cut_right(6.);
    let graph = inner.inset(0., 4.);
    let (base, scale) = smooth_core::usage::history::scale(points);
    let divisions = if scale == 10. { 2 } else { 4 };
    for i in 0..=divisions {
        let f = i as f32 / divisions as f32;
        let y = graph.bottom() - graph.h * f;
        ui.text(&amount(base + scale * f), rect(axis.x, y - 8., axis.w, 16.), 11., 400, c.dim);
        let grid = c.text.alpha(if i == 0 { 0.15 } else { 0.085 });
        if timeline.break_at.is_some() {
            let gap = graph.x + graph.w * 0.8;
            ui.p.fill(rect(graph.x, y - 0.5, gap - graph.x - 8., 1.), 0., grid);
            ui.p.fill(rect(gap + 8., y - 0.5, graph.right() - gap - 8., 1.), 0., grid);
            ui.center("//", rect(gap - 8., y - 8., 16., 16.), 10., 500, c.faint);
        } else {
            ui.p.fill(rect(graph.x, y - 0.5, graph.w, 1.), 0., grid);
        }
    }
    time_axis(ui, graph, labels, timeline, w.resets_at > now, col);
    if dur > 0 {
        let coords: Vec<_> = points.iter().map(|&(time, used)| (timeline.fraction(time), (used - base) / scale)).collect();
        // Keep the theme accent visible against glass of a similar shade.
        if line.contrast(c.solid) < 2.5 {
            ui.p.timed_chart(graph, &coords, 4.5, col.alpha(0.82));
        }
        ui.p.timed_chart(graph, &coords, 2.4, line);
        // With only a few samples make the actual observations easy to distinguish.
        if coords.len() <= 10 {
            for &(x, y) in &coords {
                ui.p.circle(graph.x + graph.w * x, graph.bottom() - graph.h * y, 2.4, line);
            }
        }
        // The hover target covers the actual readings only. The unrecorded past
        // and the time still remaining in this period have no sample to show.
        let left = graph.x + graph.w * timeline.fraction(first);
        let right = graph.x + graph.w * timeline.fraction(last);
        let spot = ui.spot(rect(left, graph.y, right - left, graph.h), tr("Usage history"), 0., Act::InspectUsage { first, last });
        spot.glow = None;
        spot.detail = format!("{} · {}", when, used.replace("{}", &number));
    }
    let x = graph.x + graph.w * timeline.fraction(at);
    let y = graph.bottom() - (value - base) / scale * graph.h;
    if hover.is_some() {
        ui.p.fill(rect(x - 0.5, graph.y, 1., graph.h), 0., col.alpha(0.52));
    }
    ui.p.circle(x, y, 8., col.alpha(0.2));
    ui.p.circle(x, y, 4.7, if line.contrast(c.solid) < 2.5 { col } else { c.solid });
    ui.p.circle(x, y, 3.3, line);
}
