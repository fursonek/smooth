//! Spotify without its app: what its servers are asked, and what their answers mean. They leave things out without a word, so nothing is
//! taken for granted here.
use crate::search::encode;
use serde_json::{json, Value};

/// What the user is asked to allow. Spotify wants the first three for playing anything in a program of somebody else.
pub const SCOPES: [&str; 10] = [
    "streaming",
    "user-read-email",
    "user-read-private",
    "user-read-playback-state",
    "user-modify-playback-state",
    "user-read-currently-playing",
    "playlist-read-private",
    "playlist-read-collaborative",
    "user-library-read",
    "user-library-modify",
];
/// Where the browser comes back to. The port is one that hardly anybody uses; the user enters all of it at Spotify, letter by letter.
pub const PORT: u16 = 43827;
pub const BACK: &str = "http://127.0.0.1:43827/smooth";
const API: &str = "https://api.spotify.com/v1";
/// Search gives no more than this at once.
const FOUND: usize = 10;

/// The number of an application, as somebody may have copied it.
pub fn app(s: &str) -> Option<String> {
    let s = s.trim();
    (s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_ascii_lowercase())
}
/// The page on which the user allows it.
pub fn permission(app: &str, state: &str, challenge: &str) -> String {
    format!(
        "https://accounts.spotify.com/authorize?client_id={app}&response_type=code&redirect_uri={}&state={state}&scope={}&code_challenge_method=S256&code_challenge={challenge}",
        encode(BACK),
        encode(&SCOPES.join(" "))
    )
}
/// What the browser brings back. `line`: the first one of its request. `None`: it is about something else, or from somebody else.
pub fn came_back(line: &str, state: &str) -> Option<Result<String, String>> {
    let mut words = line.split(' ');
    let (Some("GET"), Some(at)) = (words.next(), words.next()) else { return None };
    let all = at.strip_prefix("/smooth?")?;
    let get = |k: &str| all.split('&').find_map(|p| p.split_once('=').filter(|p| p.0 == k).map(|p| p.1));
    if get("state") != Some(state) {
        return None;
    }
    let plain = |s: &&str| !s.is_empty() && s.len() < 4096 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b));
    match (get("code").filter(plain), get("error")) {
        (Some(c), None) => Some(Ok(c.into())),
        (_, e) => Some(Err(e.filter(plain).unwrap_or("unknown").into())),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub uri: String,
    pub name: String,
    pub by: String,
    pub album: String,
    /// Where its small picture is; empty without one.
    pub picture: String,
    pub seconds: u32,
}
/// Something with songs in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub uri: String,
    pub name: String,
    pub by: String,
    pub picture: String,
    pub count: Option<u32>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Playlist,
    Album,
    Artist,
}
/// The kind and the number of something, from what Spotify calls it. They become part of an address.
fn parts(uri: &str) -> Option<(&str, &str)> {
    let mut p = uri.strip_prefix("spotify:")?.split(':');
    let (kind, id) = (p.next()?, p.next()?);
    (p.next().is_none() && (10..40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())).then_some((kind, id))
}
impl List {
    pub fn kind(&self) -> Option<Kind> {
        match parts(&self.uri)?.0 {
            "playlist" => Some(Kind::Playlist),
            "album" => Some(Kind::Album),
            "artist" => Some(Kind::Artist),
            _ => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Song(Song),
    List(List),
}
impl Item {
    pub fn picture(&self) -> &str {
        match self {
            Item::Song(s) => &s.picture,
            Item::List(l) => &l.picture,
        }
    }
}

/// Where one can look.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Place {
    #[default]
    Playlists,
    Liked,
    Albums,
    /// What comes after the song that plays.
    Next,
    In(List),
    Found(String),
}
impl Place {
    /// What is asked for it. `from`: how many there are already.
    pub fn address(&self, from: usize) -> Option<String> {
        let page = format!("limit=50&offset={from}");
        Some(match self {
            Place::Playlists => format!("{API}/me/playlists?{page}"),
            Place::Liked => format!("{API}/me/tracks?{page}"),
            Place::Albums => format!("{API}/me/albums?{page}"),
            Place::Next => format!("{API}/me/player/queue"),
            Place::In(l) => {
                let id = parts(&l.uri)?.1;
                match l.kind()? {
                    Kind::Playlist => format!("{API}/playlists/{id}/items?{page}"),
                    Kind::Album => format!("{API}/albums/{id}/tracks?{page}"),
                    // How many it gives at once has changed before, so it may decide that itself.
                    Kind::Artist => format!("{API}/artists/{id}/albums?include_groups=album,single&offset={from}"),
                }
            }
            Place::Found(q) => format!("{API}/search?q={}&type=track,playlist,album,artist&limit={FOUND}", encode(q.trim())),
        })
    }
    /// What an answer has in it, and whether there is more.
    pub fn read(&self, v: &Value) -> (Vec<Item>, bool) {
        let all = |v: &Value| v["items"].as_array().cloned().unwrap_or_default();
        let songs = |v: Vec<Value>, album: Option<&List>| -> Vec<Item> {
            // Spotify has renamed what a song in a list is called, and not everywhere.
            let of = |v: &Value| song(["item", "track"].iter().map(|k| &v[*k]).find(|x| x.is_object()).unwrap_or(v), album);
            v.iter().filter_map(of).map(Item::Song).collect()
        };
        let lists = |v: Vec<Value>| -> Vec<Item> { v.iter().filter_map(|v| list(if v["album"].is_object() { &v["album"] } else { v })).map(Item::List).collect() };
        let more = v["next"].is_string();
        match self {
            Place::Playlists | Place::Albums => (lists(all(v)), more),
            Place::Liked => (songs(all(v), None), more),
            Place::Next => (songs(v["queue"].as_array().cloned().unwrap_or_default(), None), false),
            Place::In(l) => match l.kind() {
                Some(Kind::Artist) => (lists(all(v)), more),
                Some(Kind::Album) => (songs(all(v), Some(l)), more),
                _ => (songs(all(v), None), more),
            },
            Place::Found(_) => {
                let mut out = songs(all(&v["tracks"]), None);
                for k in ["playlists", "albums", "artists"] {
                    out.extend(lists(all(&v[k])).into_iter().take(5));
                }
                (out, false)
            }
        }
    }
}

fn word(v: &Value) -> String {
    v.as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim().to_string()
}
fn names(v: &Value) -> String {
    v.as_array().into_iter().flatten().map(|a| word(&a["name"])).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ")
}
/// The smallest that is still sharp in a list. They are fetched without asking, so only from where Spotify has them.
fn picture(v: &Value) -> String {
    let ours = |u: &str| {
        let host = u.strip_prefix("https://").and_then(|r| r.split('/').next()).unwrap_or_default();
        [".scdn.co", ".spotifycdn.com"].iter().any(|e| host.ends_with(e)) && host.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
    };
    let all = v.as_array().into_iter().flatten().filter_map(|p| Some((p["width"].as_u64().unwrap_or(640), p["url"].as_str().filter(|u| ours(u))?)));
    all.min_by_key(|p| (p.0 < 64, p.0)).map_or(String::new(), |p| p.1.to_string())
}
fn song(v: &Value, album: Option<&List>) -> Option<Song> {
    let uri = v["uri"].as_str().filter(|u| parts(u).is_some_and(|p| matches!(p.0, "track" | "episode")))?;
    // It is in the list, but not to be had in this country.
    if v["is_playable"] == false {
        return None;
    }
    let from = if v["album"].is_object() { &v["album"] } else { &v["show"] };
    let by = names(&v["artists"]);
    Some(Song {
        uri: uri.into(),
        name: word(&v["name"]),
        by: if by.is_empty() { word(&from["name"]) } else { by },
        album: album.map_or_else(|| word(&from["name"]), |a| a.name.clone()),
        picture: album.map_or_else(|| picture(&from["images"]), |a| a.picture.clone()),
        seconds: (v["duration_ms"].as_u64().unwrap_or(0) / 1000).min(u32::MAX as u64) as u32,
    })
}
fn list(v: &Value) -> Option<List> {
    let l = List {
        uri: v["uri"].as_str()?.into(),
        name: word(&v["name"]),
        by: [names(&v["artists"]), word(&v["owner"]["display_name"])].into_iter().find(|s| !s.is_empty()).unwrap_or_default(),
        picture: picture(&v["images"]),
        count: [&v["items"]["total"], &v["tracks"]["total"], &v["total_tracks"]].iter().find_map(|n| n.as_u64()).map(|n| n as u32),
    };
    l.kind().is_some().then_some(l)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Again {
    #[default]
    Off,
    All,
    One,
}
impl Again {
    pub fn next(self) -> Again {
        match self {
            Again::Off => Again::All,
            Again::All => Again::One,
            Again::One => Again::Off,
        }
    }
    pub fn word(self) -> &'static str {
        ["off", "context", "track"][self as usize]
    }
}
/// What plays in our own player.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub song: Song,
    /// What it is played from; empty for songs on their own.
    pub from: String,
    pub playing: bool,
    /// Seconds.
    pub at: f64,
    pub mixed: bool,
    pub again: Again,
}
impl Now {
    /// What the player in the page tells about itself.
    pub fn read(v: &Value) -> Option<Now> {
        let t = &v["track_window"]["current_track"];
        let mut song = song(t, None)?;
        song.seconds = (v["duration"].as_u64().unwrap_or(0) / 1000) as u32;
        Some(Now {
            song,
            from: v["context"]["uri"].as_str().unwrap_or_default().into(),
            playing: v["paused"] == false,
            at: v["position"].as_f64().unwrap_or(0.0) / 1000.0,
            mixed: v["shuffle"] == true,
            again: [Again::Off, Again::All, Again::One][v["repeat_mode"].as_u64().unwrap_or(0).min(2) as usize],
        })
    }
}

