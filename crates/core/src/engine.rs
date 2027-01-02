//! The wallpapers of Wallpaper Engine: what its files say about them.
use serde_json::Value;

/// What a wallpaper is called, and its picture next to the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub title: String,
    pub preview: String,
}
/// From a `project.json`. One without a title is a part of something else.
pub fn project(json: &str) -> Option<Project> {
    let v: Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let word = |k: &str| v.get(k).and_then(Value::as_str).map(str::trim).unwrap_or_default();
    let (title, preview) = (word("title"), word("preview"));
    // It is a file in that folder, and nowhere else.
    let plain = !preview.contains(['/', '\\', ':']);
    (!title.is_empty()).then(|| Project { title: title.into(), preview: if plain { preview.into() } else { String::new() } })
}

fn slashes(p: &str) -> String {
    p.replace('/', "\\").to_lowercase()
}
/// The file in use on each screen, by its number, from the settings of the program. They have a part for every user.
pub fn chosen(config: &str, user: &str) -> Vec<(usize, String)> {
    let Ok(v) = serde_json::from_str::<Value>(config.trim_start_matches('\u{feff}')) else { return vec![] };
    let Some(all) = v.as_object() else { return vec![] };
    let part = all.iter().find(|(k, _)| k.to_lowercase() == user.to_lowercase()).map(|(_, p)| p);
    let screens = part.and_then(|p| p.pointer("/general/wallpaperconfig/selectedwallpapers")).and_then(Value::as_object);
    let one = |(k, v): (&String, &Value)| Some((k.strip_prefix("Monitor")?.parse().ok()?, v.get("file")?.as_str().filter(|f| !f.is_empty())?.to_string()));
    screens.into_iter().flatten().filter_map(one).collect()
}
/// Whether that file belongs to the wallpaper in a folder.
pub fn belongs(file: &str, folder: &str) -> bool {
    slashes(file).strip_prefix(slashes(folder).trim_end_matches('\\')).is_some_and(|r| r.starts_with('\\'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_project_has_a_title_and_a_picture_beside_it() {
        let p = project("\u{feff}{\"title\":\" Frieren \",\"type\":\"Scene\",\"file\":\"scene.json\",\"preview\":\"preview.jpg\"}").unwrap();
        assert_eq!((p.title.as_str(), p.preview.as_str()), ("Frieren", "preview.jpg"));
        assert_eq!(project(r#"{"title":"A","preview":"..\\..\\x.jpg"}"#).unwrap().preview, "");
        assert_eq!(project(r#"{"file":"gifscene.json"}"#), None);
        assert_eq!(project("nonsense"), None);
    }
    #[test]
    fn the_chosen_one_is_found_for_the_user() {
        let c = r#"{"?installdirectory":"D:/x","Ann":{"general":{"wallpaperconfig":{"selectedwallpapers":{"Monitor0":{"file":"D:/w/25/scene.pkg"},"Monitor1":{"file":""}}}}},"Bo":{}}"#;
        assert_eq!(chosen(c, "ann"), [(0, "D:/w/25/scene.pkg".to_string())]);
        assert!(chosen(c, "Bo").is_empty() && chosen(c, "Cy").is_empty() && chosen("", "Ann").is_empty());
        assert!(belongs("D:/w/25/scene.pkg", r"D:\W\25") && !belongs("D:/w/255/scene.pkg", r"D:\w\25"));
    }
}
