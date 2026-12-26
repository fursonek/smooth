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

/// Parameters of Apple-style macOS Dock cosine-bell fisheye magnification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockWave {
    /// Half-width (radius) of the cosine bell wave.
    pub reach: f32,
    /// Extra scale at the peak (`max_scale - 1.0`).
    pub extra: f32,
    /// Horizontal push amplitude per side (`~0.36 * reach`, or capped by available margin).
    pub push: f32,
    /// Vertical lift at the peak (negative for bottom bar, positive for top bar).
    pub lift: f32,
}

/// Smooth Apple cosine bell `0.5 * (1 + cos(pi * u))` for `u` in `[-1, 1]`.
pub fn dock_bell(u: f32) -> f32 {
    let u = u.clamp(-1.0, 1.0);
    0.5 * (1.0 + (std::f32::consts::PI * u).cos())
}

/// Exact antiderivative of `2 * dock_bell(u)` from `0` to `u`: `u + sin(pi * u) / pi`.
pub fn dock_integral(u: f32) -> f32 {
    let u = u.clamp(-1.0, 1.0);
    u + (std::f32::consts::PI * u).sin() / std::f32::consts::PI
}

/// Total dock width expansion `ew` and midpoint shift `mid` for an icon strip `[min_c, max_c]`.
pub fn dock_bounds(min_c: f32, max_c: f32, pointer_x: f32, k: f32, w: DockWave) -> (f32, f32) {
    if w.reach <= 0.0 || k <= 0.0 || w.extra <= 0.0 {
        return (0.0, 0.0);
    }
    let dl = k * w.extra * w.push * dock_integral((min_c - pointer_x) / w.reach);
    let dr = k * w.extra * w.push * dock_integral((max_c - pointer_x) / w.reach);
    (dr - dl, 0.5 * (dl + dr))
}

/// `(scale, dx, dy)` for a single icon centered at `c` within `[min_c, max_c]`.
pub fn dock_transform(c: f32, min_c: f32, max_c: f32, pointer_x: f32, k: f32, w: DockWave) -> (f32, f32, f32) {
    if w.reach <= 0.0 || k <= 0.0 || w.extra <= 0.0 {
        return (1.0, 0.0, 0.0);
    }
    let (_, mid) = dock_bounds(min_c, max_c, pointer_x, k, w);
    let u = (c - pointer_x) / w.reach;
    let bell = dock_bell(u);
    let scale = 1.0 + k * w.extra * bell;
    let dx = k * w.extra * w.push * dock_integral(u) - mid;
    let dy = k * w.extra * w.lift * bell;
    (scale, dx, dy)
}

/// Given rest icon centers `centers` and slot width, find the icon visually under `pointer_x`.
pub fn dock_hit(centers: &[f32], slot_w: f32, pointer_x: f32, k: f32, w: DockWave) -> Option<usize> {
    let (&min_c, &max_c) = (centers.first()?, centers.last()?);
    let mut best: Option<(usize, f32)> = None;
    for (i, &c) in centers.iter().enumerate() {
        let (scale, dx, _) = dock_transform(c, min_c, max_c, pointer_x, k, w);
        let half = slot_w * 0.5 * scale.max(1.0);
        let dist = (pointer_x - (c + dx)).abs();
        if dist <= half && best.is_none_or(|b| dist < b.1) {
            best = Some((i, dist));
        }
    }
    best.map(|b| b.0)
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
    #[test]
    fn apple_dock_wave_never_overlaps_and_frames_edges_exactly() {
        let slot = 42.0;
        let icon = 26.0;
        let centers: Vec<f32> = (0..12).map(|i| 26.0 + i as f32 * slot).collect();
        let (min_c, max_c) = (*centers.first().unwrap(), *centers.last().unwrap());
        let wave = DockWave { reach: 150.0, extra: 0.85, push: 0.36 * 150.0, lift: -4.0 };
        for step in 0..=40 {
            let px = min_c + (max_c - min_c) * (step as f32 / 40.0);
            let (ew, _) = dock_bounds(min_c, max_c, px, 1.0, wave);
            let t0 = dock_transform(min_c, min_c, max_c, px, 1.0, wave);
            let tn = dock_transform(max_c, min_c, max_c, px, 1.0, wave);
            assert!((t0.1 + ew * 0.5).abs() < 1e-3, "left edge mismatch at px={px}");
            assert!((tn.1 - ew * 0.5).abs() < 1e-3, "right edge mismatch at px={px}");
            for pair in centers.windows(2) {
                let (sa, dxa, _) = dock_transform(pair[0], min_c, max_c, px, 1.0, wave);
                let (sb, dxb, _) = dock_transform(pair[1], min_c, max_c, px, 1.0, wave);
                let right_a = pair[0] + dxa + icon * 0.5 * sa;
                let left_b = pair[1] + dxb - icon * 0.5 * sb;
                assert!(right_a < left_b, "overlap at px={px}: {right_a} >= {left_b}");
            }
        }
        assert_eq!(dock_bounds(min_c, max_c, centers[5], 0.0, wave), (0.0, 0.0));
        assert_eq!(dock_transform(centers[5], min_c, max_c, centers[5], 0.0, wave), (1.0, 0.0, 0.0));
        assert_eq!(dock_hit(&centers, slot, centers[5], 1.0, wave), Some(5));
    }
}
