//! What is playing, from whichever app plays it.
use crate::image::{self, Pixels};
use crate::Post;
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

struct Transport {
    key: u64,
    app: String,
    session: Session,
    token: i64,
}
impl Transport {
    fn new(key: u64, session: Session, tx: &Sender<Cmd>) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let tx = tx.clone();
        let token = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Cmd::Players);
            Ok(())
        }))?;
        Ok(Self { key, app, session, token })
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
/// Snapshot of a watched session's playback and timeline state, used to detect track changes
/// even when a browser forgets or delays `MediaPropertiesChanged`.
#[derive(Clone, Copy, Debug)]
struct Playback {
    playing: bool,
    position: f64,
    duration: f64,
    at: Instant,
    /// Timestamp when `duration` last changed, so chunked livestream DVR updates (e.g. +5s every 5s)
    /// are measured against the last duration change instead of the most recent 1s timeline tick.
    duration_at: Instant,
}
impl Playback {
    fn next(prev: Option<Self>, playing: bool, position: f64, duration: f64, at: Instant) -> Self {
        let duration_at = match prev {
            Some(was) if (duration - was.duration).abs() <= 0.1 => was.duration_at,
            _ => at,
        };
        Self { playing, position, duration, at, duration_at }
    }
    fn from_track(t: &Track, prev: Option<Self>) -> Self {
        Self::next(prev, t.playing, t.position, t.duration, t.at)
    }
    fn position_at(&self, now: Instant) -> f64 {
        let elapsed = if self.playing { now.saturating_duration_since(self.at).as_secs_f64() } else { 0.0 };
        let p = self.position + elapsed;
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}

/// Largest single-step DVR chunk growth treated as livestream expansion rather than a new track.
const MAX_DVR_CHUNK: f64 = 15.0;

/// Whether a playback or timeline change on the same session looks like a new track or resumed
/// video whose metadata should be re-read even without `MediaPropertiesChanged`.
fn should_refresh_song(prev: Option<Playback>, cur: Playback, seeking: bool) -> bool {
    let Some(was) = prev else { return false };
    // Paused -> Playing: catches resuming a tab or switching from a paused tab to a playing one.
    if !was.playing && cur.playing {
        return true;
    }
    let dur_delta = cur.duration - was.duration;
    // Duration shrank noticeably -> definitely a different video/track.
    if dur_delta < -1.5 {
        return true;
    }
    // Duration jumped faster than real-time livestream DVR growth (measured since last duration change).
    if dur_delta > 2.0 {
        let dur_elapsed = cur.at.saturating_duration_since(was.duration_at).as_secs_f64();
        let dvr_growth = dur_delta <= dur_elapsed + 2.0 && dur_delta <= MAX_DVR_CHUNK;
        if !dvr_growth {
            return true;
        }
    }
    // Timeline jumped back near the start of a new video/track (ignore our own Seek command).
    !seeking && cur.position < 3.0 && was.position_at(cur.at) > cur.position + 3.0
}

/// Bounded timer-backed retry tracker for `TryGetMediaPropertiesAsync` when a detected track
/// transition fails transiently or returns the previous track's metadata before the browser updates.
const REFRESH_DELAYS: [Duration; 3] = [Duration::from_millis(800), Duration::from_millis(1500), Duration::from_millis(2500)];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct PendingRefresh {
    /// Index into `REFRESH_DELAYS` for the next scheduled retry (`None` when idle).
    next_step: Option<usize>,
    /// Deadline for waking `rx.recv_timeout` so retries still run when no further SMTC events arrive.
    next_at: Option<Instant>,
}
impl PendingRefresh {
    fn arm(&mut self) {
        self.next_step = Some(0);
        self.next_at = None;
    }
    fn due(&self, now: Instant) -> bool {
        self.next_at.is_some_and(|at| now >= at)
    }
    fn wait(&self, now: Instant) -> Option<Duration> {
        self.next_at.map(|at| at.saturating_duration_since(now))
    }
    fn finish(&mut self, ok: bool, changed_track: bool, fresh_cover: bool, missing_title: bool, now: Instant) {
        if ok && changed_track {
            if fresh_cover {
                self.clear();
            } else {
                // Title updated before thumbnail finished loading: allow one bounded retry for art.
                self.next_step = Some(REFRESH_DELAYS.len());
                self.next_at = Some(now + REFRESH_DELAYS[1]);
            }
            return;
        }
        match self.next_step {
            Some(step) if step < REFRESH_DELAYS.len() => {
                self.next_at = Some(now + REFRESH_DELAYS[step]);
                self.next_step = Some(step + 1);
            }
            Some(_) => self.clear(),
            None if !ok || missing_title => {
                // Transient error or empty title on an unsolicited `MediaPropertiesChanged`: retry once.
                self.next_step = Some(REFRESH_DELAYS.len());
                self.next_at = Some(now + REFRESH_DELAYS[0]);
            }
            None => {}
        }
    }
    fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Wait for the next SMTC command, or wake once on a bounded metadata retry deadline.
/// When `wait` is `None`, blocks indefinitely with 0% idle CPU.
fn recv_next(rx: &Receiver<Cmd>, wait: Option<Duration>) -> Option<(News, Option<Cmd>)> {
    match wait {
        Some(d) => match rx.recv_timeout(d) {
            Ok(c) => Some(gather(c, rx)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Some((News { song: true, ..Default::default() }, None)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => None,
        },
        None => rx.recv().ok().map(|c| gather(c, rx)),
    }
}

/// Which player key to follow instead of `current`, if any (`None` keeps Windows' `current`).
/// If `current` is quiet, prefer a loud playing player or keep a loud `before`.
/// If `current` is loud but paused, follow a loud playing player (including another session of the same browser).
fn follow_key(current: (&str, Option<u64>, bool), before: (&str, Option<u64>), players: &[Player], quiet: &[String]) -> Option<u64> {
    let (cur_app, cur_key, cur_playing) = current;
    let (before_app, before_key) = before;
    let loud = |p: &&Player| !quiet.contains(&p.app);
    let is_before = |p: &&Player| match before_key {
        Some(k) => p.key == k,
        None => !before_app.is_empty() && p.app == before_app,
    };
    let is_current = |p: &&Player| cur_key.is_some_and(|k| p.key == k);
    let playing = || players.iter().filter(loud).find(|p| p.playing && is_before(p)).or_else(|| players.iter().filter(loud).find(|p| p.playing && !is_current(p)));

    if quiet.iter().any(|q| q == cur_app) {
        return playing().or_else(|| players.iter().filter(loud).find(is_before)).map(|p| p.key);
    }
    if cur_playing {
        return None;
    }
    playing().map(|p| p.key)
}

/// Resolve a session's transport key. When `known_key` is already known for a watched or picked
/// session, never fall back to unique-app matching — otherwise removing session A while sibling B
/// remains would falsely identify dead A as B.
fn resolve_key<T: PartialEq>(transports: &[(u64, &str, &T)], session: &T, app: &str, known_key: Option<u64>) -> Option<u64> {
    if let Some(k) = known_key {
        return transports.iter().find(|(tk, _, ts)| *tk == k || **ts == *session).map(|(tk, _, _)| *tk);
    }
    transports.iter().find(|(_, _, ts)| **ts == *session).map(|(tk, _, _)| *tk).or_else(|| {
        let mut same = transports.iter().filter(|(_, ta, _)| *ta == app);
        same.next().filter(|_| same.next().is_none()).map(|(tk, _, _)| *tk)
    })
}

/// Resolve a manually picked source across session-list refreshes without hijacking a surviving
/// sibling of the same app when the picked session disappears.
fn resolve_picked<T: PartialEq>(
    all: &[T],
    transports: &[(u64, &str, &T)],
    picked_session: &T,
    picked_app: &str,
    picked_key: Option<u64>,
    name_of: impl Fn(&T) -> String,
) -> Option<(usize, Option<u64>)> {
    if let Some(k) = picked_key {
        let t = transports.iter().find(|(tk, _, ts)| *tk == k || **ts == *picked_session)?;
        let idx = all.iter().position(|s| s == t.2)?;
        return Some((idx, Some(t.0)));
    }
    let idx = place(all, picked_session, picked_app, name_of)?;
    let key = resolve_key(transports, &all[idx], picked_app, None);
    Some((idx, key))
}

/// Whether `chosen` refers to the same watched session, accounting for fresh WinRT wrappers
/// while still distinguishing multiple sessions of the same browser by transport key.
fn same_session(same_obj: bool, before: (Option<u64>, &str), chosen: (Option<u64>, &str), reselect: bool) -> bool {
    if same_obj {
        return true;
    }
    match (before.0, chosen.0) {
        (Some(a), Some(b)) => a == b,
        (None, None) => !reselect && !chosen.1.is_empty() && chosen.1 == before.1,
        _ => false,
    }
}

struct Picked {
    session: Session,
    app: String,
    key: Option<u64>,
}

struct Watch {
    session: Session,
    app: String,
    key: Option<u64>,
    tokens: [i64; 3],
}
impl Watch {
    fn new(session: Session, key: Option<u64>, tx: &Sender<Cmd>) -> Result<Watch> {
        let app = name(&session);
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
        Ok(Watch { session, app, key, tokens })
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
        let mut picked: Option<Picked> = None;
        let mut song = (String::new(), String::new(), None);
        let mut prev_playback: Option<Playback> = None;
        let mut pending_refresh = PendingRefresh::default();
        let mut sought_at: Option<Instant> = None;
        let mut last: Option<Track> = None;
        let mut start = 0.0f64;
        let (mut news, mut wish) = (News { sessions: true, ..Default::default() }, None);
        let mut transports = Vec::new();
        let mut players = Vec::new();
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
            if news.sessions || news.players {
                let next: Vec<_> = transports.iter().filter_map(|p| p.state().ok()).collect();
                if players != next {
                    players = next;
                    post_players(players.clone());
                }
            }
            let trefs: Vec<(u64, &str, &Session)> = transports.iter().map(|t| (t.key, t.app.as_str(), &t.session)).collect();
            let other = match wish {
                Some(Cmd::Source(i)) => all.get(i).map(|s| {
                    let app = name(s);
                    let key = resolve_key(&trefs, s, &app, None);
                    Picked { session: s.clone(), app, key }
                }),
                _ => None,
            };
            let turn = other.is_some();
            picked = other.or(picked);
            let quiet = QUIET.lock().unwrap().clone();
            if news.sessions || turn || watch.is_none() || news.players {
                // Keep the watched session's original birth key; only upgrade `None` by exact object match.
                if let Some(w) = &mut watch {
                    if w.key.is_none() {
                        w.key = trefs.iter().find(|(_, _, ts)| **ts == w.session).map(|(tk, _, _)| *tk);
                    }
                }
                let (before, before_key) = match &watch {
                    Some(w) => (w.app.as_str(), w.key),
                    None => ("", None),
                };
                let before_alive = before_key.is_some_and(|k| transports.iter().any(|t| t.key == k));
                let picked_chosen = picked.as_ref().and_then(|p| {
                    let (idx, key) = resolve_picked(&all, &trefs, &p.session, &p.app, p.key, name)?;
                    Some((all[idx].clone(), key))
                });
                if news.sessions && picked.is_some() && picked_chosen.is_none() {
                    picked = None;
                }
                let chosen: Option<(Session, Option<u64>)> = picked_chosen.or_else(|| {
                    if let Ok(current) = m.GetCurrentSession() {
                        let id = name(&current);
                        let cur_known = watch.as_ref().filter(|w| w.session == current).and_then(|w| w.key);
                        let cur_key = resolve_key(&trefs, &current, &id, cur_known);
                        let cur_playing = current
                            .GetPlaybackInfo()
                            .and_then(|i| i.PlaybackStatus())
                            .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                            .unwrap_or_else(|_| cur_key.and_then(|k| players.iter().find(|p| p.key == k)).is_some_and(|p| p.playing));
                        let before_follow = if before_alive { (before, before_key) } else { ("", None) };
                        if let Some(key) = follow_key((&id, cur_key, cur_playing), before_follow, &players, &quiet) {
                            if let Some(t) = transports.iter().find(|t| t.key == key) {
                                return Some((t.session.clone(), Some(key)));
                            }
                        }
                        Some((current, cur_key))
                    } else {
                        let loud = |p: &&Player| !quiet.contains(&p.app);
                        let key = players.iter().filter(loud).find(|p| p.playing).map(|p| p.key)?;
                        let t = transports.iter().find(|t| t.key == key)?;
                        Some((t.session.clone(), Some(key)))
                    }
                });
                // Without news of sessions they are the ones they were, whatever object Windows hands out for them.
                let same = match (&watch, &chosen) {
                    (None, None) => true,
                    (Some(w), Some((c, chosen_key))) => same_session(w.session == *c, (before_key, before), (*chosen_key, &name(c)), news.sessions || turn),
                    _ => false,
                };
                if !same {
                    watch = chosen.and_then(|(c, k)| Watch::new(c, k, &own).ok());
                    song = Default::default();
                    prev_playback = None;
                    pending_refresh.clear();
                    if watch.is_some() {
                        pending_refresh.arm();
                    }
                    sought_at = None;
                    news.song = true;
                }
            }
            let mut got = None;
            if let Some(w) = &watch {
                let s = &w.session;
                if matches!(wish, Some(Cmd::Seek(_))) {
                    sought_at = Some(Instant::now());
                }
                let _ = match wish {
                    Some(Cmd::Toggle) => s.TryTogglePlayPauseAsync().map(|_| ()),
                    Some(Cmd::Next) => s.TrySkipNextAsync().map(|_| ()),
                    Some(Cmd::Prev) => s.TrySkipPreviousAsync().map(|_| ()),
                    Some(Cmd::Seek(t)) => s.TryChangePlaybackPositionAsync(((t.max(0.0) + start) * TICKS) as i64).map(|_| ()),
                    _ => Ok(()),
                };
                // Read synchronous playback/timeline first so we can spot track changes even when
                // a browser forgets or delays `MediaPropertiesChanged`.
                got = read(s, &song, &all).ok();
                if let Some((t, _)) = &got {
                    let cur = Playback::from_track(t, prev_playback);
                    let seeking = sought_at.is_some_and(|at| at.elapsed() < Duration::from_secs(2));
                    if should_refresh_song(prev_playback, cur, seeking) {
                        news.song = true;
                        pending_refresh.arm();
                    } else if !news.song && pending_refresh.due(Instant::now()) {
                        news.song = true;
                    }
                    prev_playback = Some(cur);
                }
                if news.song {
                    let now = Instant::now();
                    match answer(s.TryGetMediaPropertiesAsync()) {
                        Ok(p) => {
                            let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                            let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
                            let new = p.Thumbnail().ok().and_then(|t| cover(&t));
                            let changed_track = !title.is_empty() && (title != song.0 || artist != song.1);
                            let fresh_cover = new.is_some() && (song.2.is_none() || new.as_ref() != song.2.as_deref());
                            // Keep the same picture object when nothing changed, so nothing is redrawn.
                            let keep = song.0 == title && song.1 == artist && song.2.as_deref() == new.as_ref();
                            if !keep {
                                song = (title.clone(), artist, new.map(Arc::new));
                            }
                            pending_refresh.finish(true, changed_track, fresh_cover, title.is_empty(), now);
                        }
                        Err(_) => pending_refresh.finish(false, false, false, song.0.is_empty(), now),
                    }
                    if let Some((t, _)) = &mut got {
                        t.title = song.0.clone();
                        t.artist = song.1.clone();
                        t.cover = song.2.clone();
                    }
                }
            } else {
                song = Default::default();
                prev_playback = None;
                pending_refresh.clear();
                sought_at = None;
            }
            let got = got.filter(|(t, _)| !t.title.is_empty());
            start = got.as_ref().map_or(0.0, |(_, s)| *s);
            let now = got.map(|(t, _)| t);
            if now != last {
                last = now.clone();
                post(now);
            }
            let Some(next) = recv_next(&rx, pending_refresh.wait(Instant::now())) else { break };
            (news, wish) = next;
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_quiet_player_leaves_the_place_to_another() {
        let player = |key, app: &str, playing| Player { key, app: app.into(), playing, can_play_pause: true, can_prev: true, can_next: true };
        let quiet = ["video".to_string()];
        let both = [player(1, "video", true), player(2, "songs", true)];
        assert_eq!(follow_key(("video", Some(1), true), ("", None), &both, &[]), None);
        assert_eq!(follow_key(("video", Some(1), true), ("", None), &both, &quiet), Some(2));
        assert_eq!(follow_key(("songs", Some(2), true), ("", None), &both, &quiet), None);
        // Paused, it stays until something else plays.
        let paused = [player(1, "video", true), player(2, "songs", false), player(3, "radio", false)];
        assert_eq!(follow_key(("video", Some(1), true), ("songs", Some(2)), &paused, &quiet), Some(2));
        assert_eq!(follow_key(("video", Some(1), true), ("", None), &paused, &quiet), None);
    }
    #[test]
    fn paused_current_follows_playing_session_and_respects_quiet_and_same_app() {
        let player = |key, app: &str, playing| Player { key, app: app.into(), playing, can_play_pause: true, can_prev: true, can_next: true };
        // Default quiet = []: paused current switches to another playing session.
        let mixed = [player(1, "coccoc", false), player(2, "spotify", true)];
        assert_eq!(follow_key(("coccoc", Some(1), false), ("coccoc", Some(1)), &mixed, &[]), Some(2));
        // Quiet player that is playing must NOT steal focus from paused loud current.
        assert_eq!(follow_key(("coccoc", Some(1), false), ("coccoc", Some(1)), &mixed, &["spotify".into()]), None);
        // Two sessions of the same browser: paused session #1 yields to playing session #2.
        let same_browser = [player(1, "coccoc", false), player(2, "coccoc", true)];
        assert_eq!(follow_key(("coccoc", Some(1), false), ("coccoc", Some(1)), &same_browser, &[]), Some(2));
        assert!(!same_session(false, (Some(1), "coccoc"), (Some(2), "coccoc"), false));
        assert!(same_session(false, (Some(2), "coccoc"), (Some(2), "coccoc"), false));
        // When multiple loud players are playing and current pauses, prefer the previously watched one.
        let multi = [player(1, "coccoc", false), player(2, "edge", true), player(3, "music", true)];
        assert_eq!(follow_key(("coccoc", Some(1), false), ("music", Some(3)), &multi, &[]), Some(3));
        // When every player is paused, stay on Windows' current session.
        let idle = [player(1, "coccoc", false), player(2, "spotify", false)];
        assert_eq!(follow_key(("coccoc", Some(1), false), ("coccoc", Some(1)), &idle, &[]), None);
    }
    #[test]
    fn refresh_song_detects_track_change_without_spamming_normal_or_live_playback() {
        let t0 = Instant::now();
        let pb = |prev, playing, position, duration, dt_ms| Playback::next(prev, playing, position, duration, t0 + Duration::from_millis(dt_ms));
        let playing_a = pb(None, true, 40.0, 180.0, 0);
        // First observation on a session is already fetched by news.song.
        assert!(!should_refresh_song(None, playing_a, false));
        // Normal playback ticks and pausing do not re-read metadata.
        assert!(!should_refresh_song(Some(playing_a), pb(Some(playing_a), true, 45.0, 180.0, 5_000), false));
        assert!(!should_refresh_song(Some(playing_a), pb(Some(playing_a), false, 45.0, 180.0, 5_000), false));
        // Livestream DVR window growing at 1x speed does not spam async metadata reads.
        let live0 = pb(None, true, 118.0, 120.0, 0);
        assert!(!should_refresh_song(Some(live0), pb(Some(live0), true, 123.0, 125.0, 5_000), false));
        // Paused -> Playing refreshes metadata (catches switching from a paused tab to a playing one).
        let paused_a = pb(None, false, 40.0, 180.0, 0);
        assert!(should_refresh_song(Some(paused_a), pb(Some(paused_a), true, 40.0, 180.0, 500), false));
        // Abrupt duration shrink or jump detects a new video even while continuously playing.
        assert!(should_refresh_song(Some(playing_a), pb(Some(playing_a), true, 1.0, 15.0, 500), false));
        let short_a = pb(None, true, 8.0, 15.0, 0);
        assert!(should_refresh_song(Some(short_a), pb(Some(short_a), true, 1.0, 300.0, 500), false));
        // Timeline reset to start detects auto-next even when the next video has the exact same duration.
        let end_a = pb(None, true, 14.0, 15.0, 0);
        assert!(should_refresh_song(Some(end_a), pb(Some(end_a), true, 0.2, 15.0, 1_000), false));
        // User's own Seek back to 0:00 on the same track does not trigger a spurious refresh.
        assert!(!should_refresh_song(Some(playing_a), pb(Some(playing_a), true, 0.0, 180.0, 500), true));
    }
    #[test]
    fn chunked_dvr_updates_do_not_spam_metadata_refresh() {
        let t0 = Instant::now();
        let mut prev = Playback::next(None, true, 115.0, 120.0, t0);
        // 1-second timeline ticks with 5-second duration jumps (120, 120, 120, 120, 125, ...).
        for sec in 1..=15u64 {
            let dur = 120.0 + ((sec / 5) * 5) as f64;
            let cur = Playback::next(Some(prev), true, 115.0 + sec as f64, dur, t0 + Duration::from_secs(sec));
            assert!(!should_refresh_song(Some(prev), cur, false), "unexpected refresh at sec {sec}, dur {dur}");
            prev = cur;
        }
        // Real jump to a much longer VOD still triggers refresh even after long duration stability.
        let vod_jump = Playback::next(Some(prev), true, 40.0, 300.0, t0 + Duration::from_secs(16));
        assert!(should_refresh_song(Some(prev), vod_jump, false));
    }
    #[test]
    fn removed_browser_session_rebinds_instead_of_aliasing_surviving_sibling() {
        // Two same-browser sessions A (id 10, key 1) and B (id 20, key 2).
        let a = (10, "coccoc");
        let b = (20, "coccoc");
        let all_after = [b];
        let transports_after = [(2u64, "coccoc", &b)];
        // Watched session A kept its birth key (Some(1)); it must NOT adopt surviving B's key (Some(2)).
        assert_eq!(resolve_key(&transports_after, &a, "coccoc", Some(1)), None);
        let chosen_key = resolve_key(&transports_after, &b, "coccoc", None);
        assert_eq!(chosen_key, Some(2));
        assert!(!same_session(a == b, (Some(1), "coccoc"), (chosen_key, "coccoc"), true));
        // Manually picked session A (key 1) must NOT resolve to surviving sibling B (key 2).
        let name_of = |s: &(i32, &str)| s.1.to_string();
        assert_eq!(resolve_picked(&all_after, &transports_after, &a, "coccoc", Some(1), name_of), None);
        // When the picked session B (key 2) still exists, it resolves cleanly.
        assert_eq!(resolve_picked(&all_after, &transports_after, &b, "coccoc", Some(2), name_of), Some((0, Some(2))));
    }
    #[test]
    fn pending_refresh_schedules_bounded_timeouts_and_returns_to_idle() {
        let t0 = Instant::now();
        let mut pending = PendingRefresh::default();
        assert_eq!(pending.wait(t0), None);

        // Case 1: Timeline reset detects track B, first fetch still returns stale track A.
        pending.arm();
        pending.finish(true, false, false, false, t0);
        // Schedules first timed wake at +800ms, not due at +300ms.
        assert_eq!(pending.wait(t0 + Duration::from_millis(300)), Some(Duration::from_millis(500)));
        assert!(!pending.due(t0 + Duration::from_millis(300)));
        assert!(pending.due(t0 + REFRESH_DELAYS[0]));
        // Second fetch returns track B with fresh cover -> clears back to idle (wait = None).
        pending.finish(true, true, true, false, t0 + REFRESH_DELAYS[0]);
        assert_eq!(pending.wait(t0 + Duration::from_secs(1)), None);

        // Case 2: Title updates before cover loads -> allows exactly one bounded cover retry.
        pending.arm();
        pending.finish(true, true, false, false, t0 + Duration::from_secs(10));
        assert_eq!(pending.wait(t0 + Duration::from_secs(10)), Some(REFRESH_DELAYS[1]));
        pending.finish(true, false, false, false, t0 + Duration::from_secs(10) + REFRESH_DELAYS[1]);
        assert_eq!(pending.wait(t0 + Duration::from_secs(15)), None);

        // Case 3: Genuine replay of the exact same song exhausts all 3 backoff delays and returns to idle.
        pending.arm();
        let mut now = t0 + Duration::from_secs(30);
        for delay in REFRESH_DELAYS {
            pending.finish(true, false, false, false, now);
            assert_eq!(pending.wait(now), Some(delay));
            now += delay;
            assert!(pending.due(now));
        }
        // Final retry still sees the same track -> clears completely (0% idle CPU).
        pending.finish(true, false, false, false, now);
        assert_eq!(pending.wait(now + Duration::from_secs(1)), None);

        // Case 4: Unsolicited `MediaPropertiesChanged` failure retries once and stops.
        pending.finish(false, false, false, false, now + Duration::from_secs(5));
        assert_eq!(pending.wait(now + Duration::from_secs(5)), Some(REFRESH_DELAYS[0]));
        pending.finish(false, false, false, false, now + Duration::from_secs(5) + REFRESH_DELAYS[0]);
        assert_eq!(pending.wait(now + Duration::from_secs(10)), None);
    }
    #[test]
    fn recv_next_wakes_on_timeout_for_metadata_retry_and_handles_commands() {
        let (tx, rx) = channel();
        // Timeout wakes with `News { song: true }` even when the browser emits no further events.
        assert_eq!(recv_next(&rx, Some(Duration::from_millis(5))), Some((News { song: true, ..Default::default() }, None)));
        // Incoming user command still preempts the wait immediately.
        tx.send(Cmd::Toggle).unwrap();
        assert_eq!(recv_next(&rx, Some(Duration::from_secs(5))), Some((News::default(), Some(Cmd::Toggle))));
        // Disconnected sender terminates cleanly.
        drop(tx);
        assert_eq!(recv_next(&rx, Some(Duration::from_millis(5))), None);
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
