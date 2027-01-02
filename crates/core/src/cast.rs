//! The page of Windows for casting, opened from our quick settings. Its button to go back leads to the quick settings of Windows.

use std::time::{Duration, Instant};

/// What of it is in front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Front {
    Page,
    /// The quick settings of Windows.
    Theirs,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    Wait,
    /// Somebody went back from the page: theirs has to go.
    Close,
    /// Theirs has gone.
    Open,
    Over,
}

/// From the click until the page is left.
pub enum Visit {
    Asked(Instant),
    There,
    Leaving(Instant),
}
impl Visit {
    /// A page that is not there by then is not coming.
    const LATE: Duration = Duration::from_secs(10);
    /// What comes to the front later than that was chosen by somebody.
    const GONE: Duration = Duration::from_secs(1);

    /// Something else came to the front.
    pub fn look(&mut self, front: Front, now: Instant) -> Next {
        match (&*self, front) {
            (Visit::Asked(t), _) if now.saturating_duration_since(*t) > Self::LATE => Next::Over,
            (Visit::Asked(_), Front::Page) => {
                *self = Visit::There;
                Next::Wait
            }
            (Visit::There, Front::Theirs) => {
                *self = Visit::Leaving(now);
                Next::Close
            }
            (Visit::There, Front::Other) => Next::Over,
            (Visit::Leaving(t), Front::Other) if now.saturating_duration_since(*t) > Self::GONE => Next::Over,
            (Visit::Leaving(_), Front::Other) => Next::Open,
            // Our panel closes before the page comes, which brings another window to the front.
            _ => Next::Wait,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Front::*;

    /// What is in front, and after how many milliseconds.
    fn visit(fronts: &[(Front, u64)]) -> Vec<Next> {
        let t = Instant::now();
        let mut v = Visit::Asked(t);
        fronts.iter().map(|(f, ms)| v.look(*f, t + Duration::from_millis(*ms))).collect()
    }
    #[test]
    fn the_way_back_from_the_page_leads_to_ours() {
        assert_eq!(visit(&[(Other, 50), (Page, 200), (Theirs, 900), (Other, 950)]), [Next::Wait, Next::Wait, Next::Close, Next::Open]);
        assert_eq!(visit(&[(Page, 200), (Theirs, 600_000), (Other, 600_100)]), [Next::Wait, Next::Close, Next::Open], "it may stay open for long");
    }
    #[test]
    fn nothing_else_does() {
        assert_eq!(visit(&[(Page, 200), (Other, 900)]), [Next::Wait, Next::Over], "closed, or something else was clicked");
        assert_eq!(visit(&[(Theirs, 200)]), [Next::Wait], "not from the page");
        assert_eq!(visit(&[(Page, 11_000)]), [Next::Over], "opened by somebody else");
        assert_eq!(visit(&[(Page, 200), (Theirs, 900), (Other, 5000)]), [Next::Wait, Next::Close, Next::Over], "theirs did not close");
    }
}
