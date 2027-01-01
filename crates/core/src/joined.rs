//! Space between neighbours sharing a single piece of glass.
use crate::config::Island;
use crate::layout::Item;
use std::time::{Duration, Instant};

// Per monitor, only across unchanged seams. Fit the apps and live text before
// spending any spare pixels on a temporary width. Never reserve a worst case.
#[derive(Clone, Copy)]
struct Recent {
    neighbours: (Option<Island>, Option<Island>),
    width: f32,
    until: Option<Instant>,
}
#[derive(Default, Clone)]
pub struct Widths {
    last: [Option<Recent>; Island::ALL.len()],
    pub held: bool,
}
impl Widths {
    pub fn clear(&mut self) {
        self.last.fill(None);
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.last.iter().flatten().filter_map(|w| w.until).min()
    }
    pub fn keep(&mut self, items: &mut [Item<Island>], mut spare: f32, now: Instant) {
        let old = std::mem::take(&mut self.last);
        for n in 0..items.len() {
            let i = items[n].kind;
            if !i.meter() && !matches!(i, Island::Ai | Island::Github | Island::ScreenTime) {
                continue;
            }
            let before = items[n].near.then(|| items[n - 1].kind);
            let after = items.get(n + 1).filter(|v| v.near).map(|v| v.kind);
            if before.is_none() && after.is_none() {
                continue;
            }
            let neighbours = (before, after);
            let w = items[n].w;
            let mut next = Recent { neighbours, width: w, until: None };
            if let Some(prev) = old[i as usize].filter(|p| p.neighbours == neighbours && p.width > w) {
                let until = prev.until.unwrap_or(now + Duration::from_millis(2500));
                let extra = prev.width - w;
                if (self.held || now < until) && extra <= spare && extra <= 16.0 {
                    next.width = prev.width;
                    next.until = Some(until);
                    spare -= extra;
                    items[n].w = prev.width;
                }
            }
            self.last[i as usize] = Some(next);
        }
    }
}

// Empty space that may be shared with a neighbour. Reserve space inside an
// island is never borrowed unless the slot is first or last.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bounds {
    pub natural: f32,
    pub front: f32,
    pub back: f32,
}

/// Trim only empty space facing another island. Use the same leading
/// displacement for the painter and its hit targets. Refit from original
/// widths each time the screen loses a widget.
pub fn share_edges(items: &mut [Item<Island>], metrics: &[Bounds; Island::ALL.len()], offsets: &mut [u8; Island::ALL.len()], owner: Option<Island>) {
    let width = 16.0_f32;
    offsets.fill(0);
    for item in items.iter_mut() {
        item.w = metrics[item.kind as usize].natural;
    }
    for n in 1..items.len() {
        if !items[n].near {
            continue;
        }
        let (a, b) = (items[n - 1].kind, items[n].kind);
        if owner == Some(a) || owner == Some(b) {
            continue;
        }
        let left = metrics[a as usize].back;
        let right = metrics[b as usize].front;
        let trim = (left + right - width).floor().max(0.0);
        if trim == 0.0 {
            continue;
        }
        // Leave a safety inset and an independently clickable area per island.
        let limit = |i: &Item<Island>, pad: f32| (pad - 4.0).min(i.w - 32.0).floor().max(0.0);
        let amax = limit(&items[n - 1], left);
        let bmax = limit(&items[n], right);
        let first = (left - width * 0.5).round().clamp(0.0, trim.min(amax));
        let second = (trim - first).min(bmax).min(u8::MAX as f32);
        let first = (trim - second).min(amax);
        items[n - 1].w -= first;
        items[n].w -= second;
        offsets[b as usize] = second as u8;
    }
}

