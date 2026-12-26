//! Peeking: while the pointer rests on the preview of a window, the window itself is shown and the
//! others step aside. On the desktop button they all do. This decides which it is, and when.

/// What is looked at while the windows step aside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Window(isize),
    Desktop,
}

/// Where the pointer is, as far as peeking cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// On the preview of a window or a button that belongs to it, or on the desktop button.
    On(Target),
    /// Among the previews, but on none of them.
    Between,
    Elsewhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing changes.
    Keep,
    /// The pointer has to rest there first.
    Wait,
    /// The eye is behind the windows already, so the next thing comes at once.
    Show(Target),
    End,
}

/// What to do about what is `shown` now that the pointer is somewhere new.
pub fn step(shown: Option<Target>, over: Over) -> Step {
    match (shown, over) {
        (Some(a), Over::On(b)) if a == b => Step::Keep,
        (Some(_), Over::On(b)) => Step::Show(b),
        (None, Over::On(_)) => Step::Wait,
        // The gap between two previews is on the way from one to the other.
        (Some(Target::Window(_)), Over::Between) => Step::Keep,
        _ => Step::End,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Target::*;

    #[test]
    fn the_first_window_waits_and_the_next_one_does_not() {
        assert_eq!(step(None, Over::On(Window(1))), Step::Wait);
        assert_eq!(step(Some(Window(1)), Over::On(Window(1))), Step::Keep);
        assert_eq!(step(Some(Window(1)), Over::On(Window(2))), Step::Show(Window(2)));
    }

    #[test]
    fn a_gap_between_previews_keeps_the_window_but_starts_nothing() {
        assert_eq!(step(Some(Window(1)), Over::Between), Step::Keep);
        // A pointer that left a preview before its time is not waited for.
        assert_eq!(step(None, Over::Between), Step::End);
    }

    #[test]
    fn the_desktop_waits_for_the_pointer_and_leaves_with_it() {
        assert_eq!(step(None, Over::On(Desktop)), Step::Wait);
        assert_eq!(step(Some(Desktop), Over::On(Desktop)), Step::Keep);
        assert_eq!(step(Some(Desktop), Over::Between), Step::End);
        assert_eq!(step(Some(Desktop), Over::Elsewhere), Step::End);
    }

    #[test]
    fn it_ends_with_the_previews() {
        assert_eq!(step(Some(Window(1)), Over::Elsewhere), Step::End);
        assert_eq!(step(None, Over::Elsewhere), Step::End);
    }
}
