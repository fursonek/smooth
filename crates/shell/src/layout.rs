//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Bar, Edge, Fit, Island, Zone};
use smooth_core::layout::{self, cover, fit_apps, grow, landing, make_room, row, zones, Item, Placed};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The bar at the top keeps closer to its edge.
const TOP_MARGIN: f32 = 5.0;
/// The most its corners are rounded.
const ROUND: f32 = 20.0;

/// The piece of glass under all the islands at the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Base {
    /// What there is to see of it.
    pub seen: Rect,
    /// Where it hangs from the edge, the glass goes on beyond it, so that those corners are square.
    pub glass: Rect,
    pub radius: f32,
}

/// Between islands, and between the outermost and the end of the bar, before the size counts.
fn spacing(st: &State) -> (f32, f32) {
    use smooth_core::config::Spacing::*;
    let (one, own) = match st.cfg.bar.spacing {
        Small => (0.0, 3.0),
        Auto => (1.0, 5.0),
        Normal => (3.0, GAP),
        Wide => (8.0, 13.0),
    };
    if st.cfg.bar.top_one {
        (one, 6.0)
    } else {
        (own, TOP_MARGIN)
    }
}
/// Above the bar in one piece.
fn drop_of(b: &Bar) -> f32 {
    if b.top_fit == Fit::Float {
        b.top_gap
    } else {
        0.0
    }
}
/// Always in the middle of the screen, and never shorter than what is on it.
pub fn base(st: &State, sh: &Shared, ctx: Ctx) -> Option<Base> {
    let b = &st.cfg.bar;
    if !b.top_one {
        return None;
    }
    let room = ctx.w - 2.0 * drop_of(b);
    let (gap, pad) = spacing(st);
    let parts = top(st, sh, ctx, room / b.top_size);
    if parts.iter().all(|p| p.is_empty()) {
        return None;
    }
    let need = (parts.iter().flatten().map(|i| i.w + gap).sum::<f32>() - gap + pad * 2.0) * b.top_size;
    let w = if b.top_fit == Fit::Full { ctx.w } else { ((ctx.w * b.top_length).max(need) / 2.0).ceil() * 2.0 }.min(room);
    let seen = rect((ctx.w - w) / 2.0, drop_of(b), w, b.top_height);
    let radius = (seen.h / 2.0).min(ROUND);
    Some(match b.top_fit {
        Fit::Float => Base { seen, glass: seen, radius },
        Fit::Edge if w < ctx.w - 1.0 => Base { seen, glass: rect(seen.x, -radius, seen.w, seen.h + radius), radius },
        _ => Base { seen, glass: rect(-2.0, -2.0, ctx.w + 4.0, seen.h + 2.0), radius: 0.0 },
    })
}

/// Between a bar and its edge, before the bar's own size counts.
fn margin(e: Edge) -> f32 {
    match e {
        Edge::Bottom => MARGIN,
        Edge::Top => TOP_MARGIN,
    }
}
/// How far a bar reaches into the screen, in units of the interface.
fn depth(st: &State, e: Edge) -> f32 {
    if e == Edge::Top && st.cfg.bar.top_one {
        return drop_of(&st.cfg.bar) + st.cfg.bar.top_height;
    }
    (margin(e) + thick(st, e)) * st.cfg.bar.size(e)
}
/// How high the highest island of a bar is, before the bar's own size counts. The usual ones leave room for the pill.
fn thick(st: &State, e: Edge) -> f32 {
    st.cfg.bar.islands().filter(|i| st.cfg.bar.edge_of(*i) == Some(e)).map(|i| bar::rest(st, i) * bar::rel(st, i)).fold(bar::PILL_H, f32::max)
}
/// The strip kept free for a bar.
pub fn strip(st: &State, e: Edge) -> f32 {
    if e == Edge::Top && st.cfg.bar.top_one {
        return depth(st, e)
            + match st.cfg.bar.top_fit {
                Fit::Full => 0.0,
                Fit::Edge => 4.0,
                // As much as above it.
                Fit::Float => st.cfg.bar.top_gap,
            };
    }
    depth(st, e) + (margin(e) - 4.0).max(2.0) * st.cfg.bar.size(e)
}
/// Which bar something on the screen belongs to: the nearer one.
pub fn side_of(ctx: Ctx, r: Rect) -> Edge {
    if r.cy() < ctx.h / 2.0 {
        Edge::Top
    } else {
        Edge::Bottom
    }
}

type Items = Vec<Item<Island>>;

