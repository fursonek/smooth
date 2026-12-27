//! Ordering and placement of file pins. The live drop gap never enters the saved list.
use crate::{rect, Rect};

/// A trailing separator distinguishes a folder from a document even while its drive is offline.
pub fn folder(id: &str) -> bool {
    id.ends_with('\\') && (id.contains(":\\") || id.starts_with("\\\\"))
}

/// Compare the whole filesystem path. The bar saves a trailing separator,
/// whereas Explorer normally omits it, even for the same directory.
pub fn path_key(path: &str) -> String {
    let path = path.replace('/', "\\").to_lowercase();
    let path = path.trim_end_matches('\\');
    if let Some(rest) = path.strip_prefix(r"\\?\unc\") {
        format!(r"\\{rest}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
    }
}

pub fn title(path: &str) -> &str {
    let path = path.trim_end_matches('\\');
    path.rsplit('\\').next().unwrap_or(path)
}

/// Midpoints are computed in the pre-drag layout. Once the gap opens, retain it until
/// the pointer has passed the next icon, even if the island has just been recentered.
pub fn insert_slot(x: f32, slot: f32, visible: usize, gap: Option<usize>) -> usize {
    let nearest = (x / slot).round().max(0.0) as usize;
    match gap {
        Some(i) if nearest > i => nearest - 1,
        _ => nearest,
    }
    .min(visible)
}

/// Resolve a visual slot against the previous list before removing duplicates.
/// Running, unpinned and hidden apps keep their relative order.
pub fn insert(order: &mut Vec<String>, pins: &[String], added: &[String], before: Option<&str>) -> Vec<String> {
    let mut unique = Vec::new();
    for id in added {
        let id = order.iter().chain(pins).find(|p| p.eq_ignore_ascii_case(id)).unwrap_or(id);
        if !unique.iter().any(|s: &String| s.eq_ignore_ascii_case(id)) {
            unique.push(id.clone());
        }
    }
    let at = before.and_then(|b| order.iter().position(|s| s == b)).unwrap_or(order.len());
    let slot = order[..at].iter().filter(|s| !unique.contains(s)).count();
    order.retain(|s| !unique.contains(s));
    order.splice(slot..slot, unique.iter().cloned());
    let mut next: Vec<_> = order.iter().filter(|s| pins.contains(s) || unique.contains(s)).cloned().collect();
    for id in pins {
        if !next.contains(id) {
            next.push(id.clone());
        }
    }
    next
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    Pending(u64),
    Fan { icons_left: bool },
    Grid,
}

pub const PITCH: f32 = 58.0;
pub const FAN_WIDTH: f32 = 320.0;
pub const ARC: f32 = 62.0;
pub const ROW: f32 = 98.0;

pub fn view(count: usize, width: f32, height: f32, source: Rect, always_grid: bool) -> View {
    if always_grid || !(1..=7).contains(&count) || (count + 1) as f32 * PITCH + 100.0 > height || width < FAN_WIDTH + 16.0 {
        View::Grid
    } else {
        View::Fan { icons_left: source.cx() < width * 0.5 }
    }
}

pub fn cols(width: f32) -> usize {
    (((width - 28.0) / 104.0).floor() as usize).clamp(1, 6)
}

/// A quarter turn, with the icon closest to the bar directly above the pin.
pub fn fan_icon(i: usize, count: usize, left: bool, bottom: bool) -> Rect {
    let u = i as f32 / count.max(1) as f32;
    let x = 26.0 + ARC * (1.0 - (u * std::f32::consts::FRAC_PI_2).cos());
    let y = (if bottom { count - i } else { i }) as f32 * PITCH + PITCH * 0.5;
    rect(if left { x } else { FAN_WIDTH - x } - 23.0, y - 23.0, 46.0, 46.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explorer_matches_only_the_exact_folder() {
        assert_eq!(path_key("D:\\文档\\Test\\"), path_key("d:/文档/test"));
        assert_eq!(path_key("C:\\"), path_key(r"\\?\C:\"));
        assert_eq!(path_key(r"\\NAS\Shared\"), path_key(r"\\?\UNC\nas\shared"));
        assert_ne!(path_key("D:\\文档\\Test\\"), path_key("C:\\文档\\Test"));
        assert_ne!(path_key("D:\\文档\\Test\\"), path_key("D:\\文档\\Test\\Child"));
        assert_ne!(path_key("D:\\文档\\Test\\"), path_key("D:\\文档\\Test2"));
    }

    #[test]
    fn stable_on_both_sides_of_the_gap() {
        assert_eq!(insert_slot(10., 42., 5, None), 0);
        assert_eq!(insert_slot(67., 42., 5, None), 2);
        assert_eq!(insert_slot(66., 42., 5, Some(2)), 2);
        assert_eq!(insert_slot(145., 42., 5, Some(2)), 2);
        assert_eq!(insert_slot(149., 42., 5, Some(2)), 3);
        assert_eq!(insert_slot(150., 42., 0, None), 0);
    }
    #[test]
    fn repin_and_move_next_to_a_running_app() {
        let mut order = ["A", "B", "running", "C"].map(String::from).to_vec();
        let pins = ["A", "B", "C"].map(String::from);
        let added = ["b", "folder", "FOLDER", "X"].map(String::from);
        let next = insert(&mut order, &pins, &added, Some("C"));
        assert_eq!(order, ["A", "running", "B", "folder", "X", "C"]);
        assert_eq!(next, ["A", "B", "folder", "X", "C"]);
        assert_eq!(insert(&mut order, &next, &["B".into()], Some("B")), next);
        assert_eq!(insert(&mut order, &next, &["running".into()], None), ["A", "B", "folder", "X", "C", "running"]);
    }
    #[test]
    fn fan_never_runs_off_the_top_or_bottom() {
        let near = rect(30., 5., 40., 40.);
        assert_eq!(view(7, 1280., 800., near, false), View::Fan { icons_left: true });
        assert_eq!(view(7, 1280., 460., near, false), View::Grid);
        assert_eq!(view(8, 1280., 800., near, false), View::Grid);
        assert_eq!(view(2, 1280., 800., near, true), View::Grid);
        for i in 0..=7 {
            let a = fan_icon(i, 7, true, true);
            let b = fan_icon(i, 7, false, false);
            assert!((a.cx() + b.cx() - FAN_WIDTH).abs() < 0.01);
            assert_eq!(a.cy() + b.cy(), 8. * PITCH);
            assert!(a.x >= 0. && a.right() < FAN_WIDTH && a.y >= 0. && a.bottom() < 8. * PITCH);
        }
        assert!(folder("C:\\Data.1\\"));
        assert_eq!(title("C:\\Data.1\\"), "Data.1");
        assert!(!folder("C:\\Data.1"));
    }
}
