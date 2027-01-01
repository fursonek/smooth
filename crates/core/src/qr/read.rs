//! Finds a QR code in a picture of the screen and reads it. The code may have any size, colours and angle, and damage its
//! error correction can make good, but it has to lie flat: a photo taken from the side is for a camera to read.
use super::{masked, squares, times, Sheet};

/// Codewords for error correction in each block and the number of blocks, by level (L, M, Q, H) and version.
#[rustfmt::skip]
const CHECKS: [[usize; 40]; 4] = [
    [7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28],
    [13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
];
#[rustfmt::skip]
const BLOCKS: [[usize; 40]; 4] = [
    [1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25],
    [1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49],
    [1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68],
    [1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81],
];

/// Does it hold the key for codes to sign in with, or the password of a network? Such things are not kept or shown.
pub fn is_secret(text: &str) -> bool {
    let starts = |s: &str| text.get(..s.len()).is_some_and(|t| t.eq_ignore_ascii_case(s));
    starts("otpauth") || starts("wifi:")
}

/// A picture in black and white.
struct Page {
    w: usize,
    h: usize,
    dark: Vec<bool>,
}
impl Page {
    fn at(&self, x: f32, y: f32) -> Option<bool> {
        (x >= 0.0 && y >= 0.0 && x < self.w as f32 && y < self.h as f32).then(|| self.dark[y as usize * self.w + x as usize])
    }
}

/// What the first code says that can be read. `light` has a byte for each pixel, row by row, 255 for white.
pub fn read(w: usize, h: usize, light: &[u8]) -> Option<String> {
    if w < 21 || h < 21 || light.len() != w * h {
        return None;
    }
    pages(w, h, light).find_map(|mut dark| {
        for _ in 0..2 {
            let page = Page { w, h, dark };
            if let Some(t) = find(&page) {
                return Some(t);
            }
            // Dark themes turn codes around.
            dark = page.dark;
            dark.iter_mut().for_each(|d| *d = !*d);
        }
        None
    })
}
/// What counts as dark: what is darker than the middle, and if that leads nowhere, than what is around it.
fn pages(w: usize, h: usize, light: &[u8]) -> impl Iterator<Item = Vec<bool>> + '_ {
    let plain = std::iter::once_with(|| light.iter().map(|l| *l < 128).collect());
    plain.chain([8, 32].into_iter().map(move |part| around(w, h, light, (w.min(h) / part).max(8))))
}
fn around(w: usize, h: usize, light: &[u8], r: usize) -> Vec<bool> {
    // Sums of everything above and to the left, so that the one of any square is found in four steps.
    let n = w + 1;
    let mut sums = vec![0u64; n * (h + 1)];
    for y in 0..h {
        let mut row = 0;
        for x in 0..w {
            row += light[y * w + x] as u64;
            sums[(y + 1) * n + x + 1] = sums[y * n + x + 1] + row;
        }
    }
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let (a, b) = (y.saturating_sub(r), (y + r + 1).min(h));
        for x in 0..w {
            let (l, m) = (x.saturating_sub(r), (x + r + 1).min(w));
            let sum = sums[b * n + m] + sums[a * n + l] - sums[a * n + m] - sums[b * n + l];
            out.push((light[y * w + x] as u64) * (((b - a) * (m - l)) as u64) < sum);
        }
    }
    out
}

/// A mark like those in three corners of a code: its middle, the size of one square, and in how many rows it was seen.
#[derive(Clone, Copy, Debug)]
struct Corner {
    x: f32,
    y: f32,
    square: f32,
    seen: u32,
}