/// Something to play.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Play {
    /// A list, in the order it has; empty: only the songs.
    pub from: String,
    /// The one to begin with.
    pub first: String,
    /// Those to play if the list itself is not to be had.
    pub songs: Vec<String>,
    pub at: f64,
    /// In any order, or in that of the list. `None`: as it was.
    pub mixed: Option<bool>,
}
/// So many songs fit into one request.
const MOST: usize = 100;
impl Play {
    /// What is sent, and what is tried if Spotify does not take that.
    pub fn orders(&self) -> Vec<Value> {
        let at = (self.at.max(0.0) * 1000.0) as u64;
        let mut all = vec![];
        if !self.from.is_empty() {
            let mut v = json!({ "context_uri": self.from, "position_ms": at });
            // An artist has no order in which one could be the first.
            if !self.first.is_empty() && !self.from.starts_with("spotify:artist:") {
                v["offset"] = json!({ "uri": self.first });
            }
            all.push(v);
        }
        let from = self.songs.iter().position(|s| *s == self.first).unwrap_or(0);
        let songs: Vec<&String> = self.songs.iter().skip(from).take(MOST).collect();
        if !songs.is_empty() {
            all.push(json!({ "uris": songs, "position_ms": at }));
        }
        all
    }
}
/// The liked songs of somebody as a list that can be played.
pub fn liked_by(user: &str) -> String {
    if user.is_empty() || !user.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) {
        return String::new();
    }
    format!("spotify:user:{user}:collection")
}

