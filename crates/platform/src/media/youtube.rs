//! Chrome sometimes publishes metadata for a hovered recommendation while the
//! Windows transport and timeline still belong to the main YouTube video.
use super::Track;
use crate::{player_volume, util, wins};

use windows::Win32::UI::Accessibility::*;

pub(crate) fn caption(window: &str) -> Option<&str> {
    let (title, _) = window.rsplit_once(" - YouTube - ")?;
    let title = title.trim();
    // YouTube can prefix the page title with an unread notification count.
    let title = title.strip_prefix('(').and_then(|s| s.split_once(") ")).filter(|(n, _)| n.parse::<u32>().is_ok()).map_or(title, |(_, t)| t);
    (!title.is_empty()).then_some(title)
}

fn same_video(duration: f64, position: f64, end: f64, current: f64, hidden_watch_player: bool) -> bool {
    // Hidden controls can freeze even across a pause. The duration must
    // still match and resolve() still requires a unique player.
    duration > 0.0 && end > 0.0 && (end - duration).abs() <= 1.05 && ((current - position).abs() <= 3.0 || hidden_watch_player)
}

fn video_id(url: &str) -> Option<&str> {
    let path = url.strip_prefix("https://www.youtube.com/").or_else(|| url.strip_prefix("https://youtube.com/"))?;
    let query = path.strip_prefix("watch?")?.split('#').next()?;
    let mut ids = query.split('&').filter_map(|p| p.strip_prefix("v="));
    let id = ids.next()?;
    (ids.next().is_none() && id.len() == 11 && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))).then_some(id)
}

fn document_id(uia: &IUIAutomation2, player: &IUIAutomationElement) -> Option<String> {
    unsafe {
        // Only the document containing the verified player. The address bar
        // can contain text the user is still editing or a different URL.
        let walker = uia.RawViewWalker().ok()?;
        let mut node = player.clone();
        for _ in 0..40 {
            node = walker.GetParentElement(&node).ok()?;
            if node.CurrentControlType().ok()? == UIA_DocumentControlTypeId {
                let value = node.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok()?;
                return video_id(&value.CurrentValue().ok()?.to_string()).map(str::to_owned);
            }
        }
        None
    }
}

pub(super) struct Video {
    pub title: String,
    pub artist: String,
    pub id: Option<String>,
    window: wins::Win,
    player: IUIAutomationElement,
    uia: IUIAutomation2,
}

impl Video {
    fn playing(&self) -> Option<bool> {
        let class = unsafe { self.player.CurrentClassName().ok()?.to_string() };
        let has = |s| class.split_whitespace().any(|c| c == s);
        if has("ad-showing") {
            return None;
        }
        if has("playing-mode") {
            Some(true)
        } else if has("paused-mode") {
            Some(false)
        } else {
            None
        }
    }

    /// Issue only one command. Windows can lag behind a successful browser
    /// action, so never follow Invoke with a second toggle.
    pub fn set_playing(&self, desired: bool) -> Option<()> {
        unsafe {
            let buttons = self.uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_ButtonControlTypeId.0.into()).ok()?;
            let items = self.player.FindAll(TreeScope_Descendants, &buttons).ok()?;
            for i in 0..items.Length().ok()?.min(80) {
                let item = items.GetElement(i).ok()?;
                if !item.CurrentClassName().ok()?.to_string().split_whitespace().any(|s| s == "ytp-play-button") {
                    continue;
                }
                let action = item.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).ok()?;
                if wins::title(self.window.hwnd) != self.window.title || document_id(&self.uia, &self.player) != self.id {
                    return Some(());
                }
                if self.playing()? != desired {
                    action.Invoke().ok()?;
                }
                return Some(());
            }
            None
        }
    }
}

fn allow_stale_position(track: &Track, previous: Option<&Identity>, id: Option<&str>, title: &str, hidden: bool) -> bool {
    let Some(id) = id.filter(|_| hidden) else { return false };
    if track.playing {
        return true;
    }
    // Many browser windows can be paused at once. A duration alone cannot
    // identify which one to resume when the progress readout is stale.
    match previous.filter(|old| old.matches(track)).and_then(|old| old.id.as_deref()) {
        Some(verified) => verified == id,
        None => !track.title.is_empty() && same_title(&track.title, title),
    }
}

