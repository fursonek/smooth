//! Windows that share a screen side by side belong together: they come to the front, go away and are switched to as one,
//! until one of them is moved away or closed. This knows nothing about Windows itself; it is told what is there.
use crate::Rect;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A window as it is now, in pixels of the desktop.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub id: isize,
    pub monitor: isize,
    pub at: Rect,
    /// What the screen has for windows.
    pub area: Rect,
    pub minimized: bool,
    pub maximized: bool,
}

/// Windows next to each other, from left to right.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub ids: Vec<isize>,
    pub at: Vec<Rect>,
    pub area: Rect,
    down: Vec<bool>,
    /// Since when it has not looked right. A window on its way somewhere never does.
    doubt: Option<Instant>,
    /// Until then nothing is made of what its windows do: it is our own doing.
    quiet: Option<Instant>,
}

/// What is to be done so that they stay together.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// This one came to the front; the others are to follow.
    Raise(isize, Vec<isize>),
    Minimize(Vec<isize>),
    /// Its neighbour does not get as narrow as it was asked to, so this one has to stop there.
    Place(isize, Rect),
}

/// Where a window was last, and when it was put there.
#[derive(Clone, Copy, Debug)]
struct Known {
    at: Rect,
    up: Option<Instant>,
    moved: Option<Instant>,
}

#[derive(Clone, Debug, Default)]
pub struct Pairs {
    groups: Vec<Group>,
    front: isize,
    known: HashMap<isize, Known>,
    /// Something is still on its way.
    soon: bool,
}

/// More of them than this is a wall, not a pair.
const MOST: usize = 4;
/// So much of a window may be under its neighbour, because some do not get as narrow as they are asked to be.
const OVERLAP: f32 = 0.12;
const FULL: f32 = 0.9;
/// How long Windows takes to bring a window up or down.
const QUIET: Duration = Duration::from_millis(600);
/// How long something may look wrong: programs hide, rename and move their windows for a moment.
const MOVED: Duration = Duration::from_millis(500);
const GONE: Duration = Duration::from_secs(3);
/// A window that was put somewhere this recently was put there on purpose.
const RECENT: Duration = Duration::from_secs(3);

fn size(r: Rect) -> f32 {
    r.w.max(0.0) * r.h.max(0.0)
}
fn common(a: Rect, b: Rect) -> f32 {
    (a.right().min(b.right()) - a.x.max(b.x)).max(0.0) * (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.0)
}
/// Do they lie next to each other and fill the screen?
fn fills(at: &[Rect], area: Rect) -> bool {
    let mut sum = at.iter().map(|r| common(*r, area)).sum::<f32>();
    for (i, a) in at.iter().enumerate() {
        for b in &at[i + 1..] {
            let c = common(*a, *b);
            if c > OVERLAP * size(*a).min(size(*b)) {
                return false;
            }
            sum -= c;
        }
    }
    (2..=MOST).contains(&at.len()) && sum >= FULL * size(area)
}
/// Does it lean on the edges of the screen, as what was put there on purpose does?
fn leans(r: Rect, a: Rect) -> bool {
    let near = (a.w * 0.025).max(32.0);
    let on = |x: f32, y: f32| (x - y).abs() <= near;
    let (l, t, r, b) = (on(r.x, a.x), on(r.y, a.y), on(r.right(), a.right()), on(r.bottom(), a.bottom()));
    t && b || (l || r) && (t || b)
}

/// Left, top, right and bottom.
fn edges(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.right(), r.bottom()]
}
fn of_edges([l, t, r, b]: [f32; 4]) -> Rect {
    Rect { x: l, y: t, w: r - l, h: b - t }
}
fn moved(a: Rect, b: Rect) -> bool {
    edges(a).iter().zip(edges(b)).any(|(a, b)| (a - b).abs() > 8.0)
}
/// Which edge of a window was dragged, if only that: the one across from it is where it was.
fn dragged(was: Rect, now: Rect) -> Vec<usize> {
    let (a, b) = (edges(was), edges(now));
    (0..4).filter(|i| (a[*i] - b[*i]).abs() > 1.0 && (a[(i + 2) % 4] - b[(i + 2) % 4]).abs() <= 3.0).collect()
}

