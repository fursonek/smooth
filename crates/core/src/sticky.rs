//! Sticky notes: what they say, how they look and where they lie.
use serde::{Deserialize, Serialize};

/// Paper, the strip at its top, and ink, as `0xrrggbb`.
pub const PAPERS: [(u32, u32, u32); 6] =
    [(0xfff4b8, 0xffe88a, 0x2b2618), (0xdff4d3, 0xc8eab6, 0x1f2a19), (0xd6eafc, 0xbcdcf8, 0x18242e), (0xfcdde6, 0xf8c5d4, 0x2e1a20), (0xe9e0fa, 0xd9cbf5, 0x241c30), (0x36373d, 0x2b2c31, 0xf2f2f4)];
/// Of a new one, in pixels at 100 %.
pub const SIZE: (i32, i32) = (250, 230);
pub const LEAST: (i32, i32) = (200, 130);
/// How much of a title fits a list.
const TITLE: usize = 40;

/// The edges of a part of the desktop: `left, top, right, bottom`.
pub type Area = (i32, i32, i32, i32);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sticky {
    pub id: u64,
    pub text: String,
    /// Which of the papers.
    pub paper: usize,
    /// Its corner, in pixels of the desktop.
    pub x: i32,
    pub y: i32,
    /// Its size, in pixels at 100 %.
    pub w: i32,
    pub h: i32,
    /// On the desktop, or put away.
    pub shown: bool,
    pub on_top: bool,
}
impl Default for Sticky {
    fn default() -> Self {
        Sticky { id: 0, text: String::new(), paper: 0, x: 0, y: 0, w: SIZE.0, h: SIZE.1, shown: true, on_top: false }
    }
}
impl Sticky {
    pub fn blank(&self) -> bool {
        self.text.trim().is_empty()
    }
    /// Its first line that says something.
    pub fn title(&self) -> Option<String> {
        let line = self.text.lines().map(str::trim).find(|l| !l.is_empty())?;
        Some(if line.chars().count() > TITLE { line.chars().take(TITLE - 1).collect::<String>().trim_end().to_string() + "…" } else { line.into() })
    }
    pub fn colours(&self) -> (u32, u32, u32) {
        PAPERS[self.paper % PAPERS.len()]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Stickies(pub Vec<Sticky>);

impl Stickies {
    pub fn get(&self, id: u64) -> Option<&Sticky> {
        self.0.iter().find(|n| n.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Sticky> {
        self.0.iter_mut().find(|n| n.id == id)
    }
    /// A new one near the corner of this area, not right on top of another. It has the colour of the last one.
    pub fn add(&mut self, area: Area, scale: f32) -> u64 {
        let px = |v: i32| (v as f32 * scale).round() as i32;
        let step = px(30);
        let first = (area.2 - px(SIZE.0) - px(40), area.1 + px(90));
        let taken = |x: i32, y: i32| self.0.iter().any(|n| n.shown && (n.x - x).abs() < step / 2 && (n.y - y).abs() < step / 2);
        let (mut x, mut y) = first;
        while taken(x, y) && x - step > area.0 && y + step + px(SIZE.1) < area.3 {
            (x, y) = (x - step, y + step);
        }
        let (x, y) = (x.max(area.0), y.max(area.1));
        let id = self.0.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        let paper = self.0.last().map_or(0, |n| n.paper);
        self.0.push(Sticky { id, paper, x, y, ..Default::default() });
        id
    }
    pub fn remove(&mut self, id: u64) {
        self.0.retain(|n| n.id != id);
    }
    /// Off the desktop. One that says nothing is not worth keeping.
    pub fn put_away(&mut self, id: u64) {
        if let Some(n) = self.get_mut(id) {
            n.shown = false;
        }
        self.0.retain(|n| n.id != id || !n.blank());
    }
}

/// Where a note goes so that it can be reached: a screen may be gone since, or smaller. `strip` is the height of what it is held by.
pub fn fit(at: (i32, i32), size: (i32, i32), strip: i32, area: Area) -> (i32, i32) {
    let (l, t, r, b) = area;
    let seen = (at.0 + size.0).min(r) - at.0.max(l);
    if seen >= size.0 / 3 && at.1 >= t && at.1 + strip <= b {
        return at;
    }
    (at.0.min(r - size.0).max(l), at.1.min(b - size.1).max(t))
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Area = (0, 0, 1920, 1040);

    #[test]
    fn the_title_is_the_first_line_with_words() {
        let n = |t: &str| Sticky { text: t.into(), ..Default::default() }.title();
        assert_eq!(n("\n  \n  Milk \nBread"), Some("Milk".into()));
        assert_eq!((n(""), n(" \n\t")), (None, None));
        let long = n(&"ż".repeat(90)).unwrap();
        assert_eq!((long.chars().count(), long.ends_with('…')), (TITLE, true));
    }
    #[test]
    fn new_notes_do_not_cover_each_other() {
        let mut s = Stickies::default();
        for _ in 0..12 {
            s.add(SCREEN, 1.25);
        }
        let mut ids: Vec<_> = s.0.iter().map(|n| n.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), 12);
        assert!(s.0[..8].iter().enumerate().all(|(i, a)| s.0[..i].iter().all(|b| (a.x, a.y) != (b.x, b.y))));
        assert!(s.0.iter().all(|n| n.x >= 0 && n.y >= 0 && n.x < 1920 && n.y < 1040));
        // Even where there is no room at all.
        let id = s.add((0, 0, 100, 100), 1.0);
        assert!(s.get(id).is_some_and(|n| n.x >= 0));
    }
    #[test]
    fn putting_away_keeps_what_was_written() {
        let mut s = Stickies::default();
        let (a, b) = (s.add(SCREEN, 1.0), s.add(SCREEN, 1.0));
        s.get_mut(a).unwrap().text = "Call Ola".into();
        s.put_away(a);
        s.put_away(b);
        assert_eq!(s.0.iter().map(|n| (n.id, n.shown)).collect::<Vec<_>>(), [(a, false)]);
        s.remove(a);
        assert!(s.0.is_empty());
    }
    #[test]
    fn a_note_is_never_out_of_reach() {
        let size = (250, 230);
        assert_eq!(fit((100, 100), size, 32, SCREEN), (100, 100));
        // Partly over the side is how somebody left it.
        assert_eq!(fit((-100, 100), size, 32, SCREEN), (-100, 100));
        assert_eq!(fit((1850, 1000), size, 32, SCREEN), (1670, 1040 - 230));
        assert_eq!(fit((4000, -900), size, 32, SCREEN), (1670, 0));
        assert_eq!(fit((10, 10), size, 32, (0, 0, 100, 100)), (10, 10));
    }
    #[test]
    fn they_survive_a_file() {
        let mut s = Stickies::default();
        let id = s.add(SCREEN, 1.0);
        s.get_mut(id).unwrap().text = "Zażółć\n\"gęślą\" 🐸".into();
        let t = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Stickies>(&t).unwrap(), s);
        // From another version: what is missing gets a sensible value, a paper it does not know another colour.
        let old: Stickies = serde_json::from_str(r#"[{"id":3,"text":"x","paper":77}]"#).unwrap();
        assert_eq!((old.0[0].w, old.0[0].shown, old.0[0].colours()), (SIZE.0, true, PAPERS[77 % 6]));
    }
}
