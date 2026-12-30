//! The cards on the wallpaper. Nothing here moves, and nothing asks to be painted again.
//!
//! Brought over from Desktopsoftware by rafatahmed210907 (github.com/rafatahmed210907/desktopsoftware-claude, GPL-3.0).
use super::bar::{degrees, device_color, device_glyph, load_color, percent, sky_glyph};
use super::letters;
use super::widgets::sky_name;
use crate::desk::Do;
use crate::state::*;
use crate::ui::{g, Role, Ui};
use smooth_compose::painter::Shared;
use smooth_compose::{Bitmap, Painter, TextStyle};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::date::{minutes, Date, DAY};
use smooth_core::desk::{self, CardSize, CardStyle, Item, Kind};
use smooth_core::i18n::{capital, long_date, month, tr, weekday, weekday_short};
use smooth_core::{rect, Rect};

/// One card, as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub item: Item,
    /// Its number in the settings.
    pub n: usize,
    /// Without a ground it depends on the wallpaper whether the text has to be light.
    pub light_ink: bool,
}

const RADIUS: f32 = 14.0;
const MUSIC: char = '\u{E8D6}';
const NOTE: Color = rgb(0xf0bf3c);
/// The text of a note.
pub const NOTE_TEXT: f32 = 13.0;

impl Card {
    fn small(&self) -> bool {
        self.item.size == CardSize::Small
    }
    fn large(&self) -> bool {
        self.item.size == CardSize::Large
    }
    /// The colours it is painted in.
    pub fn palette(&self, st: &State) -> Palette {
        let accent = match st.cfg.look.accent.as_str() {
            "windows" => st.look.accent.map(rgb),
            c => Color::parse(c),
        };
        // A contrast theme is there to be seen everywhere.
        if st.contrast.is_some() {
            return st.pal;
        }
        let own = |dark| Palette::new(dark, accent.unwrap_or(st.accent), st.cfg.look.tint);
        match self.item.style {
            CardStyle::Glass => st.pal,
            CardStyle::Dark => Palette { tint: (rgb(0x36373b).alpha(0.62), rgb(0x2a2b30).alpha(0.68)), solid: rgb(0x36373b), rim: (Color::WHITE.alpha(0.10), Color::WHITE.alpha(0.10)), ..own(true) },
            CardStyle::Light => Palette { tint: (Color::WHITE.alpha(0.66), rgb(0xf4f5f8).alpha(0.72)), solid: rgb(0xf4f5f8), rim: (Color::WHITE.alpha(0.55), Color::WHITE.alpha(0.55)), ..own(false) },
            CardStyle::Plain => {
                let ink = if self.light_ink { Color::WHITE } else { rgb(0x0b0c0f) };
                Palette { text: ink, dim: ink.alpha(0.78), faint: ink.alpha(0.55), ..own(self.light_ink) }
            }
        }
    }
}

/// What a title says.
pub fn title_of(st: &State, i: &Item) -> String {
    let own = i.text.trim();
    if own.is_empty() {
        weekday(st.today().weekday()).to_uppercase()
    } else {
        own.replace('\n', " ")
    }
}
/// How high the letters of a title are, and how wide all of it is with them.
fn title_fit(st: &State, sh: &Shared, i: &Item) -> (f32, f32) {
    let text = title_of(st, i);
    let high = desk::size(Kind::Title, i.size).1 * 0.80;
    // On the screen the sizes are meant for, with a little room at its sides.
    let most = desk::MEANT.0 * 0.92;
    let one = if letters::can(&text) { letters::width(&text) } else { spaced_width(sh, &text, 100.0) / 100.0 };
    let high = high.min(most / one.max(0.01));
    (high, one * high)
}
/// The typeface of the interface for what has no letters of its own, `high` as capitals.
fn spaced(text: &str) -> impl Iterator<Item = String> + '_ {
    text.chars().map(String::from)
}
/// How much of its size a capital fills; a sign of Chinese, Japanese or Korean fills nearly all of it.
fn filled(text: &str) -> f32 {
    if text.chars().any(|c| c as u32 >= 0x2E80) {
        0.94
    } else {
        0.70
    }
}
fn spaced_width(sh: &Shared, text: &str, high: f32) -> f32 {
    let size = high / filled(text);
    spaced(text).map(|c| sh.measure(&c, size, 600, None).0 + size * 0.09).sum::<f32>() - size * 0.09
}

pub fn size(st: &State, sh: &Shared, c: &Card) -> (f32, f32) {
    let (w, h) = desk::size(c.item.kind, c.item.size);
    if c.item.kind != Kind::Title {
        return (w, h);
    }
    let pad = if c.item.style == CardStyle::Plain { 6.0 } else { h * 0.4 };
    ((title_fit(st, sh, &c.item).1 + 2.0 * pad).ceil(), h + if pad > 6.0 { h * 0.2 } else { 0.0 })
}

