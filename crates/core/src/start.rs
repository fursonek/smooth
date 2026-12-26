//! Start menu pinned folders, cleanup invariants, and 2D grid hit-testing.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const FOLDER_PREFIX: &str = "folder:";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartFolder {
    pub id: String,
    pub name: String,
    pub apps: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridItem<'a> {
    App(&'a str),
    Folder(&'a StartFolder),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GridHit {
    Merge { index: usize, token: String, is_folder: bool },
    Reorder(usize),
}

pub fn folder_token(id: &str) -> String {
    format!("{FOLDER_PREFIX}{id}")
}

pub fn folder_id(token: &str) -> Option<&str> {
    token.strip_prefix(FOLDER_PREFIX).filter(|s| !s.is_empty())
}

/// Enforce all folder invariants: no nesting, no duplicate apps across root/folders,
/// dissolve 1-app folders in place, drop 0-app / dangling / orphaned entries.
pub fn cleanup_folders(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>) {
    // Sanitize folder IDs and deduplicate folder definitions.
    let mut seen_ids = HashSet::new();
    folders.retain_mut(|f| {
        f.id = f.id.trim().to_owned();
        f.name = f.name.trim().to_owned();
        !f.id.is_empty() && !f.id.starts_with(FOLDER_PREFIX) && seen_ids.insert(f.id.clone())
    });

    // Drop empty or duplicate tokens in root pins first, preserving order.
    let mut seen_tokens = HashSet::new();
    pins.retain(|p| !p.is_empty() && seen_tokens.insert(p.clone()));

    // Keep only folders referenced by root pins.
    let referenced: HashSet<String> = pins.iter().filter_map(|p| folder_id(p).map(str::to_owned)).collect();
    folders.retain(|f| referenced.contains(&f.id));

    // Root apps have priority; globally deduplicate apps across root and all folders.
    let mut seen_apps: HashSet<String> = pins.iter().filter(|p| folder_id(p).is_none()).cloned().collect();
    for f in folders.iter_mut() {
        f.apps.retain(|a| !a.is_empty() && folder_id(a).is_none() && seen_apps.insert(a.clone()));
    }

    // Dissolve 1-app folders in place, drop 0-app folders and dangling folder tokens.
    let mut i = 0;
    while i < pins.len() {
        if let Some(id) = folder_id(&pins[i]).map(str::to_owned) {
            match folders.iter().position(|f| f.id == id) {
                Some(fi) if folders[fi].apps.len() >= 2 => {
                    i += 1;
                }
                Some(fi) if folders[fi].apps.len() == 1 => {
                    let only = folders.remove(fi).apps.remove(0);
                    pins[i] = only;
                    i += 1;
                }
                Some(fi) => {
                    folders.remove(fi);
                    pins.remove(i);
                }
                None => {
                    pins.remove(i);
                }
            }
        } else {
            i += 1;
        }
    }

    // Remove any remaining folders whose token was removed and deduplicate root once more.
    let referenced: HashSet<String> = pins.iter().filter_map(|p| folder_id(p).map(str::to_owned)).collect();
    folders.retain(|f| referenced.contains(&f.id) && f.apps.len() >= 2);
    let mut seen_final = HashSet::new();
    pins.retain(|p| !p.is_empty() && seen_final.insert(p.clone()));
}

/// Repair persisted `start_pins` and `start_folders` after parsing config.
pub fn repair(pins: &mut Option<Vec<String>>, folders: &mut Vec<StartFolder>) {
    match pins {
        None => folders.clear(),
        Some(p) => cleanup_folders(p, folders),
    }
}

/// Resolve root tokens into typed grid items, skipping any dangling tokens.
pub fn resolve<'a>(pins: &'a [String], folders: &'a [StartFolder]) -> Vec<GridItem<'a>> {
    pins.iter()
        .filter_map(|p| match folder_id(p) {
            Some(id) => folders.iter().find(|f| f.id == id).map(GridItem::Folder),
            None => Some(GridItem::App(p.as_str())),
        })
        .collect()
}

/// Whether `app_id` is pinned either directly in root or inside any folder.
pub fn is_pinned(pins: &[String], folders: &[StartFolder], app_id: &str) -> bool {
    pins.iter().any(|p| p == app_id) || folders.iter().any(|f| f.apps.iter().any(|a| a == app_id))
}

/// Append `app_id` to root pins if not already pinned anywhere.
pub fn pin(pins: &mut Vec<String>, folders: &[StartFolder], app_id: &str) -> bool {
    if app_id.is_empty() || folder_id(app_id).is_some() || is_pinned(pins, folders, app_id) {
        return false;
    }
    pins.push(app_id.to_owned());
    true
}

/// Pin or move `app_id` to root `index`, deduplicating from root and any folder
/// (auto-dissolving a source folder if it drops to 1 app).
pub fn pin_at(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>, app_id: &str, index: usize) -> bool {
    if app_id.is_empty() || folder_id(app_id).is_some() {
        return false;
    }
    if pins.iter().any(|p| p == app_id) {
        return reorder_root(pins, app_id, index);
    }
    for f in folders.iter_mut() {
        f.apps.retain(|a| a != app_id);
    }
    cleanup_folders(pins, folders);
    let at = index.min(pins.len());
    pins.insert(at, app_id.to_owned());
    true
}

/// Unpin `app_id` from root or from whichever folder holds it, dissolving 1-app folders.
pub fn unpin(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>, app_id: &str) -> bool {
    let mut changed = false;
    let before = pins.len();
    pins.retain(|p| p != app_id);
    if pins.len() != before {
        changed = true;
    }
    for f in folders.iter_mut() {
        let len = f.apps.len();
        f.apps.retain(|a| a != app_id);
        if f.apps.len() != len {
            changed = true;
        }
    }
    if changed {
        cleanup_folders(pins, folders);
    }
    changed
}

/// Move a root token (app or folder) to `to_index`.
pub fn reorder_root(pins: &mut Vec<String>, token: &str, to_index: usize) -> bool {
    let Some(from) = pins.iter().position(|p| p == token) else { return false };
    let to = to_index.min(pins.len().saturating_sub(1));
    if from == to {
        return false;
    }
    let item = pins.remove(from);
    pins.insert(to, item);
    true
}

fn next_folder_id(pins: &[String], folders: &[StartFolder]) -> String {
    (1usize..).map(|n| format!("f{n}")).find(|id| !folders.iter().any(|f| f.id == *id) && !pins.iter().any(|p| p == &folder_token(id))).unwrap()
}

/// Merge `dragged_app` onto root `target_app`, creating a new folder in `target_app`'s slot.
/// Works whether `dragged_app` came from root, another folder (including dissolving a 2-app folder), or All Apps.
pub fn create_folder(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>, target_app: &str, dragged_app: &str) -> Option<String> {
    if target_app.is_empty() || dragged_app.is_empty() || target_app == dragged_app || folder_id(target_app).is_some() || folder_id(dragged_app).is_some() {
        return None;
    }
    // Work on clones first so a missing target never mutates the caller's state.
    let mut next_pins = pins.clone();
    let mut next_folders = folders.clone();
    next_pins.retain(|p| p != dragged_app);
    for f in next_folders.iter_mut() {
        f.apps.retain(|a| a != dragged_app);
    }
    cleanup_folders(&mut next_pins, &mut next_folders);
    let pos = next_pins.iter().position(|p| p == target_app)?;
    let id = next_folder_id(&next_pins, &next_folders);
    next_pins[pos] = folder_token(&id);
    next_folders.push(StartFolder { id: id.clone(), name: String::new(), apps: vec![target_app.to_owned(), dragged_app.to_owned()] });
    *pins = next_pins;
    *folders = next_folders;
    Some(id)
}

/// Add `dragged_app` into existing folder `folder_id` (deduplicating from root or other folders).
pub fn add_to_folder(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>, folder_id_str: &str, dragged_app: &str) -> bool {
    if dragged_app.is_empty() || folder_id(dragged_app).is_some() {
        return false;
    }
    let tok = folder_token(folder_id_str);
    if !pins.iter().any(|p| p == &tok) {
        return false;
    }
    let Some(fi) = folders.iter().position(|f| f.id == folder_id_str) else { return false };
    if folders[fi].apps.iter().any(|a| a == dragged_app) {
        return false;
    }
    pins.retain(|p| p != dragged_app);
    for f in folders.iter_mut() {
        if f.id != folder_id_str {
            f.apps.retain(|a| a != dragged_app);
        }
    }
    if let Some(f) = folders.iter_mut().find(|f| f.id == folder_id_str) {
        f.apps.push(dragged_app.to_owned());
    }
    cleanup_folders(pins, folders);
    true
}

/// Reorder an app inside `folder_id`.
pub fn reorder_in_folder(folders: &mut [StartFolder], folder_id_str: &str, app_id: &str, to_index: usize) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == folder_id_str) else { return false };
    let Some(from) = f.apps.iter().position(|a| a == app_id) else { return false };
    let to = to_index.min(f.apps.len().saturating_sub(1));
    if from == to {
        return false;
    }
    let item = f.apps.remove(from);
    f.apps.insert(to, item);
    true
}

