//! Where the islands go: side by side, the whole row in the middle of the screen or anywhere else along its edge.

use crate::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item<K> {
    pub kind: K,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed<K> {
    pub kind: K,
    pub x: f32,
    pub w: f32,
}

/// Where something of width `w` begins, `along` the way from the left end of the screen to the right one.
/// What is too wide for the screen is centred.
pub fn start(w: f32, width: f32, along: f32, margin: f32) -> f32 {
    let free = width - w;
    if free <= margin * 2.0 {
        return (free / 2.0).round();
    }
    (margin + (free - margin * 2.0) * along).round()
}

/// How close to the middle the row has to be to stay there.
const SNAP: f32 = 14.0;

/// The new place of a row of width `w` that was at `from` and has been pulled by `dx`.
pub fn slide(from: f32, dx: f32, w: f32, width: f32, margin: f32) -> f32 {
    let free = width - w - margin * 2.0;
    if free < 1.0 {
        return from;
    }
    let to = (from + dx / free).clamp(0.0, 1.0);
    if (to - 0.5).abs() * free < SNAP {
        0.5
    } else {
        to
    }
}

/// A row of islands, placed as a whole.
pub fn row<K: Copy>(items: &[Item<K>], width: f32, gap: f32, along: f32, margin: f32) -> Vec<Placed<K>> {
    let total = items.iter().map(|i| i.w + gap).sum::<f32>() - gap;
    let mut x = start(total, width, along, margin);
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        out.push(Placed { kind: i.kind, x, w: i.w });
        x += i.w + gap;
    }
    out
}

/// Islands at both ends and `mid` between them, in the middle of the screen if the others leave that free.
pub fn spread<K: Copy>(left: &[Item<K>], mid: Option<Item<K>>, right: &[Item<K>], width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let mut out = Vec::with_capacity(left.len() + right.len() + 1);
    let mut from = margin;
    for i in left {
        out.push(Placed { kind: i.kind, x: from, w: i.w });
        from += i.w + gap;
    }
    let to = width - margin - right.iter().map(|i| i.w + gap).sum::<f32>();
    let mut next = to + gap;
    if let Some(m) = mid {
        let x = ((width - m.w) / 2.0).round().min(to - m.w).max(from);
        out.push(Placed { kind: m.kind, x, w: m.w });
        next = next.max(x + m.w + gap);
    } else {
        next = next.max(from);
    }
    for i in right {
        out.push(Placed { kind: i.kind, x: next, w: i.w });
        next += i.w + gap;
    }
    out
}

/// Rows of islands, each at its own place along the edge. Those that would lie on each other move apart.
pub fn scatter<K: Copy>(rows: &[(f32, Vec<Item<K>>)], width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let mut out: Vec<_> = rows.iter().flat_map(|(along, r)| row(r, width, gap, *along, margin)).collect();
    let mut from = margin;
    for p in &mut out {
        p.x = p.x.max(from);
        from = p.x + p.w + gap;
    }
    let mut to = width - margin;
    for p in out.iter_mut().rev() {
        p.x = p.x.min(to - p.w);
        to = p.x - gap;
    }
    out
}

/// How close to a neighbour, an end or the middle a dragged island has to be to go there.
const PULL: f32 = 10.0;

/// One island of `row` is dragged to `x`. The others stay where they are, or make room; one that is passed by half goes to
/// the other side.
pub fn carry<K: Copy + PartialEq>(row: &[Placed<K>], who: K, x: f32, width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let Some(at) = row.iter().position(|p| p.kind == who) else { return row.to_vec() };
    let w = row[at].w;
    let x = x.min(width - margin - w).max(margin);
    let before = |(k, p): &(usize, &Placed<K>)| {
        let mid = p.x + p.w / 2.0;
        if *k < at {
            x > mid
        } else {
            x + w > mid
        }
    };
    let (left, right): (Vec<_>, Vec<_>) = row.iter().enumerate().filter(|(k, _)| *k != at).partition(before);
    let (mut left, right): (Vec<_>, Vec<_>) = (left.into_iter().map(|p| *p.1).collect(), right.into_iter().map(|p| *p.1).collect());
    let ends = [Some(margin), Some(width - margin - w), Some(((width - w) / 2.0).round())];
    let next = [left.last().map(|p| p.x + p.w + gap), right.first().map(|p| p.x - gap - w)];
    let near = next.into_iter().chain(ends).flatten().filter(|to| (to - x).abs() <= PULL).min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs()));
    left.push(Placed { x: near.unwrap_or(x), ..row[at] });
    left.extend(right);
    grow_apart(&left, who, w, 0.0, width, gap, margin)
}

