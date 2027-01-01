//! The pill's main panel: music, timer, things kept, the day.
use super::bar::{greeting, music_color};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::date::{countdown, minutes, part, Part};
use smooth_core::i18n::{capital, pair, tr, weekday_short};
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};

const W: f32 = 456.0;
const PAD: f32 = 18.0;
/// The list under the tabs, with three notifications in it, and with six.
const LIST: f32 = 186.0;
const LIST_MOST: f32 = 406.0;
/// Shorter than this a list is of no use.
const SHORT: f32 = 120.0;
/// A row in the list of the day, and how many of them show at once.
const EVENT: f32 = 40.0;
const EVENTS: usize = 4;

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    [(h.stash, Tab::Stash), (h.todo, Tab::Todo), (h.notifications, Tab::Notes)].into_iter().filter(|t| t.0).map(|t| t.1).collect()
}
fn has_lyrics(st: &State) -> bool {
    st.cfg.pill.lyrics && st.music().is_some()
}
/// The tab on show; the chosen one may have been switched off.
fn tab(st: &State) -> Option<Tab> {
    // The words have their button where the song is.
    if st.tab == Tab::Lyrics && has_lyrics(st) {
        return Some(Tab::Lyrics);
    }
    let t = tabs(st);
    t.iter().copied().find(|x| *x == st.tab).or(t.first().copied())
}
fn weeks(st: &State) -> usize {
    if !st.month {
        return 1;
    }
    let (first, len) = st.month_of(st.day);
    let start = first.week_start(st.first_day());
    ((first.days() - start.days() + len) as usize).div_ceil(7)
}

/// What there is room for.
struct Parts {
    media: bool,
    timer: bool,
    /// How tall the list under the tabs is.
    list: Option<f32>,
    events: usize,
}
impl Parts {
    fn height(&self, st: &State, weeks: usize) -> f32 {
        let mut y = PAD + 50.0 + 12.0;
        if self.media {
            y += 116.0 + 10.0;
        }
        if self.timer {
            y += 52.0 + 10.0;
        }
        if let Some(list) = self.list {
            // A single list needs no switch above it.
            y += if tabs(st).len() > 1 { 36.0 + 10.0 } else { 0.0 } + list + 10.0;
        }
        if st.cfg.home.calendar {
            y += 34.0 + 22.0 + weeks as f32 * 40.0 + 8.0 + self.events as f32 * EVENT + 8.0 + 40.0 + PAD - 4.0;
        }
        y
    }
}
/// The field for a new event is at the very end. To keep it in reach on a low screen the day shows fewer events and the
/// list gets shorter. What is above the calendar leaves only for the whole month, and is back when that is closed.
fn parts(st: &State, ctx: Ctx) -> Parts {
    let (h, room) = (&st.cfg.home, crate::layout::room(st, ctx));
    let mut p = Parts { media: h.media && st.track.is_some(), timer: h.timer, list: tab(st).map(|_| SHORT), events: 1 };
    if h.calendar && st.month {
        // As for the longest month, so that nothing comes and goes from one to the next.
        let leaving: [fn(&mut Parts); 3] = [|p| p.list = None, |p| p.timer = false, |p| p.media = false];
        for leave in leaving {
            if p.height(st, 6) > room {
                leave(&mut p);
            }
        }
    }
    let weeks = weeks(st);
    let more = ((room - p.height(st, weeks)) / EVENT).max(0.0) as usize;
    p.events = st.agenda(st.day).len().min(EVENTS).min(1 + more).max(1);
    let most = SHORT + room - p.height(st, weeks);
    // A longer list leaves the bar free, and a little air above the panel.
    let roomy = needs(st).min(LIST_MOST).min(most - crate::layout::strip(st) - 16.0);
    p.list = p.list.map(|_| most.min(LIST).max(roomy).max(SHORT));
    p
}
/// How tall the list has to be for all that waits there. The same for every tab, so that they stay where they are when
/// another one is chosen. What was copied is always a lot, and has a window of its own.
fn needs(st: &State) -> f32 {
    tabs(st).into_iter().map(|t| if t == Tab::Stash { 0.0 } else { rows(st, t) as f32 * row_height(t) + if t == Tab::Todo { 42.0 } else { 34.0 } }).fold(0.0, f32::max)
}
/// Whether the whole month leaves no room for the lists.
pub fn crowded_out(st: &State, ctx: Ctx) -> bool {
    tab(st).is_some() && parts(st, ctx).list.is_none()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W, parts(st, ctx).height(st, weeks(st)).min(ctx.h - 24.0))
}

