//! Which output a program plays through: how Windows writes it down, and how the helper that asks Windows tells us.

const START: &str = r"\\?\SWD#MMDEVAPI#";
const END: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";
/// Stands before the answer, so that nothing at all is not taken for one.
const SAYS: &str = "output=";
const GONE: &str = "gone";

/// A question about a program: which output was chosen for it, or with `to` choose one first; empty for none in particular.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub exe: String,
    pub to: Option<String>,
}
impl Ask {
    /// Whether one that was asked later makes this one pointless. A choice is only undone by another choice.
    pub fn outdated(&self, later: &[Ask]) -> bool {
        later.iter().any(|l| l.exe == self.exe && (l.to.is_some() || self.to.is_none()))
    }
}
/// What the helper found out.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The id of the chosen output, empty if none was chosen.
    Output(String),
    /// The program has ended.
    Gone,
}

/// The name Windows wants for an output, empty for none in particular.
pub fn path(id: &str) -> String {
    if id.is_empty() {
        String::new()
    } else {
        format!("{START}{id}{END}")
    }
}
/// The id of the output with that name.
pub fn id(path: &str) -> &str {
    let id = path.strip_prefix(START).unwrap_or(path);
    id.strip_suffix(END).unwrap_or(id)
}

pub fn say(answer: &Answer) -> String {
    match answer {
        Answer::Output(id) => format!("{SAYS}{id}"),
        Answer::Gone => GONE.into(),
    }
}
/// `None`: the helper did not get that far.
pub fn heard(text: &str) -> Option<Answer> {
    text.lines().find_map(|l| match l.trim() {
        GONE => Some(Answer::Gone),
        l => l.strip_prefix(SAYS).map(|id| Answer::Output(id.into())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_output_keeps_its_id_on_the_way_to_windows_and_back() {
        let speakers = "{0.0.0.00000000}.{6f1d3e2a-0000-4000-8000-000000000001}";
        assert_eq!(path(speakers), format!(r"\\?\SWD#MMDEVAPI#{speakers}#{{e6327cad-dcec-4949-ae8a-991e976a79d2}}"));
        assert_eq!(id(&path(speakers)), speakers);
        assert_eq!((path("").as_str(), id("")), ("", ""));
    }
    #[test]
    fn a_helper_that_ended_early_is_not_an_answer() {
        for answer in [Answer::Output("a".into()), Answer::Output(String::new()), Answer::Gone] {
            assert_eq!(heard(&format!("{}\r\n", say(&answer))), Some(answer));
        }
        assert_eq!(heard(""), None);
        assert_eq!(heard("something else\n"), None);
    }
    #[test]
    fn only_the_last_choice_for_a_program_counts() {
        let look = |exe: &str| Ask { exe: exe.into(), to: None };
        let choose = |exe: &str, to: &str| Ask { exe: exe.into(), to: Some(to.into()) };
        assert!(choose("a", "speakers").outdated(&[choose("a", "headphones")]));
        assert!(look("a").outdated(&[choose("a", "")]));
        assert!(look("a").outdated(&[look("a")]));
        assert!(!choose("a", "speakers").outdated(&[look("a")]), "looking again does not undo a choice");
        assert!(!choose("a", "speakers").outdated(&[look("b"), choose("b", "")]), "another program");
        assert!(!look("a").outdated(&[]));
    }
}
