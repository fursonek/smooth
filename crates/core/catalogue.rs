// Shared by the build and the standalone translation checker.
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! languages {
    ($($lang:ident => ($tag:literal, $name:literal, $rule:ident)),+ $(,)?) => {
        pub const CATALOGUES: &[(&str, usize)] = &[$(($tag, Plural::$rule.forms())),+];
    };
}
include!("locales.rs");

impl Plural {
    const fn forms(self) -> usize {
        match self {
            Self::Invariant => 1,
            Self::OneOther => 2,
            Self::Polish => 3,
        }
    }
}

fn tokens(mut s: &str) -> Option<Vec<&str>> {
    let mut names = Vec::new();
    while let Some((prefix, rest)) = s.split_once('{') {
        let (name, tail) = rest.split_once('}')?;
        if prefix.contains('}') || name.contains('{') {
            return None;
        }
        names.push(name);
        s = tail;
    }
    names.sort_unstable();
    (!s.contains('}')).then_some(names)
}

fn valid(key: &str, value: &str, forms: usize) -> bool {
    if forms == 0 || key.split('|').count() > Plural::OneOther.forms() {
        return false;
    }
    let count = if key.contains('|') { forms } else { 1 };
    let Some(expected) = tokens(key.split('|').next().unwrap()) else { return false };
    value.split('|').count() == count && key.split('|').chain(value.split('|')).all(|s| !s.trim().is_empty() && tokens(s).as_ref() == Some(&expected))
}

pub fn parse<'a>(file: &Path, source: &'a str, forms: usize, errors: &mut Vec<String>) -> BTreeMap<&'a str, &'a str> {
    let mut entries = BTreeMap::new();
    for (i, line) in source.lines().enumerate() {
        let problem = match line.split_once(" = ") {
            None => "expected key = translation",
            Some((key, value)) if !valid(key, value, forms) => "empty text, wrong plural count or mismatched placeholders",
            Some((key, value)) if entries.insert(key, value).is_some() => "duplicate key",
            _ => continue,
        };
        errors.push(format!("{}:{}: {problem}: {line}", file.display(), i + 1));
    }
    entries
}