/// What to remember of a row so that `scatter` puts it there again: the first of those that touch has a place.
pub fn places<K: Copy>(row: &[Placed<K>], width: f32, gap: f32, margin: f32) -> Vec<(K, Option<f32>)> {
    let mut out = Vec::with_capacity(row.len());
    for r in row.chunk_by(|a, b| b.x - a.x - a.w <= gap + 1.0) {
        let (first, last) = (r[0], r[r.len() - 1]);
        let free = width - 2.0 * margin - (last.x + last.w - first.x);
        let from = first.x - margin;
        let along = match from {
            _ if free < 1.0 || (from - free / 2.0).abs() <= 1.0 => 0.5,
            f if f <= 1.0 => 0.0,
            f if f >= free - 1.0 => 1.0,
            f => f / free,
        };
        out.push((first.kind, Some(along)));
        out.extend(r[1..].iter().map(|p| (p.kind, None)));
    }
    out
}

/// The new order of all islands, those that are out of sight included, after `seen` has been rearranged.
pub fn reorder<K: Copy + PartialEq>(order: &[K], place: impl Fn(K) -> Option<f32>, seen: &[(K, Option<f32>)]) -> Vec<(K, Option<f32>)> {
    let mut out = seen.to_vec();
    for (n, k) in order.iter().enumerate().filter(|(_, k)| !seen.iter().any(|s| s.0 == **k)) {
        let own = place(*k);
        let at = match own {
            Some(p) => out.iter().position(|o| o.1.is_some_and(|q| q >= p)).unwrap_or(out.len()),
            // It followed somebody.
            None => order[..n].iter().rev().find_map(|b| out.iter().position(|o| o.0 == *b)).map_or(out.len().min(1), |i| i + 1),
        };
        out.insert(at, (*k, own));
    }
    out
}

/// Like `grow`, for islands with free space between them: only those in the way move.
pub fn grow_apart<K: Copy + PartialEq>(row: &[Placed<K>], who: K, w: f32, hold: f32, width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let Some(at) = row.iter().position(|p| p.kind == who) else { return row.to_vec() };
    let old = row[at];
    let taken = |v: &[Placed<K>]| v.iter().map(|p| p.w + gap).sum::<f32>();
    // Leave room for all the others if there is enough for everybody.
    let (first, last) = (margin + taken(&row[..at]), width - margin - taken(&row[at + 1..]) - w);
    let (first, last) = if first <= last { (first, last) } else { (margin, (width - margin - w).max(margin)) };
    let new = Placed { x: (old.x + (old.w - w) * hold).round().clamp(first, last), w, ..old };
    let mut out = vec![new];
    let mut end = new.x - gap;
    for p in row[..at].iter().rev() {
        let x = p.x.min(end - p.w);
        if x < margin {
            break;
        }
        out.insert(0, Placed { x, ..*p });
        end = x - gap;
    }
    let mut start = new.x + new.w + gap;
    for p in &row[at + 1..] {
        let x = p.x.max(start);
        if x + p.w > width - margin {
            break;
        }
        out.push(Placed { x, ..*p });
        start = x + p.w + gap;
    }
    out
}

/// One island of a row takes a different width and the others make room for it. `hold` says which
/// point of it stays where it was: 0 is the left edge, 1 the right one. Who no longer fits is left out.
pub fn grow<K: Copy + PartialEq>(row: &[Placed<K>], who: K, w: f32, hold: f32, width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let Some(at) = row.iter().position(|p| p.kind == who) else { return row.to_vec() };
    let (old, last) = (row[at], (width - margin - w).max(margin));
    let new = Placed { x: (old.x + (old.w - w) * hold).round().clamp(margin, last), w, ..old };
    let mut out = vec![new];
    let mut x = new.x;
    for p in row[..at].iter().rev() {
        x -= gap + p.w;
        if x < margin {
            break;
        }
        out.insert(0, Placed { x, ..*p });
    }
    let mut x = new.x + new.w + gap;
    for p in &row[at + 1..] {
        if x + p.w > width - margin {
            break;
        }
        out.push(Placed { x, ..*p });
        x += p.w + gap;
    }
    out
}

/// How many apps fit. With overflow one slot goes to the "more" button.
pub fn fit_apps(count: usize, slot: f32, pad: f32, room: f32) -> usize {
    let slots = ((room - pad) / slot).floor().max(1.0) as usize;
    if count <= slots {
        count
    } else {
        slots.saturating_sub(1)
    }
}

