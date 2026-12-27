//! A folder is a reference to its original path. Only enumerate the direct children,
//! on demand, off the UI thread. Closing or switching folders invalidates late replies.
use crate::acts::At;
use crate::app::{App, Tick};
use crate::jobs::Msg;
use crate::state::What;
use crate::views::topic;
use smooth_core::folders::{self, View};
use smooth_core::i18n::tr;
use smooth_core::tasks::{match_app, Shortcut};
use smooth_platform::explorer::Locations;
use smooth_platform::util;
use smooth_platform::wins;
use std::collections::HashMap;
use std::os::windows::fs::MetadataExt;

#[derive(Default)]
pub struct Contents {
    pub items: Vec<Entry>,
    pub failed: bool,
    pub more: bool,
}

pub struct Entry {
    pub name: String,
    pub path: String,
    pub dir: bool,
}

fn read(path: &str) -> Contents {
    let mut out = Contents::default();
    let Ok(dir) = std::fs::read_dir(path) else { return Contents { failed: true, ..Default::default() } };
    for item in dir {
        let Ok(item) = item else {
            out.failed = true;
            continue;
        };
        let Ok(meta) = item.metadata() else {
            out.failed = true;
            continue;
        };
        // FILE_ATTRIBUTE_HIDDEN and FILE_ATTRIBUTE_SYSTEM.
        if meta.file_attributes() & 6 != 0 {
            continue;
        }
        if out.items.len() == 4096 {
            out.more = true;
            break;
        }
        let Some(path) = item.path().to_str().map(str::to_owned) else { continue };
        let name = item.file_name().to_string_lossy().into_owned();
        out.items.push(Entry { name, path, dir: meta.is_dir() });
    }
    out.items.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
    out
}

/// Only pin IDs survive a lookup. The full list of unrelated Explorer paths
/// never leaves the worker. Coalesce changes while Explorer is busy.
#[derive(Default)]
pub struct Explorers {
    windows: Vec<(isize, u32)>,
    pins: Vec<String>,
    owners: HashMap<isize, String>,
    serial: u64,
    busy: bool,
}

impl Explorers {
    pub fn tracks(&self, h: isize) -> bool {
        self.windows.iter().any(|w| w.0 == h)
    }
    pub fn pin(&self, h: isize) -> Option<&str> {
        self.owners.get(&h).map(String::as_str)
    }

    fn track(&mut self, list: &[wins::Win], pins: Vec<String>) -> bool {
        let mut windows = Vec::new();
        if !pins.is_empty() {
            windows.extend(list.iter().filter(|w| w.exe.rsplit('\\').next().is_some_and(|exe| exe.eq_ignore_ascii_case("explorer.exe"))).map(|w| (w.hwnd, w.pid)));
            windows.sort_unstable();
        }
        if self.windows == windows && self.pins == pins {
            return false;
        }
        self.owners.retain(|h, p| pins.contains(p) && self.windows.iter().any(|w| w.0 == *h && windows.contains(w)));
        self.windows = windows;
        self.pins = pins;
        true
    }

    fn apply(&mut self, mut found: Locations, list: &[wins::Win]) -> bool {
        // A minimised Explorer window can temporarily stop exposing its view.
        // Keep the last confirmed tab until the window becomes visible again.
        for w in list.iter().filter(|w| w.minimized) {
            if let Some(pin) = self.owners.get(&w.hwnd) {
                found.entry(w.hwnd).or_insert_with(|| Some(pin.clone()));
            }
        }
        let found = found.into_iter().filter_map(|(h, pin)| pin.map(|p| (h, p))).collect::<HashMap<_, _>>();
        if found == self.owners {
            return false;
        }
        self.owners = found;
        true
    }
}

impl App {
    pub fn track_explorers(&mut self, list: &[wins::Win]) {
        let pins = self.st.pins().iter().filter(|p| folders::folder(p) && !self.st.cfg.bar.hidden_apps.contains(p)).cloned().collect::<Vec<_>>();
        wins::FOLDER_PINS.store(!pins.is_empty(), std::sync::atomic::Ordering::Relaxed);
        if self.explorers.track(list, pins) {
            self.refresh_explorers();
        }
    }

    pub fn refresh_explorers(&mut self) {
        self.explorers.serial = self.explorers.serial.wrapping_add(1);
        if self.explorers.windows.is_empty() {
            self.cancel(Tick::Explorer);
            self.cancel(Tick::ExplorerRetry);
            return;
        }
        self.after(Tick::Explorer, 10);
        // A new tab can announce its caption before the shell publishes its view.
        self.later(Tick::ExplorerRetry, 360);
    }

    pub fn resolve_explorers(&mut self) {
        let x = &mut self.explorers;
        if x.busy || x.windows.is_empty() {
            return;
        }
        x.busy = true;
        let (serial, windows, pins) = (x.serial, x.windows.clone(), x.pins.clone());
        let link = self.link.clone();
        let job = std::thread::Builder::new().name("explorer-folders".into()).spawn(move || {
            link.send(Msg::Explorer(serial, smooth_platform::explorer::pinned(&windows, &pins)));
        });
        if job.is_err() {
            x.busy = false;
        }
    }

    pub fn explorer_ready(&mut self, serial: u64, found: Option<Locations>) {
        self.explorers.busy = false;
        if serial != self.explorers.serial {
            if !self.explorers.windows.is_empty() {
                self.after(Tick::Explorer, 0);
            }
            return;
        }
        if let Some(found) = found {
            if self.explorers.apply(found, &self.st.wins) {
                self.windows();
            }
        }
    }