/// How light the wallpaper is behind a card, 0 – 1. `wall`: the small blurred copy, `r`: the card in shares of the screen.
pub fn light_behind(wall: &Bitmap, r: Rect) -> f32 {
    let (w, h) = (wall.w as f32, wall.h as f32);
    let (x0, x1) = ((r.x * w).max(0.0) as u32, ((r.right() * w).ceil().max(1.0) as u32).min(wall.w));
    let (y0, y1) = ((r.y * h).max(0.0) as u32, ((r.bottom() * h).ceil().max(1.0) as u32).min(wall.h));
    let (mut sum, mut n) = (0.0f64, 0u32);
    for y in y0..y1 {
        for x in x0..x1 {
            let at = ((y * wall.w + x) * 4) as usize;
            let [b, g, r] = [0, 1, 2].map(|k| wall.bgra[at + k] as f64);
            sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
            n += 1;
        }
    }
    (sum / n.max(1) as f64 / 255.0) as f32
}
/// Above this, dark letters are easier to read.
pub const LIGHT: f32 = 0.52;

/// The glass of a card. `wall`: the blurred wallpaper and where all of it lies, seen from the card.
pub fn ground(p: &Painter, c: &Palette, style: CardStyle, r: Rect, wall: Option<(&Bitmap, Rect)>) {
    // In a contrast theme nothing may lie on the bare wallpaper.
    if style == CardStyle::Plain && c.edge.is_none() {
        return;
    }
    match wall {
        Some((b, whole)) => p.image_part(b, whole, r, RADIUS, 1.0),
        None => p.fill(r, RADIUS, c.solid),
    }
    p.fill_gradient(r, RADIUS, &[(0.0, c.tint.0), (1.0, c.tint.1)], false);
    p.stroke(r, RADIUS, 1.0, c.edge.unwrap_or(c.rim.0));
}

pub fn draw(ui: &mut Ui, card: &Card) {
    ui.c = card.palette(ui.st);
    match card.item.kind {
        Kind::Title => title(ui, card),
        Kind::Clock => clock(ui, card),
        Kind::Calendar => calendar(ui, card),
        Kind::Todo => todo(ui, card),
        Kind::Note => note(ui, card),
        Kind::Weather => weather(ui, card),
        Kind::Music => music(ui, card),
        Kind::System => system(ui, card),
        Kind::Batteries => batteries(ui, card),
        Kind::Power => power(ui, card),
        Kind::Picture => picture(ui, card),
    }
}

fn title(ui: &mut Ui, card: &Card) {
    let st = ui.st;
    let text = title_of(st, &card.item);
    let (high, w) = title_fit(st, ui.p.shared(), &card.item);
    let ink = ui.c.text;
    // Nothing lies behind it but the wallpaper, which can be dark at one end and light at the other. A thin edge of the
    // opposite colour keeps every letter apart from it.
    if card.item.style == CardStyle::Plain && ui.c.edge.is_none() {
        let edge = if card.light_ink { Color::BLACK } else { Color::WHITE }.alpha(0.22);
        let by = (high * 0.025).clamp(1.0, 3.0);
        for k in 0..8 {
            let (dy, dx) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            title_letters(ui, &text, (dx * by, dy * by), (high, w), edge);
        }
    }
    title_letters(ui, &text, (0.0, 0.0), (high, w), ink);
}
/// `aside`: how far from the middle of the card.
fn title_letters(ui: &mut Ui, text: &str, aside: (f32, f32), (high, w): (f32, f32), ink: Color) {
    let (a, size) = (ui.p.area(), high / filled(text));
    let (x, y) = (a.cx() - w / 2.0 + aside.0, a.cy() - high / 2.0 + aside.1);
    // The signs follow each other as they do in any language that has them.
    ui.p.verbatim(|| {
        if letters::can(text) {
            return letters::draw(ui.p, text, x, y, high, ink);
        }
        // Letters that are joined, or that run to the left, stay together.
        if smooth_compose::reading::reads_rtl(text) {
            let wide = rect(aside.0, y - size * 0.5, a.w, high + size);
            return ui.center(text, wide, size, 600, ink);
        }
        let mut x = x;
        for c in spaced(text) {
            let w = ui.p.measure(&c, size, 600);
            // Lines of text are centred, capitals sit a little above that.
            ui.center(&c, rect(x - size, y - size * 0.5, w + 2.0 * size, high + size), size, 600, ink);
            x += w + size * 0.09;
        }
    });
}

