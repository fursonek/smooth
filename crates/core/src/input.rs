//! The input language of the window in front, as the bar shows it.
//!
//! Windows hides its own indicator with the taskbar, so the bar says the same thing in the
//! same place: a short label, and a click for the next language.

/// The label for one input language. `code` is its three-letter code, as Windows spells it
/// (`ENG`, `JPN`); `ime_open` is whether an input method editor is taking keys, when there
/// is one to ask.
///
/// Japanese is the exception Windows itself makes: the taskbar shows あ while the editor is
/// open and A while it is closed, never JPN. The difference is the whole point of looking.
pub fn label(langid: u16, code: &str, ime_open: Option<bool>) -> String {
    // The low ten bits are the language; the rest is the country and the sort order.
    if langid & 0x3ff == 0x11 {
        match ime_open {
            Some(true) => return "あ".into(),
            Some(false) => return "A".into(),
            None => {}
        }
    }
    code.to_uppercase()
}

/// Whether the label is worth showing at all: with one input language there is nothing to
/// tell apart and nothing to switch to.
pub fn shown(installed: usize) -> bool {
    installed >= 2
}

/// The layout after `current`, wrapping at the end. A current layout that is not in the
/// list (it was removed, or the list is of another kind) starts from the first.
pub fn next<'a, T: PartialEq>(installed: &'a [T], current: &T) -> Option<&'a T> {
    if installed.len() < 2 {
        return None;
    }
    let at = installed.iter().position(|l| l == current).map_or(0, |i| (i + 1) % installed.len());
    Some(&installed[at])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_says_whether_the_editor_is_open() {
        // ja-JP, and the same language with another sort order above the low ten bits.
        assert_eq!(label(0x0411, "jpn", Some(true)), "あ");
        assert_eq!(label(0x0411, "jpn", Some(false)), "A");
        assert_eq!(label(0x8411, "jpn", Some(true)), "あ");
        // Nobody to ask: the code, as for every other language.
        assert_eq!(label(0x0411, "jpn", None), "JPN");
    }

    #[test]
    fn other_languages_show_their_code() {
        assert_eq!(label(0x0409, "eng", None), "ENG");
        assert_eq!(label(0x0415, "pol", Some(true)), "POL");
        assert_eq!(label(0x0412, "kor", Some(false)), "KOR");
    }

    #[test]
    fn one_language_needs_no_label() {
        assert!(!shown(0) && !shown(1) && shown(2) && shown(5));
    }

    #[test]
    fn the_next_layout_wraps() {
        let all = [10, 20, 30];
        assert_eq!(next(&all, &10), Some(&20));
        assert_eq!(next(&all, &30), Some(&10));
        assert_eq!(next(&all, &99), Some(&10));
        assert_eq!(next(&[10], &10), None);
        assert_eq!(next::<i32>(&[], &10), None);
    }
}
