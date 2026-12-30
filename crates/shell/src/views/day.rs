//! All about a day: both calendars, and what the Vietnamese almanac says, in its own words.
use crate::ui::*;
use smooth_core::almanac::Almanac;
use smooth_core::date::Date;
use smooth_core::i18n::{capital, tr};
use smooth_core::{rect, Rect};

const W: f32 = 388.0;
const PAD: f32 = 16.0;
const NOTE: f32 = 26.0;

pub fn size(d: Date) -> (f32, f32) {
    let note = if Almanac::of(d).notes.is_empty() { 0.0 } else { NOTE };
    (W, PAD * 2.0 + 30.0 + note + 100.0 + 10.0 + 50.0 + 10.0 + 78.0 + 10.0 + 24.0 + 62.0)
}

pub fn draw(ui: &mut Ui, d: Date) {
    let (st, c) = (ui.st, ui.c);
    let l = Almanac::of(d);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(30.0);
    head.h = 22.0;
    let (kind, ink) = if l.good { ("Ngày hoàng đạo", c.good) } else { ("Ngày hắc đạo", c.warn) };
    let w = ui.p.measure(kind, 12.0, 600) + 4.0;
    ui.right(kind, head.cut_right(w), 12.0, 600, ink);
    ui.text(&capital(&st.long_date(d)), head, 15.0, 600, c.text);
    if !l.notes.is_empty() {
        let mut r = a.cut_top(NOTE);
        r.h = 18.0;
        ui.text(&l.notes.join(" · "), r, 12.5, 600, c.accent);
    }

    let page = |ui: &Ui, r: Rect, title: &str, day: &str, below: &str, ink| {
        ui.card(r);
        ui.center(title, rect(r.x + 6.0, r.y + 9.0, r.w - 12.0, 16.0), 11.5, 400, c.dim);
        ui.center(day, rect(r.x, r.y + 25.0, r.w, 46.0), 36.0, 600, ink);
        ui.center(below, rect(r.x + 6.0, r.y + 74.0, r.w - 12.0, 17.0), 12.0, 400, c.text);
    };
    let two = a.cut_top(100.0).columns(2, 10.0);
    page(ui, two[0], tr("Gregorian calendar"), &d.d.to_string(), &smooth_core::i18n::month_year(d), c.text);
    let month = format!("Tháng {}{}", l.lunar.1, if l.leap { " nhuận" } else { "" });
    page(ui, two[1], "Âm lịch", &l.lunar.0.to_string(), &month, c.accent);
    a.cut_top(10.0);

    let names = a.cut_top(50.0);
    ui.card(names);
    for (r, (what, name)) in names.columns(3, 0.0).into_iter().zip([("Ngày", &l.day), ("Tháng", &l.month), ("Năm", &l.year)]) {
        ui.center(what, rect(r.x, r.y + 7.0, r.w, 15.0), 11.0, 400, c.faint);
        ui.center(name, rect(r.x, r.y + 23.0, r.w, 19.0), 13.5, 600, c.text);
    }
    a.cut_top(10.0);

    let facts = [("Tiết khí", l.term), ("Nạp âm", l.element), ("Trực", l.officer), ("Sao", l.star), ("Xung tuổi", l.clash), ("Thần", l.spirit)];
    for pair in facts.chunks(2) {
        for (mut r, (what, value)) in a.cut_top(26.0).columns(2, 14.0).into_iter().zip(pair) {
            let w = ui.p.measure(value, 12.5, 600) + 4.0;
            ui.right(value, r.cut_right(w), 12.5, 600, c.text);
            ui.text(what, r, 12.0, 400, c.dim);
        }
    }
    a.cut_top(10.0);

    ui.text("Giờ hoàng đạo", a.cut_top(24.0), 12.5, 600, c.dim);
    for three in l.hours.chunks(3) {
        for (r, (sign, from, to)) in a.cut_top(31.0).inset(0.0, 1.5).columns(3, 6.0).into_iter().zip(three) {
            ui.card(r);
            ui.center(&format!("{sign}  {from}–{to}"), r, 12.5, 600, c.text);
        }
    }
}