/// Is this dark, light, dark, light, dark as 1:1:3:1:1? Then how large one is.
fn is_mark(runs: &[usize; 5]) -> Option<f32> {
    let one = runs.iter().sum::<usize>() as f32 / 7.0;
    let fits = |n: usize, k: f32| (n as f32 - one * k).abs() < one * k * 0.5 + 0.5;
    (one >= 1.0 && [1.0, 1.0, 3.0, 1.0, 1.0].iter().zip(runs).all(|(k, n)| fits(*n, *k))).then_some(one)
}
/// The mark along a line through `x`, `y`: where its middle is, and the size of a square.
fn across(p: &Page, (x, y): (usize, usize), down: bool, most: usize) -> Option<(f32, f32)> {
    let (at, n) = if down { (y, p.h) } else { (x, p.w) };
    let dark = |i: usize| if down { p.dark[i * p.w + x] } else { p.dark[y * p.w + i] };
    if !dark(at) {
        return None;
    }
    let mut runs = [0; 5];
    let mut i = at;
    for (k, want) in [(2, true), (1, false), (0, true)] {
        while i > 0 && dark(i - 1) == want && runs[k] <= most {
            (i, runs[k]) = (i - 1, runs[k] + 1);
        }
    }
    let from = i;
    let mut i = at;
    for (k, want) in [(2, true), (3, false), (4, true)] {
        while i < n && dark(i) == want && runs[k] <= most {
            (i, runs[k]) = (i + 1, runs[k] + 1);
        }
    }
    let one = is_mark(&runs)?;
    Some((from as f32 + runs[0] as f32 + runs[1] as f32 + runs[2] as f32 / 2.0, one))
}
fn corners(p: &Page) -> Vec<Corner> {
    let mut all: Vec<Corner> = vec![];
    for y in 0..p.h {
        let row = &p.dark[y * p.w..(y + 1) * p.w];
        let (mut x, mut runs) = (0, [0usize; 5]);
        for run in row.chunk_by(|a, b| a == b) {
            x += run.len();
            runs.rotate_left(1);
            runs[4] = run.len();
            if !run[0] || runs[0] == 0 || is_mark(&runs).is_none() {
                continue;
            }
            let middle = x - runs[4] - runs[3] - runs[2].div_ceil(2);
            let most = runs[2] * 2;
            let Some((cy, down)) = across(p, (middle, y), true, most) else { continue };
            let Some((cx, along)) = across(p, (middle, cy as usize), false, most) else { continue };
            if down.max(along) > down.min(along) * 1.5 {
                continue;
            }
            let one = (down + along) / 2.0;
            match all.iter_mut().find(|c| (c.x - cx).abs() < one * 2.0 && (c.y - cy).abs() < one * 2.0) {
                Some(c) => {
                    let n = c.seen as f32;
                    (c.x, c.y, c.square) = ((c.x * n + cx) / (n + 1.0), (c.y * n + cy) / (n + 1.0), (c.square * n + one) / (n + 1.0));
                    c.seen += 1;
                }
                None => all.push(Corner { x: cx, y: cy, square: one, seen: 1 }),
            }
        }
    }
    // A real one is seen in every row of its middle. A page full of text has a lot of others.
    all.retain(|c| c.seen as f32 >= c.square);
    all.sort_by_key(|c| std::cmp::Reverse(c.seen));
    all.truncate(24);
    all
}

