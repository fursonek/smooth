//! Start → All apps: the letters apps are grouped under, and where each group sits in the list.
use std::collections::BTreeMap;

/// The `#` group followed by `A`–`Z`.
pub const LETTERS: [char; 27] = ['#', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z'];

/// The heading an app with this name belongs to. Accents and case do not matter; anything
/// outside `A`–`Z` (digits, signs, other scripts) goes under `#`.
pub fn letter(name: &str) -> char {
    let Some(first) = name.trim_start().chars().next() else { return '#' };
    let folded = crate::search::fold(first).to_ascii_uppercase();
    if folded.is_ascii_uppercase() {
        folded
    } else {
        '#'
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub letter: char,
    /// Indices into the list given to [`sections`].
    pub apps: Vec<usize>,
}

/// Group app names under their headings. `#` comes first, then letters in order; within a group
/// the original order is kept.
pub fn sections<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<Section> {
    let mut map: BTreeMap<char, Vec<usize>> = BTreeMap::new();
    for (i, name) in names.into_iter().enumerate() {
        map.entry(letter(name)).or_default().push(i);
    }
    map.into_iter().map(|(letter, apps)| Section { letter, apps }).collect()
}

/// The top of each section inside the list, starting at 0. Every section has a heading followed
/// by rows of apps in `cols` columns.
pub fn offsets(sections: &[Section], heading: f32, row: f32, cols: usize) -> Vec<(char, f32)> {
    let cols = cols.max(1);
    let mut y = 0.0;
    sections
        .iter()
        .map(|s| {
            let at = y;
            y += heading + s.apps.len().div_ceil(cols) as f32 * row;
            (s.letter, at)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_fold_case_accents_and_put_the_rest_under_hash() {
        assert_eq!(["Argus", "antigravity", "  Apache", "ÁNYK"].map(letter), ['A'; 4]);
        assert_eq!(["7-Zip", "360压缩", "微信", "", "  "].map(letter), ['#'; 5]);
        assert_eq!(letter("Zoom"), 'Z');
    }

    #[test]
    fn sections_keep_order_with_hash_first() {
        let names = ["Zoom", "7-Zip", "Argus", "微信", "Apple", "Beta"];
        let got = sections(names);
        assert_eq!(got.iter().map(|s| s.letter).collect::<Vec<_>>(), ['#', 'A', 'B', 'Z']);
        assert_eq!(got[0].apps, vec![1, 3]);
        assert_eq!(got[1].apps, vec![2, 4]);
        assert_eq!(got[2].apps, vec![5]);
        assert_eq!(got[3].apps, vec![0]);
    }

    #[test]
    fn offsets_follow_headings_and_columns() {
        let list = sections(["Argus", "Apple", "Apex", "Beta", "7-Zip"]);
        let one = offsets(&list, 32.0, 40.0, 1);
        assert_eq!(one, vec![('#', 0.0), ('A', 32.0 + 40.0), ('B', 32.0 + 40.0 + 32.0 + 3.0 * 40.0)]);
        let two = offsets(&list, 32.0, 40.0, 2);
        assert_eq!(two, vec![('#', 0.0), ('A', 32.0 + 40.0), ('B', 32.0 + 40.0 + 32.0 + 2.0 * 40.0)]);
        assert!(offsets(&[], 32.0, 40.0, 1).is_empty());
    }

    #[test]
    fn every_letter_is_offered_once() {
        assert_eq!(LETTERS.len(), 27);
        assert_eq!(LETTERS[0], '#');
        assert_eq!(LETTERS[26], 'Z');
        assert!(LETTERS[1..].windows(2).all(|w| w[0] < w[1]));
    }
}
