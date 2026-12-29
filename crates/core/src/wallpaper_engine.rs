//! Parsing and matching helpers for Wallpaper Engine configs and projects.
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Executables that belong to Wallpaper Engine.
pub const EXES: &[&str] = &["wallpaper32.exe", "wallpaper64.exe", "webwallpaper32.exe", "webwallpaper64.exe"];

/// Image extensions we can decode directly as previews or static wallpapers.
const IMAGES: &[&str] = &["jpg", "jpeg", "png", "bmp", "webp", "gif", "jxl"];
const FALLBACK_PREVIEWS: &[&str] = &["preview.jpg", "preview.png", "preview.gif", "preview.webp"];

pub fn is_engine_exe(exe: &str) -> bool {
    let name = Path::new(exe).file_name().and_then(|n| n.to_str()).unwrap_or(exe);
    EXES.iter().any(|e| name.eq_ignore_ascii_case(e))
}

/// Whether a window is a Wallpaper Engine background/host surface rather than its settings UI.
pub fn is_host_window(exe: &str, class: &str, has_frame: bool) -> bool {
    if class.starts_with("WPELiveWallpaper") || class.starts_with("WPEWallpaper") {
        return true;
    }
    is_engine_exe(exe) && !has_frame
}

pub fn is_project(path: &str) -> bool {
    Path::new(path).file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("project.json"))
}