pub fn player_size(st: &State) -> (f32, f32) {
    let top = if st.track.is_some() { 116.0 } else { 50.0 };
    let extra = if st.track.is_some() && tab(st) == Some(Tab::Lyrics) {
        10.0 + LIST
    } else {
        // Timer + Recently used apps + Quick stats + Latest stash
        10.0 + 52.0 + 10.0 + 84.0 + 10.0 + 58.0 + 10.0 + 54.0
    };
    (W, PAD * 2.0 + top + extra)
}
pub fn draw_player(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    if st.track.is_some() {
        media(ui, a.cut_top(116.0));
        a.cut_top(10.0);
        if tab(st) == Some(Tab::Lyrics) {
            match rows(st, Tab::Lyrics) {
                0 => no_words(ui, a),
                n => ui.out.body = Some((a, n as f32 * row_height(Tab::Lyrics))),
            }
            return;
        }
    } else {
        let mut head = a.cut_top(50.0);
        a.cut_top(10.0);
        let set = head.cut_right(36.0);
        ui.icon_button(set.center(34.0, 34.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
        if let Some(r) = st.update.newer() {
            let b = head.cut_right(36.0).center(30.0, 30.0);
            ui.chosen(b, 15.0, 0.18);
            ui.p.icon(g::DOWNLOAD, b, 14.0, c.accent);
            ui.spot(b, &tr("Update to {}").replace("{}", &r.version.to_string()), 15.0, Act::Open(What::Update));
            head.cut_right(8.0);
        }
        let time = st.clock(minutes(st.now));
        let w = ui.p.measure(&time, 30.0, 600) + 6.0;
        ui.right(&time, head.cut_right(w), 30.0, 600, c.text);
        head.cut_right(10.0);
        ui.text(&greeting(st), rect(head.x, head.y + 2.0, head.w, 26.0), 19.0, 600, c.text);
        ui.text(&capital(&st.long_date(st.today())), rect(head.x, head.y + 28.0, head.w, 18.0), 12.5, 400, c.dim);
    }
    timer(ui, a.cut_top(52.0));
    a.cut_top(10.0);
    recent_apps(ui, a.cut_top(84.0));
    a.cut_top(10.0);
    quick_stats(ui, a.cut_top(58.0));
    a.cut_top(10.0);
    latest_stash(ui, a.cut_top(54.0));
}

fn recent_app_ids(st: &State) -> Vec<String> {
    let mut ids: Vec<String> = st.screen.top(st.today(), 6).into_iter().map(|(id, _)| id).collect();
    for t in &st.tasks {
        if ids.len() >= 6 {
            break;
        }
        if !ids.iter().any(|x| x == &t.id) {
            ids.push(t.id.clone());
        }
    }
    ids.truncate(6);
    ids
}

fn recent_apps(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(12.0, 9.0);
    ui.text(tr("Recently used apps"), a.cut_top(18.0), 12.0, 600, c.dim);
    a.cut_top(6.0);
    let ids = recent_app_ids(st);
    if ids.is_empty() {
        ui.text(tr("Nothing here yet"), a, 12.5, 400, c.faint);
        return;
    }
    let cols = a.columns(6, 8.0);
    for (id, slot) in ids.into_iter().zip(cols) {
        let name = st.app_name(&id);
        let tile = slot.center(slot.w, 40.0);
        ui.plate(tile, 10.0, c.card);
        ui.picture(&IconRef::App(id.clone()), tile.center(24.0, 24.0));
        let s = ui.spot(tile, &name, 10.0, Act::App(id));
        s.tip = Some(name);
    }
}

fn quick_stats(ui: &mut Ui, r: Rect) {
    use smooth_core::config::Island;
    let (st, c) = (ui.st, ui.c);
    let first = match &st.weather {
        Some(w) => (None, Some(super::bar::sky_glyph(w.sky, w.day)), tr("Weather"), super::bar::degrees(st, w.temp), Act::Toggle(What::Weather)),
        None => (Some(g::BELL), None, tr("Notifications"), st.unread().to_string(), Act::Toggle(What::Calendar)),
    };
    let todo_n = st.todos.iter().filter(|t| !t.done).count();
    let items = [
        first,
        (Some(g::TODO), None, tr("To do"), todo_n.to_string(), Act::Toggle(What::Calendar)),
        (Some(g::TIMER), None, tr("Screen time"), smooth_core::i18n::span(st.screen.total(st.today())), Act::Toggle(What::Widget(Island::ScreenTime))),
    ];
    let cols = r.columns(3, 8.0);
    for ((glyph, emoji, label, val, act), cell) in items.into_iter().zip(cols) {
        ui.card(cell);
        ui.spot(cell, &format!("{label}: {val}"), 14.0, act);
        let mut q = cell.inset(11.0, 9.0);
        let ic = q.cut_left(30.0).center(30.0, 30.0);
        ui.plate(ic, 8.0, c.card);
        if let Some(gl) = glyph {
            ui.p.icon(gl, ic, 14.0, c.dim);
        } else if let Some(em) = emoji {
            ui.center(em, ic, 14.0, 400, c.text);
        }
        q.cut_left(9.0);
        let stack = q.center(q.w, 34.0);
        ui.text(&val, rect(stack.x, stack.y, stack.w, 19.0), 14.0, 600, c.text);
        ui.text(label, rect(stack.x, stack.y + 18.0, stack.w, 16.0), 11.0, 400, c.dim);
    }
}

fn latest_stash(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(12.0, 9.0);
    let all_label = tr("All");
    let all_w = (ui.p.measure(all_label, 12.0, 600) + 24.0).max(50.0);
    let btn = a.cut_right(all_w).center(all_w, 30.0);
    ui.button(btn, None, all_label, Kind::Normal, Act::Open(What::Clips)).tip = Some(tr("Show everything").into());
    a.cut_right(10.0);
    if let Some(item) = st.stash.items.first() {
        let title = super::clips::title(item);
        let s = ui.spot(rect(r.x, r.y, a.right() - r.x, r.h), &format!("{}: {title}", tr("Copy")), 14.0, Act::StashCopy(item.id));
        s.alt = Act::Open(What::Menu(Menu::Stash(item.id)));
        s.take = Some(item.id);
        super::clips::tile(ui, item, a.cut_left(34.0).center(34.0, 34.0), 9.0);
        a.cut_left(10.0);
        let stack = a.center(a.w, 34.0);
        ui.p.verbatim(|| ui.text(&title, rect(stack.x, stack.y, stack.w, 19.0), 13.0, 600, c.text));
        let about = super::clips::about(item);
        let when = ago(st, item.at);
        let meta = if about.is_empty() { format!("{} · {when}", tr("Stash")) } else { format!("{about} · {when}") };
        ui.text(&meta, rect(stack.x, stack.y + 18.0, stack.w, 16.0), 11.0, 400, c.dim);
    } else {
        let ic = a.cut_left(34.0).center(34.0, 34.0);
        ui.plate(ic, 9.0, c.card);
        ui.p.icon(g::STASH, ic, 14.0, c.dim);
        a.cut_left(10.0);
        let stack = a.center(a.w, 34.0);
        ui.text(tr("Stash"), rect(stack.x, stack.y, stack.w, 19.0), 13.0, 600, c.text);
        ui.text(tr("Nothing here yet"), rect(stack.x, stack.y + 18.0, stack.w, 16.0), 11.0, 400, c.faint);
    }
}
fn no_words(ui: &mut Ui, list: Rect) {
    let st = ui.st;
    // Until there is an answer it only says whose words they are going to be.
    let title = if st.lyrics.is_some() { tr("No lyrics for this song") } else { st.track.as_ref().map_or("", |t| &t.title) };
    ui.empty(list, g::TEXT, title, tr("They come from lrclib.net"));
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let parts = parts(st, ui.ctx);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(50.0);
    a.cut_top(12.0);
    let set = head.cut_right(36.0);
    ui.icon_button(set.center(34.0, 34.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    if let Some(r) = st.update.newer() {
        let b = head.cut_right(36.0).center(30.0, 30.0);
        ui.chosen(b, 15.0, 0.18);
        ui.p.icon(g::DOWNLOAD, b, 14.0, c.accent);
        ui.spot(b, &tr("Update to {}").replace("{}", &r.version.to_string()), 15.0, Act::Open(What::Update));
        head.cut_right(8.0);
    }
    let time = st.clock(minutes(st.now));
    let w = ui.p.measure(&time, 30.0, 600) + 6.0;
    ui.right(&time, head.cut_right(w), 30.0, 600, c.text);
    head.cut_right(10.0);
    ui.text(&greeting(st), rect(head.x, head.y + 2.0, head.w, 26.0), 19.0, 600, c.text);
    let mut date = capital(&st.long_date(st.today()));
    if let Some(d) = st.second(st.today()) {
        date += &format!(" · {}", d.full);
    }
    ui.text(&date, rect(head.x, head.y + 28.0, head.w, 18.0), 12.5, 400, c.dim);

    if parts.media {
        media(ui, a.cut_top(116.0));
        a.cut_top(10.0);
    }
    if parts.timer {
        timer(ui, a.cut_top(52.0));
        a.cut_top(10.0);
    }
    if let (Some(on), Some(height)) = (tab(st), parts.list) {
        if tabs(st).len() > 1 {
            let items: Vec<_> = tabs(st)
                .into_iter()
                .map(|t| {
                    let (name, n) = match t {
                        Tab::Stash => (tr("Stash"), 0),
                        Tab::Todo => (tr("To do"), st.todos.iter().filter(|t| !t.done).count()),
                        Tab::Notes => (tr("Notifications"), st.unread()),
                        Tab::Lyrics => (tr("Lyrics"), 0),
                    };
                    (if n > 0 { format!("{name}  {n}") } else { name.to_string() }, t == on, Act::Tab(t))
                })
                .collect();
            ui.segments(a.cut_top(36.0), &items);
            a.cut_top(10.0);
        }
        let mut list = a.cut_top(height);
        a.cut_top(10.0);
        if on == Tab::Todo {
            ui.field(list.cut_bottom(36.0), Field::Todo, tr("Add a to-do"), Some(g::ADD), 13.0);
            list.cut_bottom(6.0);
        }
        let rows = rows(st, on);
        if on == Tab::Notes && rows > 0 {
            ui.button(list.cut_bottom(28.0).center(170.0, 28.0), None, tr("Clear everything"), Kind::Quiet, Act::NotesClear);
            list.cut_bottom(6.0);
        }
        if on == Tab::Stash && rows > 0 {
            // The two buttons wait below the rows, and only the rows scroll: at the end of a long list
            // they would be a scroll away.
            let foot = list.cut_bottom(28.0);
            if let [more, clear] = foot.center(foot.w.min(340.0), 28.0).columns(2, 8.0)[..] {
                ui.button(more, None, tr("Show everything"), Kind::Quiet, Act::Open(What::Clips));
                ui.button(clear, None, tr("Clear everything"), Kind::Quiet, Act::StashClear);
            }
            list.cut_bottom(6.0);
        }
        if rows == 0 {
            match on {
                Tab::Stash => ui.empty(list, g::STASH, tr("Nothing here yet"), tr("What you copy waits here for you")),
                Tab::Todo => ui.empty(list, g::TODO, tr("All done"), tr("Write down what you must not forget")),
                Tab::Notes if st.notes_denied => {
                    ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
                    let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, 32.0);
                    ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
                }
                Tab::Notes => ui.empty(list, g::BELL, tr("No notifications"), tr("Enjoy the quiet")),
                Tab::Lyrics => no_words(ui, list),
            }
        } else {
            ui.out.body = Some((list, rows as f32 * row_height(on)));
        }
    }
    if st.cfg.home.calendar {
        calendar(ui, a, parts.events, None, 40.0);
    }
}

/// Width of the clock's panel with Notifications and To do side by side.
pub const CAL_W: f32 = 640.0;
pub const CAL_SPLIT_NOTES: f32 = 0.58;
pub const CAL_SPLIT_TODO: f32 = 0.42;
const CAL_COL_GAP: f32 = 10.0;
const CAL_HEAD_H: f32 = 28.0;
const CAL_CARD_PAD: f32 = 8.0;
const CAL_MIN_LIST: f32 = 108.0;
/// Split the lower Calendar area into two cards using the smoothly animated `clock_split` ratio.
pub fn month_cols(st: &State, a: Rect) -> [Rect; 2] {
    let ratio = st.clock_split.clamp(CAL_SPLIT_TODO, CAL_SPLIT_NOTES);
    let left_w = ((a.w - CAL_COL_GAP) * ratio).round();
    let right_w = a.w - CAL_COL_GAP - left_w;
    [rect(a.x, a.y, left_w, a.h), rect(a.x + left_w + CAL_COL_GAP, a.y, right_w, a.h)]
}
/// Local Y coordinate where the lower Notifications / To do cards begin in `What::Calendar`.
pub fn month_split_y(st: &State, ctx: Ctx) -> f32 {
    let (wks, row_h, events, _, _) = month_layout(st, ctx);
    PAD + 34.0 + 22.0 + wks as f32 * row_h + 8.0 + events as f32 * EVENT + 8.0 + 40.0 + 10.0
}
/// Current logical X divider between the Notifications and To do cards in `What::Calendar`.
pub fn month_split_x(st: &State) -> f32 {
    let inner = rect(PAD, 0.0, CAL_W - PAD * 2.0, 1.0);
    month_cols(st, inner)[0].right() + CAL_COL_GAP * 0.5
}
/// Which Calendar card should expand for a pointer at surface-local `lx` (handling RTL mirroring).
pub fn month_hover_target(st: &State, lx: f32) -> Option<Tab> {
    let logical_x = if st.rtl { CAL_W - lx } else { lx };
    let split_x = month_split_x(st);
    if st.clock_tab != Tab::Todo && logical_x > split_x + 16.0 {
        Some(Tab::Todo)
    } else if st.clock_tab != Tab::Notes && logical_x < split_x - 16.0 {
        Some(Tab::Notes)
    } else {
        None
    }
}
fn month_layout(st: &State, ctx: Ctx) -> (usize, f32, usize, f32, f32) {
    // Pad the expanded month to six weeks so 4-, 5-, and 6-week months keep the same height.
    let wks = if st.month { 6 } else { 1 };
    let side_chrome = 10.0 + CAL_CARD_PAD * 2.0 + CAL_HEAD_H + 6.0;
    let room = crate::layout::room(st, ctx);
    let fixed_chrome = PAD + 34.0 + 22.0 + 8.0 + 8.0 + 40.0 + side_chrome + PAD - 4.0;
    let max_events = if st.month { 2 } else { EVENTS };
    let avail_for_grid = room - fixed_chrome - EVENT - CAL_MIN_LIST;
    let row_h = if st.month { (avail_for_grid / wks as f32).clamp(22.0, 40.0).floor() } else { 40.0 };
    let cal_top = PAD + 34.0 + 22.0 + wks as f32 * row_h + 8.0 + 8.0 + 40.0;
    let fit_events = ((room - cal_top - side_chrome - CAL_MIN_LIST - PAD + 4.0) / EVENT).max(1.0) as usize;
    let events = st.agenda(st.day).len().clamp(1, max_events).min(fit_events);
    let list_h = (room - cal_top - events as f32 * EVENT - side_chrome - PAD + 4.0).clamp(CAL_MIN_LIST, 260.0);
    let total = cal_top + events as f32 * EVENT + side_chrome + list_h + PAD - 4.0;
    (wks, row_h, events, list_h, total.min(room))
}
pub fn month_size(st: &State, ctx: Ctx) -> (f32, f32) {
    (CAL_W, month_layout(st, ctx).4)
}
/// Compact (1-week) calendar that expands to the full month on click, with hover-expanding Notifications and To do cards.
pub fn month(ui: &mut Ui) {
    let (st, ctx, c) = (ui.st, ui.ctx, ui.c);
    let (wks, row_h, events, list_h, _) = month_layout(st, ctx);
    let mut a = ui.p.area().inset(PAD, PAD);
    let cal_h = 34.0 + 22.0 + wks as f32 * row_h + 8.0 + events as f32 * EVENT + 8.0 + 40.0;
    calendar(ui, a.cut_top(cal_h), events, Some(wks), row_h);
    a.cut_top(10.0);
    let cards_h = (CAL_CARD_PAD * 2.0 + CAL_HEAD_H + 6.0 + list_h).min(a.h);
    let cards_r = a.cut_top(cards_h);
    let [left_card, right_card] = month_cols(st, cards_r);
    ui.card(left_card);
    ui.card(right_card);

    let mut left_in = left_card.inset(10.0, CAL_CARD_PAD);
    let mut right_in = right_card.inset(10.0, CAL_CARD_PAD);
    let mut nh = left_in.cut_top(CAL_HEAD_H);
    let th = right_in.cut_top(CAL_HEAD_H);
    let notes_n = st.unread();
    let notes_label = if notes_n > 0 { format!("{}  {notes_n}", tr("Notifications")) } else { tr("Notifications").to_string() };
    let clear_w = (ui.p.measure(tr("Clear everything"), 13.0, 600) + 24.0).min(nh.w * 0.54);
    if !st.note_rows().is_empty() && nh.w >= 190.0 {
        ui.button(nh.cut_right(clear_w).center(clear_w, 24.0), None, tr("Clear everything"), Kind::Quiet, Act::NotesClear);
    }
    ui.text(&notes_label, nh, 13.0, 600, c.text);
    let todo_n = st.todos.iter().filter(|t| !t.done).count();
    let todo_label = if todo_n > 0 { format!("{}  {todo_n}", tr("To do")) } else { tr("To do").to_string() };
    ui.text(&todo_label, th, 13.0, 600, c.text);

    left_in.cut_top(6.0);
    right_in.cut_top(6.0);
    let todo_foot = right_in.cut_bottom(36.0);
    right_in.cut_bottom(6.0);
    ui.field(todo_foot, Field::Todo, tr("Add a to-do"), Some(g::ADD), 12.5);

    let nr = st.note_rows().len();
    let tr_n = st.todos.len();
    if nr == 0 {
        if st.notes_denied {
            ui.empty(rect(left_in.x, left_in.y, left_in.w, (left_in.h - 36.0).max(0.0)), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
            let b = rect(left_in.cx() - 72.0, left_in.bottom() - 36.0, 144.0, 30.0);
            ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
        } else {
            ui.empty(left_in, g::BELL, tr("No notifications"), tr("Enjoy the quiet"));
        }
    }
    if tr_n == 0 {
        ui.empty(right_in, g::TODO, tr("All done"), tr("Write down what you must not forget"));
    }
    let notes_h = nr as f32 * row_height(Tab::Notes);
    let todo_h = tr_n as f32 * row_height(Tab::Todo);
    if notes_h > 0.0 {
        ui.out.body = Some((left_in, notes_h));
    }
    if todo_h > 0.0 {
        ui.out.side = Some((right_in, todo_h));
    }
}
pub fn month_body(ui: &mut Ui) {
    draw_notes_list(ui, ui.p.area());
}
pub fn month_side(ui: &mut Ui) {
    draw_todo_list(ui, ui.p.area());
}

fn player_target(st: &State, source: &str) -> Option<Act> {
    if source.is_empty() {
        return None;
    }
    let windows = st.wins.iter().filter_map(|w| Some((st.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
    if let Some(id) = smooth_core::tasks::media_owner(source, windows) {
        return Some(Act::App(id.to_owned()));
    }
    let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
    let idx = smooth_core::tasks::media_app(source, &apps)?;
    Some(Act::Launch(st.apps[idx].id.clone()))
}

/// The name of a program that plays. Some go by a file, others by a number.
pub fn player_name(st: &State, source: &str) -> String {
    match player_target(st, source) {
        Some(Act::App(id) | Act::Launch(id)) => st.app_name(&id),
        _ => st.app_name(source),
    }
}

fn media(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.track else { return };
    let tint = music_color(st);
    let open = player_target(st, &t.app).map(|act| match act {
        Act::App(id) => Act::Playing(id),
        other => other,
    });
    ui.wash(r, 18.0, tint, 0.07);
    let mut a = r.inset(12.0, 12.0);
    let cover = a.cut_left(92.0);
    match &st.cover {
        Some(k) => ui.p.image(&k.1, cover, 13.0, 1.0),
        None => {
            ui.plate(cover, 13.0, c.track);
            ui.picture(&IconRef::App(t.app.clone()), cover.center(44.0, 44.0));
        }
    }
    if let Some(act) = &open {
        let s = ui.spot(cover, tr("Open"), 13.0, act.clone());
        s.detail = t.title.clone();
    }
    a.cut_left(14.0);
    let mut top = a.cut_top(40.0);
    if t.sources > 1 {
        use smooth_platform::media::Cmd;
        // With a dot for each, one goes straight to the right one. A long row of them says nothing.
        let dots = if t.sources <= 5 { t.sources } else { 0 };
        let b = top.cut_right((dots as f32 * 13.0).max(30.0));
        ui.icon_button(rect(b.cx() - 14.0, b.y - 3.0, 28.0, 28.0), g::CAST, tr("Another player"), Act::Media(Cmd::Source(t.source.map_or(0, |i| (i + 1) % t.sources))));
        for i in 0..dots {
            let r = rect(b.cx() + (i as f32 - dots as f32 / 2.0) * 13.0, b.y + 25.0, 13.0, 15.0);
            let on = t.source == Some(i);
            ui.p.circle(r.cx(), r.cy(), if on { 3.0 } else { 2.5 }, if on { c.text } else { c.faint });
            let who = st.players.get(i).filter(|_| st.players.len() == t.sources).map(|p| player_name(st, &p.app));
            let s = ui.spot(r, who.as_deref().unwrap_or(tr("Another player")), 6.5, Act::Media(Cmd::Source(i)));
            s.role = Role::Toggle(on);
            s.tip = who;
        }
        top.cut_right(6.0);
    }
    if has_lyrics(st) {
        let on = tab(st) == Some(Tab::Lyrics);
        let b = top.cut_right(34.0);
        let b = rect(b.x, b.y - 3.0, 28.0, 28.0);
        if on {
            ui.p.fill(b, 14.0, tint.alpha(0.3));
        }
        let back = tabs(st).first().copied().unwrap_or_default();
        ui.icon_button(b, g::TEXT, tr("Lyrics"), Act::Tab(if on { back } else { Tab::Lyrics })).role = Role::Toggle(on);
    }
    let artist = if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist };
    ui.text(&t.title, rect(top.x, top.y, top.w, 21.0), 14.5, 600, c.text);
    ui.text(artist, rect(top.x, top.y + 20.0, top.w, 18.0), 12.5, 400, c.dim);
    if let Some(act) = open {
        let tw = ui.p.measure(&t.title, 14.5, 600).max(ui.p.measure(artist, 12.5, 400));
        let hit = rect(top.x - 4.0, top.y, (tw + 8.0).min(top.w + 4.0), top.h);
        let s = ui.spot(hit, tr("Open"), 8.0, act);
        s.detail = t.title.clone();
    }
    let mut keys = a.cut_bottom(32.0);
    let now = t.now();
    if t.duration > 0.0 {
        // A song runs from left to right in every language.
        let mut ends = [now, t.duration].map(|s| countdown(s as i64));
        let w = ui.p.measure(&ends[1], 11.5, 400) + 10.0;
        if st.rtl {
            ends.reverse();
        }
        let mut row = rect(a.x, a.y + 3.0, a.w, 14.0);
        ui.text(&ends[0], row.cut_left(w), 11.5, 400, c.dim);
        ui.right(&ends[1], row.cut_right(w), 11.5, 400, c.dim);
        let line = row;
        let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
        let v = (now / t.duration) as f32;
        ui.p.fill(bar, 2.0, c.track);
        ui.p.fill(ui.fixed(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), bar), 2.0, tint);
        if t.can_seek {
            ui.p.circle(ui.fixed(rect(bar.x + bar.w * v, bar.y, 0.0, 4.0), bar).x, bar.cy(), 5.0, tint.mix(c.text, 0.3));
            let s = ui.spot(line, tr("Position"), 0.0, Act::Slide(Slide::Seek));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
    }
    use smooth_platform::media::Cmd;
    transport_keys(ui, keys.cut_left(128.0), t.playing, t.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), t.can_next.then_some(Cmd::Next));
    keys.cut_left(18.0);
    loudness(ui, keys, &t.app);
}

/// The volume of the program that plays, not of the computer.
fn loudness(ui: &mut Ui, mut r: Rect, source: &str) {
    let (st, c) = (ui.st, ui.c);
    let app = st.apps.iter().find(|a| a.id.eq_ignore_ascii_case(source));
    let windows = st.wins.iter().flat_map(|w| [w.aumid.as_str(), st.owner.get(&w.hwnd).map_or("", String::as_str)].map(|id| (id, w.exe.as_str())));
    let programs = windows.chain(app.map(|a| (a.id.as_str(), a.target.as_str())));
    let mixer = &st.sound.sessions;
    let found = smooth_core::tasks::media_audio(source, mixer.iter().map(|s| s.exe.as_str()), programs, app.map_or("", |a| a.place.trim_end_matches('\\')));
    let Some(s) = found.and_then(|exe| mixer.iter().find(|s| s.exe == exe)) else { return };
    let (name, v) = (player_name(st, source), if s.muted { 0.0 } else { s.volume.clamp(0.0, 1.0) });
    let icon = ui.icon_button(
        r.cut_left(28.0).center(28.0, 28.0),
        if s.muted { g::MUTE } else { super::bar::loud(v) },
        &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }),
        Act::MuteApp(s.exe.clone(), !s.muted),
    );
    icon.role = Role::Toggle(s.muted);
    // No higher than this, or `input` takes it for a thick slider and the handle runs ahead of the pointer.
    let line = rect(r.x + 4.0, r.cy() - 13.0, r.w - 10.0, 26.0);
    let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
    ui.p.fill(bar, 2.0, c.track);
    ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, c.dim);
    ui.p.circle(bar.x + bar.w * v, bar.cy(), 5.0, c.text);
    let spot = ui.spot(line, &pair(tr("Volume"), &name), 0.0, Act::Slide(Slide::App(s.exe.clone())));
    (spot.role, spot.glow, spot.value) = (Role::Slider, None, v);
    spot.tip = Some(format!("{name}{}{}", smooth_core::i18n::comma(), super::bar::percent(v)));
}

pub(super) fn transport_keys(
    ui: &mut Ui,
    keys: Rect,
    playing: bool,
    prev: Option<smooth_platform::media::Cmd>,
    toggle: Option<smooth_platform::media::Cmd>,
    next: Option<smooth_platform::media::Cmd>,
) {
    let c = ui.c;
    let m = keys.center(128.0, 32.0);
    // They point along the song, so they stay in their order.
    let [p, k, n] = [0.0, 48.0, 96.0].map(|x| ui.fixed(rect(m.x + x, m.y, 32.0, 32.0), m));
    if let Some(cmd) = prev {
        ui.icon_button(p, g::PREV, tr("Previous"), Act::Media(cmd));
    }
    if let Some(cmd) = toggle {
        ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
        let ink = match c.edge {
            Some(_) => c.solid,
            None if c.dark => smooth_core::color::rgb(0x111114),
            None => smooth_core::color::Color::WHITE,
        };
        ui.p.icon(if playing { g::PAUSE } else { g::PLAY }, k, 14.0, ink);
        ui.spot(k, if playing { tr("Pause") } else { tr("Play") }, 16.0, Act::Media(cmd));
    }
    if let Some(cmd) = next {
        ui.icon_button(n, g::NEXT, tr("Next"), Act::Media(cmd));
    }
}

fn timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(10.0, 9.0);
    if let Some(t) = &st.timer {
        let (time, full) = t.shown();
        let ring = a.cut_left(34.0);
        ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, full, c.accent, c.track);
        a.cut_left(10.0);
        ui.text(&time, a.cut_left(86.0), 20.0, 600, c.text);
        ui.icon_button(a.cut_right(34.0), g::CLOSE, tr("End"), Act::TimerStop);
        a.cut_right(4.0);
        let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.icon_button(a.cut_right(34.0), gl, l, Act::TimerPause);
        let what = match t {
            t if t.focus => tr("Focus: alerts are quiet"),
            t if t.counts_up() => tr("Stopwatch"),
            _ => tr("Timer"),
        };
        ui.text(what, a, 12.5, 400, c.dim);
        return;
    }
    let label = format!("{} {}", tr("Focus"), st.cfg.home.focus_minutes);
    let focus = a.cut_right((ui.p.measure(&label, 13.0, 600) + 40.0).max(118.0));
    ui.button(focus, Some(g::FOCUS), &label, Kind::Primary, Act::Focus);
    a.cut_right(8.0);
    // A time that was typed can be started without Enter too, and has more room.
    if st.drafts.get(&Field::Timer).is_some_and(|t| !t.composing() && smooth_core::quickadd::duration(&t.text).is_some()) {
        ui.icon_button(a.cut_right(34.0), g::PLAY, tr("Set a timer"), Act::Submit(Field::Timer));
    } else {
        for n in st.cfg.home.timers.into_iter().rev() {
            let label = format!("{n} {}", tr("min"));
            let w = (ui.p.measure(&label, 13.0, 600) + 24.0).max(55.0);
            ui.button(a.cut_right(w), None, &label, Kind::Normal, Act::Timer(n * 60)).label = format!("{} {label}", tr("Timer"));
            a.cut_right(6.0);
        }
    }
    ui.spot(a, tr("Set a timer"), 10.0, Act::Field(Field::Timer)).role = Role::Field;
    ui.icon_button(a.cut_left(24.0).center(28.0, 28.0), g::TIMER, tr("Stopwatch"), Act::Stopwatch).tip = Some(tr("Stopwatch").into());
    a.cut_left(4.0);
    ui.edit(a, Field::Timer, tr("Timer: 1h 30…"), 13.0);
}

fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Stash => st.stash.items.len(),
        Tab::Todo => st.todos.len(),
        Tab::Lyrics => st.lyrics.as_ref().map_or(0, |l| l.len()),
        Tab::Notes => st.note_rows().len(),
    }
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Stash => 46.0,
        Tab::Todo => 36.0,
        Tab::Notes => 62.0,
        Tab::Lyrics => 34.0,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} {}", s / 60, tr("min")),
        3600..=86399 => format!("{} {}", s / 3600, tr("h")),
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days"),
    }
}

pub fn body(ui: &mut Ui) {
    let Some(t) = tab(ui.st) else { return };
    draw_tab_body(ui, t);
}
fn draw_tab_body(ui: &mut Ui, t: Tab) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let h = row_height(t);
    match t {
        Tab::Stash => {
            for i in &st.stash.items {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let title = super::clips::title(i);
                let sub = if matches!(i.kind, StashKind::Code { .. }) { super::clips::about(i) } else { String::new() };
                let s = ui.spot(hit, &pair(tr("Copy"), &title), 12.0, Act::StashCopy(i.id));
                s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
                s.take = Some(i.id);
                r.cut_left(6.0);
                super::clips::tile(ui, i, r.cut_left(34.0).center(34.0, 34.0), 9.0);
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Delete"), Act::StashDelete(i.id));
                if i.pinned {
                    ui.p.icon(g::PIN, r.cut_right(20.0), 12.0, c.accent);
                }
                ui.right(&ago(st, i.at), r.cut_right(58.0), 11.5, 400, c.faint);
                r.cut_right(8.0);
                if sub.is_empty() {
                    ui.p.verbatim(|| ui.text(&title, r, 13.0, 400, c.text));
                } else {
                    ui.p.verbatim(|| ui.text(&title, rect(r.x, r.y + 5.0, r.w, 20.0), 14.0, 600, c.text));
                    ui.text(&sub, rect(r.x, r.y + 24.0, r.w, 16.0), 11.5, 400, c.dim);
                }
            }
        }
        Tab::Todo => draw_todo_list(ui, a),
        Tab::Lyrics => {
            let now = st.line();
            let seek = st.track.as_ref().is_some_and(|t| t.can_seek);
            for (i, l) in st.lyrics.iter().flat_map(|l| l.iter()).enumerate() {
                let r = a.cut_top(h);
                let words = if l.text.is_empty() { "♪" } else { &l.text };
                if i == now.unwrap_or(0) {
                    ui.out.centre = Some(r);
                }
                if seek {
                    ui.spot(r.inset(0.0, 1.0), words, 10.0, Act::Seek(l.at));
                }
                let (size, weight, color) = if now == Some(i) { (14.5, 600, c.text) } else { (13.5, 400, c.dim) };
                ui.text(words, r.inset(12.0, 0.0), size, weight, color);
            }
        }
        Tab::Notes => draw_notes_list(ui, a),
    }
}

