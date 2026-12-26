//! The event rows in Home, the full day list and a snapshot of the chosen event.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::date::{clock, minutes, Date};
use smooth_core::i18n::{capital, long_date, tr};
use smooth_core::ics::Event;
use smooth_core::{rect, Rect};
use std::rc::Rc;

const PAD: f32 = 18.0;
const HEAD: f32 = 46.0;
const WIDTH: f32 = 456.0;
const ROW: f32 = 40.0;

pub fn marker(c: Palette, color: Option<u32>) -> Color {
    let Some(hex) = color else { return c.accent };
    let mut tint = rgb(hex);
    for _ in 0..16 {
        if tint.contrast(c.solid) >= 3.0 {
            break;
        }
        tint = tint.mix(c.text, 0.1);
    }
    tint
}

fn title(e: &Event) -> &str {
    if e.title.is_empty() {
        tr("Untitled event")
    } else {
        &e.title
    }
}

fn when(e: &Event, h24: bool) -> String {
    let date = |d: Date| format!("{} {}", capital(&long_date(d)), d.y);
    let start = Date::of(e.start);
    let end = Date::of(if e.all_day && e.end > e.start { e.end - 1 } else { e.end });
    if e.all_day {
        let dates = if end > start { format!("{} – {}", date(start), date(end)) } else { date(start) };
        return format!("{dates} · {}", tr("All day"));
    }
    let from = format!("{} · {}", date(start), clock(minutes(e.start), h24));
    if e.end <= e.start {
        return from;
    }
    let until = clock(minutes(e.end), h24);
    if end == start {
        format!("{from} – {until}")
    } else {
        format!("{from} – {} · {until}", date(end))
    }
}

pub fn row(ui: &mut Ui, mut r: Rect, item: &AgendaItem, full: bool, more: usize) {
    let (st, c) = (ui.st, ui.c);
    let e = &item.event;
    let past = if e.all_day { st.day < st.today() } else { e.end.max(e.start) < st.now };
    let tint = marker(c, e.color);
    ui.p.fill(r, 11.0, c.card);
    if more > 0 {
        let b = r.cut_right(46.0);
        ui.button(b.center(44.0, 30.0), None, &format!("+{more}"), Kind::Quiet, Act::Open(What::Events)).detail = tr("All events").into();
    }
    if let Some(k) = item.own {
        ui.icon_button(r.cut_right(32.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::EventDelete(k));
    }
    let title = title(e);
    let action = Act::Open(What::Event(Rc::new(e.as_ref().clone()), full));
    ui.spot(r, title, 11.0, action).detail = when(e, st.h24());
    ui.p.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, if past { tint.alpha(0.65) } else { tint });
    r.cut_left(18.0);
    let time = if e.all_day { tr("All day").to_string() } else { clock(minutes(e.start), st.h24()) };
    ui.text(&time, r.cut_left(64.0), 12.5, 600, c.dim);
    ui.p.icon(g::RIGHT, r.cut_right(26.0), 11.0, c.faint);
    let w = ui.p.measure(title, 13.0, 400).min(r.w);
    ui.text(title, r, 13.0, 400, if past { c.dim } else { c.text });
    if !e.place.is_empty() && r.w - w > 60.0 {
        r.cut_left(w + 10.0);
        ui.text(&e.place, r, 12.0, 400, c.faint);
    }
}

fn lines<'a>(e: &'a Event, time: &'a str) -> impl Iterator<Item = (&'a str, f32)> {
    [(title(e), 20.0), (time, 14.0), (e.place.as_str(), 14.0), (e.description.as_ref(), 14.0)].into_iter().filter(|(s, _)| !s.is_empty())
}

pub fn accessible_title(e: &Event, h24: bool) -> String {
    let time = when(e, h24);
    let text = lines(e, &time).map(|(s, _)| s).collect::<Vec<_>>().join(", ");
    format!("{} · {text}", tr("Event details"))
}

fn height(st: &State, sh: &Shared, w: &What, width: f32) -> f32 {
    if let What::Event(e, _) = w {
        lines(e, &when(e, st.h24())).map(|(s, size)| sh.measure(s, size, 400, Some(width)).1.ceil() + 14.0).sum()
    } else {
        st.agenda(st.day).len().max(1) as f32 * ROW
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, w: &What) -> (f32, f32) {
    let content = height(st, sh, w, WIDTH - 2.0 * PAD);
    (WIDTH, (2.0 * PAD + HEAD + content.min(400.0)).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, w: &What) {
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(HEAD);
    head.h = 32.0;
    let back = if matches!(w, What::Event(_, true)) { What::Events } else { What::Home };
    ui.icon_button(head.cut_left(32.0), g::BACK, tr("Back"), Act::Open(back));
    ui.icon_button(head.cut_right(32.0), g::CLOSE, tr("Close"), Act::Close);
    head.cut_left(8.0);
    if let What::Event(e, _) = w {
        ui.p.circle(head.x + 5.0, head.cy(), 5.0, marker(ui.c, e.color));
        head.cut_left(18.0);
        ui.text(if e.calendar.is_empty() { tr("Local calendar") } else { &e.calendar }, head, 14.0, 600, ui.c.text);
    } else {
        ui.text(&capital(&long_date(ui.st.day)), head, 16.0, 600, ui.c.text);
    }
    ui.out.body = Some((a, height(ui.st, ui.p.shared(), w, a.w)));
}

pub fn body(ui: &mut Ui, w: &What) {
    let mut a = ui.p.area();
    if let What::Event(e, _) = w {
        for (i, (text, size)) in lines(e, &when(e, ui.st.h24())).enumerate() {
            let color = if i == 0 {
                ui.c.text
            } else if i == 1 {
                marker(ui.c, e.color).mix(ui.c.text, 0.30)
            } else {
                ui.c.dim
            };
            let h = ui.para(text, a, size, color);
            a.cut_top(h.ceil() + 14.0);
        }
    } else {
        let list = ui.st.agenda(ui.st.day);
        if list.is_empty() {
            ui.text(tr("Nothing planned"), a, 13.0, 400, ui.c.dim);
        }
        for item in &list {
            row(ui, a.cut_top(ROW).inset(0.0, 2.0), item, true, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusive_end_for_all_day_events_and_both_dates_for_overnight_events() {
        let day = Date::new(2026, 12, 31);
        let mut event = Event { start: day.at(0), end: day.add(1).at(0), all_day: true, ..Event::default() };
        assert!(!when(&event, true).contains("2027"));
        event.all_day = false;
        event.start = day.at(23 * 60);
        let s = when(&event, true);
        assert!(s.contains("2027") && s.contains("23:00") && s.contains("0:00"));
    }
}