fn inspect(uia: &IUIAutomation2, w: &wins::Win, title: &str, track: &Track, previous: Option<&Identity>) -> Option<Video> {
    unsafe {
        let root = uia.ElementFromHandle(util::hwnd(w.hwnd)).ok()?;
        let by_id = |id: &str| {
            let condition = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &id.into()).ok()?;
            root.FindFirst(TreeScope_Descendants, &condition).ok()
        };
        let player = by_id("movie_player")?;
        let class = player.CurrentClassName().ok()?.to_string();
        let mode = if track.playing { "playing-mode" } else { "paused-mode" };
        if !class.split_whitespace().any(|v| v == mode) || class.split_whitespace().any(|v| v == "ad-showing") {
            return None;
        }
        let progress = uia.CreatePropertyCondition(UIA_ClassNamePropertyId, &"ytp-progress-bar".into()).ok()?;
        let bar = player.FindFirst(TreeScope_Descendants, &progress).ok()?;
        let range = bar.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId).ok()?;
        let id = document_id(uia, &player);
        let hidden = allow_stale_position(track, previous, id.as_deref(), title, class.split_whitespace().any(|v| v == "ytp-autohide"));
        if !same_video(track.duration, track.now(), range.CurrentMaximum().ok()?, range.CurrentValue().ok()?, hidden) {
            return None;
        }
        // Full screen has its own heading inside the video. Restrict the
        // search to the main player, never the page's recommendation links.
        let heading = || {
            let condition = uia.CreatePropertyCondition(UIA_ClassNamePropertyId, &"ytPlayerOverlayVideoDetailsRendererHost".into()).ok()?;
            let details = player.FindFirst(TreeScope_Descendants, &condition).ok()?;
            Some(details.CurrentName().ok()?.to_string())
        };
        let title = if class.split_whitespace().any(|v| v == "ytp-fullscreen") { heading().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| title.to_owned()) } else { title.to_owned() };
        let channel = || {
            let owner = by_id("owner")?;
            if !owner.CurrentClassName().ok()?.to_string().split_whitespace().any(|s| s == "ytd-watch-metadata") {
                return None;
            }
            let link = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_HyperlinkControlTypeId.0.into()).ok()?;
            Some(owner.FindFirst(TreeScope_Descendants, &link).ok()?.CurrentName().ok()?.to_string())
        };
        let artist = channel().unwrap_or_default();
        (wins::title(w.hwnd) == w.title).then(|| Video { id, title, artist, player, window: w.clone(), uia: uia.clone() })
    }
}

pub(super) fn resolve(track: &Track, previous: Option<&Identity>) -> Option<Video> {
    if track.duration <= 0.0 || !track.app.eq_ignore_ascii_case("chrome") {
        return None;
    }
    let windows = wins::Lister::default().list(false);
    let mut candidates = windows
        .iter()
        .filter_map(|(w, _)| {
            let title = caption(&w.title)?;
            util::file_stem(&w.exe).eq_ignore_ascii_case("chrome").then_some((w, title))
        })
        .peekable();
    candidates.peek()?;
    let uia = player_volume::client()?;
    let mut found = None;
    for (w, title) in candidates {
        if let Some(video) = inspect(&uia, w, title, track, previous) {
            if found.is_some() {
                return None;
            }
            found = Some(video);
        }
    }
    found
}

fn same_title(a: &str, b: &str) -> bool {
    fn visible(s: &str) -> impl Iterator<Item = char> + '_ {
        s.trim().chars().filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    }
    visible(a).eq(visible(b))
}

/// Keep verified metadata separate from Windows' last announcement. A hover
/// can replace the latter, even while the same video keeps playing.
pub(super) struct Identity {
    key: u64,
    duration: f64,
    pub id: Option<String>,
    title: String,
    artist: String,
}

impl Identity {
    pub fn matches(&self, t: &Track) -> bool {
        self.key == t.key && self.duration == t.duration
    }

    pub fn confirmed(t: &Track, previous: Option<&Self>, id: Option<String>, title: String, mut artist: String) -> Self {
        // The channel block is absent in fullscreen. Reuse an author only
        // from the same watch ID or matching session metadata.
        if artist.is_empty() {
            if let Some(old) = previous.filter(|old| id.is_some() && old.id == id && !old.artist.is_empty()) {
                artist.clone_from(&old.artist);
            } else if same_title(&title, &t.title) {
                artist.clone_from(&t.artist);
            }
        }
        Self { key: t.key, duration: t.duration, id, title, artist }
    }

