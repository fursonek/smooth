//! A repository inbox: a quiet first sync, then unread events above previous ones.
use crate::state::{Act, Page, State, What};
use crate::ui::*;
use smooth_core::date::{minutes, Date};
use smooth_core::i18n::tr;
use smooth_core::watch::{Event, Filter, Kind as Activity};
use smooth_core::{rect, Rect};
use smooth_platform::util;

const ROW: f32 = 60.0;
const PUSH_ROW: f32 = 75.0;
pub fn height(st: &State) -> f32 {
    // Keep the same panel height while switching tabs. Fit up to five whole rows.
    34.0 + 9.0 + 64.0 + 14.0 + 32.0 + 9.0 + 32.0 + 6.0 + ROW * st.projects.events.len().max(st.projects.pushes.len()).clamp(3, 5) as f32
}
fn events(st: &State) -> impl Iterator<Item = &Event> {
    st.projects.events.iter().filter(|e| st.projects_filter.accepts(e))
}
fn local(at: i64) -> String {
    let t = util::to_local(at);
    let d = Date::of(t);
    let m = minutes(t);
    format!("{:02}/{:02}  {:02}:{:02}", d.m, d.d, m / 60, m % 60)
}
fn pushes_today(st: &State) -> usize {
    // st.day is the date selected in the calendar. st.now is local time.
    let today = st.today();
    st.projects.pushes.iter().filter(|p| Date::of(util::to_local(p.at)) == today).count()
}
pub fn draw(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let feed = &st.projects;
    let pushes = st.projects_filter == Filter::Pushes;
    let busy = st.projects_busy;
    let now = util::now();
    let wait = st.projects_retry.filter(|&t| t > now);
    let error = st.projects_failed || wait.is_some();
    let n = feed.counts();
    let mut head = a.cut_top(34.0);
    let refresh = head.cut_right(34.0);
    if busy {
        ui.p.icon(g::REFRESH, refresh, 14.0, c.accent);
    } else if st.cfg.feeds.github.is_empty() || wait.is_some() || (0..60).contains(&now.saturating_sub(st.projects_attempt)) {
        ui.p.icon(g::REFRESH, refresh, 14.0, c.faint);
    } else {
        ui.icon_button(refresh, g::REFRESH, tr("Refresh"), Act::ProjectsRefresh).tip = Some(tr("Refresh").into());
    }
    ui.icon_button(head.cut_right(34.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Feeds))).tip = Some(tr("Settings").into());
    let title = tr("Project activity");
    let w = ui.p.measure(title, 16.0, 600) + 14.0;
    ui.text(title, head.cut_left(w), 16.0, 600, c.text);
    if !st.cfg.feeds.github.is_empty() {
        let name = format!("@{}", st.cfg.feeds.github);
        ui.text(&name, head, 12.0, 500, c.dim);
    }
    a.cut_top(9.0);
    let totals = if pushes {
        let history = &st.projects.pushes;
        let repos = history.iter().map(|p| p.repository.as_str()).collect::<std::collections::HashSet<_>>().len();
        let today = pushes_today(st);
        [(tr("Recent pushes"), history.len()), (tr("Repositories pushed to"), repos), (tr("Pushes today"), today)]
    } else {
        [(tr("Stars from others"), n.stars), (tr("Open PRs"), n.open), (tr("Open bot PRs"), n.bots)]
    };
    let checked = feed.checked;
    for (i, (r, (name, num))) in a.cut_top(64.0).columns(3, 8.0).into_iter().zip(totals).enumerate() {
        ui.card(r);
        let mut inner = r.inset(11.0, 7.0);
        let value = if i == 0 && !pushes {
            feed.star_label(num)
        } else if checked == 0 {
            "–".into()
        } else {
            num.to_string()
        };
        ui.text(&value, inner.cut_top(29.0), 21.0, 600, c.text);
        let label_size = if ui.p.measure(name, 12.0, 500) > inner.w - 2.0 { 11.0 } else { 12.0 };
        ui.text(name, inner, label_size, 500, c.dim);
    }
    a.cut_top(14.0);
    let controls = [(tr("Inbox"), Filter::All), ("Star", Filter::Stars), ("PR", Filter::Pulls), (tr("Bots"), Filter::Bots), (tr("My pushes"), Filter::Pushes)];
    let segments = controls.map(|(label, k)| (label.to_owned(), st.projects_filter == k, Act::ProjectsFilter(k)));
    ui.segments(a.cut_top(32.0), &segments);
    a.cut_top(9.0);
    let mut footer = a.cut_bottom(32.0);
    a.cut_bottom(6.0);
    if !pushes && n.unread > 0 {
        let label = tr("Mark all as read");
        let w = ui.p.measure(label, 13.0, 600) + 38.0;
        ui.button(footer.cut_right(w), Some(g::CHECK), label, Kind::Normal, Act::ProjectsRead);
        footer.cut_right(5.0);
    }
    let (line, ink) = if st.cfg.feeds.github.is_empty() {
        (tr("Enter a user name in settings").into(), c.warn)
    } else if busy {
        (tr("Refreshing…").into(), c.dim)
    } else if let Some(then) = wait {
        let left = smooth_core::i18n::span((then - now).max(60));
        (format!("GitHub API  ·  {}", tr("resets in {}").replace("{}", &left)), c.warn)
    } else if error {
        (tr("Sync failed, retrying in 5 min").into(), c.bad)
    } else {
        let when = if checked == 0 {
            "–".into()
        } else if Date::of(util::to_local(checked)) == st.today() {
            st.clock(minutes(util::to_local(checked)))
        } else {
            local(checked)
        };
        let last = tr("looked at {}").replace("{}", &when);
        let full = format!("{}  ·  {last}", if pushes { tr("Up to 30 days · GitHub may be delayed") } else { tr("Recent public activity") });
        let text = if ui.p.measure(&full, 11.5, 400) + 26.0 <= footer.w { full } else { last };
        (text, c.dim)
    };
    ui.p.icon(if error { g::INFO } else { g::CLOCK }, footer.cut_left(16.0), 12.0, ink);
    footer.cut_left(6.0);
    ui.text(&line, footer, 11.5, 400, ink);
    let count = if pushes { st.projects.pushes.len() } else { events(st).count() };
    if count > 0 {
        let row = if pushes { PUSH_ROW } else { ROW };
        ui.out.body = Some((a, row * count as f32));
    } else {
        let empty = if busy {
            tr("Refreshing…")
        } else if error {
            tr("Nothing to show yet")
        } else {
            tr("No activity yet")
        };
        ui.empty(a, g::BELL, empty, if pushes { tr("My pushes") } else { tr("Only stars and PRs from others") });
    }
}
pub fn body(ui: &mut Ui) {
    if ui.st.projects_filter == Filter::Pushes {
        return push_rows(ui);
    }
    let (st, c) = (ui.st, ui.c);
    let mut area = ui.p.area();
    for e in events(st) {
        let row = area.cut_top(ROW).inset(0.0, 1.5);
        let mut r = row.inset(5.0, 4.0);
        let (glyph, color, kind) = match e.kind {
            Activity::Star { .. } => (g::STAR, if c.dark { smooth_core::color::rgb(0xFFD068) } else { smooth_core::color::rgb(0xA45B00) }, "Star"),
            Activity::Open => (g::CODE, c.good, tr("Open PR")),
            Activity::Merged => (g::CHECK, c.accent, tr("Merged PR")),
            Activity::Closed => (g::CLOSE, c.dim, tr("Closed PR")),
        };
        let badge = r.cut_left(35.0).center(33.0, 33.0);
        ui.p.fill(badge, 12.0, color.alpha(if c.dark { 0.18 } else { 0.11 }));
        ui.p.icon(glyph, badge, 16.0, color);
        if e.unread {
            ui.p.fill(rect(badge.right() - 6.0, badge.y - 1.0, 8.0, 8.0), 4.0, c.accent);
        }
        r.cut_left(11.0);
        ui.p.icon(g::RIGHT, r.cut_right(16.0), 10.0, c.faint);
        r.cut_right(7.0);
        let mut top = r.cut_top(25.0);
        let mut name = e.repository.clone();
        let detail = if let Activity::Star { count, uncertain, gain } = e.kind {
            if gain > 0 {
                ui.right(&format!("+{gain}"), top.cut_right(80.0), 13.0, 600, c.good);
            }
            let total = if uncertain { format!("{count}–{}", count.saturating_add(1)) } else { count.to_string() };
            let mut line = format!("{}  ·  {total}", tr("Stars from others"));
            if e.at > 0 {
                let seen = tr("looked at {}").replace("{}", &local(e.at));
                line = format!("{line}  ·  {seen}");
            }
            line
        } else {
            ui.right(&local(e.at), top.cut_right(96.0), 11.5, 400, c.dim);
            name = format!("{name}  #{}", e.number);
            let actor = if e.bot { format!("@{}  ·  {}", e.who, tr("Bot")) } else { format!("@{}", e.who) };
            if e.title.is_empty() {
                format!("{actor}  ·  {kind}")
            } else {
                format!("{actor}  ·  {kind}  ·  {}", e.title)
            }
        };
        ui.text(&name, top, 13.0, 600, c.text);
        ui.text(&detail, r, 12.0, 400, c.dim);
        if e.url(&st.projects.account).is_some() {
            let label = match e.kind {
                Activity::Star { gain, .. } if gain > 0 => format!("{name}  ·  +{gain}  ·  {detail}"),
                _ => format!("{name}  ·  {detail}"),
            };
            let spot = ui.spot(row, &label, 12.0, Act::ProjectOpen(e.key.clone()));
            spot.tip = Some(label);
        }
    }
}

