//! Square Start tiles fitted to a fixed content width.
use crate::config::Bar;

#[derive(Clone, Copy, Debug)]
pub struct StartGrid {
    pub columns: usize,
    pub side: f32,
    pub gap: f32,
}

impl StartGrid {
    /// Scale selects the preferred tile size. Fit whole columns into the available
    /// width, keeping the first and last column on the same outer edges.
    pub fn new(width: f32, scale: f32, gap: f32) -> Self {
        let width = if width.is_finite() { width.max(0.0) } else { 0.0 };
        let scale = if scale.is_finite() { scale.clamp(Bar::TILE_SCALE_MIN, Bar::TILE_SCALE_MAX) } else { 80.0 };
        let gap = if gap.is_finite() { gap.clamp(0.0, Bar::TILE_GAP_MAX) } else { 6.0 };
        let mut columns = (width / scale).floor().clamp(1.0, 12.0) as usize;
        // Avoid squeezing tiles too far on narrow panels with large gaps.
        while columns > 1 && (width - gap * (columns - 1) as f32) / (columns as f32) < 40.0 {
            columns -= 1;
        }
        let side = (width - gap * (columns - 1) as f32) / columns as f32;
        Self { columns, side, gap }
    }

    pub fn height(self, rows: usize) -> f32 {
        self.side * rows as f32 + self.gap * rows.saturating_sub(1) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_rows_keep_both_edges_at_every_gap() {
        for width in [90.0, 280.0, 524.0, 870.0] {
            for scale in [60.0, 80.0, 100.0, 140.0] {
                for gap in [0.0, 6.0, 24.0] {
                    let grid = StartGrid::new(width, scale, gap);
                    let extent = grid.side * grid.columns as f32 + grid.gap * (grid.columns - 1) as f32;
                    assert!((extent - width).abs() < 0.001);
                    assert!((grid.height(3) - (3.0 * grid.side + 2.0 * gap)).abs() < 0.001);
                    assert_eq!(grid.height(0), 0.0);
                }
            }
        }
    }

    #[test]
    fn scale_changes_density_and_invalid_values_are_safe() {
        assert!(StartGrid::new(524.0, 60.0, 6.0).columns > StartGrid::new(524.0, 140.0, 6.0).columns);
        assert_eq!(StartGrid::new(f32::NAN, f32::NAN, f32::INFINITY).side, 0.0);
        assert_eq!(StartGrid::new(100.0, 60.0, 24.0).columns, 1);
    }
}