/// Remove `app_id` from `folder_id` and place it into root pins at `root_index` (or right after the folder).
/// Automatically dissolves the folder if only 1 app remains.
pub fn remove_from_folder(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>, folder_id_str: &str, app_id: &str, root_index: Option<usize>) -> bool {
    let Some(fi) = folders.iter().position(|f| f.id == folder_id_str) else { return false };
    let Some(ai) = folders[fi].apps.iter().position(|a| a == app_id) else { return false };
    let removed = folders[fi].apps.remove(ai);
    let tok = folder_token(folder_id_str);
    let default_at = pins.iter().position(|p| p == &tok).map_or(pins.len(), |p| p + 1);
    cleanup_folders(pins, folders);
    let at = root_index.unwrap_or(default_at).min(pins.len());
    if !pins.iter().any(|p| p == &removed) {
        pins.insert(at, removed);
    }
    cleanup_folders(pins, folders);
    true
}

/// Rename a folder. Trimmed empty string resets to the localized default label.
pub fn rename_folder(folders: &mut [StartFolder], folder_id_str: &str, name: &str) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == folder_id_str) else { return false };
    let trimmed = name.trim().to_owned();
    if f.name == trimmed {
        return false;
    }
    f.name = trimmed;
    true
}

/// Expand a folder's apps in place in root pins and remove the folder.
pub fn dissolve_folder(pins: &mut Vec<String>, folders: &mut Vec<StartFolder>, folder_id_str: &str) -> bool {
    let Some(fi) = folders.iter().position(|f| f.id == folder_id_str) else { return false };
    let folder = folders.remove(fi);
    let tok = folder_token(folder_id_str);
    if let Some(pos) = pins.iter().position(|p| p == &tok) {
        pins.splice(pos..=pos, folder.apps);
    } else {
        pins.extend(folder.apps);
    }
    cleanup_folders(pins, folders);
    true
}

