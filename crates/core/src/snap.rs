//! Window snapping zones, edge hit-testing and keyboard transitions.
use crate::{rect, Rect};

/// Direction of a Win+Arrow shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// Where a window snaps on a monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Maximize,
}

/// Result of pressing Win+Arrow on a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Snap(Zone),
    Restore,
    Minimize,
}

/// Target rectangle for `zone` inside a monitor's work area.
pub fn zone_rect(zone: Zone, work: Rect) -> Rect {
    let left_w = (work.w / 2.0).round();
    let right_w = work.w - left_w;
    let top_h = (work.h / 2.0).round();
    let bottom_h = work.h - top_h;
    match zone {
        Zone::Left => rect(work.x, work.y, left_w, work.h),
        Zone::Right => rect(work.x + left_w, work.y, right_w, work.h),
        Zone::TopLeft => rect(work.x, work.y, left_w, top_h),
        Zone::TopRight => rect(work.x + left_w, work.y, right_w, top_h),
        Zone::BottomLeft => rect(work.x, work.y + top_h, left_w, bottom_h),
        Zone::BottomRight => rect(work.x + left_w, work.y + top_h, right_w, bottom_h),
        Zone::Maximize => work,
    }
}

/// Which snap zone the pointer is touching on `screen`, if any.
pub fn hit_zone(x: f32, y: f32, screen: Rect, scale: f32) -> Option<Zone> {
    if x < screen.x || x > screen.right() || y < screen.y || y > screen.bottom() {
        return None;
    }
    let k = scale.max(1.0);
    let edge = (14.0 * k).round();
    let top = (10.0 * k).round();
    let corner = (44.0 * k).round();

    let near_left = x - screen.x <= edge;
    let near_right = screen.right() - x <= edge;
    let near_top = y - screen.y <= top;
    let in_top_corner = y - screen.y <= corner;
    let in_bottom_corner = screen.bottom() - y <= corner;
    let in_left_corner = x - screen.x <= corner;
    let in_right_corner = screen.right() - x <= corner;

    if near_left {
        if in_top_corner {
            Some(Zone::TopLeft)
        } else if in_bottom_corner {
            Some(Zone::BottomLeft)
        } else {
            Some(Zone::Left)
        }
    } else if near_right {
        if in_top_corner {
            Some(Zone::TopRight)
        } else if in_bottom_corner {
            Some(Zone::BottomRight)
        } else {
            Some(Zone::Right)
        }
    } else if near_top {
        if in_left_corner {
            Some(Zone::TopLeft)
        } else if in_right_corner {
            Some(Zone::TopRight)
        } else {
            Some(Zone::Maximize)
        }
    } else {
        None
    }
}

