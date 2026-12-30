//! What is playing, from whichever app plays it, and from which tab if the browser has our extension.
use crate::browser::{Tab, Tabs};
use crate::image::{self, Pixels};
use crate::Post;
use smooth_core::sites::same_browser;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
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
    /// How fast it plays.
    pub rate: f64,
    /// The address of the page, if it is a tab we know.
    pub page: Option<String>,
    /// The picture of that page.
    pub icon: Option<Arc<Pixels>>,
}
impl Track {
    pub fn now(&self) -> f64 {
        let p = self.position + if self.playing { self.at.elapsed().as_secs_f64() * self.rate } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let same = |a: &Option<Arc<Pixels>>, b: &Option<Arc<Pixels>>| match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same(&self.cover, &o.cover)
            && same(&self.icon, &o.icon)
            && (self.rate, &self.page) == (o.rate, &o.page)
            && (&self.app, &self.title, &self.artist, self.playing, self.duration, self.can_next, self.can_prev, self.can_seek)
                == (&o.app, &o.title, &o.artist, o.playing, o.duration, o.can_next, o.can_prev, o.can_seek)
            && (self.now() - o.now()).abs() < 1.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// Sessions came or went; look again.
    Sessions,
    /// Something about the current one changed.
    Changed,
    /// Title or cover of this player changed.
    Song(u64),
    Toggle,
    Next,
    Prev,
    Seek(f64),
    /// Follow this player.
    Pick(u64),
    Players,
    /// Listen to the extension in browsers from now on.
    Browsers,
    /// It has something new.
    Tabs,
    /// Bring the tab that is followed to the front.
    Show,
    Preview(u64, Button),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    Play,
    Pause,
    Next,
}

/// Everybody who has something to play, also those that are not followed.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Player {
    pub key: u64,
    pub app: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    /// The one that is followed.
    pub current: bool,
    /// As in `Track`.
    pub page: Option<String>,
    pub icon: Option<Arc<Pixels>>,
}

/// What a player says about its song.
#[derive(Clone, Default)]
struct Song {
    title: String,
    artist: String,
    cover: Option<Arc<Pixels>>,
    looks: usize,
    /// When to look for the picture again.
    again: Option<Instant>,
}
impl Song {
    fn read(&mut self, s: &Session) {
        self.again = None;
        if let Ok(p) = answer(s.TryGetMediaPropertiesAsync()) {
            let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
            let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
            let new = p.Thumbnail().ok().and_then(|t| cover(&t)).map(Arc::new);
            self.update(title, artist, new);
        }
        if self.cover.is_none() && self.looks < LOOKS.len() {
            self.again = Some(Instant::now() + Duration::from_millis(LOOKS[self.looks]));
            self.looks += 1;
        }
    }
    fn update(&mut self, title: String, artist: String, new: Option<Arc<Pixels>>) {
        if self.title != title || self.artist != artist {
            *self = Song { title, artist, cover: new, ..Default::default() };
        } else if new.is_some() && self.cover != new {
            // Without a new one the picture is being exchanged, or could not be read this once. And the same picture
            // stays the same object, so nothing is redrawn.
            self.cover = new;
        }
    }
}

struct Transport {
    key: u64,
    app: String,
    session: Session,
    tokens: [i64; 2],
    song: Song,
}
impl Transport {
    fn new(key: u64, session: Session, tx: &Sender<Cmd>) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(c);
                Ok(())
            }
        };
        let (a, b) = (send(Cmd::Players), send(Cmd::Song(key)));
        let tokens = [session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| a()))?, session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| b()))?];
        Ok(Self { key, app, session, tokens, song: Song::default() })
    }

    fn state(&self, current: Option<u64>) -> Result<Player> {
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
            title: self.song.title.clone(),
            artist: self.song.artist.clone(),
            cover: self.song.cover.clone(),
            current: current == Some(self.key),
            ..Default::default()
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
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[0]);
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[1]);
    }
}

