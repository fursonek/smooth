//! A read-only view of the user's local library. All disk access, configuration
//! parsing and command confirmation run on workers. No periodic polling.
use crate::app::App;
use crate::jobs::{Link, Msg};
use crate::state::{Field, What};
use crate::views::topic;
use serde_json::Value;
use smooth_core::config::Island;
use smooth_core::engine::{arguments, key, selections, Control, Display, Library, Paper, Problem, Selection, Stamp, Tab};
use smooth_platform::engine::{displays, engine_folders, running_engine};
use smooth_platform::{files, util};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Integration {
    pub library: Option<Library>,
    pub tab: Tab,
    pub scanning: bool,
    pub pending: Option<Control>,
    pub problem: Option<Problem>,
    pub sent: Option<Control>,
    // Engine does not add command-line selections to its recent list.
    // Keep them in memory only, and never rewrite the Engine configuration.
    seen: HashMap<String, Vec<String>>,
    reload: bool,
    watch: Option<(PathBuf, files::Watch)>,
}
pub enum Reply {
    Same,
    Selection(Stamp, HashMap<isize, Selection>),
    Loaded(Option<Library>),
    Command(Control, Result<(), Problem>),
}
fn json(path: &Path, max: u64) -> Option<Value> {
    let mut data = Vec::new();
    std::fs::File::open(path).ok()?.take(max + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 > max {
        return None;
    }
    serde_json::from_slice(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&data)).ok()
}
fn under(dir: &Path, relative: &str) -> Option<PathBuf> {
    let path = Path::new(relative);
    if relative.is_empty() || relative.contains(':') || path.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
        return None;
    }
    let file = dir.join(path);
    if !file.is_file() || !file.canonicalize().ok()?.starts_with(dir.canonicalize().ok()?) {
        return None;
    }
    Some(file)
}
fn preview(dir: &Path, relative: &str) -> Option<String> {
    let p = under(dir, relative)?;
    let ext = p.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp") {
        return None;
    }
    Some(p.to_string_lossy().into_owned())
}
fn read_paper(dir: &Path, workshop: bool) -> Option<Paper> {
    let path = dir.join("project.json");
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let info = json(&path, 4 * 1024 * 1024)?;
    let kind = info["type"].as_str().unwrap_or("").to_ascii_lowercase();
    // Never run an executable wallpaper or pass arbitrary files to the shell.
    if !matches!(kind.as_str(), "" | "scene" | "video" | "web") {
        return None;
    }
    let file = info["file"].as_str().unwrap_or_default();
    let dep = info["dependency"].as_str().is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
    if !file.is_empty() {
        let extension = Path::new(file).extension()?.to_str()?.to_ascii_lowercase();
        if !matches!(extension.as_str(), "json" | "pkg" | "mp4" | "webm" | "mkv" | "m4v" | "mov" | "avi" | "wmv" | "html" | "htm") {
            return None;
        }
        if under(dir, file).is_none() && !(extension == "json" && under(dir, "scene.pkg").is_some() && file == "scene.json") {
            return None;
        }
    } else if !dep {
        return None;
    }
    let title = info["title"].as_str().map(str::trim).filter(|v| !v.is_empty()).unwrap_or_else(|| dir.file_name().and_then(|n| n.to_str()).unwrap_or("Wallpaper"));
    let title = title.chars().filter(|c| !c.is_control()).take(160).collect::<String>();
    let thumb = info["preview"].as_str().and_then(|p| preview(dir, p)).or_else(|| ["preview.jpg", "preview.png", "preview.gif"].into_iter().find_map(|p| preview(dir, p)));
    Some(Paper { title, key: key(dir), preview: thumb, path, workshop, updated: meta.modified().ok() })
}

