//! The island: the pill at the top of the screen, and the panel it opens. A closed pill of 172×30
//! hung from the screen's edge, and an open one of 560×260.
use crate::state::*;
use crate::ui::*;
use smooth_core::date::{minutes, Date};
use smooth_core::i18n::{month, month_short, tr, weekday, weekday_short};
use smooth_core::rect;
use smooth_core::stash::Sort;

/// The pill at rest, and the panel it opens.
pub const PILL: (f32, f32) = (172.0, 30.0);
pub const PANEL: (f32, f32) = (560.0, 260.0);
/// The thin line the island rests as while a window is under it.
pub const SLIM: (f32, f32) = (120.0, 6.0);
/// Which build is on screen, so a screenshot can say.
pub const BUILD: &str = "island 2026-12-25 23:20";
/// The clock's text, the room at each end and the gap between the time and the day.
const IDLE_TEXT: f32 = 12.5;
const IDLE_PAD: f32 = 8.0;
const IDLE_GAP: f32 = 8.0;

const PAD: f32 = 22.0;
/// The row of tabs at the top of the panel.
const TAB_H: f32 = 22.0;

pub fn size(_st: &State, _ctx: Ctx) -> (f32, f32) {
    PANEL
}

/// The pill at rest: the time, then the day, side by side and always there ("16:52  Fri 25 Dec").
pub fn rest(ui: &mut Ui) {
    let a = ui.p.area();
    let c = ui.c;
    // The thin line says nothing; it is only the island, keeping its place.
    if a.h < 12.0 {
        return;
    }
    let day = Date::of(ui.st.now);
    let time = ui.st.clock(minutes(ui.st.now));
    let date = format!("{} {} {}", weekday_short(day.weekday()), day.d, month_short(day.m));
    let (tw, dw) = (ui.p.measure(&time, IDLE_TEXT, 600), ui.p.measure(&date, IDLE_TEXT, 400));
    let x = a.x + ((a.w - (tw + IDLE_GAP + dw)) / 2.0).round().max(IDLE_PAD);
    ui.text(&time, rect(x, a.y, tw + 2.0, a.h), IDLE_TEXT, 600, c.text);
    ui.text(&date, rect(x + tw + IDLE_GAP, a.y, dw + 2.0, a.h), IDLE_TEXT, 400, c.dim);
}

/// The week of the year, counted the way the calendar does: the Monday of this week is in it.
fn week(d: Date) -> i64 {
    let monday = d.add(-(d.weekday() as i64));
    let jan = Date::new(monday.y, 1, 1);
    1 + (monday.days() - jan.add(-(jan.weekday() as i64)).days()) / 7
}

/// The row of tabs, and the panel under it. Every tab has its own.
const TABS: [(char, IslandTab); 15] = [
    (g::HEADPHONES, IslandTab::Music),
    (g::SEARCH, IslandTab::Search),
    (g::PERSON, IslandTab::Ai),
    (g::CALENDAR, IslandTab::Calendar),
    (g::TODO, IslandTab::Tasks),
    (g::EDIT, IslandTab::Notes),
    (g::APPS, IslandTab::Shelf),
    (g::BRUSH, IslandTab::Tools),
    (g::DELETE, IslandTab::Bin),
    (g::PICTURE, IslandTab::Pictures),
    (g::SPEED, IslandTab::Chart),
    (g::CLOCK, IslandTab::Clock),
    (g::COPY, IslandTab::Clipboard),
    (g::BELL, IslandTab::Alerts),
    (g::SETTINGS, IslandTab::Quick),
];

fn tab_name(t: IslandTab) -> &'static str {
    match t {
        IslandTab::Music => tr("Music"),
        IslandTab::Search => tr("Search"),
        IslandTab::Ai => tr("AI apps"),
        IslandTab::Calendar => tr("Calendar"),
        IslandTab::Tasks => tr("Tasks"),
        IslandTab::Notes => tr("Notes"),
        IslandTab::Shelf => tr("Shelf"),
        IslandTab::Tools => tr("Tools"),
        IslandTab::Bin => tr("Bin"),
        IslandTab::Pictures => tr("Pictures"),
        IslandTab::Chart => tr("Performance"),
        IslandTab::Clock => tr("Screen time"),
        IslandTab::Clipboard => tr("Clipboard"),
        IslandTab::Alerts => tr("Notifications"),
        IslandTab::Quick => tr("Quick settings"),
    }
}