/// What Windows announced since the last look.
#[derive(Clone, Debug, Default, PartialEq)]
struct News {
    sessions: bool,
    players: bool,
    tabs: bool,
    /// The players whose title or cover changed.
    songs: Vec<u64>,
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
            Cmd::Tabs => news.tabs = true,
            Cmd::Song(key) if news.songs.contains(&key) => {}
            Cmd::Song(key) => news.songs.push(key),
            Cmd::Changed => {}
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
/// Is this one of the quiet ones? A tab goes by another name than its browser, and still belongs to it.
pub fn is_quiet(app: &str, quiet: &[String]) -> bool {
    quiet.iter().any(|q| q == app || same_browser(q, app))
}
/// Whose music to follow. Windows says who is `current`; if that is a quiet one, whoever plays comes first, or the one `before`.
fn follow(current: Option<u64>, before: Option<u64>, players: &[Player], quiet: &[String]) -> Option<u64> {
    let loud = || players.iter().filter(|p| !is_quiet(&p.app, quiet) && !p.title.is_empty());
    if !players.iter().any(|p| Some(p.key) == current && is_quiet(&p.app, quiet)) {
        return current;
    }
    loud().find(|p| p.playing).or_else(|| loud().find(|p| Some(p.key) == before)).map_or(current, |p| Some(p.key))
}

/// Browsers announce a song first and fetch its picture afterwards, sometimes without another word. So without
/// a picture there are a few more looks, and then no more until the next song.
const LOOKS: [u64; 4] = [400, 1000, 2500, 6000];

/// Follows the position of the current player.
struct Watch {
    key: u64,
    session: Session,
    token: i64,
}
impl Watch {
    fn new(key: u64, session: Session, tx: &Sender<Cmd>) -> Result<Watch> {
        let tx = tx.clone();
        let token = session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Cmd::Changed);
            Ok(())
        }))?;
        Ok(Watch { key, session, token })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemoveTimelinePropertiesChanged(self.token);
    }
}

/// Has somebody else begun to play while the player that was chosen is silent? Then the choice is over.
/// Somebody who played all along does not count, or one could not choose a player that is paused.
fn overtaken(before: &[Player], now: &[Player], picked: u64) -> bool {
    now.iter().all(|p| p.key != picked || !p.playing) && now.iter().any(|p| p.key != picked && p.playing && before.iter().any(|b| b.key == p.key && !b.playing))
}

fn read(s: &Session, song: &Song) -> Result<Track> {
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let t = s.GetTimelineProperties()?;
    let playing = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let end = t.EndTime()?.Duration as f64 / TICKS - t.StartTime()?.Duration as f64 / TICKS;
    // The position is as old as its timestamp says.
    let stamp = t.LastUpdatedTime()?.UniversalTime as f64 / TICKS - 11_644_473_600.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let age = if playing && stamp > 1e9 { (now - stamp).clamp(0.0, 6.0 * 3600.0) } else { 0.0 };
    Ok(Track {
        app: s.SourceAppUserModelId()?.to_string(),
        title: song.title.clone(),
        artist: song.artist.clone(),
        cover: song.cover.clone(),
        playing,
        position: (t.Position()?.Duration as f64 / TICKS + age).max(0.0),
        duration: end.max(0.0),
        at: Instant::now(),
        can_next: c.IsNextEnabled()?,
        can_prev: c.IsPreviousEnabled()?,
        can_seek: c.IsPlaybackPositionEnabled()? && end > 0.0,
        rate: 1.0,
        page: None,
        icon: None,
    })
}