fn current_config(root: &Path, screens: &[Display]) -> Option<HashMap<isize, Selection>> {
    let cfg = json(&root.join("config.json"), 32 * 1024 * 1024)?;
    selections(&cfg, &std::env::var("USERNAME").ok()?, screens)
}
fn scan(prior: Option<Stamp>) -> Reply {
    let Some((root, workshop)) = engine_folders() else { return Reply::Loaded(None) };
    let pid = prior.as_ref().and_then(|p| p.running.as_ref()).map(|pair| pair.0);
    let running = running_engine(&root, pid);
    let modified = std::fs::metadata(root.join("config.json")).and_then(|m| m.modified()).ok();
    let stamp = Stamp { root: root.clone(), running, modified, displays: displays() };
    if prior.as_ref() == Some(&stamp) {
        return Reply::Same;
    }
    let mut s = current_config(&root, &stamp.displays);
    if s.is_none() && modified.is_some() {
        // The Engine may still be writing its JSON during a transition.
        std::thread::sleep(Duration::from_millis(150));
        s = current_config(&root, &stamp.displays);
        if s.is_none() && prior.is_some() {
            return Reply::Same;
        }
    }
    let s = s.unwrap_or_default();
    // A playlist change only changes the selection. Reuse the indexed projects
    // until the picker opens, Refresh is pressed or the installation moves.
    if prior.is_some_and(|p| p.root == root) {
        return Reply::Selection(stamp, s);
    }
    let mut papers = vec![];
    let mut ids = HashSet::new();
    let local = [root.join("projects/myprojects"), root.join("projects/defaultprojects")];
    for (folder, subscribed) in workshop.into_iter().map(|d| (d, true)).chain(local.into_iter().map(|d| (d, false))) {
        for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            if subscribed && !e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if let Some(p) = read_paper(&e.path(), subscribed) {
                if ids.insert(p.key.clone()) {
                    papers.push(p);
                }
            }
        }
    }
    // Stable order while changing wallpaper. The Recent tab follows Engine history.
    papers.sort_by(|a, b| b.updated.cmp(&a.updated).then(a.title.cmp(&b.title)).then(a.key.cmp(&b.key)));
    Reply::Loaded(Some(Library { stamp, papers, routes: s }))
}