/// All windows for the switcher, the last used first and minimised ones at the end. Of windows that share a screen only
/// one is there. `all`: front to back, and whether they are minimised; `recent`: the last used first.
pub fn by_use(all: &[(isize, bool)], recent: &[isize], pairs: &Pairs) -> Vec<isize> {
    let mut v: Vec<_> = all.iter().enumerate().map(|(n, (id, down))| (*down, recent.iter().position(|r| r == id).unwrap_or(usize::MAX), n, *id)).collect();
    v.sort_unstable();
    pairs.heads(&v.into_iter().map(|x| x.3).collect::<Vec<_>>())
}

/// The windows on top of a screen, front to back, if they share it.
fn found(all: &[&Seen]) -> Option<Group> {
    let (mut got, mut loose): (Vec<&Seen>, Vec<Rect>) = (vec![], vec![]);
    for s in all {
        if s.maximized || common(s.at, s.area) >= FULL * size(s.area) {
            return None;
        }
        if !leans(s.at, s.area) {
            loose.push(s.at);
            continue;
        }
        if loose.iter().any(|l| common(*l, s.at) > 0.5 * size(s.at)) {
            return None;
        }
        if got.iter().any(|g| common(g.at, s.at) > OVERLAP * size(s.at).min(size(g.at))) {
            // Behind one of them.
            continue;
        }
        got.push(s);
        if fills(&got.iter().map(|g| g.at).collect::<Vec<_>>(), s.area) {
            got.sort_by(|a, b| a.at.x.total_cmp(&b.at.x).then(a.at.y.total_cmp(&b.at.y)));
            return Some(Group { ids: got.iter().map(|g| g.id).collect(), at: got.iter().map(|g| g.at).collect(), area: s.area, down: vec![false; got.len()], doubt: None, quiet: None });
        }
        if got.len() == MOST {
            return None;
        }
    }
    None
}