/// What is asked about the player and the library: the method and the address.
pub mod ask {
    use super::{encode, Again, API};
    pub fn me() -> String {
        format!("{API}/me")
    }
    pub fn play(device: &str) -> String {
        format!("{API}/me/player/play?device_id={}", encode(device))
    }
    pub fn mix(on: bool, device: &str) -> String {
        format!("{API}/me/player/shuffle?state={on}&device_id={}", encode(device))
    }
    pub fn again(a: Again, device: &str) -> String {
        format!("{API}/me/player/repeat?state={}&device_id={}", a.word(), encode(device))
    }
    pub fn queue(uri: &str, device: &str) -> String {
        format!("{API}/me/player/queue?uri={}&device_id={}", encode(uri), encode(device))
    }
    pub fn likes(uri: &str) -> String {
        format!("{API}/me/library/contains?uris={}", encode(uri))
    }
    pub fn like(uri: &str) -> String {
        format!("{API}/me/library?uris={}", encode(uri))
    }
}

/// What went wrong, in words for the user.
pub fn trouble(code: u32, answer: &str) -> String {
    let v: Value = serde_json::from_str(answer).unwrap_or_default();
    let (why, said) = (v["error"]["reason"].as_str().unwrap_or_default(), word(&v["error"]["message"]));
    match code {
        _ if why == "PREMIUM_REQUIRED" => "Spotify plays here only with Premium".into(),
        403 if said.contains("not registered") || answer.contains("not registered") => "Add yourself under “User Management” of your application at Spotify".into(),
        404 if why == "NO_ACTIVE_DEVICE" || said.contains("Device") => "The player is not ready yet. Try it once more".into(),
        429 => "Spotify wants a short break. Try again in a minute".into(),
        500.. => "Spotify has trouble of its own at the moment".into(),
        _ if said.is_empty() => format!("Spotify says no ({code})"),
        _ => said,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "4iV5W9uYEdYUVa79Axb7Rh";
    fn track(n: &str) -> Value {
        json!({ "uri": format!("spotify:track:{ID}"), "name": n, "duration_ms": 61_500, "artists": [{ "name": "Ada" }, { "name": "Ben" }],
            "album": { "name": "Lights", "images": [{ "url": "https://i.scdn.co/image/big", "width": 640 }, { "url": "https://i.scdn.co/image/small", "width": 64 }] } })
    }
    #[test]
    fn an_application_is_known_by_its_number() {
        let id = "0123456789ABCDEF0123456789abcdef";
        assert_eq!(app(&format!(" {id}\n")), Some(id.to_lowercase()));
        for no in ["", "123", "0123456789abcdef0123456789abcdeg", "0123456789abcdef0123456789abcdef0"] {
            assert_eq!(app(no), None);
        }
        let p = permission("abc", "s1", "c1");
        assert!(p.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A43827%2Fsmooth&state=s1&scope=streaming%20user-read-email"), "{p}");
        assert!(BACK.contains(&format!(":{PORT}/")));
    }
    #[test]
    fn only_the_answer_to_our_question_counts() {
        assert_eq!(came_back("GET /smooth?code=AQ-b_1&state=s1 HTTP/1.1", "s1"), Some(Ok("AQ-b_1".into())));
        assert_eq!(came_back("GET /smooth?error=access_denied&state=s1 HTTP/1.1", "s1"), Some(Err("access_denied".into())));
        for other in ["GET /smooth?code=AQ&state=s2 HTTP/1.1", "GET /smooth?code=AQ HTTP/1.1", "POST /smooth?code=AQ&state=s1 HTTP/1.1", "GET /favicon.ico HTTP/1.1", ""] {
            assert_eq!(came_back(other, "s1"), None, "{other}");
        }
        assert!(matches!(came_back("GET /smooth?code=A%26b&state=s1 HTTP/1.1", "s1"), Some(Err(_))), "it goes into a form as it is");
    }
    #[test]
    fn lists_are_read_by_both_names() {
        let (new, more) = Place::Liked.read(&json!({ "items": [{ "item": track("A") }, { "track": track("B") }, { "item": null }], "next": "https://…" }));
        assert!(more);
        let Item::Song(s) = &new[0] else { panic!() };
        assert_eq!((s.name.as_str(), s.by.as_str(), s.album.as_str(), s.seconds), ("A", "Ada, Ben", "Lights", 61));
        assert_eq!(s.picture, "https://i.scdn.co/image/small");
        assert_eq!(new.len(), 2, "what is not there any more is left out");
        let (p, more) = Place::Playlists.read(&json!({ "items": [{ "uri": format!("spotify:playlist:{ID}"), "name": "Mix", "owner": { "display_name": "Me" }, "items": { "total": 12 } }, null] }));
        assert_eq!((p.len(), more), (1, false));
        let Item::List(l) = &p[0] else { panic!() };
        assert_eq!((l.count, l.by.as_str(), l.kind()), (Some(12), "Me", Some(Kind::Playlist)));
        let album = List { uri: format!("spotify:album:{ID}"), name: "Lights".into(), picture: "x".into(), ..Default::default() };
        let (songs, _) = Place::In(album).read(&json!({ "items": [{ "uri": format!("spotify:track:{ID}"), "name": "A", "artists": [] }] }));
        assert!(matches!(&songs[0], Item::Song(s) if s.album == "Lights" && s.picture == "x"), "songs of an album do not say which");
        assert_eq!(Place::Liked.read(&Value::Null), (vec![], false));
    }
    #[test]
    fn what_is_found_is_songs_first() {
        let v = json!({ "tracks": { "items": [track("A")] }, "playlists": { "items": [null, { "uri": format!("spotify:playlist:{ID}"), "name": "P" }] },
            "artists": { "items": [{ "uri": format!("spotify:artist:{ID}"), "name": "Ada" }] } });
        let (all, more) = Place::Found("a".into()).read(&v);
        assert!(!more && all.len() == 3 && matches!(all[0], Item::Song(_)));
        assert!(Place::Found("a&b".into()).address(0).unwrap().contains("q=a%26b&type="));
    }
    #[test]
    fn nothing_strange_gets_into_an_address() {
        for bad in ["spotify:playlist:../../me", "spotify:playlist:", "https://x", "spotify:user:me:collection"] {
            let l = List { uri: bad.into(), ..Default::default() };
            assert_eq!(Place::In(l).address(0), None, "{bad}");
        }
        let l = List { uri: format!("spotify:playlist:{ID}"), ..Default::default() };
        assert_eq!(Place::In(l).address(50).unwrap(), format!("https://api.spotify.com/v1/playlists/{ID}/items?limit=50&offset=50"));
        let from = |u: &str| picture(&json!([{ "url": u, "width": 64 }]));
        assert_eq!(from("https://evil.example/a.scdn.co"), "");
        assert_eq!(from("http://i.scdn.co/a"), "");
        assert_eq!(from("https://evil.example?.scdn.co/"), "");
        assert!(!from("https://mosaic.scdn.co/a").is_empty());
        assert_eq!(liked_by("a/b"), "");
    }
    #[test]
    fn the_player_tells_what_plays() {
        let v = json!({ "paused": false, "position": 1500, "duration": 61_500, "shuffle": true, "repeat_mode": 2, "context": { "uri": "spotify:playlist:x" }, "track_window": { "current_track": track("A") } });
        let n = Now::read(&v).unwrap();
        assert_eq!((n.playing, n.at, n.mixed, n.again, n.song.seconds), (true, 1.5, true, Again::One, 61));
        assert_eq!(Now::read(&Value::Null), None);
        assert_eq!([Again::Off, Again::All, Again::One].map(|a| a.next().word()), ["context", "track", "off"]);
    }
    #[test]
    fn a_song_is_played_from_its_list_or_else_with_those_after_it() {
        let songs: Vec<String> = (0..300).map(|n| n.to_string()).collect();
        let p = Play { from: "spotify:playlist:x".into(), first: "7".into(), songs, at: 2.0, mixed: None };
        let o = p.orders();
        assert_eq!(o[0], json!({ "context_uri": "spotify:playlist:x", "position_ms": 2000, "offset": { "uri": "7" } }));
        assert_eq!((o[1]["uris"][0].as_str(), o[1]["uris"].as_array().unwrap().len()), (Some("7"), MOST));
        let artist = Play { from: "spotify:artist:x".into(), first: "7".into(), ..Default::default() };
        assert_eq!(artist.orders(), [json!({ "context_uri": "spotify:artist:x", "position_ms": 0 })]);
        assert!(Play::default().orders().is_empty());
    }
    #[test]
    fn trouble_is_told_in_words() {
        assert!(trouble(403, r#"{"error":{"reason":"PREMIUM_REQUIRED","message":"x"}}"#).contains("Premium"));
        assert!(trouble(403, "User not registered in the Developer Dashboard").contains("User Management"));
        assert!(trouble(503, "<html>").contains("trouble"));
        assert_eq!(trouble(400, r#"{"error":{"message":"Bad offset"}}"#), "Bad offset");
        assert_eq!(trouble(418, ""), "Spotify says no (418)");
    }
}