fn send(stamp: &Stamp, action: &Control, args: Vec<OsString>, monitor: isize) -> Result<(), Problem> {
    let old = stamp.running.as_ref().map(|r| r.0);
    let (_, exe) = running_engine(&stamp.root, old).ok_or(Problem::NotRunning)?;
    if let Control::Choose(id) = action {
        let file = Path::new(args.get(3).ok_or(Problem::Failed)?);
        let folder = file.parent().ok_or(Problem::Failed)?;
        // Re-check at point of use in case Steam removed/updated a project.
        if key(folder) != *id || !std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) || read_paper(folder, false).is_none_or(|paper| paper.path != file) {
            return Err(Problem::Failed);
        }
    }
    if matches!(action, Control::Choose(_) | Control::Next) {
        let live = displays();
        if live != stamp.displays || current_config(&stamp.root, &live).and_then(|s| s.get(&monitor).cloned()).is_none_or(|s| args.last().is_none_or(|arg| *arg != s.location.as_str())) {
            return Err(Problem::NotConfirmed);
        }
    }
    let mut child =
        Command::new(exe).current_dir(&stamp.root).args(args).creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|_| Problem::Failed)?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => break,
            Ok(None) if start.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(45)),
            // Never kill the user's Engine if it happened to restart.
            _ => return Err(Problem::Failed),
        }
    }
    if let Control::Choose(id) = action {
        for _ in 0..20 {
            if current_config(&stamp.root, &stamp.displays).is_some_and(|s| s.get(&monitor).and_then(|s| s.current.as_ref()) == Some(id)) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        return Err(Problem::NotConfirmed);
    }
    Ok(())
}
fn post(link: &Link, on_error: Reply, work: impl FnOnce() -> Reply + Send + 'static) {
    let link = link.clone();
    util::thread("wallpaper-engine", move || {
        let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(on_error);
        link.send(Msg::Engine(reply));
    });
}
impl App {
    pub fn scan_engine(&mut self, force: bool) {
        if self.st.cfg.bar.zone(Island::Wallpaper).is_none() && self.panel() != Some(&What::Widget(Island::Wallpaper)) {
            return;
        }
        let state = &mut self.st.engine;
        if state.scanning {
            state.reload = true;
            return;
        }
        state.scanning = true;
        let prior = if force { None } else { state.library.as_ref().map(|s| s.stamp.clone()) };
        post(&self.link, Reply::Same, move || scan(prior));
    }
    pub fn engine_tab(&mut self, tab: Tab) {
        self.st.engine.tab = tab;
        self.st.drafts.remove(&Field::Wallpaper);
        self.set_field(None);
        self.dirty |= topic::WALL | topic::EDIT;
    }
    pub fn engine_control(&mut self, c: Control, monitor: isize) {
        let engine = &mut self.st.engine;
        if engine.pending.is_some() {
            return;
        }
        let Some(lib) = &engine.library else {
            return;
        };
        self.dirty |= topic::WALL;
        engine.sent = None;
        if !lib.running() {
            engine.problem = Some(Problem::NotRunning);
            return;
        }
        let Some(args) = arguments(&c, lib, monitor) else {
            engine.problem = Some(Problem::Failed);
            self.scan_engine(true);
            return;
        };
        engine.pending = Some(c.clone());
        engine.problem = None;
        let stamp = lib.stamp.clone();
        post(&self.link, Reply::Command(c.clone(), Err(Problem::Failed)), move || {
            let result = send(&stamp, &c, args, monitor);
            Reply::Command(c, result)
        });
    }
    pub fn engine_reply(&mut self, reply: Reply) {
        if self.st.cfg.bar.zone(Island::Wallpaper).is_none() && self.panel() != Some(&What::Widget(Island::Wallpaper)) {
            self.st.engine = Integration::default();
            return;
        }
        let state = &mut self.st.engine;
        match reply {
            Reply::Same => state.scanning = false,
            Reply::Selection(stamp, routes) => {
                state.scanning = false;
                if let Some(lib) = &mut state.library {
                    if lib.stamp.running != stamp.running {
                        state.sent = None;
                        state.problem = None;
                    }
                    lib.stamp = stamp;
                    lib.routes = routes;
                    lib.merge_session(&mut state.seen);
                    self.dirty |= topic::WALL;
                }
            }
            Reply::Loaded(mut data) => {
                state.scanning = false;
                if let Some(lib) = &mut data {
                    lib.merge_session(&mut state.seen);
                    if state.library.is_none() && !lib.papers.iter().any(|p| p.workshop) {
                        state.tab = Tab::Local;
                    }
                    if lib.running() && state.problem == Some(Problem::NotRunning) {
                        state.problem = None;
                    }
                    if state.library.as_ref().and_then(|l| l.stamp.running.as_ref()) != lib.stamp.running.as_ref() {
                        state.sent = None;
                    }
                }
                let root = data.as_ref().map(|lib| &lib.stamp.root);
                if state.watch.as_ref().map(|(dir, _)| dir) != root {
                    state.watch = root.and_then(|dir| {
                        let link = self.link.clone();
                        let cfg = dir.join("config.json");
                        let mut modified = data.as_ref()?.stamp.modified;
                        let watch = files::watch(dir, move || {
                            // The Engine writes unrelated logs in this directory too.
                            let now = std::fs::metadata(&cfg).and_then(|m| m.modified()).ok();
                            if now != modified {
                                modified = now;
                                link.send(Msg::EngineChanged);
                            }
                        })?;
                        Some((dir.clone(), watch))
                    });
                }
                state.library = data;
                self.dirty |= topic::WALL;
            }
            Reply::Command(c, result) => {
                state.pending = None;
                state.problem = result.err();
                if result.is_ok() {
                    state.sent = Some(c);
                }
                self.dirty |= topic::WALL;
                self.scan_engine(result.is_err());
            }
        }
        if !self.st.engine.scanning && std::mem::take(&mut self.st.engine.reload) {
            self.scan_engine(true);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previews_must_be_inside_the_project() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        assert!(under(&folder, "engine.rs").is_some());
        assert!(under(&folder, "../Cargo.toml").is_none());
        assert!(under(&folder, r"C:\Windows\win.ini").is_none());
        assert!(preview(&folder, "main.rs").is_none());
        assert!(read_paper(&folder, true).is_none());
    }
    #[test]
    #[ignore = "local read-only check of an installed Wallpaper Engine library"]
    fn installed_library() {
        let Reply::Loaded(Some(lib)) = scan(None) else { panic!("No library") };

        assert!(!lib.stamp.displays.is_empty());
        let first = lib.papers.first().expect("at least one installed project");
        let mut locations = HashSet::new();
        for screen in &lib.stamp.displays {
            if !lib.connected(screen.id) {
                assert!(lib.current(screen.id).is_none());
                assert!(arguments(&Control::Choose(first.key.clone()), &lib, screen.id).is_none());
                assert!(arguments(&Control::Next, &lib, screen.id).is_none());
                continue;
            }
            let paper = lib.current(screen.id).unwrap();
            let args = arguments(&Control::Choose(paper.key.clone()), &lib, screen.id).unwrap();
            assert_eq!(arguments(&Control::Next, &lib, screen.id).unwrap()[3], args[5]);
            assert!(locations.insert(args[5].clone()));
        }
        assert_eq!(lib.routes.len(), locations.len());
        println!("{} display routes resolved, {} safely unassigned, {} projects read", locations.len(), lib.stamp.displays.len() - locations.len(), lib.papers.len());
        assert!(lib.papers.iter().all(|p| p.path.is_file()));
        assert!(matches!(scan(Some(lib.stamp)), Reply::Same));
    }
}