fn items(st: &State, sh: &Shared, ctx: Ctx, z: Zone) -> Items {
    let list = st.cfg.bar.zone(z).iter().filter(|i| bar::present(st, **i));
    list.map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::fitted(st, sh, ctx, *i).0 } }).collect()
}
/// The dock, and how many apps it has room for. Widths are before the size of the bar.
fn dock(st: &State, sh: &Shared, ctx: &mut Ctx, w: f32) -> Items {
    let mut items = items(st, sh, *ctx, Zone::Dock);
    let order = st.cfg.bar.zone(Zone::Dock);
    let place = |k: Island| order.iter().position(|o| *o == k).unwrap_or(0);
    let mid = place(anchor(st));
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let k = bar::rel(st, Island::Apps);
        let (least, room) = ((10.0 + bar::SLOT) * k, w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT * k, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the middle go first.
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| place(i.kind).abs_diff(mid)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::fitted(st, sh, *ctx, Island::Apps).0;
    }
    items
}
/// What the dock is arranged around.
fn anchor(st: &State) -> Island {
    if st.cfg.bar.dock.contains(&Island::Pill) {
        Island::Pill
    } else {
        Island::Apps
    }
}
/// The three parts of the top bar, without what does not fit.
fn top(st: &State, sh: &Shared, ctx: Ctx, w: f32) -> [Items; 3] {
    let mut parts = [Zone::Left, Zone::Middle, Zone::Right].map(|z| items(st, sh, ctx, z));
    let (gap, pad) = spacing(st);
    while parts.iter().flatten().map(|i| i.w + gap).sum::<f32>() - gap > w - pad * 2.0 {
        let rank = |k: Island| Island::ALL.iter().position(|a| *a == k);
        let Some(out) = parts.iter().flatten().map(|i| i.kind).filter(|k| !k.fixed()).max_by_key(|k| rank(*k)) else { break };
        parts.iter_mut().for_each(|p| p.retain(|i| i.kind != out));
    }
    parts
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let b = &st.cfg.bar;
    let mut out = vec![];
    let (one, (gap, pad)) = (base(st, sh, *ctx), spacing(st));
    for e in [Edge::Bottom, Edge::Top] {
        // Everything is worked out as if the bar had its natural size, on a screen that is larger or smaller instead.
        let z = b.size(e);
        let (w, h) = (ctx.w / z, ctx.h / z);
        let grown = grown.filter(|g| b.edge_of(g.0) == Some(e)).map(|(i, s)| (i, (s.0 / z, s.1 / z)));
        let placed = match e {
            Edge::Bottom => {
                let placed = row(&dock(st, sh, ctx, w), w, GAP);
                let place = |k: Island| b.dock.iter().position(|o| *o == k).unwrap_or(0);
                match grown {
                    // A panel stays over its island, and one from the side opens away from the middle.
                    Some((i, s)) => {
                        let hold = match place(i).cmp(&place(anchor(st))) {
                            Ordering::Less => 1.0,
                            Ordering::Equal => 0.5,
                            Ordering::Greater => 0.0,
                        };
                        grow(&placed, i, s.0, hold, w, GAP, MARGIN)
                    }
                    None => placed,
                }
            }
            Edge::Top => {
                let (from, long) = one.map_or((0.0, w), |o| (o.seen.x / z, o.seen.w / z));
                let [l, m, r] = top(st, sh, *ctx, long);
                let mut placed = zones([&l, &m, &r], long, gap, pad);
                placed.iter_mut().for_each(|p| p.x += from);
                match grown {
                    Some((i, s)) => {
                        let hold = match b.zone_of(i) {
                            Some(Zone::Left) => 0.0,
                            Some(Zone::Right) => 1.0,
                            _ => 0.5,
                        };
                        if one.is_some() {
                            cover(&placed, i, s.0, hold, w, MARGIN)
                        } else {
                            make_room(&placed, i, s.0, hold, w, gap, TOP_MARGIN)
                        }
                    }
                    None => placed,
                }
            }
        };
        let one = one.filter(|_| e == Edge::Top);
        let line = one.map_or(margin(e) + thick(st, e) / 2.0, |o| o.seen.cy() / z);
        out.extend(placed.into_iter().map(|p: Placed<Island>| {
            let rest = bar::rest(st, p.kind) * bar::rel(st, p.kind);
            let tall = match grown {
                Some((i, s)) if i == p.kind => s.1,
                _ => bar::fitted(st, sh, *ctx, p.kind).1,
            };
            // Panels grow away from the edge.
            let y = match (e, one) {
                (Edge::Bottom, _) => h - line + rest / 2.0 - tall,
                // They begin where the glass under them does.
                (_, Some(o)) if tall > rest + 0.1 => o.seen.y.max(4.0) / z,
                _ => line - rest / 2.0,
            };
            (p.kind, rect(p.x, y, p.w, tall).scale(z))
        }));
    }
    out
}