pub fn draw(ui: &mut Ui) {
    let a = ui.p.area();
    let c = ui.c;
    // The strip above the tabs moves the island along the edge.
    let grip = ui.spot(rect(a.x, a.y, a.w, 12.0), tr("Move the island"), 0.0, Act::None);
    grip.drag = Some("island".to_string());
    // A short grip line, so the strip reads as something to hold.
    ui.p.fill(rect(a.cx() - 14.0, a.y + 4.0, 28.0, 2.5), 1.0, c.dim);
    let row = rect(a.x + PAD, a.y + 14.0, a.w - PAD * 2.0, TAB_H);
    let step = row.w / TABS.len() as f32;
    for (i, (gl, tab)) in TABS.iter().enumerate() {
        let cell = rect(row.x + (step * i as f32).round(), row.y, step, TAB_H);
        let on = *tab == ui.st.island_tab;
        ui.icon_button(cell, *gl, tab_name(*tab), Act::IslandTab(*tab));
        if on {
            ui.p.circle(cell.cx(), cell.bottom() + 1.0, 2.0, c.accent);
        }
    }
    body(ui);
}

/// The panel under the tabs: what the open tab has to show.
fn body(ui: &mut Ui) {
    match ui.st.island_tab {
        IslandTab::Music => music(ui),
        IslandTab::Search => search(ui),
        IslandTab::Ai => ai(ui),
        IslandTab::Calendar => calendar(ui),
        IslandTab::Tasks => tasks(ui),
        IslandTab::Notes => notes(ui),
        IslandTab::Shelf => shelf(ui),
        IslandTab::Tools => tools(ui),
        IslandTab::Bin => bin(ui),
        IslandTab::Pictures => pictures(ui),
        IslandTab::Chart => chart(ui),
        IslandTab::Clock => clock(ui),
        IslandTab::Clipboard => clipboard(ui),
        IslandTab::Alerts => alerts(ui),
        IslandTab::Quick => quick(ui),
    }
}

fn calendar(ui: &mut Ui) {
    let a = ui.p.area();
    let c = ui.c;
    let st = ui.st;
    let day = Date::of(st.now);
    // The day, and what there is on it.
    let top = a.y + 52.0;
    ui.text(&day.d.to_string(), rect(a.x + PAD, top, 66.0, 56.0), 52.0, 600, c.text);
    let info = a.x + PAD + 70.0;
    ui.text(weekday(day.weekday()), rect(info, top + 4.0, 170.0, 20.0), 14.0, 600, c.accent);
    ui.text(&format!("{} · W{}", tr("Today"), week(day)), rect(info, top + 25.0, 170.0, 17.0), 11.5, 400, c.dim);
    ui.text(&st.clock(minutes(st.now)), rect(info, top + 42.0, 170.0, 19.0), 13.0, 600, c.text);
    ui.text(tr("Nothing on this day"), rect(a.x + PAD, top + 72.0, 250.0, 20.0), 12.0, 400, c.dim);
    // What is typed here becomes an event, as it does in the home panel.
    let field = rect(a.x + PAD, a.y + a.h - 46.0, 250.0, 32.0);
    ui.field(field, Field::Agenda, tr("Add a reminder, e.g. Meet…"), Some(g::ADD), 12.5);
    // The month, on the right.
    let cal = rect(a.x + a.w - PAD - 216.0, top, 216.0, a.h - 52.0 - 16.0);
    let head = rect(cal.x, cal.y, cal.w, 20.0);
    ui.text(&format!("{} {}", month(day.m), day.y), head, 14.0, 600, c.text);
    ui.icon_button(rect(head.right() - 40.0, head.y - 3.0, 20.0, 20.0), g::LEFT, tr("Previous month"), Act::None);
    ui.icon_button(rect(head.right() - 18.0, head.y - 3.0, 20.0, 20.0), g::RIGHT, tr("Next month"), Act::None);
    let names: [&str; 7] = [weekday_short(6), weekday_short(0), weekday_short(1), weekday_short(2), weekday_short(3), weekday_short(4), weekday_short(5)];
    let days = rect(cal.x, head.bottom() + 8.0, cal.w, cal.bottom() - head.bottom() - 8.0);
    let cols = days.columns(7, 0.0);
    for (i, name) in names.iter().enumerate() {
        ui.center(name, rect(cols[i].x, days.y, cols[i].w, 16.0), 10.5, 400, c.dim);
    }
    let grid = rect(days.x, days.y + 20.0, days.w, days.bottom() - days.y - 20.0);
    let row_h = grid.h / 6.0;
    let first = Date::new(day.y, day.m, 1);
    // The grid starts on Sunday; `weekday` counts from Monday.
    let lead = ((first.weekday() + 1) % 7) as i64;
    for i in 0..42i64 {
        let d = first.add(i - lead);
        let cell = rect(cols[(i % 7) as usize].x, grid.y + (i / 7) as f32 * row_h, cols[(i % 7) as usize].w, row_h);
        let today = d == day;
        if today {
            ui.p.circle(cell.cx(), cell.cy(), (row_h / 2.0 - 1.0).min(13.0), c.accent);
        }
        let col = if today {
            c.on_accent
        } else if d.m != day.m {
            c.faint
        } else {
            c.text
        };
        ui.center(&d.d.to_string(), cell, 12.5, if today { 600 } else { 400 }, col);
    }
}

