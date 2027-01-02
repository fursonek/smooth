//! Spotify in the pill: what there is to hear, and below it what plays.
use crate::state::*;
use crate::tune::Do;
use crate::ui::*;
use smooth_core::date::countdown;
use smooth_core::i18n::{pair, tr};
use smooth_core::spotify::{Again, Item, Kind as Of, List, Place};
use smooth_core::{rect, Rect};
use smooth_platform::spotify::Stand;

pub const W: f32 = 540.0;
const PAD: f32 = 18.0;
const ROW: f32 = 54.0;
const LIST: f32 = 378.0;
const HEAD: f32 = 62.0;
const NOW: f32 = 92.0;

fn head(st: &State) -> bool {
    matches!(st.tunes.place, Place::In(_) | Place::Liked)
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let h = match st.tunes.stand {
        Stand::In => PAD + 44.0 + 10.0 + 36.0 + 10.0 + LIST + if st.tunes.now.is_some() { NOW } else { 0.0 } + PAD,
        _ => 260.0,
    };
    (W.min(ctx.w - 24.0), h.min(ctx.h - 24.0))
}
/// Changes only when one goes somewhere else, not with each letter of a search.
pub fn key(st: &State) -> String {
    match &st.tunes.place {
        Place::Found(_) => "found".into(),
        Place::In(l) => l.uri.clone(),
        p => format!("{p:?}"),
    }
}
/// How it stands, in a few words.
pub fn stands(s: &Stand) -> (&'static str, String) {
    match s {
        Stand::Ask => ("Not connected", "Your browser opens a page of Spotify that asks you once".into()),
        Stand::Asks => ("Waiting for you", "Say yes on the page of Spotify in your browser".into()),
        Stand::In => ("Connected", "Your playlists are in the pill".into()),
        Stand::Wrong(e) => ("That did not work", e.clone()),
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let t = &st.tunes;
    let mut a = ui.p.area().inset(PAD, PAD);
    if t.stand != Stand::In {
        let (title, sub) =
            if st.cfg.spotify.app.is_empty() { ("Your playlists, here in the pill", "Connect your Spotify Premium once. You do not need the Spotify app".to_string()) } else { stands(&t.stand) };
        ui.empty(rect(a.x, a.y, a.w, a.h - 50.0), g::MUSIC, title, &sub);
        let b = a.cut_bottom(36.0).center(170.0, 36.0);
        return match t.stand {
            Stand::Asks => drop(ui.button(b, None, "Open it again", Kind::Normal, Act::Tune(Do::SignIn))),
            _ if st.cfg.spotify.app.is_empty() => drop(ui.button(b, None, "Connect", Kind::Primary, Act::Open(What::Settings(Page::Spotify)))),
            _ => drop(ui.button(b, None, "Connect", Kind::Primary, Act::Tune(Do::SignIn))),
        };
    }
    let mut top = a.cut_top(44.0);
    ui.icon_button(top.cut_right(40.0).center(34.0, 34.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Spotify)));
    top.cut_right(6.0);
    ui.field(top, Field::Songs, "Songs, playlists, albums, artists", Some(g::SEARCH), 14.0);
    a.cut_top(10.0);
    let places = [("Playlists", Place::Playlists), ("Liked songs", Place::Liked), ("Albums", Place::Albums), ("Next up", Place::Next)];
    let items: Vec<_> = places.into_iter().map(|(n, p)| (n.to_string(), t.place == p, Act::Tune(Do::Go(p)))).collect();
    ui.segments(a.cut_top(36.0), &items);
    a.cut_top(10.0);
    if t.now.is_some() {
        now(ui, a.cut_bottom(NOW));
    }
    if head(st) {
        let h = a.cut_top(HEAD);
        title(ui, h);
    }
    if t.items.is_empty() {
        let q = st.query(Field::Songs);
        return match (&t.wrong, &t.place) {
            _ if t.waits => ui.center("One moment", a, 13.0, 400, c.faint),
            // Spotify tells programs like this one only what is in the lists of the user. It plays all of them.
            (Some(_), Place::In(l)) if l.kind() == Some(Of::Playlist) => {
                ui.empty(a, g::MUSIC, "Spotify does not show what is in it", "It does that only for your own playlists, but it plays this one")
            }
            (Some(e), _) => ui.empty(a, g::INFO, "That did not work", e),
            (_, Place::Found(_)) => ui.empty(a, g::SEARCH, tr("Nothing found"), &q),
            (_, Place::Next) => ui.empty(a, g::MUSIC, "Nothing comes next", "Play something, and it is listed here"),
            _ => ui.empty(a, g::MUSIC, tr("Nothing here yet"), ""),
        };
    }
    ui.out.body = Some((a, (t.items.len() + t.more as usize) as f32 * ROW));
}

