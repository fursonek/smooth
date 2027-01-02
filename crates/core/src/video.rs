//! A video that plays in a window nobody looks at: which window that is, and which part of it is the video.

pub(crate) const BROWSERS: [&str; 12] = ["chrome", "msedge", "firefox", "brave", "opera", "opera_gx", "vivaldi", "arc", "zen", "librewolf", "chromium", "thorium"];
const PLAYERS: [&str; 7] = ["vlc", "mpv", "mpc-hc64", "mpc-be64", "potplayermini64", "microsoft.media.player", "netflix"];
/// Pages with nothing to look at.
const ONLY_MUSIC: [&str; 5] = ["youtube music", "spotify", "soundcloud", "deezer", "tidal"];

/// Whether a window shows what plays, going by its title. `program`: the name of its file without the ending.
pub fn shows(program: &str, title: &str, plays: &str) -> bool {
    let (title, plays) = (title.to_lowercase(), plays.trim().to_lowercase());
    let known = BROWSERS.iter().chain(&PLAYERS).any(|p| program.eq_ignore_ascii_case(p));
    known && plays.chars().count() > 2 && title.contains(&plays) && !ONLY_MUSIC.iter().any(|m| title.contains(m))
}

/// Which window is shown small, and whether that is the call. `now`: whether the call is what is shown already. `chosen`: whether somebody
/// has chosen the call, or the video.
pub fn which(video: Option<isize>, call: Option<isize>, now: Option<bool>, chosen: Option<bool>) -> Option<(isize, bool)> {
    let (v, c) = (video.map(|h| (h, false)), call.map(|h| (h, true)));
    // What is there already stays.
    if chosen.or(now) == Some(true) {
        c.or(v)
    } else {
        v.or(c)
    }
}
/// Whether a program is the Discord app, in one of its versions. Without the ending of its file.
pub fn is_discord(program: &str) -> bool {
    ["discord", "discordptb", "discordcanary"].iter().any(|p| program.eq_ignore_ascii_case(p))
}

/// A small picture in shades of grey.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grey {
    pub w: usize,
    pub h: usize,
    pub dots: Vec<u8>,
    /// Where there is some of the green that Discord has for whoever talks. Empty if nobody has looked.
    pub green: Vec<bool>,
}
/// How much a dot has to change, as browsers never paint quite the same.
const CHANGE: u8 = 10;
/// How much two dots next to each other differ at an edge.
const EDGE: u8 = 6;
/// So much of a video has moved once it has been seen whole.
const WHOLE: f32 = 0.85;
/// Width by height of what is usually filmed: wide screen, cinema, old television, and the upright ones of phones.
const SHAPES: [f32; 5] = [16.0 / 9.0, 2.0, 2.35, 4.0 / 3.0, 9.0 / 16.0];