pub fn is_image(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGES.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

pub fn normalize_monitor(key: &str) -> String {
    key.trim().replace('/', "\\").to_lowercase()
}

pub fn same_path(a: &str, b: &str) -> bool {
    normalize_monitor(a) == normalize_monitor(b)
}

/// Rank for sorting wallpapers: active first (0), then recently used in order (1, idx), then rest (2, 0).
pub fn sort_key(path: &str, active: &[String], recent: &[String]) -> (u8, usize) {
    if let Some(i) = active.iter().position(|a| same_path(a, path)) {
        (0, i)
    } else if let Some(i) = recent.iter().position(|r| same_path(r, path)) {
        (1, i)
    } else {
        (2, 0)
    }
}

fn strip_bom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

/// Resolves `path` to a `project.json` formatted with forward slashes and matching the preferred
/// (non-all-lowercase) path casing found in Wallpaper Engine's `config.json` (`wallpaperconfigrecent`,
/// `wproperties`, `selectedwallpapers`), avoiding duplicate case-variant keys inside Wallpaper Engine.
pub fn preferred_path(path: &str, config_json: &str, user: &str, install_dir: &Path) -> String {
    let target_dir = Path::new(path).parent().map(|d| d.to_string_lossy().replace('/', "\\")).unwrap_or_default();
    let norm_dir = normalize_monitor(&target_dir);
    let mut best: Option<String> = None;
    let mut consider = |raw: &str| {
        let resolved = resolve(install_dir, raw);
        let Some(dir) = Path::new(&resolved).parent() else { return };
        let dir_s = dir.to_string_lossy().replace('\\', "/");
        if normalize_monitor(&dir_s) != norm_dir {
            return;
        }
        let has_upper = dir_s.chars().any(|c| c.is_ascii_uppercase());
        if has_upper || best.is_none() {
            let replace = best.as_ref().is_none_or(|b| !b.chars().any(|c| c.is_ascii_uppercase()) && has_upper);
            if replace {
                best = Some(dir_s);
            }
        }
    };
    if let Ok(root) = serde_json::from_str::<Value>(strip_bom(config_json)) {
        if let Some(obj) = root.as_object() {
            let ul = user.to_lowercase();
            let q = format!("?{ul}");
            let profile = obj.iter().find(|(k, _)| k.to_lowercase() == ul || k.to_lowercase() == q).map(|(_, v)| v).or_else(|| obj.values().next());
            if let Some(p) = profile {
                if let Some(wp) = p.get("wproperties").and_then(Value::as_object) {
                    for k in wp.keys() {
                        consider(k);
                    }
                }
                if let Some(rec) = p.get("general").and_then(|g| g.get("wallpaperconfigrecent")).and_then(Value::as_array) {
                    for item in rec {
                        if let Some(sel) = item.get("config").and_then(|c| c.get("selectedwallpapers")).and_then(Value::as_object) {
                            for v in sel.values() {
                                if let Some(raw) = entry_file(v) {
                                    consider(raw);
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(sel) = selected_map(&root, user) {
            for v in sel.values() {
                if let Some(raw) = entry_file(v) {
                    consider(raw);
                }
            }
        }
    }
    if let Some(dir) = best {
        return format!("{}/project.json", dir.trim_end_matches('/'));
    }
    path.replace('\\', "/")
}

/// If a Wallpaper Engine config points at a media/package file inside a project folder
/// (for example `.../workshop/content/431960/12345/scene.pkg`), returns the sibling `project.json`.
pub fn canonical_project(path: &str, exists: impl Fn(&Path) -> bool) -> String {
    if is_project(path) {
        return path.to_string();
    }
    let p = Path::new(path);
    if let Some(dir) = p.parent() {
        let proj = dir.join("project.json");
        if exists(&proj) {
            return proj.to_string_lossy().replace('/', "\\");
        }
    }
    path.to_string()
}

/// All selected wallpaper paths across monitors (deduplicated case-insensitively).
pub fn all_selected(config_json: &str, user: &str, install_dir: &Path) -> Vec<String> {
    let Ok(root) = serde_json::from_str::<Value>(strip_bom(config_json)) else { return vec![] };
    let Some(map) = selected_map(&root, user) else { return vec![] };
    let mut out: Vec<String> = vec![];
    for v in map.values() {
        let Some(raw) = entry_file(v) else { continue };
        let resolved = resolve(install_dir, raw);
        if !out.iter().any(|x| same_path(x, &resolved)) {
            out.push(resolved);
        }
    }
    out
}

fn resolve(base: &Path, raw: &str) -> String {
    let clean = raw.trim().replace('/', "\\");
    let p = Path::new(&clean);
    if p.is_absolute() || clean.starts_with("\\\\") {
        clean
    } else {
        base.join(p).to_string_lossy().replace('/', "\\")
    }
}

fn selected_map<'a>(root: &'a Value, user: &str) -> Option<&'a serde_json::Map<String, Value>> {
    let pick = |v: &'a Value| v.get("general")?.get("wallpaperconfig")?.get("selectedwallpapers")?.as_object();
    if let Some(obj) = root.as_object() {
        let user_l = user.to_lowercase();
        let q_user = format!("?{user_l}");
        for (k, v) in obj {
            let kl = k.to_lowercase();
            if kl == user_l || kl == q_user {
                if let Some(m) = pick(v) {
                    return Some(m);
                }
            }
        }
        // Username in Windows may differ from the profile key Wallpaper Engine recorded.
        for v in obj.values() {
            if let Some(m) = pick(v) {
                if !m.is_empty() {
                    return Some(m);
                }
            }
        }
    }
    pick(root)
}

fn entry_file(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s),
        Value::Object(m) => m.get("file").and_then(Value::as_str).filter(|s| !s.trim().is_empty()),
        _ => None,
    }
}

/// Stable text snapshot of the active wallpaper mapping so callers can ignore unrelated config edits.
pub fn selected_fingerprint(config_json: &str, user: &str) -> Option<String> {
    let root: Value = serde_json::from_str(strip_bom(config_json)).ok()?;
    let map = selected_map(&root, user)?;
    let mut pairs: Vec<(String, String)> = map.iter().filter_map(|(k, v)| Some((normalize_monitor(k), entry_file(v)?.trim().to_lowercase()))).collect();
    pairs.sort();
    serde_json::to_string(&pairs).ok()
}

/// Finds the selected wallpaper file (usually `project.json`, `scene.pkg`, or a media path) for `monitor_id`.
pub fn selected_wallpaper(config_json: &str, user: &str, monitor_id: &str, install_dir: &Path) -> Option<String> {
    let root: Value = serde_json::from_str(strip_bom(config_json)).ok()?;
    let map = selected_map(&root, user)?;
    if map.is_empty() {
        return None;
    }
    let target = normalize_monitor(monitor_id);
    let chosen = (!target.is_empty())
        .then(|| map.iter().find(|(k, _)| normalize_monitor(k) == target).map(|(_, v)| v))
        .flatten()
        .or_else(|| map.iter().find(|(k, _)| matches!(normalize_monitor(k).as_str(), "default" | "*" | "monitor0")).map(|(_, v)| v))
        .or_else(|| (map.len() == 1).then(|| map.values().next()).flatten())
        .or_else(|| map.values().next())?;
    let raw = entry_file(chosen)?;
    Some(resolve(install_dir, raw))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub title: String,
    pub preview: Option<String>,
    pub file: Option<String>,
    pub kind: String,
}

pub fn parse_project(json: &str, project_dir: &Path) -> Option<Project> {
    let v: Value = serde_json::from_str(strip_bom(json)).ok()?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty());
    Some(Project {
        title: s("title").unwrap_or("").to_string(),
        preview: s("preview").map(|p| resolve(project_dir, p)),
        file: s("file").map(|p| resolve(project_dir, p)),
        kind: s("type").unwrap_or("").to_string(),
    })
}

/// Picks the best preview image for a Wallpaper Engine `project.json`.
pub fn preview_path(project_json_path: &Path, json: &str, exists: impl Fn(&Path) -> bool) -> Option<String> {
    let dir = project_json_path.parent()?;
    if let Some(p) = parse_project(json, dir) {
        if let Some(prev) = p.preview.filter(|x| is_image(x) && exists(Path::new(x))) {
            return Some(prev);
        }
        if let Some(file) = p.file.filter(|x| is_image(x) && exists(Path::new(x))) {
            return Some(file);
        }
    }
    for name in FALLBACK_PREVIEWS {
        let candidate: PathBuf = dir.join(name);
        if exists(&candidate) {
            return Some(candidate.to_string_lossy().replace('/', "\\"));
        }
    }
    None
}

pub fn title_from_json(json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(strip_bom(json)).ok()?;
    v.get("title").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Returns `true` only for actual Wallpaper Engine wallpapers (excluding Workshop assets, presets,
/// effects, templates, etc. such as `file: "assets.json"`).
pub fn is_wallpaper_project(json: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(strip_bom(json)) else { return false };
    let file = v.get("file").and_then(Value::as_str).map(str::trim).unwrap_or("");
    if file.is_empty() || file.eq_ignore_ascii_case("assets.json") || file.to_lowercase().ends_with("/assets.json") || file.to_lowercase().ends_with("\\assets.json") {
        return false;
    }
    match v.get("type").and_then(Value::as_str).map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()) {
        Some(t) => matches!(t.as_str(), "scene" | "video" | "web" | "application" | "image"),
        None => true,
    }
}

/// Reads Wallpaper Engine's own `general.wallpaperconfigrecent` list (newest first, deduplicated).
pub fn recent_wallpapers(config_json: &str, user: &str, install_dir: &Path) -> Vec<String> {
    let Ok(root) = serde_json::from_str::<Value>(strip_bom(config_json)) else { return vec![] };
    fn pick(v: &Value) -> Option<&Vec<Value>> {
        v.get("general")?.get("wallpaperconfigrecent")?.as_array()
    }
    let arr = root
        .as_object()
        .and_then(|obj| {
            let ul = user.to_lowercase();
            let q = format!("?{ul}");
            obj.iter().find(|(k, _)| k.to_lowercase() == ul || k.to_lowercase() == q).and_then(|(_, v)| pick(v)).or_else(|| obj.values().find_map(pick))
        })
        .or_else(|| pick(&root));
    let Some(list) = arr else { return vec![] };
    let mut out: Vec<String> = vec![];
    for item in list.iter().rev() {
        let Some(sel) = item.get("config").and_then(|c| c.get("selectedwallpapers")).and_then(Value::as_object) else {
            continue;
        };
        for v in sel.values() {
            let Some(raw) = entry_file(v) else { continue };
            let resolved = resolve(install_dir, raw);
            if !out.iter().any(|x| same_path(x, &resolved)) {
                out.push(resolved);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_CONFIG: &str = r#"{
        "Ada": {
            "general": {
                "wallpaperconfig": {
                    "selectedwallpapers": {
                        "\\\\?\\DISPLAY#AUS32B4#5&319c3533&0&UID135430#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}": {
                            "file": "C:/Steam/steamapps/workshop/content/431960/123456/project.json"
                        },
                        "\\\\?\\DISPLAY#DEL4000#1&2&UID99#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}": {
                            "file": "projects/defaultprojects/neon/project.json"
                        }
                    }
                }
            }
        }
    }"#;

    #[test]
    fn matches_monitor_and_resolves_relative_paths() {
        let dir = Path::new(r"C:\Steam\steamapps\common\wallpaper_engine");
        let mon1 = r"\\?\DISPLAY#AUS32B4#5&319c3533&0&UID135430#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let mon2 = r"\\?\display#del4000#1&2&uid99#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        assert_eq!(selected_wallpaper(SAMPLE_CONFIG, "Ada", mon1, dir).as_deref(), Some(r"C:\Steam\steamapps\workshop\content\431960\123456\project.json"));
        assert_eq!(selected_wallpaper(SAMPLE_CONFIG, "OtherUser", mon2, dir).as_deref(), Some(r"C:\Steam\steamapps\common\wallpaper_engine\projects\defaultprojects\neon\project.json"));
    }

    #[test]
    fn falls_back_to_single_or_root_entry_and_string_value() {
        let dir = Path::new(r"C:\WE");
        let cfg = r#"{"general":{"wallpaperconfig":{"selectedwallpapers":{"Monitor0":"projects/my/pic.png"}}}}"#;
        assert_eq!(selected_wallpaper(cfg, "anyone", r"\\?\DISPLAY#XYZ", dir).as_deref(), Some(r"C:\WE\projects\my\pic.png"));
    }

    #[test]
    fn fingerprint_ignores_unrelated_settings() {
        let a = r#"{"Ada":{"general":{"fps":60,"wallpaperconfig":{"selectedwallpapers":{"M1":{"file":"a/project.json"}}}}}}"#;
        let b = r#"{"Ada":{"general":{"fps":30,"wallpaperconfig":{"selectedwallpapers":{"m1":{"file":"A/project.json"}}}}}}"#;
        let c = r#"{"Ada":{"general":{"fps":30,"wallpaperconfig":{"selectedwallpapers":{"m1":{"file":"b/project.json"}}}}}}"#;
        assert_eq!(selected_fingerprint(a, "Ada"), selected_fingerprint(b, "Ada"));
        assert_ne!(selected_fingerprint(a, "Ada"), selected_fingerprint(c, "Ada"));
    }

    #[test]
    fn parses_project_and_picks_preview() {
        let p = Path::new(r"C:\ws\123\project.json");
        let json = r#"{"title":"Rainy Night","type":"scene","file":"scene.pkg","preview":"preview.jpg"}"#;
        assert_eq!(preview_path(p, json, |x| x.ends_with("preview.jpg")).as_deref(), Some(r"C:\ws\123\preview.jpg"));
        assert_eq!(title_from_json(json).as_deref(), Some("Rainy Night"));

        let fallback = r#"{"title":"Clip","type":"video","file":"clip.mp4"}"#;
        assert_eq!(preview_path(p, fallback, |x| x.ends_with("preview.png")).as_deref(), Some(r"C:\ws\123\preview.png"));
        assert_eq!(preview_path(p, fallback, |_| false), None);

        let img = r#"{"title":"Still","type":"image","file":"art.webp"}"#;
        assert_eq!(preview_path(p, img, |x| x.ends_with("art.webp")).as_deref(), Some(r"C:\ws\123\art.webp"));
    }

    #[test]
    fn identifies_engine_exes_and_host_windows() {
        assert!(is_engine_exe(r"C:\Program Files (x86)\Steam\steamapps\common\wallpaper_engine\wallpaper64.exe"));
        assert!(is_engine_exe("WALLPAPER32.EXE"));
        assert!(!is_engine_exe("notepad.exe"));
        assert!(is_host_window(r"C:\we\wallpaper64.exe", "Static", false));
        assert!(!is_host_window(r"C:\we\wallpaper64.exe", "WPEUI", true));
        assert!(is_host_window("explorer.exe", "WPELiveWallpaper", true));
        assert!(!is_host_window("chrome.exe", "Chrome_WidgetWin_1", false));
    }

    #[test]
    fn orders_active_then_recent_then_rest() {
        let dir = Path::new(r"C:\WE");
        let all = all_selected(SAMPLE_CONFIG, "Ada", dir);
        assert_eq!(all.len(), 2);
        let active = vec![r"C:\a\project.json".to_string()];
        let recent = vec![r"C:\b\project.json".to_string(), r"C:\c\pic.png".to_string()];
        let mut items = vec![r"C:\z\pic.png", r"C:\c\pic.png", r"C:\a\project.json", r"C:\b\project.json", r"C:\m\pic.png"];
        items.sort_by_key(|p| sort_key(p, &active, &recent));
        assert_eq!(items, vec![r"C:\a\project.json", r"C:\b\project.json", r"C:\c\pic.png", r"C:\z\pic.png", r"C:\m\pic.png"]);
        assert!(same_path("C:/a/project.json", r"c:\A\PROJECT.JSON"));
    }

    #[test]
    fn resolves_scene_pkg_to_sibling_project_and_strips_bom() {
        let cfg = "\u{feff}{\"X123g\":{\"general\":{\"wallpaperconfig\":{\"selectedwallpapers\":{\"Monitor0\":{\"file\":\"C:/Steam/steamapps/workshop/content/431960/3687249013/scene.pkg\"}}}}}}";
        let dir = Path::new(r"C:\Steam\steamapps\common\wallpaper_engine");
        let sel = selected_wallpaper(cfg, "X123g", r"\\?\DISPLAY#MON", dir).unwrap();
        assert_eq!(sel, r"C:\Steam\steamapps\workshop\content\431960\3687249013\scene.pkg");
        let proj = canonical_project(&sel, |p| p.ends_with("project.json"));
        assert_eq!(proj, r"C:\Steam\steamapps\workshop\content\431960\3687249013\project.json");
    }

    #[test]
    fn filters_assets_and_reads_engine_recents() {
        assert!(!is_wallpaper_project(r#"{"title":"Dock","file":"assets.json"}"#));
        assert!(!is_wallpaper_project(r#"{"title":"Preset","type":"preset","file":"preset.json"}"#));
        assert!(!is_wallpaper_project(r#"{"title":"Empty"}"#));
        assert!(is_wallpaper_project(r#"{"title":"Rain","type":"Scene","file":"scene.json"}"#));
        assert!(is_wallpaper_project(r#"{"title":"Clip","type":"video","file":"clip.mp4"}"#));
        assert!(is_wallpaper_project(r#"{"title":"Legacy","file":"audiophile.json"}"#));

        let cfg = r#"{"Ada":{"general":{"wallpaperconfigrecent":[
            {"config":{"selectedwallpapers":{"Monitor0":{"file":"C:/ws/1/scene.pkg"}}}},
            {"config":{"selectedwallpapers":{"Monitor0":{"file":"c:/ws/2/scene.pkg"}}}},
            {"config":{"selectedwallpapers":{"Monitor0":{"file":"C:/ws/1/scene.pkg"}}}}
        ]}}}"#;
        let rec = recent_wallpapers(cfg, "Ada", Path::new(r"C:\WE"));
        assert_eq!(rec, vec![r"C:\ws\1\scene.pkg", r"c:\ws\2\scene.pkg"]);
    }

    #[test]
    fn preferred_path_matches_title_case_from_config_with_forward_slashes() {
        let cfg = r#"{
            "Ada": {
                "general": {
                    "wallpaperconfig": {
                        "selectedwallpapers": {
                            "Monitor0": { "file": "c:/program files (x86)/steam/steamapps/workshop/content/431960/3669681034/scene.pkg" }
                        }
                    }
                },
                "wproperties": {
                    "C:/Program Files (x86)/Steam/steamapps/workshop/content/431960/3669681034/scene.pkg": { "Monitor0": { "volume": 0 } }
                }
            }
        }"#;
        let out = preferred_path(
            r"c:\program files (x86)\steam\steamapps\workshop\content\431960\3669681034\project.json",
            cfg,
            "Ada",
            Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\wallpaper_engine"),
        );
        assert_eq!(out, "C:/Program Files (x86)/Steam/steamapps/workshop/content/431960/3669681034/project.json");
    }
}
