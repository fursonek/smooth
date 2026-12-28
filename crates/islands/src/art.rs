//! Clawd, square by square. Every picture has the same size, so that the bar stays as it is.
use serde_json::Value;

const W: usize = 20;
const H: usize = 14;
const CLAY: char = 'o';
const INK: char = 'k';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Run,
    Type,
    Read,
    Web,
    Help,
    Waiting,
    Happy,
    Sad,
    Oops,
    Idle,
    Yawn,
    Asleep,
}
impl Mood {
    pub const ALL: [Mood; 12] = [Mood::Run, Mood::Type, Mood::Read, Mood::Web, Mood::Help, Mood::Waiting, Mood::Happy, Mood::Sad, Mood::Oops, Mood::Idle, Mood::Yawn, Mood::Asleep];
    /// How long one picture stays. Who rests moves seldom, and so the bar has little to paint.
    pub fn pace(self) -> u64 {
        match self {
            Mood::Idle => 900,
            Mood::Yawn => 600,
            Mood::Asleep => 1200,
            Mood::Read | Mood::Web => 400,
            _ => 280,
        }
    }
}

struct Art([[char; W]; H]);
impl Art {
    fn put(&mut self, x: usize, y: usize, w: usize, h: usize, c: char) {
        for row in self.0.iter_mut().skip(y).take(h) {
            for q in row.iter_mut().skip(x).take(w) {
                *q = c;
            }
        }
    }
    /// The body with its upper edge at `top`; `look` moves the eyes.
    fn body(&mut self, top: usize, look: isize, eyes: Eyes) {
        self.put(5, top, 10, 7, CLAY);
        for x in [7, 12] {
            let x = (x as isize + look) as usize;
            match eyes {
                Eyes::Open => self.put(x, top + 2, 1, 2, INK),
                Eyes::Shut => self.put(x - 1 + usize::from(x > 10), top + 3, 2, 1, INK),
                Eyes::Glad => {
                    self.put(x, top + 2, 1, 1, INK);
                    self.put(x - 1, top + 3, 1, 1, INK);
                    self.put(x + 1, top + 3, 1, 1, INK);
                }
            }
        }
    }
    /// `y` for each arm.
    fn arms(&mut self, left: usize, right: usize) {
        self.put(3, left, 2, 2, CLAY);
        self.put(15, right, 2, 2, CLAY);
    }
    fn legs(&mut self, y: usize, xs: [usize; 4], long: [usize; 4]) {
        for (x, h) in xs.into_iter().zip(long) {
            self.put(x, y, 1, h, CLAY);
        }
    }
}
#[derive(Clone, Copy)]
enum Eyes {
    Open,
    Shut,
    Glad,
}

const LEGS: [usize; 4] = [6, 8, 11, 13];