/// The list one is in, with what can be done with all of it.
fn title(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut a = rect(r.x, r.y, r.w, r.h - 10.0);
    let list = if let Place::In(l) = &st.tunes.place { Some(l) } else { None };
    if let Some(l) = list {
        ui.icon_button(a.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Tune(Do::Back));
        a.cut_left(6.0);
        cover(ui, a.cut_left(46.0).center(46.0, 46.0), &l.picture);
        a.cut_left(12.0);
    } else {
        a.cut_left(4.0);
    }
    if list.is_some() || !st.tunes.items.is_empty() {
        ui.button(a.cut_right(92.0).center(92.0, 32.0), Some(g::PLAY), tr("Play"), Kind::Primary, Act::Tune(Do::All(false)));
        a.cut_right(8.0);
        ui.button(a.cut_right(40.0).center(40.0, 32.0), Some(g::SHUFFLE), "", Kind::Normal, Act::Tune(Do::All(true))).tip = Some("Play in any order".into());
        a.cut_right(10.0);
    }
    match list {
        Some(l) => {
            ui.p.verbatim(|| ui.text(&l.name, rect(a.x, a.cy() - 20.0, a.w, 21.0), 15.0, 600, c.text));
            ui.text(&about(l), rect(a.x, a.cy() + 2.0, a.w, 17.0), 12.0, 400, c.dim);
        }
        None => ui.text("Liked songs", a, 15.0, 600, c.text),
    }
}
fn about(l: &List) -> String {
    let kind = match l.kind() {
        Some(Of::Album) => "Album",
        Some(Of::Artist) => "Artist",
        _ => "Playlist",
    };
    let count = l.count.map(|n| format!("{n} {}", if n == 1 { "song" } else { "songs" })).unwrap_or_default();
    [kind, &l.by, &count].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}
fn cover(ui: &Ui, r: Rect, from: &str) {
    match ui.st.tunes.face(from) {
        Some(b) => ui.p.image(&b, r, 8.0, 1.0),
        None => {
            ui.plate(r, 8.0, ui.c.track);
            ui.p.icon(g::MUSIC, r, r.h * 0.36, ui.c.faint);
        }
    }
}

