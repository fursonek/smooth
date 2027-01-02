//! Match a Wallpaper Engine project to a screen and decide when its preview is needed.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

fn json(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).ok()
}

/// The display's persistent device path takes precedence over its Windows display number.
pub fn project(bytes: &[u8], device: &str, display: &str) -> Option<PathBuf> {
    Some(PathBuf::from(selection(&json(bytes)?, device, display)?))
}

fn selection<'a>(doc: &'a Value, device: &str, display: &str) -> Option<&'a str> {
    let device = device.replace('\\', "/");
    let display = display.replace('\\', "/");
    doc.as_object()?.values().find_map(|profile| {
        let general = profile.get("general")?;
        let selected = general.pointer("/wallpaperconfig/selectedwallpapers")?.as_object()?;
        let map = general.pointer("/user/monitormap")?.as_object()?;
        let number = [&device, &display].into_iter().find_map(|key| {
            let (_, m) = map.iter().find(|(k, _)| !key.is_empty() && k.eq_ignore_ascii_case(key))?;
            m.get("location")?.as_u64()
        })?;
        selected.get(&format!("Monitor{number}"))?.get("file")?.as_str()
    })
}

/// Only a picture in the project directory can stand in for the scene.
pub fn preview_name(bytes: &[u8]) -> Option<String> {
    let project = json(bytes)?;
    let name = project.get("preview")?.as_str()?;
    if name.contains(['/', '\\', ':']) || !matches!(Path::new(name).extension()?.to_str()?.to_ascii_lowercase().as_str(), "gif" | "jpg" | "png" | "jpeg" | "webp" | "bmp") {
        return None;
    }
    Some(name.to_owned())
}

pub fn is_override(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == "wallpaperengineoverride.jpg" || (name.starts_with("wallpaperengineoverride_") && name.ends_with(".jpg"))
}

#[derive(Default)]
pub struct Selection(Option<(PathBuf, SystemTime)>);
impl Selection {
    // Saving an unrelated option or changing the other display does not invalidate a good still.
    pub fn needs_preview(&mut self, path: &Path, changed: SystemTime, still: SystemTime) -> bool {
        if let Some((last, since)) = &self.0 {
            if last == path {
                return still < *since;
            }
        }
        self.0 = Some((path.to_owned(), changed));
        still < changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn use_the_primary_device_even_if_it_is_second_in_the_playlist_map() {
        let config = serde_json::json!({"profile":{"general":{
            "user":{"monitormap":{"//?/DISPLAY#left":{"location":1},"//./DISPLAY2":{"location":0}}},
            "wallpaperconfig":{"selectedwallpapers":{"Monitor0":{"file":"blue"},"Monitor1":{"file":"red"}}}
        }}});
        assert_eq!(selection(&config, r"\\?\display#LEFT", r"\\.\DISPLAY2"), Some("red"));
        assert_eq!(selection(&config, "", r"\\.\DISPLAY2"), Some("blue"));
        assert_eq!(selection(&config, "unmapped", "unmapped"), None);
        assert_eq!(selection(&Value::Null, "", ""), None);
    }

    #[test]
    fn use_the_preview_until_the_still_catches_up() {
        let mut selected = Selection::default();
        let (a, b) = (Path::new("A"), Path::new("B"));
        let t = |i| UNIX_EPOCH + Duration::from_secs(i);
        assert!(selected.needs_preview(a, t(20), t(10)));
        assert!(!selected.needs_preview(a, t(20), t(21)));
        assert!(!selected.needs_preview(a, t(30), t(21)));
        assert!(selected.needs_preview(b, t(31), t(21)));
        assert!(!selected.needs_preview(b, t(31), t(31)));
        assert!(selected.needs_preview(a, t(40), t(31)));
    }

    #[test]
    fn the_override_can_have_a_random_suffix() {
        assert!(is_override("WallpaperEngineOverride.jpg"));
        assert!(is_override("WallpaperEngineOverride_randomABC.JPG"));
        assert!(!is_override("WallpaperEngineLockOverride_randomABC.jpg"));
        assert!(!is_override("WallpaperEngineOverride.jpg.tmp"));
    }

    #[test]
    fn only_an_image_next_to_the_project_is_allowed() {
        assert_eq!(preview_name(br#"{"preview":"cover.GIF"}"#).as_deref(), Some("cover.GIF"));
        for name in ["../other.jpg", r"..\other.jpg", "Z:/file.bmp", "image:stream.png", "file.exe", ""] {
            let bytes = serde_json::to_vec(&serde_json::json!({"preview":name})).unwrap();
            assert!(preview_name(&bytes).is_none());
        }
        assert!(preview_name(b"{").is_none());
        assert!(project(b"invalid", "device", "display").is_none());
    }
}
