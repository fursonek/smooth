//! Which service plays the music, when all that Windows says is the name of a browser.
use crate::color::{rgb, Color};

/// What stands on the badge of a service. Drawn by the shell, so there are no pictures to ship.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Play,
    Waves,
    Star,
    Text(&'static str),
}

#[derive(Debug, PartialEq)]
pub struct Site {
    pub name: &'static str,
    pub color: Color,
    pub ink: Color,
    pub mark: Mark,
    /// Its addresses. A browser gives one in place of the artist if the page names nobody.
    hosts: &'static [&'static str],
    /// How it signs the title of a page, in small letters: a part of its own…
    parts: &'static [&'static str],
    /// …or words within a part.
    words: &'static [&'static str],
    /// In the names its own program goes by.
    program: &'static str,
}

const WHITE: Color = rgb(0xffffff);
const fn site(name: &'static str, color: u32, mark: Mark, hosts: &'static [&'static str], parts: &'static [&'static str], words: &'static [&'static str], program: &'static str) -> Site {
    Site { name, color: rgb(color), ink: WHITE, mark, hosts, parts, words, program }
}

/// An address belongs to the first that fits, so a service within another comes before it.
static SITES: [Site; 20] = [
    site("YouTube Music", 0xff0033, Mark::Text("♪"), &["music.youtube.com"], &["youtube music"], &[], "youtubemusic"),
    site("YouTube", 0xff0033, Mark::Play, &["youtube.com", "youtu.be"], &["youtube"], &[], "youtube"),
    Site { ink: rgb(0x0b0b0b), ..site("Spotify", 0x1ed760, Mark::Waves, &["spotify.com"], &["spotify"], &["on spotify"], "spotify") },
    site("JioHotstar", 0x1f3fd6, Mark::Star, &["hotstar.com", "jiohotstar.com"], &["hotstar", "jiohotstar", "disney+ hotstar"], &["on jiohotstar", "on hotstar", "on disney+ hotstar"], "hotstar"),
    site("Netflix", 0xe50914, Mark::Text("N"), &["netflix.com"], &["netflix"], &["on netflix"], "netflix"),
    site("Prime Video", 0x0f79af, Mark::Play, &["primevideo.com"], &["prime video"], &["prime video:", "amazon prime video"], "primevideo"),
    site("Disney+", 0x113ccf, Mark::Text("D"), &["disneyplus.com"], &["disney+"], &["on disney+"], "disney"),
    site("Apple Music", 0xfa2d48, Mark::Text("♪"), &["music.apple.com"], &["apple music"], &["on apple music"], "applemusic"),
    site("SoundCloud", 0xff5500, Mark::Text("S"), &["soundcloud.com"], &["soundcloud"], &["on soundcloud"], "soundcloud"),
    site("Twitch", 0x9146ff, Mark::Text("T"), &["twitch.tv"], &["twitch"], &[], "twitch"),
    site("JioSaavn", 0x2bc5b4, Mark::Text("J"), &["jiosaavn.com"], &["jiosaavn"], &["on jiosaavn"], "jiosaavn"),
    site("Gaana", 0xe72c30, Mark::Text("G"), &["gaana.com"], &["gaana", "gaana.com"], &["on gaana"], "gaana"),
    site("SonyLIV", 0xd97706, Mark::Text("L"), &["sonyliv.com"], &["sonyliv", "sony liv"], &["on sonyliv", "on sony liv"], "sonyliv"),
    site("ZEE5", 0x8230c6, Mark::Text("Z"), &["zee5.com"], &["zee5"], &["on zee5"], "zee5"),
    site("Crunchyroll", 0xf47521, Mark::Text("C"), &["crunchyroll.com"], &["crunchyroll"], &["on crunchyroll"], "crunchyroll"),
    Site { ink: rgb(0x0b0b0b), ..site("Hulu", 0x1ce783, Mark::Text("H"), &["hulu.com"], &["hulu"], &["on hulu"], "hulu") },
    site("Deezer", 0xa238ff, Mark::Text("D"), &["deezer.com"], &["deezer"], &["on deezer"], "deezer"),
    site("TIDAL", 0x111111, Mark::Text("T"), &["tidal.com"], &["tidal"], &["on tidal"], "tidal"),
    site("Vimeo", 0x17a3d9, Mark::Text("V"), &["vimeo.com"], &["vimeo"], &["on vimeo"], "vimeo"),
    site("Bandcamp", 0x1da0c3, Mark::Text("B"), &["bandcamp.com"], &["bandcamp"], &[], "bandcamp"),
];

/// Programs of browsers, and what they call themselves when they play something.
const BROWSERS: [(&str, &[&str]); 12] = [
    ("brave", &["brave"]),
    ("chrome", &["chrome"]),
    ("msedge", &["msedge", "microsoftedge"]),
    ("firefox", &["firefox", "308046b0af4a39cb"]),
    ("opera", &["opera"]),
    ("vivaldi", &["vivaldi"]),
    ("zen", &["zen.exe", "zen browser", "f0dc299d809b9700"]),
    ("arc", &["arc.exe", "thebrowsercompany.arc"]),
    ("chromium", &["chromium"]),
    ("librewolf", &["librewolf"]),
    ("waterfox", &["waterfox"]),
    ("thorium", &["thorium"]),
];

/// The program of the browser that a media session belongs to, without `.exe`.
fn browser(source: &str) -> Option<&'static str> {
    let s = source.to_lowercase();
    BROWSERS.iter().find(|(exe, names)| s == *exe || names.iter().any(|n| s.contains(n))).map(|b| b.0)
}

/// Do these two names mean the same browser?
pub fn same_browser(a: &str, b: &str) -> bool {
    browser(a).is_some_and(|x| browser(b) == Some(x))
}

/// May this window hold the page that plays? Its title is worth reading then.
pub fn may_play(source: &str, aumid: &str, exe: &str) -> bool {
    let file = exe.rsplit('\\').next().unwrap_or("");
    let stem = file.rsplit_once('.').map_or(file, |f| f.0);
    browser(source).is_some_and(|b| stem.eq_ignore_ascii_case(b)) || !aumid.is_empty() && aumid.eq_ignore_ascii_case(source) && BROWSERS.iter().any(|b| stem.eq_ignore_ascii_case(b.0))
}

/// `www.youtube.com` or `https://youtube.com/`, and nothing else: an artist could be called anything.
fn by_host(s: &str) -> Option<&'static Site> {
    let s = s.trim().to_lowercase();
    let s = s.strip_prefix("https://").unwrap_or(&s);
    let host = s.split('/').next()?;
    SITES.iter().find(|x| x.hosts.iter().any(|h| host.strip_suffix(h).is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))))
}