use crate::config::StatusPart;
/// Insert relative to visible centres in reading order. Hidden items keep
/// their place when the item is dropped back between its original neighbours.
pub fn insert(original: &[StatusPart], centres: &[(StatusPart, f32)], part: StatusPart, x: f32, mirrored: bool) -> Vec<StatusPart> {
    let mut out = original.to_vec();
    let before = |mid: f32| if mirrored { mid > x } else { mid < x };
    let mut others = centres.iter().filter(|(p, _)| *p != part);
    let Some(first) = others.next() else { return out };
    let mut anchor = first.0;
    let mut behind = before(first.1);
    for &(p, mid) in others {
        if before(mid) {
            anchor = p;
            behind = true;
        }
    }
    // Leaving it between its original visible neighbours must also preserve
    // the positions of temporarily hidden items, e.g. a disconnected battery.
    if let Some(current) = centres.iter().position(|p| p.0 == part) {
        if current == centres.iter().filter(|(p, v)| *p != part && before(*v)).count() {
            return out;
        }
    }
    out.retain(|p| *p != part);
    let Some(k) = out.iter().position(|p| *p == anchor) else { return original.to_vec() };
    out.insert(k + usize::from(behind), part);
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spacing_all_ordered_pairs_preserve_exteriors_and_hit_areas() {
        let mut offsets = [0; Island::ALL.len()];
        for &a in Island::ALL {
            for &b in Island::ALL {
                if a == b {
                    continue;
                }
                let mut items = [Item { kind: a, w: 66.0, near: false }, Item { kind: b, w: 51.0, near: true }];
                let mut metrics = [Bounds::default(); Island::ALL.len()];
                metrics[a as usize] = Bounds { natural: 66.0, front: 12.0, back: 21.0 };
                metrics[b as usize] = Bounds { natural: 51.0, front: 15.0, back: 9.0 };
                share_edges(&mut items, &metrics, &mut offsets, None);
                assert_eq!(offsets[a as usize], 0);
                assert_eq!(offsets[b as usize], 7);
                assert_eq!((items[0].w, items[1].w), (53.0, 44.0));
                share_edges(&mut items, &metrics, &mut offsets, Some(b));
                assert_eq!((items[0].w, items[1].w), (66.0, 51.0));
                items[1].near = false;
                share_edges(&mut items, &metrics, &mut offsets, None);
                assert_eq!((items[0].w, items[1].w), (66.0, 51.0));
                assert!(offsets.iter().all(|&x| x == 0));
            }
        }
    }
    #[test]
    fn steady_width_expiry_capture_and_room() {
        use Island::*;
        let mut memory = Widths::default();
        let now = Instant::now();
        let measure = |memory: &mut Widths, w, ms, spare, next| {
            let mut items = [Item { kind: Network, w, near: false }, Item { kind: next, w: 76.0, near: true }];
            memory.keep(&mut items, spare, now + Duration::from_millis(ms));
            items[0].w
        };
        assert_eq!(measure(&mut memory, 73., 0, 100., Memory), 73.);
        assert_eq!(measure(&mut memory, 85., 1, 100., Memory), 85.);
        assert_eq!(measure(&mut memory, 73., 2, 100., Memory), 85.);
        assert_eq!(measure(&mut memory, 75., 2000, 100., Memory), 85.);
        assert_eq!(memory.deadline(), Some(now + Duration::from_millis(2502)));
        memory.held = true;
        assert_eq!(measure(&mut memory, 73., 3500, 100., Memory), 85.);
        memory.held = false;
        assert_eq!(measure(&mut memory, 73., 3501, 100., Memory), 73.);
        assert!(memory.deadline().is_none());
        assert_eq!(measure(&mut memory, 85., 4000, 100., Memory), 85.);
        assert_eq!(measure(&mut memory, 73., 4100, 10., Memory), 73.);
        assert_eq!(measure(&mut memory, 85., 4200, 100., Memory), 85.);
        assert_eq!(measure(&mut memory, 73., 4300, 100., Cpu), 73.);
    }
    #[test]
    fn status_order_preserves_hidden_and_rejects_duplicates() {
        use crate::config::Config;
        let c = Config::parse("[status]\norder=['sound','sound','clock','future']");
        assert_eq!(c.status.order.len(), 8);
        assert_eq!(c.status.order[0], StatusPart::Sound);
        assert_eq!(c.status.order[1], StatusPart::Clock);
        assert_eq!(Config::parse("[status]\nseconds=true").status.order, StatusPart::ALL);
        let go = |x| insert(&StatusPart::ALL, &[(StatusPart::Connection, 5.), (StatusPart::Sound, 25.), (StatusPart::Clock, 70.)], StatusPart::Sound, x, false);
        assert_eq!(go(23.), StatusPart::ALL);
        assert_eq!(go(83.).last(), Some(&StatusPart::Sound));
        assert_eq!(go(1.)[4], StatusPart::Sound);
    }
}