/// Where on a bar an island belongs that is held at `x`: the part, and the place among the others there.
pub fn drop_at(st: &State, sh: &Shared, ctx: Ctx, i: Island, e: Edge, x: f32) -> (Zone, usize) {
    let mut ctx = ctx;
    let z = st.cfg.bar.size(e);
    let (w, x) = (ctx.w / z, x / z);
    let (zone, shown, at) = match e {
        Edge::Bottom => {
            let mut v = dock(st, sh, &mut ctx, w);
            v.retain(|o| o.kind != i);
            let at = layout::before(&row(&v, w, GAP), x);
            (Zone::Dock, v, at)
        }
        Edge::Top => {
            let (from, w) = base(st, sh, ctx).map_or((0.0, w), |o| (o.seen.x / z, o.seen.w / z));
            let (gap, pad) = spacing(st);
            let parts = top(st, sh, ctx, w).map(|mut p| {
                p.retain(|o| o.kind != i);
                p
            });
            let (n, at) = landing([&parts[0], &parts[1], &parts[2]], w, gap, pad, x - from);
            (Zone::ALL[n], parts[n].clone(), at)
        }
    };
    // Some of those in the list may not be shown at the moment.
    let list: Vec<Island> = st.cfg.bar.zone(zone).iter().copied().filter(|o| *o != i).collect();
    let next = shown.get(at).and_then(|n| list.iter().position(|o| *o == n.kind));
    (zone, next.unwrap_or(list.len()))
}

