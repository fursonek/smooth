//! Spotify: what is looked at, and what plays. All of it comes when somebody asks for it, and nothing before.
use crate::app::{App, Tick};
use crate::jobs::Msg;
use crate::state::*;
use crate::views::topic;
use smooth_compose::Bitmap;
use smooth_core::edit::TextBox;
use smooth_core::spotify::{app, Item, List, Now, Place, Play, Song};
use smooth_platform::image::{self, Pixels};
use smooth_platform::spotify::{self, Ask, Line, Said, Stand};
use smooth_platform::util::{open, thread};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

/// The pictures are small, and only as sharp as the largest scale needs them.
const FACE: u32 = 96;
const BYTES: usize = 2 << 20;
/// More than this is only kept while it is on the screen.
const FACES: usize = 300;
/// What Windows calls the program that plays for us.
const PLAYER: &str = "msedgewebview2.exe";

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    SignIn,
    /// Forget that, and which application it was for.
    Forget,
    Go(Place),
    /// To where one was before.
    Back,
    More,
    /// The one in that place of the list.
    Play(usize),
    /// The whole list, or what is liked; `true`: mixed.
    All(bool),
    Toggle,
    Next,
    Prev,
    Mix,
    Again,
    Like,
    Queue(usize),
}
pub enum News {
    Said(Said),
    Face(String, Option<Pixels>),
}

#[derive(Default)]
pub struct Tunes {
    pub stand: Stand,
    line: Option<Line>,
    pub place: Place,
    /// Where one came from, the last at the end.
    pub way: Vec<Place>,
    pub items: Vec<Item>,
    pub more: bool,
    /// An answer is on its way.
    pub waits: bool,
    pub wrong: Option<String>,
    pub now: Option<Now>,
    pub since: Option<Instant>,
    pub liked: Option<bool>,
    /// The player is being started, which takes some seconds.
    pub starts: bool,
    /// By where they come from. `None`: on its way, or not to be had.
    faces: HashMap<String, Option<Rc<Bitmap>>>,
}
impl Tunes {
    pub fn face(&self, from: &str) -> Option<Rc<Bitmap>> {
        self.faces.get(from).cloned().flatten()
    }
    /// The second of the song.
    pub fn at(&self) -> f64 {
        let Some(n) = &self.now else { return 0.0 };
        let gone = self.since.filter(|_| n.playing).map_or(0.0, |s| s.elapsed().as_secs_f64());
        (n.at + gone).min(n.song.seconds.max(1) as f64)
    }
    /// Whether what Windows knows as playing comes from here.
    pub fn plays(&self, source: &str) -> bool {
        self.now.is_some() && source.eq_ignore_ascii_case(PLAYER)
    }
    fn ask(&self, a: Ask) {
        if let Some(l) = &self.line {
            l.ask(a);
        }
    }
    fn songs(&self) -> Vec<String> {
        self.items.iter().filter_map(|i| if let Item::Song(s) = i { Some(s.uri.clone()) } else { None }).collect()
    }
    /// What to play for the one in that place.
    fn from(&self, n: usize) -> Option<(Play, bool)> {
        Some(match self.items.get(n)? {
            Item::List(l) => (Play { from: l.uri.clone(), ..Default::default() }, false),
            Item::Song(s) => {
                let from = if let Place::In(l) = &self.place { l.uri.clone() } else { String::new() };
                // What was found has nothing to do with each other, so only the one that was chosen plays.
                let songs = if matches!(self.place, Place::Found(_)) { vec![s.uri.clone()] } else { self.songs() };
                (Play { from, first: s.uri.clone(), songs, ..Default::default() }, self.place == Place::Liked)
            }
        })
    }
    fn whole(&self) -> Option<(Play, bool)> {
        let from = match &self.place {
            Place::In(l) => l.uri.clone(),
            Place::Liked => String::new(),
            _ => return None,
        };
        Some((Play { from, songs: self.songs(), ..Default::default() }, self.place == Place::Liked))
    }
}
/// What is shown in pictures of it.
pub fn sample(t: &mut Tunes) {
    let id = |n: usize| format!("{n:022}");
    let plain = |n: usize, name: &str, by: &str, seconds| Song { uri: format!("spotify:track:{}", id(n)), name: name.into(), by: by.into(), album: "Evening".into(), seconds, ..Default::default() };
    let song = |n, name, by, seconds| Item::Song(plain(n, name, by, seconds));
    let list = |n: usize, name: &str, by: &str, count| Item::List(List { uri: format!("spotify:playlist:{}", id(n)), name: name.into(), by: by.into(), count: Some(count), ..Default::default() });
    t.stand = Stand::In;
    t.items = match t.place {
        Place::Playlists => vec![
            list(1, "Late at night", "You", 84),
            list(2, "Running", "You", 41),
            list(3, "With friends", "Mia", 126),
            list(4, "Songs without words", "You", 37),
            list(5, "On the road", "You", 212),
            list(6, "Rainy Sunday", "You", 58),
        ],
        _ => vec![
            song(1, "Northern Lights", "Ada", 214),
            song(2, "A Small Boat", "Ben & Mia", 187),
            song(3, "Glass", "Yusuf", 242),
            song(4, "The Long Way Home", "Ada, Yusuf", 305),
            song(5, "Paper Planes at Dusk", "The Neighbours", 198),
            song(6, "Until the Morning", "Mia", 226),
        ],
    };
    (t.now, t.liked) = (Some(Now { song: plain(2, "A Small Boat", "Ben & Mia", 187), playing: false, at: 71.0, mixed: true, ..Default::default() }), Some(true));
}