    pub fn pin_files(&mut self, before: Option<String>, files: Vec<Shortcut>) {
        if self.waiting(crate::app::Tick::PinGap) {
            self.clear_pin_gap();
        }
        if files.is_empty() {
            self.say(tr("Could not pin these items"), "");
            return;
        }
        let st = &mut self.st;
        let apps: Vec<_> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let added: Vec<_> = files
            .into_iter()
            .map(|s| {
                let exe = if !s.program.is_empty() {
                    &s.program
                } else if s.file.to_ascii_lowercase().ends_with(".exe") {
                    &s.file
                } else {
                    return s.file;
                };
                match_app(&s.id, exe, &apps).map(|i| apps[i].0.to_owned()).or_else(|| st.order.iter().find(|p| p.eq_ignore_ascii_case(exe)).cloned()).unwrap_or(s.file)
            })
            .collect();
        let pins = st.pins().to_vec();
        let next = folders::insert(&mut st.order, &pins, &added, before.as_deref());
        let same = next == pins && st.cfg.bar.hidden_apps.iter().all(|p| !added.iter().any(|x| x.eq_ignore_ascii_case(p)));
        self.set(|cfg| {
            cfg.bar.pins = Some(next);
            cfg.bar.hidden_apps.retain(|p| !added.iter().any(|x| x.eq_ignore_ascii_case(p)));
        });
        // Reordering an existing pin across a running icon can leave the saved list identical.
        if same {
            self.windows();
        }
    }

    pub fn open_folder(&mut self, path: String, at: At) {
        if matches!(self.panel(),Some(What::Folder(p,_)) if *p==path) {
            self.close(true);
            return;
        }
        self.st.folder_request = self.st.folder_request.wrapping_add(1);
        let request = self.st.folder_request;
        self.st.folder = Contents::default();
        self.open(What::Folder(path.clone(), View::Pending(request)), Some(at.monitor), Some(at.from));
        let link = self.link.clone();
        util::thread("folder", move || link.send(Msg::Folder(request, read(&path))));
    }

    pub fn folder_ready(&mut self, request: u64, contents: Contents) {
        let Some(panel) = &self.shown.panel else { return };
        if !matches!(&panel.what, What::Folder(_,View::Pending(i)) if *i==request) {
            return;
        }
        let Some(ctx) = self.screen(panel.monitor).map(|s| s.ctx) else { return };
        let view = folders::view(contents.items.len(), ctx.w, ctx.h, panel.from, self.st.cfg.bar.folder_grid || contents.failed);
        self.st.folder = contents;
        if let Some(What::Folder(_, v)) = self.shown.panel.as_mut().map(|p| &mut p.what) {
            *v = view;
        }
        self.dirty |= topic::VIEW;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_live_pin_owns_a_minimized_explorer_window() {
        let pin = "D:\\work\\".to_string();
        let mut state = Explorers::default();
        let mut w = wins::Win { hwnd: 42, pid: 10, exe: "C:\\Windows\\Explorer.EXE".into(), minimized: false, title: "work".into(), aumid: String::new(), monitor: 1 };
        assert!(state.track(std::slice::from_ref(&w), vec![pin.clone()]));
        assert!(state.apply(HashMap::from([(42, Some(pin.clone()))]), std::slice::from_ref(&w)));
        w.minimized = true;
        assert!(!state.apply(HashMap::new(), std::slice::from_ref(&w)));
        assert_eq!(state.pin(42), Some(pin.as_str()));
        // Navigation to an unpinned directory completed just as the window minimized.
        assert!(state.apply(HashMap::from([(42, None)]), std::slice::from_ref(&w)));
        assert!(state.pin(42).is_none());
        w.minimized = false;
        state.apply(HashMap::from([(42, Some(pin.clone()))]), std::slice::from_ref(&w));
        assert!(state.apply(HashMap::new(), std::slice::from_ref(&w)));
        assert!(state.pin(42).is_none());
        state.apply(HashMap::from([(42, Some(pin.clone()))]), std::slice::from_ref(&w));
        w.pid = 12;
        assert!(state.track(std::slice::from_ref(&w), vec![pin.clone()]));
        assert!(state.pin(42).is_none());
        state.apply(HashMap::from([(42, Some(pin))]), std::slice::from_ref(&w));
        assert!(state.track(&[w], vec![]));
        assert!(state.pin(42).is_none());
    }

    #[test]
    fn listing_is_shallow_and_sorted_and_missing_is_not_empty() {
        let dir = std::env::temp_dir().join(format!("smooth-folder-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let child = dir.join("项目.v1");
        std::fs::create_dir(&child).unwrap();
        std::fs::write(child.join("inside.txt"), []).unwrap();
        std::fs::write(dir.join("A.txt"), []).unwrap();
        let result = read(dir.to_str().unwrap());
        assert_eq!(result.items.len(), 2);
        assert_eq!(result.items[0].name, "项目.v1");
        assert_eq!(result.items[1].name, "A.txt");
        assert!(!result.failed);
        std::fs::remove_file(child.join("inside.txt")).unwrap();
        std::fs::remove_dir(&child).unwrap();
        std::fs::remove_file(dir.join("A.txt")).unwrap();
        assert!(read(dir.to_str().unwrap()).items.is_empty());
        std::fs::remove_dir(&dir).unwrap();
        assert!(read(dir.to_str().unwrap()).failed);
    }
}