/// A panel beside the bar rather than grown out of it. The whole row stays clear, even when a notification makes the
/// pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let e = side_of(ctx, from);
    // Magnified apps reach above the dock.
    let gap = if e == Edge::Bottom && st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let more = if st.cfg.bar.edge_of(Island::Pill) == Some(e) { bar::toast_more(st) } else { 0.0 };
    let inset = depth(st, e) + more + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if e == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge of its bar.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let e = side_of(ctx, from);
    let y = match e {
        Edge::Bottom => from.y.min(ctx.h - depth(st, e) + 3.0) - gap - s.1,
        Edge::Top => from.bottom().max(depth(st, e) - 3.0) + gap,
    };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let (low, high) = (ctx.h - strip(st, Edge::Bottom), strip(st, Edge::Top));
    if y > low || y < high && !st.cfg.bar.empty(Edge::Top) {
        return above(st, ctx, rect(x, if y > low { low } else { high }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    fn of(v: &[(Island, Rect)], i: Island) -> Rect {
        v.iter().find(|x| x.0 == i).unwrap_or_else(|| panic!("{i:?} is missing")).1
    }
    #[test]
    fn the_apps_are_below_and_the_rest_above() {
        let sh = shared();
        for size in [0.6, 1.0, 1.6] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            (st.cfg.bar.top_size, st.cfg.bar.dock_size) = (size, size);
            let v = islands(&st, &sh, &mut ctx, None);
            let (pill, clock, quick, apps) = (of(&v, Island::Pill), of(&v, Island::Clock), of(&v, Island::Quick), of(&v, Island::Apps));
            assert!(pill.right() < clock.x && clock.right() < quick.x);
            assert!(pill.x < 10.0 && quick.right() > 1910.0 && (clock.cx() - 960.0).abs() < 1.0, "{pill:?} {clock:?} {quick:?}");
            assert!((apps.cx() - 960.0).abs() <= 1.0 && apps.y > 900.0 && quick.bottom() < 100.0);
            assert!((apps.h - bar::H * size).abs() < 0.01 && (quick.h - bar::H * size).abs() < 0.01);
            for e in [Edge::Bottom, Edge::Top] {
                let deep = if e == Edge::Top { pill.bottom() } else { 1080.0 - apps.y };
                assert!(strip(&st, e) >= deep, "{e:?} is not covered by its strip at {size}");
            }
        }
    }
    #[test]
    fn folded_tray_keeps_the_pinned_icons_out() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.tray_open = false;
        let original = islands(&st, &sh, &mut ctx, None);
        assert!(original.iter().all(|(i, _)| *i != Island::Tray));
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.tray_pins.clear();
        let bare = of(&islands(&st, &sh, &mut ctx, None), Island::Tray).w;
        assert!(bare > 0.0 && of(&shown, Island::Tray).w > bare, "only the arrow without a pin");
        st.cfg.bar.toggle_tray_pin("app:chat:1");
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
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Quick, (384.0, 500.0)))] {
                for all_below in [false, true] {
                    let (mut ctx, mut st) = screen(w, h);
                    if all_below {
                        for i in Island::ALL {
                            st.cfg.bar.send(*i, Some(Edge::Bottom));
                        }
                    }
                    let v = islands(&st, &sh, &mut ctx, grown);
                    if let Some((i, s)) = grown {
                        let r = of(&v, i);
                        assert!((r.w - s.0).abs() < 0.01 && (r.h - s.1).abs() < 0.01);
                    }
                    for (i, r) in &v {
                        assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                    }
                    let mut top: Vec<Rect> = v.iter().filter(|i| i.1.y < h / 2.0 && st.cfg.bar.edge_of(i.0) == Some(Edge::Top)).map(|i| i.1).collect();
                    top.sort_by(|a, b| a.x.total_cmp(&b.x));
                    assert!(top.windows(2).all(|p| p[0].right() <= p[1].x), "{top:?}");
                }
            }
        }
    }
    #[test]
    fn one_bar_holds_everything_in_the_middle_of_the_screen() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for fit in [Fit::Float, Fit::Edge, Fit::Full] {
                for (length, size, height) in [(0.3, 0.6, 24.0), (0.7, 0.85, 40.0), (1.0, 1.6, 72.0)] {
                    let (mut ctx, mut st) = screen(w, h);
                    let b = &mut st.cfg.bar;
                    (b.top_one, b.top_fit, b.top_length, b.top_size, b.top_height) = (true, fit, length, size, height);
                    let o = base(&st, &sh, ctx).unwrap();
                    assert!((o.seen.cx() - w / 2.0).abs() < 0.01 && o.seen.h == height && o.seen.w <= w && o.seen.w >= (w * length - 12.1).min(w), "{o:?}");
                    assert!((fit == Fit::Float) == (o.seen.y > 0.0) && (o.glass.y < 0.0) == (fit != Fit::Float));
                    assert!(strip(&st, Edge::Top) >= o.seen.bottom());
                    let v = islands(&st, &sh, &mut ctx, None);
                    for (i, r) in v.iter().filter(|i| i.0 != Island::Apps) {
                        assert!(r.x >= o.seen.x && r.right() <= o.seen.right() && (r.cy() - o.seen.cy()).abs() < 0.01, "{i:?} {r:?} {o:?}");
                    }
                    // What opens stays on the screen, and the others stay where they are.
                    let open = islands(&st, &sh, &mut ctx, Some((Island::Quick, (384.0, 500.0))));
                    let q = of(&open, Island::Quick);
                    assert!((q.w - 384.0).abs() < 0.01 && q.x >= 0.0 && q.right() <= w && q.y > 0.0 && q.bottom() <= h);
                    assert!(open.iter().filter(|i| i.0 != Island::Quick).all(|i| v.contains(i)));
                }
            }
        }
        let (ctx, mut st) = screen(1920.0, 1080.0);
        assert!(base(&st, &sh, ctx).is_none());
        st.cfg.bar.top_one = true;
        let at = |x| drop_at(&st, &sh, ctx, Island::Clock, Edge::Top, x);
        assert_eq!((at(300.0), at(960.0).0, at(1700.0)), ((Zone::Left, 0), Zone::Middle, (Zone::Right, 3)));
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                let mut row = islands(&st, &sh, &mut ctx, None);
                row.retain(|(i, _)| st.cfg.bar.edge_of(*i) == Some(edge));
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
        for e in [Edge::Top, Edge::Bottom] {
            let mut st = screen(0.0, 0.0).1;
            for i in Island::ALL {
                st.cfg.bar.send(*i, Some(if *i == Island::Apps { Edge::Bottom } else { e }));
            }
            for w in [1920.0, 1366.0, 1080.0, 800.0] {
                let mut ctx = screen(w, 900.0).0;
                let v = islands(&st, &sh, &mut ctx, None);
                for must in [Island::Pill, Island::Quick, Island::Apps] {
                    let r = of(&v, must);
                    assert!(r.x >= 0.0 && r.right() <= w, "{must:?} {r:?} on {w}");
                }
            }
        }
    }
    #[test]
    fn an_island_lands_among_those_in_the_list() {
        let sh = shared();
        let (ctx, st) = screen(1920.0, 1080.0);
        // There is no weather and nothing in the background, so neither is shown.
        let at = |i, e, x| drop_at(&st, &sh, ctx, i, e, x);
        assert_eq!(at(Island::Pill, Edge::Top, 950.0), (Zone::Middle, 1));
        assert_eq!(at(Island::Clock, Edge::Top, 20.0), (Zone::Left, 0));
        assert_eq!(at(Island::Memory, Edge::Top, 1915.0), (Zone::Right, 3));
        assert_eq!((at(Island::Memory, Edge::Bottom, 100.0), at(Island::Memory, Edge::Bottom, 1900.0)), ((Zone::Dock, 0), (Zone::Dock, 1)));
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = above(&st, ctx, rect(x, 8.0, 40.0, 36.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y > 44.0 && r.bottom() <= ctx.h);
            for y in [1.0, 300.0, 767.0] {
                let r = at(&st, ctx, x, y, (200.0, 300.0));
                assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() <= ctx.h);
            }
        }
    }
}
