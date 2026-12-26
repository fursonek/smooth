//! Workspace placement, app folders, and downloads.
use crate::{
    app::{App, Tick},
    jobs::{Link, Msg},
    state::*,
    views::topic,
};
use smooth_core::config::Placement;
use smooth_platform::{apps, util, web, wins};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};
#[derive(Clone, Debug)]
pub enum Action {
    Desktops,
    Assign(String, usize),
    Snap(isize, usize),
    Capture(usize),
    Restore(usize),
    Remove(usize),
    Download,
    Cancel,
    Refresh,
}
#[derive(Default)]
pub struct Tools {
    preview: String,
    image: Option<std::rc::Rc<smooth_compose::Bitmap>>,
    generation: u64,
    pub locked: bool,
    pending: Vec<Placement>,
    placed: Vec<isize>,
    tries: u8,
    pub cancel: Option<Arc<AtomicBool>>,
    pub status: String,
    pub recent: Vec<(String, String, String)>,
    pub dir: Option<String>,
}
pub enum Event {
    Preview(u64, String, Option<smooth_platform::image::Pixels>),
    Recent(Option<String>, Vec<(String, String, String)>),
    Progress(u64),
    Done(Result<String, String>),
}

impl App {
    pub fn tool(&mut self, act: Action) {
        use Action::*;
        match act {
            Desktops => {
                self.close(false);
                smooth_platform::keys::task_view();
            }
            Assign(id, i) => {
                self.set(|c| {
                    let group = &mut c.bar.folders[i];
                    if group.contains(&id) {
                        group.retain(|x| x != &id);
                    } else if group.len() < 10 {
                        group.push(id);
                    }
                });
            }
            Snap(h, zone) => {
                if self.st.wins.iter().any(|w| w.hwnd == h) && wins::snap(h, zone, self.st.cfg.bar.split, self.st.cfg.bar.gap) {
                    self.close(false);
                    wins::activate(h);
                } else {
                    self.say("Could not move window", "Try a different window");
                }
            }
            Capture(i) => {
                self.windows();
                let profile: Vec<_> = self
                    .st
                    .wins
                    .iter()
                    .filter_map(|w| {
                        let id = self.st.owner.get(&w.hwnd)?.clone();
                        if id.is_empty() {
                            return None;
                        }
                        let (bounds, maximized) = wins::snapshot(w.hwnd)?;
                        Some(Placement { id, bounds, maximized })
                    })
                    .collect();
                if profile.is_empty() {
                    self.say("No windows to save", "Open an app first");
                    return;
                }
                self.set(|c| c.bar.profiles[i] = profile);
            }
            Remove(i) => self.set(|c| c.bar.profiles[i].clear()),
            Restore(i) => {
                self.close(false);
                self.windows();
                self.st.tools.pending = self.st.cfg.bar.profiles[i].clone();
                self.st.tools.placed.clear();
                self.st.tools.tries = 24;
                let mut launch = vec![];
                for p in &self.st.tools.pending {
                    if self.st.owner.values().any(|id| *id == p.id) || launch.contains(&p.id) {
                        continue;
                    }
                    if self.st.app(&p.id).is_some() || (Path::new(&p.id).is_absolute() && p.id.to_lowercase().ends_with(".exe") && Path::new(&p.id).is_file()) {
                        launch.push(p.id.clone());
                    }
                }
                if !launch.is_empty() {
                    util::thread("workspace", move || {
                        for id in launch {
                            apps::launch(&id, false);
                        }
                    });
                }
                self.place_workspace();
            }
            Refresh => self.refresh_downloads(),
            Cancel => {
                if let Some(flag) = &self.st.tools.cancel {
                    flag.store(true, Ordering::Relaxed);
                    self.st.tools.status = "Cancelling…".into();
                }
            }
            Download => {
                if self.st.tools.cancel.is_some() {
                    return;
                }
                let url = self.st.draft(Field::Download).trim().to_string();
                if !url.starts_with("https://") || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
                    self.st.tools.status = "Enter a full https:// address".into();
                } else {
                    let cancel = Arc::new(AtomicBool::new(false));
                    self.st.tools.cancel = Some(cancel.clone());
                    self.st.tools.status = "Connecting…".into();
                    let link = self.link.clone();
                    util::thread("download", move || {
                        let result = download(&url, &cancel, &link);
                        link.send(Msg::Transfer(Event::Done(result)));
                    });
                }
            }
        }
        self.dirty |= topic::ALL;
    }
    pub fn place_workspace(&mut self) {
        self.windows();
        let st = &mut self.st;
        let tools = &mut st.tools;
        tools.pending.retain(|p| {
            let Some(w) = st.wins.iter().find(|w| st.owner.get(&w.hwnd) == Some(&p.id) && !tools.placed.contains(&w.hwnd)) else { return true };
            if !wins::restore_rect(w.hwnd, p.bounds, p.maximized) {
                return true;
            }
            tools.placed.push(w.hwnd);
            false
        });
        tools.tries = tools.tries.saturating_sub(1);
        if !tools.pending.is_empty() && tools.tries > 0 {
            self.after(Tick::Workspace, 500);
        } else {
            let message = format!("{} placed · {} unavailable", tools.placed.len(), tools.pending.len());
            self.say("Workspace restored", &message);
        }
    }
    pub fn refresh_downloads(&self) {
        let link = self.link.clone();
        util::thread("downloads", move || {
            let dir = apps::downloads();
            let mut files = vec![];
            if let Some(entries) = dir.as_ref().and_then(|d| d.read_dir().ok()) {
                for f in entries.flatten() {
                    if !f.file_type().is_ok_and(|t| t.is_file()) {
                        continue;
                    }
                    let Ok(m) = f.metadata() else { continue };
                    let name = f.file_name().to_string_lossy().into_owned();
                    if name.eq_ignore_ascii_case("desktop.ini") {
                        continue;
                    }
                    files.push((m.modified().ok(), name, m.len(), f.path()));
                }
            }
            files.sort_by(|a, b| b.0.cmp(&a.0));
            let recent = files
                .into_iter()
                .take(12)
                .map(|(_, name, len, path)| {
                    let state = if [".crdownload", ".partial", ".part"].iter().any(|s| name.ends_with(s)) { "Partial · " } else { "" };
                    (name, format!("{state}{:.2} MB", len as f64 / 1048576.), path.to_string_lossy().into_owned())
                })
                .collect();
            link.send(Msg::Transfer(Event::Recent(dir.map(|p| p.to_string_lossy().into_owned()), recent)));
        });
    }
    pub fn transfer_event(&mut self, event: Event) {
        match event {
            Event::Preview(g, text, image) => {
                if g != self.st.tools.generation {
                    return;
                }
                self.st.tools.preview = text;
                self.st.tools.image = image.map(|p| smooth_compose::Bitmap::new(p.w, p.h, p.bgra));
            }
            Event::Recent(dir, files) => {
                self.st.tools.dir = dir;
                self.st.tools.recent = files;
            }
            Event::Progress(n) => self.st.tools.status = format!("{:.2} MB received", n as f64 / 1048576.),
            Event::Done(result) => {
                self.st.tools.cancel = None;
                let (title, status) = match result {
                    Ok(name) => ("Downloaded", name),
                    Err(e) => ("Download stopped", e),
                };
                self.st.tools.status = format!("{title} · {status}");
                self.say(title, &status);
                self.refresh_downloads();
            }
        }
        self.dirty |= topic::ALL;
    }
}
fn filename(url: &str) -> String {
    let leaf = url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("");
    let safe: String = leaf.chars().filter(|c| c.is_ascii_alphanumeric() || "._- ".contains(*c)).take(140).collect();
    let safe = safe.trim_matches([' ', '.']);
    if safe.is_empty() {
        "Smooth-download".into()
    } else {
        format!("Smooth-{safe}")
    }
}
fn download(url: &str, cancel: &AtomicBool, link: &Link) -> Result<String, String> {
    use std::fs;
    let dir = apps::downloads().ok_or("Downloads folder unavailable")?;
    let name = filename(url);
    let dest = dir.join(&name);
    let partial: PathBuf = dir.join(format!("{name}.part"));
    if dest.exists() {
        return Err("File already exists".into());
    }
    let mut file = fs::File::create_new(&partial).map_err(|e| e.to_string())?;
    let result = (|| {
        let mut last = Instant::now();
        let mut n = 0u64;
        let result = web::stream(url.split('#').next().unwrap_or(url), |bytes| {
            if cancel.load(Ordering::Relaxed) {
                return Err(windows::Win32::Foundation::E_ABORT.into());
            }
            file.write_all(bytes).map_err(|_| windows::Win32::Foundation::E_FAIL)?;
            n += bytes.len() as u64;
            if last.elapsed().as_millis() >= 250 {
                link.send(Msg::Transfer(Event::Progress(n)));
                last = Instant::now();
            }
            Ok(())
        });
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        result.map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        let mut zone = partial.as_os_str().to_owned();
        zone.push(":Zone.Identifier");
        fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n").map_err(|_| "Unable to mark internet origin")?;
        // Never replace another file, even if it appeared during the transfer.
        fs::hard_link(&partial, &dest).map_err(|e| e.to_string())?;
        Ok(name)
    })();
    let _ = fs::remove_file(partial);
    result
}
#[test]
fn safe_download_names() {
    assert_eq!(filename("https://example.org/../../CON?key=secret"), "Smooth-CON");
    assert_eq!(filename("https://example.org/"), "Smooth-download");
    assert_eq!(filename("https://example.org/a.zip#anchor"), "Smooth-a.zip");
}

