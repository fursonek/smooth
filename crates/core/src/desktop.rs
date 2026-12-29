//! Pure logic for saving and restoring desktop icon positions.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Icon {
    pub name: String,
    pub x: i32,
    pub y: i32,
}

/// Returns `(name, x, y)` for every icon uniquely present in both `saved` and `current`
/// whose coordinates changed. Empty or duplicate names in either list are skipped so
/// ambiguous items are never moved to the wrong spot.
pub fn moved<'a>(saved: &'a [Icon], current: &[Icon]) -> Vec<(&'a str, i32, i32)> {
    fn unique(items: &[Icon]) -> HashMap<&str, Option<(i32, i32)>> {
        let mut map: HashMap<&str, Option<(i32, i32)>> = HashMap::new();
        for item in items {
            if item.name.is_empty() {
                continue;
            }
            map.entry(&item.name).and_modify(|v| *v = None).or_insert(Some((item.x, item.y)));
        }
        map
    }
    let saved_map = unique(saved);
    let current_map = unique(current);
    saved
        .iter()
        .filter_map(|s| {
            let Some(Some((sx, sy))) = saved_map.get(s.name.as_str()) else { return None };
            let Some(Some((cx, cy))) = current_map.get(s.name.as_str()) else { return None };
            ((cx, cy) != (sx, sy)).then_some((s.name.as_str(), *sx, *sy))
        })
        .collect()
}

pub fn parse(text: &str) -> Vec<Icon> {
    serde_json::from_str(text).unwrap_or_default()
}

pub fn format(icons: &[Icon]) -> String {
    serde_json::to_string(icons).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(name: &str, x: i32, y: i32) -> Icon {
        Icon { name: name.into(), x, y }
    }

    #[test]
    fn unchanged_icons_produce_no_moves() {
        let saved = [icon("a.lnk", 10, 20), icon("b.txt", 130, 20)];
        let current = [icon("b.txt", 130, 20), icon("a.lnk", 10, 20)];
        assert!(moved(&saved, &current).is_empty());
    }

    #[test]
    fn shifted_icons_return_saved_coordinates() {
        let saved = [icon("a.lnk", 10, 20), icon("b.txt", 10, 146), icon("c.pdf", 130, 20)];
        let current = [icon("a.lnk", 10, 20), icon("b.txt", 10, 143), icon("c.pdf", 125, 20)];
        assert_eq!(moved(&saved, &current), vec![("b.txt", 10, 146), ("c.pdf", 130, 20)]);
    }

    #[test]
    fn deleted_and_added_icons_are_ignored() {
        let saved = [icon("gone.lnk", 10, 20), icon("stay.lnk", 10, 140)];
        let current = [icon("stay.lnk", 10, 140), icon("new.lnk", 200, 300)];
        assert!(moved(&saved, &current).is_empty());
    }

    #[test]
    fn duplicate_and_empty_names_are_skipped() {
        let saved = [icon("", 1, 2), icon("dup.lnk", 10, 20), icon("dup.lnk", 30, 40), icon("dup_cur.lnk", 50, 60), icon("ok.lnk", 70, 80)];
        let current = [icon("", 3, 4), icon("dup.lnk", 99, 99), icon("dup_cur.lnk", 1, 1), icon("dup_cur.lnk", 2, 2), icon("ok.lnk", 70, 90)];
        assert_eq!(moved(&saved, &current), vec![("ok.lnk", 70, 80)]);
    }

    #[test]
    fn roundtrip_serialization_preserves_negative_and_unicode_coords() {
        let saved = vec![icon("日本語.lnk", -1920, -40), icon("café & résumé.txt", 2560, 1440)];
        let text = format(&saved);
        assert_eq!(parse(&text), saved);
        assert!(parse("").is_empty());
        assert!(parse("{broken").is_empty());
    }
}