/// Where a dragged thing belongs, given the centres of all things in order (its own included).
/// A neighbour gives way only once the pointer passes its centre.
pub fn drop_index(centres: &[f32], from: usize, x: f32) -> usize {
    let mut i = from;
    while i + 1 < centres.len() && x > centres[i + 1] {
        i += 1;
    }
    while i > 0 && x < centres[i - 1] {
        i -= 1;
    }
    i
}

pub fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from != to && from < v.len() && to < v.len() {
        let x = v.remove(from);
        v.insert(to, x);
    }
}

/// Where a window of that size goes when it is dropped at a point: around it, but never over the
/// edges of `work`, and no larger than that.
pub fn land(size: (f32, f32), at: (f32, f32), work: Rect) -> Rect {
    let (w, h) = (size.0.min(work.w), size.1.min(work.h));
    let within = |v: f32, a: f32, b: f32| v.clamp(a, b.max(a)).round();
    rect(within(at.0 - w / 2.0, work.x, work.right() - w), within(at.1 - h / 2.0, work.y, work.bottom() - h), w, h)
}

/// Tight bounding box `(x, y, w, h)` covering `boxes`, clamped to `0..w` and `0..h`.
/// Empty input yields `(0, 0, 1, 1)` so an input window stays tiny and never spans the screen.
pub fn input_bounds(boxes: &[(i32, i32, i32, i32, i32)], w: i32, h: i32) -> (i32, i32, i32, i32) {
    let (mw, mh) = (w.max(0), h.max(0));
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for &(l, t, r, b, _) in boxes {
        let (l, t, r, b) = (l.clamp(0, mw), t.clamp(0, mh), r.clamp(0, mw), b.clamp(0, mh));
        if r > l && b > t {
            min_x = min_x.min(l);
            min_y = min_y.min(t);
            max_x = max_x.max(r);
            max_y = max_y.max(b);
        }
    }
    if min_x < max_x && min_y < max_y {
        (min_x, min_y, max_x - min_x, max_y - min_y)
    } else {
        (0, 0, 1, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(v: &[(char, f32, f32)]) -> Vec<Placed<char>> {
        v.iter().map(|(kind, x, w)| Placed { kind: *kind, x: *x, w: *w }).collect()
    }
    fn xs(v: &[Placed<char>]) -> Vec<(char, f32)> {
        v.iter().map(|p| (p.kind, p.x)).collect()
    }
    #[test]
    fn a_dragged_island_stays_where_it_is_let_go() {
        // Apps, batteries and clock as on a real bar.
        let bar = at(&[('a', 8.0, 860.0), ('b', 1450.0, 126.0), ('c', 1584.0, 282.0)]);
        let go = |x| carry(&bar, 'a', x, 1874.0, 8.0, 8.0);
        assert_eq!(xs(&go(200.0)), [('a', 200.0), ('b', 1450.0), ('c', 1584.0)], "nobody is in the way");
        assert_eq!(xs(&go(588.0)), [('a', 582.0), ('b', 1450.0), ('c', 1584.0)], "next to the batteries");
        assert_eq!(xs(&go(620.0)), [('a', 582.0), ('b', 1450.0), ('c', 1584.0)], "they have no room to give");
        assert_eq!(xs(&go(700.0)), [('b', 566.0), ('a', 700.0), ('c', 1584.0)], "between the two");
        assert_eq!(xs(&go(5000.0)), [('b', 582.0), ('c', 716.0), ('a', 1006.0)], "past everybody");
        assert_eq!(xs(&go(12.0))[0], ('a', 8.0));
        for x in (0..1900).map(|x| x as f32) {
            let v = go(x);
            assert_eq!(v.len(), 3);
            assert!(v.windows(2).all(|p| p[0].x + p[0].w + 8.0 <= p[1].x) && v[0].x >= 8.0 && v[2].x + v[2].w <= 1866.0, "{x}: {v:?}");
            // Let go there, it is all found again.
            let kept = places(&v, 1874.0, 8.0, 8.0);
            let mut rows: Vec<(f32, Vec<Item<char>>)> = vec![];
            for ((k, along), p) in kept.iter().zip(&v) {
                match along {
                    Some(a) => rows.push((*a, vec![Item { kind: *k, w: p.w }])),
                    None => rows.last_mut().unwrap().1.push(Item { kind: *k, w: p.w }),
                }
            }
            for (a, b) in scatter(&rows, 1874.0, 8.0, 8.0).iter().zip(&v) {
                assert!(a.kind == b.kind && (a.x - b.x).abs() <= 1.5, "{x}: {a:?} {b:?}");
            }
        }
    }
    #[test]
    fn rows_at_their_places_move_apart() {
        let i = |kind, w| Item { kind, w };
        let v = scatter(&[(0.5, vec![i('a', 100.0)]), (0.5, vec![i('b', 100.0), i('c', 50.0)]), (1.0, vec![i('d', 300.0)])], 1000.0, 8.0, 8.0);
        assert!(v.windows(2).all(|p| p[0].x + p[0].w + 8.0 <= p[1].x), "{v:?}");
        assert_eq!(v[3].x, 692.0);
        let full = scatter(&[(1.0, vec![i('a', 400.0)]), (0.0, vec![i('b', 400.0)])], 824.0, 8.0, 8.0);
        assert_eq!(xs(&full), [('a', 8.0), ('b', 416.0)]);
    }
    #[test]
    fn who_is_out_of_sight_keeps_its_company() {
        let seen = [('a', Some(0.0)), ('b', Some(0.9)), ('c', None)];
        let own = |k| (k == 'q').then_some(0.5);
        assert_eq!(reorder(&['b', 'p', 'a', 'c', 'q'], own, &seen).iter().map(|k| k.0).collect::<String>(), "aqbpc");
        assert_eq!(reorder(&['p', 'a', 'b', 'c'], own, &seen).iter().map(|k| k.0).collect::<String>(), "apbc");
    }
    #[test]
    fn a_dropped_window_stays_on_its_screen() {
        let work = rect(-1920.0, 360.0, 1920.0, 1040.0);
        assert_eq!(land((800.0, 600.0), (-960.0, 880.0), work), rect(-1360.0, 580.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1919.0, 361.0), work), rect(-1920.0, 360.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1.0, 1399.0), work), rect(-800.0, 800.0, 800.0, 600.0));
        assert_eq!(land((2560.0, 1400.0), (-5.0, 900.0), work), work);
    }
    fn it(k: char, w: f32) -> Item<char> {
        Item { kind: k, w }
    }
    fn even(p: &[Placed<char>]) -> bool {
        p.windows(2).all(|w| (w[1].x - w[0].x - w[0].w - 8.0).abs() < 1e-3)
    }
    #[test]
    fn the_row_is_centred_whatever_is_in_it() {
        for items in [vec![it('p', 230.0)], vec![it('s', 232.0), it('p', 230.0), it('a', 346.0), it('i', 96.0)], vec![it('p', 200.0), it('a', 300.0)]] {
            let p = row(&items, 1920.0, 8.0, 0.5, 8.0);
            let last = p.last().unwrap();
            assert!(even(&p) && p.len() == items.len(), "{p:?}");
            assert!((p[0].x - (1920.0 - last.x - last.w)).abs() <= 1.0, "{p:?}");
        }
    }
    #[test]
    fn the_row_reaches_both_ends() {
        let items = [it('s', 200.0), it('p', 200.0)];
        let ends = |along| {
            let p = row(&items, 1000.0, 8.0, along, 8.0);
            (p[0].x, p[1].x + p[1].w)
        };
        assert_eq!(ends(0.0), (8.0, 416.0));
        assert_eq!(ends(1.0), (584.0, 992.0));
        assert_eq!(start(1100.0, 1000.0, 0.0, 8.0), -50.0, "too wide: the same is missing on both sides");
    }
    #[test]
    fn a_pulled_row_follows_the_pointer() {
        // 584 free units between the margins.
        let to = slide(0.5, -100.0, 400.0, 1000.0, 8.0);
        assert_eq!(start(400.0, 1000.0, to, 8.0), start(400.0, 1000.0, 0.5, 8.0) - 100.0);
        assert_eq!((slide(0.5, 900.0, 400.0, 1000.0, 8.0), slide(0.5, -900.0, 400.0, 1000.0, 8.0)), (1.0, 0.0));
        assert_eq!(slide(0.0, 285.0, 400.0, 1000.0, 8.0), 0.5, "the middle holds on to it");
        assert_eq!(slide(0.3, 50.0, 990.0, 1000.0, 8.0), 0.3, "nowhere to go");
    }
    #[test]
    fn apps_stand_between_the_ends() {
        let (s, p, a) = (it('s', 200.0), it('p', 200.0), it('a', 400.0));
        let at = |v: Vec<Placed<char>>| v.iter().map(|p| (p.kind, p.x)).collect::<Vec<_>>();
        assert_eq!(at(spread(&[s], Some(a), &[p], 2000.0, 8.0, 8.0)), [('s', 8.0), ('a', 800.0), ('p', 1792.0)]);
        assert_eq!(at(spread(&[a], None, &[s, p], 2000.0, 8.0, 8.0)), [('a', 8.0), ('s', 1584.0), ('p', 1792.0)]);
        // No room in the middle: beside the others, never over them.
        assert_eq!(at(spread(&[s, p], Some(a), &[], 1000.0, 8.0, 8.0)), [('s', 8.0), ('p', 216.0), ('a', 424.0)]);
        assert_eq!(at(spread(&[], Some(a), &[s, p], 1000.0, 8.0, 8.0)), [('a', 176.0), ('s', 584.0), ('p', 792.0)]);
    }
    #[test]
    fn only_who_is_in_the_way_moves() {
        let r = spread(&[it('s', 200.0)], Some(it('a', 400.0)), &[it('p', 200.0)], 2000.0, 8.0, 8.0);
        let p = grow_apart(&r, 's', 400.0, 1.0, 2000.0, 8.0, 8.0);
        assert_eq!((p[0].x, p[1], p[2]), (8.0, r[1], r[2]));
        let p = grow_apart(&r, 's', 900.0, 1.0, 2000.0, 8.0, 8.0);
        assert_eq!((p[0].x, p[1].x, p[2]), (8.0, 916.0, r[2]));
        let p = grow_apart(&r, 'p', 900.0, 0.0, 2000.0, 8.0, 8.0);
        assert_eq!((p[0], p[1].x, p[2].x), (r[0], 684.0, 1092.0));
        // It would cover the one at the end, which has nowhere to go.
        let r = spread(&[it('a', 400.0)], None, &[it('p', 200.0), it('s', 200.0)], 2000.0, 8.0, 8.0);
        let p = grow_apart(&r, 'p', 900.0, 0.5, 2000.0, 8.0, 8.0);
        assert_eq!((p[0], p[1].x, p[2]), (r[0], 884.0, r[2]));
    }
    #[test]
    fn neighbours_step_back_from_the_one_that_grows() {
        let r = row(&[it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1200.0, 8.0, 0.5, 8.0);
        let p = grow(&r, 'p', 400.0, 0.5, 1200.0, 8.0, 8.0);
        assert!(even(&p) && p.len() == 3);
        assert_eq!(p[1].x + 200.0, r[1].x + 100.0, "it stays over the same place");
        // The one at the end grows outwards and nobody has to move.
        let p = grow(&r, 's', 300.0, 1.0, 1200.0, 8.0, 8.0);
        assert_eq!((p[0].x + p[0].w, p[1], p[2]), (r[0].x + r[0].w, r[1], r[2]));
    }
    #[test]
    fn what_grows_stays_on_the_screen() {
        let r = row(&[it('w', 100.0), it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1000.0, 8.0, 0.5, 8.0);
        let p = grow(&r, 's', 400.0, 1.0, 1000.0, 8.0, 8.0);
        assert_eq!(p[0], Placed { kind: 's', x: 8.0, w: 400.0 });
        assert!(even(&p) && p.last().unwrap().x + p.last().unwrap().w <= 992.0);
        assert_eq!(p.iter().map(|p| p.kind).collect::<String>(), "spa", "the outermost gives way");
    }
    #[test]
    fn overflow_keeps_room_for_more() {
        assert_eq!(fit_apps(5, 40.0, 10.0, 210.0), 5);
        assert_eq!(fit_apps(6, 40.0, 10.0, 210.0), 4);
        assert_eq!(fit_apps(3, 40.0, 10.0, 0.0), 0);
    }
    #[test]
    fn neighbours_wait_for_the_pointer() {
        let c = [20.0, 60.0, 100.0, 140.0];
        assert_eq!(drop_index(&c, 1, 95.0), 1);
        assert_eq!(drop_index(&c, 1, 101.0), 2);
        assert_eq!(drop_index(&c, 1, 500.0), 3);
        assert_eq!(drop_index(&c, 3, 19.0), 0);
        let mut v = vec![1, 2, 3, 4];
        move_item(&mut v, 0, 2);
        assert_eq!(v, [2, 3, 1, 4]);
    }
    #[test]
    fn input_bounds_tightly_wraps_active_regions() {
        assert_eq!(input_bounds(&[], 1920, 1080), (0, 0, 1, 1));
        assert_eq!(input_bounds(&[(500, 500, 500, 520, 0), (-50, -50, -10, -10, 0)], 1920, 1080), (0, 0, 1, 1));
        let bar_and_panel = [(400, 1020, 1520, 1080, 20), (760, 420, 1160, 1020, 24)];
        let b = input_bounds(&bar_and_panel, 1920, 1080);
        assert_eq!(b, (400, 420, 1120, 660));
        assert!(b.2 < 1920 && b.3 < 1080);
        assert_eq!(input_bounds(&[(-40, 1030, 2000, 1120, 18)], 1920, 1080), (0, 1030, 1920, 50));
    }
}
