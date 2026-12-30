//! Map Wallpaper Engine projects to the screen that owns a panel. Display order
//! can change between sessions, especially when a remote desktop is connected.
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Tab {
    #[default]
    Workshop,
    Recent,
    Local,
    Windows,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    Choose(String),
    Play,
    Pause,
    Mute,
    Unmute,
    Next,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    NotRunning,
    Failed,
    NotConfirmed,
}
#[derive(Clone, Debug)]
pub struct Paper {
    pub title: String,
    pub key: String,
    pub preview: Option<String>,
    pub path: PathBuf,
    pub workshop: bool,
    pub updated: Option<SystemTime>,
}
impl Paper {
    pub fn image(&self) -> Option<String> {
        self.preview.as_ref().map(|p| format!("wall:{p}"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Display {
    pub id: isize,
    pub name: String,
    pub device: Option<String>,
    pub w: i32,
    pub h: i32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub root: PathBuf,
    pub running: Option<(u32, PathBuf)>,
    pub modified: Option<SystemTime>,
    pub displays: Vec<Display>,
}
#[derive(Clone, Debug)]
pub struct Library {
    pub stamp: Stamp,
    pub papers: Vec<Paper>,
    pub routes: HashMap<isize, Selection>,
}
impl Library {
    pub fn running(&self) -> bool {
        self.stamp.running.is_some()
    }
    pub fn current(&self, monitor: isize) -> Option<&Paper> {
        let key = self.routes.get(&monitor)?.current.as_ref()?;
        self.papers.iter().find(|p| p.key == *key)
    }
    pub fn has_playlist(&self, monitor: isize) -> bool {
        self.routes.get(&monitor).is_some_and(|s| s.playlist)
    }
    pub fn connected(&self, monitor: isize) -> bool {
        self.routes.contains_key(&monitor)
    }
    pub fn resolution(&self, monitor: isize) -> Option<(i32, i32)> {
        self.stamp.displays.iter().find(|d| d.id == monitor).map(|d| (d.w, d.h))
    }
    pub fn merge_session(&mut self, seen: &mut HashMap<String, Vec<String>>) {
        let running = self.running();
        for s in self.routes.values_mut() {
            let history = seen.entry(s.location.clone()).or_default();
            if running {
                if let Some(current) = &s.current {
                    history.retain(|key| key != current);
                    history.insert(0, current.clone());
                    history.truncate(16);
                }
            }
            let mut ordered = Vec::new();
            for key in history.iter().chain(&s.recent) {
                if !ordered.contains(key) && self.papers.iter().any(|paper| paper.key == *key) {
                    ordered.push(key.clone());
                }
            }
            s.recent = ordered;
        }
    }
    pub fn matching(&self, tab: Tab, search: &str, monitor: isize) -> Vec<&Paper> {
        let q = search.trim().to_lowercase();
        let matches = |p: &&Paper| q.is_empty() || p.title.to_lowercase().contains(&q) || p.key.rsplit('\\').next().is_some_and(|id| id.contains(&q));
        if tab == Tab::Recent {
            self.routes.get(&monitor).into_iter().flat_map(|s| &s.recent).filter_map(|key| self.papers.iter().find(|p| p.key == *key)).filter(matches).collect()
        } else if tab == Tab::Windows {
            Vec::new()
        } else {
            self.papers.iter().filter(|p| matches!(tab, Tab::Workshop) == p.workshop).filter(matches).collect()
        }
    }
}

pub fn key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}
#[derive(Clone, Debug)]
pub struct Selection {
    pub location: String,
    pub current: Option<String>,
    pub recent: Vec<String>,
    pub playlist: bool,
}
/// Engine location IDs survive Windows primary-display changes. Its -monitor
/// indices are a different namespace and can point at an unrelated device.
fn location(info: &Value, screen: &Display, single: bool) -> Option<String> {
    let slots = info["wallpaperconfig"]["selectedwallpapers"].as_object()?;
    if let Some(map) = info["user"]["monitormap"].as_object().filter(|m| !m.is_empty()) {
        // GDI names are reusable. Do not fall back to one after a managed
        // device disappears, even when it happens to be the only display.
        let managed = map.keys().any(|k| k.replace('/', "\\").starts_with(r"\\?\"));
        let name = if managed { screen.device.as_deref()? } else { &screen.name };
        let mut matching = map.iter().filter(|(k, _)| k.replace('/', "\\").eq_ignore_ascii_case(name));
        let (_, record) = matching.next()?;
        if matching.next().is_some() {
            return None;
        }
        let n = u32::try_from(record["location"].as_u64()?).ok()?;
        let id = format!("Monitor{n}");
        return slots.contains_key(&id).then_some(id);
    }
    // Old single-display profiles may have no managed device map at all.
    if single && slots.len() == 1 {
        let id = slots.keys().next()?;
        let n = id.strip_prefix("Monitor")?.parse::<u32>().ok()?;
        if *id == format!("Monitor{n}") {
            return Some(id.clone());
        }
    }
    None
}
fn wallpaper_key(selection: &Value) -> Option<String> {
    let p = selection.get("file")?.as_str()?;
    let path = p.replace('/', "\\");
    Some(path.rsplit_once('\\')?.0.to_lowercase())
}
fn selection(info: &Value, location: String) -> Selection {
    let main = info["wallpaperconfig"]["selectedwallpapers"].get(&location);
    let current = main.and_then(wallpaper_key);
    let playlist = main.is_some_and(|s| s["playlist"].is_object() || s["playlist"].as_str().is_some_and(|p| !p.is_empty()));
    let mut recent = Vec::new();
    if let Some(k) = &current {
        recent.push(k.clone());
    }
    for entry in info["wallpaperconfigrecent"].as_array().into_iter().flatten().take(100) {
        if let Some(k) = entry["config"]["selectedwallpapers"].get(&location).and_then(wallpaper_key) {
            if !recent.contains(&k) {
                recent.push(k);
            }
        }
    }
    Selection { location, current, recent, playlist }
}
pub fn selections(config: &Value, user: &str, screens: &[Display]) -> Option<HashMap<isize, Selection>> {
    let info = config.as_object()?.iter().find(|(name, _)| name.eq_ignore_ascii_case(user))?.1.get("general")?;
    let mut routes = HashMap::new();
    let mut unique = HashSet::new();
    for screen in screens {
        if let Some(slot) = location(info, screen, screens.len() == 1) {
            // Never silently switch another display when the saved map is stale.
            if !unique.insert(slot.clone()) {
                routes.retain(|_, s: &mut Selection| s.location != slot);
                continue;
            }
            routes.insert(screen.id, selection(info, slot));
        }
    }
    Some(routes)
}
pub fn arguments(c: &Control, library: &Library, monitor: isize) -> Option<Vec<OsString>> {
    let mut args = vec![OsString::from("-control")];
    match c {
        Control::Choose(id) => {
            let paper = library.papers.iter().find(|p| p.key == *id)?;
            args.extend(["openWallpaper".into(), "-file".into(), paper.path.as_os_str().to_owned()]);
        }
        _ => args.push(OsString::from(match c {
            Control::Play => "play",
            Control::Pause => "pause",
            Control::Mute => "mute",
            Control::Unmute => "unmute",
            Control::Next => "nextWallpaper",
            Control::Choose(_) => unreachable!(),
        })),
    }
    if matches!(c, Control::Choose(_) | Control::Next) {
        args.extend(["-location".into(), library.routes.get(&monitor)?.location.clone().into()]);
    }
    Some(args)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn display(id: isize, code: &str) -> Display {
        Display { id, name: format!(r"\\.\DISPLAY{id}"), device: Some(format!(r"\\?\DISPLAY#{code}")), w: 2560, h: 1440 }
    }
    fn fake() -> Library {
        let papers = [(r"D:\Steam Library\431960\308", "Dream 4K", true), (r"D:\Steam Library\431960\212", "午后微风", true), (r"D:\Steam Library\myprojects\sky", "Sky", false)]
            .into_iter()
            .map(|(dir, title, workshop)| Paper { title: title.into(), key: key(Path::new(dir)), preview: None, path: Path::new(dir).join("project.json"), workshop, updated: None })
            .collect::<Vec<_>>();
        Library {
            stamp: Stamp { root: PathBuf::new(), running: None, modified: None, displays: vec![display(1, "panel")] },
            routes: HashMap::from([(1, Selection { location: "Monitor0".into(), current: Some(papers[1].key.clone()), recent: vec![papers[1].key.clone(), papers[0].key.clone()], playlist: false })]),
            papers,
        }
    }
    #[test]
    fn user_and_per_monitor_history_are_deduplicated() {
        let config = json!({"Alice":{"general":{
            "user":{"monitormap":{"//?/display#panel":{"location":0}}},
            "wallpaperconfig":{"selectedwallpapers":{"Monitor2":{"file":"C:/other/background.mp4"},"Monitor0":{"file":"d:/steam library/431960/212/scene.pkg"}}},
            "wallpaperconfigrecent":[
                {"config":{"selectedwallpapers":{"Monitor0":{"file":"D:/Steam Library/431960/308/beach.mp4"}}}},
                {"config":{"selectedwallpapers":{"Monitor0":{"file":"D:\\Steam Library\\431960\\308\\project.json"}}}},
                {"config":{"selectedwallpapers":{"Monitor0":{"file":"D:/Steam Library/431960/212/project.json"}}}}
            ]
        }}});
        let screens = fake().stamp.displays;
        assert!(selections(&config, "unrelated", &screens).is_none());
        let s = selections(&config, "ALICE", &screens).unwrap().remove(&1).unwrap();
        assert_eq!(s.current, fake().routes[&1].current);
        assert_eq!(s.recent, fake().routes[&1].recent);
    }
    #[test]
    fn remote_primary_is_independent_from_the_managed_location() {
        let config = json!({"Alice":{"general":{
            "user":{"monitormap":{"//?/display#panel":{"location":0},"//?/display#Virtual":{"location":1},"//./DISPLAY1":{"location":1}}},
            "wallpaperconfig":{"selectedwallpapers":{"Monitor1":{"file":"D:/Steam Library/431960/308/beach.mp4","playlist":"waves"},"Monitor0":{"file":"d:/steam library/431960/212/scene.pkg"}}},
            "wallpaperconfigrecent":[{"config":{"selectedwallpapers":{"Monitor0":{"file":"D:/Steam Library/myprojects/sky/background.mp4"}}}}]
        }}});
        let mut lib = fake();
        let screens = [display(10, "VIRTUAL"), display(1, "panel")];
        lib.routes = selections(&config, "alice", &screens).unwrap();
        assert_eq!(lib.current(10).unwrap().title, "Dream 4K");
        assert_eq!(lib.current(1).unwrap().title, "午后微风");
        assert!(!lib.has_playlist(1) && lib.has_playlist(10));
        assert_eq!(lib.matching(Tab::Recent, "", 10).len(), 1);
        assert_eq!(lib.matching(Tab::Recent, "", 1).len(), 2);
        let choose = Control::Choose(lib.papers[2].key.clone());
        assert_eq!(arguments(&choose, &lib, 1).unwrap()[5], "Monitor0");
        assert_eq!(arguments(&choose, &lib, 10).unwrap()[5], "Monitor1");
        assert_eq!(arguments(&Control::Next, &lib, 10).unwrap(), ["-control", "nextWallpaper", "-location", "Monitor1"].map(OsString::from));
        assert!(arguments(&choose, &lib, 2).is_none());
        assert!(arguments(&Control::Next, &lib, 2).is_none());
        lib.stamp.running = Some((1, "wallpaper64.exe".into()));
        let mut seen = HashMap::new();
        lib.merge_session(&mut seen);
        lib.routes.get_mut(&1).unwrap().current = Some(lib.papers[2].key.clone());
        lib.merge_session(&mut seen);
        assert_eq!(lib.matching(Tab::Recent, "", 1)[0].title, "Sky");
        assert_eq!(lib.matching(Tab::Recent, "", 10)[0].title, "Dream 4K");
        assert_eq!(lib.matching(Tab::Recent, "", 10).len(), 1);
    }
    #[test]
    fn no_guess_for_ambiguous_or_stale_displays() {
        let mut config = json!({"Alice":{"general":{"wallpaperconfig":{"selectedwallpapers":{"Monitor7":{"file":"D:/test/scene.pkg"}}}}}});
        let screens = [display(3, "A"), display(4, "B")];
        assert_eq!(selections(&config, "alice", &screens[..1]).unwrap()[&3].location, "Monitor7");
        assert!(selections(&config, "alice", &screens).unwrap().is_empty());
        config["Alice"]["general"]["user"]["monitormap"] = json!({"//?/DISPLAY#A":{"location":7},"//?/DISPLAY#B":{"location":7}});
        assert!(selections(&config, "alice", &screens).unwrap().is_empty());
        config["Alice"]["general"]["user"]["monitormap"] = json!({"//?/DISPLAY#A":{"location":9}});
        assert!(selections(&config, "alice", &screens[..1]).unwrap().is_empty());
    }
    #[test]
    fn search_by_id_or_title_and_keep_sources_separate() {
        let lib = fake();
        assert_eq!(lib.matching(Tab::Workshop, "", 1).len(), 2);
        assert_eq!(lib.matching(Tab::Workshop, " 风 ", 1)[0].title, "午后微风");
        assert_eq!(lib.matching(Tab::Local, "", 1)[0].title, "Sky");
        assert_eq!(lib.matching(Tab::Recent, "", 1)[0].title, "午后微风");
        assert_eq!(lib.matching(Tab::Recent, "dream 4k", 1)[0].title, "Dream 4K");
        assert_eq!(lib.matching(Tab::Workshop, "308", 1)[0].title, "Dream 4K");
        assert!(lib.matching(Tab::Workshop, "sky", 1).is_empty());
    }
    #[test]
    fn recent_tab_includes_command_line_changes_and_omits_removed_items() {
        let mut lib = fake();
        lib.stamp.running = Some((1, "wallpaper64.exe".into()));
        let mut seen = HashMap::new();
        for idx in [1, 2, 0, 1] {
            lib.routes.get_mut(&1).unwrap().current = Some(lib.papers[idx].key.clone());
            lib.routes.get_mut(&1).unwrap().recent = fake().routes[&1].recent.clone();
            lib.merge_session(&mut seen);
        }
        let titles: Vec<_> = lib.matching(Tab::Recent, "", 1).into_iter().map(|p| p.title.as_str()).collect();
        assert_eq!(titles, vec!["午后微风", "Dream 4K", "Sky"]);
        lib.papers.pop();
        lib.merge_session(&mut seen);
        assert_eq!(lib.routes[&1].recent.len(), 2);
        assert!(lib.matching(Tab::Windows, "", 1).is_empty());
    }
    #[test]
    fn controls_never_build_a_shell_command() {
        let lib = fake();
        for (cmd, name) in [(Control::Play, "play"), (Control::Pause, "pause"), (Control::Mute, "mute"), (Control::Unmute, "unmute")] {
            assert_eq!(arguments(&cmd, &lib, 1).unwrap(), ["-control", name].map(OsString::from));
        }
        assert!(arguments(&Control::Choose("arbitrary path".into()), &lib, 1).is_none());
        let args = arguments(&Control::Choose(lib.papers[0].key.clone()), &lib, 1).unwrap();
        assert_eq!(args[3].as_os_str(), lib.papers[0].path);
        assert_eq!(args[0..3], ["-control", "openWallpaper", "-file"].map(OsString::from));
        assert_eq!(args[4..], ["-location", "Monitor0"].map(OsString::from));
    }

    #[test]
    fn do_not_guess_on_an_unrecognised_device() {
        let cfg = json!({"Alice":{"general":{"user":{"monitormap":{"//?/display#old":{"location":1},"//./DISPLAY1":{"location":1}}},
            "wallpaperconfig":{"selectedwallpapers":{"Monitor1":{"file":"D:/wall/scene.pkg"}}}}}});
        assert!(selections(&cfg, "Alice", &[display(1, "new")]).unwrap().is_empty());
    }

    #[test]
    fn losing_the_device_interface_disables_both_location_commands() {
        let cfg = json!({"Alice":{"general":{"user":{"monitormap":{"//?/display#panel":{"location":0},"//./DISPLAY1":{"location":0}}},
            "wallpaperconfig":{"selectedwallpapers":{"Monitor0":{"file":"D:/Steam Library/431960/212/scene.pkg"}}}}}});
        let mut lib = fake();
        let choose = Control::Choose(lib.papers[0].key.clone());
        // The GDI name and saved slot are unchanged throughout.
        for available in [true, false, true] {
            let mut screen = display(1, "panel");
            if !available {
                screen.device = None;
            }
            lib.stamp.displays = vec![screen];
            lib.routes = selections(&cfg, "Alice", &lib.stamp.displays).unwrap();
            assert_eq!(lib.current(1).is_some(), available);
            assert_eq!(arguments(&choose, &lib, 1).is_some(), available);
            assert_eq!(arguments(&Control::Next, &lib, 1).is_some(), available);
        }
    }
}