fn player_of(t: &Tab, current: Option<u64>) -> Player {
    Player {
        key: t.key,
        app: t.app.clone(),
        playing: t.page.playing,
        can_play_pause: true,
        can_prev: t.page.prev,
        can_next: t.page.next,
        title: t.page.title.clone(),
        artist: t.page.artist.clone(),
        cover: t.cover.clone(),
        current: current == Some(t.key),
        page: Some(t.page.host.clone()),
        icon: t.icon.clone(),
    }
}
fn track_of(t: &Tab) -> Track {
    Track {
        app: t.app.clone(),
        title: t.page.title.clone(),
        artist: t.page.artist.clone(),
        cover: t.cover.clone(),
        playing: t.page.playing,
        position: t.page.position,
        duration: t.page.duration,
        at: t.at,
        can_next: t.page.next,
        can_prev: t.page.prev,
        can_seek: t.page.seek,
        rate: t.page.rate,
        page: Some(t.page.host.clone()),
        icon: t.icon.clone(),
    }
}
/// Which of the tabs of `app` to follow: the one that began last, and rather one that plays than one that is silent.
fn latest(tabs: &[Tab], began: &HashMap<u64, u64>, app: Option<&str>) -> Option<u64> {
    let of_app = tabs.iter().filter(|t| app.is_none_or(|a| same_browser(&t.app, a)));
    of_app.max_by_key(|t| (t.page.playing, began.get(&t.key).copied().unwrap_or(0))).map(|t| t.key)
}