fn clock(ui: &mut Ui, card: &Card) {
    let (st, c, a) = (ui.st, ui.c, ui.p.area());
    let i = &card.item;
    let (big, small, gap) = match i.size {
        CardSize::Small => (42.0, 11.5, 20.0),
        CardSize::Medium => (74.0, 15.5, 26.0),
        CardSize::Large => (118.0, 21.0, 36.0),
    };
    let time = st.clock(minutes(st.now));
    // `7:30 PM`: the letters go where the seconds are.
    let (time, half) = time.split_once(' ').unwrap_or((time.as_str(), ""));
    let side = if i.seconds { format!("{:02}", st.now.rem_euclid(60)) } else { String::new() };
    let little = big * 0.40;
    let sw = [side.as_str(), half].iter().map(|s| if s.is_empty() { 0.0 } else { ui.p.measure(s, little, 400) }).fold(0.0, f32::max);
    let w = ui.p.measure(time, big, 350);
    let high = big * 1.05 + gap;
    let top = a.cy() - high / 2.0;
    // The time itself stays in the middle; with the seconds it would hop when they come and go.
    let x = (a.cx() - w / 2.0).min(a.right() - 10.0 - sw - w - 6.0).max(4.0);
    ui.p.verbatim(|| {
        ui.p.text(time, rect(x - 4.0, top - big * 0.2, w + 12.0, big * 1.4), Ui::style(big, 350, c.text, smooth_compose::Align::Left));
        let at = rect(x + w + 6.0, top + big * 0.06, sw + 8.0, little * 1.2);
        ui.text(&side, at, little, 300, c.dim);
        ui.text(half, if side.is_empty() { at } else { at.offset(0.0, little * 1.1) }, little * if side.is_empty() { 1.0 } else { 0.8 }, 400, c.dim);
    });
    let date = capital(&long_date(st.today()));
    let date = if card.small() { format!("{} {}", weekday_short(st.today().weekday()), short_day(st.today())) } else { date };
    ui.center(&date, rect(a.x + 8.0, top + big * 1.05 + gap - small * 1.4, a.w - 16.0, small * 1.5), small, 400, c.text.alpha(0.88));
}
/// `January 20`, in the order the language has: the long date without the day of the week.
fn short_day(d: Date) -> String {
    let (all, name) = (long_date(d), weekday(d.weekday()));
    let rest = all.replacen(name, "", 1);
    rest.trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | '（' | '）' | '，' | '、')).to_string()
}

fn calendar(ui: &mut Ui, card: &Card) {
    let (st, c) = (ui.st, ui.c);
    let area = ui.p.area();
    let k = area.w / 168.0;
    let mut a = area.inset(12.0 * k, 10.0 * k);
    let today = st.today();
    let first = Date::new(today.y, today.m, 1).week_start(st.first_day());
    let weeks = ((Date::new(today.y, today.m, 1).days() - first.days()) as usize + today.month_len() as usize).div_ceil(7);
    let text = 9.6 * k;
    ui.text(&month(today.m).to_uppercase(), a.cut_top(16.0 * k), text, 700, c.accent);
    let weekend = |d: Date| d.weekday() >= 5;
    for (n, r) in a.cut_top(17.0 * k).columns(7, 0.0).into_iter().enumerate() {
        let d = first.add(n as i64);
        let name: String = weekday_short(d.weekday()).chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        ui.center(&name, r, text, 600, if weekend(d) { c.faint } else { c.dim });
    }
    let row = (a.h / weeks as f32).min(20.0 * k);
    for week in 0..weeks {
        for (n, r) in a.cut_top(row).columns(7, 0.0).into_iter().enumerate() {
            let d = first.add((week * 7 + n) as i64);
            if d.m != today.m {
                continue;
            }
            if d == today {
                ui.p.circle(r.cx(), r.cy(), (row * 0.5).min(r.w * 0.5) + 0.4 * k, c.accent);
            }
            let ink = if d == today {
                c.on_accent
            } else if weekend(d) {
                c.faint
            } else {
                c.text
            };
            ui.center(&d.d.to_string(), rect(r.x - 4.0, r.y, r.w + 8.0, r.h), text, 600, ink);
            if d != today && !card.small() && !st.agenda(d).is_empty() {
                ui.p.circle(r.cx(), r.bottom() - 1.4 * k, 1.1 * k, c.accent);
            }
        }
    }
    open(ui, area, tr("Calendar"), What::Home);
}

/// The whole card is a button, below whatever else is on it.
fn open(ui: &mut Ui, r: Rect, label: &str, what: What) {
    ui.spot(r, label, RADIUS, Act::Open(what));
}

fn badge(ui: &Ui, r: Rect, glyph: char) {
    ui.p.circle(r.cx(), r.cy(), r.h / 2.0, ui.c.accent);
    ui.p.icon(glyph, r, r.h * 0.5, ui.c.on_accent);
}

