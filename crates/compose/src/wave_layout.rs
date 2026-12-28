//! Pixel geometry shared by the playing bars and paused dots.
pub(crate) fn bars<const N: usize>(width: f32) -> (f32, [f32; N]) {
    let cell = width / N as f32;
    let diameter = (cell * 0.62).round().max(2.0);
    // Round the pitch once. Independently rounding each bar gives one gap an extra pixel.
    let pitch = cell.round();
    let start = ((width - diameter - (N - 1) as f32 * pitch) * 0.5).round();
    (diameter, std::array::from_fn(|i| start + i as f32 * pitch))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn five_bars_have_four_equal_gaps() {
        assert_eq!(bars::<5>(26.0), (3.0, [2.0, 7.0, 12.0, 17.0, 22.0]));
        for width in 20..=104 {
            let (d, x) = bars::<5>(width as f32);
            let gap = x[1] - x[0] - d;
            assert!(gap >= 1.0);
            assert!(x.windows(2).all(|p| p[1] - p[0] - d == gap));
            let right = width as f32 - x[4] - d;
            assert!(x[0] >= 0.0 && right >= 0.0 && (x[0] - right).abs() <= 1.0);
        }
    }
}
