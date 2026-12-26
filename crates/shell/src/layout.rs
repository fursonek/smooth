//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, grow, row, Item, Placed};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let edge = st.cfg.bar.edge;
    let line = edge.project(ctx.work);
    let length = |(w, h)| edge.axes(w, h).0;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { length(bar::size(st, sh, *ctx, *i)) } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    let slot = bar::app_slot(edge, *ctx);
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + slot, line.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, slot, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = length(bar::size(st, sh, *ctx, Island::Apps));
    }
    // At the end of the bar, the button for the desktop goes to the corner, where Windows has its own. The rest stays in the middle.
    let corner = items.pop_if(|i| i.kind == Island::ShowDesktop).map(|i| Placed { kind: i.kind, x: (line.w - MARGIN - i.w).floor(), w: i.w });
    let mut placed = row(&items, line.w, GAP);
    let corner = corner.filter(|c| {
        let room = placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x);
        if !room {
            items.push(Item { kind: c.kind, w: c.w });
            placed = row(&items, line.w, GAP);
        }
        room
    });
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        let span = length(s).min((line.w - 2.0 * MARGIN).max(1.0));
        placed = grow(&placed, i, span, hold, line.w, GAP, MARGIN);
    }
    // Like everything next to a panel, it leaves when there is no room for both.
    placed.extend(corner.filter(|c| placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x)));
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let inset = MARGIN + (bar::PILL_H - rest) / 2.0;
        let thickness = match grown {
            Some((i, (w, h))) if i == p.kind => edge.axes(w, h).1.min((far_edge(edge, *ctx) - inset - MARGIN).max(1.0)),
            _ if p.kind == Island::Pill => bar::pill_thickness(st, *ctx),
            _ => bar::H,
        };
        // A growing island keeps its outside edge, even when it owns the reserved strip.
        (p.kind, edge.dock(ctx.screen(), line.x + p.x, p.w, inset, thickness))
    };
    placed.into_iter().map(place).collect()
}

/// The space from an island's centre to the screen edge belongs to it too.
/// A trailing Show Desktop button also owns the corner, up to the end of the work area.
pub fn to_the_edge(edge: Edge, ctx: Ctx, i: Island, r: Rect) -> Rect {
    let mut span = edge.project(r);
    let end = edge.project(ctx.work).right();
    if i == Island::ShowDesktop && span.right() > end - MARGIN - 1.0 && span.right() <= end {
        span.w = end - span.x;
    }
    edge.to_edge(ctx.screen(), edge.project(span), true)
}

/// Distance to the far side of the work area, measured from the physical screen edge.
fn far_edge(edge: Edge, ctx: Ctx) -> f32 {
    edge.depth(ctx.screen(), ctx.work.cx(), ctx.work.cy()) + edge.project(ctx.work).h / 2.0
}

fn beside(edge: Edge, ctx: Ctx, from: Rect, size: (f32, f32), inset: f32) -> Rect {
    // Windows may already have subtracted our AppBar from the work area.
    let reserved = far_edge(edge, ctx) - edge.project(ctx.work).h;
    edge.beside(ctx.work, from, size, (inset - reserved).max(0.0), MARGIN)
}