/// Who signed the title of a page.
fn by_title(window: &str) -> Option<&'static Site> {
    let t = window.to_lowercase();
    // Services sign at the end, and what comes first may be a film called like one of them.
    let t = [" – ", " — ", " | ", " • ", " · "].iter().fold(t, |t, s| t.replace(s, " - "));
    let parts: Vec<&str> = t.split(" - ").map(str::trim).collect();
    parts.iter().rev().find_map(|p| SITES.iter().find(|s| s.parts.contains(p) || s.words.iter().any(|w| p.contains(w))))
}

/// What is known about the current track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    track: (String, String, String),
    pub site: Option<&'static Site>,
    /// The page itself said so, and not only a likely guess.
    sure: bool,
}

impl Seen {
    /// The browser itself has said which page it is.
    pub fn page(host: &str) -> Seen {
        Seen { site: by_host(host), sure: true, ..Default::default() }
    }
    /// Look again: the track has changed, or a window may have a new title. `windows`: titles of those that `may_play`.
    pub fn look(&self, source: &str, title: &str, artist: &str, windows: &[String]) -> Seen {
        let track = (source.to_string(), title.to_string(), artist.to_string());
        let same = self.track == track;
        if same && self.sure {
            return self.clone();
        }
        let sure = |site| Seen { track: track.clone(), site: Some(site), sure: true };
        if browser(source).is_none() {
            let s = source.to_lowercase();
            return Seen { site: SITES.iter().find(|x| s.contains(x.program)), sure: true, track };
        }
        if let Some(s) = by_host(artist).or_else(|| by_host(title)) {
            return sure(s);
        }
        let name = title.trim().to_lowercase();
        let own: Vec<&String> = windows.iter().filter(|w| !name.is_empty() && w.to_lowercase().contains(&name)).collect();
        if let Some(s) = own.iter().find_map(|w| by_title(w)) {
            return sure(s);
        }
        // The web player of Spotify shows the song and nothing about itself.
        let song = format!("{name} • {}", artist.trim().to_lowercase());
        if !artist.is_empty() && own.iter().any(|w| w.to_lowercase().starts_with(&song)) {
            return sure(by_host("spotify.com").expect("in the list"));
        }
        let before = self.site.filter(|_| self.track.0 == source);
        let site = if !own.is_empty() {
            // It is there to be seen, and it is none of those we know.
            None
        } else if same {
            before
        } else {
            // Films often play under another name than their page has. One service in sight is the likely one;
            // with none, a tab in the background went on to the next track.
            let mut seen = windows.iter().filter_map(|w| by_title(w));
            seen.next().filter(|s| seen.all(|x| x == *s)).or(before)
        };
        Seen { track, site, sure: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(source: &str, title: &str, artist: &str, windows: &[&str]) -> Option<&'static str> {
        next(&Seen::default(), source, title, artist, windows).site.map(|s| s.name)
    }
    fn next(seen: &Seen, source: &str, title: &str, artist: &str, windows: &[&str]) -> Seen {
        seen.look(source, title, artist, &windows.iter().map(|w| w.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn pages_in_a_browser() {
        for (window, title, artist, site) in [
            ("(3) Northern Lights - YouTube - Brave", "Northern Lights", "The Quiet Hours", "YouTube"),
            ("Northern Lights - YouTube Music - Brave", "Northern Lights", "The Quiet Hours", "YouTube Music"),
            ("Northern Lights • The Quiet Hours - Brave", "Northern Lights", "The Quiet Hours", "Spotify"),
            ("Watch Harbour Season 1 on JioHotstar - Brave", "Harbour", "", "JioHotstar"),
            ("Netflix - Brave", "Netflix", "", "Netflix"),
            ("Prime Video: Harbour - Brave", "Harbour", "", "Prime Video"),
            ("Harbour | Disney+ - Brave", "Harbour", "", "Disney+"),
            ("Harbour | Disney+ Hotstar - Brave", "Harbour", "", "JioHotstar"),
        ] {
            assert_eq!(look("Brave", title, artist, &[window]), Some(site), "{window}");
        }
        assert_eq!(look("308046B0AF4A39CB", "Rain", "", &["Rain - YouTube — Mozilla Firefox"]), Some("YouTube"));
        assert_eq!(look("Brave", "Rain", "", &["Rain - Some Radio - Brave"]), None);
    }
    #[test]
    fn a_page_that_names_nobody_gives_its_address() {
        assert_eq!(look("Brave", "Episode 4", "www.hotstar.com", &[]), Some("JioHotstar"));
        assert_eq!(look("Brave", "Mix", "music.youtube.com", &[]), Some("YouTube Music"));
        assert_eq!(look("Brave", "Mix", "notyoutube.com", &[]), None);
    }
    #[test]
    fn programs_of_their_own() {
        assert_eq!(look("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Rain", "", &[]), Some("Spotify"));
        assert_eq!(look("Spotify.exe", "Rain", "", &["Rain - YouTube - Brave"]), Some("Spotify"));
        assert_eq!(look("vlc.exe", "Rain", "", &["Rain - YouTube - Brave"]), None);
    }
    #[test]
    fn a_tab_in_the_background_keeps_its_service() {
        let first = next(&Seen::default(), "Brave", "Rain", "A", &["Rain - YouTube - Brave"]);
        // Looking at something else, even something about the same song, changes nothing.
        assert_eq!(next(&first, "Brave", "Rain", "A", &["Rain - Brave Search - Brave"]), first);
        let second = next(&first, "Brave", "Snow", "B", &["News - Brave"]);
        assert_eq!(second.site.unwrap().name, "YouTube");
        // Another program, or a page we can see and do not know, starts from nothing.
        assert!(next(&first, "vlc.exe", "Snow", "B", &[]).site.is_none());
        assert!(next(&first, "Brave", "Snow", "B", &["Snow - Some Radio - Brave"]).site.is_none());
    }
    #[test]
    fn the_title_of_the_window_may_come_late() {
        let first = next(&Seen::default(), "Brave", "Rain", "A", &["Rain - YouTube - Brave"]);
        let early = next(&first, "Brave", "Snow", "", &["News - Brave"]);
        assert_eq!(next(&early, "Brave", "Snow", "", &["Snow | Netflix - Brave"]).site.unwrap().name, "Netflix");
    }
    #[test]
    fn a_film_under_another_name() {
        assert_eq!(look("Brave", "Episode 4", "", &["Watch Harbour on JioHotstar - Brave", "News - Brave"]), Some("JioHotstar"));
        assert_eq!(look("Brave", "Episode 4", "", &["Watch Harbour on JioHotstar - Brave", "Rain - YouTube - Brave"]), None);
    }
    #[test]
    fn a_page_by_its_address() {
        assert_eq!(Seen::page("open.spotify.com").site.unwrap().name, "Spotify");
        assert!(Seen::page("radio.example").site.is_none());
        assert!(same_browser("brave.exe", "Brave") && same_browser("firefox.exe", "308046B0AF4A39CB"));
        assert!(!same_browser("brave.exe", "chrome.exe") && !same_browser("vlc.exe", "vlc.exe"));
    }
    #[test]
    fn whose_windows_to_read() {
        assert!(may_play("Brave", "Brave.Profile 1", r"C:\Apps\brave.exe"));
        assert!(!may_play("Brave", "", r"C:\Apps\chrome.exe"));
        assert!(!may_play("vlc.exe", "vlc.exe", r"C:\Apps\vlc.exe"));
    }
}