impl App {
    pub fn preview_file(&mut self, path: String) {
        self.st.tools.generation += 1;
        let g = self.st.tools.generation;
        self.st.tools.preview = "Loading…".into();
        self.st.tools.image = None;
        let link = self.link.clone();
        util::thread("file-preview", move || {
            let (text, image) = preview(&path).unwrap_or_else(|e| (e.to_string(), None));
            link.send(Msg::Transfer(Event::Preview(g, text, image)));
        });
    }
}
fn preview(path: &str) -> std::io::Result<(String, Option<smooth_platform::image::Pixels>)> {
    use std::io::Read;
    let p = Path::new(path);
    let meta = p.symlink_metadata()?;
    if !meta.is_file() {
        return Ok(("Select a regular file to preview.".into(), None));
    }
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp") && meta.len() <= 32 * 1024 * 1024 {
        if let Ok(pixels) = smooth_platform::image::load(path, 1024) {
            return Ok((String::new(), Some(pixels)));
        }
    }
    if matches!(ext.as_str(), "txt" | "md" | "csv" | "json" | "rs" | "py" | "html" | "xml" | "log" | "toml" | "css" | "js" | "ts" | "ini" | "yaml" | "yml") {
        let mut b = vec![];
        std::fs::File::open(p)?.take(8192).read_to_end(&mut b)?;
        return Ok((String::from_utf8_lossy(&b).into_owned(), None));
    }
    Ok((format!("{} bytes\nNo inline preview for this format or size.", meta.len()), None))
}
pub fn draw(ui: &mut crate::ui::Ui, w: &What) {
    use crate::ui::{g, Kind};
    let mut a = ui.p.area().inset(22., 20.);
    let mut head = a.cut_top(38.);
    ui.icon_button(head.cut_right(32.), g::CLOSE, "Close", Act::Close);
    let c = ui.c;
    if let What::Preview(path) = w {
        let name = Path::new(path).file_name().unwrap_or_default().to_string_lossy();
        ui.text(&name, head, 17., 600, c.text);
        let mut foot = a.cut_bottom(40.);
        ui.button(foot.cut_right(150.), Some(g::FOLDER), "Show in folder", Kind::Normal, Act::Reveal(path.clone()));
        a = a.inset(0., 12.);
        if let Some(b) = &ui.st.tools.image {
            ui.p.image_fit(b, a, 1.);
        } else {
            ui.para(&ui.st.tools.preview, a, 14., c.text);
        }
    } else {
        ui.text("Quick notes", head, 19., 600, c.text);
        ui.text("Use # for a heading, - for a list, or > for a quote. Enter saves.", a.cut_top(30.), 12., 400, c.dim);
        let h = a.h / 3.;
        for i in 0..3 {
            let mut row = a.cut_top(h).inset(0., 4.);
            ui.p.fill(row, 16., c.card);
            row = row.inset(12., 10.);
            ui.field(row.cut_bottom(34.), Field::Note(i), "Write a note…", None, 13.);
            let text = ui.st.draft(Field::Note(i));
            let (label, size, color) = if let Some(t) = text.strip_prefix("# ") {
                (t.to_string(), 19., c.accent)
            } else if let Some(t) = text.strip_prefix("- ") {
                (format!("•  {t}"), 15., c.text)
            } else if let Some(t) = text.strip_prefix("> ") {
                (format!("“{t}”"), 15., c.dim)
            } else {
                (text.to_string(), 15., c.text)
            };
            ui.para(&label, row.inset(4., 2.), size, color);
        }
    }
}
