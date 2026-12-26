//! A picture so soft that only its colours are left. Small, as nothing in it needs more.

const SIDE: usize = 32;

/// From premultiplied BGRA to the same, at most 32 pixels wide and high.
pub fn soft(bgra: &[u8], w: usize, h: usize) -> (usize, usize, Vec<u8>) {
    let most = w.max(h).max(1);
    let small = |n: usize| if most > SIDE { (n * SIDE / most).max(1) } else { n };
    let (sw, sh) = (small(w), small(h));
    let mut px = vec![[0f32; 4]; sw * sh];
    for (i, p) in px.iter_mut().enumerate() {
        // The average of what this pixel stands for.
        let (x, y) = (i % sw, i / sw);
        let (xs, ys) = (x * w / sw..((x + 1) * w).div_ceil(sw), y * h / sh..((y + 1) * h).div_ceil(sh));
        let n = (xs.len() * ys.len()) as f32;
        for at in ys.flat_map(|y| xs.clone().map(move |x| (y * w + x) * 4)) {
            (0..4).for_each(|k| p[k] += bgra[at + k] as f32 / n);
        }
    }
    let reach = (sw.min(sh) / 10).max(1) as isize;
    for (step, long, lines) in [(1, sw, sh), (sw, sh, sw), (1, sw, sh), (sw, sh, sw)] {
        let across = if step == 1 { sw } else { 1 };
        for l in 0..lines {
            let line: Vec<[f32; 4]> = (0..long).map(|i| px[l * across + i * step]).collect();
            for i in 0..long {
                let near = (-reach..=reach).map(|d| line[(i as isize + d).clamp(0, long as isize - 1) as usize]);
                let sum = near.fold([0f32; 4], |a, b| std::array::from_fn(|k| a[k] + b[k]));
                px[l * across + i * step] = sum.map(|v| v / (2 * reach + 1) as f32);
            }
        }
    }
    (sw, sh, px.iter().flatten().map(|v| v.round() as u8).collect())
}

#[cfg(test)]
mod tests {
    use super::soft;
    #[test]
    fn colours_stay_and_edges_go() {
        let plain = [10u8, 20, 30, 255].repeat(100 * 50);
        let (w, h, b) = soft(&plain, 100, 50);
        assert_eq!((w, h), (32, 16));
        assert!(b.as_chunks::<4>().0.iter().all(|p| *p == [10, 20, 30, 255]));
        // Black next to white: grey in between, and nothing jumps.
        let half: Vec<u8> = (0..64 * 64).flat_map(|i| if i % 64 < 32 { [0, 0, 0, 255] } else { [255; 4] }).collect();
        let (w, _, b) = soft(&half, 64, 64);
        let row: Vec<i32> = (0..w).map(|x| b[(5 * w + x) * 4] as i32).collect();
        assert!(row[0] < 5 && row[w - 1] > 250 && row.windows(2).all(|p| p[1] >= p[0] && p[1] - p[0] < 70), "{row:?}");
        assert_eq!(soft(&[1, 2, 3, 4], 1, 1), (1, 1, vec![1, 2, 3, 4]));
    }
}