/// The panel's room under the tabs.
fn room(ui: &Ui) -> smooth_core::Rect {
    let a = ui.p.area();
    rect(a.x + PAD, a.y + 48.0, a.w - PAD * 2.0, a.h - 48.0 - 14.0)
}

/// The music tab: what is playing, and the two places to start something.
fn music(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    let track = ui.st.track.clone();
    // The record, with the arm over it.
    let disc = rect(r.x, r.y + 8.0, 96.0, 96.0);
    ui.p.fill(disc, 48.0, c.faint);
    ui.p.circle(disc.cx(), disc.cy(), 30.0, c.card);
    ui.p.circle(disc.cx(), disc.cy(), 5.0, c.faint);
    let (ax, ay) = (disc.right() - 6.0, disc.y + 6.0);
    ui.p.fill(rect(ax - 2.0, ay, 3.0, 34.0), 1.5, c.dim);
    let side = rect(disc.right() + 16.0, r.y + 12.0, r.w - disc.w - 16.0, 96.0);
    match &track {
        Some(t) => {
            ui.text(&t.title, rect(side.x, side.y + 6.0, side.w, 22.0), 15.0, 600, c.text);
            ui.text(&t.artist, rect(side.x, side.y + 28.0, side.w, 18.0), 12.0, 400, c.dim);
        }
        None => {
            ui.text(tr("Nothing playing"), rect(side.x, side.y + 6.0, side.w, 22.0), 15.0, 600, c.text);
            ui.text(tr("Whatever you start shows up here"), rect(side.x, side.y + 28.0, side.w, 18.0), 12.0, 400, c.dim);
        }
    }
    let controls = rect(side.x, side.y + 52.0, side.w, 30.0);
    let b = 30.0;
    ui.icon_button(rect(controls.x, controls.y, b, b), g::LEFT, tr("Previous"), Act::Media(smooth_platform::media::Cmd::Prev));
    let playing = track.as_ref().is_some_and(|t| t.playing);
    ui.icon_button(rect(controls.x + b + 8.0, controls.y, b, b), if playing { g::PAUSE } else { g::PLAY }, tr("Play or pause"), Act::Media(smooth_platform::media::Cmd::Toggle));
    ui.icon_button(rect(controls.x + (b + 8.0) * 2.0, controls.y, b, b), g::RIGHT, tr("Next"), Act::Media(smooth_platform::media::Cmd::Next));
    // The two ways in.
    let pills = rect(r.x, r.bottom() - 40.0, r.w, 32.0);
    for (i, name) in ["YouTube Music", "YouTube"].iter().enumerate() {
        let w = 130.0;
        let p = rect(pills.x + i as f32 * (w + 10.0), pills.y, w, 30.0);
        ui.spot(p, name, 0.0, Act::Launch(name.to_string()));
        ui.center(name, p, 12.0, 500, c.text);
    }
}

