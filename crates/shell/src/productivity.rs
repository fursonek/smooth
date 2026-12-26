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
    DeleteNote(usize),
    UndoNote(usize),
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
    pub deleted: [Option<String>; 3],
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
            DeleteNote(i) | UndoNote(i) => {
                let undo = matches!(act, UndoNote(_));
                if change_note(&mut self.st, i, undo, &crate::app::file("quick-notes.json")).is_err() {
                    self.say("Could not save notes", "Nothing was changed");
                }
            }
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
            files.sort_by_key(|entry| std::cmp::Reverse(entry.0));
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
        draw_pad(ui, head, a);
    }
}

pub fn empty_note(st: &State) -> Option<Field> {
    (0..3).map(Field::Note).find(|&f| st.draft(f).trim().is_empty())
}

fn editor(st: &State) -> Option<Field> {
    st.field.filter(|f| matches!(f, Field::Note(_))).or_else(|| empty_note(st))
}

fn saved_notes(st: &State) -> impl Iterator<Item = Field> + '_ {
    let editing = editor(st);
    (0..3).map(Field::Note).filter(move |&f| Some(f) != editing && !st.draft(f).trim().is_empty())
}

// Commit to disk before updating the editor or consuming an undo slot.
fn change_note(st: &mut State, i: usize, undo: bool, path: &Path) -> std::io::Result<()> {
    let field = Field::Note(i);
    let mut notes: [String; 3] = std::array::from_fn(|n| st.draft(Field::Note(n)).to_owned());
    let replacement = if undo {
        if !notes[i].is_empty() {
            return Ok(());
        }
        let Some(text) = st.tools.deleted[i].clone() else { return Ok(()) };
        text
    } else {
        if notes[i].trim().is_empty() || st.field == Some(field) {
            return Ok(());
        }
        String::new()
    };
    let before = std::mem::replace(&mut notes[i], replacement);
    smooth_core::store::save(path, &notes)?;
    st.tools.deleted[i] = (!undo).then_some(before);
    st.drafts.insert(field, smooth_core::edit::TextBox::new(&notes[i]));
    if st.field.is_none() || st.field == Some(field) {
        st.field = empty_note(st);
    }
    Ok(())
}

fn undo_available(st: &State, i: usize) -> bool {
    st.tools.deleted[i].is_some() && st.draft(Field::Note(i)).is_empty()
}

const NOTE_ROW: f32 = 66.0;
pub fn pad_size(st: &State, ctx: crate::ui::Ctx) -> (f32, f32) {
    let height = 86.0 + if editor(st).is_some() { 92.0 } else { 0.0 } + NOTE_ROW * (saved_notes(st).count() + (0..3).filter(|&i| undo_available(st, i)).count()) as f32;
    (448f32.min(ctx.w - 24.), height.min(ctx.h - 90.))
}

