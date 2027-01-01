//! Native dashboards selected by a declarative island manifest.
use super::{bar, g, minutes, rect, tr, Align, Card, Cmd, Painter, Palette, Rect, State, Tab, TextStyle};
use smooth_core::addons::Preferences;
use smooth_core::i18n;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Mode {
    pub hover: bool,
    pub floating: bool,
    pub auto: bool,
}
impl Mode {
    pub const WINDOW: Self = Self { hover: true, floating: true, auto: false };
    pub fn new(p: &Preferences) -> Self {
        Self { hover: !option(p, "open"), floating: !option(p, "shape"), auto: !option(p, "activity") }
    }
}

fn option(p: &Preferences, key: &str) -> bool {
    p.options.get(key) == Some(&1)
}

pub(super) fn compose(st: &State, list: &mut Vec<Card>, order: &[Tab], prefs: &Preferences) {
    let mut add = |tab, id: &str, name: &str, summary: String, detail: String, percent| {
        if order.contains(&tab) {
            list.push(Card { tab, id: format!("builtin:{id}"), name: name.into(), summary, detail, percent });
        }
    };
    if order.contains(&Tab::Calendar) && !option(prefs, "hide_calendar") {
        let day = st.today();
        let event = st.agenda(day).into_iter().find(|e| e.1.max(e.0 + 60) > st.now);
        let (title, when) = event.map_or_else(
            || (tr("Nothing planned").into(), st.long_date(day)),
            |e| {
                let time = if e.0 <= day.at(0) && e.1 >= day.add(1).at(0) { tr("All day").into() } else { st.clock(minutes(e.0)) };
                (e.2, format!("{} · {time}", tr("Today")))
            },
        );
        add(Tab::Calendar, "calendar", tr("Calendar"), title, when, None);
    }
    let s = &st.stats;
    if !option(prefs, "hide_stats") {
        let (cpu, mem) = if s.mem_total > 0 { (bar::percent(s.cpu), bar::percent(bar::part(s.mem_used, s.mem_total))) } else { ("…".into(), "…".into()) };
        add(Tab::System, "system", tr("Processor"), format!("CPU  {cpu}"), format!("RAM  {mem}"), None);
        add(Tab::Network, "network", tr("Network"), format!("↓  {}", bar::speed(&st.cfg.bar, s.down)), format!("↑  {}", bar::speed(&st.cfg.bar, s.up)), None);
    }
    if let Some(b) = st.battery {
        let status = if b.charging {
            tr("Charging")
        } else if b.plugged {
            tr("Power")
        } else {
            tr("On battery")
        };
        add(Tab::Battery, "battery", tr("Battery"), i18n::percent(b.percent), status.into(), Some(b.percent));
    }
    list.retain(|c| order.contains(&c.tab) && !(c.tab == Tab::Widgets && option(prefs, "hide_widgets")));
    list.sort_by_key(|c| order.iter().position(|&t| t == c.tab));
}

pub(super) fn activity(cards: &[Card], playing: bool) -> usize {
    cards
        .iter()
        .position(|c| c.tab == Tab::Widgets && c.percent.is_some_and(|p| p < 100))
        .or_else(|| cards.iter().position(|c| c.tab == Tab::Music && playing))
        .or_else(|| cards.iter().position(|c| c.tab == Tab::Clock))
        .unwrap_or_default()
}

pub(super) fn controls(st: &State) -> Vec<(Cmd, &'static str, char)> {
    let mut keys = vec![];
    if let Some(t) = &st.track {
        if t.can_prev {
            keys.push((Cmd::Prev, tr("Previous"), g::PREV));
        }
        keys.push(if t.playing { (Cmd::Toggle, tr("Pause"), g::PAUSE) } else { (Cmd::Toggle, tr("Play"), g::PLAY) });
        if t.can_next {
            keys.push((Cmd::Next, tr("Next"), g::NEXT));
        }
    }
    keys
}

pub(super) fn size(expanded: bool) -> (f32, f32) {
    if expanded {
        (396.0, 164.0)
    } else {
        (224.0, 38.0)
    }
}
pub(super) fn key_rect(w: f32, h: f32, i: usize, count: usize) -> Rect {
    let (width, height) = size(true);
    let dx = (i as f32 - (count - 1) as f32 / 2.0) * 50.0;
    rect((width / 2.0 + dx - 19.0) * w / width, 97.0 * h / height, 38.0 * w / width, 38.0 * h / height)
}
pub(super) fn action_rect(w: f32, h: f32, i: usize, count: usize) -> Rect {
    // The short Open label leaves room for two translated actions and the side dots.
    let (x, width) = match (count, i) {
        (3, 0) => (26., 76.),
        (3, n) => (110. + (n - 1) as f32 * 124., 116.),
        _ => (131. + (i as f32 - (count - 1) as f32 / 2.) * 142., 134.),
    };
    rect(x * w / 396., 115. * h / 164., width * w / 396., 32. * h / 164.)
}