/// Keep the whole row clear, even when a notification makes the pill larger.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    beside(st.cfg.bar.edge, ctx, from, size, MARGIN + bar::pill_thickness(st, ctx) + gap)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let edge = st.cfg.bar.edge;
    let end = edge.depth(ctx.screen(), from.cx(), from.cy()) + edge.project(from).h / 2.0;
    // Tips can also belong to a button inside a panel near the opposite edge.
    let last = far_edge(edge, ctx) - edge.axes(s.0, s.1).1 - MARGIN;
    beside(edge, ctx, from, s, (end + gap).min(last).max(MARGIN + bar::PILL_H - 3.0 + gap))
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let edge = st.cfg.bar.edge;
    if edge.depth(ctx.screen(), x, y) < STRIP {
        return beside(edge, ctx, rect(x, y, 0.0, 0.0), s, STRIP + 4.0);
    }
    let area = ctx.work.inset(MARGIN, MARGIN);
    let (w, h) = (s.0.min(area.w), s.1.min(area.h));
    let left = if edge == Edge::Right { x - w } else { x };
    let top = if y + h > area.bottom() { y - h } else { y };
    rect(left.clamp(area.x, (area.right() - w).max(area.x)), top.clamp(area.y, (area.bottom() - h).max(area.y)), w, h)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    let a = ctx.work.inset(MARGIN, MARGIN);
    let r = a.center(s.0.min(a.w), s.1.min(a.h));
    rect(r.x.round(), (r.y - 12.0).max(a.y).round(), r.w, r.h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        (Ctx::new(0, w, h, 0), State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }

    #[test]
    fn a_column_fits_its_work_area_and_keeps_start_and_more() {
        use smooth_core::feeds::{Sky, Weather};
        use std::time::{Duration, Instant};
        let sh = shared();
        let (_, mut st) = screen(1920.0, 1080.0);
        // The separate corner button has its own test.
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::ShowDesktop).collect();
        st.cfg.general.clock = smooth_core::config::Clock::H12;
        st.tasks = (0..120).map(|k| smooth_core::tasks::Task { id: k.to_string(), ..Default::default() }).collect();
        st.weather = Some(Weather { temp: 12.0, feels: 10.0, wind: 0.0, humidity: 0.5, sky: Sky::Clear, day: true, hours: vec![], days: vec![] });
        st.battery = Some(smooth_platform::power::Battery { percent: 84, charging: false, plugged: false, saver: false, minutes: None });
        st.in_use.camera.push("camera".into());
        st.in_use.microphone.push("mic".into());
        st.timer = Some(crate::state::Timer { total: 900, paused: Some(Duration::from_secs(60)), ends: Instant::now(), focus: false });
        for edge in [Edge::Left, Edge::Right] {
            st.cfg.bar.edge = edge;
            for h in [240.0, 256.0, 287.0, 288.0, 300.0, 320.0, 360.0, 420.0, 456.0, 540.0, 720.0, 1080.0, 1440.0, 1920.0] {
                st.code = (h == 240.0).then(|| crate::state::Code { digits: "12345678".into(), from: "Test".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
                let mut ctx = Ctx::new(0, 1280.0, h + 64.0, 0);
                ctx.work = rect(0.0, 16.0, ctx.w, h);
                let v = islands(&st, &sh, &mut ctx, None);
                assert!(ctx.apps < st.tasks.len());
                for must in [Island::Status, Island::Pill, Island::Apps] {
                    assert!(v.iter().any(|i| i.0 == must));
                }
                let order: Vec<_> = st.cfg.bar.order.iter().copied().filter(|i| v.iter().any(|x| x.0 == *i)).collect();
                assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), order);
                let before = v[0].1.y - ctx.work.y;
                let after = ctx.work.bottom() - v.last().unwrap().1.bottom();
                assert!(before >= MARGIN && after >= MARGIN && (before - after).abs() <= 1.0, "{edge:?} on {h}: {v:?}");
                assert!(v.windows(2).all(|p| p[0].1.bottom() + GAP == p[1].1.y));
                for (i, r) in v {
                    assert_eq!((r.w, r.h), bar::size(&st, &sh, ctx, i));
                    assert_eq!(edge.depth(ctx.screen(), r.cx(), r.cy()), MARGIN + bar::PILL_H / 2.0);
                    if i == Island::Apps {
                        let slot = if h < 288.0 { 32.0 } else { 42.0 };
                        assert_eq!(r.h, 10.0 + (ctx.apps + 2) as f32 * slot);
                    }
                }
            }
        }
    }

    #[test]
    fn side_panels_grow_from_the_same_outer_edge_and_shrink_back() {
        let sh = shared();
        for edge in [Edge::Left, Edge::Right] {
            let (mut ctx, mut st) = screen(960.0, 1080.0);
            st.cfg.bar.edge = edge;
            st.cfg.bar.order = vec![Island::Status, Island::Pill, Island::Apps];
            let rest = islands(&st, &sh, &mut ctx, None);
            for (who, size) in [(Island::Pill, (640.0, 615.0)), (Island::Status, (384.0, 500.0))] {
                let v = islands(&st, &sh, &mut ctx, Some((who, size)));
                let old = rest.iter().find(|x| x.0 == who).unwrap().1;
                let open = v.iter().find(|x| x.0 == who).unwrap().1;
                assert_eq!((open.w, open.h), size);
                assert_eq!(if edge == Edge::Left { open.x } else { open.right() }, if edge == Edge::Left { old.x } else { old.right() });
                assert!(v.windows(2).all(|p| p[0].1.bottom() + GAP <= p[1].1.y));
                assert!(v.iter().all(|(_, r)| r.y >= MARGIN && r.bottom() <= ctx.h - MARGIN));
                assert_eq!(islands(&st, &sh, &mut ctx, None), rest);
            }
        }
    }

    #[test]
    fn menus_tips_and_floating_panels_use_the_inside_of_each_column() {
        for edge in [Edge::Left, Edge::Right] {
            let (mut ctx, mut st) = screen(720.0, 960.0);
            st.cfg.bar.edge = edge;
            ctx.work = rect(if edge == Edge::Left { STRIP } else { 0.0 }, 24.0, ctx.w - STRIP, 880.0);
            for y in [0.0, 480.0, 960.0] {
                let from = edge.dock(ctx.screen(), y - 18.0, 36.0, 15.0, 32.0);
                let size = (310.0, 220.0);
                for (r, inset) in [(at(&st, ctx, from.cx(), y, size), STRIP + 4.0), (above(&st, ctx, from, size, 10.0), 61.0), (popover(&st, ctx, from, size), MARGIN + bar::PILL_H + 16.0)] {
                    assert_eq!((r.w, r.h), size);
                    assert_eq!(edge.depth(ctx.screen(), r.cx(), r.cy()) - r.w / 2.0, inset);
                    assert_eq!(r.cy(), y.clamp(142.0, 786.0));
                }
                let big = above(&st, ctx, from, (1200.0, 1100.0), 10.0);
                assert!(big.x >= ctx.work.x && big.right() <= ctx.work.right());
                assert_eq!((big.y, big.bottom()), (ctx.work.y + MARGIN, ctx.work.bottom() - MARGIN));
            }
        }
    }

    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
        for edge in [Edge::Left, Edge::Right] {
            st.cfg.bar.edge = edge;
            let (w, h) = bar::size(&st, &sh, ctx, Island::Tray);
            assert_eq!(w, bar::H);
            assert!(h > 42.0 && h <= ctx.h * 0.2);
        }
    }

    #[test]
    fn a_notification_can_open_inward_without_displacing_a_floating_panel() {
        use crate::state::{To, Toast};
        use std::time::{Duration, Instant};
        let sh = shared();
        let (mut ctx, mut st) = screen(640.0, 960.0);
        let note = smooth_platform::notify::Note { id: 1, title: "Test".into(), app: "Mail".into(), body: "A long message. ".repeat(80), aumid: String::new(), at: 0, face: None, link: None };
        st.toast = Some(Toast { note, until: Instant::now() + Duration::from_secs(60), to: To::Sender });
        for edge in [Edge::Left, Edge::Right] {
            st.cfg.bar.edge = edge;
            let pill = |ctx: &mut Ctx| islands(&st, &sh, ctx, None).into_iter().find(|p| p.0 == Island::Pill).unwrap().1;
            ctx.compact_toast = false;
            let notice = pill(&mut ctx);
            assert!(notice.w > bar::PILL_H && notice.w < ctx.w / 1.5);
            assert_eq!(edge.depth(ctx.screen(), notice.cx(), notice.cy()) - notice.w / 2.0, MARGIN);
            ctx.compact_toast = true;
            let compact = pill(&mut ctx);
            assert_eq!((compact.y, compact.h, compact.w), (notice.y, notice.h, bar::PILL_H));
            let panel = popover(&st, ctx, compact, (456.0, 550.0));
            assert_eq!((panel.w, panel.h), (456.0, 550.0));
        }
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for &edge in Edge::ALL {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                                Edge::Left => assert!(r.x >= island.right() + 10.0),
                                Edge::Right => assert!(r.right() + 10.0 <= island.x),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - 10.0);
        }
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.order.push(Island::ShowDesktop);
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.pop().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - MARGIN - 1.0..=ctx.w - MARGIN).contains(&r.right()));
        assert_eq!(after, before, "the others do not make room for it");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some((Island::Pill, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
        // Anywhere else, and without room to stand apart, it is one of the row.
        st.cfg.bar.order.rotate_right(1);
        let v = islands(&st, &sh, &mut ctx, None);
        assert_eq!((v[0].0, v[0].1.right() + GAP), (Island::ShowDesktop, v[1].1.x));
        st.cfg.bar.order.rotate_left(1);
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + bar::H;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
    }
    #[test]
    fn the_desktop_corner_follows_the_column_work_area() {
        let sh = shared();
        for edge in [Edge::Left, Edge::Right] {
            let (mut ctx, mut st) = screen(960.0, 1600.0);
            st.cfg.bar.edge = edge;
            ctx.work = rect(if edge == Edge::Left { STRIP } else { 0.0 }, 24.0, ctx.w - STRIP, 1536.4);
            let before = islands(&st, &sh, &mut ctx, None);
            st.cfg.bar.order.push(Island::ShowDesktop);
            let mut placed = islands(&st, &sh, &mut ctx, None);
            let (i, r) = placed.pop().unwrap();
            assert_eq!(i, Island::ShowDesktop);
            assert_eq!(placed, before);
            let end = ctx.work.bottom();
            assert!((end - MARGIN - 1.0..=end - MARGIN).contains(&r.bottom()));
            let hit = to_the_edge(edge, ctx, i, r);
            let x = if edge == Edge::Left { 0.0 } else { ctx.w - 1.0 };
            assert!(hit.contains(x, end - 1.0));
            assert!(!hit.contains(x, end));
            for (height, stays) in [(300.0, true), (1500.0, false)] {
                let v = islands(&st, &sh, &mut ctx, Some((Island::Pill, (500.0, height))));
                assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
                assert!(v.windows(2).all(|p| p[0].1.bottom() + GAP <= p[1].1.y));
            }
            st.cfg.bar.order.rotate_right(1);
            let v = islands(&st, &sh, &mut ctx, None);
            assert_eq!((v[0].0, v[0].1.bottom() + GAP), (Island::ShowDesktop, v[1].1.y));
            assert_eq!(to_the_edge(edge, ctx, v[0].0, v[0].1).bottom(), v[0].1.bottom());
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        // One that may stand apart from the row has a test of its own.
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::ShowDesktop).collect();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
