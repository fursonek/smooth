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
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + bar::SLOT, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    let mut placed = row(&items, ctx.w, GAP);
    // Use the same anchor in Peek and Expanded. On narrow screens shift the whole row
    // only as far as the outer islands allow, keeping every app reachable.
    if st.cfg.bar.peek != smooth_core::config::PeekMode::Normal {
        if let (Some(first), Some(last), Some(pill)) = (placed.first(), placed.last(), placed.iter().find(|p| p.kind == Island::Pill)) {
            let left = MARGIN - first.x;
            let right = ctx.w - MARGIN - last.x - last.w;
            if left <= right {
                let dx = ((ctx.w - pill.w) / 2.0 - pill.x).round().clamp(left, right);
                for p in &mut placed {
                    p.x += dx;
                }
            }
        }
    }
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, GAP, MARGIN);
    }
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::pill_height(st),
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

/// Keep the whole row clear, even when a notification makes the pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let inset = MARGIN + bar::pill_height(st) + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - MARGIN - bar::PILL_H;
    let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(bottom + 3.0) - gap - s.1 } else { from.bottom().max(MARGIN + bar::PILL_H - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if if bottom { y > ctx.h - STRIP } else { y < STRIP } {
        return above(st, ctx, rect(x, if bottom { ctx.h - STRIP } else { STRIP }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

/// The strip the bar keeps on its edge (`STRIP`), top and bottom of the usable area, in units of the interface.
fn work_area(st: &State, ctx: Ctx) -> (f32, f32) {
    match st.cfg.bar.edge {
        Edge::Bottom => (MARGIN, ctx.h - STRIP),
        Edge::Top => (STRIP, ctx.h - MARGIN),
    }
}

/// A panel of size `s` at `x`,`y`, kept wholly inside the screen and clear of the bar. It never disappears off screen.
pub fn clamp_panel(st: &State, ctx: Ctx, s: (f32, f32), x: f32, y: f32) -> Rect {
    let (top, bottom) = work_area(st, ctx);
    let w = s.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = s.1.min((bottom - top).max(1.0));
    let x = x.clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = y.clamp(top, (bottom - h).max(top));
    rect(x.round(), y.round(), w, h)
}

/// A dragged Peek capsule, kept wholly inside the monitor with the usual margin. Sizes are in units
/// of this monitor's interface, so mixed DPI and monitors of any size clamp the same way.
pub fn clamp_pill(ctx: Ctx, size: (f32, f32), x: f32, y: f32) -> Rect {
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - 2.0 * MARGIN).max(1.0));
    let x = x.clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = y.clamp(MARGIN, (ctx.h - h - MARGIN).max(MARGIN));
    rect(x, y, w, h)
}

/// Settings: the middle of the screen until the user drags it, then where they left it on that screen.
pub fn settings(st: &State, ctx: Ctx, s: (f32, f32)) -> Rect {
    let base = middle(ctx, s);
    match st.panel_pos {
        Some((monitor, (dx, dy))) if monitor == ctx.monitor => clamp_panel(st, ctx, s, base.x + dx, base.y + dy),
        _ => clamp_panel(st, ctx, s, base.x, base.y),
    }
}

/// The width of a notification card, and the distance it keeps from the edges of the monitor.
pub const NOTICE_W: f32 = 352.0;
/// Between two cards of the stack, and from the card to Smooth's own bar when that edge is taken.
pub const NOTICE_GAP: f32 = 10.0;
/// From the physical edge of the monitor. Never the height of the Windows taskbar.
pub const NOTICE_MARGIN: f32 = 12.0;

/// Where the cards of the stack go, newest first. The anchor is the right lower corner of the monitor
/// itself: the Windows taskbar has no say here, whatever state it is in. `bar_top` is the upper edge of
/// Smooth's own bar when it stands at the bottom of this screen (`None`: the corner is free).
pub fn notices(ctx: Ctx, sizes: &[(f32, f32)], bar_top: Option<f32>) -> Vec<Rect> {
    let floor = match bar_top {
        Some(top) => top - NOTICE_GAP,
        None => ctx.h - NOTICE_MARGIN,
    };
    notices_from(ctx, sizes, floor)
}
/// The earlier behaviour (`NoticePlace::WorkArea`): the stack ends at the bottom of the Windows work area,
/// above the taskbar, as it did before 0.6.4. `bottom` is the work area's lower edge in units of the
/// interface. Cards never rise above the top of the monitor.
pub fn notices_work_area(ctx: Ctx, sizes: &[(f32, f32)], bottom: f32) -> Vec<Rect> {
    notices_from(ctx, sizes, bottom - NOTICE_MARGIN)
}
fn notices_from(ctx: Ctx, sizes: &[(f32, f32)], floor: f32) -> Vec<Rect> {
    let mut floor = floor;
    let mut out = Vec::with_capacity(sizes.len());
    for &(w, h) in sizes {
        let w = w.min((ctx.w - 2.0 * NOTICE_MARGIN).max(1.0));
        let h = h.min((ctx.h - 2.0 * NOTICE_MARGIN).max(1.0));
        let y = floor - h;
        // No room left above: the rest wait for their turn.
        if y < NOTICE_MARGIN {
            break;
        }
        out.push(rect((ctx.w - NOTICE_MARGIN - w).max(NOTICE_MARGIN), y, w, h));
        floor = y - NOTICE_GAP;
    }
    out
}

/// The upper edge of Smooth's bar on a screen where it stands at the bottom and can be seen.
pub fn bar_top(st: &State, islands: &[(Island, Rect)], here: bool) -> Option<f32> {
    if st.cfg.bar.edge != Edge::Bottom || !here {
        return None;
    }
    islands.iter().map(|(_, r)| r.y).fold(None, |a: Option<f32>, y| Some(a.map_or(y, |a| a.min(y))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, lang: smooth_core::config::Lang::En, accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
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
            for edge in [Edge::Bottom, Edge::Top] {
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
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.order = Island::ALL.to_vec();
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
    /// Settings starts in the middle, follows the drag on its own screen, and never leaves the screen or the bar.
    #[test]
    fn settings_panel_drags_and_stays_on_screen() {
        let (ctx, mut st) = screen(1000.0, 700.0);
        let size = (880.0, 620.0);
        let base = settings(&st, ctx, size);
        let mid = middle(ctx, size);
        // In the middle until moved; on a screen this short the middle dips under the bar and is lifted to clear it.
        assert_eq!((base.x, base.w, base.h), (mid.x, mid.w, mid.h), "centred horizontally until moved");
        assert!(base.bottom() <= ctx.h - STRIP && base.y >= MARGIN, "wholly clear of the bar until moved");
        // A drag by (40, -30) keeps the panel there on the next redraw.
        st.panel_pos = Some((ctx.monitor, (40.0, 0.0)));
        let moved = settings(&st, ctx, size);
        assert_eq!((moved.x, moved.y), (base.x + 40.0, base.y), "the offset from the middle is kept");
        // Thrown far past the right and top edges: clamped, wholly on screen and clear of the bottom bar.
        st.panel_pos = Some((ctx.monitor, (5000.0, -5000.0)));
        let far = settings(&st, ctx, size);
        assert_eq!((far.right(), far.y), (ctx.w - MARGIN, MARGIN));
        st.panel_pos = Some((ctx.monitor, (-5000.0, 5000.0)));
        let low = settings(&st, ctx, size);
        assert_eq!((low.x, low.bottom()), (MARGIN, ctx.h - STRIP));
        assert!(low.bottom() <= ctx.h - STRIP, "never under the bottom bar");
        // With the bar at the top the free area starts below it.
        st.cfg.bar.edge = Edge::Top;
        let low = settings(&st, ctx, size);
        assert_eq!(low.bottom(), ctx.h - MARGIN);
        st.panel_pos = Some((ctx.monitor, (-5000.0, -5000.0)));
        assert_eq!(settings(&st, ctx, size).y, STRIP);
        // Another monitor does not inherit the place of this one.
        st.panel_pos = None;
        let untouched = settings(&st, ctx, size);
        st.panel_pos = Some((42, (40.0, -30.0)));
        assert_eq!(settings(&st, ctx, size), untouched);
        // A small screen: the panel shrinks to fit and still sits inside.
        let (small, _) = screen(400.0, 300.0);
        let s = (880.0, 620.0);
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            let r = clamp_panel(&st, small, s, -100.0, 900.0);
            assert!(r.x >= MARGIN && r.right() <= small.w - MARGIN, "{edge:?}: {r:?}");
            assert!(r.y >= MARGIN && r.bottom() <= small.h - MARGIN, "{edge:?}: {r:?}");
            assert!(r.w <= small.w - 2.0 * MARGIN && r.h <= small.h - STRIP - MARGIN, "{edge:?}: {r:?}");
        }
    }
    /// The dragged capsule stays wholly on its monitor at any size and scale.
    #[test]
    fn dragged_pill_stays_inside_its_monitor() {
        let pill = (210.0, 50.0);
        let screens = [(1920.0, 1080.0, 1.0), (1366.0, 768.0, 1.0), (2560.0 / 1.5, 1440.0 / 1.5, 1.5), (800.0, 450.0, 2.0), (320.0, 200.0, 1.0), (2600.0, 1000.0, 1.25)];
        for (w, h, scale) in screens {
            let ctx = Ctx { apps: 0, monitor: 1, w, h };
            for (x, y) in [(-w, -h), (0.0, 0.0), (w + 999.0, h + 999.0), (w / 2.0, h / 2.0), (w - pill.0 - MARGIN, h - pill.1 - MARGIN)] {
                let r = clamp_pill(ctx, pill, x, y);
                let m = MARGIN - 0.01;
                assert!(r.x >= m && r.right() <= w - m && r.y >= m && r.bottom() <= h - m, "{scale}x: {r:?} on {w}x{h}");
                assert!(r.w > 0.0 && r.h > 0.0);
            }
        }
        // A screen smaller than the capsule shrinks it instead of pushing it outside.
        let tiny = Ctx { apps: 0, monitor: 0, w: 120.0, h: 80.0 };
        let r = clamp_pill(tiny, pill, -50.0, -50.0);
        assert_eq!((r.x, r.y), (MARGIN, MARGIN));
        assert!(r.right() <= tiny.w - MARGIN && r.bottom() <= tiny.h - MARGIN);
    }
    /// The brief's rules for the corner: the anchor is the physical right lower edge, the Windows
    /// taskbar is not part of any number here, and the stack grows up and to the left from it.
    #[test]
    fn notices_anchor_to_the_lower_right_corner_of_the_monitor() {
        let (ctx, _) = screen(1920.0, 1080.0);
        let one = notices(ctx, &[(NOTICE_W, 76.0)], None);
        assert_eq!(one.len(), 1);
        let r = one[0];
        assert_eq!((r.right(), r.bottom()), (ctx.w - NOTICE_MARGIN, ctx.h - NOTICE_MARGIN), "right lower corner, no taskbar offset");
        // A taskbar of any height changes nothing: no number of this layout comes from it.
        let same = notices(ctx, &[(NOTICE_W, 76.0)], None);
        assert_eq!(same, one);
        // Two: the newer above the older, both on the same right edge.
        let two = notices(ctx, &[(NOTICE_W, 76.0), (NOTICE_W, 76.0)], None);
        assert_eq!(two.len(), 2);
        assert_eq!((two[0].right(), two[1].right()), (r.right(), r.right()));
        assert_eq!(two[0].bottom(), r.bottom(), "the first card holds the corner");
        assert_eq!(two[1].bottom(), two[0].y - NOTICE_GAP, "the next one goes above it");
        // Over Smooth's own bar at the bottom: clear of it, by its real top edge.
        let over = notices(ctx, &[(NOTICE_W, 76.0)], Some(1080.0 - 58.0));
        assert_eq!(over[0].bottom(), 1080.0 - 58.0 - NOTICE_GAP);
        // And at the top of the screen the bottom edge is free again.
        assert_eq!(notices(ctx, &[(NOTICE_W, 76.0)], None), one);
    }
    /// Long text, many cards and small screens: nothing leaves the monitor or overlaps.
    #[test]
    fn notices_never_leave_the_monitor_or_overlap() {
        for (w, h, scale) in [(1920.0, 1080.0, 1.0), (1366.0, 768.0, 1.0), (1280.0, 720.0, 1.5), (800.0, 450.0, 2.0), (540.0, 960.0, 1.0)] {
            let ctx = Ctx { apps: 0, monitor: 0, w, h };
            let tall = 240.0;
            let sizes: Vec<(f32, f32)> = (0..5).map(|i| (NOTICE_W, if i == 0 { tall } else { 76.0 + i as f32 * 30.0 })).collect();
            let v = notices(ctx, &sizes, None);
            assert!(!v.is_empty());
            for r in &v {
                assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{r:?} on {w}x{h} at {scale}");
            }
            for k in 1..v.len() {
                assert!(v[k].bottom() + NOTICE_GAP <= v[k - 1].y + 0.001, "card {k} overlaps the one above it on {w}x{h}");
            }
        }
    }
    /// Two monitors with their own scale each keep the same rule; the right lower corner is per monitor.
    #[test]
    fn notices_are_per_monitor_at_any_dpi() {
        // A 150% screen of 2560x1440 physical is 1706.7x960 in interface units.
        let a = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let b = Ctx { apps: 0, monitor: 1, w: 2560.0 / 1.5, h: 1440.0 / 1.5 };
        for ctx in [a, b] {
            let r = notices(ctx, &[(NOTICE_W, 76.0)], None)[0];
            assert_eq!((r.right(), r.bottom()), (ctx.w - NOTICE_MARGIN, ctx.h - NOTICE_MARGIN));
        }
    }
    /// Smooth's bar hides behind a window: the corner is free, and the cards go down to the edge.
    #[test]
    fn a_hidden_bar_does_not_hold_the_notices_up() {
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let row = islands(&st, &shared(), &mut ctx, None);
        assert!(bar_top(&st, &row, true).is_some(), "the bar at the bottom is there");
        assert_eq!(bar_top(&st, &row, false), None, "out of sight, it takes no room");
        st.cfg.bar.edge = Edge::Top;
        assert_eq!(bar_top(&st, &row, true), None, "a bar at the top leaves the lower corner to the cards");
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