fn draw_todo_list(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let h = row_height(Tab::Todo);
    for (i, t) in st.todos.iter().enumerate() {
        let mut r = a.cut_top(h);
        let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
        let s = ui.spot(hit, &t.text, 10.0, Act::TodoDone(i));
        s.role = Role::Toggle(t.done);
        r.cut_left(8.0);
        let b = r.cut_left(20.0).center(18.0, 18.0);
        if t.done {
            ui.p.fill(b, 6.0, c.accent);
            ui.p.icon(g::CHECK, b, 11.0, c.on_accent);
        } else {
            ui.p.stroke(b, 6.0, 1.6, c.faint);
        }
        r.cut_left(10.0);
        ui.icon_button(r.cut_right(30.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::TodoDelete(i));
        ui.text(&t.text, r, 13.0, 400, if t.done { c.faint } else { c.text });
    }
}

fn draw_notes_list(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let h = row_height(Tab::Notes);
    let rows = st.note_rows();
    if let Some(first) = rows.iter().position(|r| r.open) {
        let n = rows.iter().filter(|r| r.open).count();
        ui.plate(rect(a.x, a.y + first as f32 * h + 1.0, a.w, n as f32 * h - 2.0), 12.0, c.card);
    }
    for row in rows {
        let n = &st.notes[row.i];
        let mut r = a.cut_top(h);
        let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
        ui.spot(hit, &pair(n.whole_sender(), format!("{}. {}", n.title, n.body)), 12.0, Act::NoteOpen(n.id)).alt = super::note::about(st, n, false).unwrap_or(Act::None);
        r.cut_left(8.0);
        ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
        r.cut_left(10.0);
        let close = r.cut_right(30.0).center(28.0, 28.0);
        if row.open || row.behind.is_empty() {
            ui.icon_button(close, g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
        } else {
            ui.icon_button(close, g::CLOSE, tr("Dismiss all"), Act::NotesDismiss(std::iter::once(n.id).chain(row.behind.iter().copied()).collect()));
        }
        ui.right(&ago(st, n.at), rect(r.right() - 60.0, r.y + 8.0, 56.0, 16.0), 11.5, 400, c.faint);
        ui.headline(&n.title, n.source.as_deref(), rect(r.x, r.y + 6.0, (r.w - 64.0).max(20.0), 20.0), 13.0);
        let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
        let mut words = rect(r.x, r.y + 25.0, r.w, 32.0);
        if let Some(from) = row.group {
            let b = words.cut_right(60.0);
            let b = rect(b.x + 4.0, b.y + 3.0, 54.0, 24.0);
            let label = if row.open { tr("Only the newest") } else { tr("Show all of them") };
            ui.plate(b, 12.0, c.card);
            ui.p.icon(if row.open { g::UP } else { g::DOWN }, rect(b.right() - 24.0, b.y, 20.0, b.h), 10.0, c.dim);
            ui.right(&format!("+{}", row.behind.len()), rect(b.x, b.y, b.w - 26.0, b.h), 11.5, 600, c.dim);
            ui.spot(b, label, 12.0, Act::Unfold(from)).detail = n.app.clone();
        }
        ui.p.text(&body, words, smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
    }
}

/// `fixed`: explicit week count (e.g. 1 or 6 in the clock panel), while still keeping the toggle button.
fn calendar(ui: &mut Ui, mut a: Rect, events: usize, fixed: Option<usize>, row_h: f32) {
    let (st, c) = (ui.st, ui.c);
    let (whole, weeks) = (st.month, fixed.unwrap_or_else(|| weeks(st)));
    let today = st.today();
    ui.out.leaves = Some(rect(a.x, a.y, a.w, 34.0 + 22.0 + weeks as f32 * row_h));
    let mut head = a.cut_top(34.0);
    let step = |n: i64| Act::Day(st.leaf(n, whole));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Later"), step(1));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), step(-1));
    if st.day != today {
        ui.button(head.cut_right(68.0).inset(2.0, 3.0), None, tr("Today"), Kind::Normal, Act::Day(today));
    }
    let title = st.month_year(st.day);
    let w = ui.p.measure(&title, 14.0, 600) + 34.0;
    let mut t = head.cut_left(w);
    ui.spot(t.inset(-4.0, 3.0), tr("Whole month"), 9.0, Act::Month).role = Role::Toggle(st.month);
    ui.p.icon(if st.month { g::UP } else { g::DOWN }, t.cut_right(20.0), 10.0, c.dim);
    head.cut_left(8.0);
    ui.text(&title, t, 14.0, 600, c.text);
    // What the chosen day is called in the second calendar, if that fits.
    if let Some(d) = st.second(st.day).filter(|d| ui.p.measure(&d.full, 12.0, 400) <= head.w) {
        ui.text(&d.full, head, 12.0, 400, c.faint);
    }

    let (from, len) = st.month_of(st.day);
    let first = if whole { from } else { st.day }.week_start(st.first_day());
    let names = a.cut_top(22.0).columns(7, 4.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.5, 400, c.faint);
    }
    let cell = 36.0_f32.min(row_h - 2.0);
    for week in 0..weeks {
        for (i, r) in a.cut_top(row_h).inset(0.0, 1.0).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(cell, cell);
            if on {
                ui.p.fill(q, 12.0, c.accent);
            } else if d == today {
                ui.p.stroke(q, 12.0, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if whole && !(0..len).contains(&(d.days() - from.days())) {
                c.faint
            } else {
                c.text
            };
            let mut number = rect(q.x, q.y - 1.0, q.w, q.h - 4.0);
            let mut dots = q.bottom() - 6.5;
            let mut detail = String::new();
            // The day of the second calendar goes between the two, so that the month needs no more room.
            if let Some(o) = st.second(d) {
                detail = o.full.clone();
                if row_h >= 36.0 {
                    number.y -= 4.5;
                    dots += 2.5;
                    let color = if on || col == c.faint {
                        col
                    } else if o.marked(st.cfg.general.second_calendar) {
                        c.accent
                    } else {
                        c.dim
                    };
                    // The first of a month says which one it is.
                    let short = if o.first() && ui.p.measure(&o.title, 9.0, 400) <= r.w { &o.title } else { &o.number };
                    ui.center(short, rect(r.x, q.y + 18.0, r.w, 12.0), 9.0, 400, color);
                }
            }
            ui.center(&st.day_number(d), number, 13.5, 600, col);
            let n = st.count(d, 3);
            for k in 0..n {
                ui.p.circle(q.cx() + (k as f32 - (n as f32 - 1.0) / 2.0) * 5.0, dots, 1.7, if on { c.on_accent } else { c.accent });
            }
            let spot = ui.spot(q, &st.long_date(d), 12.0, Act::Day(d));
            spot.role = Role::Radio(on);
            spot.detail = detail;
        }
    }
    a.cut_top(8.0);
    let list = a.cut_top(events as f32 * EVENT);
    match st.agenda(st.day).len() {
        0 => ui.text(tr("Nothing planned"), list.inset(4.0, 0.0), 13.0, 400, c.dim),
        n => ui.out.day = Some((list, n as f32 * EVENT)),
    }
    a.cut_top(8.0);
    let hint = if st.day == today { tr("Add to today: lunch 13:00") } else { tr("Add to this day: lunch 13:00") };
    ui.field(a.cut_top(40.0), Field::Agenda, hint, Some(g::ADD), 13.0);
}

/// Where a row of the list of the day is.
pub fn day_row(w: f32, i: usize) -> Rect {
    rect(0.0, i as f32 * EVENT, w, EVENT)
}
/// The list of the day, which scrolls when it is long.
pub fn day(ui: &mut Ui) {
    let (st, c, w) = (ui.st, ui.c, ui.p.area().w);
    let list = st.agenda(st.day);
    let times: Vec<(bool, String)> = list
        .iter()
        .map(|(start, end, _, _, _, _)| match part(*start, *end, st.day) {
            Part::Whole => (true, tr("All day").into()),
            Part::From(m) => (false, st.clock(m)),
            Part::Until(m) => (false, format!("– {}", st.clock(m))),
        })
        .collect();
    // The titles stay in line, also behind a long time.
    let wide = times.iter().map(|t| ui.p.measure(&t.1, 12.5, 600) + 8.0).fold(62.0, f32::max);
    for (i, ((_, end, title, place, own, link), (all_day, when))) in list.iter().zip(&times).enumerate() {
        let mut r = day_row(w, i).inset(0.0, 2.0);
        ui.plate(r, 11.0, c.card);
        let past = st.day < st.today() || !all_day && *end < st.now;
        ui.p.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, if past { c.faint } else { c.accent });
        r.cut_left(18.0);
        ui.text(when, r.cut_left(wide), 12.5, 600, c.dim);
        if let Some(k) = own {
            ui.icon_button(r.cut_right(32.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::EventDelete(*k));
        }
        if let Some(link) = link.as_ref().filter(|_| !past) {
            let w = ui.p.measure(tr("Join"), 12.5, 600) + 22.0;
            ui.button(r.cut_right(w + 5.0).center(w, 26.0), None, tr("Join"), Kind::Normal, Act::Join(link.clone())).detail = title.clone();
            r.cut_right(6.0);
        }
        let w = ui.p.measure(title, 13.0, 400).min(r.w);
        ui.text(title, r, 13.0, 400, if past { c.dim } else { c.text });
        if !place.is_empty() && r.w - w > 60.0 {
            ui.text(place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), 12.0, 400, c.faint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    use smooth_core::config::Edge;
    use smooth_platform::notify::Note;

    fn notes(n: u32) -> Vec<Note> {
        (1..=n)
            .map(|id| Note { id, app: "Mail".into(), aumid: String::new(), title: "Hi".into(), body: String::new(), at: 0, face: None, click: None, source: None, tray: None, asks: false })
            .collect()
    }

    #[test]
    fn a_thin_slider_of_the_player_is_not_taken_for_a_thick_one() {
        let easel = Easel::new();
        let mut st = state();
        let now = std::time::Instant::now();
        st.track = Some(smooth_platform::media::Track {
            app: "player.exe".into(),
            title: "Song".into(),
            artist: String::new(),
            cover: None,
            playing: false,
            position: 30.0,
            duration: 200.0,
            at: now,
            can_next: true,
            can_prev: true,
            can_seek: true,
            source: None,
            sources: 1,
        });
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: "player.exe".into(), volume: 0.5, muted: false, playing: true }];
        let ctx = screen(1080.0);
        let out = easel.draw(&st, ctx, size(&st, ctx), draw);
        let sliders: Vec<_> = out.spots.iter().filter(|s| matches!(s.act, Act::Slide(Slide::Seek | Slide::App(_)))).collect();
        assert_eq!(sliders.len(), 2);
        // Above this height the pointer is read as on a slider with round ends, which these do not have.
        for s in sliders {
            assert!(s.r.h <= 26.0, "{}: {} high, {} wide", s.label, s.r.h, s.r.w);
        }
    }

    #[test]
    fn many_notifications_do_not_push_the_button_to_clear_them_out_of_sight() {
        let easel = Easel::new();
        let mut st = state();
        st.tab = Tab::Notes;
        let clear = |out: &Out| out.spots.iter().find(|s| matches!(s.act, Act::NotesClear)).map(|s| s.r);
        let ctx = screen(1080.0);
        assert!(clear(&easel.draw(&st, ctx, size(&st, ctx), draw)).is_none(), "nothing to clear");
        st.notes = notes(5);
        let out = easel.draw(&st, ctx, size(&st, ctx), draw);
        let (list, total) = out.body.unwrap();
        assert!(clear(&out).unwrap().y >= list.bottom());
        assert!(clear(&easel.draw(&st, ctx, (list.w, total), body)).is_none(), "one is enough");
    }
    #[test]
    fn older_ones_of_a_sender_wait_behind_the_newest() {
        let easel = Easel::new();
        let (ctx, mut st) = (screen(1080.0), state());
        st.tab = Tab::Notes;
        st.notes = notes(5);
        assert_eq!(st.note_rows().len(), 5, "one sender needs no group");
        st.notes[1].app = "Clock".into();
        let shown = |st: &State| easel.draw(st, ctx, (420.0, 400.0), body).spots.iter().filter_map(|s| if let Act::NoteOpen(id) = s.act { Some(id) } else { None }).collect::<Vec<_>>();
        assert_eq!(shown(&st), [1, 2]);
        let all = easel.draw(&st, ctx, (420.0, 400.0), body).spots.into_iter().find_map(|s| if let Act::NotesDismiss(ids) = s.act { Some(ids) } else { None });
        assert_eq!(all, Some(vec![1, 3, 4, 5]), "what cannot be seen goes as well");
        st.unfolded = st.note_rows()[0].group.clone();
        assert_eq!(shown(&st), [1, 3, 4, 5, 2]);
    }
    #[test]
    fn a_typed_time_has_one_button_to_start_it() {
        let easel = Easel::new();
        let (ctx, mut st) = (screen(1080.0), state());
        st.drafts.insert(Field::Timer, smooth_core::edit::TextBox::new("1h 30"));
        let out = easel.draw(&st, ctx, size(&st, ctx), draw);
        let buttons: Vec<_> = out.spots.iter().filter(|s| s.label == tr("Set a timer") && s.role != Role::Field).map(|s| &s.act).collect();
        assert!(matches!(buttons[..], [Act::Submit(Field::Timer)]), "{} buttons", buttons.len());
    }
    #[test]
    fn the_list_grows_with_what_waits_in_it() {
        let mut st = state();
        let list = |st: &State, h: f32| parts(st, screen(h)).list.unwrap();
        let few = size(&st, screen(1080.0)).1;
        assert_eq!(list(&st, 1080.0), LIST);
        st.notes = notes(5);
        let five = 5.0 * row_height(Tab::Notes) + 34.0;
        assert_eq!((list(&st, 1080.0), size(&st, screen(1080.0)).1), (five, few + five - LIST));
        st.tab = Tab::Notes;
        assert_eq!(list(&st, 1080.0), five, "the tabs stay where they are, whichever is chosen");
        st.notes = notes(40);
        assert_eq!(list(&st, 1080.0), LIST_MOST);
        assert_eq!(list(&st, 680.0), LIST, "a low screen keeps it as it was");
    }
    #[test]
    fn every_event_of_a_full_day_can_be_reached() {
        let easel = Easel::new();
        let mut st = state();
        st.own = (8..15).map(|h| smooth_core::store::OwnEvent { title: "Lunch".into(), start: st.day.at(h * 60), all_day: None }).collect();
        let ctx = screen(1080.0);
        let (list, total) = easel.draw(&st, ctx, size(&st, ctx), draw).day.unwrap();
        assert_eq!((list.h, total), (4.0 * EVENT, 7.0 * EVENT));
        let rows = easel.draw(&st, ctx, (list.w, total), day).spots;
        assert_eq!(rows.iter().filter(|s| matches!(s.act, Act::EventDelete(_))).count(), 7);
    }
    #[test]
    fn the_month_of_the_clock_keeps_its_height() {
        let easel = Easel::new();
        let mut st = state();
        st.notes = notes(3);
        st.todos = vec![smooth_core::store::Todo { text: "Buy milk".into(), done: false, day: st.day }];
        for h in [1080.0, 617.0, 540.0] {
            let ctx = screen(h);
            // Compact (1-week) by default, and fits cleanly on every screen height.
            st.month = false;
            let compact = month_size(&st, ctx).1;
            assert!(compact <= crate::layout::room(&st, ctx), "compact {compact} on {h}");
            let out = easel.draw(&st, ctx, month_size(&st, ctx), month);
            assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::Day(_)) && matches!(s.role, Role::Radio(_))).count(), 7);
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Month)));
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Field(Field::Agenda)) && s.r.bottom() <= compact));
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Field(Field::Todo)) && s.r.bottom() <= compact));
            let (body_r, _) = out.body.expect("compact notifications body");
            let (side_r, _) = out.side.expect("compact todo side body");
            let todo_r = out.spots.iter().find(|s| matches!(s.act, Act::Field(Field::Todo))).unwrap().r;
            assert!(body_r.h >= row_height(Tab::Notes), "compact body height {} on {h}", body_r.h);
            assert!(todo_r.y >= side_r.bottom(), "Add a to-do field must sit outside the todo scroll body");
            assert!(body_r.right() <= side_r.x, "Notifications and To do scroll areas must not overlap");

            // Expanded: four, five, and six weeks all keep the exact same height and preserve list room.
            st.month = true;
            let tall: Vec<f32> = [(2027, 2), (2026, 9), (2026, 8)]
                .map(|(y, m)| {
                    st.day = smooth_core::date::Date::new(y, m, 1);
                    month_size(&st, ctx).1
                })
                .into();
            assert!(tall.iter().all(|t| *t == tall[0] && *t <= crate::layout::room(&st, ctx)), "{tall:?} on {h}");
            let out = easel.draw(&st, ctx, month_size(&st, ctx), month);
            assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::Day(_)) && matches!(s.role, Role::Radio(_))).count(), 42);
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Field(Field::Agenda)) && s.r.bottom() <= tall[0]));
            let (body_r, _) = out.body.expect("expanded list body");
            assert!(body_r.h >= row_height(Tab::Notes), "expanded body height {} on {h}", body_r.h);
        }
    }
    #[test]
    fn player_panel_renders_with_and_without_media() {
        let easel = Easel::new();
        let mut st = state();
        let ctx = screen(1080.0);
        let sz = player_size(&st);
        assert!(sz.1 <= crate::layout::room(&st, ctx));
        let out = easel.draw(&st, ctx, sz, draw_player);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Field(Field::Timer))));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Toggle(What::Calendar))));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Clips))));
        st.track = Some(crate::state::tests::track("Spotify", true));
        let sz_media = player_size(&st);
        assert!(sz_media.1 <= crate::layout::room(&st, ctx));
        let out_media = easel.draw(&st, ctx, sz_media, draw_player);
        assert!(out_media.spots.iter().any(|s| matches!(s.act, Act::Field(Field::Timer))));
    }
    #[test]
    fn calendar_hover_target_respects_rtl() {
        let mut st = state();
        st.clock_tab = Tab::Notes;
        st.clock_split = CAL_SPLIT_NOTES;
        // LTR: right side (x = 550) hovers To do; left side (x = 100) stays Notes.
        st.rtl = false;
        assert_eq!(month_hover_target(&st, 550.0), Some(Tab::Todo));
        assert_eq!(month_hover_target(&st, 100.0), None);
        // RTL: cards are mirrored so To do sits on the visual left (x = 100) and Notifications on the right (x = 550).
        st.rtl = true;
        assert_eq!(month_hover_target(&st, 100.0), Some(Tab::Todo));
        assert_eq!(month_hover_target(&st, 550.0), None);
        st.clock_tab = Tab::Todo;
        st.clock_split = CAL_SPLIT_TODO;
        assert_eq!(month_hover_target(&st, 550.0), Some(Tab::Notes));
        assert_eq!(month_hover_target(&st, 100.0), None);
    }
    #[test]
    fn a_new_event_can_be_typed_on_a_low_screen() {
        let easel = Easel::new();
        let mut st = state();
        // Six weeks, and more on that day than is ever shown.
        st.day = smooth_core::date::Date::new(2026, 8, 14);
        st.own = (8..14).map(|h| smooth_core::store::OwnEvent { title: "Lunch".into(), start: st.day.at(h * 60), all_day: None }).collect();
        st.track = Some(smooth_platform::media::Track {
            app: String::new(),
            title: "Song".into(),
            artist: String::new(),
            cover: None,
            playing: false,
            position: 0.0,
            duration: 60.0,
            at: std::time::Instant::now(),
            can_next: false,
            can_prev: false,
            can_seek: false,
            source: Some(0),
            sources: 1,
        });
        // 1080 lines at 100, 125, 150, 175 and 200 %, and a small laptop.
        for h in [1080.0, 864.0, 768.0, 720.0, 617.0, 540.0] {
            for (month, floating, edge) in [false, true].into_iter().flat_map(|m| [(m, false, Edge::Bottom), (m, true, Edge::Bottom), (m, false, Edge::Left)]) {
                (st.month, st.cfg.bar.floating_panels, st.cfg.bar.edge) = (month, floating, edge);
                let ctx = screen(h);
                assert!(month || !crowded_out(&st, ctx), "only the month takes the place of the list");
                if !month && h < 730.0 {
                    continue;
                }
                let (w, tall) = size(&st, ctx);
                let field = easel.draw(&st, ctx, (w, tall), draw).spots.into_iter().find(|s| matches!(s.act, Act::Field(Field::Agenda))).unwrap().r;
                let room = crate::layout::room(&st, ctx);
                // Beside a floating bar the lowest screen cuts a little of its edge.
                assert!(field.h >= 36.0 && field.bottom() <= tall && field.bottom() - 8.0 <= room, "{field:?} in {tall} of {room} on {h}, month: {month}");
            }
        }
    }
}