/// `hot`: a limit is nearly used up, and it sweats.
pub fn clawd(mood: Mood, hot: bool, tick: u64) -> Value {
    let mut a = Art([['.'; W]; H]);
    let step = tick.is_multiple_of(2);
    let four = (tick % 4) as usize;
    match mood {
        Mood::Run => {
            let top = if step { 4 } else { 5 };
            a.body(top, 0, Eyes::Open);
            if step {
                a.arms(6, 8)
            } else {
                a.arms(9, 7)
            }
            let xs = if step { [5, 8, 11, 14] } else { [7, 8, 11, 12] };
            a.legs(top + 7, xs, [14 - top - 7; 4]);
            // Dust behind it.
            a.put(2 - four.min(2), 12 - usize::from(!step), 1, 1, 'd');
            a.put(if step { 1 } else { 0 }, 13, 1, 1, 'd');
        }
        Mood::Type => {
            a.body(4, 0, Eyes::Open);
            a.legs(11, LEGS, [3; 4]);
            // A laptop, seen from behind, and the light of its screen.
            a.put(5, 9, 10, 4, 'g');
            a.put(4, 13, 12, 1, 'l');
            a.put(9, 10, 2, 2, if step { 'w' } else { 'b' });
            if step {
                a.arms(10, 11)
            } else {
                a.arms(11, 10)
            }
        }
        Mood::Read => {
            a.body(4, [-1, 0, 1, 0][four], Eyes::Open);
            a.arms(9, 9);
            a.legs(11, LEGS, [3; 4]);
            // An open book, whose lines move along.
            a.put(4, 10, 12, 4, 'w');
            a.put(10, 10, 1, 4, 'g');
            for y in [11, 12] {
                a.put(5, y, 3 + usize::from((y + four).is_multiple_of(2)), 1, 'l');
                a.put(12, y, 2 + usize::from(!(y + four).is_multiple_of(2)), 1, 'l');
            }
        }
        Mood::Web => {
            a.body(5, 1, Eyes::Open);
            a.arms(8, 6);
            a.legs(12, LEGS, [2; 4]);
            // A globe that turns.
            a.put(16, 1, 3, 5, 'b');
            a.put(15, 2, 5, 3, 'b');
            for (x, y) in [[(15, 3), (17, 1)], [(16, 3), (17, 2)], [(17, 3), (18, 4)], [(18, 3), (17, 5)]][four] {
                a.put(x, y, 2, 1, 'n');
            }
        }
        Mood::Help => {
            a.body(3, 0, Eyes::Open);
            a.arms(6, 6);
            a.legs(10, LEGS, [4; 4]);
            // Two small ones that do the work.
            for (x, up) in [(0, step), (16, !step)] {
                let y = if up { 9 } else { 10 };
                a.put(x, y, 4, 3, CLAY);
                a.put(x + 1, y + 1, 1, 1, INK);
                a.put(x + 3, y + 1, 1, 1, INK);
                a.put(x, y + 3, 1, 1, CLAY);
                a.put(x + 2, y + 3, 1, 1, CLAY);
            }
        }
        Mood::Waiting => {
            let top = if step { 3 } else { 5 };
            a.body(top, 0, Eyes::Open);
            if step {
                a.arms(1, 1)
            } else {
                a.arms(7, 4)
            }
            a.legs(top + 7, LEGS, [2; 4]);
            if four < 3 {
                a.put(18, 1, 2, 5, 'y');
                a.put(18, 7, 2, 2, 'y');
            }
        }
        Mood::Happy => {
            let top = [5, 3, 2, 3][four];
            a.body(top, 0, Eyes::Glad);
            a.arms(top - 1 + usize::from(step), top - 1 + usize::from(step));
            a.legs(top + 7, LEGS, [2; 4]);
            for (i, (x, c)) in [(1, 'y'), (4, 'b'), (9, 'r'), (15, 'e'), (18, 'y'), (0, 'r'), (19, 'b')].into_iter().enumerate() {
                let y = (i * 5 + tick as usize * 2) % H;
                if a.0[y][x] == '.' {
                    a.put(x, y, 1, 1, c);
                }
            }
        }
        Mood::Sad => {
            a.body(6, 0, Eyes::Shut);
            a.arms(11, 11);
            a.legs(13, LEGS, [1; 4]);
            a.put(6, 10 + four.min(3), 1, 1, 's');
            a.put(13, 10 + (four + 2) % 4, 1, 1, 's');
        }
        Mood::Oops => {
            let x = if step { -1 } else { 1 };
            a.body(5, x, Eyes::Open);
            a.arms(5, 5);
            a.legs(12, LEGS, [2; 4]);
            a.put(9, 10, 2, 1, INK);
            a.put(17, 1, 1, 3, 'r');
            a.put(19, 1, 1, 3, 'r');
        }
        Mood::Idle => {
            a.body(5, [0, 0, 0, 1, 1, 0, 0, -1][tick as usize % 8], if tick % 6 == 5 { Eyes::Shut } else { Eyes::Open });
            a.arms(8, 8);
            a.legs(12, LEGS, [2; 4]);
        }
        Mood::Yawn => {
            let wide = matches!(tick % 6, 2..=4);
            a.body(5, 0, if wide { Eyes::Shut } else { Eyes::Open });
            if wide {
                a.arms(8, 6)
            } else {
                a.arms(8, 8)
            }
            a.legs(12, LEGS, [2; 4]);
            if wide {
                a.put(9, 9, 2, 2, INK);
            }
        }
        Mood::Asleep => {
            let top = if step { 7 } else { 8 };
            a.body(top, 0, Eyes::Shut);
            a.put(5, 13, 10, 1, CLAY);
            a.arms(12, 12);
            // Two letters z that rise.
            let y = if step { 1 } else { 0 };
            for (x, y) in [(16, y), (15, y + 5)] {
                a.put(x, y, 4, 1, 'z');
                a.put(x + 2, y + 1, 1, 1, 'z');
                a.put(x + 1, y + 2, 1, 1, 'z');
                a.put(x, y + 3, 4, 1, 'z');
            }
        }
    }
    if hot && !matches!(mood, Mood::Happy | Mood::Asleep) {
        for (x, y) in [(4, 2 + four % 3), (2, 3 + (four + 1) % 3)] {
            if a.0[y][x] == '.' {
                a.put(x, y, 1, 2, 's');
            }
        }
    }
    let body = match mood {
        Mood::Waiting => "#f0a040",
        Mood::Sad => "#a8776a",
        _ => "#d97757",
    };
    let rows: Vec<String> = a.0.iter().map(|r| r.iter().collect()).collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let colours = [
        ("o", body),
        ("k", "#1d1512"),
        ("s", "#6cc4ff"),
        ("d", "#9a8f86"),
        ("g", "#5b6470"),
        ("l", "#98a2ae"),
        ("w", "#f2efe8"),
        ("b", "#4c8dff"),
        ("n", "#58c27d"),
        ("y", "#ffc83d"),
        ("r", "#f0506e"),
        ("e", "#58c27d"),
        ("z", "#8fa8d8"),
    ];
    crate::sprite(&rows, &colours)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_picture_has_the_same_size_and_eyes() {
        for mood in Mood::ALL {
            for tick in 0..24 {
                let p = clawd(mood, tick % 2 == 1, tick);
                let rows: Vec<&str> = p["rows"].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect();
                assert!(rows.len() == H && rows.iter().all(|r| r.len() == W), "{mood:?} {tick}");
                assert!(rows.concat().contains(INK), "{mood:?} {tick}");
            }
        }
    }
}
