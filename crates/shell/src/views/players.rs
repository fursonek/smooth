//! Several things playing at once: cards under the pill, and one by one when pointed at.
use super::bar::music_color;
use crate::state::*;
use crate::ui::*;
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::media::{Button, Cmd};

const W: f32 = 392.0;
const PAD: f32 = 12.0;
/// One player, and the room between two.
pub const ROW: f32 = 58.0;
pub const GAP: f32 = 8.0;
const MOST: usize = 6;
/// How far each card under the pill looks out, and how much narrower it is on each side.
pub const STEP: f32 = 7.0;
pub const INSET: f32 = 13.0;

/// All of them: the one the pill follows first, then those that play, then the silent ones.
fn all(st: &State) -> Vec<&Playing> {
    let mut v: Vec<_> = st.songs.iter().collect();
    v.sort_by_key(|p| (!p.song.front, !p.song.player.playing));
    v.truncate(MOST);
    v
}
/// Those besides the one that has the big card.
pub fn others(st: &State) -> Vec<&Playing> {
    all(st).into_iter().filter(|p| !p.song.front).take(3).collect()
}
fn tint(st: &State, p: &Playing) -> Color {
    if p.song.front {
        return music_color(st);
    }
    p.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour && st.pal.edge.is_none()).unwrap_or(st.pal.accent)
}

pub fn size(st: &State) -> (f32, f32) {
    let n = all(st).len().max(1) as f32;
    (W, PAD * 2.0 + n * (ROW + GAP) - GAP)
}
pub fn draw(ui: &mut Ui) {
    let mut a = ui.p.area().inset(PAD, PAD);
    for p in all(ui.st) {
        row(ui, a.cut_top(ROW), p);
        a.cut_top(GAP);
    }
}

fn picture(ui: &Ui, p: &Playing, r: Rect, radius: f32, opacity: f32) {
    match &p.cover {
        Some(c) => ui.p.image(&c.1, r, radius, opacity),
        None => {
            ui.plate(r, radius, ui.c.track);
            ui.picture(&IconRef::App(p.song.player.app.clone()), r.center(r.w * 0.6, r.h * 0.6));
        }
    }
}

/// One player with its own buttons. A click on it brings it to the front.
pub fn row(ui: &mut Ui, r: Rect, p: &Playing) {
    let (st, c, player) = (ui.st, ui.c, &p.song.player);
    ui.wash(r, 16.0, tint(st, p), if player.playing { 0.07 } else { 0.0 });
    let mut a = r.inset(9.0, 9.0);
    let all = a.cut_right(3.0 * 34.0);
    let mut keys = all;
    a.cut_right(8.0);
    let artist = if p.song.artist.is_empty() { tr("Unknown artist") } else { &p.song.artist };
    ui.spot(rect(r.x, r.y, a.right() - r.x, r.h), &format!("{} – {artist}", p.song.title), 16.0, Act::Song(player.key));
    picture(ui, p, a.cut_left(a.h), 10.0, if player.playing { 1.0 } else { 0.6 });
    a.cut_left(11.0);
    ui.text(&p.song.title, rect(a.x, a.cy() - 19.0, a.w, 20.0), 13.5, 600, if player.playing { c.text } else { c.dim });
    ui.text(artist, rect(a.x, a.cy() + 1.0, a.w, 17.0), 12.0, 400, c.dim);
    let play = if player.playing { (player.can_play_pause, g::PAUSE, tr("Pause"), Button::Pause) } else { (player.can_play_pause, g::PLAY, tr("Play"), Button::Play) };
    for (can, glyph, label, button) in [(player.can_prev, g::PREV, tr("Previous"), Button::Previous), play, (player.can_next, g::NEXT, tr("Next"), Button::Next)] {
        // A song runs from left to right in every language.
        let k = ui.fixed(keys.cut_left(34.0), all).center(30.0, 30.0);
        if can {
            ui.icon_button(k, glyph, label, Act::Media(Cmd::Preview(player.key, button)));
        } else {
            ui.p.icon(glyph, k, 15.0, c.faint);
        }
    }
}

/// The cards under the pill, one for each other thing that plays, in the colour of its cover.
/// None while the pill shows something else than music.
pub fn cards(st: &State, monitor: isize) -> Vec<Color> {
    if !st.stacked() || st.pill(monitor) != Pill::Media {
        return vec![];
    }
    let playing = all(st).into_iter().filter(|p| !p.song.front && p.song.player.playing);
    playing.take(2).map(|p| st.pal.solid.mix(tint(st, p), 0.5)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_platform::media::{Player, Song};

    fn playing(key: u64, front: bool, on: bool) -> Playing {
        let player = Player { key, app: format!("{key}.exe"), playing: on, can_play_pause: true, can_prev: true, can_next: true };
        Playing { song: Song { player, title: format!("Song {key}"), artist: String::new(), cover: None, front }, cover: None }
    }

    #[test]
    fn a_stack_needs_two_that_play() {
        let mut st = crate::ui::tests::state();
        assert!(!st.stacked());
        st.songs = vec![playing(1, false, false), playing(2, false, true), playing(3, true, true)];
        assert!(st.stacked());
        let keys = |v: Vec<&Playing>| v.iter().map(|p| p.song.player.key).collect::<Vec<_>>();
        assert_eq!(keys(all(&st)), [3, 2, 1], "the followed one first, the silent one last");
        assert_eq!(keys(others(&st)), [2, 1]);
        assert_eq!(cards(&st, 1).len(), 0, "the pill is not about music");
        st.track = Some(crate::state::tests::track("3.exe", true));
        assert_eq!(cards(&st, 1).len(), 1, "a card for the other one that plays, none for the silent one");
        st.songs[1].song.player.playing = false;
        assert!(cards(&st, 1).is_empty());
        assert!(!st.stacked(), "one that plays and two that wait are no stack");
        assert_eq!(all(&st).len(), 3, "but they can be started again");
        st.songs.extend((4..20).map(|k| playing(k, false, true)));
        assert_eq!((all(&st).len(), others(&st).len()), (MOST, 3));
        assert_eq!(cards(&st, 1).len(), 2);
    }
}