fn todo(ui: &mut Ui, card: &Card) {
    let (st, c) = (ui.st, ui.c);
    let area = ui.p.area();
    open(ui, area, tr("To do"), What::Home);
    let mut a = area.inset(15.0, 14.0);
    let left = st.todos.iter().filter(|t| !t.done).count();
    let wide = card.item.size == CardSize::Medium;
    let head = if wide {
        let h = a.cut_left(104.0);
        a.cut_left(8.0);
        h
    } else {
        let h = a.cut_top(56.0);
        a.cut_top(3.0);
        h
    };
    badge(ui, rect(head.x, head.y, 32.0, 32.0), g::TODO);
    let number = left.to_string();
    if wide {
        ui.text(&number, rect(head.x, head.bottom() - 62.0, head.w, 38.0), 32.0, 700, c.text);
        ui.text(tr("To do"), rect(head.x, head.bottom() - 22.0, head.w, 20.0), 14.0, 700, c.accent);
    } else {
        ui.right(&number, rect(head.x + 40.0, head.y - 2.0, head.w - 40.0, 34.0), 28.0, 700, c.text);
        ui.text(tr("To do"), rect(head.x, head.y + 37.0, head.w, 19.0), 14.0, 700, c.accent);
    }
    // What is left first, then what was done today.
    let all: Vec<_> = st.todos.iter().enumerate().filter(|t| !t.1.done).chain(st.todos.iter().enumerate().filter(|t| t.1.done)).collect();
    let row = if card.small() { 21.0 } else { 26.0 };
    let room = (a.h / row) as usize;
    let shown = if all.len() > room { room.saturating_sub(1) } else { all.len() };
    if all.is_empty() {
        ui.text(tr("All done"), a.cut_top(row), 13.0, 400, c.dim);
    }
    for (n, t) in &all[..shown] {
        let mut r = a.cut_top(row);
        ui.spot(rect(r.x - 4.0, r.y, r.w + 8.0, r.h), &t.text, 7.0, Act::TodoDone(*n)).role = Role::Toggle(t.done);
        let b = r.cut_left(14.0).center(13.0, 13.0);
        if t.done {
            ui.p.fill(b, 6.5, c.accent);
            ui.p.icon(g::CHECK, b, 8.0, c.on_accent);
        } else {
            ui.p.stroke(b, 6.5, 1.4, c.dim);
        }
        r.cut_left(8.0);
        ui.text(&t.text, r, 12.5, 400, if t.done { c.faint } else { c.text });
    }
    if shown < all.len() {
        ui.text(&tr("+ {} more").replace("{}", &(all.len() - shown).to_string()), a.cut_top(row), 12.0, 600, c.accent);
    }
}

/// Where the text of a note goes.
pub fn note_area(size: (f32, f32)) -> Rect {
    let mut a = rect(0.0, 0.0, size.0, size.1);
    a.cut_top(38.0);
    a.cut_bottom(if size.1 > 100.0 && size.0 > 200.0 { 30.0 } else { 12.0 });
    a.inset(14.0, 4.0)
}
/// How far the text of a note is pushed up, so that the caret can be seen.
pub fn note_shift(sh: &Shared, a: Rect, t: &smooth_core::edit::TextBox) -> f32 {
    let r = sh.caret_in(&t.display_text(), NOTE_TEXT, 400, a.w, t.display_caret());
    (r.bottom() - a.h).max(0.0)
}

