//! What takes up the space of a disk: the largest things in each folder, and where somebody is looking.
use smooth_shapes::Rect;

/// So many things of a folder are told apart. The rest of it is one sum.
pub const MOST: usize = 7;
/// What is smaller than this is only counted. A disk has millions of files, and nobody frees space with these.
const LEAST: u64 = 1 << 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub name: String,
    pub size: u64,
    pub folder: bool,
    /// The largest things in it, the largest first. They may be less than all of it.
    pub inside: Vec<Item>,
}
impl Item {
    /// Which part of the circle each thing inside has, from 0 to 1, and where the rest begins.
    pub fn slices(&self) -> (Vec<(f32, f32)>, f32) {
        let (mut sum, mut from, mut all) = (0u64, 0.0, vec![]);
        for i in &self.inside {
            sum = sum.saturating_add(i.size);
            let to = (sum as f64 / self.size.max(1) as f64).min(1.0) as f32;
            all.push((from, to));
            from = to;
        }
        (all, from)
    }
    /// What is in it besides the things that are told apart.
    pub fn rest(&self) -> u64 {
        self.inside.iter().fold(self.size, |n, i| n.saturating_sub(i.size))
    }
    fn take(&mut self, i: Item) {
        self.size = self.size.saturating_add(i.size);
        if i.size >= LEAST {
            self.inside.push(i);
            // Not after every one, and never more than twice as many as are wanted.
            if self.inside.len() >= MOST * 2 {
                self.trim();
            }
        }
    }
    fn trim(&mut self) {
        self.inside.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
        self.inside.truncate(MOST);
    }
}

/// Adds up a disk while somebody walks through its folders.
pub struct Tally {
    /// The folders one is in, from the outermost.
    open: Vec<Item>,
    /// All that was counted so far.
    pub seen: u64,
}
impl Tally {
    pub fn new(name: &str) -> Self {
        Self { open: vec![Item { name: name.into(), folder: true, ..Default::default() }], seen: 0 }
    }
    /// The name is only asked for when it is going to be kept.
    pub fn file(&mut self, size: u64, name: impl FnOnce() -> String) {
        self.seen = self.seen.saturating_add(size);
        let Some(to) = self.open.last_mut() else { return };
        if size < LEAST {
            to.size = to.size.saturating_add(size);
        } else {
            to.take(Item { name: name(), size, ..Default::default() });
        }
    }
    pub fn enter(&mut self, name: String) {
        self.open.push(Item { name, folder: true, ..Default::default() });
    }
    /// Back to the folder around it. The outermost one stays.
    pub fn leave(&mut self) {
        if self.open.len() < 2 {
            return;
        }
        if let (Some(mut done), Some(to)) = (self.open.pop(), self.open.last_mut()) {
            done.trim();
            to.take(done);
        }
    }
    /// `used`: how much is taken on the whole disk. What nobody let us see belongs to the rest.
    pub fn finish(mut self, used: u64) -> Item {
        while self.open.len() > 1 {
            self.leave();
        }
        let mut all = self.open.pop().unwrap_or_default();
        all.trim();
        all.size = all.size.max(used);
        all
    }
}

/// A disk somebody looks at, and how far into its folders they are.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub letter: char,
    /// How much was counted so far, until `whole` is there.
    pub seen: u64,
    pub whole: Option<Item>,
    path: Vec<usize>,
}
impl Look {
    pub fn new(letter: char) -> Self {
        Self { letter, seen: 0, whole: None, path: vec![] }
    }
    /// The folders on the way, from the disk itself.
    fn way(&self) -> impl Iterator<Item = &Item> {
        let mut at = self.whole.as_ref();
        let mut path = self.path.iter();
        std::iter::from_fn(move || {
            let now = at?;
            at = path.next().and_then(|i| now.inside.get(*i));
            Some(now)
        })
    }
    /// The folder that is shown.
    pub fn here(&self) -> Option<&Item> {
        self.way().last()
    }
    /// Its path.
    pub fn place(&self) -> String {
        let names: Vec<_> = self.way().skip(1).map(|i| i.name.as_str()).collect();
        format!("{}:\\{}", self.letter, names.join("\\"))
    }
    /// The path of something in it.
    pub fn place_of(&self, name: &str) -> String {
        format!("{}\\{name}", self.place().trim_end_matches('\\'))
    }
    pub fn inside(&self) -> bool {
        !self.path.is_empty()
    }
    /// Go into a folder. A file has nothing in it.
    pub fn enter(&mut self, i: usize) {
        if self.here().and_then(|h| h.inside.get(i)).is_some_and(|i| i.folder) {
            self.path.push(i);
        }
    }
    /// Back to the folder around it; `false` when this is the disk itself.
    pub fn leave(&mut self) -> bool {
        self.path.pop().is_some()
    }
}