/// The search tab: one field, and the way it behaves.
fn search(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    ui.field(rect(r.x, r.y, r.w, 34.0), Field::Search, tr("Apps, Windows settings and your files, by name"), Some(g::SEARCH), 13.0);
    let hits = ui.st.drafts.get(&Field::Search).map(|d| d.text.clone()).unwrap_or_default();
    if hits.trim().is_empty() {
        ui.text(tr("Enter opens, Ctrl+Enter shows the folder, Esc closes"), rect(r.x + 2.0, r.y + 46.0, r.w, 18.0), 12.0, 400, c.dim);
        ui.text(tr("Apps, Windows settings and your files, by name"), rect(r.x + 2.0, r.y + 68.0, r.w, 18.0), 12.0, 400, c.dim);
    } else {
        for (i, hit) in crate::search::results(ui.st, &hits).iter().take(5).enumerate() {
            let row = rect(r.x, r.y + 44.0 + i as f32 * 30.0, r.w, 28.0);
            ui.spot(row, &hit.title, 0.0, Act::Result(i));
            ui.text(&hit.title, rect(row.x + 4.0, row.y, row.w - 8.0, row.h), 13.0, 500, c.text);
        }
    }
}

/// The AI apps tab: one tile each, and each opens its own service.
fn ai(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    const APPS: [(&str, &str); 14] = [
        ("ChatGPT", "https://chatgpt.com/"),
        ("Claude", "https://claude.ai/"),
        ("Gemini", "https://gemini.google.com/"),
        ("Perplexity", "https://www.perplexity.ai/"),
        ("Copilot", "https://copilot.microsoft.com/"),
        ("Grok", "https://grok.com/"),
        ("DeepSeek", "https://chat.deepseek.com/"),
        ("Meta AI", "https://www.meta.ai/"),
        ("Mistral", "https://chat.mistral.ai/"),
        ("Qwen", "https://chat.qwen.ai/"),
        ("Kimi", "https://kimi.moonshot.cn/"),
        ("NotebookLM", "https://notebooklm.google.com/"),
        ("Poe", "https://poe.com/"),
        ("HuggingChat", "https://huggingface.co/chat/"),
    ];
    let cols = 7;
    let (cw, ch) = ((r.w - 6.0 * 6.0) / cols as f32, 56.0);
    for (i, (name, url)) in APPS.iter().enumerate() {
        let (x, y) = (r.x + (i % cols) as f32 * (cw + 6.0), r.y + (i / cols) as f32 * (ch + 8.0));
        let tile = rect(x, y, cw, ch);
        ui.p.fill(tile, 12.0, c.card);
        ui.spot(tile, name, 0.0, Act::Url(url.to_string()));
        ui.center(name, rect(tile.x, tile.y + 30.0, tile.w, 18.0), 10.5, 500, c.text);
    }
}

/// The tasks tab: what is on the list, and a field to add to it.
fn tasks(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    let todos = ui.st.todos.clone();
    if todos.is_empty() {
        ui.empty(rect(r.x, r.y + 10.0, r.w, 100.0), g::TODO, tr("Nothing to do"), tr("Add a task below"));
    } else {
        for (i, t) in todos.iter().take(4).enumerate() {
            let row = rect(r.x, r.y + i as f32 * 28.0, r.w, 26.0);
            let col = if t.done { c.faint } else { c.text };
            ui.spot(row, &t.text, 0.0, Act::TodoDone(i));
            ui.text(&t.text, rect(row.x + 4.0, row.y, row.w - 8.0, row.h), 13.0, if t.done { 400 } else { 500 }, col);
        }
    }
    ui.field(rect(r.x, r.bottom() - 40.0, r.w, 34.0), Field::Todo, tr("Add a task, e.g. Pay rent friday"), Some(g::ADD), 13.0);
}

/// The notes tab: the things that were copied, until notes have a store of their own.
fn notes(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    ui.text(tr("Notes"), rect(r.x, r.y, r.w - 130.0, 24.0), 15.0, 600, c.text);
    let b = rect(r.right() - 130.0, r.y - 2.0, 130.0, 28.0);
    ui.spot(b, tr("Open the clipboard"), 12.0, Act::Open(What::Clips));
    ui.center(tr("Open the clipboard"), b, 12.0, 500, c.text);
    ui.text(tr("A note store of its own is not in yet; what was copied is one click away."), rect(r.x, r.y + 34.0, r.w, 40.0), 12.0, 400, c.dim);
}