fn find(p: &Page) -> Option<String> {
    let all = corners(p);
    let far = |a: &Corner, b: &Corner| (a.x - b.x).hypot(a.y - b.y);
    for (i, a) in all.iter().enumerate() {
        for (k, b) in all.iter().enumerate().skip(i + 1) {
            for c in &all[k + 1..] {
                let most = a.square.max(b.square).max(c.square);
                if most > a.square.min(b.square).min(c.square) * 1.6 {
                    continue;
                }
                // The corner with the right angle lies across from the longest side.
                let (ab, bc, ca) = (far(a, b), far(b, c), far(c, a));
                let (top, mut right, mut below) = if bc >= ab && bc >= ca {
                    (a, b, c)
                } else if ca >= ab {
                    (b, c, a)
                } else {
                    (c, a, b)
                };
                let turn = |r: &Corner, d: &Corner| (r.x - top.x) * (d.y - top.y) - (r.y - top.y) * (d.x - top.x);
                if turn(right, below) < 0.0 {
                    std::mem::swap(&mut right, &mut below);
                }
                let (r, d) = (far(top, right), far(top, below));
                // As long as each other, and at a right angle.
                if r.max(d) > r.min(d) * 1.15 || turn(right, below) < r * d * 0.95 {
                    continue;
                }
                if let Some(t) = at(p, top, right, below) {
                    return Some(t);
                }
            }
        }
    }
    None
}
/// Read the code that has these three corners. How many squares lie between them tells the dotted line.
fn at(p: &Page, top: &Corner, right: &Corner, below: &Corner) -> Option<String> {
    let side = (right.x - top.x).hypot(right.y - top.y);
    // A line across a turned square is longer than its side, by no more than this.
    let least = side / top.square.max(right.square).max(below.square) + 7.0;
    let likely = |n: f32| ((n - 17.0) / 4.0).clamp(1.0, 40.0);
    let (from, to) = (likely(least * 0.85).floor() as usize, likely(least * 1.5).ceil() as usize);
    let mut versions: Vec<(usize, usize)> = (from..=to)
        .filter_map(|v| {
            let n = v * 4 + 17;
            let see = Grid::new(p, n, top, right, below);
            let wrong = (8..n - 8).map(|i| (see.dark(i, 6) != Some(i % 2 == 0)) as usize + (see.dark(6, i) != Some(i % 2 == 0)) as usize).sum::<usize>();
            (wrong * 6 <= 2 * (n - 16)).then_some((wrong * 1000 / (n - 16), v))
        })
        .collect();
    versions.sort();
    versions.into_iter().find_map(|(_, v)| decoded(&Grid::new(p, v * 4 + 17, top, right, below), v))
}
struct Grid<'a> {
    page: &'a Page,
    from: (f32, f32),
    right: (f32, f32),
    down: (f32, f32),
}
impl Grid<'_> {
    fn new<'a>(page: &'a Page, n: usize, top: &Corner, right: &Corner, below: &Corner) -> Grid<'a> {
        let k = (n - 7) as f32;
        let (r, d) = (((right.x - top.x) / k, (right.y - top.y) / k), ((below.x - top.x) / k, (below.y - top.y) / k));
        Grid { page, from: (top.x - (r.0 + d.0) * 3.0, top.y - (r.1 + d.1) * 3.0), right: r, down: d }
    }
    /// What most of five points in that square are.
    fn dark(&self, x: usize, y: usize) -> Option<bool> {
        let mut n = 0;
        for (dx, dy) in [(0.0, 0.0), (0.2, 0.0), (-0.2, 0.0), (0.0, 0.2), (0.0, -0.2)] {
            let (x, y) = (x as f32 + dx, y as f32 + dy);
            n += self.page.at(self.from.0 + x * self.right.0 + y * self.down.0, self.from.1 + x * self.right.1 + y * self.down.1)? as u32;
        }
        Some(n >= 3)
    }
}

/// The level of error correction (L, M, Q, H) and the mask. It stands there twice, and up to three squares may be wrong.
fn format(g: &Grid, n: usize) -> Option<(usize, usize)> {
    let one = |at: &dyn Fn(usize) -> (usize, usize)| (0..15).try_fold(0usize, |b, i| Some(b | (g.dark(at(i).0, at(i).1)? as usize) << i));
    let near = one(&|i| match i {
        0..=5 => (8, i),
        6 => (8, 7),
        7 => (8, 8),
        8 => (7, 8),
        _ => (14 - i, 8),
    })?;
    let apart = one(&|i| if i < 8 { (n - 1 - i, 8) } else { (8, n - 15 + i) })?;
    let all = (0..32).map(|data: usize| {
        let rest = (0..10).fold(data, |r, _| (r << 1) ^ ((r >> 9) * 0x537));
        let bits = (data << 10 | rest) ^ 0x5412;
        ((near ^ bits).count_ones().min((apart ^ bits).count_ones()), data)
    });
    let (wrong, data) = all.min()?;
    (wrong <= 3).then_some(([1, 0, 3, 2][data >> 3], data & 7))
}