fn note(ui: &mut Ui, card: &Card) {
    let (st, c) = (ui.st, ui.c);
    let area = ui.p.area();
    let writing = (st.desk.writing == Some(card.n)).then(|| st.drafts.get(&Field::Desk)).flatten();
    let head = rect(0.0, 0.0, area.w, 32.0);
    ui.p.clip(head);
    ui.p.fill(rect(0.0, 0.0, area.w, 32.0 + RADIUS), RADIUS, NOTE);
    ui.p.unclip();
    ui.text(tr("Notes"), head.inset(14.0, 0.0), 13.5, 700, rgb(0x2b2207));
    let a = note_area((area.w, area.h));
    let s = ui.spot(rect(0.0, 32.0, area.w, area.h - 32.0), tr("Notes"), 0.0, Act::Desk(Do::Write(card.n)));
    s.role = Role::Field;
    s.detail = card.item.text.clone();
    let style = TextStyle { size: NOTE_TEXT, weight: 400, align: smooth_compose::Align::Left, color: c.text, wrap: true };
    match writing {
        Some(t) => {
            let shown = t.display_text();
            let sh = ui.p.shared();
            let up = note_shift(sh, a, t);
            ui.p.clip(a.inset(-2.0, -1.0));
            let (from, to) = t.selection();
            for m in if t.composing() { vec![] } else { sh.marked_in(&shown, NOTE_TEXT, 400, a.w, from, to) } {
                ui.p.verbatim(|| ui.p.fill(m.offset(a.x, a.y - up), 3.0, c.accent.alpha(0.38)));
            }
            if let Some((from, to)) = t.preedit_range() {
                for m in sh.marked_in(&shown, NOTE_TEXT, 400, a.w, from, to) {
                    ui.p.verbatim(|| ui.p.fill(rect(a.x + m.x, a.y - up + m.bottom() - 1.5, m.w, 1.5), 0.7, c.accent));
                }
            }
            ui.p.verbatim(|| ui.p.text(&shown, rect(a.x, a.y - up, a.w, a.h + up + 400.0), style));
            // It does not blink: that would mean painting twice a second.
            let caret = sh.caret_in(&shown, NOTE_TEXT, 400, a.w, t.display_caret());
            ui.p.verbatim(|| ui.p.fill(rect(a.x + caret.x, a.y - up + caret.y, 1.6, caret.h), 0.8, c.accent));
            ui.p.unclip();
        }
        None if card.item.text.is_empty() => ui.p.text(tr("Click here and write"), a, TextStyle { color: c.faint, ..style }),
        None => ui.p.text(&card.item.text, a, style),
    }
    if card.item.edited > 0 && !card.small() {
        let when = card.item.edited;
        let day = if when.div_euclid(DAY) == st.now.div_euclid(DAY) { tr("Today").into() } else { short_day(Date::of(when)) };
        ui.text(&format!("{day}, {}", st.clock(minutes(when))), rect(14.0, area.h - 27.0, area.w - 28.0, 18.0), 11.5, 400, c.faint);
    }
}

fn weather(ui: &mut Ui, card: &Card) {
    let (st, c) = (ui.st, ui.c);
    let area = ui.p.area();
    let mut a = area.inset(15.0, 13.0);
    let Some(w) = &st.weather else {
        let set = st.cfg.weather.town.is_some();
        let what = if set { What::Weather } else { What::Settings(Page::Feeds) };
        open(ui, area, tr("Weather"), what);
        ui.p.text("⛅", rect(a.x, a.y, 50.0, 40.0), Ui::style(30.0, 400, c.text, smooth_compose::Align::Left));
        let hint = if set { tr("Weather") } else { tr("Choose a town for the weather") };
        ui.para(hint, rect(a.x, a.y + 48.0, a.w, a.h - 48.0), 13.0, c.dim);
        return;
    };
    open(ui, area, tr("Weather"), What::Weather);
    let town = st.cfg.weather.town.as_ref().map_or("", |t| t.name.as_str());
    let emoji = |ui: &Ui, s, day, r: Rect, size| ui.p.text(sky_glyph(s, day), r, Ui::style(size, 400, c.text, smooth_compose::Align::Center));
    let range = w.days.first().map_or(String::new(), |d| format!("{} – {}", degrees(st, d.low), degrees(st, d.high)));
    let mut now = if card.small() { a } else { a.cut_top(if card.large() { 74.0 } else { 62.0 }) };
    if card.small() {
        ui.text(town, now.cut_top(18.0), 13.0, 600, c.text);
        emoji(ui, w.sky, w.day, rect(now.right() - 44.0, now.y + 6.0, 44.0, 42.0), 32.0);
        ui.text(&degrees(st, w.temp), rect(now.x, now.y + 2.0, now.w - 44.0, 50.0), 40.0, 300, c.text);
        ui.text(sky_name(w.sky), rect(now.x, now.bottom() - 38.0, now.w, 18.0), 12.5, 400, c.text);
        ui.text(&range, rect(now.x, now.bottom() - 19.0, now.w, 18.0), 12.0, 400, c.dim);
        return;
    }
    emoji(ui, w.sky, w.day, now.cut_left(52.0), 40.0);
    now.cut_left(10.0);
    let tw = ui.p.measure(&degrees(st, w.temp), 44.0, 300) + 10.0;
    ui.text(&degrees(st, w.temp), now.cut_left(tw), 44.0, 300, c.text);
    ui.right(town, rect(now.x, now.cy() - 28.0, now.w, 20.0), 14.0, 600, c.text);
    ui.right(sky_name(w.sky), rect(now.x, now.cy() - 8.0, now.w, 18.0), 12.5, 400, c.dim);
    ui.right(&range, rect(now.x, now.cy() + 10.0, now.w, 18.0), 12.5, 400, c.dim);
    a.cut_top(8.0);
    let hours = a.cut_top(72.0);
    for (r, h) in hours.columns(6, 0.0).into_iter().zip(w.hours(0)) {
        ui.center(&st.clock(h.hour as i64 * 60), rect(r.x, r.y, r.w, 16.0), 11.0, 400, c.dim);
        emoji(ui, h.sky, h.light, rect(r.x, r.y + 18.0, r.w, 26.0), 18.0);
        ui.center(&degrees(st, h.temp), rect(r.x, r.y + 48.0, r.w, 18.0), 13.0, 600, c.text);
    }
    if !card.large() {
        return;
    }
    a.cut_top(10.0);
    ui.p.fill(rect(a.x, a.y, a.w, 1.0), 0.0, c.line);
    a.cut_top(8.0);
    let row = a.h / 5.0;
    for (n, d) in w.days.iter().skip(1).take(5).enumerate() {
        let mut r = rect(a.x, a.y + n as f32 * row, a.w, row);
        ui.text(&capital(weekday(d.date.weekday())), r.cut_left(130.0), 13.0, 400, c.text);
        emoji(ui, d.sky, true, r.cut_left(34.0), 15.0);
        ui.right(&degrees(st, d.high), r.cut_right(44.0), 13.0, 600, c.text);
        ui.right(&degrees(st, d.low), r.cut_right(44.0), 13.0, 400, c.dim);
    }
}