/// The shelf: the weather, the drives and a timer, side by side.
fn shelf(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    let w = (r.w - 16.0) / 3.0;
    for i in 0..3 {
        ui.p.fill(rect(r.x + i as f32 * (w + 8.0), r.y, w, r.h), 14.0, c.card);
    }
    // The weather.
    let a = rect(r.x + 12.0, r.y + 10.0, w - 24.0, r.h - 20.0);
    ui.text(tr("Weather"), rect(a.x, a.y, a.w, 18.0), 12.0, 600, c.text);
    ui.p.circle(a.x + 20.0, a.y + 48.0, 14.0, c.faint);
    match &ui.st.weather {
        Some(_) => ui.text(&ui.st.user, rect(a.x + 44.0, a.y + 34.0, a.w - 44.0, 18.0), 11.0, 400, c.dim),
        None => ui.text(tr("No weather yet"), rect(a.x + 44.0, a.y + 34.0, a.w - 44.0, 18.0), 11.0, 400, c.dim),
    }
    ui.field(rect(a.x, a.bottom() - 30.0, a.w, 28.0), Field::Town, tr("Town"), Some(g::SEARCH), 11.0);
    // The drives.
    let b = rect(r.x + w + 20.0, r.y + 10.0, w - 24.0, r.h - 20.0);
    ui.text(tr("Drives"), rect(b.x, b.y, b.w, 18.0), 12.0, 600, c.text);
    let disks = ui.st.stats.disks.clone();
    for (i, d) in disks.iter().take(3).enumerate() {
        let row = rect(b.x, b.y + 24.0 + i as f32 * 32.0, b.w, 28.0);
        let free = if d.total > 0 { d.free as f32 / d.total as f32 } else { 0.0 };
        ui.text(&format!("{}:", d.letter), rect(row.x, row.y, 16.0, 16.0), 11.0, 600, c.text);
        ui.text(&bytes(d.free), rect(row.x + 20.0, row.y, row.w - 20.0, 16.0), 11.0, 400, c.dim);
        ui.p.fill(rect(row.x, row.y + 18.0, row.w, 4.0), 2.0, c.track);
        ui.p.fill(rect(row.x, row.y + 18.0, row.w * free, 4.0), 2.0, c.accent);
    }
    // The timer.
    let t = rect(r.x + (w + 8.0) * 2.0 + 12.0, r.y + 10.0, w - 24.0, r.h - 20.0);
    ui.text(tr("Timer"), rect(t.x, t.y, t.w, 18.0), 12.0, 600, c.text);
    match &ui.st.timer {
        Some(timer) => {
            let left = timer.left().as_secs() as i64;
            ui.center(&format!("{:02}:{:02}", left / 60, left % 60), rect(t.x, t.y + 24.0, t.w, 30.0), 22.0, 600, c.text);
            ui.icon_button(rect(t.x, t.y + 60.0, 28.0, 26.0), g::CLOSE, tr("Stop"), Act::TimerStop);
        }
        None => {
            for (i, m) in [5i64, 15, 25, 60].iter().enumerate() {
                let b = rect(t.x + (i % 2) as f32 * 58.0, t.y + 26.0 + (i / 2) as f32 * 30.0, 54.0, 26.0);
                ui.spot(b, &format!("{m}"), 10.0, Act::Timer(m * 60));
                ui.center(&format!("{m}"), b, 11.0, 500, c.text);
            }
        }
    }
}

