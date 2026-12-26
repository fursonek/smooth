//! Scrolling a list that is taller than its window: where the offset may sit,
//! and which row a point in the window is over. One set of numbers for the
//! painting and for the hit test, so the two cannot disagree.

/// How far a list of `total` in a window of `viewport` can scroll at all.
pub fn max_scroll(total: f32, viewport: f32) -> f32 {
    if total.is_finite() && viewport.is_finite() {
        (total - viewport).max(0.0)
    } else {
        0.0
    }
}

/// `scroll`, brought inside `0..=max_scroll(total, viewport)`.
pub fn clamp_scroll(scroll: f32, total: f32, viewport: f32) -> f32 {
    if scroll.is_finite() {
        scroll.clamp(0.0, max_scroll(total, viewport))
    } else {
        0.0
    }
}

/// The row at `y` inside the window, `scroll` into the list: the list starts
/// `pad` down, rows are `row` high, and one `gap_after_first` band (a
/// separator) sits between the first row and the rest. `None` over the
/// padding, the separator, or past the last of `count` rows.
pub fn row_at(y: f32, scroll: f32, pad: f32, row: f32, gap_after_first: f32, count: usize) -> Option<usize> {
    if count == 0 || !row.is_finite() || row <= 0.0 || !y.is_finite() || !scroll.is_finite() {
        return None;
    }
    let rel = y + scroll - pad;
    if rel < 0.0 {
        return None;
    }
    if rel < row {
        return Some(0);
    }
    let rest = rel - row - gap_after_first;
    if rest < 0.0 {
        return None;
    }
    let index = 1 + (rest / row) as usize;
    (index < count).then_some(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offset_stays_between_the_top_and_the_last_page() {
        assert_eq!(clamp_scroll(-40.0, 1000.0, 300.0), 0.0);
        assert_eq!(clamp_scroll(250.0, 1000.0, 300.0), 250.0);
        assert_eq!(clamp_scroll(700.0, 1000.0, 300.0), 700.0);
        assert_eq!(clamp_scroll(900.0, 1000.0, 300.0), 700.0);
    }

    #[test]
    fn a_list_that_fits_does_not_scroll() {
        assert_eq!(max_scroll(300.0, 300.0), 0.0);
        assert_eq!(max_scroll(200.0, 300.0), 0.0);
        assert_eq!(clamp_scroll(120.0, 200.0, 300.0), 0.0);
        assert_eq!(clamp_scroll(f32::NAN, 1000.0, 300.0), 0.0);
        assert_eq!(clamp_scroll(120.0, f32::NAN, 300.0), 0.0);
    }

    #[test]
    fn the_row_under_a_point_follows_the_scroll_offset() {
        // Pad 7, rows of 34, a separator band of 9 after the first row.
        let at = |y: f32, scroll: f32| row_at(y, scroll, 7.0, 34.0, 9.0, 5);
        assert_eq!(at(0.0, 0.0), None);
        assert_eq!(at(7.0, 0.0), Some(0));
        assert_eq!(at(40.0, 0.0), Some(0));
        assert_eq!(at(41.0, 0.0), None); // the separator band
        assert_eq!(at(49.0, 0.0), None);
        assert_eq!(at(50.0, 0.0), Some(1));
        assert_eq!(at(83.0, 0.0), Some(1));
        assert_eq!(at(84.0, 0.0), Some(2));
        // The same screen point, scrolled: a later row is under it.
        assert_eq!(at(7.0, 43.0), Some(1));
        assert_eq!(at(50.0, 34.0), Some(2));
        // Mid-glide, with a fractional offset between rows.
        assert_eq!(at(7.0, 17.0), Some(0));
        assert_eq!(at(30.0, 17.0), None);
        assert_eq!(at(33.0, 17.0), Some(1));
        assert_eq!(at(7.0, -3.0), None);
        assert_eq!(at(7.0, 9_999.0), None);
        assert_eq!(row_at(20.0, 0.0, 7.0, 34.0, 9.0, 0), None);
    }

    #[test]
    fn the_last_row_ends_the_list() {
        let at = |y: f32| row_at(y, 0.0, 7.0, 34.0, 0.0, 3);
        assert_eq!(at(7.0 + 3.0 * 34.0 - 1.0), Some(2));
        assert_eq!(at(7.0 + 3.0 * 34.0), None);
    }
}
