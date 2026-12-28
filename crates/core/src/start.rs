//! The order of the app icons in Start.
//!
//! `chosen` is what the user arranged with the mouse, by app id. Apps pinned since then stand
//! after it, in the order they were pinned; those no longer pinned are left out.

/// What Start shows, in order: first the apps of `pins` that the user placed, then any others
/// in their usual order. Ids that are no longer pinned are ignored, so a removed app leaves no
/// trace, and a spelling kept twice counts once.
pub fn arrange(chosen: &[String], pins: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for id in chosen {
        if pins.contains(id) && !out.contains(id) {
            out.push(id.clone());
        }
    }
    for p in pins {
        if !out.contains(p) {
            out.push(p.clone());
        }
    }
    out
}

/// Forget ids that are no longer pinned, keeping the place of the rest.
pub fn forget(chosen: &mut Vec<String>, gone: &[String]) {
    chosen.retain(|id| !gone.contains(id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{grid_drop, move_item};
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    /// The centres of a three-column grid of slots, in reading order, each 92 units square.
    fn grid(n: usize) -> Vec<(f32, f32)> {
        (0..n).map(|i| (46.0 + 92.0 * (i % 3) as f32, 46.0 + 92.0 * (i / 3) as f32)).collect()
    }

    #[test]
    fn a_new_pin_goes_after_the_ones_the_user_put() {
        // Chosen: c, a. The rest follows as it was pinned.
        assert_eq!(arrange(&s(&["c", "a"]), &s(&["a", "b", "c"])), s(&["c", "a", "b"]));
        // Something added since goes last and leaves the arrangement alone.
        assert_eq!(arrange(&s(&["c", "a"]), &s(&["a", "b", "c", "d"])), s(&["c", "a", "b", "d"]));
        // A chosen id that is not pinned (an app gone) is left out.
        assert_eq!(arrange(&s(&["c", "old", "a"]), &s(&["a", "b", "c"])), s(&["c", "a", "b"]));
        // Without an arrangement nothing changes.
        assert_eq!(arrange(&[], &s(&["a", "b"])), s(&["a", "b"]));
        assert_eq!(arrange(&s(&["a", "a"]), &s(&["a"])), s(&["a"]));
        assert!(arrange(&s(&["a"]), &[]).is_empty());
    }

    #[test]
    fn the_order_is_there_again_after_a_restart() {
        use crate::config::Config;
        let mut c = Config::default();
        c.bar.start_pins = Some(s(&["a", "b", "c", "d"]));
        c.bar.start_order = s(&["c", "a"]);
        let text = toml::to_string_pretty(&c).unwrap();
        // What the settings file holds after Smooth was closed and started again.
        let back = Config::parse(&text);
        let pins = back.bar.start_pins.clone().unwrap();
        assert_eq!(arrange(&back.bar.start_order, &pins), s(&["c", "a", "b", "d"]));
        assert_eq!(arrange(&back.bar.start_order, &pins), arrange(&c.bar.start_order, &pins));
        // A file that is not settings at all falls back to no arrangement and no pins.
        let broken = Config::parse("[bar\nstart_order = ");
        assert!(broken.bar.start_order.is_empty() && broken.bar.start_pins.is_none());
    }

    #[test]
    fn a_removed_app_leaves_no_reference() {
        let mut chosen = s(&["c", "b", "a"]);
        forget(&mut chosen, &s(&["b"]));
        assert_eq!(arrange(&chosen, &s(&["a", "c"])), s(&["c", "a"]));
        assert!(!arrange(&chosen, &s(&["a", "c"])).iter().any(|id| id == "b"));
    }

    #[test]
    fn a_dragged_icon_takes_the_slot_under_the_pointer() {
        // One row: a goes over b.
        let spots = grid(6);
        let mut order = s(&["a", "b", "c", "d", "e", "f"]);
        let to = grid_drop(&spots, 0, (spots[1].0, spots[1].1)).unwrap();
        assert_eq!(to, 1);
        move_item(&mut order, 0, to);
        assert_eq!(order, s(&["b", "a", "c", "d", "e", "f"]));

        // Across rows: b (index 1, top row) goes to e (index 4, second row).
        let mut order = s(&["a", "b", "c", "d", "e", "f"]);
        let to = grid_drop(&spots, 1, (spots[4].0, spots[4].1)).unwrap();
        assert_eq!(to, 4);
        move_item(&mut order, 1, to);
        assert_eq!(order, s(&["a", "c", "d", "e", "b", "f"]));

        // First to last and back.
        let mut order = s(&["a", "b", "c", "d", "e", "f"]);
        let to = grid_drop(&spots, 0, (spots[5].0, spots[5].1)).unwrap();
        assert_eq!(to, 5);
        move_item(&mut order, 0, to);
        assert_eq!(order, s(&["b", "c", "d", "e", "f", "a"]));
        let to = grid_drop(&spots, 5, (spots[0].0, spots[0].1)).unwrap();
        assert_eq!(to, 0);
        move_item(&mut order, 5, to);
        assert_eq!(order, s(&["a", "b", "c", "d", "e", "f"]));
    }

    #[test]
    fn the_pointer_in_a_gap_or_outside_moves_nothing() {
        let spots = grid(6);
        // A wide place outside the grid: no slot is meant.
        assert_eq!(grid_drop(&spots, 0, (900.0, 900.0)), None);
        assert_eq!(grid_drop(&spots, 3, (46.0, 400.0)), None);
        // Between two slots but near one: that one is taken.
        assert_eq!(grid_drop(&spots, 0, (spots[1].0 - 20.0, spots[1].1)), Some(1));
        // Over itself: it stays.
        assert_eq!(grid_drop(&spots, 2, (spots[2].0, spots[2].1)), Some(2));
        // An empty grid or a single slot cannot move.
        assert_eq!(grid_drop(&[], 0, (0.0, 0.0)), None);
        assert_eq!(grid_drop(&grid(1), 0, (46.0, 46.0)), Some(0));
    }

    #[test]
    fn many_quick_moves_end_where_the_pointer_left_them() {
        let spots = grid(10);
        let mut order = s(&["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]);
        // Drag a to h, then what is at 0 again to c, then what is at 4 to the end.
        for to in [7usize, 2, 9] {
            let from = 0;
            if let Some(t) = grid_drop(&spots, from, (spots[to].0, spots[to].1)) {
                move_item(&mut order, from, t);
            }
        }
        // The same result from the pure steps: a→7, then b→2, then c→9.
        let mut want = s(&["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]);
        move_item(&mut want, 0, 7);
        move_item(&mut want, 0, 2);
        move_item(&mut want, 0, 9);
        assert_eq!(order, want);
        assert_eq!(order.len(), 10);
    }
}
