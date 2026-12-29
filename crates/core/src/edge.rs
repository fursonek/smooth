//! Reduce a narrow sample of the window's edge to one opaque colour per tile.

/// First reject lettering and borders inside each tile. Then remove isolated
/// tiles and small button groups that cover the full height of the sample.
/// Pixels are top-down BGRA. For an upright bar the long axis runs down the bitmap.
pub fn palette(pixels: &[[u8; 4]], width: usize, upright: bool) -> Vec<u8> {
    if width == 0 || pixels.is_empty() || !pixels.len().is_multiple_of(width) {
        return Vec::new();
    }
    let count = width.div_ceil(16);
    let mut result = Vec::with_capacity(count * 4);
    let height = pixels.len() / width;
    let mut values = Vec::with_capacity(16 * height);
    for n in 0..count {
        let range = n * width / count..(n + 1) * width / count;
        for channel in 0..3 {
            values.clear();
            if upright {
                values.extend(pixels[range.start * height..range.end * height].iter().map(|c| c[channel]));
            } else {
                for line in pixels.chunks_exact(width) {
                    values.extend(line[range.clone()].iter().map(|c| c[channel]));
                }
            }
            let mid = values.len() / 2;
            result.push(*values.select_nth_unstable(mid).1);
        }
        result.push(255);
    }
    // Keep the entire neighbourhood at both ends. Repeating an edge pixel
    // here would let Explorer's view buttons or a scrollbar win the median.
    // Scale with the captured strip, which follows the monitor's DPI.
    let radius = (height * 6).div_ceil(16).clamp(5, 12).min(count / 6);
    if radius == 0 {
        return result;
    }
    let span = 2 * radius + 1;
    let samples = result.as_chunks::<4>().0;
    let mut clean = result.clone();
    for (i, tile) in clean.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let left = i.saturating_sub(radius).min(count - span);
        let window = &samples[left..left + span];
        for channel in 0..3 {
            values.clear();
            values.extend(window.iter().map(|p| p[channel]));
            tile[channel] = *values.select_nth_unstable(radius).1;
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_and_edges_do_not_turn_into_stripes() {
        let mut pixels = vec![[26, 23, 17, 0]; 64 * 12];
        for row in pixels.as_chunks_mut::<64>().0 {
            row[0..16].fill([55, 52, 44, 0]);
            row[3..6].fill([255; 4]);
            row[31..34].fill([255; 4]);
            row[62..].fill([0; 4]);
        }
        assert_eq!(palette(&pixels, 64, false), [55, 52, 44, 255, 26, 23, 17, 255, 26, 23, 17, 255, 26, 23, 17, 255]);
        assert_eq!(palette(&[[9; 4]; 257], 257, false).len(), 17 * 4);
    }

    #[test]
    fn preserve_wide_panes_but_not_status_buttons_on_either_axis() {
        let mut across = vec![[12, 23, 45, 0]; 640 * 15];
        for row in across.as_chunks_mut::<640>().0 {
            row[256..].fill([170, 171, 172, 0]);
            row[590..].fill([255; 4]);
            row[..32].fill([0; 4]);
        }
        let down: Vec<_> = (0..640 * 15).map(|i| across[i % 15 * 640 + i / 15]).collect();
        let row = palette(&across, 640, false);
        assert_eq!(row, palette(&down, 640, true));
        assert_eq!(row[..16 * 4], [12, 23, 45, 255].repeat(16));
        assert_eq!(row[16 * 4..], [170, 171, 172, 255].repeat(24));
    }

    #[test]
    fn incomplete_strips_cannot_produce_a_colour() {
        assert_eq!(palette(&[[9; 4]], 1, true), [9, 9, 9, 255]);
        assert!(palette(&[], 1, false).is_empty());
        assert!(palette(&[[9; 4]], 0, true).is_empty());
        assert!(palette(&[[9; 4]; 11], 4, false).is_empty());
    }
}