/// Next window state when pressing Win+`dir`.
pub fn next_outcome(current: Option<Zone>, maximized: bool, dir: Dir) -> Outcome {
    if maximized {
        return match dir {
            Dir::Down => Outcome::Restore,
            Dir::Left => Outcome::Snap(Zone::Left),
            Dir::Right => Outcome::Snap(Zone::Right),
            Dir::Up => Outcome::Snap(Zone::Maximize),
        };
    }
    match (current, dir) {
        (None, Dir::Left) => Outcome::Snap(Zone::Left),
        (None, Dir::Right) => Outcome::Snap(Zone::Right),
        (None, Dir::Up) => Outcome::Snap(Zone::Maximize),
        (None, Dir::Down) => Outcome::Minimize,

        (Some(Zone::Left), Dir::Up) => Outcome::Snap(Zone::TopLeft),
        (Some(Zone::Left), Dir::Down) => Outcome::Snap(Zone::BottomLeft),
        (Some(Zone::Left), Dir::Right) => Outcome::Restore,
        (Some(Zone::Left), Dir::Left) => Outcome::Snap(Zone::Left),

        (Some(Zone::Right), Dir::Up) => Outcome::Snap(Zone::TopRight),
        (Some(Zone::Right), Dir::Down) => Outcome::Snap(Zone::BottomRight),
        (Some(Zone::Right), Dir::Left) => Outcome::Restore,
        (Some(Zone::Right), Dir::Right) => Outcome::Snap(Zone::Right),

        (Some(Zone::TopLeft), Dir::Down) => Outcome::Snap(Zone::Left),
        (Some(Zone::TopLeft), Dir::Right) => Outcome::Snap(Zone::TopRight),
        (Some(Zone::TopLeft), Dir::Up) => Outcome::Snap(Zone::Maximize),
        (Some(Zone::TopLeft), Dir::Left) => Outcome::Snap(Zone::Left),

        (Some(Zone::BottomLeft), Dir::Up) => Outcome::Snap(Zone::Left),
        (Some(Zone::BottomLeft), Dir::Right) => Outcome::Snap(Zone::BottomRight),
        (Some(Zone::BottomLeft), Dir::Down) => Outcome::Minimize,
        (Some(Zone::BottomLeft), Dir::Left) => Outcome::Snap(Zone::Left),

        (Some(Zone::TopRight), Dir::Down) => Outcome::Snap(Zone::Right),
        (Some(Zone::TopRight), Dir::Left) => Outcome::Snap(Zone::TopLeft),
        (Some(Zone::TopRight), Dir::Up) => Outcome::Snap(Zone::Maximize),
        (Some(Zone::TopRight), Dir::Right) => Outcome::Snap(Zone::Right),

        (Some(Zone::BottomRight), Dir::Up) => Outcome::Snap(Zone::Right),
        (Some(Zone::BottomRight), Dir::Left) => Outcome::Snap(Zone::BottomLeft),
        (Some(Zone::BottomRight), Dir::Down) => Outcome::Minimize,
        (Some(Zone::BottomRight), Dir::Right) => Outcome::Snap(Zone::Right),

        (Some(Zone::Maximize), Dir::Down) => Outcome::Restore,
        (Some(Zone::Maximize), Dir::Left) => Outcome::Snap(Zone::Left),
        (Some(Zone::Maximize), Dir::Right) => Outcome::Snap(Zone::Right),
        (Some(Zone::Maximize), Dir::Up) => Outcome::Snap(Zone::Maximize),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_rects_tile_without_gaps_on_odd_sizes() {
        let work = rect(10.0, 20.0, 1919.0, 1031.0);
        let l = zone_rect(Zone::Left, work);
        let r = zone_rect(Zone::Right, work);
        assert_eq!(l.x, work.x);
        assert_eq!(l.right(), r.x);
        assert_eq!(r.right(), work.right());
        assert_eq!(l.h, work.h);
        assert_eq!(r.h, work.h);

        let tl = zone_rect(Zone::TopLeft, work);
        let tr = zone_rect(Zone::TopRight, work);
        let bl = zone_rect(Zone::BottomLeft, work);
        let br = zone_rect(Zone::BottomRight, work);
        assert_eq!(tl.right(), tr.x);
        assert_eq!(tl.bottom(), bl.y);
        assert_eq!(tr.bottom(), br.y);
        assert_eq!(bl.right(), br.x);
        assert_eq!(br.right(), work.right());
        assert_eq!(br.bottom(), work.bottom());
        assert_eq!(zone_rect(Zone::Maximize, work), work);
    }

    #[test]
    fn hit_zone_detects_edges_and_corners() {
        let screen = rect(0.0, 0.0, 1920.0, 1080.0);
        assert_eq!(hit_zone(2.0, 540.0, screen, 1.0), Some(Zone::Left));
        assert_eq!(hit_zone(1918.0, 540.0, screen, 1.0), Some(Zone::Right));
        assert_eq!(hit_zone(960.0, 4.0, screen, 1.0), Some(Zone::Maximize));
        assert_eq!(hit_zone(5.0, 10.0, screen, 1.0), Some(Zone::TopLeft));
        assert_eq!(hit_zone(30.0, 4.0, screen, 1.0), Some(Zone::TopLeft));
        assert_eq!(hit_zone(1915.0, 10.0, screen, 1.0), Some(Zone::TopRight));
        assert_eq!(hit_zone(5.0, 1070.0, screen, 1.0), Some(Zone::BottomLeft));
        assert_eq!(hit_zone(1915.0, 1070.0, screen, 1.0), Some(Zone::BottomRight));
        assert_eq!(hit_zone(960.0, 540.0, screen, 1.0), None);
        assert_eq!(hit_zone(960.0, 1075.0, screen, 1.0), None);
        assert_eq!(hit_zone(-5.0, 540.0, screen, 1.0), None);
    }

    #[test]
    fn keyboard_snap_transitions() {
        assert_eq!(next_outcome(None, false, Dir::Left), Outcome::Snap(Zone::Left));
        assert_eq!(next_outcome(None, false, Dir::Right), Outcome::Snap(Zone::Right));
        assert_eq!(next_outcome(None, false, Dir::Up), Outcome::Snap(Zone::Maximize));
        assert_eq!(next_outcome(None, false, Dir::Down), Outcome::Minimize);

        assert_eq!(next_outcome(Some(Zone::Left), false, Dir::Up), Outcome::Snap(Zone::TopLeft));
        assert_eq!(next_outcome(Some(Zone::Left), false, Dir::Down), Outcome::Snap(Zone::BottomLeft));
        assert_eq!(next_outcome(Some(Zone::Left), false, Dir::Right), Outcome::Restore);

        assert_eq!(next_outcome(Some(Zone::TopLeft), false, Dir::Down), Outcome::Snap(Zone::Left));
        assert_eq!(next_outcome(Some(Zone::TopLeft), false, Dir::Right), Outcome::Snap(Zone::TopRight));
        assert_eq!(next_outcome(Some(Zone::BottomRight), false, Dir::Up), Outcome::Snap(Zone::Right));
        assert_eq!(next_outcome(Some(Zone::BottomRight), false, Dir::Down), Outcome::Minimize);

        assert_eq!(next_outcome(None, true, Dir::Down), Outcome::Restore);
        assert_eq!(next_outcome(None, true, Dir::Left), Outcome::Snap(Zone::Left));
        assert_eq!(next_outcome(Some(Zone::Maximize), true, Dir::Right), Outcome::Snap(Zone::Right));
    }
}