fn decoded(g: &Grid, version: usize) -> Option<String> {
    let n = version * 4 + 17;
    let (level, mask) = format(g, n)?;
    let frame = Sheet::new(version);
    let mut bits = Vec::with_capacity(squares(version));
    let pairs = (0..n).rev().step_by(2).map(|x| if x <= 6 { x - 1 } else { x });
    for (k, right) in pairs.take(n / 2).enumerate() {
        for i in 0..n {
            let y = if k % 2 == 0 { n - 1 - i } else { i };
            for x in [right, right - 1] {
                if !frame.fixed[y * n + x] {
                    bits.push(g.dark(x, y)? ^ masked(mask, x, y));
                }
            }
        }
    }
    let words: Vec<u8> = bits.as_chunks::<8>().0.iter().map(|c| c.iter().fold(0, |b, on| b << 1 | *on as u8)).collect();
    let (ec, blocks) = (CHECKS[level][version - 1], BLOCKS[level][version - 1]);
    let room = words.len() - ec * blocks;
    let (short, long) = (room / blocks, room % blocks);
    let mut data = Vec::with_capacity(room);
    for b in 0..blocks {
        let extra = b >= blocks - long;
        let mut block: Vec<u8> = (0..short).map(|i| words[i * blocks + b]).collect();
        block.extend(extra.then(|| words[short * blocks + b + long - blocks]));
        let own = block.len();
        block.extend((0..ec).map(|i| words[room + i * blocks + b]));
        mend(&mut block, ec)?;
        data.extend(&block[..own]);
    }
    said(&data, version)
}

fn power(mut a: u8, mut n: usize) -> u8 {
    let mut out = 1;
    while n > 0 {
        if n & 1 == 1 {
            out = times(out, a);
        }
        (a, n) = (times(a, a), n >> 1);
    }
    out
}
fn inverse(a: u8) -> u8 {
    power(a, 254)
}
/// Put right what was read wrongly, as far as the last `ec` words allow. `None` if that is too much.
fn mend(block: &mut [u8], ec: usize) -> Option<()> {
    let sums = |b: &[u8]| -> Vec<u8> { (0..ec).map(|i| b.iter().fold(0, |z, w| times(z, power(2, i)) ^ w)).collect() };
    let s = sums(block);
    if s.iter().all(|s| *s == 0) {
        return Some(());
    }
    // Berlekamp and Massey: the shortest rule that makes each sum out of those before it.
    let (mut rule, mut old) = (vec![1u8], vec![1u8]);
    let (mut len, mut since, mut last) = (0, 1, 1u8);
    for i in 0..ec {
        let d = (1..rule.len().min(i + 1)).fold(s[i], |d, k| d ^ times(rule[k], s[i - k]));
        if d == 0 {
            since += 1;
            continue;
        }
        let before = rule.clone();
        let k = times(d, inverse(last));
        rule.resize(rule.len().max(old.len() + since), 0);
        old.iter().enumerate().for_each(|(j, o)| rule[j + since] ^= times(k, *o));
        if 2 * len <= i {
            (len, old, last, since) = (i + 1 - len, before, d, 1);
        } else {
            since += 1;
        }
    }
    if len * 2 > ec {
        return None;
    }
    // By Forney: where the rule is nothing a word is wrong, and by how much.
    let value = |p: &[u8], x: u8| p.iter().rev().fold(0, |z, c| times(z, x) ^ c);
    let worth: Vec<u8> = (0..ec).map(|i| (0..=i).filter(|k| *k < rule.len()).fold(0, |z, k| z ^ times(rule[k], s[i - k]))).collect();
    let slope: Vec<u8> = (1..rule.len()).map(|i| if i % 2 == 1 { rule[i] } else { 0 }).collect();
    let n = block.len();
    let mut found = 0;
    for i in 0..n {
        let x = power(2, i);
        let back = inverse(x);
        if value(&rule, back) == 0 {
            let down = value(&slope, back);
            if down == 0 {
                return None;
            }
            block[n - 1 - i] ^= times(x, times(value(&worth, back), inverse(down)));
            found += 1;
        }
    }
    (found == len && sums(block).iter().all(|s| *s == 0)).then_some(())
}