impl Pairs {
    pub fn of(&self, id: isize) -> Option<&Group> {
        self.groups.iter().find(|g| g.ids.contains(&id))
    }
    /// Those that come and go with it.
    pub fn others(&self, id: isize) -> Vec<isize> {
        self.of(id).map(|g| g.ids.iter().copied().filter(|x| *x != id).collect()).unwrap_or_default()
    }
    /// One of each group, the one that comes first.
    pub fn heads(&self, all: &[isize]) -> Vec<isize> {
        let mut out: Vec<isize> = vec![];
        for id in all {
            let there = self.of(*id).is_some_and(|g| g.ids.iter().any(|x| out.contains(x)));
            if !there {
                out.push(*id);
            }
        }
        out
    }
    /// What happens to it next is our own doing.
    pub fn hush(&mut self, id: isize, now: Instant) {
        if let Some(g) = self.groups.iter_mut().find(|g| g.ids.contains(&id)) {
            g.quiet = Some(now + QUIET);
        }
    }
    /// Whether to look again soon.
    pub fn unsure(&self) -> bool {
        self.soon || self.groups.iter().any(|g| g.doubt.is_some() || g.quiet.is_some())
    }
    /// Closed windows are not coming back, and their numbers go to others.
    pub fn forget(&mut self, exists: impl Fn(isize) -> bool) {
        self.groups.retain(|g| g.ids.iter().any(|i| exists(*i)));
    }
    /// One of them is being resized and is at `at` now: where the others have to go.
    pub fn stretch(&self, id: isize, at: Rect) -> Vec<(isize, Rect)> {
        const LEAST: f32 = 200.0;
        let Some((g, me)) = self.of(id).and_then(|g| Some((g, g.ids.iter().position(|x| *x == id)?))) else { return vec![] };
        let (was, now, near) = (edges(g.at[me]), edges(at), 40.0);
        let mut out = vec![];
        let moved = dragged(g.at[me], at);
        for (i, r) in g.ids.iter().zip(&g.at).filter(|x| *x.0 != id) {
            let mut e = edges(*r);
            for k in &moved {
                let by = now[*k] - was[*k];
                // Those across the border, and those next to it on this side.
                for j in [*k, (*k + 2) % 4] {
                    if (edges(*r)[j] - was[*k]).abs() <= near {
                        e[j] += by;
                        let far = e[(j + 2) % 4];
                        e[j] = if j < 2 { e[j].min(far - LEAST) } else { e[j].max(far + LEAST) };
                    }
                }
            }
            if of_edges(e) != *r {
                out.push((*i, of_edges(e)));
            }
        }
        out
    }
    /// It was resized further than its neighbours could follow: where it meets them.
    fn meet(g: &Group, at: &[Rect], me: usize) -> Option<Rect> {
        let mut e = edges(at[me]);
        for k in dragged(g.at[me], at[me]) {
            let was = edges(g.at[me])[k];
            let theirs = (0..at.len()).filter(|i| *i != me && (edges(g.at[*i])[(k + 2) % 4] - was).abs() <= 40.0).map(|i| edges(at[i])[(k + 2) % 4]);
            e[k] = if k < 2 { theirs.fold(e[k], f32::max) } else { theirs.fold(e[k], f32::min) };
        }
        let r = of_edges(e);
        let mut all = at.to_vec();
        all[me] = r;
        (r != at[me] && fills(&all, g.area)).then_some(r)
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// When was each of them put where it is? One that only comes back up was not.
    fn follow(&mut self, all: &[Seen], now: Instant) {
        self.soon = false;
        self.known.retain(|id, _| all.iter().any(|s| s.id == *id));
        for s in all {
            let k = self.known.entry(s.id).or_insert(Known { at: s.at, up: (!s.minimized).then_some(now), moved: None });
            if s.minimized {
                k.up = None;
                continue;
            }
            let up = *k.up.get_or_insert(now);
            if moved(k.at, s.at) {
                if now - up >= QUIET {
                    (k.at, k.moved) = (s.at, Some(now));
                } else {
                    self.soon = true;
                }
            }
        }
    }

    /// `all`: every window, front to back. `front`: the one with the keyboard, or 0 when that is none of them. `held`:
    /// the mouse button is down, so something may be on its way.
    pub fn look(&mut self, all: &[Seen], front: isize, held: bool, now: Instant) -> Vec<Do> {
        let get = |id: &isize| all.iter().find(|s| s.id == *id);
        let mut out = vec![];
        self.follow(all, now);
        if held {
            self.soon = true;
            return out;
        }
        self.groups.retain_mut(|g| {
            let there: Vec<&Seen> = g.ids.iter().filter_map(get).collect();
            if there.is_empty() {
                // On another desktop. When they were closed nobody will ask for them again.
                return true;
            }
            if g.quiet.is_some_and(|t| now >= t) {
                g.quiet = None;
            }
            let up = there.iter().all(|s| !s.minimized);
            let at: Vec<Rect> = there.iter().map(|s| s.at).collect();
            let fine = there.len() == g.ids.len() && there.iter().all(|s| s.minimized || !s.maximized) && (!up || fills(&at, there[0].area));
            if fine {
                g.doubt = None;
                if up {
                    (g.at, g.area) = (at, there[0].area);
                }
                return true;
            }
            let whole = there.len() == g.ids.len();
            if let Some(me) = g.ids.iter().position(|i| *i == front).filter(|_| whole && up && !there.iter().any(|s| s.maximized)) {
                if let Some(r) = Self::meet(g, &at, me) {
                    g.quiet = Some(now + QUIET);
                    out.push(Do::Place(front, r));
                    return true;
                }
            }
            let since = *g.doubt.get_or_insert(now);
            g.quiet.is_some() || now - since < if whole { MOVED } else { GONE }
        });

        let mut screens: Vec<isize> = all.iter().map(|s| s.monitor).collect();
        screens.sort_unstable();
        screens.dedup();
        for m in screens {
            let on: Vec<&Seen> = all.iter().filter(|s| s.monitor == m && !s.minimized).collect();
            let Some(new) = found(&on) else { continue };
            let same = |g: &Group| g.ids.len() == new.ids.len() && g.ids.iter().all(|i| new.ids.contains(i));
            match self.groups.iter_mut().find(|g| same(g)) {
                // They may have changed places.
                Some(g) if g.ids != new.ids => (g.ids, g.at, g.down) = (new.ids, new.at, new.down),
                Some(_) => {}
                None => {
                    // A window that only comes to the front of one of them leaves them as they are. One that was just
                    // put next to the other takes the place.
                    let put = |id: &isize| self.known.get(id).and_then(|k| k.moved).is_some_and(|t| now - t < RECENT);
                    let torn = |g: &Group| g.ids.iter().any(|i| new.ids.contains(i));
                    if self.groups.iter().any(|g| torn(g) && !new.ids.iter().any(|i| !g.ids.contains(i) && put(i))) {
                        continue;
                    }
                    self.groups.retain(|g| !torn(g));
                    // Just put next to each other: there is nothing to bring forward.
                    self.groups.push(Group { quiet: Some(now), ..new });
                }
            }
        }

        let was = self.front;
        if front != 0 {
            self.front = front;
        }
        for g in &mut self.groups {
            let down: Vec<bool> = g.ids.iter().map(|i| get(i).is_none_or(|s| s.minimized)).collect();
            let went = down.iter().zip(&g.down).any(|(now, was)| *now && !was);
            // Without the others, whoever has the keyboard: that may take a moment.
            let rose = g.ids.iter().zip(down.iter().zip(&g.down)).filter(|x| !*x.1 .0 && *x.1 .1).map(|x| *x.0).next().filter(|_| down.contains(&true));
            g.down = down;
            if g.quiet.is_some() || g.doubt.is_some() || g.ids.iter().any(|i| get(i).is_none()) {
                continue;
            }
            let up: Vec<isize> = g.ids.iter().zip(&g.down).filter(|x| !x.1).map(|x| *x.0).collect();
            if went {
                // This comes first: Windows gives the keyboard to the other one, which must not bring this one back.
                if !up.is_empty() {
                    g.quiet = Some(now + QUIET);
                    out.push(Do::Minimize(up));
                }
            } else if let Some(first) = rose.or((front != was && g.ids.contains(&front) && !g.ids.contains(&was)).then_some(front)) {
                g.quiet = Some(now + QUIET);
                out.push(Do::Raise(first, g.ids.iter().copied().filter(|i| *i != first).collect()));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect;
    const AREA: Rect = Rect { x: 0.0, y: 0.0, w: 2560.0, h: 1364.0 };
    fn win(id: isize, x: f32, w: f32) -> Seen {
        Seen { id, monitor: 1, at: rect(x, 0.0, w, 1364.0), area: AREA, minimized: false, maximized: false }
    }
    fn down(s: Seen) -> Seen {
        Seen { minimized: true, ..s }
    }
    fn float(id: isize, at: Rect) -> Seen {
        Seen { at, ..win(id, 0.0, 0.0) }
    }
    fn later(t: Instant, ms: u64) -> Instant {
        t + Duration::from_millis(ms)
    }
    /// Two next to each other, a third behind them, and enough time for everything to settle.
    fn two() -> (Pairs, [Seen; 3], Instant) {
        let (a, b, c) = (win(1, 0.0, 1280.0), win(2, 1281.0, 1279.0), float(3, rect(300.0, 200.0, 900.0, 700.0)));
        let (mut p, t) = (Pairs::default(), Instant::now());
        assert_eq!(p.look(&[a.clone(), b.clone(), c.clone()], 1, false, t), []);
        assert_eq!(p.of(2).unwrap().ids, [1, 2]);
        (p, [a, b, c], t)
    }

    #[test]
    fn two_halves_belong_together() {
        let (p, ..) = two();
        assert_eq!((p.others(1), p.others(2), p.others(3)), (vec![2], vec![1], vec![]));
        assert_eq!(p.heads(&[2, 3, 1]), [2, 3]);
    }
    #[test]
    fn only_what_fills_the_screen_does() {
        let t = Instant::now();
        let ids = |v: &[Seen]| {
            let mut p = Pairs::default();
            p.look(v, 0, false, t);
            p.groups.first().map(|g| g.ids.clone())
        };
        let (a, b) = (win(1, 0.0, 1280.0), win(2, 1280.0, 1280.0));
        assert_eq!(ids(&[a.clone()]), None);
        assert_eq!(ids(&[a.clone(), win(2, 1700.0, 860.0)]), None, "a gap");
        assert_eq!(ids(&[a.clone(), win(2, 640.0, 1920.0)]), None, "one over the other");
        assert_eq!(ids(&[win(1, 0.0, 1000.0), win(2, 940.0, 1620.0)]), Some(vec![1, 2]), "one that does not get narrow enough");
        assert_eq!(ids(&[b.clone(), a.clone()]), Some(vec![1, 2]), "from left to right");
        assert_eq!(ids(&[win(1, 0.0, 850.0), win(2, 850.0, 860.0), win(3, 1710.0, 850.0)]), Some(vec![1, 2, 3]));
        let corner = |id, y| float(id, rect(1280.0, y, 1280.0, 682.0));
        assert_eq!(ids(&[a.clone(), corner(2, 0.0), corner(3, 682.0)]), Some(vec![1, 2, 3]));
        assert_eq!(ids(&[Seen { maximized: true, ..win(9, 0.0, 2560.0) }, a.clone(), b.clone()]), None, "nobody sees them");
        assert_eq!(ids(&[win(3, 1280.0, 1280.0), b.clone(), a.clone()]), Some(vec![1, 3]), "the one in front");
        assert_eq!(ids(&[a.clone(), Seen { monitor: 2, ..b.clone() }]), None);
        assert_eq!(ids(&[a.clone(), down(b.clone())]), None);
        assert_eq!(ids(&[float(9, rect(900.0, 500.0, 300.0, 300.0)), a.clone(), b.clone()]), Some(vec![1, 2]), "something small in front");
        assert_eq!(ids(&[float(9, rect(100.0, 60.0, 1100.0, 1200.0)), a, b]), None, "something big in front");
    }
    #[test]
    fn they_go_away_together() {
        let (mut p, [a, b, c], t) = two();
        let t = later(t, 1000);
        // The keyboard goes to the other one, as Windows does it.
        assert_eq!(p.look(&[b.clone(), c.clone(), down(a.clone())], 2, false, t), [Do::Minimize(vec![2])]);
        assert_eq!(p.look(&[b.clone(), c.clone(), down(a.clone())], 2, false, later(t, 50)), [], "on its way");
        let both = [c.clone(), down(b.clone()), down(a.clone())];
        assert_eq!(p.look(&both, 3, false, later(t, 100)), []);
        assert_eq!(p.look(&both, 3, false, later(t, 900)), []);
        // And come back together.
        let t = later(t, 2000);
        assert_eq!(p.look(&[b.clone(), c.clone(), down(a.clone())], 2, false, t), [Do::Raise(2, vec![1])]);
        assert_eq!(p.look(&[b.clone(), a.clone(), c.clone()], 1, false, later(t, 100)), []);
        assert_eq!(p.look(&[b, a, c], 2, false, later(t, 900)), [], "from one to the other");
    }
    #[test]
    fn they_come_back_when_nothing_else_is_there() {
        let (mut p, [a, b, _], t) = two();
        let both = [down(a.clone()), down(b.clone())];
        assert_eq!(p.look(&[b.clone(), down(a.clone())], 2, false, later(t, 1000)), [Do::Minimize(vec![2])]);
        p.look(&both, 0, false, later(t, 2000));
        assert_eq!(p.look(&[b.clone(), down(a.clone())], 0, false, later(t, 3000)), [Do::Raise(2, vec![1])]);
        // One that may not be brought back is not asked again and again.
        for ms in [3700, 4400] {
            assert_eq!(p.look(&[b.clone(), down(a.clone())], 2, false, later(t, ms)), []);
        }
    }
    #[test]
    fn they_come_to_the_front_together() {
        let (mut p, [a, b, c], t) = two();
        assert_eq!(p.look(&[c.clone(), a.clone(), b.clone()], 3, false, later(t, 1000)), []);
        assert_eq!(p.look(&[a.clone(), c.clone(), b.clone()], 1, false, later(t, 2000)), [Do::Raise(1, vec![2])]);
        // Unless that was us.
        assert_eq!(p.look(&[c.clone(), a.clone(), b.clone()], 3, false, later(t, 3000)), []);
        p.hush(1, later(t, 3990));
        assert!(p.unsure());
        assert_eq!(p.look(&[a, c, b], 1, false, later(t, 4000)), []);
    }
    #[test]
    fn moving_one_away_parts_them() {
        let (mut p, [a, b, c], t) = two();
        let away = float(1, rect(200.0, 100.0, 1000.0, 800.0));
        p.look(&[away.clone(), b.clone(), c.clone()], 1, false, later(t, 1000));
        assert!(p.of(2).is_some() && p.unsure(), "it may be on its way");
        p.look(&[a.clone(), b.clone(), c.clone()], 1, false, later(t, 1400));
        assert!(p.of(2).is_some() && !p.unsure());
        for ms in [2000, 2050] {
            p.look(&[away.clone(), b.clone(), c.clone()], 1, false, later(t, ms));
        }
        assert!(p.of(2).is_some(), "however often one looks");
        for ms in [2000, 2600] {
            p.look(&[away.clone(), b.clone(), c.clone()], 1, false, later(t, ms));
        }
        assert!(p.of(2).is_none());
        // The same with one that is closed, or fills the screen.
        for v in [vec![b.clone(), c.clone()], vec![Seen { maximized: true, ..a.clone() }, b.clone(), c.clone()]] {
            let (mut p, _, t) = two();
            for ms in [1000, 5000] {
                assert_eq!(p.look(&v, v[0].id, false, later(t, ms)), []);
            }
            assert!(p.of(2).is_none());
        }
        // Moving the border between them does not.
        let (mut p, _, t) = two();
        p.look(&[win(1, 0.0, 1700.0), win(2, 1700.0, 860.0)], 1, false, later(t, 1000));
        assert_eq!(p.of(1).unwrap().at[1].w, 860.0);
    }
    #[test]
    fn another_neighbour_takes_the_place() {
        let (mut p, [a, b, _], t) = two();
        // It was there all the time, was clicked on the bar, and lies over the right half now.
        let over = win(4, 1280.0, 1280.0);
        let there = [a.clone(), b.clone(), over.clone()];
        p.look(&there, 1, false, later(t, 1000));
        for ms in [2000, 2700, 9000] {
            assert_eq!(p.look(&[over.clone(), a.clone(), b.clone()], 4, false, later(t, ms)), []);
        }
        assert_eq!((p.others(4), p.others(2)), (vec![], vec![1]));
        assert_eq!(p.look(&[a.clone(), over.clone(), b.clone()], 1, false, later(t, 9500)), [Do::Raise(1, vec![2])]);
        // Nor does it when it was minimised, wherever it is for a moment on its way up.
        p.look(&[a.clone(), b.clone(), down(over.clone())], 1, false, later(t, 11000));
        p.look(&[float(4, rect(1300.0, 40.0, 1200.0, 1000.0)), a.clone(), b.clone()], 4, false, later(t, 12000));
        p.look(&[over.clone(), a.clone(), b.clone()], 4, false, later(t, 12100));
        p.look(&[over.clone(), a.clone(), b.clone()], 4, false, later(t, 13000));
        assert_eq!(p.others(1), [2]);
        // But when somebody puts it there.
        p.look(&[float(4, rect(300.0, 40.0, 1200.0, 1000.0)), a.clone(), b.clone()], 4, false, later(t, 20000));
        p.look(&[over, a, b], 4, false, later(t, 21000));
        assert_eq!((p.others(4), p.others(2)), (vec![1], vec![]));
    }
    #[test]
    fn the_border_between_them_can_be_dragged() {
        let (mut p, [a, b, c], t) = two();
        let wide = win(1, 0.0, 1700.0);
        assert_eq!(p.stretch(1, wide.at), [(2, rect(1701.0, 0.0, 859.0, 1364.0))]);
        assert_eq!(p.stretch(2, rect(900.0, 0.0, 1660.0, 1364.0)), [(1, rect(0.0, 0.0, 899.0, 1364.0))]);
        assert_eq!(p.stretch(1, rect(0.0, 0.0, 2500.0, 1364.0))[0].1.w, 200.0);
        assert_eq!(p.stretch(1, rect(300.0, 0.0, 1280.0, 1364.0)), [], "moved, not resized");
        // Nothing is said about them while that goes on, however long it takes.
        for ms in [1000, 3000, 9000] {
            assert_eq!(p.look(&[wide.clone(), b.clone(), c.clone()], 1, true, later(t, ms)), []);
        }
        p.look(&[wide, win(2, 1701.0, 859.0), c.clone()], 1, false, later(t, 9100));
        assert_eq!(p.of(1).unwrap().at[0].w, 1700.0);
        // The other one stops at some point.
        let (far, stuck) = (win(1, 0.0, 2300.0), win(2, 1960.0, 600.0));
        assert_eq!(p.look(&[far, stuck.clone(), c.clone()], 1, false, later(t, 9200)), [Do::Place(1, rect(0.0, 0.0, 1960.0, 1364.0))]);
        p.look(&[win(1, 0.0, 1960.0), stuck, c], 1, false, later(t, 9400));
        assert_eq!((p.of(1).unwrap().at[0].w, a.at.w), (1960.0, 1280.0));
        // Three of them: the border goes all the way down.
        let mut p = Pairs::default();
        let corner = |id, y| float(id, rect(1280.0, y, 1280.0, 682.0));
        p.look(&[win(1, 0.0, 1280.0), corner(2, 0.0), corner(3, 682.0)], 1, false, t);
        assert_eq!(p.stretch(2, rect(1000.0, 0.0, 1560.0, 682.0)), [(1, rect(0.0, 0.0, 1000.0, 1364.0)), (3, rect(1000.0, 682.0, 1560.0, 682.0))]);
    }
    #[test]
    fn the_switcher_goes_by_use() {
        let (p, ..) = two();
        // 3 lies on top of everything, 4 was used last, and before that one of the two.
        let all = [(3, false), (4, false), (1, false), (5, false), (2, false), (6, true)];
        assert_eq!(by_use(&all, &[4, 2, 6, 5, 1], &p), [4, 2, 5, 3, 6]);
        assert_eq!(by_use(&all, &[], &Pairs::default()), [3, 4, 1, 5, 2, 6]);
    }
    #[test]
    fn another_desktop_does_not_part_them() {
        let (mut p, [a, b, c], t) = two();
        for ms in [1000, 2000, 3000] {
            assert_eq!(p.look(std::slice::from_ref(&c), 3, false, later(t, ms)), []);
        }
        p.look(&[a, b, c], 1, false, later(t, 4000));
        assert_eq!(p.others(1), [2]);
    }
}