/// The tools: a screenshot card, and what is in the stash.
fn tools(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    let w = (r.w - 8.0) / 2.0;
    for i in 0..2 {
        ui.p.fill(rect(r.x + i as f32 * (w + 8.0), r.y, w, r.h), 14.0, c.card);
    }
    let a = rect(r.x + 12.0, r.y + 10.0, w - 24.0, r.h - 20.0);
    ui.text(tr("Screenshot"), rect(a.x, a.y, a.w, 18.0), 12.0, 600, c.text);
    let bw = (a.w - 8.0) / 2.0;
    ui.spot(rect(a.x, a.y + 26.0, bw, 28.0), tr("Area"), 10.0, Act::Open(What::Clips));
    ui.center(tr("Area"), rect(a.x, a.y + 26.0, bw, 28.0), 11.0, 500, c.text);
    ui.spot(rect(a.x + bw + 8.0, a.y + 26.0, bw, 28.0), tr("Screen"), 10.0, Act::Open(What::Clips));
    ui.center(tr("Screen"), rect(a.x + bw + 8.0, a.y + 26.0, bw, 28.0), 11.0, 500, c.text);
    ui.text(tr("Ctrl+Print Screen"), rect(a.x, a.y + 62.0, a.w, 16.0), 11.0, 400, c.dim);
    let b = rect(r.x + w + 20.0, r.y + 10.0, w - 24.0, r.h - 20.0);
    ui.text(tr("Files"), rect(b.x, b.y, b.w, 18.0), 12.0, 600, c.text);
    ui.spot(rect(b.x, b.y + 26.0, b.w, 40.0), tr("Drop files here"), 10.0, Act::Open(What::Clips));
    ui.center(tr("Drop files here"), rect(b.x, b.y + 26.0, b.w, 40.0), 11.0, 400, c.dim);
}

/// The bin: what was dropped, ready to be dragged out again.
fn bin(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    ui.p.fill(r, 14.0, c.card);
    ui.icon_button(rect(r.x + 14.0, r.y + 12.0, 28.0, 28.0), g::DELETE, tr("What was dropped"), Act::Open(What::Clips));
    ui.text(tr("Drop files here. Then go to another folder or app and drag them out again"), rect(r.x + 52.0, r.y + 14.0, r.w - 70.0, 40.0), 12.0, 400, c.dim);
    let n = ui.st.stash.items.len();
    ui.text(&format!("{n}"), rect(r.x + 14.0, r.bottom() - 40.0, 120.0, 24.0), 18.0, 600, c.text);
}

/// The pictures: the wallpapers, and the one in use.
fn pictures(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    let sorts = [tr("Calm"), tr("Nature"), tr("Space"), tr("City"), tr("Minimal")];
    let mut x = r.x;
    for s in sorts {
        let b = rect(x, r.y, 70.0, 26.0);
        ui.spot(b, s, 12.0, Act::None);
        ui.center(s, b, 11.0, 500, c.dim);
        x += 74.0;
    }
    let grid = rect(r.x, r.y + 36.0, r.w, r.h - 36.0);
    let walls = ui.st.wallpapers.clone();
    let n = walls.len().min(4);
    if n == 0 {
        ui.empty(grid, g::PICTURE, tr("No pictures yet"), tr("Add some in the settings"));
    } else {
        let w = (grid.w - 8.0 * (n as f32 - 1.0)) / n as f32;
        for (i, wall) in walls.iter().take(n).enumerate() {
            let cell = rect(grid.x + i as f32 * (w + 8.0), grid.y, w, grid.h.min(110.0));
            ui.p.fill(cell, 10.0, c.faint);
            ui.spot(cell, wall, 10.0, Act::Open(What::Widget(smooth_core::config::Island::Wallpaper)));
        }
    }
}

/// The chart: the machine at a glance, then what is using it.
fn chart(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    let stats = &ui.st.stats;
    let cards = [
        ("CPU", format!("{:.0}%", stats.cpu * 100.0)),
        ("RAM", format!("{:.0}%", if stats.mem_total > 0 { stats.mem_used as f32 / stats.mem_total as f32 * 100.0 } else { 0.0 })),
        ("GPU", "--".to_string()),
        ("DISK", format!("{:.1} MB/s", 0.0)),
        ("NET", format!("{:.0} KB/s", stats.down / 1024.0)),
    ];
    let w = (r.w - 4.0 * 6.0) / 5.0;
    for (i, (name, value)) in cards.iter().enumerate() {
        let card = rect(r.x + i as f32 * (w + 6.0), r.y, w, 64.0);
        ui.p.fill(card, 12.0, c.card);
        ui.text(name, rect(card.x + 8.0, card.y + 6.0, card.w - 16.0, 14.0), 9.5, 600, c.dim);
        ui.text(value, rect(card.x + 8.0, card.y + 20.0, card.w - 16.0, 18.0), 13.0, 600, c.text);
        let spark: Vec<f32> = ui.st.cpu.iter().rev().take(24).rev().copied().collect();
        ui.p.chart(rect(card.x + 8.0, card.y + 40.0, card.w - 16.0, 16.0), &spark, 1.5, c.accent, false);
    }
    ui.field(rect(r.x, r.y + 74.0, r.w, 30.0), Field::Filter, tr("Find an app"), Some(g::SEARCH), 12.0);
    let top = ui.st.top.clone();
    for (i, p) in top.iter().take(3).enumerate() {
        let row = rect(r.x, r.y + 110.0 + i as f32 * 28.0, r.w, 26.0);
        ui.spot(row, &p.exe, 0.0, Act::EndTask(p.exe.clone()));
        ui.text(&p.exe, rect(row.x + 4.0, row.y, row.w * 0.5, row.h), 12.0, 500, c.text);
        ui.right(&format!("{:.0}%", p.cpu), rect(row.x + row.w * 0.5, row.y, row.w * 0.2, row.h), 12.0, 400, c.dim);
        ui.right(&bytes(p.memory), rect(row.x + row.w * 0.7, row.y, row.w * 0.3 - 4.0, row.h), 12.0, 400, c.dim);
    }
}