    pub fn apply(&self, t: &mut Track) {
        if !same_title(&self.title, &t.title) {
            t.cover = None;
            t.title.clone_from(&self.title);
            t.artist = if self.artist.is_empty() { "YouTube".into() } else { self.artist.clone() };
        } else if !self.artist.is_empty() {
            t.artist.clone_from(&self.artist);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Pixels;
    use std::sync::Arc;
    use std::time::Instant;

    fn track(marker: &str) -> Track {
        Track {
            key: 1,
            source: Some(0),
            sources: 1,
            title: marker.to_owned(),
            artist: String::new(),
            cover: None,
            duration: 930.,
            position: 100.,
            at: std::time::Instant::now(),
            playing: true,
            app: "Chrome".into(),
            can_seek: false,
            can_next: false,
            can_prev: false,
        }
    }

    #[test]
    fn fullscreen_keeps_confirmed_author_during_recommendation_hover() {
        let mut t = track("Video");
        t.artist = "Channel".into();
        let first = Identity::confirmed(&t, None, Some("A".into()), t.title.clone(), String::new());
        t.title = "Preview".into();
        t.artist = "Another author".into();
        t.cover = Some(Arc::new(Pixels { w: 1, h: 1, bgra: vec![0; 4] }));
        let current = Identity::confirmed(&t, Some(&first), Some("A".into()), "Video".into(), String::new());
        current.apply(&mut t);
        assert_eq!((t.title.as_str(), t.artist.as_str()), ("Video", "Channel"));
        assert!(t.cover.is_none());
        // Same duration but a different watch ID must never inherit the old channel.
        let next = Identity::confirmed(&t, Some(&current), Some("B".into()), "Next".into(), String::new());
        next.apply(&mut t);
        assert_eq!((t.title.as_str(), t.artist.as_str()), ("Next", "YouTube"));
        t.duration += 1.0;
        assert!(!next.matches(&t));
        t.duration -= 1.0;
        t.key += 1;
        assert!(!next.matches(&t));
    }

    #[test]
    fn visible_channel_wins_even_with_an_identical_title() {
        let mut t = track("Live");
        t.artist = "Recommended channel".into();
        Identity::confirmed(&t, None, Some("A".into()), "Live".into(), "Playing channel".into()).apply(&mut t);
        assert_eq!(t.artist, "Playing channel");
    }

    #[test]
    #[ignore = "requires the local Chrome player fixture"]
    fn playback_in_chrome_fixture() {
        unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok().unwrap() };
        let uia = player_volume::client().unwrap();
        let marker = "Smooth test player 21C7 playback";
        let w = wins::Lister::default().list(false).into_iter().map(|(w, _)| w).find(|w| w.title.starts_with(marker)).unwrap();
        let t = track(marker);
        let video = inspect(&uia, &w, marker, &t, None).unwrap();
        assert_eq!(video.id, None);
        let front = wins::foreground();
        for desired in [false, false, true] {
            video.set_playing(desired).expect("play button");
            // The accessibility tree is updated asynchronously by Chrome.
            let deadline = Instant::now() + std::time::Duration::from_secs(2);
            while Instant::now() < deadline && video.playing() != Some(desired) {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            assert_eq!(video.playing(), Some(desired));
            assert_eq!(wins::foreground(), front);
        }
    }

    #[test]
    fn only_a_video_id_from_the_youtube_watch_document() {
        let url = "https://www.youtube.com/watch?list=other&v=1aB_4-56b78&t=86#details";
        assert_eq!(video_id(url), Some("1aB_4-56b78"));
        assert_eq!(video_id(&url.replace("youtube.com", "youtube.com.example.org")), None);
        assert_eq!(video_id(&url.replace("1aB_", "1aB/")), None);
        assert_eq!(video_id("https://www.youtube.com/watch?v=short"), None);
    }

    #[test]
    fn paused_hidden_player_requires_the_verified_video_or_a_matching_first_title() {
        let mut t = track("Main video");
        let verified = Identity::confirmed(&t, None, Some("A".into()), t.title.clone(), String::new());
        t.playing = false;
        let matches = |t: &Track, old, id| allow_stale_position(t, old, id, "Main video", true);
        assert!(matches(&t, None, Some("A")));
        assert!(!matches(&t, Some(&verified), Some("B")));
        assert!(!matches(&t, Some(&verified), None));
        assert!(!allow_stale_position(&t, Some(&verified), Some("A"), "Main video", false));
        t.title = "Recommendation".into();
        assert!(matches(&t, Some(&verified), Some("A")));
        assert!(!matches(&t, None, Some("A")));
        t.key += 1;
        assert!(!matches(&t, Some(&verified), Some("A")));
    }

    #[test]
    fn match_main_video_by_both_clocks() {
        assert!(same_video(929.381, 703.4, 929.0, 703.0, false));
        assert!(!same_video(929.381, 703.4, 929.0, 96.0, false));
        assert!(!same_video(929.381, 703.4, 950.0, 703.0, true));
        assert!(!same_video(0.0, 0.0, 0.0, 0.0, true));
        assert!(same_video(4097.621, 521.38, 4097.0, 440.0, true));
        assert!(!same_video(4097.621, 521.38, 4097.0, 440.0, false));
    }

    #[test]
    fn only_youtube_watch_titles() {
        assert_eq!(caption("(12) Video - YouTube - Google Chrome"), Some("Video"));
        assert_eq!(caption("(Live) Video - YouTube - Google Chrome"), Some("(Live) Video"));
        assert_eq!(caption("YouTube - Google Chrome"), None);
        assert_eq!(caption("Video - Twitch - Google Chrome"), None);
    }
}
