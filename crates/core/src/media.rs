//! Choosing the player shown on the music card.

/// Windows can return different objects for the same session. Only ask for
/// track metadata when the app id alone can't distinguish the players.
pub fn source_index<T: PartialEq, Id: PartialEq, Song: PartialEq>(all: &[T], current: &T, app: impl Fn(&T) -> Option<Id>, song: impl Fn(&T) -> Option<Song>) -> Option<usize> {
    if let Some(i) = all.iter().position(|s| s == current) {
        return Some(i);
    }
    let id = app(current)?;
    let mut candidates: Vec<_> = (0..all.len()).filter(|&i| app(&all[i]).as_ref() == Some(&id)).collect();
    if candidates.len() > 1 {
        let key = song(current)?;
        candidates.retain(|&i| song(&all[i]).as_ref() == Some(&key));
    }
    match candidates[..] {
        [i] => Some(i),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_indicator_follows_the_session_when_players_reorder() {
        let find = |list: &[u8]| source_index(list, &12, |s| Some(s / 10), |_| -> Option<()> { panic!("unnecessary metadata request") });
        assert_eq!(find(&[11, 12, 21]), Some(1));
        assert_eq!(find(&[12, 21, 11]), Some(0));
        assert_eq!(find(&[11, 21]), Some(0));
        assert_eq!(find(&[21]), None);
        assert_eq!(find(&[]), None);
    }

    #[test]
    fn fresh_session_objects_from_one_app_need_a_unique_track() {
        let find = |tracks: &[&str]| {
            let sessions: Vec<_> = tracks.iter().copied().enumerate().collect();
            source_index(&sessions, &(99, "B"), |_| Some("browser"), |s| Some(s.1))
        };
        assert_eq!(find(&["A", "B"]), Some(1));
        assert_eq!(find(&["B", "A"]), Some(0));
        assert_eq!(find(&["B", "B"]), None);
        assert_eq!(find(&["A", "C"]), None);
    }
}