/// The part that moves, from 0 to 1 as left, top, width and height. `None` unless it has the shape of a video: then something
/// else has moved, or only somebody's face.
pub fn moving(all: &[Grey]) -> Option<[f32; 4]> {
    let first = all.first()?;
    let (w, h) = (first.w, first.h);
    if w < 8 || h < 8 || all.iter().any(|g| (g.w, g.h) != (w, h) || g.dots.len() != w * h) {
        return None;
    }
    let moved: Vec<bool> = (0..w * h).map(|n| all.windows(2).any(|p| p[0].dots[n].abs_diff(p[1].dots[n]) > CHANGE)).collect();
    let (count, [l, t, r, b]) = pieces(&moved, w, h, 2).into_iter().reduce(|a, b| if b.0 > a.0 { b } else { a })?;
    let (bw, bh) = (r - l + 1, b - t + 1);
    let filled = count as f32 / (bw * bh) as f32;
    let large = (bw * bh) as f32 / (w * h) as f32;
    (fits(bw, bh) && filled > 0.35 && large > 0.04).then(|| [l as f32 / w as f32, t as f32 / h as f32, bw as f32 / w as f32, bh as f32 / h as f32])
}
/// Finds the video on a page, the better the longer it looks. Between two cuts of a film perhaps only a hand moves, and the box around that
/// can have the shape of a video by chance. So it grows from there to where the picture ends.
#[derive(Default)]
pub struct Look {
    last: Grey,
    /// Since it began: what has moved, and where a dot was clearly other than the one to its left, or above it.
    moved: Vec<bool>,
    across: Vec<bool>,
    down: Vec<bool>,
    /// Where the video is, as far as is known.
    at: Option<[usize; 4]>,
    /// In how many pictures in a row there seemed to be more of it.
    more: u32,
}
impl Look {
    pub fn see(&mut self, g: Grey) {
        if g.dots.len() != g.w * g.h {
            return;
        }
        if (g.w, g.h) != (self.last.w, self.last.h) {
            let none = || vec![false; g.dots.len()];
            *self = Look { last: g.clone(), moved: none(), across: none(), down: none(), at: None, more: 0 };
        }
        let other = |a: usize, b: usize| g.dots[a].abs_diff(g.dots[b]) > EDGE;
        for n in 0..g.dots.len() {
            self.moved[n] |= g.dots[n].abs_diff(self.last.dots[n]) > CHANGE;
            self.across[n] |= n % g.w > 0 && other(n, n - 1);
            self.down[n] |= n >= g.w && other(n, n - g.w);
        }
        self.last = g;
        let Some((moves, found)) = self.found() else { return };
        // A glow around the video moves with it, and a page has other edges too. So it stays as it is, unless there is no edge any more:
        // then it was one in the picture, which the next camera does not have.
        let more = |at: [usize; 4]| {
            let out = moves[0] + 2 < at[0] || moves[1] + 2 < at[1] || moves[2] > at[2] + 2 || moves[3] > at[3] + 2;
            out && !self.stands(at) && self.stands(found) && holds(self.part(found), self.part(at))
        };
        self.more = if self.at.is_some_and(more) { self.more + 1 } else { 0 };
        // In a dark moment there is no edge either.
        if self.at.is_none() || self.more > 2 {
            (self.at, self.more) = (Some(found), 0);
        }
    }
    fn part(&self, [l, t, r, b]: [usize; 4]) -> [f32; 4] {
        let of = |a: usize, b: usize| a as f32 / b as f32;
        [of(l, self.last.w), of(t, self.last.h), of(r - l + 1, self.last.w), of(b - t + 1, self.last.h)]
    }
    /// Where the video is, in the same numbers as `moving`, and whether nearly all of it has moved. Then there is nothing left to find.
    pub fn picture(&self) -> Option<([f32; 4], bool)> {
        let at = self.at?;
        let [l, t, r, b] = at;
        let moved = (t..=b).flat_map(|y| (l..=r).map(move |x| y * self.last.w + x)).filter(|n| self.moved[*n]).count();
        Some((self.part(at), moved as f32 > WHOLE * ((r - l + 1) * (b - t + 1)) as f32))
    }
    /// What moves, and the picture around it.
    fn found(&self) -> Option<([usize; 4], [usize; 4])> {
        let (w, h) = (self.last.w, self.last.h);
        if w < 8 || h < 8 {
            return None;
        }
        let (count, moves) = pieces(&self.moved, w, h, 2).into_iter().max_by_key(|p| p.0)?;
        let room = |[l, t, r, b]: [usize; 4]| ((r - l + 1) * (b - t + 1)) as f32 / (w * h) as f32;
        if room(moves) < FACE {
            return None;
        }
        // On a page with a picture behind everything there is no edge to be found, but then all of the video has to move.
        let all = || Some(moves).filter(|[l, t, r, b]| fits(r - l + 1, b - t + 1) && count as f32 > WHOLE * room(moves) * (w * h) as f32);
        self.framed(moves).or_else(all).filter(|at| room(*at) > 0.04).map(|at| (moves, at))
    }
    /// The part with the clearest edge all around it that has the shape of a video. A shelf or a door in the picture has edges too, so it
    /// goes on from there to the next one, at each side.
    fn framed(&self, moves: [usize; 4]) -> Option<[usize; 4]> {
        let (w, h) = (self.last.w, self.last.h);
        let room = |p: &[usize; 4]| (p[2] - p[0] + 1) * (p[3] - p[1] + 1);
        let (mut all, mut tried) = (vec![self.grown(moves)], 0);
        let mut best: Option<(f32, [usize; 4])> = None;
        // On a page full of edges this would not end.
        while tried < all.len().min(40) {
            let n = (tried..all.len()).min_by_key(|n| room(&all[*n]))?;
            all.swap(tried, n);
            let at = all[tried];
            let [l, t, r, b] = at;
            tried += 1;
            let clear = self.clear(at, &|n| self.across[n], &|n| self.down[n]);
            if fits(r - l + 1, b - t + 1) && best.is_none_or(|(c, _)| clear > c) {
                best = Some((clear, at));
                if clear > 0.95 {
                    break;
                }
            }
            let next = [(l > 0).then(|| [l - 1, t, r, b]), (t > 0).then(|| [l, t - 1, r, b]), (r + 1 < w).then(|| [l, t, r + 1, b]), (b + 1 < h).then(|| [l, t, r, b + 1])];
            for p in next.into_iter().flatten().map(|p| self.grown(p)) {
                if !all.contains(&p) {
                    all.push(p);
                }
            }
        }
        best.map(|b| b.1)
    }
    /// How much of the side with the least of it is an edge. Where the page ends there is nothing to ask for.
    fn clear(&self, [l, t, r, b]: [usize; 4], across: &dyn Fn(usize) -> bool, down: &dyn Fn(usize) -> bool) -> f32 {
        let (w, h) = (self.last.w, self.last.h);
        let beside = |x: usize| if x == 0 || x == w { 1.0 } else { (t..=b).filter(|y| across(y * w + x)).count() as f32 / (b - t + 1) as f32 };
        let along = |y: usize| if y == 0 || y == h { 1.0 } else { (l..=r).filter(|x| down(y * w + x)).count() as f32 / (r - l + 1) as f32 };
        beside(l).min(beside(r + 1)).min(along(t)).min(along(b + 1))
    }
    /// Whether there is an edge all around it right now.
    fn stands(&self, at: [usize; 4]) -> bool {
        let (d, w) = (&self.last.dots, self.last.w);
        self.clear(at, &|n| d[n].abs_diff(d[n - 1]) > EDGE, &|n| d[n].abs_diff(d[n - w]) > EDGE) > 0.6
    }
    fn grown(&self, [mut l, mut t, mut r, mut b]: [usize; 4]) -> [usize; 4] {
        let (w, h) = (self.last.w, self.last.h);
        // The picture ends where what comes next is even, or goes over slowly as with the glow around a video, and is clearly another
        // shade than the picture. `out` are the dots beyond the line, `step` says where the two differ.
        let ends = |out: &dyn Fn(usize) -> usize, step: &dyn Fn(usize) -> bool, from: usize, to: usize| {
            let n = (to - from + 1) as f32;
            let even = (from..to).filter(|i| self.last.dots[out(*i)].abs_diff(self.last.dots[out(i + 1)]) <= EDGE).count() as f32;
            even >= 0.9 * (n - 1.0) && (from..=to).filter(|i| step(*i)).count() as f32 >= 0.6 * n
        };
        // Again, as a line is longer once the other sides have grown.
        for _ in 0..4 {
            let was = [l, t, r, b];
            while l > 0 && !ends(&|y| y * w + l - 1, &|y| self.across[y * w + l], t, b) {
                l -= 1;
            }
            while r + 1 < w && !ends(&|y| y * w + r + 1, &|y| self.across[y * w + r + 1], t, b) {
                r += 1;
            }
            while t > 0 && !ends(&|x| (t - 1) * w + x, &|x| self.down[t * w + x], l, r) {
                t -= 1;
            }
            while b + 1 < h && !ends(&|x| (b + 1) * w + x, &|x| self.down[(b + 1) * w + x], l, r) {
                b += 1;
            }
            if was == [l, t, r, b] {
                break;
            }
        }
        [l, t, r, b]
    }
}
/// Whether one part holds the other, and clearly more than that.
fn holds(a: [f32; 4], b: [f32; 4]) -> bool {
    let at = |p: [f32; 4]| [p[0], p[1], -p[0] - p[2], -p[1] - p[3]];
    at(a).iter().zip(at(b)).all(|(a, b)| *a < b + 0.02) && a[2] * a[3] > 1.05 * b[2] * b[3]
}
fn fits(w: usize, h: usize) -> bool {
    // A dot more or less at the edges is as exact as it gets.
    SHAPES.iter().any(|s| (w as f32 / h as f32 / s - 1.0).abs() < 0.03 + 1.5 / w.min(h) as f32)
}
/// What hangs together, over small gaps too: of how many dots each piece is, and where it begins and ends.
fn pieces(moved: &[bool], w: usize, h: usize, gap: usize) -> Vec<(usize, [usize; 4])> {
    let (mut seen, mut all) = (vec![false; w * h], vec![]);
    for start in 0..w * h {
        if !moved[start] || seen[start] {
            continue;
        }
        let (mut count, mut at, mut todo) = (0, [w, h, 0, 0], vec![start]);
        seen[start] = true;
        while let Some(n) = todo.pop() {
            let (x, y) = (n % w, n / w);
            count += 1;
            at = [at[0].min(x), at[1].min(y), at[2].max(x), at[3].max(y)];
            for ny in y.saturating_sub(gap)..(y + gap + 1).min(h) {
                for nx in x.saturating_sub(gap)..(x + gap + 1).min(w) {
                    let n = ny * w + nx;
                    if moved[n] && !std::mem::replace(&mut seen[n], true) {
                        todo.push(n);
                    }
                }
            }
        }
        all.push((count, at));
    }
    all
}