fn icon(card: &Card) -> char {
    match card.tab {
        Tab::Clock => g::CLOCK,
        Tab::Music => g::HEADPHONES,
        Tab::Weather => g::SUN,
        Tab::Calendar => g::CALENDAR,
        Tab::System => g::CPU,
        Tab::Network => g::NETWORK,
        Tab::Battery => g::BATTERY[card.percent.unwrap_or_default() as usize / 10],
        Tab::Widgets if card.percent.is_some() => g::DOWNLOAD,
        Tab::Widgets => g::APPS,
    }
}

pub(super) fn draw(p: &Painter, c: Palette, st: &State, (list, index): (&[Card], usize), expanded: bool, pinned: bool, mode: Mode) {
    let a = p.area();
    let card = &list[index];
    let text = |s: &str, r: Rect, size, weight, color, align| p.text(s, r, TextStyle { size, weight, color, align, wrap: false });
    let mid = |s: &str, y, size, weight, color| text(s, rect(48.0, y, a.w - 96.0, size + 10.0), size, weight, color, Align::Center);
    if !expanded {
        p.icon(icon(card), rect(11.0, 0.0, 32.0, a.h), 16.0, c.accent);
        let weather = list.iter().find(|c| c.tab == Tab::Weather);
        if let Some(w) = weather.filter(|_| card.tab == Tab::Clock) {
            text(&card.summary, rect(39.0, 0.0, 78.0, a.h), 14.0, 600, c.text, Align::Center);
            p.fill(rect(121.0, 10.0, 1.0, 18.0), 0.0, c.line);
            p.icon(g::SUN, rect(130.0, 0.0, 24.0, a.h), 14.0, c.accent);
            text(&w.summary, rect(154.0, 0.0, 58.0, a.h), 14.0, 600, c.text, Align::Center);
        } else {
            let right = if card.percent.is_some() { 46.0 } else { 21.0 };
            text(&card.summary, rect(45.0, 0.0, a.w - 45.0 - right, a.h), 14.0, 600, c.text, Align::Center);
            if let Some(value) = card.percent {
                p.ring(a.w - 25.0, a.cy(), 9.0, 2.4, value as f32 / 100.0, c.accent, c.track);
            }
        }
        return;
    }
    if pinned && mode.hover {
        p.icon(g::PIN, rect(10.0, 10.0, 24.0, 24.0), 12.0, c.accent);
    }
    match card.tab {
        Tab::Clock => {
            mid(&card.summary, 10.0, 32.0, 650, c.text);
            mid(&card.detail, 51.0, 13.0, 500, c.dim);
            let today = st.today();
            let start = (today.weekday() + 7 - st.first_day()) % 7;
            for i in 0..7 {
                let d = today.add(i as i64 - start as i64);
                let x = 58.0 + 40.0 * i as f32;
                text(i18n::weekday_short(d.weekday()), rect(x, 78.0, 40.0, 20.0), 11.5, 500, c.dim, Align::Center);
                if i == start {
                    p.circle(x + 20.0, 116.0, 15.0, c.accent);
                }
                text(&st.day_number(d), rect(x, 100.0, 40.0, 32.0), 13.5, 600, if i == start { c.on_accent } else { c.text }, Align::Center);
            }
        }
        Tab::Music if st.track.is_some() => {
            let t = st.track.as_ref().unwrap();
            let cover = rect(57.0, 18.0, 60.0, 60.0);
            if let Some((_, b, _)) = &st.cover {
                p.image(b, cover, 12.0, 1.0);
            } else {
                p.fill(cover, 12.0, c.track);
                p.icon(g::HEADPHONES, cover, 24.0, c.accent);
            }
            text(&card.summary, rect(132.0, 17.0, 204.0, 30.0), 18.0, 600, c.text, Align::Left);
            text(&card.detail, rect(132.0, 42.0, 204.0, 23.0), 13.0, 400, c.dim, Align::Left);
            if t.duration > 0.0 {
                p.fill(rect(132.0, 73.0, 204.0, 3.0), 1.5, c.track);
                p.fill(rect(132.0, 73.0, 204.0 * (t.now() / t.duration).clamp(0.0, 1.0) as f32, 3.0), 1.5, c.accent);
            }
            let keys = controls(st);
            for (i, (cmd, _, glyph)) in keys.iter().enumerate() {
                let r = key_rect(a.w, a.h, i, keys.len());
                let main = *cmd == Cmd::Toggle;
                if main {
                    p.circle(r.cx(), r.cy(), 19.0, c.accent);
                }
                p.icon(*glyph, r, 16.0, if main { c.on_accent } else { c.text });
            }
        }
        Tab::System | Tab::Network => {
            for (i, (name, value)) in
                [(if card.tab == Tab::System { "CPU" } else { tr("Download") }, &card.summary), (if card.tab == Tab::System { "RAM" } else { tr("Upload") }, &card.detail)].iter().enumerate()
            {
                let x = 55.0 + i as f32 * 147.0;
                let r = rect(x, 20.0, 139.0, 108.0);
                p.fill(r, 15.0, c.well);
                let color = if i == 0 { c.accent } else { c.good };
                text(name, rect(x, 29.0, 139.0, 23.0), 12.0, 550, c.dim, Align::Center);
                text(value.split_once("  ").map_or(value.as_str(), |v| v.1), rect(x, 54.0, 139.0, 30.0), 18.0, 600, c.text, Align::Center);
                let plot = rect(x + 13.0, 90.0, 113.0, 25.0);
                if card.tab == Tab::System && i == 1 {
                    p.fill(rect(plot.x, 101.0, plot.w, 5.0), 2.5, c.track);
                    p.fill(rect(plot.x, 101.0, plot.w * bar::part(st.stats.mem_used, st.stats.mem_total), 5.0), 2.5, color);
                } else {
                    let mut points: Vec<f32> = if card.tab == Tab::System { st.cpu.iter().copied().collect() } else { st.traffic.iter().map(|t| if i == 0 { t.0 } else { t.1 }).collect() };
                    let max = points.iter().copied().fold(1.0, f32::max);
                    points.iter_mut().for_each(|v| *v /= max);
                    if points.len() > 1 {
                        p.chart(plot, &points, 1.7, color, true);
                    }
                }
            }
        }
        _ => {
            p.icon(icon(card), rect(48.0, 14.0, 32.0, 24.0), 16.0, c.accent);
            mid(&card.name, 15.0, 13.0, 550, c.dim);
            mid(&card.summary, 46.0, 21.0, 600, c.text);
            mid(&card.detail, 79.0, 13.5, 400, c.dim);
            let buttons = st.window_buttons(&card.id);
            for (i, (name, _)) in buttons.iter().enumerate() {
                let area = action_rect(a.w, a.h, i, buttons.len());
                p.fill(area, 16.0, c.track);
                text(name, area.inset(6.0, 0.0), 13.0, 600, c.text, Align::Center);
            }
            if let Some(value) = card.percent {
                let y = if buttons.is_empty() { 117.0 } else { 104.0 };
                p.fill(rect(62.0, y, 272.0, 5.0), 2.5, c.track);
                p.fill(rect(62.0, y, 272.0 * value as f32 / 100.0, 5.0), 2.5, c.accent);
            } else if let Some(w) = st.weather.as_ref().filter(|_| card.tab == Tab::Weather) {
                let forecast = w.hours(0).iter().take(3).map(|h| format!("{:02}h  {}", h.hour, bar::degrees(st, h.temp))).collect::<Vec<_>>().join("     ");
                mid(&forecast, 109.0, 12.0, 550, c.accent);
            }
        }
    }
    for i in dots(index, list.len()) {
        let r = dot_rect(a.w, a.h, index, list.len(), i);
        if i == index {
            p.fill(rect(r.cx() - 2.6, r.cy() - 5.0, 5.2, 10.0), 2.6, c.accent);
        } else {
            p.circle(r.cx(), r.cy(), 2.4, c.faint);
        }
    }
}

// Keep a full hit target per visible tab even when many providers are enabled.
pub(super) fn dots(active: usize, count: usize) -> std::ops::Range<usize> {
    if count == 1 {
        return 0..0;
    }
    let n = count.min(8);
    let first = active.saturating_sub(n / 2).min(count - n);
    first..first + n
}

pub(super) fn dot_rect(w: f32, h: f32, active: usize, count: usize, i: usize) -> Rect {
    let range = dots(active, count);
    let step = h * 17.0 / 164.0;
    let y = (h - range.len() as f32 * step) / 2.0 + (i - range.start) as f32 * step;
    rect(w * 0.90, y, w * 0.10, step)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_targets_stay_on_the_right_and_do_not_overlap() {
        assert!(dots(0, 1).is_empty());
        for n in 2..=72 {
            for active in 0..n {
                let range = dots(active, n);
                assert!(range.contains(&active));
                let mut last = 0.0;
                for i in range {
                    let r = dot_rect(396.0, 164.0, active, n, i);
                    assert!(r.x > 350.0 && r.y >= last && r.bottom() <= 164.0);
                    last = r.bottom();
                }
            }
        }
    }
}