pub fn start(post: Post<Option<Track>>, post_players: Post<Vec<Player>>) -> Sender<Cmd> {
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
        let mut picked: Option<(u64, String)> = None;
        let mut last: Option<Track> = None;
        let (mut news, mut wish) = (News { sessions: true, ..Default::default() }, None);
        let mut all: Vec<Transport> = Vec::new();
        let mut players: Vec<Player> = Vec::new();
        let mut sequence = 0;
        // Tabs take the place of the one player that their browser shows to Windows.
        let tabs = Tabs::default();
        let mut served = false;
        let mut pages: Vec<Tab> = Vec::new();
        let mut began: HashMap<u64, u64> = HashMap::new();
        let mut followed: Option<u64> = None;
        loop {
            if wish == Some(Cmd::Browsers) && !std::mem::replace(&mut served, true) {
                let tx = own.clone();
                tabs.serve(move || {
                    let _ = tx.send(Cmd::Tabs);
                });
            }
            if news.tabs {
                let new = tabs.list();
                began.retain(|k, _| new.iter().any(|t| t.key == *k));
                for t in new.iter().filter(|t| t.page.playing && !pages.iter().any(|p| p.key == t.key && p.page.playing)) {
                    sequence += 1;
                    began.insert(t.key, sequence);
                }
                pages = new;
            }
            if news.sessions {
                let mut old = std::mem::take(&mut all);
                for s in m.GetSessions().map(|v| v.into_iter().collect::<Vec<_>>()).unwrap_or_default() {
                    if let Some(i) = old.iter().position(|t| t.session == s) {
                        all.push(old.swap_remove(i));
                        continue;
                    }
                    // A stale click must never control a replacement session, so it gets a key of its own.
                    sequence += 1;
                    if let Ok(mut t) = Transport::new(sequence, s, &own) {
                        t.song.read(&t.session);
                        all.push(t);
                    }
                }
            }
            match wish {
                Some(Cmd::Preview(key, button)) => {
                    if let Some(p) = all.iter().find(|p| p.key == key) {
                        let _ = p.press(button);
                    }
                    if pages.iter().any(|t| t.key == key) {
                        let action = match button {
                            Button::Previous => "prev",
                            Button::Play => "play",
                            Button::Pause => "pause",
                            Button::Next => "next",
                        };
                        tabs.send(key, action, 0.0);
                    }
                }
                Some(Cmd::Pick(key)) => {
                    if let Some(t) = all.iter().find(|t| t.key == key) {
                        picked = Some((key, t.app.clone()));
                    } else if pages.iter().any(|t| t.key == key) {
                        // Another tab of that browser is no substitute.
                        picked = Some((key, String::new()));
                    }
                }
                _ => {}
            }
            // New songs, and pictures that were not there yet.
            let clock = Instant::now();
            for t in all.iter_mut().filter(|t| news.songs.contains(&t.key) || t.song.again.is_some_and(|a| a <= clock)) {
                t.song.read(&t.session);
            }
            let list = |all: &[Transport], followed| -> Vec<Player> {
                let apps = all.iter().filter(|t| !pages.iter().any(|p| same_browser(&p.app, &t.app)));
                apps.filter_map(|t| t.state(followed).ok()).chain(pages.iter().map(|t| player_of(t, followed))).collect()
            };
            // Only the position has changed.
            let same = news == News::default() && matches!(wish, None | Some(Cmd::Seek(_)));
            // Any event can be the first to show it.
            if !same && !matches!(wish, Some(Cmd::Pick(_))) {
                if let Some((key, _)) = &picked {
                    if overtaken(&players, &list(&all, None), *key) {
                        picked = None;
                    }
                }
            }
            if !same {
                // One without a title has nothing to show, and nobody would find the way back from it.
                let chosen = picked.as_ref().and_then(|(key, app)| {
                    if pages.iter().any(|t| t.key == *key) {
                        return Some(*key);
                    }
                    all.iter().find(|t| t.key == *key).or_else(|| all.iter().find(|t| t.app == *app)).filter(|t| !t.song.title.is_empty()).map(|t| t.key)
                });
                let before = followed;
                followed = chosen.or_else(|| {
                    let Some(app) = m.GetCurrentSession().and_then(|s| Ok((s.SourceAppUserModelId()?.to_string(), s))).ok() else {
                        return latest(&pages, &began, None);
                    };
                    let (app, s) = app;
                    let own = || all.iter().find(|t| t.session == s).or_else(|| all.iter().find(|t| t.app == app)).map(|t| t.key);
                    latest(&pages, &began, Some(&app)).or_else(own)
                });
                // The choice may have fallen on a browser that is shown by its tabs.
                if let Some(t) = all.iter().find(|t| Some(t.key) == followed) {
                    followed = latest(&pages, &began, Some(&t.app)).or(followed);
                }
                if chosen.is_none() {
                    followed = follow(followed, before, &list(&all, None), &QUIET.lock().unwrap());
                }
                if watch.as_ref().map(|w| w.key) != followed.filter(|k| all.iter().any(|t| t.key == *k)) {
                    watch = all.iter().find(|t| Some(t.key) == followed).and_then(|t| Watch::new(t.key, t.session.clone(), &own).ok());
                }
                let next = list(&all, followed);
                if players != next {
                    players = next;
                    post_players(players.clone());
                }
            }
            let tab = pages.iter().find(|t| Some(t.key) == followed);
            if let Some(t) = tab {
                match wish {
                    Some(Cmd::Toggle) => tabs.send(t.key, if t.page.playing { "pause" } else { "play" }, 0.0),
                    Some(Cmd::Next) => tabs.send(t.key, "next", 0.0),
                    Some(Cmd::Prev) => tabs.send(t.key, "prev", 0.0),
                    Some(Cmd::Seek(s)) => tabs.send(t.key, "seek", s),
                    Some(Cmd::Show) => tabs.send(t.key, "show", 0.0),
                    _ => {}
                }
            } else if let Some(w) = &watch {
                let s = &w.session;
                let _ = match wish {
                    Some(Cmd::Toggle) => s.TryTogglePlayPauseAsync().map(|_| ()),
                    Some(Cmd::Next) => s.TrySkipNextAsync().map(|_| ()),
                    Some(Cmd::Prev) => s.TrySkipPreviousAsync().map(|_| ()),
                    Some(Cmd::Seek(t)) => s.TryChangePlaybackPositionAsync((t * TICKS) as i64).map(|_| ()),
                    _ => Ok(()),
                };
            }
            let of_app = || watch.as_ref().and_then(|w| all.iter().find(|t| t.key == w.key)).and_then(|t| read(&t.session, &t.song).ok());
            let now = tab.map(track_of).or_else(of_app).filter(|t| !t.title.is_empty());
            if now != last {
                last = now.clone();
                post(now);
            }
            let next = match all.iter().filter_map(|t| t.song.again).min() {
                Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            (news, wish) = match next {
                Ok(c) => gather(c, &rx),
                // It is time to ask for a missing picture again.
                Err(RecvTimeoutError::Timeout) => (News { players: true, ..Default::default() }, None),
                Err(RecvTimeoutError::Disconnected) => break,
            };
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_lasts_until_somebody_else_begins() {
        let p = |key, playing| Player { key, playing, ..Default::default() };
        // Spotify (1) was chosen while a video (2) plays.
        assert!(!overtaken(&[p(1, false), p(2, true)], &[p(1, false), p(2, true)], 1));
        assert!(!overtaken(&[p(1, true), p(2, false)], &[p(1, true), p(2, true)], 1));
        assert!(overtaken(&[p(1, false), p(2, false)], &[p(1, false), p(2, true)], 1));
        assert!(!overtaken(&[p(1, false), p(2, false)], &[p(1, true), p(2, false)], 1));
    }
    #[test]
    fn the_tab_that_began_last() {
        let t = |key, app: &str, playing| Tab { key, app: app.into(), page: smooth_core::pages::Page { playing, ..Default::default() }, at: Instant::now(), cover: None, icon: None };
        let tabs = [t(1, "brave.exe", true), t(2, "brave.exe", true), t(3, "brave.exe", false), t(4, "chrome.exe", true)];
        let began = HashMap::from([(1, 5), (2, 3), (3, 9), (4, 8)]);
        assert_eq!(latest(&tabs, &began, Some("Brave")), Some(1));
        assert_eq!(latest(&tabs, &began, None), Some(4));
        assert_eq!(latest(&tabs, &began, Some("Spotify.exe")), None);
        assert_eq!(latest(&tabs[2..3], &began, Some("Brave")), Some(3));
    }
    #[test]
    fn a_quiet_player_leaves_the_place_to_another() {
        let p = |key, app: &str, playing| Player { key, app: app.into(), title: "Rain".into(), playing, ..Default::default() };
        let quiet = ["Brave".to_string()];
        let both = [p(1, "brave.exe", true), p(2, "songs", true)];
        assert_eq!(follow(Some(1), None, &both, &[]), Some(1));
        assert_eq!(follow(Some(1), None, &both, &quiet), Some(2));
        assert_eq!(follow(Some(2), None, &both, &quiet), Some(2));
        // Paused, it stays until something else plays.
        let paused = [p(1, "brave.exe", true), p(2, "songs", false), p(3, "radio", false)];
        assert_eq!(follow(Some(1), Some(2), &paused, &quiet), Some(2));
        assert_eq!(follow(Some(1), None, &paused, &quiet), Some(1));
    }
    #[test]
    fn news_come_together_and_wishes_at_once() {
        let (tx, rx) = channel();
        [Cmd::Players, Cmd::Changed, Cmd::Song(4), Cmd::Song(4), Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        assert_eq!(gather(Cmd::Changed, &rx), (News { players: true, songs: vec![4], ..Default::default() }, None));
        [Cmd::Toggle, Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        assert_eq!(gather(Cmd::Sessions, &rx), (News { sessions: true, ..Default::default() }, Some(Cmd::Toggle)));
        assert_eq!(rx.try_recv(), Ok(Cmd::Changed), "what came later is still there");
    }
    #[test]
    fn a_picture_belongs_to_its_song() {
        let pic = |v| Some(Arc::new(Pixels { w: 1, h: 1, bgra: vec![v; 4] }));
        let mut s = Song::default();
        s.update("Rain".into(), "A".into(), pic(1));
        let first = s.cover.clone().unwrap();
        s.update("Rain".into(), "A".into(), None);
        s.update("Rain".into(), "A".into(), pic(1));
        assert!(Arc::ptr_eq(&first, s.cover.as_ref().unwrap()));
        s.update("Snow".into(), "A".into(), None);
        assert!(s.cover.is_none());
    }
}
