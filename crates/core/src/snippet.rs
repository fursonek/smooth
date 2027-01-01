//! A text that is kept for good can have blanks: `Hello, it is {date}`. They are filled in when it is pasted.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blank {
    Date,
    Time,
    Weekday,
    /// The text that was copied last.
    Clipboard,
}
const BLANKS: [(&str, Blank); 4] = [("{date}", Blank::Date), ("{time}", Blank::Time), ("{weekday}", Blank::Weekday), ("{clipboard}", Blank::Clipboard)];

/// The first blank in a text: where it is, and how long.
fn next(text: &str) -> Option<(usize, usize, Blank)> {
    // Written by hand, so capitals do not matter.
    text.match_indices('{').find_map(|(at, _)| BLANKS.iter().find(|(name, _)| text.get(at..at + name.len()).is_some_and(|t| t.eq_ignore_ascii_case(name))).map(|(name, b)| (at, name.len(), *b)))
}

/// The text with its blanks filled in; `None` if it has none. What is put in is not looked at again, whatever it says.
pub fn filled(text: &str, mut with: impl FnMut(Blank) -> String) -> Option<String> {
    let (mut out, mut rest) = (String::new(), text);
    next(text)?;
    while let Some((at, n, b)) = next(rest) {
        out += &rest[..at];
        out += &with(b);
        rest = &rest[at + n..];
    }
    Some(out + rest)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(t: &str) -> Option<String> {
        filled(t, |b| match b {
            Blank::Date => "24.12.2026".into(),
            Blank::Time => "9:05".into(),
            Blank::Weekday => "Thursday".into(),
            Blank::Clipboard => "{date} {x}".into(),
        })
    }
    #[test]
    fn blanks_are_filled_once() {
        assert_eq!(of("On {date} at {Time}.").as_deref(), Some("On 24.12.2026 at 9:05."));
        assert_eq!(of("{weekday}{weekday}").as_deref(), Some("ThursdayThursday"));
        assert_eq!(of("> {clipboard} <").as_deref(), Some("> {date} {x} <"), "what was copied stays as it is");
        assert_eq!(of("{{date}} ř{").as_deref(), Some("{24.12.2026} ř{"));
    }
    #[test]
    fn other_braces_are_ordinary_text() {
        assert_eq!(["", "date", "{}", "{dat", "{ date }", "fn main() { x }", "{ř}"].map(of), [const { None }; 7]);
    }
}