/// Mend app IDs in both `start_pins` (preserving `"folder:*"` tokens) and `start_folders`.
pub fn mend(pins: &mut Option<Vec<String>>, folders: &mut Vec<StartFolder>, mend_fn: impl Fn(&[String]) -> Vec<String>) {
    if let Some(p) = pins.as_mut() {
        let mut out = Vec::with_capacity(p.len());
        for tok in p.iter() {
            if folder_id(tok).is_some() {
                out.push(tok.clone());
            } else {
                out.extend(mend_fn(std::slice::from_ref(tok)));
            }
        }
        *p = out;
    }
    for f in folders.iter_mut() {
        f.apps = mend_fn(&f.apps);
    }
    repair(pins, folders);
}

/// 2D grid hit-test with center-zone merge hysteresis and near-edge deadband to prevent runaway tiles.
pub fn hit_test_grid(tokens: &[String], cols: usize, (tile_w, tile_h): (f32, f32), (x, y): (f32, f32), dragged: Option<&str>, can_merge: bool, current_merge: Option<&str>) -> GridHit {
    let cols = cols.max(1);
    let col = ((x / tile_w).floor() as isize).clamp(0, cols as isize - 1) as usize;
    let row = (y / tile_h).floor().max(0.0) as usize;
    let idx = row * cols + col;
    let from = dragged.and_then(|d| tokens.iter().position(|t| t == d));

    if idx < tokens.len() {
        let u = ((x - col as f32 * tile_w) / tile_w).clamp(0.0, 1.0);
        let v = ((y - row as f32 * tile_h) / tile_h).clamp(0.0, 1.0);
        let tok = &tokens[idx];
        let is_folder = folder_id(tok).is_some();
        if can_merge && dragged != Some(tok.as_str()) {
            let in_merge = if current_merge == Some(tok.as_str()) { (0.15..=0.85).contains(&u) && (0.12..=0.88).contains(&v) } else { (0.24..=0.76).contains(&u) && (0.20..=0.80).contains(&v) };
            if in_merge {
                return GridHit::Merge { index: idx, token: tok.clone(), is_folder };
            }
            // Prevent adjacent tiles from dodging away as the pointer enters their near edge on the way to center.
            if let Some(f) = from {
                let same_row = f / cols == idx / cols;
                let same_col = f % cols == idx % cols;
                if (same_row && f + 1 == idx && u < 0.24) || (same_row && idx + 1 == f && u > 0.76) || (same_col && f + cols == idx && v < 0.20) || (same_col && idx + cols == f && v > 0.80) {
                    return GridHit::Reorder(f);
                }
            }
        }
        if from.is_some() {
            return GridHit::Reorder(idx);
        }
        let insert_at = if u > 0.76 { (idx + 1).min(tokens.len()) } else { idx };
        return GridHit::Reorder(insert_at);
    }

    if from.is_some() {
        GridHit::Reorder(tokens.len().saturating_sub(1))
    } else {
        GridHit::Reorder(tokens.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).into()).collect()
    }

    #[test]
    fn create_add_and_auto_dissolve() {
        let mut pins = s(&["a", "b", "c"]);
        let mut folders = vec![];
        let id = create_folder(&mut pins, &mut folders, "a", "b").unwrap();
        assert_eq!(id, "f1");
        assert_eq!(pins, s(&["folder:f1", "c"]));
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].apps, s(&["a", "b"]));
        assert!(is_pinned(&pins, &folders, "a"));
        assert!(is_pinned(&pins, &folders, "b"));

        // Self-drop and folder-into-folder are rejected.
        assert_eq!(create_folder(&mut pins, &mut folders, "c", "c"), None);
        assert_eq!(create_folder(&mut pins, &mut folders, "folder:f1", "c"), None);
        assert!(!add_to_folder(&mut pins, &mut folders, "f1", "folder:f1"));

        // Add third app and verify no duplicates.
        assert!(add_to_folder(&mut pins, &mut folders, "f1", "c"));
        assert_eq!(pins, s(&["folder:f1"]));
        assert_eq!(folders[0].apps, s(&["a", "b", "c"]));
        assert!(!add_to_folder(&mut pins, &mut folders, "f1", "c"));

        // Remove one leaves 2 apps; removing another auto-dissolves the folder in place.
        assert!(remove_from_folder(&mut pins, &mut folders, "f1", "c", None));
        assert_eq!(pins, s(&["folder:f1", "c"]));
        assert_eq!(folders.len(), 1);
        assert!(remove_from_folder(&mut pins, &mut folders, "f1", "b", Some(0)));
        assert_eq!(pins, s(&["b", "a", "c"]));
        assert!(folders.is_empty());
    }

    #[test]
    fn all_apps_pin_at_deduplicates_and_dissolves_source_folder() {
        let mut pins = s(&["folder:f1", "x", "y"]);
        let mut folders = vec![StartFolder { id: "f1".into(), name: "Tools".into(), apps: s(&["a", "b"]) }];

        // Dragging "a" from All Apps to slot 2 removes it from f1 (dissolving f1 -> "b" in place).
        assert!(pin_at(&mut pins, &mut folders, "a", 2));
        assert_eq!(pins, s(&["b", "x", "a", "y"]));
        assert!(folders.is_empty());

        // Dragging an app already in root moves it directly to slot 3 (the last slot) without off-by-one.
        assert!(pin_at(&mut pins, &mut folders, "b", 3));
        assert_eq!(pins, s(&["x", "a", "y", "b"]));
    }

    #[test]
    fn create_folder_succeeds_on_dissolved_two_app_partner() {
        let mut pins = s(&["folder:f1", "x"]);
        let mut folders = vec![StartFolder { id: "f1".into(), name: String::new(), apps: s(&["a", "b"]) }];
        // Extracting "a" and dropping back onto partner "b" dissolves f1 -> "b" then creates new folder with ["b", "a"].
        let id = create_folder(&mut pins, &mut folders, "b", "a").unwrap();
        assert_eq!(id, "f1");
        assert_eq!(pins, s(&["folder:f1", "x"]));
        assert_eq!(folders[0].apps, s(&["b", "a"]));
    }

    #[test]
    fn create_folder_from_all_apps_or_another_folder() {
        let mut pins = s(&["folder:f1", "x"]);
        let mut folders = vec![StartFolder { id: "f1".into(), name: String::new(), apps: s(&["a", "b"]) }];

        // Merging "a" (currently inside 2-app f1) onto "x" dissolves f1 -> "b" and creates f2 on "x".
        let id = create_folder(&mut pins, &mut folders, "x", "a").unwrap();
        assert_eq!(id, "f1");
        assert_eq!(pins, s(&["b", "folder:f1"]));
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].apps, s(&["x", "a"]));

        // Merging an unpinned All Apps item "z" onto "b".
        let id2 = create_folder(&mut pins, &mut folders, "b", "z").unwrap();
        assert_eq!(id2, "f2");
        assert_eq!(pins, s(&["folder:f2", "folder:f1"]));
        assert_eq!(folders[1].apps, s(&["b", "z"]));
    }

    #[test]
    fn dissolve_unpin_and_repair_invariants() {
        let mut pins = s(&["a", "folder:f1", "folder:missing", "a"]);
        let mut folders =
            vec![StartFolder { id: "f1".into(), name: "  Work  ".into(), apps: s(&["a", "b", "folder:x", "b", "c"]) }, StartFolder { id: "orphan".into(), name: "Ghost".into(), apps: s(&["d", "e"]) }];
        let mut opt = Some(pins.clone());
        repair(&mut opt, &mut folders);
        pins = opt.unwrap();
        // "a" stays in root (deduplicated from f1), nested folder:x dropped, missing & orphan dropped.
        assert_eq!(pins, s(&["a", "folder:f1"]));
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].name, "Work");
        assert_eq!(folders[0].apps, s(&["b", "c"]));

        assert!(dissolve_folder(&mut pins, &mut folders, "f1"));
        assert_eq!(pins, s(&["a", "b", "c"]));
        assert!(folders.is_empty());

        // Repair with pins = None clears orphaned folders.
        let mut none_pins = None;
        let mut leftover = vec![StartFolder { id: "f1".into(), name: "X".into(), apps: s(&["a", "b"]) }];
        repair(&mut none_pins, &mut leftover);
        assert!(leftover.is_empty());
    }

    #[test]
    fn mend_preserves_folder_tokens_and_updates_nested_apps() {
        let mut pins = Some(s(&["old_root", "folder:f1"]));
        let mut folders = vec![StartFolder { id: "f1".into(), name: "Dev".into(), apps: s(&["old_a", "b"]) }];
        mend(&mut pins, &mut folders, |slice| {
            slice
                .iter()
                .map(|x| match x.as_str() {
                    "old_root" => "new_root".into(),
                    "old_a" => "new_a".into(),
                    other => other.into(),
                })
                .collect()
        });
        assert_eq!(pins, Some(s(&["new_root", "folder:f1"])));
        assert_eq!(folders[0].apps, s(&["new_a", "b"]));
    }

    #[test]
    fn hit_test_grid_merge_hysteresis_and_folder_exclusion() {
        let tokens = s(&["a", "folder:f1", "c"]);
        // Center of tile 0 -> merge enter.
        assert_eq!(hit_test_grid(&tokens, 6, (92.0, 92.0), (46.0, 46.0), Some("c"), true, None), GridHit::Merge { index: 0, token: "a".into(), is_folder: false });
        // Near edge (u = 0.20) without current merge -> reorder.
        assert_eq!(hit_test_grid(&tokens, 6, (92.0, 92.0), (18.4, 46.0), Some("c"), true, None), GridHit::Reorder(0));
        // Same spot WITH current_merge == Some("a") -> stays merged (hysteresis).
        assert_eq!(hit_test_grid(&tokens, 6, (92.0, 92.0), (18.4, 46.0), Some("c"), true, Some("a")), GridHit::Merge { index: 0, token: "a".into(), is_folder: false });
        // Dragging a folder (can_merge = false) -> immediate reorder even at center.
        assert_eq!(hit_test_grid(&tokens, 6, (92.0, 92.0), (46.0, 46.0), Some("folder:f1"), false, None), GridHit::Reorder(0));
        // Center of folder tile -> merge with is_folder = true.
        assert_eq!(hit_test_grid(&tokens, 6, (92.0, 92.0), (92.0 + 46.0, 46.0), Some("c"), true, None), GridHit::Merge { index: 1, token: "folder:f1".into(), is_folder: true });
        // Entering adjacent neighbor's near edge (from slot 0 into slot 1 at u = 0.15) does NOT dodge tile 1 away.
        assert_eq!(hit_test_grid(&tokens, 6, (92.0, 92.0), (92.0 + 14.0, 46.0), Some("a"), true, None), GridHit::Reorder(0));
        // Crossing to neighbor's far edge (u = 0.85) DOES reorder into slot 1.
        assert_eq!(hit_test_grid(&tokens, 6, (92.0, 92.0), (92.0 + 78.0, 46.0), Some("a"), true, None), GridHit::Reorder(1));
    }
}