/// The clock: the screen time of today, of the week, and of each app.
fn clock(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    let day = Date::of(ui.st.now);
    let today = ui.st.screen.days.get(&day.key()).cloned().unwrap_or_default();
    let total: i64 = today.values().sum();
    ui.text(tr("Screen time"), rect(r.x, r.y, r.w * 0.5, 18.0), 12.0, 600, c.text);
    ui.right(&format!("{}h {:02}m", total / 3600, (total / 60) % 60), rect(r.x, r.y, r.w, 30.0), 22.0, 600, c.text);
    ui.text(&format!("{}", day.d), rect(r.x, r.y + 32.0, r.w, 16.0), 11.0, 400, c.dim);
    let week: Vec<f32> = (0..7).map(|i| ui.st.screen.days.get(&day.add(i - 6).key()).map(|d| d.values().sum::<i64>() as f32).unwrap_or(0.0)).collect();
    ui.p.chart(rect(r.x, r.y + 56.0, r.w, 40.0), &week, 8.0, c.accent, false);
    let mut apps: Vec<(&String, &i64)> = today.iter().collect();
    apps.sort_by_key(|(_, s)| -**s);
    for (i, (name, secs)) in apps.iter().take(3).enumerate() {
        let row = rect(r.x, r.y + 104.0 + i as f32 * 24.0, r.w, 22.0);
        ui.text(name, rect(row.x, row.y, row.w * 0.6, row.h), 11.5, 500, c.text);
        ui.right(&format!("{}m", *secs / 60), rect(row.x + row.w * 0.6, row.y, row.w * 0.4 - 4.0, row.h), 11.5, 400, c.dim);
    }
}

