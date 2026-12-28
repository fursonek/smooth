//! Only the search, floating in the middle of the screen: a field, and below it as soon as something is typed the
//! results, or the card of a word after a slash (`cards.rs`).
use super::start::{hints, list, rows, ROW, ROWS};
use super::{cards, clips};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_core::slash::{typed, Typed, Word};

pub const W: f32 = 680.0;
const FIELD: f32 = 64.0;
pub const PAD: f32 = 12.0;
/// Below the results: a gap, the keys, and the edge.
const FOOT: f32 = 10.0 + 20.0 + 16.0;
/// What a card may take before it scrolls, and the list of what was copied, which always does.
const CARD: f32 = 470.0;
const CLIPS: f32 = 462.0;
/// With as many results as there is room for.
pub const FULL: f32 = FIELD + ROWS as f32 * ROW + FOOT;

/// The view a word shows. Settings and agents are lists of results, and the other words do something.
fn view(w: Word) -> Option<What> {
    Some(match w {
        Word::Music => What::Part(Part::Music),
        Word::Sound => What::Quick(Quick::Sound),
        Word::Weather => What::Weather,
        Word::Calendar => What::Part(Part::Calendar),
        Word::Todo => What::Part(Part::Todo),
        Word::Timer => What::Part(Part::Timer),
        Word::Notes => What::Part(Part::Notes),
        Word::Clips => What::Clips,
        Word::Limits => What::Widget(Island::Ai),
        Word::Github => What::Widget(Island::Github),
        Word::ScreenTime => What::Widget(Island::ScreenTime),
        Word::Quick => What::Quick(Quick::Main),
        Word::Wifi => What::Quick(Quick::Wifi),
        Word::Bluetooth => What::Quick(Quick::Bluetooth),
        Word::Power => What::Quick(Quick::Power),
        Word::Cpu => What::Widget(Island::Cpu),
        Word::Memory => What::Widget(Island::Memory),
        Word::Disks => What::Widget(Island::Disk),
        Word::Network => What::Widget(Island::Network),
        Word::Tray => What::Quick(Quick::Tray),
        Word::Wallpaper => What::Widget(Island::Wallpaper),
        _ => return None,
    })
}
/// The card for what is in the search field.
pub fn card(query: &str) -> Option<What> {
    match typed(query)? {
        Typed::Word(w, _) => view(w),
        Typed::Part(_) => None,
    }
}
/// The word whose card is this view, so that a way to it stays in the box.
pub fn word_of(w: &What) -> Option<Word> {
    smooth_core::slash::ALL.iter().map(|e| e.is).find(|x| view(*x).as_ref() == Some(w))
}
/// The card when the panel is the search and it shows one, or else the panel.
pub fn viewing<'a>(st: &'a State, panel: Option<&'a What>) -> Option<&'a What> {
    match panel {
        Some(What::Launcher) => st.card.as_ref().or(panel),
        other => other,
    }
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let w = W.min(ctx.w - 24.0);
    if st.draft(Field::Search).trim().is_empty() {
        return (w, FIELD);
    }
    if let Some(card) = &st.card {
        let rows = st.results.len().min(ROWS) as f32 * ROW;
        let rows = if rows > 0.0 { rows + 6.0 } else { 0.0 };
        return (w, FIELD + rows + if *card == What::Clips { CLIPS } else { cards::height(st, ctx, card).min(CARD) + FOOT });
    }
    // Two rows are enough to say that there is nothing.
    (w, FIELD + st.results.len().clamp(2, ROWS) as f32 * ROW + FOOT)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let top = a.cut_top(FIELD);
    let says = tr("Search, or type / for everything");
    let s = ui.spot(top, says, 28.0, Act::Field(Field::Search));
    s.role = Role::Field;
    s.glow = None;
    let mut q = top.inset(24.0, 0.0);
    ui.p.icon(g::SEARCH, q.cut_left(22.0), 19.0, c.dim);
    q.cut_left(14.0);
    ui.edit(q, Field::Search, says, 20.0);
    if st.draft(Field::Search).trim().is_empty() {
        return;
    }
    if let Some(card) = &st.card {
        let n = st.results.len().min(ROWS);
        let mut a = a.inset(PAD, 0.0);
        a.cut_bottom(16.0);
        if n > 0 {
            list(ui, a.cut_top(n as f32 * ROW));
            a.cut_top(6.0);
        }
        if *card == What::Clips {
            return clips::inside(ui, a, false);
        }
        let foot = a.cut_bottom(20.0).inset(6.0, 0.0);
        a.cut_bottom(10.0);
        let enter = match card {
            _ if n > 0 => Some(tr("Open")),
            What::Part(Part::Music) if st.track.is_some() => Some(tr("Play or pause")),
            _ => None,
        };
        let keys: Vec<_> = enter.map(|e| ("Enter", e)).into_iter().chain([("Tab", tr("Choose")), ("Esc", tr("Close"))]).collect();
        hints(ui, foot, &keys);
        ui.out.body = Some((a, cards::height(st, ui.ctx, card)));
        return;
    }
    let mut a = a.inset(PAD, 0.0);
    a.cut_bottom(16.0);
    let foot = a.cut_bottom(20.0).inset(6.0, 0.0);
    a.cut_bottom(10.0);
    if typed(st.draft(Field::Search)).is_some() {
        hints(ui, foot, &[("Enter", tr("Open")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))]);
    } else {
        hints(ui, foot, &[("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("Shift + Enter", tr("Menu")), ("Esc", tr("Close"))]);
    }
    list(ui, a);
}

/// Only one of the two ever scrolls: the list of words, or the card, which has a row above it at most.
pub fn body(ui: &mut Ui) {
    match &ui.st.card {
        Some(What::Clips) => clips::body(ui),
        Some(card) => cards::draw(ui, card),
        None => rows(ui, ui.p.area()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::slash::ALL;

    #[test]
    fn every_word_that_shows_something_has_a_card_or_a_list() {
        for e in ALL {
            let listed = matches!(e.is, Word::Settings | Word::Agents);
            assert_eq!(view(e.is).is_some(), e.is.shows() && !listed, "{}", e.word);
            assert_eq!(card(&format!("/{} more", e.word)), view(e.is));
            if let Some(v) = view(e.is) {
                assert_eq!(word_of(&v), Some(e.is), "no two words share a view");
            }
        }
        assert_eq!((card("/"), card("/we"), card("w"), card("")), (None, None, None, None));
    }
    #[test]
    fn a_card_is_only_looked_at_while_the_search_is_open() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        assert_eq!(viewing(&st, Some(&What::Launcher)), Some(&What::Launcher));
        st.card = card("/cpu");
        assert_eq!(viewing(&st, Some(&What::Launcher)), Some(&What::Widget(Island::Cpu)));
        // What a card had started stops with these: nothing looks at it any more.
        assert_eq!(viewing(&st, None), None);
        assert_eq!(viewing(&st, Some(&What::Home)), Some(&What::Home));
    }
}