fn music(ui: &mut Ui, card: &Card) {
    use smooth_platform::media::Cmd;
    let (st, c) = (ui.st, ui.c);
    let area = ui.p.area();
    let mut a = area.inset(13.0, 13.0);
    let Some(t) = &st.track else {
        ui.p.icon(MUSIC, rect(a.x, a.cy() - 34.0, a.w, 34.0), 26.0, c.faint);
        return ui.center(tr("Nothing is playing"), rect(a.x, a.cy() + 6.0, a.w, 20.0), 13.0, 400, c.dim);
    };
    let cover = |ui: &Ui, r: Rect| match &st.cover {
        Some(k) => ui.p.image(&k.1, r, 10.0, 1.0),
        None => {
            ui.p.fill(r, 10.0, c.track);
            ui.p.icon(MUSIC, r, r.h * 0.34, c.dim);
        }
    };
    let artist = if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist };
    let keys = (t.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), t.can_next.then_some(Cmd::Next));
    let (text, buttons) = match card.item.size {
        CardSize::Medium => {
            cover(ui, a.cut_left(a.h));
            a.cut_left(14.0);
            let b = a.cut_bottom(40.0);
            (rect(a.x, a.cy() - 20.0, a.w, 40.0), b)
        }
        CardSize::Small => {
            let b = a.cut_bottom(34.0);
            cover(ui, rect(a.x, a.y, 56.0, 56.0));
            (rect(a.x, a.y + 62.0, a.w, 38.0), b)
        }
        CardSize::Large => {
            let b = a.cut_bottom(44.0);
            let text = a.cut_bottom(48.0);
            cover(ui, a.center(a.h - 6.0, a.h - 6.0));
            (text, b)
        }
    };
    let put = |ui: &Ui, s: &str, r, size, weight, col| if card.large() { ui.center(s, r, size, weight, col) } else { ui.text(s, r, size, weight, col) };
    put(ui, &t.title, rect(text.x, text.y, text.w, 21.0), 14.5, 600, c.text);
    put(ui, artist, rect(text.x, text.y + 20.0, text.w, 18.0), 12.5, 400, c.dim);
    super::home::transport_keys(ui, buttons, t.playing, keys.0, keys.1, keys.2);
}