/// Whether a point is on a slice of the circle that fills `r`. Slices begin at twelve o'clock and go clockwise.
pub fn on_slice(r: Rect, (from, to): (f32, f32), x: f32, y: f32) -> bool {
    let (dx, dy) = (x - r.cx(), y - r.cy());
    let turn = (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0);
    dx.hypot(dy) <= r.w.min(r.h) / 2.0 && (from..to).contains(&turn)
}

#[cfg(test)]
mod tests {
    use super::*;
    const MB: u64 = 1 << 20;

    fn sample() -> Item {
        let mut t = Tally::new("C:");
        t.file(3 * MB, || "page.sys".into());
        t.enter("Games".into());
        t.file(40 * MB, || "level.pak".into());
        t.enter("Saves".into());
        t.file(5 * MB, || "one.sav".into());
        t.leave();
        t.leave();
        t.enter("Small".into());
        t.file(10, || panic!("nobody needs the name of a small one"));
        t.leave();
        t.finish(0)
    }
    #[test]
    fn folders_hold_what_is_in_them() {
        let all = sample();
        assert_eq!(all.size, 48 * MB + 10);
        assert_eq!(all.inside.iter().map(|i| (i.name.as_str(), i.size / MB, i.folder)).collect::<Vec<_>>(), [("Games", 45, true), ("page.sys", 3, false)]);
        assert_eq!(all.inside[0].inside.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["level.pak", "Saves"]);
        assert_eq!(all.rest(), 10, "what is small is still counted");
    }
    #[test]
    fn only_the_largest_are_told_apart() {
        let mut t = Tally::new("C:");
        // Some order in which the largest come neither first nor last.
        for n in (0..100u64).map(|n| n * 37 % 100 + 1) {
            t.file(n * MB, || n.to_string());
        }
        let all = t.finish(0);
        assert_eq!(all.inside.iter().map(|i| i.size / MB).collect::<Vec<_>>(), [100, 99, 98, 97, 96, 95, 94]);
        assert_eq!((all.size, all.rest()), (5050 * MB, (5050 - 679) * MB));
    }
    #[test]
    fn what_nobody_let_us_see_is_in_the_rest() {
        let t = || {
            let mut t = Tally::new("C:");
            t.file(10 * MB, || "a".into());
            t
        };
        assert_eq!(t().finish(25 * MB).rest(), 15 * MB);
        // Files with two names are counted twice, so there may be more than is used.
        assert_eq!(t().finish(5 * MB).size, 10 * MB);
    }
    #[test]
    fn folders_left_open_are_closed_at_the_end() {
        let mut t = Tally::new("C:");
        t.leave();
        t.enter("a".into());
        t.enter("b".into());
        t.file(2 * MB, || "c".into());
        let all = t.finish(0);
        assert_eq!((all.size, all.inside[0].inside[0].name.as_str()), (2 * MB, "b"));
    }
    #[test]
    fn the_slices_go_around_once() {
        let item = |size| Item { size, ..Default::default() };
        let all = Item { size: 8, inside: vec![item(4), item(2)], ..Default::default() };
        assert_eq!(all.slices(), (vec![(0.0, 0.5), (0.5, 0.75)], 0.75));
        assert_eq!(Item::default().slices(), (vec![], 0.0));
    }
    #[test]
    fn one_goes_into_folders_and_back() {
        let mut l = Look::new('C');
        assert!(l.here().is_none());
        l.enter(0);
        assert!(!l.inside(), "there is nothing yet");
        l.whole = Some(sample());
        assert_eq!((l.place().as_str(), l.place_of("page.sys").as_str()), ("C:\\", "C:\\page.sys"));
        l.enter(1);
        assert!(!l.inside(), "a file has nothing in it");
        l.enter(0);
        l.enter(1);
        assert_eq!((l.place().as_str(), l.here().unwrap().name.as_str()), ("C:\\Games\\Saves", "Saves"));
        assert_eq!(l.place_of("one.sav"), "C:\\Games\\Saves\\one.sav");
        assert!(l.leave() && l.leave() && !l.leave());
        assert_eq!(l.here().unwrap().name, "C:");
    }
    #[test]
    fn a_point_is_on_one_slice() {
        let r = smooth_shapes::rect(0.0, 0.0, 100.0, 100.0);
        let on = |x, y| [(0.0, 0.25), (0.25, 0.75), (0.75, 1.0)].map(|s| on_slice(r, s, x, y));
        assert_eq!(on(70.0, 30.0), [true, false, false]);
        assert_eq!(on(50.0, 90.0), [false, true, false]);
        assert_eq!(on(30.0, 30.0), [false, false, true]);
        assert_eq!(on(2.0, 2.0), [false; 3], "the corner is beside the circle");
    }
}
