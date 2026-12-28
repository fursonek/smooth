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

/// A positive step follows the next player. If Windows hasn't identified the
/// current player, enter the list at the end nearest the direction of travel.
pub fn cycle(current: Option<usize>, count: usize, steps: i32) -> Option<usize> {
    if count < 2 || steps == 0 {
        return None;
    }
    let start = current.unwrap_or(if steps > 0 { count - 1 } else { 0 });
    Some((start as i64 + i64::from(steps)).rem_euclid(count as i64) as usize)
}

/// A fine wheel can deliver one notch in several messages. Up goes back.
pub fn wheel_steps(remainder: &mut i32, delta: i32) -> i32 {
    *remainder += delta;
    let steps = *remainder / 120;
    *remainder %= 120;
    -steps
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

    #[test]
    fn cycling_wraps_in_both_directions() {
        assert_eq!(cycle(Some(2), 3, 1), Some(0));
        assert_eq!(cycle(Some(0), 3, -1), Some(2));
        assert_eq!(cycle(Some(1), 3, -5), Some(2));
        assert_eq!(cycle(None, 3, 1), Some(0));
        assert_eq!(cycle(None, 3, -1), Some(2));
        assert_eq!(cycle(None, 0, 1), None);
        assert_eq!(cycle(Some(0), 1, -1), None);
        assert_eq!(cycle(Some(0), 3, 0), None);
    }

    #[test]
    fn fine_wheel_deltas_accumulate_and_cancel() {
        let mut rest = 0;
        assert_eq!(wheel_steps(&mut rest, 90), 0);
        assert_eq!(wheel_steps(&mut rest, -90), 0);
        assert_eq!(wheel_steps(&mut rest, 60), 0);
        assert_eq!(wheel_steps(&mut rest, 60), -1);
        assert_eq!(wheel_steps(&mut rest, -270), 2);
        assert_eq!(wheel_steps(&mut rest, -90), 1);
        assert_eq!(rest, 0);
    }
}