fn push_rows(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut area = ui.p.area();
    for p in &st.projects.pushes {
        let row = area.cut_top(PUSH_ROW).inset(0.0, 1.5);
        let Some((owner, repo)) = p.repo() else { continue };
        let name = if owner.eq_ignore_ascii_case(&st.projects.account) { repo } else { &p.repository };
        let tag = if p.git_ref.starts_with("refs/tags/") { "#" } else { "" };
        let branch = format!("{tag}{}", p.branch());
        let when = local(p.at);
        let range;
        let summary = if p.deleted() {
            tr("Ref deleted")
        } else if p.title.is_empty() {
            range = if p.before.bytes().all(|b| b == b'0') { format!("git push  ·  {}", p.short()) } else { format!("{}  →  {}", p.before.get(..7).unwrap_or_default(), p.short()) };
            &range
        } else {
            &p.title
        };
        if let Some(url) = p.url() {
            let label = format!("{name}  ·  {branch}  ·  {}  ·  {summary}  ·  {when}", p.short());
            let spot = ui.spot(row, &label, 12.0, Act::Url(url));
            spot.tip = Some(format!("{}  ·  {branch}  ·  {summary}", p.repository));
        }
        if !ui.p.sees(row) {
            continue;
        }
        let mut r = row.inset(5.0, 4.0);
        let badge = r.cut_left(35.0).center(33.0, 33.0);
        ui.p.fill(badge, 12.0, c.accent.alpha(if c.dark { 0.18 } else { 0.11 }));
        ui.p.icon(g::UP, badge, 16.0, c.accent);
        r.cut_left(11.0);
        ui.p.icon(g::RIGHT, r.cut_right(16.0), 10.0, c.faint);
        r.cut_right(7.0);
        let mut top = r.cut_top(22.0);
        ui.right(&when, top.cut_right(96.0), 11.5, 400, c.dim);
        ui.text(name, top, 13.0, 600, c.text);
        ui.text(summary, r.cut_top(21.0), 12.0, 400, c.text);
        let mut meta = r;
        if !p.title.is_empty() || p.deleted() {
            ui.right(p.short(), meta.cut_right(70.0), 11.5, 500, c.dim);
        }
        ui.text(&branch, meta, 11.5, 500, c.accent);
    }
}