fn system(ui: &mut Ui, card: &Card) {
    let (st, c) = (ui.st, ui.c);
    let area = ui.p.area();
    let s = &st.stats;
    let memory = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
    let disk = s.disks.first().map(|d| 1.0 - d.free as f32 / d.total.max(1) as f32);
    let all = [(tr("Processor"), g::CPU, Some(s.cpu)), (tr("Memory"), g::MEMORY, (s.mem_total > 0).then_some(memory)), (tr("Disk"), g::DISK, disk)];
    let said = |v: Option<f32>| v.map_or("–".into(), percent);
    open(ui, area, tr("Processor"), What::Widget(smooth_core::config::Island::Cpu));
    let mut a = area.inset(15.0, 14.0);
    if card.small() {
        let row = a.h / 3.0;
        for (name, _, v) in all {
            let r = a.cut_top(row);
            let line = rect(r.x, r.cy() - 13.0, r.w, 18.0);
            ui.right(&said(v), line, 12.5, 600, c.text);
            ui.text(name, rect(line.x, line.y, line.w - 40.0, line.h), 12.0, 400, c.dim);
            let b = rect(r.x, r.cy() + 9.0, r.w, 5.0);
            ui.p.fill(b, 2.5, c.track);
            if let Some(v) = v {
                ui.p.fill(rect(b.x, b.y, (b.w * v.clamp(0.0, 1.0)).max(5.0), b.h), 2.5, load_color(&c, v));
            }
        }
        return;
    }
    let rings = if card.large() { a.cut_top(130.0) } else { a.center(a.w, 112.0) };
    for (r, (name, glyph, v)) in rings.columns(3, 6.0).into_iter().zip(all) {
        let (x, y) = (r.cx(), r.y + 42.0);
        ui.p.ring(x, y, 34.0, 6.5, v.unwrap_or(0.0), load_color(&c, v.unwrap_or(0.0)), c.track);
        ui.p.icon(glyph, rect(x - 12.0, y - 24.0, 24.0, 20.0), 14.0, c.dim);
        ui.center(&said(v), rect(x - 32.0, y - 4.0, 64.0, 20.0), 14.5, 600, c.text);
        ui.center(name, rect(r.x, r.y + 88.0, r.w, 20.0), 12.5, 400, c.dim);
    }
    if card.large() {
        a.cut_top(4.0);
        let mut h: Vec<f32> = st.cpu.iter().copied().collect();
        while h.len() < 60 {
            h.insert(0, 0.0);
        }
        ui.p.chart(a, &h, 2.0, load_color(&c, s.cpu), true);
    }
}

fn batteries(ui: &mut Ui, card: &Card) {
    let (st, c) = (ui.st, ui.c);
    let area = ui.p.area();
    open(ui, area, tr("Batteries"), What::Quick(Quick::Bluetooth));
    // This computer first, if it has one.
    let own = st.battery.map(|b| {
        (
            g::BATTERY[(b.percent as usize / 10).min(10)],
            tr("This computer").to_string(),
            percent(b.percent as f32 / 100.0),
            b.percent,
            if b.charging {
                c.good
            } else if b.percent <= 15 {
                c.bad
            } else {
                c.text
            },
        )
    });
    let others = st.net.devices.iter().filter(|d| d.connected).filter_map(|d| {
        let p = d.battery?;
        Some((device_glyph(d.kind), d.name.clone(), percent(p as f32 / 100.0), p, device_color(p, &c)))
    });
    let all: Vec<_> = own.into_iter().chain(others).collect();
    let mut a = area.inset(15.0, 12.0);
    if all.is_empty() {
        ui.p.icon('\u{E962}', rect(a.x, a.cy() - 34.0, a.w, 30.0), 24.0, c.faint);
        return ui.center(tr("No wireless devices"), rect(a.x, a.cy() + 4.0, a.w, 20.0), 12.5, 400, c.dim);
    }
    let room = if card.large() { 6 } else { 3 };
    let row = (a.h / room as f32).min(54.0);
    // A few of them sit in the middle rather than at the top.
    a.cut_top((a.h - row * all.len().min(room) as f32) / 2.0);
    for (glyph, name, level, p, col) in all.into_iter().take(room) {
        let mut r = a.cut_top(row);
        ui.p.icon(glyph, r.cut_left(24.0), 18.0, c.text);
        r.cut_left(10.0);
        ui.right(&level, r.cut_right(44.0), 13.5, 600, col);
        let line = r.center(r.w, 24.0);
        if !card.small() {
            ui.text(&name, rect(line.x, line.y - 3.0, line.w - 4.0, 18.0), 13.0, 400, c.text);
        }
        let b = rect(line.x, if card.small() { line.cy() - 2.5 } else { line.y + 18.0 }, line.w - 6.0, 5.0);
        ui.p.fill(b, 2.5, c.track);
        if p > 0 {
            ui.p.fill(rect(b.x, b.y, (b.w * p as f32 / 100.0).max(5.0), b.h), 2.5, if col == c.text { c.accent } else { col });
        }
    }
}

fn power(ui: &mut Ui, card: &Card) {
    let (st, c) = (ui.st, ui.c);
    let area = ui.p.area();
    let cell = area.h / 3.0;
    let all = [(Session::ShutDown, g::POWER, tr("Shut down")), (Session::Sleep, g::MOON, tr("Sleep")), (Session::Restart, g::RESTART, tr("Restart"))];
    for (n, (what, glyph, name)) in all.into_iter().enumerate() {
        let r = rect(0.0, n as f32 * cell, area.w, cell).center(cell.min(area.w), cell);
        // Asked once more on the spot: a click on the wallpaper may be a slip.
        let sure = st.desk.asked == Some((card.n, what));
        if sure {
            ui.p.circle(r.cx(), r.cy(), cell * 0.42, c.bad);
        } else {
            // Hardly to be seen, but the whole place takes the click and not only the thin lines.
            ui.p.fill(r, cell / 2.0, c.text.alpha(0.012));
        }
        ui.p.icon(if sure { g::CHECK } else { glyph }, r, cell * 0.46, if sure { Color::WHITE } else { c.text });
        ui.spot(r, name, cell / 2.0, Act::Desk(Do::Session(card.n, what)));
    }
}

