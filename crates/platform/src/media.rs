//! What is playing, from whichever app plays it.
use crate::image::{self, Pixels};
use crate::Post;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::*;
use windows_future::{AsyncStatus, IAsyncOperation};

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;

#[derive(Clone, Debug)]
pub struct Track {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
    /// Seconds at the moment `at`.
    pub position: f64,
    pub duration: f64,
    pub at: Instant,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    /// Its place among all that offer something to play, and how many these are.
    pub source: Option<usize>,
    pub sources: usize,
}
impl Track {
    pub fn now(&self) -> f64 {
        let p = self.position + if self.playing { self.at.elapsed().as_secs_f64() } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover
            && (&self.app, &self.title, &self.artist, self.playing, self.duration, self.can_next, self.can_prev, self.can_seek)
                == (&o.app, &o.title, &o.artist, o.playing, o.duration, o.can_next, o.can_prev, o.can_seek)
            && (self.source, self.sources) == (o.source, o.sources)
            && (self.now() - o.now()).abs() < 1.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// Sessions came or went; look again.
    Sessions,
    /// Something about the current one changed.
    Changed,
    /// Title or cover changed.
    Song,
    Toggle,
    Next,
    Prev,
    Seek(f64),
    /// Follow the one in this place.
    Source(usize),
    Players,
    Preview(u64, Button),
    /// Title or cover of one of the players changed; it knows itself which one.
    Tunes,
    /// Follow this one.
    Pick(u64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    Play,
    Pause,
    Next,
}

/// Window previews need only the transport state, even for players that are not current.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub key: u64,
    pub app: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
}

/// One of the players, with what it plays.
#[derive(Clone, Debug)]
pub struct Song {
    pub player: Player,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    /// The one that `Track` is about.
    pub front: bool,
}
impl PartialEq for Song {
    fn eq(&self, o: &Self) -> bool {
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover && (&self.player, &self.title, &self.artist, self.front) == (&o.player, &o.title, &o.artist, o.front)
    }
}

/// Title, artist and cover.
type Tune = (String, String, Option<Arc<Pixels>>);
/// What a player plays now. The same picture object when nothing changed, so nothing is redrawn.
fn tune(s: &Session, was: &Tune) -> Option<Tune> {
    let p = answer(s.TryGetMediaPropertiesAsync()).ok()?;
    let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
    let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
    let new = p.Thumbnail().ok().and_then(|t| cover(&t));
    let same = was.0 == title && was.1 == artist && was.2.as_deref() == new.as_ref();
    Some(if same { was.clone() } else { (title, artist, new.map(Arc::new)) })
}
fn plays(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|p| p == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
}

struct Transport {
    key: u64,
    app: String,
    session: Session,
    token: i64,
    tune_token: i64,
    tune: Tune,
    /// Whether its tune has to be read, and how often it had no cover.
    stale: Arc<AtomicBool>,
    bare: u8,
}
impl Transport {
    fn new(key: u64, session: Session, tx: &Sender<Cmd>) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let own = tx.clone();
        let token = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = own.send(Cmd::Players);
            Ok(())
        }))?;
        let (own, stale) = (tx.clone(), Arc::new(AtomicBool::new(true)));
        let old = stale.clone();
        let tune_token = session
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                old.store(true, Relaxed);
                let _ = own.send(Cmd::Tunes);
                Ok(())
            }))
            .unwrap_or_default();
        Ok(Self { key, app, session, token, tune_token, tune: Default::default(), stale, bare: 0 })
    }

    /// Read what it plays, if that may have changed. A cover that is missing is asked for once more.
    fn renew(&mut self) {
        if self.stale.swap(false, Relaxed) {
            self.bare = 0;
        } else if self.tune.0.is_empty() || self.tune.2.is_some() || self.bare > 1 {
            return;
        }
        if let Some(t) = tune(&self.session, &self.tune) {
            self.tune = t;
        }
        self.bare += self.tune.2.is_none() as u8;
    }

    fn state(&self) -> Result<Player> {
        let info = self.session.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        Ok(Player {
            key: self.key,
            app: self.app.clone(),
            playing,
            can_play_pause: c.IsPlayPauseToggleEnabled()? || if playing { c.IsPauseEnabled()? } else { c.IsPlayEnabled()? },
            can_prev: c.IsPreviousEnabled()?,
            can_next: c.IsNextEnabled()?,
        })
    }

    fn press(&self, button: Button) -> Result<()> {
        let s = &self.session;
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        match button {
            Button::Previous if c.IsPreviousEnabled()? => {
                s.TrySkipPreviousAsync()?;
            }
            Button::Next if c.IsNextEnabled()? => {
                s.TrySkipNextAsync()?;
            }
            Button::Pause if playing && c.IsPauseEnabled()? => {
                s.TryPauseAsync()?;
            }
            Button::Play if !playing && c.IsPlayEnabled()? => {
                s.TryPlayAsync()?;
            }
            Button::Play | Button::Pause if playing == (button == Button::Pause) && c.IsPlayPauseToggleEnabled()? => {
                s.TryTogglePlayPauseAsync()?;
            }
            _ => {}
        }
        Ok(())
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.token);
        let _ = self.session.RemoveMediaPropertiesChanged(self.tune_token);
    }
}