/// The clipboard: everything that was copied, with its parts and its actions.
fn clipboard(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    let mut x = r.x;
    for (s, name) in [(Sort::All, tr("All")), (Sort::Texts, tr("Text")), (Sort::Pictures, tr("Images")), (Sort::Files, tr("Files"))] {
        let b = rect(x, r.y, 56.0, 24.0);
        let on = ui.st.sort == s;
        ui.spot(b, name, 12.0, Act::Sort(s));
        ui.center(name, b, 11.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
        x += 60.0;
    }
    ui.icon_button(rect(r.right() - 60.0, r.y, 24.0, 24.0), g::DELETE, tr("Clear"), Act::StashClear);
    ui.field(rect(r.x, r.y + 30.0, r.w - 32.0, 28.0), Field::Clips, tr("Search what was copied"), Some(g::SEARCH), 12.0);
    let items: Vec<_> = ui.st.stash.items.iter().rev().take(4).cloned().collect();
    if items.is_empty() {
        ui.empty(rect(r.x, r.y + 66.0, r.w, 90.0), g::COPY, tr("Nothing copied yet"), tr("What you copy shows up here"));
    } else {
        let w = (r.w - 3.0 * 8.0) / 4.0;
        for (i, it) in items.iter().enumerate() {
            let cell = rect(r.x + i as f32 * (w + 8.0), r.y + 66.0, w, 80.0);
            ui.p.fill(cell, 10.0, c.card);
            ui.spot(cell, &format!("{}", it.id), 10.0, Act::StashCopy(it.id));
            ui.icon_button(rect(cell.x + 4.0, cell.bottom() - 26.0, 22.0, 22.0), g::DELETE, tr("Delete"), Act::StashDelete(it.id));
            ui.icon_button(rect(cell.x + 30.0, cell.bottom() - 26.0, 22.0, 22.0), g::PIN, tr("Pin"), Act::StashPin(it.id));
        }
    }
}

/// The notifications: what came in, and the way to clear it.
fn alerts(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    let notes = ui.st.notes.clone();
    ui.text(&format!("{} {}", notes.len(), tr("notifications")), rect(r.x, r.y, r.w - 100.0, 20.0), 12.0, 600, c.text);
    let b = rect(r.right() - 90.0, r.y - 2.0, 90.0, 24.0);
    ui.spot(b, tr("Clear all"), 12.0, Act::NotesClear);
    ui.center(tr("Clear all"), b, 11.0, 500, c.dim);
    if notes.is_empty() {
        ui.empty(rect(r.x, r.y + 30.0, r.w, 90.0), g::BELL, tr("Nothing new"), tr("Notifications show up here"));
    } else {
        for (i, n) in notes.iter().take(3).enumerate() {
            let row = rect(r.x, r.y + 28.0 + i as f32 * 44.0, r.w, 40.0);
            ui.p.fill(row, 10.0, c.card);
            ui.text(&n.app, rect(row.x + 8.0, row.y + 4.0, row.w - 60.0, 14.0), 10.0, 600, c.dim);
            ui.text(&n.title, rect(row.x + 8.0, row.y + 18.0, row.w - 60.0, 18.0), 12.0, 600, c.text);
            ui.icon_button(rect(row.right() - 26.0, row.y + 8.0, 20.0, 20.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
            ui.spot(row, &n.title, 10.0, Act::NoteOpen(n.id));
        }
    }
}

/// The quick settings: sound, light, the radios and the battery.
fn quick(ui: &mut Ui) {
    let r = room(ui);
    let c = ui.c;
    let w = (r.w - 8.0) / 2.0;
    for (i, name) in [tr("Volume"), tr("Brightness")].iter().enumerate() {
        let card = rect(r.x + i as f32 * (w + 8.0), r.y, w, 56.0);
        ui.p.fill(card, 12.0, c.card);
        ui.text(name, rect(card.x + 10.0, card.y + 6.0, card.w - 20.0, 16.0), 11.0, 600, c.text);
        let level = if i == 0 { ui.st.sound.volume } else { ui.st.screens.first().map(|s| s.level).unwrap_or(0.7) };
        let s = rect(card.x + 10.0, card.y + 28.0, card.w - 20.0, 18.0);
        ui.slider(s, level, None, name, if i == 0 { Slide::Volume } else { Slide::Brightness(ui.st.monitor) });
    }
    let tiles = [tr("Wi-Fi"), tr("Bluetooth"), tr("Airplane"), tr("Night light")];
    let tw = (r.w - 3.0 * 8.0) / 4.0;
    for (i, name) in tiles.iter().enumerate() {
        let t = rect(r.x + i as f32 * (tw + 8.0), r.y + 64.0, tw, 40.0);
        ui.p.fill(t, 12.0, c.card);
        let act = match i {
            0 => Act::Open(What::Quick(Quick::Wifi)),
            1 => Act::Open(What::Quick(Quick::Bluetooth)),
            2 => Act::Open(What::Quick(Quick::Main)),
            _ => Act::Open(What::Quick(Quick::Main)),
        };
        ui.spot(t, name, 12.0, act);
        ui.center(name, t, 11.0, 500, c.text);
    }
    let b = rect(r.x, r.bottom() - 24.0, r.w - 90.0, 20.0);
    let pct = ui.st.battery.as_ref().map(|b| b.percent).unwrap_or(0);
    ui.text(&format!("{pct}%"), b, 11.5, 500, c.dim);
    let l = rect(r.right() - 86.0, r.bottom() - 24.0, 86.0, 20.0);
    ui.spot(l, tr("Settings"), 10.0, Act::Open(What::Settings(Page::Bar)));
    ui.center(tr("Settings"), l, 11.5, 500, c.accent);
}