impl App {
    /// Starts anew with the application from the settings. Nothing goes out for that.
    pub fn follow_tunes(&mut self, ask: bool) {
        // Each copy would make the pass of the other one worthless when it gets a new one.
        if self.run.trial && !crate::loads::alone() {
            return;
        }
        // The old one has to be gone first: both would want the same folder.
        self.st.tunes = Tunes::default();
        self.dirty |= topic::TUNES;
        let Some(app) = app(&self.st.cfg.spotify.app) else { return };
        if !self.st.cfg.bar.met_spotify {
            self.set(|c| c.bar.meet_spotify());
        }
        let c = &self.st.cfg.spotify;
        let link = self.link.clone();
        let line = spotify::open(app, c.volume, move |s| link.send(Msg::Tune(News::Said(s))));
        if ask {
            line.ask(Ask::SignIn);
        }
        self.st.tunes.line = Some(line);
    }
    /// The panel opens: what it shows may be from long ago.
    pub fn open_tunes(&mut self) {
        self.st.drafts.insert(Field::Songs, TextBox::default());
        let t = &mut self.st.tunes;
        if matches!(t.place, Place::Found(_)) {
            (t.place, t.way) = (Place::Playlists, vec![]);
        }
        if t.stand == Stand::In {
            let p = t.place.clone();
            self.look_at(p, true);
            self.set_field(Some(Field::Songs));
        }
    }
    fn look_at(&mut self, p: Place, again: bool) {
        let t = &mut self.st.tunes;
        if t.place != p || !again {
            t.items.clear();
        }
        (t.place, t.more, t.wrong, t.waits) = (p.clone(), false, None, true);
        t.ask(Ask::Look(p, 0));
        self.dirty |= topic::TUNES | topic::VIEW;
    }
    /// Something else is typed.
    pub fn find_songs(&mut self) {
        let q = self.st.query(Field::Songs).trim().to_string();
        let t = &mut self.st.tunes;
        if t.stand != Stand::In {
            return;
        }
        if q.is_empty() {
            if matches!(t.place, Place::Found(_)) {
                let back = t.way.pop().unwrap_or_default();
                self.look_at(back, false);
            }
            return;
        }
        if t.place == Place::Found(q.clone()) {
            return;
        }
        if !matches!(t.place, Place::Found(_)) {
            t.way.push(t.place.clone());
        }
        // What was found before stays until there is something better.
        (t.place, t.more, t.waits) = (Place::Found(q.clone()), false, true);
        t.ask(Ask::Look(Place::Found(q), 0));
        self.dirty |= topic::TUNES;
    }
    pub fn tune(&mut self, d: Do) {
        let t = &mut self.st.tunes;
        match d {
            Do::SignIn => match &t.line {
                Some(l) => l.ask(Ask::SignIn),
                None => self.follow_tunes(true),
            },
            Do::Forget => {
                self.set(|c| c.spotify.app.clear());
                // Only now: until the line is closed it could be written once more.
                spotify::forget();
            }
            Do::Go(p) => {
                // From what was found one comes back to it, from one of the main places to nowhere.
                if matches!(p, Place::In(_)) {
                    t.way.push(t.place.clone());
                } else {
                    t.way.clear();
                    self.st.drafts.insert(Field::Songs, TextBox::default());
                }
                self.look_at(p, false);
            }
            Do::Back => {
                let p = t.way.pop().unwrap_or_default();
                self.look_at(p, false);
            }
            Do::More if !t.waits => {
                t.waits = true;
                let (p, n) = (t.place.clone(), t.items.len());
                t.ask(Ask::Look(p, n));
            }
            Do::More => {}
            Do::Play(n) => {
                if let Some((p, liked)) = t.from(n) {
                    t.ask(if liked { Ask::Liked(p) } else { Ask::Play(p) });
                }
            }
            Do::All(mixed) => {
                if let Some((mut p, liked)) = t.whole() {
                    if mixed && !p.songs.is_empty() {
                        // Otherwise the first would always be the same one.
                        let n = smooth_platform::util::now().unsigned_abs() as usize % p.songs.len();
                        p.first = p.songs[n].clone();
                    }
                    p.mixed = Some(mixed);
                    t.ask(if liked { Ask::Liked(p) } else { Ask::Play(p) });
                }
            }
            Do::Toggle => {
                if let Some(n) = &mut t.now {
                    // It answers in a moment; until then this is what will be.
                    (n.at, n.playing) = (t.since.filter(|_| n.playing).map_or(n.at, |s| n.at + s.elapsed().as_secs_f64()), !n.playing);
                    t.since = Some(Instant::now());
                }
                t.ask(Ask::Toggle);
            }
            Do::Next => t.ask(Ask::Next),
            Do::Prev => t.ask(Ask::Back),
            Do::Mix => {
                if let Some(n) = &mut t.now {
                    n.mixed ^= true;
                    let on = n.mixed;
                    t.ask(Ask::Mix(on));
                }
            }
            Do::Again => {
                if let Some(n) = &mut t.now {
                    n.again = n.again.next();
                    let a = n.again;
                    t.ask(Ask::Again(a));
                }
            }
            Do::Like => {
                if let (Some(n), Some(on)) = (&t.now, t.liked) {
                    t.liked = Some(!on);
                    t.ask(Ask::Like(n.song.uri.clone(), !on));
                }
            }
            Do::Queue(n) => {
                if let Some(Item::Song(s)) = t.items.get(n) {
                    t.ask(Ask::Queue(s.uri.clone()));
                }
            }
        }
        self.dirty |= topic::TUNES;
    }
    /// The slider of the song was let go.
    pub fn seek_tune(&mut self) {
        let t = &self.st.tunes;
        t.ask(Ask::Seek(t.at()));
    }
    pub fn drag_tune(&mut self, v: f32) {
        let t = &mut self.st.tunes;
        if let Some(n) = &mut t.now {
            n.at = n.song.seconds as f64 * v as f64;
            t.since = Some(Instant::now());
        }
        self.dirty |= topic::TUNES;
    }
    pub fn tune_volume(&mut self, v: f32) {
        self.set(|c| c.spotify.volume = (v * 100.0).round() / 100.0);
        self.st.tunes.ask(Ask::Volume(v));
        self.dirty |= topic::TUNES | topic::MEDIA;
    }