/// What Windows announced since the last look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct News {
    sessions: bool,
    players: bool,
    song: bool,
}
/// Players announce every change several times over, and Windows does it on threads of its own that are still busy with the session
/// when the first word arrives. So let it finish before asking the same session about it.
const SETTLE: Duration = Duration::from_millis(40);

/// All the news of a moment, up to the first thing the user wants, which does not wait.
fn gather(first: Cmd, rx: &Receiver<Cmd>) -> (News, Option<Cmd>) {
    let (mut news, mut next, until) = (News::default(), first, Instant::now() + SETTLE);
    loop {
        match next {
            Cmd::Sessions => news.sessions = true,
            Cmd::Players => news.players = true,
            Cmd::Song => news.song = true,
            Cmd::Changed | Cmd::Tunes => {}
            wish => return (news, Some(wish)),
        }
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(c) => next = c,
            Err(_) => return (news, None),
        }
    }
}

/// The answer of a player or of Windows. One that hangs must not keep this thread for ever.
fn answer<T: RuntimeType + 'static>(asked: Result<IAsyncOperation<T>>) -> Result<T> {
    let (asked, until) = (asked?, Instant::now() + Duration::from_secs(3));
    while asked.Status()? == AsyncStatus::Started {
        if Instant::now() > until {
            let _ = asked.Cancel();
            return Err(Error::from_hresult(windows::Win32::Foundation::E_ABORT));
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    asked.GetResults()
}
/// Windows refuses while players come and go. Without another try there would be no music until the next start.
fn manager() -> Option<Manager> {
    [0, 1, 2, 5, 15, 60, 300].into_iter().find_map(|wait| {
        std::thread::sleep(Duration::from_secs(wait));
        answer(Manager::RequestAsync()).ok()
    })
}

const TICKS: f64 = 1e7;

fn cover(r: &IRandomAccessStreamReference) -> Option<Pixels> {
    let s = answer(r.OpenReadAsync()).ok()?;
    let rd = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    // Some players do not know the size beforehand, or hand it over in pieces.
    let mut b = vec![];
    loop {
        let (at, n) = (b.len(), answer::<u32>(rd.LoadAsync(1 << 16).and_then(|a| a.cast())).ok()? as usize);
        if n == 0 {
            return image::decode(&b, 400).ok();
        }
        if at + n > 20_000_000 {
            return None;
        }
        b.resize(at + n, 0);
        rd.ReadBytes(&mut b[at..]).ok()?;
    }
}

static QUIET: Mutex<Vec<String>> = Mutex::new(vec![]);
/// These players only come up when no other one plays. `Cmd::Sessions` makes it count at once.
pub fn quiet(players: &[String]) {
    *QUIET.lock().unwrap() = players.to_vec();
}
/// Whose music to follow. Windows says who is `current`; if that is a quiet one, whoever plays comes first, or the one `before`.
fn follow<'a>(current: &'a str, before: &'a str, players: &'a [Player], quiet: &[String]) -> &'a str {
    let loud = |p: &&Player| !quiet.contains(&p.app);
    if !quiet.iter().any(|q| q == current) {
        return current;
    }
    let plays = players.iter().filter(loud).find(|p| p.playing);
    plays.or_else(|| players.iter().filter(loud).find(|p| p.app == before)).map_or(current, |p| &p.app)
}

struct Watch {
    session: Session,
    tokens: [i64; 3],
}
impl Watch {
    fn new(session: Session, tx: &Sender<Cmd>) -> Result<Watch> {
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(c);
                Ok(())
            }
        };
        let (a, b, c) = (send(Cmd::Song), send(Cmd::Changed), send(Cmd::Changed));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| a()))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| b()))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| c()))?,
        ];
        Ok(Watch { session, tokens })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

fn name(s: &Session) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default()
}
/// The place of a player among all of them. Windows may hand out another object for the same one; then its name tells, if it is
/// the only one of that name. A browser can have several.
fn place<T: PartialEq>(all: &[T], one: &T, app: &str, name: impl Fn(&T) -> String) -> Option<usize> {
    all.iter().position(|x| x == one).or_else(|| {
        let mut same = (0..all.len()).filter(|i| name(&all[*i]) == app);
        same.next().filter(|_| same.next().is_none())
    })
}