fn draw_pad(ui: &mut crate::ui::Ui, mut head: smooth_core::Rect, mut a: smooth_core::Rect) {
    use crate::ui::{g, Kind, Role};
    let c = ui.c;
    let mark = head.cut_left(32.).center(30., 30.);
    ui.p.fill(mark, 9., c.accent.alpha(0.17));
    ui.p.icon(g::EDIT, mark, 16., c.accent);
    head.cut_left(10.);
    ui.text("Quick notes", head, 19., 600, c.text);
    let notes: Vec<_> = saved_notes(ui.st).collect();
    let count = notes.len();
    head.cut_right(8.);
    ui.center(&format!("{count} / 3"), head.cut_right(44.), 12., 500, c.dim);
    a.cut_top(8.);
    if let Some(f) = editor(ui.st) {
        let mut row = a.cut_top(52.);
        ui.p.fill(row, 15., c.well);
        let active = ui.st.field == Some(f);
        ui.p.stroke(row.inset(0.6, 0.6), 14.5, 1.2, if active { c.accent.alpha(0.72) } else { c.line });
        let save = row.cut_right(78.).inset(7., 8.);
        let empty = ui.st.draft(f).trim().is_empty();
        ui.button(save, None, "Save", if empty { Kind::Normal } else { Kind::Primary }, Act::Submit(f));
        let spot = ui.spot(row, "Write a note", 14., Act::Field(f));
        spot.role = Role::Field;
        spot.glow = None;
        ui.edit(row.inset(15., 0.), f, "Write a note…", 15.);
        let mut hint = a.cut_top(34.).inset(3., 0.);
        ui.text("# Heading     - List     > Quote", hint, 12., 400, c.dim);
        ui.center("Enter to save", hint.cut_right(78.), 12., 400, c.dim);
        a.cut_top(6.);
    }
    for i in 0..3 {
        let f = Field::Note(i);
        let undo = undo_available(ui.st, i);
        if !undo && !notes.contains(&f) {
            continue;
        }
        let mut row = a.cut_top(NOTE_ROW).inset(0., 4.);
        ui.p.fill(row, 14., c.well);
        if undo {
            let button = row.cut_right(88.).inset(9., 12.);
            ui.text("Note deleted", row.inset(16., 0.), 14., 400, c.dim);
            ui.button(button, None, "Undo", Kind::Normal, Act::Tool(Action::UndoNote(i)));
            continue;
        }
        let text = ui.st.draft(f).to_owned();
        row.cut_right(5.);
        let trash = row.cut_right(34.).center(32., 32.);
        ui.icon_button(trash, g::DELETE, "Delete note", Act::Tool(Action::DeleteNote(i))).tip = Some("Delete note".into());
        let copy = row.cut_right(34.).center(32., 32.);
        ui.icon_button(copy, g::COPY, "Copy note", Act::Copy(text.clone())).tip = Some("Copy note".into());
        let edit = ui.spot(row, &format!("Edit {text}"), 14., Act::Field(f));
        edit.tip = Some("Edit note".into());
        ui.p.icon(g::EDIT, row.cut_right(28.), 13., c.dim);
        let (label, size, color) = if let Some(t) = text.strip_prefix("# ") {
            (t.to_string(), 17., c.accent)
        } else if let Some(t) = text.strip_prefix("- ") {
            (format!("•  {t}"), 14., c.text)
        } else if let Some(t) = text.strip_prefix("> ") {
            (format!("“{t}”"), 14., c.dim)
        } else {
            (text, 14., c.text)
        };
        row.cut_left(16.);
        row.cut_right(5.);
        let h = ui.p.height(&label, size, 400, row.w).min(44.);
        ui.para(&label, row.center(row.w, h), size, color);
    }
}

#[test]
fn pad_only_shows_saved_notes_and_one_editor() {
    use smooth_core::edit::TextBox;
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = crate::ui::Ctx { apps: 10, monitor: 1, w: 1920., h: 1080. };
    st.field = empty_note(&st);
    assert_eq!(pad_size(&st, ctx).1, 178.0);
    for n in 0..3 {
        assert_eq!(editor(&st), Some(Field::Note(n)));
        st.drafts.insert(Field::Note(n), TextBox::new("Draft"));
        assert_eq!(saved_notes(&st).count(), n);
        st.field = empty_note(&st);
        assert_eq!(saved_notes(&st).count(), n + 1);
    }
    assert_eq!(editor(&st), None);
    st.field = Some(Field::Note(1));
    assert_eq!(saved_notes(&st).collect::<Vec<_>>(), vec![Field::Note(0), Field::Note(2)]);
    st.drafts.insert(Field::Note(1), TextBox::default());
    assert_eq!(empty_note(&st), Some(Field::Note(1)));
}

#[test]
fn delete_and_undo_notes_independently() {
    use smooth_core::{edit::TextBox, store};
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
    let mut st = State::new(Default::default(), look);
    let dir = std::env::temp_dir().join(format!("smooth-note-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("notes.json");
    for (i, text) in ["One", "Two", "Three"].iter().enumerate() {
        st.drafts.insert(Field::Note(i), TextBox::new(text));
    }
    std::fs::write(&path, b"blocked").unwrap();
    assert!(change_note(&mut st, 0, false, &path.join("unwritable")).is_err());
    assert_eq!(st.draft(Field::Note(0)), "One");
    change_note(&mut st, 0, false, &path).unwrap();
    change_note(&mut st, 2, false, &path).unwrap();
    assert!(undo_available(&st, 0) && undo_available(&st, 2));
    let read = || store::load::<[String; 3]>(&path);
    assert_eq!(read(), ["", "Two", ""]);
    change_note(&mut st, 0, true, &path).unwrap();
    assert_eq!(read(), ["One", "Two", ""]);
    assert_eq!(st.field, Some(Field::Note(2)));
    st.drafts.insert(Field::Note(2), TextBox::new("New draft"));
    change_note(&mut st, 2, true, &path).unwrap();
    assert_eq!(st.draft(Field::Note(2)), "New draft");
    assert!(!undo_available(&st, 2));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
