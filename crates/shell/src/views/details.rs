//! What some pages of quick settings tell: facts under headings.
use crate::ui::*;
use smooth_core::i18n::pair;
use smooth_core::Rect;

const TITLE: f32 = 28.0;
const FACT: f32 = 27.0;
/// above and below the facts
const EDGE: f32 = 8.0;
const GAP: f32 = 8.0;

type Fact = (String, String);

/// facts that belong together
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub title: String,
    /// at the other end of the title
    pub note: String,
    pub facts: Vec<Fact>,
    /// more of them, in a second column
    pub beside: Vec<Fact>,
}
impl Group {
    pub fn new(title: impl Into<String>) -> Group {
        Group { title: title.into(), ..Default::default() }
    }
    pub fn fact(&mut self, what: impl Into<String>, is: impl Into<String>) {
        self.facts.push((what.into(), is.into()));
    }
    fn rows(&self) -> usize {
        self.facts.len().max(self.beside.len())
    }
    fn height(&self) -> f32 {
        let facts = if self.rows() == 0 { 0.0 } else { EDGE * 2.0 + self.rows() as f32 * FACT + GAP };
        let title = if self.title.is_empty() { 0.0 } else { TITLE };
        title + facts
    }
}
pub fn height(all: &[Group]) -> f32 {
    all.iter().map(Group::height).sum()
}

pub fn draw(ui: &mut Ui, mut a: Rect, all: &[Group]) {
    let c = ui.c;
    for g in all {
        if !g.title.is_empty() {
            let mut line = a.cut_top(TITLE).inset(4.0, 0.0);
            if !g.note.is_empty() {
                ui.right(&g.note, line.cut_right(ui.p.measure(&g.note, 12.5, 400) + 1.0), 12.5, 400, c.dim);
            }
            ui.text(&g.title, line, 12.5, 600, c.dim);
        }
        if g.rows() == 0 {
            continue;
        }
        let card = a.cut_top(EDGE * 2.0 + g.rows() as f32 * FACT);
        a.cut_top(GAP);
        ui.card(card);
        let columns = card.inset(14.0, EDGE).columns(if g.beside.is_empty() { 1 } else { 2 }, 24.0);
        for (mut r, facts) in columns.into_iter().zip([&g.facts, &g.beside]) {
            for (what, is) in facts {
                let mut line = r.cut_top(FACT);
                ui.text(what, line.cut_left(ui.p.measure(what, 13.0, 400) + 12.0), 13.0, 400, c.dim);
                let value = || ui.right(is, line, 13.0, 600, c.text);
                // What every language calls the same, such as an address, keeps its digits as well
                if what.is_ascii() {
                    ui.p.verbatim(value)
                } else {
                    value()
                }
            }
        }
        let title: String = [&g.title, &g.note].into_iter().filter(|s| !s.is_empty()).map(|s| format!("{s}. ")).collect();
        let all: Vec<_> = g.facts.iter().chain(&g.beside).map(|(what, is)| pair(what, is)).collect();
        ui.reading(card, &(title + &all.join(", ")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_as_high_as_what_it_tells() {
        let mut g = Group::new("x");
        assert_eq!(height(&[g.clone(), g.clone()]), 2.0 * TITLE);
        g.fact("a", "b");
        let one = height(&[g.clone()]);
        assert_eq!(height(&[Group { title: String::new(), ..g.clone() }]), one - TITLE);
        g.beside = g.facts.clone();
        assert_eq!(height(&[g.clone()]), one, "the second column has room");
        assert_eq!(height(&[Group { beside: vec![Fact::default(); 3], ..g }]), one + 2.0 * FACT);
    }
    #[test]
    fn a_page_ends_where_its_last_fact_does() {
        use crate::ui::tests::{screen, state, Easel};
        let (easel, st) = (Easel::new(), state());
        let mut g = Group::new("Tower");
        (g.note, g.beside) = ("Near".into(), vec![("RSRP".into(), "-80 dBm".into())]);
        g.fact("Bandwidth", "20 MHz");
        let all = [g.clone(), Group { title: String::new(), beside: vec![], ..g }, Group::new("Nothing")];
        let out = easel.draw(&st, screen(1080.0), (352.0, height(&all)), |ui| {
            let a = ui.p.area();
            draw(ui, a, &all)
        });
        let read: Vec<_> = out.spots.iter().map(|s| (s.label.as_str(), s.r.bottom())).collect();
        let first = TITLE + 2.0 * EDGE + FACT;
        assert_eq!(read, [("Tower. Near. Bandwidth: 20 MHz, RSRP: -80 dBm", first), ("Near. Bandwidth: 20 MHz", height(&all) - TITLE - GAP)]);
    }
}