fn read(s: &Session, song: &(String, String, Option<Arc<Pixels>>), all: &[Session]) -> Result<(Track, f64)> {
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let t = s.GetTimelineProperties()?;
    let playing = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let start = (t.StartTime()?.Duration as f64 / TICKS).max(0.0);
    let end = t.EndTime()?.Duration as f64 / TICKS - start;
    // The position is as old as its timestamp says.
    let stamp = t.LastUpdatedTime()?.UniversalTime as f64 / TICKS - 11_644_473_600.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let age = if playing && stamp > 1e9 { (now - stamp).clamp(0.0, 6.0 * 3600.0) } else { 0.0 };
    Ok((
        Track {
            app: name(s),
            title: song.0.clone(),
            artist: song.1.clone(),
            cover: song.2.clone(),
            playing,
            position: (t.Position()?.Duration as f64 / TICKS - start + age).max(0.0),
            duration: end.max(0.0),
            at: Instant::now(),
            can_next: c.IsNextEnabled()?,
            can_prev: c.IsPreviousEnabled()?,
            can_seek: c.IsPlaybackPositionEnabled()? && end > 0.0,
            source: place(all, s, &name(s), name),
            sources: all.len(),
        },
        start,
    ))
}

pub fn start(post: Post<Option<Track>>, post_players: Post<Vec<Player>>, post_songs: Post<Vec<Song>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("media", move || {
        let Some(m) = manager() else { return };
        let send = own.clone();
        let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let send = own.clone();
        let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let mut watch: Option<Watch> = None;
        let mut picked: Option<(Session, String)> = None;
        let mut song = (String::new(), String::new(), None);
        // Has a missing cover been asked for a second time?
        let mut again = false;
        let mut last: Option<Track> = None;
        let mut start = 0.0f64;
        let (mut news, mut wish) = (News { sessions: true, ..Default::default() }, None);
        let mut transports: Vec<Transport> = Vec::new();
        let mut players: Vec<Player> = Vec::new();
        let mut songs: Vec<Song> = Vec::new();
        let mut sequence = 0;
        let mut all: Vec<Session> = vec![];
        loop {
            if news.sessions {
                all = m.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
                // Windows also says so when only the current player changes: a session that is still there keeps its key
                // and its subscription. A stale preview click must never control a replacement session.
                let mut old = std::mem::take(&mut transports);
                transports = all
                    .iter()
                    .filter_map(|s| match old.iter().position(|t: &Transport| t.session == *s) {
                        Some(i) => Some(old.swap_remove(i)),
                        None => {
                            sequence += 1;
                            Transport::new(sequence, s.clone(), &own).ok()
                        }
                    })
                    .collect();
            }
            if let Some(Cmd::Preview(key, button)) = wish {
                if let Some(p) = transports.iter().find(|p| p.key == key) {
                    let _ = p.press(button);
                }
            }
            let mut turn = false;
            if news.sessions || news.players {
                let next: Vec<_> = transports.iter().filter_map(|p| p.state().ok()).collect();
                // What starts while the chosen one is silent is followed again, or an old choice would hide it.
                let started = next.iter().any(|p| p.playing && !players.iter().any(|o| o.key == p.key && o.playing));
                if started && picked.is_some() && !watch.as_ref().is_some_and(|w| plays(&w.session)) {
                    (picked, turn) = (None, true);
                }
                if players != next {
                    players = next;
                    post_players(players.clone());
                }
            }
            let other = match wish {
                Some(Cmd::Source(i)) => all.get(i).map(|s| (s.clone(), name(s))),
                Some(Cmd::Pick(key)) => transports.iter().find(|p| p.key == key).map(|p| (p.session.clone(), p.app.clone())),
                _ => None,
            };
            turn |= other.is_some();
            picked = other.or(picked);
            let quiet = QUIET.lock().unwrap().clone();
            if news.sessions || turn || watch.is_none() || news.players && !quiet.is_empty() {
                let of = |app: &str| all.iter().find(|s| name(s) == app).cloned();
                let before = watch.as_ref().map(|w| name(&w.session)).unwrap_or_default();
                let chosen = picked.as_ref().and_then(|(s, app)| Some(all[place(&all, s, app, name)?].clone())).or_else(|| {
                    let current = m.GetCurrentSession().ok()?;
                    let id = name(&current);
                    let app = follow(&id, &before, &players, &quiet);
                    if app == id {
                        Some(current)
                    } else {
                        of(app)
                    }
                });
                // Without news of sessions they are the ones they were, whatever object Windows hands out for them.
                let same = matches!((&watch, &chosen), (Some(w), Some(c)) if w.session == *c || !news.sessions && !turn && name(c) == before);
                if !same {
                    watch = chosen.and_then(|c| Watch::new(c, &own).ok());
                    news.song = true;
                }
            }
            if let Some(w) = &watch {
                let s = &w.session;
                let _ = match wish {
                    Some(Cmd::Toggle) => s.TryTogglePlayPauseAsync().map(|_| ()),
                    Some(Cmd::Next) => s.TrySkipNextAsync().map(|_| ()),
                    Some(Cmd::Prev) => s.TrySkipPreviousAsync().map(|_| ()),
                    Some(Cmd::Seek(t)) => s.TryChangePlaybackPositionAsync(((t.max(0.0) + start) * TICKS) as i64).map(|_| ()),
                    _ => Ok(()),
                };
                if !(news.song || again || song.0.is_empty()) && song.2.is_none() {
                    (news.song, again) = (true, true);
                }
                if news.song {
                    if let Ok(p) = answer(s.TryGetMediaPropertiesAsync()) {
                        let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                        let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
                        let new = p.Thumbnail().ok().and_then(|t| cover(&t));
                        // Keep the same picture object when nothing changed, so nothing is redrawn.
                        let keep = song.0 == title && song.1 == artist && song.2.as_deref() == new.as_ref();
                        if !keep {
                            again &= song.0 == title && song.1 == artist;
                            song = (title, artist, new.map(Arc::new));
                        }
                    }
                }
            } else {
                song = Default::default();
            }
            let got = watch.as_ref().and_then(|w| read(&w.session, &song, &all).ok()).filter(|(t, _)| !t.title.is_empty());
            start = got.as_ref().map_or(0.0, |(_, s)| *s);
            let now = got.map(|(t, _)| t);
            if now != last {
                last = now.clone();
                post(now);
            }
            let front = watch.as_ref().and_then(|w| {
                let sessions: Vec<Session> = transports.iter().map(|p| p.session.clone()).collect();
                place(&sessions, &w.session, &name(&w.session), name)
            });
            // The one in front is read already. When another one takes its place, it is still to be read as a player.
            transports.iter_mut().enumerate().filter(|(i, _)| Some(*i) != front).for_each(|(_, p)| p.renew());
            let next: Vec<Song> = transports
                .iter()
                .enumerate()
                .filter_map(|(i, p)| {
                    let front = Some(i) == front;
                    let (title, artist, cover) = if front { song.clone() } else { p.tune.clone() };
                    let player = players.iter().find(|x| x.key == p.key).filter(|_| !title.is_empty())?.clone();
                    Some(Song { player, title, artist, cover, front })
                })
                .collect();
            if songs != next {
                songs = next;
                post_songs(songs.clone());
            }
            (news, wish) = match rx.recv() {
                Ok(c) => gather(c, &rx),
                Err(_) => break,
            };
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_quiet_player_leaves_the_place_to_another() {
        let player = |app: &str, playing| Player { key: 0, app: app.into(), playing, can_play_pause: true, can_prev: true, can_next: true };
        let quiet = ["video".to_string()];
        let both = [player("video", true), player("songs", true)];
        assert_eq!(follow("video", "", &both, &[]), "video");
        assert_eq!(follow("video", "", &both, &quiet), "songs");
        assert_eq!(follow("songs", "", &both, &quiet), "songs");
        // Paused, it stays until something else plays.
        let paused = [player("video", true), player("songs", false), player("radio", false)];
        assert_eq!(follow("video", "songs", &paused, &quiet), "songs");
        assert_eq!(follow("video", "", &paused, &quiet), "video");
    }
    #[test]
    fn a_player_is_found_by_its_name_only_if_that_is_its_own() {
        let name = |s: &(i32, &str)| s.1.to_string();
        let all = [(1, "browser"), (2, "browser"), (3, "songs")];
        assert_eq!(place(&all, &(2, "browser"), "browser", name), Some(1));
        assert_eq!(place(&all, &(7, "songs"), "songs", name), Some(2));
        assert_eq!(place(&all, &(7, "browser"), "browser", name), None);
        assert_eq!(place(&all, &(7, "radio"), "radio", name), None);
    }
    #[test]
    fn news_come_together_and_wishes_at_once() {
        let (tx, rx) = channel();
        [Cmd::Players, Cmd::Changed, Cmd::Song, Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        assert_eq!(gather(Cmd::Changed, &rx), (News { players: true, song: true, sessions: false }, None));
        [Cmd::Toggle, Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        assert_eq!(gather(Cmd::Sessions, &rx), (News { sessions: true, ..Default::default() }, Some(Cmd::Toggle)));
        assert_eq!(rx.try_recv(), Ok(Cmd::Changed), "what came later is still there");
    }
}