    pub fn tune_news(&mut self, n: News) {
        self.dirty |= topic::TUNES;
        let open_now = self.panel() == Some(&What::Spotify);
        let t = &mut self.st.tunes;
        if t.line.is_none() {
            return;
        }
        match n {
            News::Said(Said::Open(u)) => drop(open(&u)),
            News::Said(Said::Stand(s)) => {
                let begins = s == Stand::In && t.stand != Stand::In;
                t.stand = s;
                self.dirty |= topic::VIEW;
                if begins && open_now {
                    self.open_tunes();
                }
            }
            News::Said(Said::Found(p, from, all, more)) => {
                // One that has been left since.
                if p != t.place || from != 0 && from != t.items.len() {
                    return;
                }
                t.items.truncate(from);
                t.items.extend(all);
                (t.more, t.waits, t.wrong) = (more, false, None);
                self.fetch_covers();
            }
            News::Said(Said::Missing(p, e)) => {
                if p == t.place {
                    (t.waits, t.more) = (false, false);
                    t.wrong = Some(e);
                }
            }
            News::Said(Said::Starts) => t.starts = true,
            News::Said(Said::Now(n)) => {
                let new = n.as_ref().map(|n| &n.song.uri) != t.now.as_ref().map(|n| &n.song.uri);
                if n.as_ref().is_some_and(|n| n.playing) || n.is_none() {
                    t.starts = false;
                }
                (t.now, t.since) = (n, Some(Instant::now()));
                self.dirty |= topic::MEDIA;
                if new {
                    t.liked = None;
                    if let Some(n) = &t.now {
                        t.ask(Ask::Likes(n.song.uri.clone()));
                    }
                    self.fetch_covers();
                    if self.panel() == Some(&What::Spotify) && self.st.tunes.place == Place::Next {
                        self.look_at(Place::Next, true);
                    }
                }
            }
            News::Said(Said::Likes(uri, on)) => {
                if t.now.as_ref().is_some_and(|n| n.song.uri == uri) {
                    t.liked = Some(on);
                }
            }
            News::Said(Said::Queued) => self.say("It plays next", ""),
            News::Said(Said::Failed(e)) => {
                t.starts = false;
                self.say("Spotify", &e);
            }
            News::Face(k, p) => {
                if let Some(f) = t.faces.get_mut(&k) {
                    *f = p.map(|p| Bitmap::new(p.w, p.h, p.bgra));
                }
            }
        }
    }
    fn fetch_covers(&mut self) {
        let t = &mut self.st.tunes;
        let playing = t.now.as_ref().map(|n| n.song.picture.as_str());
        let wanted: HashSet<String> = t.items.iter().map(Item::picture).chain(playing).filter(|p| !p.is_empty()).map(str::to_string).collect();
        if t.faces.len() > FACES {
            t.faces.retain(|k, _| wanted.contains(k));
        }
        let new: Vec<String> = wanted.into_iter().filter(|k| !t.faces.contains_key(k)).collect();
        if new.is_empty() {
            return;
        }
        t.faces.extend(new.iter().map(|k| (k.clone(), None)));
        let link = self.link.clone();
        thread("covers", move || {
            for k in new {
                let p = smooth_platform::web::fetch(&k, BYTES, |_| {}).and_then(|b| image::decode(&b, FACE)).ok();
                link.send(Msg::Tune(News::Face(k, p)));
            }
        });
    }
    /// Somebody types; the question waits until they have a moment.
    pub fn later_songs(&mut self) {
        self.later(Tick::Songs, 350);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(n: usize) -> Item {
        Item::Song(Song { uri: format!("s{n}"), ..Default::default() })
    }
    #[test]
    fn a_song_goes_on_with_what_it_is_in() {
        let list = List { uri: "list".into(), ..Default::default() };
        let mut t = Tunes { place: Place::In(list), items: (0..3).map(song).collect(), ..Default::default() };
        let (p, liked) = t.from(1).unwrap();
        assert_eq!((p.from.as_str(), p.first.as_str(), p.songs.len(), liked), ("list", "s1", 3, false));
        assert_eq!(t.whole().unwrap().0.first, "");
        t.place = Place::Liked;
        assert!(t.from(1).unwrap().1 && t.whole().unwrap().1);
        t.place = Place::Found("x".into());
        assert_eq!(t.from(1).unwrap().0.songs, ["s1"]);
        assert!(t.whole().is_none() && t.from(9).is_none());
    }
    #[test]
    fn only_our_own_player_is_ours() {
        let mut t = Tunes::default();
        assert!(!t.plays("msedgewebview2.exe"), "another program can have one as well");
        sample(&mut t);
        assert!(t.plays("MSEdgeWebView2.exe") && !t.plays("Spotify.exe"));
        assert_eq!(t.at(), 71.0, "it stands still while it is paused");
    }
}