/// The text in the data. Letters of Japanese in their own encoding, and codes that go on in another one, are not understood.
fn said(data: &[u8], version: usize) -> Option<String> {
    const SIGNS: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
    let mut at = 0;
    let mut take = |n: usize| {
        let v = (at..at + n).try_fold(0usize, |v, i| Some(v << 1 | (*data.get(i / 8)? as usize) >> (7 - i % 8) & 1));
        at += n;
        v
    };
    let wide = (version > 9) as usize + (version > 26) as usize;
    let mut out: Vec<u8> = vec![];
    loop {
        // The end may be cut off where there is no room for it.
        match take(4) {
            None | Some(0) => break,
            Some(1) => {
                let mut left = take([10, 12, 14][wide])?;
                while left > 0 {
                    let n = left.min(3);
                    let v = take([0, 4, 7, 10][n])?;
                    if v >= 10usize.pow(n as u32) {
                        return None;
                    }
                    out.extend(format!("{v:0n$}").bytes());
                    left -= n;
                }
            }
            Some(2) => {
                let n = take([9, 11, 13][wide])?;
                for _ in 0..n / 2 {
                    let v = take(11)?;
                    out.extend([*SIGNS.get(v / 45)?, SIGNS[v % 45]]);
                }
                if n % 2 == 1 {
                    out.push(*SIGNS.get(take(6)?)?);
                }
            }
            Some(4) => {
                for _ in 0..take([8, 16, 16][wide])? {
                    out.push(take(8)? as u8);
                }
            }
            // Names the encoding. It is nearly always UTF-8, and that can be seen from the bytes too.
            Some(7) => match take(8)? {
                n if n < 128 => {}
                n if n < 192 => drop(take(8)?),
                _ => drop(take(16)?),
            },
            Some(_) => return None,
        }
    }
    let text = String::from_utf8(out).unwrap_or_else(|e| e.as_bytes().iter().map(|b| *b as char).collect());
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::super::code;
    use super::*;

    /// A page with a code on it: squares of that size, turned by so many degrees.
    fn page(text: &str, size: f32, angle: f32, (dark, light): (u8, u8)) -> (usize, usize, Vec<u8>) {
        let c = code(text).unwrap();
        let n = ((c.size + 8) as f32 * size * 1.5) as usize;
        let (sin, cos) = angle.to_radians().sin_cos();
        let mut out = vec![light; (n + 30) * n];
        for y in 0..n {
            for x in 0..n {
                let (dx, dy) = (x as f32 + 0.5 - n as f32 / 2.0, y as f32 + 0.5 - n as f32 / 2.0);
                let (u, v) = ((dx * cos + dy * sin) / size + c.size as f32 / 2.0, (dy * cos - dx * sin) / size + c.size as f32 / 2.0);
                if u >= 0.0 && v >= 0.0 && u < c.size as f32 && v < c.size as f32 && c.dark(u as usize, v as usize) {
                    out[y * (n + 30) + x] = dark;
                }
            }
        }
        (n + 30, n, out)
    }
    fn reads(text: &str, size: f32, angle: f32, colours: (u8, u8)) -> bool {
        let (w, h, p) = page(text, size, angle, colours);
        read(w, h, &p).as_deref() == Some(text)
    }
    #[test]
    fn a_code_of_any_size_is_read() {
        for v in [1, 2, 6, 7, 10, 14, 20] {
            let text = "ż".repeat(super::super::room(v) / 2 - 2);
            for size in [3.0, 4.7, 9.0] {
                assert!(reads(&text, size, 0.0, (0, 255)), "version {v}, {size}");
            }
        }
    }
    #[test]
    fn turned_and_coloured_ones_too() {
        let link = "https://a.example/some/where?q=1";
        for angle in [-90.0, 180.0, 3.0, 30.0, 45.0, 200.0] {
            assert!(reads(link, 6.0, angle, (0, 255)), "{angle}");
        }
        for colours in [(255, 0), (30, 110), (150, 240), (200, 20)] {
            assert!(reads(link, 5.0, 0.0, colours), "{colours:?}");
        }
    }
    #[test]
    fn damage_is_mended() {
        let (w, h, mut p) = page("https://a.example", 6.0, 0.0, (0, 255));
        // A spot in the middle, no larger than what the lowest level can make good.
        let (x, y) = ((w - 30) / 2, h / 2);
        (0..10).for_each(|i| p[(y + i) * w + x..][..10].fill(128));
        assert_eq!(read(w, h, &p).as_deref(), Some("https://a.example"));
        // And one that is too large.
        (0..50).for_each(|i| p[(y + i) * w + x - 10..][..50].fill(0));
        assert_eq!(read(w, h, &p), None);
    }
    #[test]
    fn every_block_can_be_mended_up_to_a_limit() {
        let data: Vec<u8> = (0..40).map(|i| i * 6).collect();
        let whole = [data.clone(), super::super::remainder(&data, &super::super::divisor(10))].concat();
        let with = |wrong: &[usize]| {
            let mut b = whole.clone();
            wrong.iter().for_each(|i| b[*i] ^= 0x5a + *i as u8);
            mend(&mut b, 10).map(|()| b == whole)
        };
        assert_eq!([with(&[]), with(&[0]), with(&[49]), with(&[1, 7, 20, 41, 48])], [Some(true); 4]);
        assert_ne!(with(&[1, 2, 3, 4, 5, 6, 7]), Some(true));
    }
    #[test]
    fn other_kinds_of_data() {
        let bits = |s: &str| -> Vec<u8> {
            let b: Vec<u8> = s.bytes().filter(|b| *b != b' ').map(|b| b - b'0').collect();
            b.chunks(8).map(|c| c.iter().fold(0, |v, b| v << 1 | b) << (8 - c.len())).collect()
        };
        // Printed in the standard.
        assert_eq!(said(&bits("0001 0000001000 0000001100 0101011001 1000011 0000"), 1).as_deref(), Some("01234567"));
        assert_eq!(said(&bits("0010 000000101 00111001110 11100111001 000010 0000"), 1).as_deref(), Some("AC-42"));
        assert_eq!(said(&bits("0111 00011010 0100 00000010 11000101 10111100 0000"), 1).as_deref(), Some("ż"));
        assert_eq!(said(&bits("0100 00000001 11101001 0000"), 1).as_deref(), Some("é"), "the older encoding");
        assert_eq!([said(&bits("1000 00000001"), 1), said(&bits("0100 11111111 1"), 1), said(&[], 1), said(&bits("0000"), 1)], [const { None }; 4]);
    }
    #[test]
    fn nonsense_does_no_harm() {
        let mut seed = 7u32;
        for i in 0..20_000 {
            let data: Vec<u8> = (0..i % 90)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 24) as u8
                })
                .collect();
            let _ = (said(&data, i % 40 + 1), mend(&mut data.clone(), (i % 30 + 1).min(data.len())));
        }
    }
    #[test]
    fn secrets_are_known() {
        assert!(["otpauth://totp/a?secret=b", "WIFI:S:home;T:WPA;P:pass;;", "OTPAUTH-MIGRATION://offline?data=a"].iter().all(|t| is_secret(t)));
        assert!(["https://a.example", "", "wi", "żółć"].iter().all(|t| !is_secret(t)));
    }
    #[test]
    fn pages_without_one() {
        assert_eq!((read(0, 0, &[]), read(100, 100, &[0; 5]), read(300, 200, &[255; 60_000])), (None, None, None));
        // Stripes and noise.
        let stripes: Vec<u8> = (0..90_000).map(|i| if i / 7 % 2 == 0 { 0 } else { 255 }).collect();
        let noise: Vec<u8> = (0..90_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        assert_eq!((read(300, 300, &stripes), read(300, 300, &noise)), (None, None));
    }
    #[test]
    fn the_tables_leave_room_for_data() {
        for v in 1..=40 {
            assert_eq!(super::super::marks(v).len(), if v == 1 { 0 } else { v / 7 + 2 });
            for level in 0..4 {
                let (all, checks) = (squares(v) / 8, CHECKS[level][v - 1] * BLOCKS[level][v - 1]);
                assert!(checks * 5 < all * 4 && (level == 0 || checks > CHECKS[level - 1][v - 1] * BLOCKS[level - 1][v - 1]), "{v} {level}");
            }
        }
    }
}
