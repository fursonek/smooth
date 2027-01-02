//! Match a Wallpaper Engine project to a screen and decide when its preview is needed.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

fn json(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).ok()
}

/// A playlist can advance without a change to config.json. Only use an entry
/// from this monitor's own playlist, never a path supplied by the state file.
pub fn project(bytes: &[u8], device: &str, display: &str, saved: SystemTime, state: Option<(&[u8], SystemTime)>) -> Option<(PathBuf, SystemTime)> {
    let doc = json(bytes)?;
    let (monitor, selected) = selection(&doc, device, display)?;
    if let Some((bytes, changed)) = state.filter(|(_, t)| *t > saved) {
        if let Some(items) = selected.pointer("/playlist/items").and_then(Value::as_array) {
            if let Some(current) = playing(bytes, monitor) {
                let path = current.replace('\\', "/");
                if let Some(file) = items.iter().filter_map(Value::as_str).find(|p| p.replace('\\', "/").eq_ignore_ascii_case(&path)) {
                    return Some((file.into(), changed));
                }
            }
        }
    }
    Some((selected.get("file")?.as_str()?.into(), saved))
}

/// The display's persistent device path takes precedence over its Windows display number.
fn selection<'a>(doc: &'a Value, device: &str, display: &str) -> Option<(&'a str, &'a Value)> {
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
        selected.get_key_value(&format!("Monitor{number}")).map(|(key, value)| (key.as_str(), value))
    })
}

/// The observed PLPV0008 format uses little-endian lengths and UTF-8 strings.
/// Treat other versions and partial writes as unavailable.
fn playing<'a>(mut data: &'a [u8], monitor: &str) -> Option<&'a str> {
    fn number(data: &mut &[u8]) -> Option<u32> {
        let (word, rest) = data.split_first_chunk::<4>()?;
        *data = rest;
        Some(u32::from_le_bytes(*word))
    }
    fn string<'a>(data: &mut &'a [u8]) -> Option<&'a str> {
        let length = number(data)? as usize;
        let (bytes, rest) = data.split_at_checked(length)?;
        *data = rest;
        std::str::from_utf8(bytes).ok()
    }
    if string(&mut data)? != "PLPV0008" {
        return None;
    }
    let mut current = None;
    for _ in 0..number(&mut data)? {
        let profile = string(&mut data)?;
        for _ in 0..number(&mut data)? {
            let key = string(&mut data)?;
            let file = string(&mut data)?;
            if profile == "wallpaperconfig" && key == monitor {
                current = Some(file);
            }
            // Five 32-bit fields, then the remaining queue with one word per entry.
            data = data.get(20..)?;
            for _ in 0..number(&mut data)? {
                string(&mut data)?;
                number(&mut data)?;
            }
        }
    }
    current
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
        let colour = |device, display| selection(&config, device, display)?.1.get("file")?.as_str();
        assert_eq!(colour(r"\\?\display#LEFT", r"\\.\DISPLAY2"), Some("red"));
        assert_eq!(colour("", r"\\.\DISPLAY2"), Some("blue"));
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

    fn playlist(current: &str) -> Vec<u8> {
        fn put(out: &mut Vec<u8>, text: &str) {
            out.extend((text.len() as u32).to_le_bytes());
            out.extend(text.as_bytes());
        }
        let mut bytes = vec![];
        put(&mut bytes, "PLPV0008");
        bytes.extend(1u32.to_le_bytes());
        put(&mut bytes, "wallpaperconfig");
        bytes.extend(2u32.to_le_bytes());
        for (monitor, scene) in [("Monitor1", "other"), ("Monitor0", current)] {
            put(&mut bytes, monitor);
            put(&mut bytes, scene);
            bytes.extend([0; 20]);
            bytes.extend(1u32.to_le_bytes());
            put(&mut bytes, "next");
            bytes.extend([0; 4]);
        }
        bytes
    }

    #[test]
    fn a_playlist_can_advance_without_rewriting_the_configuration() {
        let config = serde_json::json!({"profile":{"general":{
            "user":{"monitormap":{"primary":{"location":0}}},
            "wallpaperconfig":{"selectedwallpapers":{"Monitor0":{"file":"old","playlist":{"items":["old","景色/new"]}}}}
        }}})
        .to_string();
        let old = UNIX_EPOCH;
        let new = old + Duration::from_secs(1);
        let pick = |data: &[u8], saved, modified| project(config.as_bytes(), "primary", "", saved, Some((data, modified))).unwrap();
        let scene = playlist(r"景色\new");
        assert_eq!(pick(&scene, old, new), ("景色/new".into(), new));
        assert_eq!(pick(&scene, new, old), ("old".into(), new));
        assert_eq!(pick(&playlist("not-in-the-list"), old, new), ("old".into(), old));
    }

    #[test]
    fn ignore_partial_and_unrecognised_playlist_records() {
        let mut data = playlist("chosen");
        for i in 0..data.len() {
            assert_eq!(playing(&data[..i], "Monitor0"), None);
        }
        assert_eq!(playing(&data, "Monitor0"), Some("chosen"));
        assert_eq!(playing(&data, "Monitor1"), Some("other"));
        assert_eq!(playing(&data, "Monitor10"), None);
        data[11] = b'9';
        assert_eq!(playing(&data, "Monitor0"), None);
        assert_eq!(playing(&[255; 128], "Monitor0"), None);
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
        assert!(project(b"invalid", "device", "display", UNIX_EPOCH, None).is_none());
    }
}
