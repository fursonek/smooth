//! Group adjacent Windows-snapped frames. Windows supplies the placement, not a group ID.
use crate::Rect;

const GAP: f32 = 12.0;

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= GAP
}

// Project onto one axis so a vertical and a horizontal divider follow the same rules.
fn axes(r: Rect, vertical: bool) -> Rect {
    if vertical {
        r
    } else {
        crate::rect(r.y, r.x, r.h, r.w)
    }
}

fn aligned(a: Rect, b: Rect) -> bool {
    near(a.y, b.y) && near(a.bottom(), b.bottom())
}

fn touches(a: Rect, b: Rect, vertical: bool, screen: isize, frames: &[(isize, Rect)]) -> bool {
    let (a, b) = (axes(a, vertical), axes(b, vertical));
    if !near(a.right().min(b.right()), a.x.max(b.x)) || a.bottom().min(b.bottom()) - a.y.max(b.y) <= 32.0 {
        return false;
    }
    // A half can sit next to two quarters. Prefer exact peers on both sides if they
    // exist, so two overlapping layouts don't merge just because their dividers meet.
    let has_peer = |from: Rect, to: Rect| {
        frames.iter().filter(|(id, _)| *id == screen).any(|(_, r)| {
            let peer = axes(*r, vertical);
            aligned(from, peer) && if from.x < to.x { near(from.right(), peer.x) } else { near(from.x, peer.right()) }
        })
    };
    aligned(a, b) || !has_peer(a, b) || !has_peer(b, a)
}

/// Indices into the supplied (monitor, physical frame) list, in window order.
pub fn groups(frames: &[(isize, Rect)]) -> Vec<Vec<usize>> {
    let mut remaining: Vec<_> = (0..frames.len()).collect();
    let mut groups = Vec::new();
    while !remaining.is_empty() {
        let mut group = vec![remaining.remove(0)];
        while let Some(i) = remaining.iter().position(|&i| {
            let (screen, r) = frames[i];
            if screen != frames[group[0]].0 {
                return false;
            }
            let mut adjacent = false;
            for &j in &group {
                let other = frames[j].1;
                let x = r.right().min(other.right()) - r.x.max(other.x);
                let y = r.bottom().min(other.bottom()) - r.y.max(other.y);
                if x > GAP && y > GAP {
                    return false;
                }
                adjacent |= touches(r, other, true, screen, frames) || touches(r, other, false, screen, frames);
            }
            adjacent
        }) {
            group.push(remaining.remove(i));
        }
        if group.len() > 1 {
            groups.push(group);
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect;
    #[test]
    fn only_shared_edges_on_one_monitor_make_a_group() {
        let a = rect(-1200.0, 0.0, 600.0, 360.0);
        let b = rect(-600.0, 0.0, 600.0, 360.0);
        let c = rect(-600.0, 366.0, 600.0, 360.0);
        assert!(groups(&[(1, a), (1, c), (2, b)]).is_empty());
        assert_eq!(groups(&[(1, a), (1, b), (1, c)]), [vec![0, 1, 2]]);
        assert!(groups(&[(1, a), (1, a)]).is_empty());
    }

    #[test]
    fn halves_prefer_each_other_over_overlapping_quarters() {
        let mut frames = [
            (1, rect(0.0, 0.0, 1920.0, 2073.0)),
            (1, rect(1920.0, 0.0, 1920.0, 1037.0)),
            (1, rect(1920.0, 1037.0, 1920.0, 1036.0)),
            (1, rect(0.0, 0.0, 1920.0, 1037.0)),
            (1, rect(0.0, 1037.0, 1920.0, 1036.0)),
            (1, rect(1920.0, 0.0, 1920.0, 2073.0)),
        ];
        for _ in 0..frames.len() {
            let groups = groups(&frames);
            assert_eq!(groups.len(), 2);
            assert!(groups.iter().any(|g| g.len() == 2 && g.iter().all(|&i| frames[i].1.h == 2073.0)));
            frames.rotate_left(1);
        }
    }
}