/// The key under which the picture of a card is loaded.
pub const PICTURE: &str = "desk:";

fn picture(ui: &mut Ui, card: &Card) {
    let c = ui.c;
    let area = ui.p.area();
    let file = &card.item.file;
    if file.is_empty() {
        ui.p.icon(g::PICTURE, rect(area.x, area.cy() - 32.0, area.w, 30.0), 26.0, c.dim);
        ui.center(tr("Choose a picture"), rect(area.x + 8.0, area.cy() + 6.0, area.w - 16.0, 20.0), 12.5, 400, c.dim);
        ui.spot(area, tr("Choose a picture"), RADIUS, Act::Desk(Do::Choose(card.n)));
        return;
    }
    match ui.st.icon(&format!("{PICTURE}{file}")) {
        Some(b) => ui.p.image(&b, area, RADIUS, 1.0),
        None => {
            ui.p.fill(area, RADIUS, c.track);
            ui.p.icon(g::PICTURE, area, 28.0, c.faint);
        }
    }
}

// Arranging.

/// Where the button that takes a card away is, and the corner that changes its size.
pub fn handles(size: (f32, f32)) -> (Rect, Rect) {
    const S: f32 = 24.0;
    (rect(size.0 - S - 3.0, 3.0, S, S), rect(size.0 - S, size.1 - S, S, S))
}
/// On top of a card while all of them are being arranged.
pub fn grips(p: &Painter, c: &Palette, chosen: bool) {
    let a = p.area();
    p.fill(a, RADIUS, c.accent.alpha(if chosen { 0.20 } else { 0.08 }));
    p.stroke(a, RADIUS, if chosen { 2.5 } else { 1.5 }, c.accent);
    let (gone, corner) = handles(p.size);
    p.circle(gone.cx(), gone.cy(), 11.0, rgb(0x1c1d21));
    p.icon(g::CLOSE, gone, 10.0, Color::WHITE);
    p.contours(&[vec![(corner.w - 3.0, 6.0), (corner.w - 3.0, corner.h - 3.0), (6.0, corner.h - 3.0)]], corner, c.accent);
}

pub fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Title => tr("Title"),
        Kind::Clock => tr("Clock"),
        Kind::Calendar => tr("Calendar"),
        Kind::Todo => tr("To do"),
        Kind::Note => tr("Notes"),
        Kind::Weather => tr("Weather"),
        Kind::Music => tr("Music"),
        Kind::System => tr("System"),
        Kind::Batteries => tr("Batteries"),
        Kind::Power => tr("Power"),
        Kind::Picture => tr("Picture"),
    }
}
fn kind_glyph(k: Kind) -> char {
    match k {
        Kind::Title => '\u{E8D2}',
        Kind::Clock => '\u{E823}',
        Kind::Calendar => g::CALENDAR,
        Kind::Todo => g::TODO,
        Kind::Note => '\u{E70B}',
        Kind::Weather => '\u{E753}',
        Kind::Music => MUSIC,
        Kind::System => g::CPU,
        Kind::Batteries => g::BATTERY[8],
        Kind::Power => g::POWER,
        Kind::Picture => g::PICTURE,
    }
}

/// What can be added, and the way out.
pub const TOOLS: (f32, f32) = (980.0, 118.0);
pub fn tools(ui: &mut Ui) {
    let c = ui.c;
    let mut a = ui.p.area().inset(16.0, 12.0);
    let mut head = a.cut_top(34.0);
    let w = ui.p.measure(tr("Done"), 13.0, 600) + 40.0;
    ui.button(head.cut_right(w), None, tr("Done"), crate::ui::Kind::Primary, Act::Desk(Do::Done));
    ui.text(tr("Drag a card to move it, and its corner to change its size. Esc ends it."), head.inset(4.0, 0.0), 13.0, 400, c.dim);
    a.cut_top(6.0);
    for (r, k) in a.columns(Kind::ALL.len(), 4.0).into_iter().zip(Kind::ALL) {
        ui.p.fill(r, 11.0, c.card);
        ui.p.icon(kind_glyph(*k), rect(r.x, r.y + 5.0, r.w, 24.0), 16.0, c.text);
        ui.center(kind_name(*k), rect(r.x + 3.0, r.y + 31.0, r.w - 6.0, 16.0), 11.0, 400, c.dim);
        ui.spot(r, kind_name(*k), 11.0, Act::Desk(Do::Add(*k)));
    }
}
