//! Where the islands go: side by side, the whole row in the middle of the screen.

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

/// A row of islands, centred as a whole.
pub fn row<K: Copy>(items: &[Item<K>], width: f32, gap: f32) -> Vec<Placed<K>> {
    let total = items.iter().map(|i| i.w + gap).sum::<f32>() - gap;
    let mut x = ((width - total) / 2.0).round();
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        out.push(Placed { kind: i.kind, x, w: i.w });
        x += i.w + gap;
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

/// How wide some islands are side by side.
fn width<K>(items: &[Item<K>], gap: f32) -> f32 {
    (items.iter().map(|i| i.w + gap).sum::<f32>() - gap).max(0.0)
}

/// Three groups along one edge: the first from the left, the second in the middle, the third up to
/// the right. The middle one gives way when a neighbour needs its place.
pub fn zones<K: Copy>(groups: [&[Item<K>]; 3], w: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let sizes = groups.map(|g| width(g, gap));
    let after = |x: f32, i: usize| if groups[i].is_empty() { x } else { x + sizes[i] + gap };
    let right = w - margin - sizes[2];
    let free = after(margin, 0);
    let last = right - sizes[1] - if groups[2].is_empty() { 0.0 } else { gap };
    let middle = ((w - sizes[1]) / 2.0).min(last).max(free).round();
    let right = right.max(after(middle, 1)).round();
    let mut out = vec![];
    for (g, mut x) in groups.into_iter().zip([margin, middle, right]) {
        for i in g {
            out.push(Placed { kind: i.kind, x, w: i.w });
            x += i.w + gap;
        }
    }
    out
}

/// Like `grow`, for islands with room between them: only those in the way move.
pub fn make_room<K: Copy + PartialEq>(all: &[Placed<K>], who: K, w: f32, hold: f32, width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let Some(at) = all.iter().position(|p| p.kind == who) else { return all.to_vec() };
    let (old, last) = (all[at], (width - margin - w).max(margin));
    let new = Placed { x: (old.x + (old.w - w) * hold).round().clamp(margin, last), w, ..old };
    let mut out = vec![new];
    let mut end = new.x - gap;
    for p in all[..at].iter().rev() {
        let x = p.x.min(end - p.w);
        if x < margin {
            break;
        }
        out.insert(0, Placed { x, ..*p });
        end = x - gap;
    }
    let mut from = new.x + new.w + gap;
    for p in &all[at + 1..] {
        let x = p.x.max(from);
        if x + p.w > width - margin {
            break;
        }
        out.push(Placed { x, ..*p });
        from = x + p.w + gap;
    }
    out
}

/// One of them takes a different width, and those it then lies over are left out. Nobody moves.
pub fn cover<K: Copy + PartialEq>(all: &[Placed<K>], who: K, w: f32, hold: f32, width: f32, margin: f32) -> Vec<Placed<K>> {
    let Some(old) = all.iter().find(|p| p.kind == who) else { return all.to_vec() };
    let x = (old.x + (old.w - w) * hold).round().clamp(margin, (width - margin - w).max(margin));
    all.iter().filter(|p| p.kind == who || p.x + p.w <= x || p.x >= x + w).map(|p| if p.kind == who { Placed { x, w, ..*p } } else { *p }).collect()
}

/// Which of the three groups something at `x` belongs to, and its place in it. `groups` are the others.
pub fn landing<K: Copy>(groups: [&[Item<K>]; 3], w: f32, gap: f32, margin: f32, x: f32) -> (usize, usize) {
    let all = zones(groups, w, gap, margin);
    let (a, b) = (groups[0].len(), groups[0].len() + groups[1].len());
    let span = |p: &[Placed<K>], none: f32| (p.first().map_or(none, |f| f.x), p.last().map_or(none, |l| l.x + l.w));
    let (left, middle, right) = (span(&all[..a], margin), span(&all[a..b], w / 2.0), span(&all[b..], w - margin));
    let zone = if x < (left.1 + middle.0) / 2.0 {
        0
    } else if x < (middle.1 + right.0) / 2.0 {
        1
    } else {
        2
    };
    let part = [&all[..a], &all[a..b], &all[b..]][zone];
    (zone, before(part, x))
}
/// How many of them have their middle left of `x`.
pub fn before<K>(row: &[Placed<K>], x: f32) -> usize {
    row.iter().filter(|p| p.x + p.w / 2.0 < x).count()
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

#[cfg(test)]
mod tests {
    use super::*;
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
            let p = row(&items, 1920.0, 8.0);
            let last = p.last().unwrap();
            assert!(even(&p) && p.len() == items.len(), "{p:?}");
            assert!((p[0].x - (1920.0 - last.x - last.w)).abs() <= 1.0, "{p:?}");
        }
    }
    #[test]
    fn neighbours_step_back_from_the_one_that_grows() {
        let r = row(&[it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1200.0, 8.0);
        let p = grow(&r, 'p', 400.0, 0.5, 1200.0, 8.0, 8.0);
        assert!(even(&p) && p.len() == 3);
        assert_eq!(p[1].x + 200.0, r[1].x + 100.0, "it stays over the same place");
        // The one at the end grows outwards and nobody has to move.
        let p = grow(&r, 's', 300.0, 1.0, 1200.0, 8.0, 8.0);
        assert_eq!((p[0].x + p[0].w, p[1], p[2]), (r[0].x + r[0].w, r[1], r[2]));
    }
    #[test]
    fn what_grows_stays_on_the_screen() {
        let r = row(&[it('w', 100.0), it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1000.0, 8.0);
        let p = grow(&r, 's', 400.0, 1.0, 1000.0, 8.0, 8.0);
        assert_eq!(p[0], Placed { kind: 's', x: 8.0, w: 400.0 });
        assert!(even(&p) && p.last().unwrap().x + p.last().unwrap().w <= 992.0);
        assert_eq!(p.iter().map(|p| p.kind).collect::<String>(), "spa", "the outermost gives way");
    }
    #[test]
    fn the_top_has_two_corners_and_a_middle() {
        let (l, m, r) = ([it('p', 200.0)], [it('w', 60.0), it('c', 100.0)], [it('a', 50.0), it('q', 90.0)]);
        let p = zones([&l, &m, &r], 1000.0, 8.0, 8.0);
        assert_eq!(p.iter().map(|p| p.x).collect::<Vec<_>>(), [8.0, 416.0, 484.0, 844.0, 902.0]);
        // A corner that needs more pushes the middle aside, but nothing overlaps.
        let p = zones([&[it('p', 480.0)], &m, &r], 1000.0, 8.0, 8.0);
        assert_eq!((p[1].x, p[3].x), (496.0, 844.0));
        let p = zones([&[], &[it('m', 300.0)], &[it('q', 500.0)]], 1000.0, 8.0, 8.0);
        assert_eq!((p[0].x, p[1].x), (184.0, 492.0));
        assert!(zones::<char>([&[], &[], &[]], 1000.0, 8.0, 8.0).is_empty());
    }
    #[test]
    fn only_those_in_the_way_of_a_panel_move() {
        let p = zones([&[it('p', 200.0)], &[it('c', 100.0)], &[it('a', 50.0), it('q', 90.0)]], 1000.0, 8.0, 8.0);
        let left = make_room(&p, 'p', 400.0, 0.0, 1000.0, 8.0, 8.0);
        assert_eq!((left[0], left[1], left[3]), (Placed { kind: 'p', x: 8.0, w: 400.0 }, p[1], p[3]));
        let right = make_room(&p, 'q', 300.0, 1.0, 1000.0, 8.0, 8.0);
        assert_eq!((right[3].x, right[2].x, right[1]), (692.0, 634.0, p[1]));
        // Those with nowhere to go are left out.
        assert_eq!(make_room(&p, 'c', 900.0, 0.5, 1000.0, 8.0, 8.0).len(), 1);
    }
    #[test]
    fn a_panel_can_lie_over_its_neighbours() {
        let p = zones([&[it('p', 200.0)], &[it('c', 100.0)], &[it('a', 50.0), it('q', 90.0)]], 1000.0, 8.0, 8.0);
        assert_eq!(cover(&p, 'q', 300.0, 1.0, 1000.0, 8.0), [p[0], p[1], Placed { kind: 'q', x: 692.0, w: 300.0 }]);
        assert_eq!(cover(&p, 'p', 400.0, 0.0, 1000.0, 8.0)[1..], p[1..]);
        assert_eq!(cover(&p, 'x', 400.0, 0.0, 1000.0, 8.0), p);
    }
    #[test]
    fn what_is_dropped_lands_where_it_was_let_go() {
        let (l, m, r) = ([it('p', 200.0)], [it('c', 100.0)], [it('a', 50.0), it('q', 90.0)]);
        let at = |x| landing([&l, &m, &r], 1000.0, 8.0, 8.0, x);
        assert_eq!([at(20.0), at(150.0), at(480.0), at(520.0), at(850.0), at(900.0), at(990.0)], [(0, 0), (0, 1), (1, 0), (1, 1), (2, 0), (2, 1), (2, 2)]);
        // An empty bar has its three parts too.
        let at = |x| landing::<char>([&[], &[], &[]], 1000.0, 8.0, 8.0, x);
        assert_eq!([at(100.0), at(500.0), at(900.0)], [(0, 0), (1, 0), (2, 0)]);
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
}