pub fn body(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area();
    for (n, i) in st.tunes.items.iter().enumerate() {
        row(ui, a.cut_top(ROW).inset(0.0, 2.0), n, i);
    }
    if st.tunes.more {
        let r = a.cut_top(ROW).center(150.0, 32.0);
        ui.button(r, None, if st.tunes.waits { "One moment" } else { "Show more" }, Kind::Quiet, Act::Tune(Do::More));
    }
}
fn row(ui: &mut Ui, r: Rect, n: usize, i: &Item) {
    let (st, c) = (ui.st, ui.c);
    let (name, sub, on) = match i {
        Item::Song(s) => (&s.name, s.by.clone(), st.tunes.now.as_ref().is_some_and(|x| x.song.uri == s.uri)),
        Item::List(l) => (&l.name, about(l), st.tunes.now.as_ref().is_some_and(|x| x.from == l.uri)),
    };
    let act = match i {
        Item::Song(_) => Do::Play(n),
        Item::List(l) => Do::Go(Place::In(l.clone())),
    };
    ui.spot(r, name, 12.0, Act::Tune(act)).detail = sub.clone();
    // The buttons are there for everybody, seen or not; the rest only where somebody sees it.
    let mut q = r.inset(6.0, 0.0);
    let b = q.cut_right(34.0).center(30.0, 30.0);
    match i {
        Item::Song(_) => ui.icon_button(b, g::ADD, "Play it next", Act::Tune(Do::Queue(n))).detail = name.clone(),
        Item::List(_) => ui.icon_button(b, g::PLAY, tr("Play"), Act::Tune(Do::Play(n))).detail = name.clone(),
    }
    if !ui.p.sees(r) {
        return;
    }
    cover(ui, q.cut_left(40.0).center(40.0, 40.0), i.picture());
    q.cut_left(12.0);
    if let Item::Song(s) = i {
        ui.right(&countdown(s.seconds as i64), q.cut_right(44.0), 12.0, 400, c.faint);
        q.cut_right(8.0);
    }
    ui.p.verbatim(|| {
        ui.text(name, rect(q.x, q.cy() - 19.0, q.w, 20.0), 13.5, 600, if on { c.accent } else { c.text });
        ui.text(&sub, rect(q.x, q.cy() + 1.0, q.w, 17.0), 12.0, 400, c.dim);
    });
}