/// So much of a window the picture of a call has to take, and so much of it what moves in it. Otherwise it is a picture in the chat.
const CALL: f32 = 0.12;
const FACE: f32 = 0.01;
/// The part of a call that is a stream, or all cameras together, in the same numbers as `moving`. In front of a camera only somebody's face
/// moves, so it grows from there to the plain lines around the picture.
pub fn stage(all: &[Grey]) -> Option<[f32; 4]> {
    let large = |p: &[f32; 4]| p[2] * p[3] >= CALL;
    if let Some(p) = moving(all).filter(large) {
        return Some(p);
    }
    let (first, last) = (all.first()?, all.last()?);
    let (w, h) = (first.w, first.h);
    if w < 8 || h < 8 || all.len() < 6 || all.iter().any(|g| (g.w, g.h) != (w, h) || g.dots.len() != w * h) {
        return None;
    }
    // Again and again: a page that is turned over, or a message that arrives, moves once.
    let often = ((all.len() - 1) / 4).max(2);
    let moved: Vec<bool> = (0..w * h).map(|n| all.windows(2).filter(|p| p[0].dots[n].abs_diff(p[1].dots[n]) > CHANGE).count() >= often).collect();
    let mut at: Option<[usize; 4]> = None;
    for (count, [l, t, r, b]) in pieces(&moved, w, h, 2) {
        let room = (r - l + 1) * (b - t + 1);
        // The line around whoever talks is hollow.
        if room as f32 >= FACE * (w * h) as f32 && count as f32 >= 0.12 * room as f32 {
            at = Some(at.map_or([l, t, r, b], |a| [a[0].min(l), a[1].min(t), a[2].max(r), a[3].max(b)]));
        }
    }
    let [mut l, mut t, mut r, mut b] = at?;
    // A plain wall behind somebody has another shade than what the cameras stand on.
    let ground = ground(last);
    let plain = |mut dots: &mut dyn Iterator<Item = usize>| (&mut dots).all(|n| last.dots[n].abs_diff(ground) <= 5);
    // Twice, as a line is longer once the other sides have grown.
    for _ in 0..2 {
        while l > 0 && !plain(&mut (t..=b).map(|y| y * w + l - 1)) {
            l -= 1;
        }
        while r + 1 < w && !plain(&mut (t..=b).map(|y| y * w + r + 1)) {
            r += 1;
        }
        while t > 0 && !plain(&mut (l..=r).map(|x| (t - 1) * w + x)) {
            t -= 1;
        }
        while b + 1 < h && !plain(&mut (l..=r).map(|x| (b + 1) * w + x)) {
            b += 1;
        }
    }
    let of = |a: usize, b: usize| a as f32 / b as f32;
    Some([of(l, w), of(t, h), of(r - l + 1, w), of(b - t + 1, h)]).filter(large)
}
/// One of the pictures in a call: a stream, a camera, or somebody without one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    /// From 0 to 1: left, top, width and height.
    pub at: [f32; 4],
    /// How much of it moves all the time.
    pub moves: f32,
    /// Discord draws a green line around whoever talks.
    pub talks: bool,
    pub stream: bool,
}
impl Tile {
    fn room(&self) -> f32 {
        self.at[2] * self.at[3]
    }
    /// Whether this is the same place, or nearly.
    pub fn is_at(&self, at: [f32; 4]) -> bool {
        self.at.iter().zip(at).all(|(a, b)| (a - b).abs() < 0.03)
    }
}
/// All pictures of a call, from the upper left to the lower right.
pub fn tiles(all: &[Grey]) -> Vec<Tile> {
    let (Some(first), Some(last)) = (all.first(), all.last()) else { return vec![] };
    let (w, h) = (first.w, first.h);
    if w < 8 || h < 8 || all.iter().any(|g| (g.w, g.h) != (w, h) || g.dots.len() != w * h) {
        return vec![];
    }
    let ground = ground(last);
    let often = ((all.len() - 1) / 4).max(2);
    let moved: Vec<bool> = (0..w * h).map(|n| all.windows(2).filter(|p| p[0].dots[n].abs_diff(p[1].dots[n]) > CHANGE).count() >= often).collect();
    // What is not the ground, and hangs together without any gap.
    let solid: Vec<bool> = last.dots.iter().map(|d| d.abs_diff(ground) > 5).collect();
    let mut found: Vec<[usize; 4]> = pieces(&solid, w, h, 1).into_iter().filter(|(n, [l, t, r, b])| *n as f32 > 0.6 * ((r - l + 1) * (b - t + 1)) as f32).map(|p| p.1).collect();
    found.retain(|[l, t, r, b]| {
        let (bw, bh) = (r - l + 1, b - t + 1);
        (bw * bh) as f32 > 0.015 * (w * h) as f32 && bw.min(bh) > 5 && (fits(bw, bh) || (bw as f32 / bh as f32 / 1.6 - 1.0).abs() < 0.03 + 1.5 / bh as f32)
    });
    let of = |a: usize, b: usize| a as f32 / b as f32;
    let tile = |[l, t, r, b]: [usize; 4]| {
        let (bw, bh) = (r - l + 1, b - t + 1);
        let n = (t..=b).flat_map(|y| (l..=r).map(move |x| y * w + x)).filter(|n| moved[*n]).count();
        Tile { at: [of(l, w), of(t, h), of(bw, w), of(bh, h)], moves: of(n, bw * bh), talks: talks(last, [l, t, r, b]), stream: false }
    };
    let mut out: Vec<Tile> = found.into_iter().map(tile).collect();
    // One that fills the window, or has no clear edge, is known by what moves in it.
    if let Some(at) = stage(all).filter(|a| !out.iter().any(|t| overlap(t.at, *a) > 0.0)) {
        let to = |v: f32, n: usize| ((v * n as f32).round() as usize).min(n - 1);
        out.push(tile([to(at[0], w), to(at[1], h), to(at[0] + at[2], w).saturating_sub(1), to(at[1] + at[3], h).saturating_sub(1)]));
    }
    let mut rooms: Vec<f32> = out.iter().map(Tile::room).collect();
    rooms.sort_by(|a, b| b.total_cmp(a));
    for t in &mut out {
        // In front of a camera most stands still. Discord makes a stream that is watched larger than all others.
        t.stream = t.moves > 0.6 || rooms.len() > 1 && t.room() > 1.8 * rooms[1];
    }
    out.sort_by_key(|t| ((t.at[1] * 20.0) as i32, (t.at[0] * 1000.0) as i32));
    out
}
/// So small are two pictures that are compared with each other.
pub const MINI: (usize, usize) = (16, 9);
/// A part of a picture that small.
pub fn mini(g: &Grey, at: [f32; 4]) -> Vec<u8> {
    let (mw, mh) = MINI;
    let of = |i: usize, n: usize, from: f32, size: f32, most: usize| (((from + size * i as f32 / n as f32) * most as f32).round() as usize).min(most);
    let mut out = vec![];
    for y in 0..mh {
        for x in 0..mw {
            let (l, t) = (of(x, mw, at[0], at[2], g.w), of(y, mh, at[1], at[3], g.h));
            let (r, b) = (of(x + 1, mw, at[0], at[2], g.w).max(l + 1).min(g.w), of(y + 1, mh, at[1], at[3], g.h).max(t + 1).min(g.h));
            let all: Vec<u32> = (t..b).flat_map(|y| (l..r).map(move |x| y * g.w + x)).filter_map(|n| g.dots.get(n)).map(|d| *d as u32).collect();
            out.push((all.iter().sum::<u32>() / all.len().max(1) as u32) as u8);
        }
    }
    out
}
/// Where a picture of this shape is in a part of another one, if it was made to fit: in the middle, with bars at two sides.
pub fn fitted(g: &Grey, at: [f32; 4], shape: f32) -> [f32; 4] {
    let (w, h) = (at[2] * g.w as f32, at[3] * g.h as f32);
    let (kx, ky) = ((shape * h / w.max(1.0)).min(1.0), (w / shape.max(0.01) / h.max(1.0)).min(1.0));
    [at[0] + at[2] * (1.0 - kx) / 2.0, at[1] + at[3] * (1.0 - ky) / 2.0, at[2] * kx, at[3] * ky]
}
/// Whether two small pictures show the same, if perhaps a bit lighter or darker. One without anything on it is like no other.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    let n = a.len() as f32;
    let mean = |v: &[u8]| v.iter().map(|d| *d as f32).sum::<f32>() / n;
    let (ma, mb) = (mean(a), mean(b));
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (*x as f32 - ma, *y as f32 - mb);
        (ab, aa, bb) = (ab + x * y, aa + x * x, bb + y * y);
    }
    let plain = 5.0 * 5.0 * n;
    aa > plain && bb > plain && ab / (aa * bb).sqrt() > 0.9
}
/// The shade of what everything stands on, which is the one there is most of.
fn ground(g: &Grey) -> u8 {
    let mut shades = [0usize; 256];
    g.dots.iter().for_each(|d| shades[*d as usize] += 1);
    (0..256usize).max_by_key(|s| shades[s.saturating_sub(2)..(s + 3).min(256)].iter().sum::<usize>()).unwrap_or(0) as u8
}
/// How much of the smaller one is in the other.
fn overlap(a: [f32; 4], b: [f32; 4]) -> f32 {
    let w = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let h = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    w.max(0.0) * h.max(0.0) / (a[2] * a[3]).min(b[2] * b[3]).max(0.0001)
}
/// Whether there is green on all four sides, give or take a dot, and not as much within.
fn talks(g: &Grey, [l, t, r, b]: [usize; 4]) -> bool {
    if g.green.len() != g.dots.len() || r - l < 6 || b - t < 6 {
        return false;
    }
    let is = |x: usize, y: usize| x < g.w && y < g.h && g.green[y * g.w + x];
    let down = |x: usize| (t + 1..b).filter(|y| is(x, *y)).count() as f32 / (b - t - 1) as f32;
    let along = |y: usize| (l + 1..r).filter(|x| is(*x, y)).count() as f32 / (r - l - 1) as f32;
    let best = |f: &dyn Fn(usize) -> f32, n: usize| [n.saturating_sub(1), n, n + 1].into_iter().map(f).fold(0.0, f32::max);
    let edges = [best(&down, l), best(&down, r), best(&along, t), best(&along, b)];
    let within = [down(l + 3), down(r - 3), along(t + 3), along(b - 3)];
    edges.iter().all(|e| *e > 0.5) && within.iter().filter(|e| **e > 0.5).count() < 3
}
/// Which one is shown. `pick`: where the one is that somebody has chosen. `now`: where the one is that is shown already.
pub fn choose(all: &[Tile], pick: Option<[f32; 4]>, now: Option<[f32; 4]>) -> Option<usize> {
    let at = |p: Option<[f32; 4]>| p.and_then(|p| all.iter().position(|t| t.is_at(p)));
    let now = at(now);
    at(pick)
        .or_else(|| now.filter(|n| all[*n].stream))
        .or_else(|| all.iter().position(|t| t.stream))
        // Whoever talks stays until they are done, even if somebody joins in.
        .or_else(|| now.filter(|n| all[*n].talks))
        .or_else(|| all.iter().position(|t| t.talks))
        .or(now)
        .or_else(|| (0..all.len()).reduce(|a, b| if all[b].moves > all[a].moves { b } else { a }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_window_is_found_by_what_plays() {
        assert!(shows("chrome", "How clouds form - YouTube - Google Chrome", "How clouds form"));
        assert!(shows("VLC", "holiday.mkv - VLC media player", "holiday.mkv"));
        for (p, t, s) in [
            ("chrome", "Mail - Google Chrome", "How clouds form"),
            ("Spotify", "Ada - Lights", "Lights"),
            ("chrome", "Lights - YouTube Music", "Lights"),
            ("code", "How clouds form.md", "How clouds form"),
            ("chrome", "A - YouTube", "A"),
        ] {
            assert!(!shows(p, t, s), "{t}");
        }
    }
    fn page(moving: &[(usize, usize, usize, usize)], n: usize) -> Grey {
        let mut dots = vec![200; 160 * 100];
        for (x, y, w, h) in moving {
            for (i, j) in (*y..y + h).flat_map(|j| (*x..x + w).map(move |i| (i, j))) {
                dots[j * 160 + i] = ((i * 7 + j * 13 + n * 50) % 256) as u8;
            }
        }
        Grey { w: 160, h: 100, dots, ..Default::default() }
    }
    #[test]
    fn the_video_is_what_moves_and_has_its_shape() {
        let see = |areas: &[(usize, usize, usize, usize)]| moving(&[page(areas, 0), page(areas, 1), page(areas, 2)]);
        // With something small blinking next to it.
        let [x, y, w, h] = see(&[(8, 12, 96, 54), (140, 80, 4, 4)]).unwrap();
        assert!((x - 0.05).abs() < 0.01 && (y - 0.12).abs() < 0.02 && (w - 0.6).abs() < 0.01 && (h - 0.54).abs() < 0.02);
        // A page that scrolls, a narrow banner, something tiny, and nothing at all.
        for other in [vec![(0, 0, 160, 100)], vec![(0, 0, 160, 10)], vec![(8, 12, 16, 9)], vec![]] {
            assert_eq!(see(&other), None, "{other:?}");
        }
        assert_eq!((moving(&[]), moving(&[page(&[], 0), Grey::default()])), (None, None));
    }
    #[test]
    fn a_video_is_not_cut_to_what_moves_in_it() {
        // A room with somebody in it, on a page with a bar, words and more videos next to it. `glow`: around the video, as in the dark.
        let (v, size) = ((6, 10, 112, 63), (160, 100));
        let scene = |person: (usize, usize, usize, usize), cut: usize, glow: bool, n: usize| {
            let mut dots = vec![15u8; size.0 * size.1];
            for (y, x) in (0..size.1).flat_map(|y| (0..size.0).map(move |x| (y, x))) {
                let within = |(l, t, w, h): (usize, usize, usize, usize)| x >= l && x < l + w && y >= t && y < t + h;
                let away = (v.0.max(x + 1) - x - 1).max((x + 1).max(v.0 + v.2) - v.0 - v.2).max(v.1.max(y + 1) - y - 1).max((y + 1).max(v.1 + v.3) - v.1 - v.3);
                // Nobody is a rectangle.
                let round = |(l, t, w, h): (usize, usize, usize, usize)| {
                    let off = |v: usize, from: usize, n: usize| ((v as f32 + 0.5 - from as f32) / n as f32 * 2.0 - 1.0).powi(2);
                    off(x, l, w) + off(y, t, h) < 1.0
                };
                dots[y * size.0 + x] = if round(person) {
                    (60 + (x * 7 + y * 13 + n * 50) % 120) as u8
                } else if within(v) {
                    // Shelves, and a wall that is out of focus.
                    (70 + cut * 60 + if x < 50 { x / 5 % 2 * 40 + y / 9 % 2 * 25 } else { x / 3 }) as u8
                } else if (122..156).contains(&x) && y > 10 && y % 20 > 3 || y > 76 && y % 4 == 0 && x < 90 {
                    (90 + (x * 31 + y * 17) % 90) as u8
                } else if glow {
                    ((40 + cut * 50).saturating_sub(away * 4)).max(15) as u8
                } else {
                    15
                };
            }
            Grey { w: size.0, h: size.1, dots, ..Default::default() }
        };
        let near = |p: [f32; 4]| p.iter().zip([6.0 / 160.0, 0.1, 0.7, 0.63]).all(|(a, b)| (a - b).abs() < 0.001);
        for glow in [false, true] {
            // All of them have the shape of some video.
            for person in [(50, 25, 40, 30), (60, 20, 48, 27), (20, 30, 24, 43), (80, 12, 24, 43)] {
                let mut look = Look::default();
                (0..6).for_each(|n| look.see(scene(person, 0, glow, n)));
                let (p, all) = look.picture().unwrap_or_else(|| panic!("{person:?} {glow}"));
                assert!(near(p) && !all, "{person:?} {glow}: {p:?}");
                // The next camera.
                (6..9).for_each(|n| look.see(scene(person, 1, glow, n)));
                (9..12).for_each(|n| look.see(scene(person, 0, glow, n)));
                let (p, all) = look.picture().unwrap();
                assert!(near(p) && all, "{person:?} {glow}: {p:?}");
            }
        }
        // A screen in the picture is taken for the video until the next camera.
        let mut look = Look::default();
        let screen = |cut: usize, n: usize| {
            let mut g = scene((60, 30, 2, 2), cut, false, n);
            if cut == 0 {
                (0..27).flat_map(|y| (0..48).map(move |x| (y + 20) * 160 + x + 60)).for_each(|i| g.dots[i] = ((i * 37 + n * 50) % 250) as u8);
            }
            g
        };
        (0..4).for_each(|n| look.see(screen(0, n)));
        assert!((look.picture().unwrap().0[2] - 0.3).abs() < 0.001);
        look.see(screen(1, 4));
        assert!((look.picture().unwrap().0[2] - 0.3).abs() < 0.001, "not at once");
        (5..8).for_each(|n| look.see(screen(1, n)));
        assert!(near(look.picture().unwrap().0));
        // All of it moves, whatever is behind it.
        let see = |areas: &[(usize, usize, usize, usize)], rough: bool| {
            let mut look = Look::default();
            for n in 0..3 {
                let mut g = page(areas, n);
                if rough {
                    let inside = |i: usize| areas.iter().any(|(x, y, w, h)| (*x..x + w).contains(&(i % 160)) && (*y..y + h).contains(&(i / 160)));
                    (0..g.dots.len()).filter(|i| !inside(*i)).for_each(|i| g.dots[i] = (i * 37 % 200) as u8);
                }
                look.see(g);
            }
            look.picture()
        };
        for rough in [false, true] {
            let ([x, y, w, h], all) = see(&[(8, 12, 96, 54), (140, 80, 4, 4)], rough).unwrap();
            assert!(all && (x - 0.05).abs() < 0.001 && (y - 0.12).abs() < 0.001 && (w - 0.6).abs() < 0.001 && (h - 0.54).abs() < 0.001);
        }
        for other in [vec![(0, 0, 160, 100)], vec![(0, 0, 160, 10)], vec![(8, 12, 16, 9)], vec![]] {
            assert_eq!(see(&other, false), None, "{other:?}");
        }
        assert_eq!(Look::default().picture(), None);
        let (part, more) = ([0.2, 0.2, 0.3, 0.3], [0.1, 0.1, 0.6, 0.6]);
        assert_eq!((holds(more, part), holds(part, more), holds(more, more), holds([0.3, 0.1, 0.6, 0.6], part)), (true, false, false, false));
    }
    /// Dark, with cameras in which only the middle moves, and avatars with a line around them while they talk.
    fn call(cameras: &[(usize, usize, usize, usize)], talk: &[(usize, usize, usize, usize)], n: usize) -> Grey {
        let mut dots = vec![30u8; 160 * 100];
        for (x, y, w, h) in cameras {
            for (i, j) in (*y..y + h).flat_map(|j| (*x..x + w).map(move |i| (i, j))) {
                let face = (i - x) * 3 > *w && (i - x) * 3 < w * 2 && (j - y) * 3 > *h;
                dots[j * 160 + i] = 60 + (((i - x) + if j + 8 > y + h { 9 } else { 0 }) + if face { (i * 5 + n * 23) % 60 } else { 0 }) as u8;
            }
        }
        for (x, y, w, h) in talk.iter().filter(|_| n.is_multiple_of(2)) {
            for (i, j) in (*y..y + h).flat_map(|j| (*x..x + w).map(move |i| (i, j))).filter(|(i, j)| *i == *x || i + 1 == x + w || *j == *y || j + 1 == y + h) {
                dots[j * 160 + i] = 200;
            }
        }
        Grey { w: 160, h: 100, dots, ..Default::default() }
    }
    #[test]
    fn a_call_is_shown_with_all_of_its_cameras() {
        let see = |cameras: &[_], talk: &[_]| stage(&(0..12).map(|n| call(cameras, talk, n)).collect::<Vec<_>>());
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.021);
        let one = see(&[(40, 20, 96, 54)], &[]).unwrap();
        assert!(near(one, [0.25, 0.2, 0.6, 0.54]), "{one:?}");
        let two = see(&[(20, 30, 64, 36), (88, 30, 64, 36)], &[]).unwrap();
        assert!(near(two, [0.125, 0.3, 0.825, 0.36]), "{two:?}");
        // Only voices, something small in the chat, and a stream.
        assert_eq!(see(&[], &[(20, 30, 64, 36)]), None);
        assert_eq!(see(&[(130, 70, 24, 14)], &[]), None);
        let stream = stage(&(0..8).map(|n| page(&[(8, 12, 96, 54)], n)).collect::<Vec<_>>()).unwrap();
        assert!(near(stream, [0.05, 0.12, 0.6, 0.54]), "{stream:?}");
        assert_eq!((is_discord("Discord"), is_discord("discord-helper")), (true, false));
    }
    #[test]
    fn a_call_and_a_video_at_once() {
        let (v, c) = (Some(1), Some(2));
        assert_eq!((which(v, c, None, None), which(v, c, Some(true), None)), (Some((1, false)), Some((2, true))));
        assert_eq!((which(v, c, Some(true), Some(false)), which(v, c, Some(false), Some(true))), (Some((1, false)), Some((2, true))));
        // What was chosen is not there any more.
        assert_eq!((which(v, None, Some(true), Some(true)), which(None, c, None, Some(false)), which(None, None, None, Some(true))), (Some((1, false)), Some((2, true)), None));
    }
    #[test]
    fn the_own_screen_is_known_again() {
        let screen = |n: usize| Grey { w: 160, h: 90, dots: (0..160 * 90).map(|i| ((i % 160 / 23 * 37 + i / 160 / 17 * 61 + n * (i % 7)) % 200) as u8).collect(), ..Default::default() };
        let whole = [0.0, 0.0, 1.0, 1.0];
        let a = mini(&screen(0), whole);
        assert_eq!(a.len(), MINI.0 * MINI.1);
        // A little has changed on it, and it is darker in the call.
        let darker: Vec<u8> = mini(&screen(1), whole).iter().map(|d| d / 2 + 10).collect();
        assert!(same(&a, &darker));
        let other: Vec<u8> = a.iter().rev().copied().collect();
        assert!(!same(&a, &other) && !same(&a, &vec![80; a.len()]) && !same(&[], &[]));
        // A screen that is less wide than the picture in the call has bars next to it.
        let f = fitted(&Grey { w: 160, h: 90, ..Default::default() }, [0.0, 0.0, 0.5, 0.5], 1.6);
        assert!((f[2] - 0.45).abs() < 0.001 && (f[0] - 0.025).abs() < 0.001 && f[3] == 0.5, "{f:?}");
        // The same as a part of a larger picture.
        let (s, mut all) = (screen(0), Grey { w: 320, h: 180, dots: vec![30; 320 * 180], ..Default::default() });
        (0..90).for_each(|y| all.dots[(y + 40) * 320 + 80..][..160].copy_from_slice(&s.dots[y * 160..][..160]));
        assert!(same(&a, &mini(&all, [0.25, 40.0 / 180.0, 0.5, 0.5])));
    }
    #[test]
    fn a_stream_comes_first_and_then_who_talks() {
        let (a, b, c) = ((8, 10, 64, 36), (80, 10, 64, 36), (8, 54, 64, 36));
        // The third one has no camera: one shade, and nothing moves.
        let see = |talks: Option<(usize, usize, usize, usize)>| {
            let all: Vec<Grey> = (0..12)
                .map(|n| {
                    let mut g = call(&[a, b], &[], n);
                    (0..36).for_each(|y| g.dots[(c.1 + y) * 160 + c.0..][..64].fill(90));
                    g.green = vec![false; 160 * 100];
                    if let Some((x, y, w, h)) = talks {
                        (0..w).for_each(|i| (g.green[y * 160 + x + i], g.green[(y + h - 1) * 160 + x + i]) = (true, true));
                        (0..h).for_each(|j| (g.green[(y + j) * 160 + x], g.green[(y + j) * 160 + x + w - 1]) = (true, true));
                    }
                    g
                })
                .collect();
            tiles(&all)
        };
        let t = see(Some(b));
        assert_eq!(t.iter().map(|t| (t.talks, t.stream)).collect::<Vec<_>>(), [(false, false), (true, false), (false, false)], "{t:?}");
        assert!(t[0].is_at([0.05, 0.1, 0.4, 0.36]) && t[2].is_at([0.05, 0.54, 0.4, 0.36]) && t[2].moves == 0.0);
        assert_eq!(choose(&t, None, Some(t[0].at)), Some(1));
        assert_eq!(choose(&t, Some(t[2].at), Some(t[0].at)), Some(2), "chosen by hand");
        // Nobody talks: it stays where it was. One that was chosen and has left counts for nothing.
        let quiet = see(None);
        assert_eq!(choose(&quiet, None, Some(t[2].at)), Some(2));
        assert_eq!(choose(&t, Some([0.5, 0.5, 0.4, 0.4]), None), Some(1));
        let both: Vec<Tile> = t.iter().enumerate().map(|(i, x)| Tile { stream: i == 0, ..*x }).collect();
        assert_eq!(choose(&both, None, Some(t[1].at)), Some(0));
        let stream = tiles(&(0..8).map(|n| page(&[(8, 12, 96, 54)], n)).collect::<Vec<_>>());
        assert!(stream.len() == 1 && stream[0].stream, "{stream:?}");
        assert_eq!(choose(&[], None, None), None);
    }
}
