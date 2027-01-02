//! What a key does in a menu whose lines have letters, as the Win+X menu does. Nothing is kept between keys: a sequence like
//! U, U is one letter in one menu and then one in the next, so it needs no time limit and no memory of what was typed.

/// A line that can be chosen.
#[derive(Clone, Copy)]
pub struct Line {
    /// The capital letter that chooses it.
    pub letter: Option<char>,
    /// It leads into a submenu.
    pub leads_down: bool,
}

/// The keys that mean something here. Left and right are turned already where text runs from right to left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    /// A to Z, as a capital.
    Letter(char),
    /// Enter or space.
    Enter,
    Left,
    Right,
    /// To the first line.
    Home,
    /// To the last one.
    End,
    Escape,
}

#[derive(Clone, Copy, Debug)]
pub struct Stroke {
    pub press: Press,
    /// The key has been down for a while and repeats.
    pub held: bool,
    /// Ctrl or Alt is down with it.
    pub chord: bool,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Do what this line does. Only lines that can be chosen are counted.
    Choose(usize),
    /// Move the focus to this line, and no more.
    Focus(usize),
    /// A letter that no line has. The key is taken, and the menu says so.
    Wrong,
    /// One level up.
    Back,
    /// The key is taken, and nothing happens.
    Nothing,
}

/// `focus`: the line that the arrows are on. `nested`: there is a menu to go back to. `None`: the key is handled as in any
/// other menu.
pub fn decide(lines: &[Line], focus: Option<usize>, nested: bool, s: Stroke) -> Option<Outcome> {
    match s.press {
        // A letter that repeats must not go on into the submenu: U held down would shut down.
        Press::Letter(_) if s.held || s.chord => Some(Outcome::Nothing),
        Press::Letter(c) => Some(lines.iter().position(|l| l.letter == Some(c)).map_or(Outcome::Wrong, Outcome::Choose)),
        // Nor may Enter, which lands on the first line of the submenu that it opens. With Alt or Ctrl it is a shortcut of
        // something else, such as Alt+Space.
        Press::Enter => Some(focus.filter(|f| !s.held && !s.chord && *f < lines.len()).map_or(Outcome::Nothing, Outcome::Choose)),
        Press::Right => focus.filter(|f| lines.get(*f).is_some_and(|l| l.leads_down)).map(Outcome::Choose),
        Press::Home | Press::End if lines.is_empty() => Some(Outcome::Nothing),
        Press::Home => Some(Outcome::Focus(0)),
        Press::End => Some(Outcome::Focus(lines.len() - 1)),
        Press::Left | Press::Escape if nested => Some(Outcome::Back),
        Press::Left | Press::Escape => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: [Line; 3] = [Line { letter: Some('T'), leads_down: false }, Line { letter: Some('U'), leads_down: true }, Line { letter: None, leads_down: false }];

    fn press(press: Press) -> Stroke {
        Stroke { press, held: false, chord: false }
    }

    #[test]
    fn a_letter_chooses_its_line_and_no_other() {
        let at = |c| decide(&LINES, Some(2), false, press(Press::Letter(c)));
        assert_eq!(at('T'), Some(Outcome::Choose(0)));
        assert_eq!(at('U'), Some(Outcome::Choose(1)));
        assert_eq!(at('Z'), Some(Outcome::Wrong), "a wrong one is taken, and chooses nothing");
    }
    #[test]
    fn a_held_or_chorded_key_chooses_nothing() {
        for s in [
            Stroke { held: true, ..press(Press::Letter('U')) },
            Stroke { chord: true, ..press(Press::Letter('U')) },
            Stroke { held: true, ..press(Press::Enter) },
            Stroke { chord: true, ..press(Press::Enter) },
        ] {
            assert_eq!(decide(&LINES, Some(1), false, s), Some(Outcome::Nothing), "{s:?}");
        }
    }
    #[test]
    fn enter_needs_a_line_with_the_focus() {
        assert_eq!(decide(&LINES, Some(2), false, press(Press::Enter)), Some(Outcome::Choose(2)));
        assert_eq!(decide(&LINES, None, false, press(Press::Enter)), Some(Outcome::Nothing));
        assert_eq!(decide(&LINES, Some(3), false, press(Press::Enter)), Some(Outcome::Nothing), "the line is gone");
    }
    #[test]
    fn right_goes_down_only_where_there_is_a_submenu() {
        assert_eq!(decide(&LINES, Some(1), false, press(Press::Right)), Some(Outcome::Choose(1)));
        for focus in [None, Some(0), Some(9)] {
            assert_eq!(decide(&LINES, focus, false, press(Press::Right)), None, "{focus:?}");
        }
    }
    #[test]
    fn home_and_end_move_and_choose_nothing() {
        assert_eq!(decide(&LINES, Some(1), false, press(Press::Home)), Some(Outcome::Focus(0)));
        assert_eq!(decide(&LINES, None, true, press(Press::End)), Some(Outcome::Focus(2)));
        assert_eq!(decide(&[], None, false, press(Press::End)), Some(Outcome::Nothing));
    }
    #[test]
    fn left_and_escape_go_up_only_from_a_submenu() {
        for p in [Press::Left, Press::Escape] {
            assert_eq!(decide(&LINES, None, true, press(p)), Some(Outcome::Back));
            assert_eq!(decide(&LINES, None, false, press(p)), None, "left to what a menu does anyway");
        }
    }
}
