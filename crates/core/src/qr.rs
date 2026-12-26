//! QR codes, as much of them as one address needs: bytes, up to 106 of them, at the lowest level of
//! correction, which is version 5.
pub const SIDE: usize = 37;
const DATA: usize = 108;
const FIX: usize = 26;
pub type Code = [[bool; SIDE]; SIDE];

/// `None` if it is too long.
pub fn code(text: &str) -> Option<Code> {
    let b = text.as_bytes();
    if b.len() > DATA - 2 {
        return None;
    }
    // Four bits say “bytes”, eight how many, and four more end it: everything is off by half a byte.
    let mut words = vec![0x40 | (b.len() >> 4) as u8];
    let mut last = b.len() as u8;
    for x in b {
        words.push(last << 4 | x >> 4);
        last = *x;
    }
    words.push(last << 4);
    words.extend([0xec, 0x11].into_iter().cycle().take(DATA - words.len()));
    let fix = correction(&words);
    words.extend(fix);
    (0..8).map(|m| draw(&words, m)).min_by_key(penalty)
}

fn times(a: u8, b: u8) -> u8 {
    let (mut a, mut b, mut r) = (a as u16, b, 0);
    while b > 0 {
        if b & 1 == 1 {
            r ^= a;
        }
        a <<= 1;
        if a > 255 {
            a ^= 0x11d;
        }
        b >>= 1;
    }
    r as u8
}
/// Reed and Solomon's: the rest of a division.
fn correction(data: &[u8]) -> [u8; FIX] {
    let (mut by, mut root) = ([0u8; FIX], 1);
    by[FIX - 1] = 1;
    for _ in 0..FIX {
        for i in 0..FIX {
            by[i] = times(by[i], root) ^ by.get(i + 1).copied().unwrap_or(0);
        }
        root = times(root, 2);
    }
    let mut rest = [0u8; FIX];
    for d in data {
        let f = d ^ rest[0];
        rest.rotate_left(1);
        rest[FIX - 1] = 0;
        for (r, b) in rest.iter_mut().zip(by) {
            *r ^= times(b, f);
        }
    }
    rest
}

fn draw(words: &[u8], mask: usize) -> Code {
    let mut c = [[false; SIDE]; SIDE];
    let mut taken = c;
    let mut set = |c: &mut Code, x: usize, y: usize, on: bool| {
        c[y][x] = on;
        taken[y][x] = true;
    };
    for i in 0..SIDE {
        set(&mut c, 6, i, i % 2 == 0);
        set(&mut c, i, 6, i % 2 == 0);
    }
    // Three large eyes with a white border, and a small one.
    for (ex, ey) in [(3i32, 3i32), (SIDE as i32 - 4, 3), (3, SIDE as i32 - 4)] {
        for dy in -4i32..=4 {
            for dx in -4i32..=4 {
                let (x, y) = (ex + dx, ey + dy);
                if (0..SIDE as i32).contains(&x) && (0..SIDE as i32).contains(&y) {
                    let d = dx.abs().max(dy.abs());
                    set(&mut c, x as usize, y as usize, d != 2 && d != 4);
                }
            }
        }
    }
    for dy in 0..5usize {
        for dx in 0..5usize {
            let d = dx.abs_diff(2).max(dy.abs_diff(2));
            set(&mut c, 28 + dx, 28 + dy, d != 1);
        }
    }
    // Which level and mask, twice.
    let what = 1 << 3 | mask as u32;
    let rest = (0..10).fold(what, |r, _| r << 1 ^ ((r >> 9) * 0x537));
    let bits = (what << 10 | rest) ^ 0x5412;
    for i in 0..15 {
        let on = bits >> i & 1 == 1;
        match i {
            0..=5 => set(&mut c, 8, i, on),
            6 | 7 => set(&mut c, 8, i + 1, on),
            8 => set(&mut c, 7, 8, on),
            _ => set(&mut c, 14 - i, 8, on),
        }
        if i < 8 {
            set(&mut c, SIDE - 1 - i, 8, on);
        } else {
            set(&mut c, 8, SIDE - 15 + i, on);
        }
    }
    set(&mut c, 8, SIDE - 8, true);
    // The rest in pairs of columns from the right, up and down in turn.
    let (mut n, mut up) = (0, true);
    for right in (1..SIDE).rev().step_by(2) {
        let right = if right <= 6 { right - 1 } else { right };
        for i in 0..SIDE {
            let y = if up { SIDE - 1 - i } else { i };
            for x in [right, right - 1] {
                if taken[y][x] {
                    continue;
                }
                let bit = words.get(n / 8).is_some_and(|w| w >> (7 - n % 8) & 1 == 1);
                n += 1;
                let flip = match mask {
                    0 => (x + y) % 2,
                    1 => y % 2,
                    2 => x % 3,
                    3 => (x + y) % 3,
                    4 => (x / 3 + y / 2) % 2,
                    5 => x * y % 2 + x * y % 3,
                    6 => (x * y % 2 + x * y % 3) % 2,
                    _ => ((x + y) % 2 + x * y % 3) % 2,
                };
                c[y][x] = bit ^ (flip == 0);
            }
        }
        up = !up;
    }
    c
}

/// How hard it would be to read.
fn penalty(c: &Code) -> usize {
    let mut p = 0;
    let line = |get: &dyn Fn(usize) -> bool| {
        let (mut p, mut run) = (0, 1);
        for i in 1..=SIDE {
            if i < SIDE && get(i) == get(i - 1) {
                run += 1;
            } else {
                p += if run >= 5 { run - 2 } else { 0 };
                run = 1;
            }
        }
        // What looks like an eye.
        const EYE: [bool; 11] = [true, false, true, true, true, false, true, false, false, false, false];
        for s in 0..=SIDE - 11 {
            p += 40 * [(0..11).all(|i| get(s + i) == EYE[i]), (0..11).all(|i| get(s + i) == EYE[10 - i])].iter().filter(|x| **x).count();
        }
        p
    };
    for k in 0..SIDE {
        p += line(&|i| c[k][i]) + line(&|i| c[i][k]);
    }
    for y in 1..SIDE {
        for x in 1..SIDE {
            p += if c[y][x] == c[y - 1][x] && c[y][x] == c[y][x - 1] && c[y][x] == c[y - 1][x - 1] { 3 } else { 0 };
        }
    }
    let dark = c.iter().flatten().filter(|d| **d).count() * 20;
    p + dark.abs_diff(SIDE * SIDE * 10) / (SIDE * SIDE) * 10
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn division_leaves_nothing() {
        let data: Vec<u8> = (0..DATA as u8).collect();
        let all = [&data[..], &correction(&data)].concat();
        let mut root = 1;
        for _ in 0..FIX {
            assert_eq!(all.iter().fold(0, |s, b| times(s, root) ^ b), 0);
            root = times(root, 2);
        }
    }
    #[test]
    fn an_address_fits() {
        let c = code(&crate::share::link(&[7; 35])).unwrap();
        assert!(c[0][..7].iter().all(|d| *d) && !c[7][7] && c[SIDE - 8][8]);
        assert!(code(&"x".repeat(106)).is_some() && code(&"x".repeat(107)).is_none());
    }
}