/// What plays, and everything that can be done with it.
fn now(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let t = &st.tunes;
    let Some(n) = &t.now else { return };
    let r = rect(r.x, r.y + 10.0, r.w, r.h - 10.0);
    ui.card(r);
    let mut a = r.inset(12.0, 10.0);
    cover(ui, a.cut_left(62.0), &n.song.picture);
    a.cut_left(12.0);
    let mut top = a.cut_top(36.0);
    for (glyph, label, on, act) in [
        (if n.again == Again::One { g::REPEAT_ONE } else { g::REPEAT }, ["Repeat", "Repeats all of it", "Repeats this song"][n.again as usize], n.again != Again::Off, Do::Again),
        (g::SHUFFLE, if n.mixed { "In any order" } else { "In order" }, n.mixed, Do::Mix),
    ] {
        switch(ui, top.cut_right(32.0), glyph, label, on, act);
    }
    if let Some(on) = t.liked {
        switch(ui, top.cut_right(32.0), if on { g::HEART_FULL } else { g::HEART }, if on { "Take it off your liked songs" } else { "Add it to your liked songs" }, on, Do::Like);
    }
    let keys = top.cut_right(116.0);
    for (x, size, glyph, label, act) in [
        (0.0, 30.0, g::PREV, tr("Previous"), Do::Prev),
        (36.0, 34.0, if n.playing { g::PAUSE } else { g::PLAY }, if n.playing { tr("Pause") } else { tr("Play") }, Do::Toggle),
        (76.0, 30.0, g::NEXT, tr("Next"), Do::Next),
    ] {
        let b = ui.fixed(rect(keys.x + x, keys.cy() - size / 2.0, size, size), keys);
        if act == Do::Toggle {
            ui.button(b, Some(glyph), "", Kind::Primary, Act::Tune(act)).tip = Some(label.into());
        } else {
            ui.icon_button(b, glyph, label, Act::Tune(act));
        }
    }
    top.cut_right(8.0);
    ui.p.verbatim(|| {
        ui.text(&n.song.name, rect(top.x, top.y - 1.0, top.w, 19.0), 13.5, 600, c.text);
        ui.text(if t.starts { "One moment" } else { &n.song.by }, rect(top.x, top.y + 18.0, top.w, 17.0), 12.0, 400, c.dim);
    });
    let mut line = a.cut_bottom(20.0);
    loudness(ui, line.cut_right(118.0));
    line.cut_right(14.0);
    let (at, all) = (t.at(), n.song.seconds.max(1) as f64);
    let mut ends = [at, all].map(|s| countdown(s as i64));
    let w = ui.p.measure("00:00", 11.5, 400) + 8.0;
    if st.rtl {
        ends.reverse();
    }
    ui.text(&ends[0], line.cut_left(w), 11.5, 400, c.dim);
    ui.right(&ends[1], line.cut_right(w), 11.5, 400, c.dim);
    let v = (at / all).clamp(0.0, 1.0) as f32;
    thin(ui, line, v, tr("Position"), Slide::Tune);
}
fn switch(ui: &mut Ui, r: Rect, glyph: char, label: &str, on: bool, act: Do) {
    let b = r.center(30.0, 30.0);
    ui.icon_button(b, glyph, label, Act::Tune(act)).role = Role::Toggle(on);
    if on {
        ui.p.icon(glyph, b, 15.0, ui.c.accent);
    }
}
fn thin(ui: &mut Ui, line: Rect, v: f32, label: &str, slide: Slide) {
    let c = ui.c;
    let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
    // A song runs from left to right in every language.
    let place = |ui: &Ui, r: Rect| if slide == Slide::Tune { ui.fixed(r, bar) } else { r };
    ui.p.fill(bar, 2.0, c.track);
    ui.p.fill(place(ui, rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0)), 2.0, if slide == Slide::Tune { c.accent } else { c.dim });
    ui.p.circle(place(ui, rect(bar.x + bar.w * v, bar.y, 0.0, 4.0)).x, bar.cy(), 5.0, c.text);
    let s = ui.spot(line, label, 0.0, Act::Slide(slide));
    (s.role, s.glow, s.value) = (Role::Slider, None, v);
}
/// How loud Spotify is, apart from everything else.
pub fn loudness(ui: &mut Ui, mut r: Rect) {
    let v = ui.st.cfg.spotify.volume;
    ui.p.icon(super::bar::loud(v), r.cut_left(24.0), 14.0, ui.c.dim);
    r.cut_right(5.0);
    thin(ui, r.inset(3.0, 0.0).center(r.w - 6.0, 20.0f32.min(r.h)), v, &pair(tr("Volume"), "Spotify"), Slide::Loud);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    fn shown(st: &State) -> Out {
        let ctx = screen(1000.0);
        Easel::new().draw(st, ctx, size(st, ctx), draw)
    }
    #[test]
    fn without_a_sign_in_there_is_one_way_on() {
        let mut st = state();
        let leads = |st: &State, in_here: bool| {
            let o = shown(st);
            o.spots.len() == 1 && if in_here { matches!(&o.spots[0].act, Act::Tune(Do::SignIn)) } else { matches!(&o.spots[0].act, Act::Open(What::Settings(Page::Spotify))) }
        };
        assert!(leads(&st, false));
        st.cfg.spotify.app = "0".repeat(32);
        assert!(leads(&st, true));
        st.tunes.stand = Stand::Asks;
        assert!(leads(&st, true), "its page may have been closed");
    }
    #[test]
    fn what_plays_has_its_buttons() {
        let mut st = state();
        st.tunes.place = Place::Liked;
        crate::tune::sample(&mut st.tunes);
        let o = shown(&st);
        for d in [Do::Toggle, Do::Next, Do::Prev, Do::Mix, Do::Again, Do::Like, Do::All(true), Do::All(false)] {
            assert!(o.spots.iter().any(|s| matches!(&s.act, Act::Tune(x) if *x == d)), "{d:?}");
        }
        assert!(o.body.is_some_and(|b| b.1 == 6.0 * ROW));
        st.tunes.liked = None;
        assert!(!shown(&st).spots.iter().any(|s| matches!(s.act, Act::Tune(Do::Like))), "until Spotify says whether it is liked");
    }
    #[test]
    fn a_list_says_what_it_is() {
        let l = List { uri: format!("spotify:album:{}", "0".repeat(22)), by: "Ada".into(), count: Some(1), ..Default::default() };
        assert_eq!(about(&l), "Album · Ada · 1 song");
    }
}
