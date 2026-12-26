//! Pure logic for live video wallpapers: extension filtering, URL encoding,
//! auto-pause decisions, and restore state encoding.
use std::path::Path;

pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "webm", "mov", "wmv", "avi", "m4v"];

/// Returns `true` if `path` has a supported local video file extension.
pub fn is_video_path(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Decides whether live wallpaper playback should be paused right now.
/// Auto-pauses when the display is locked/off or when a full-screen app/game covers the desktop.
pub fn should_pause(user_paused: bool, display_visible: bool, fullscreen_covered: bool, auto_pause: bool) -> bool {
    user_paused || !display_visible || (auto_pause && fullscreen_covered)
}

/// Converts a local Windows path (e.g. `C:\My Videos\a.mp4`) into a `file:///` URL
/// suitable for Media Foundation `IMFMediaEngine::SetSource`.
pub fn file_url(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let trimmed = normalized.trim_start_matches('/');
    let mut out = String::with_capacity(trimmed.len() + 16);
    out.push_str("file:///");
    for b in trimmed.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => out.push(b as char),
            _ => {
                out.push('%');
                out.push(hex((b >> 4) & 0xf));
                out.push(hex(b & 0xf));
            }
        }
    }
    out
}

fn hex(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        _ => (b'A' + (n - 10)) as char,
    }
}

/// Serialized representation of the user's normal desktop wallpaper, stored before
/// starting a live wallpaper so it can always be restored after an unexpected exit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SavedDesktop {
    File(String),
    Colour(u8, u8, u8),
}

impl SavedDesktop {
    pub fn encode(&self) -> String {
        match self {
            SavedDesktop::File(p) => format!("file:{p}"),
            SavedDesktop::Colour(r, g, b) => format!("rgb:{r},{g},{b}"),
        }
    }

    pub fn decode(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if let Some(p) = s.strip_prefix("file:") {
            return (!p.is_empty()).then(|| SavedDesktop::File(p.to_string()));
        }
        if let Some(c) = s.strip_prefix("rgb:") {
            let mut it = c.split(',');
            let r = it.next()?.parse().ok()?;
            let g = it.next()?.parse().ok()?;
            let b = it.next()?.parse().ok()?;
            return Some(SavedDesktop::Colour(r, g, b));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_video_extensions_case_insensitively() {
        assert!(is_video_path(r"C:\Walls\night.mp4"));
        assert!(is_video_path(r"D:\Clips\LOOP.WEBM"));
        assert!(is_video_path("demo.Mov"));
        assert!(!is_video_path(r"C:\Walls\photo.jpg"));
        assert!(!is_video_path(""));
    }

    #[test]
    fn auto_pause_respects_user_display_and_fullscreen_state() {
        assert!(!should_pause(false, true, false, true));
        assert!(should_pause(true, true, false, true));
        assert!(should_pause(false, false, false, true));
        assert!(should_pause(false, true, true, true));
        assert!(!should_pause(false, true, true, false));
    }

    #[test]
    fn file_url_encodes_spaces_and_normalizes_slashes() {
        assert_eq!(file_url(r"C:\My Walls\blue sky.mp4"), "file:///C:/My%20Walls/blue%20sky.mp4");
        assert_eq!(file_url("D:/a#b.mkv"), "file:///D:/a%23b.mkv");
    }

    #[test]
    fn saved_desktop_round_trips() {
        let f = SavedDesktop::File(r"C:\Windows\Web\Wallpaper\img0.jpg".into());
        assert_eq!(SavedDesktop::decode(&f.encode()), Some(f));
        let c = SavedDesktop::Colour(20, 22, 30);
        assert_eq!(SavedDesktop::decode(&c.encode()), Some(c));
        assert_eq!(SavedDesktop::decode("garbage"), None);
    }
}
