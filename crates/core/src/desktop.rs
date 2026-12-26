//! The invisible desktop corner.

/// One click on the invisible desktop corner: whether it completes a double click, and the
/// click to remember for the next one. A completed double click forgets, so the next pair
/// starts fresh; a click after the window becomes the first of a new pair.
pub fn corner_click(last_ms: Option<u64>, now_ms: u64, window_ms: u64) -> (bool, Option<u64>) {
    match last_ms {
        Some(last) if now_ms.saturating_sub(last) <= window_ms => (true, None),
        _ => (false, Some(now_ms)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corner_needs_a_double_click() {
        assert_eq!(corner_click(None, 1_000, 500), (false, Some(1_000)));
        assert_eq!(corner_click(Some(1_000), 1_400, 500), (true, None));
        assert_eq!(corner_click(Some(1_000), 1_500, 500), (true, None));
        assert_eq!(corner_click(Some(1_000), 1_501, 500), (false, Some(1_501)));
        // After a toggle the next click starts a new pair instead of toggling again.
        assert_eq!(corner_click(None, 1_450, 500), (false, Some(1_450)));
    }
}
