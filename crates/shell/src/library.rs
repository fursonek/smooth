use crate::{app::App, state::Field, views::topic};
use smooth_core::{config::*, packs::Pack};
use std::path::PathBuf;

pub const THEMES: [(&str, Finish, Theme, &str, u32); 9] = [
    ("Classic", Finish::Classic, Theme::Auto, "", 0x212435),
    ("AMOLED", Finish::Midnight, Theme::Dark, "#85caff", 0x000000),
    ("Nord", Finish::Nord, Theme::Dark, "#88c0d0", 0x2e3440),
    ("Mocha", Finish::Mocha, Theme::Dark, "#cba6f7", 0x1e1e2e),
    ("Pastel", Finish::Pastel, Theme::Light, "#c0588c", 0xffedf6),
    ("Neon", Finish::Neon, Theme::Dark, "#19f7df", 0x170d30),
    ("Lagoon", Finish::Lagoon, Theme::Dark, "#52e3be", 0x052c34),
    ("Ember", Finish::Ember, Theme::Dark, "#ff956d", 0x301a1d),
    ("Linen", Finish::Linen, Theme::Light, "#99520a", 0xfff4dc),
];
pub const LAYOUTS: [(&str, &str, &[Island]); 4] = {
    use Island::*;
    [
        ("Essential", "Clock, pill and apps", &[Status, Pill, Apps]),
        ("Focus", "Screen time and quick notes", &[ScreenTime, Status, Pill, Apps, Notes]),
        ("Monitor", "CPU, memory, storage and network", &[Cpu, Memory, Status, Pill, Apps, Disk, Network]),
        ("Travel", "Power, quick notes and network", &[Power, Status, Pill, Apps, Notes, Network]),
    ]
};
#[derive(Default)]
pub struct Library {
    pub items: Vec<Pack>,
    pub feedback: String,
    pub previous: Option<Pack>,
}
#[derive(Clone)]
pub enum Action {
    Theme(usize),
    Layout(usize),
    Save(bool, bool),
    Apply(usize),
    Undo,
    Folder,
    Refresh,
}
pub fn dir() -> PathBuf {
    crate::app::file("Packs")
}
const STARTERS: [(&str, &[u8]); 3] = [
    ("Reef.smooth.json", include_bytes!("../packs/Reef.smooth.json")),
    ("Paper.smooth.json", include_bytes!("../packs/Paper.smooth.json")),
    ("Afterglow.smooth.json", include_bytes!("../packs/Afterglow.smooth.json")),
];

fn seed(folder: &std::path::Path) {
    use std::io::Write;
    if std::fs::create_dir(folder).is_ok() {
        for (name, bytes) in STARTERS {
            if let Ok(mut f) = std::fs::File::create_new(folder.join(name)) {
                let _ = f.write_all(bytes);
            }
        }
    }
}
#[test]
fn starter_packs_roundtrip() {
    let folder = std::env::temp_dir().join(format!("smooth-packs-{}", std::process::id()));
    assert!(!folder.exists());
    seed(&folder);
    for (name, _) in STARTERS {
        let path = folder.join(name);
        let p = Pack::read(&path).unwrap();
        p.export(&folder).unwrap();
        assert!(p.export(&folder).is_err());
        let saved = folder.join(format!("Smooth-{name}"));
        assert_eq!(p, Pack::read(&saved).unwrap());
        std::fs::remove_file(saved).unwrap();
        std::fs::remove_file(path).unwrap();
    }
    seed(&folder);
    std::fs::remove_dir(folder).unwrap();
}

impl Library {
    pub fn scan(&mut self) {
        seed(&dir());
        self.items.clear();
        let mut invalid = 0;
        if let Ok(entries) = dir().read_dir() {
            for e in entries.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".smooth.json") && e.file_type().is_ok_and(|t| t.is_file())).take(64) {
                match Pack::read(&e.path()) {
                    Ok(p) => self.items.push(p),
                    Err(_) => invalid += 1,
                }
            }
        }
        self.items.sort_by_key(|p| p.name.to_lowercase());
        self.feedback = format!("{} available · {} skipped", self.items.len(), invalid);
    }
}
impl App {
    pub fn library_action(&mut self, a: Action) {
        let mut next = self.st.cfg.clone();
        let lib = &mut self.st.library;
        match a {
            Action::Theme(i) => {
                let (_, finish, theme, accent, _) = THEMES[i];
                next.look.finish = finish;
                next.look.theme = theme;
                next.look.accent = accent.into();
            }
            Action::Layout(i) => next.bar.order = LAYOUTS[i].2.to_vec(),
            Action::Undo => {
                if let Some(old) = lib.previous.take() {
                    old.apply(&mut next);
                }
            }
            Action::Apply(i) => {
                if let Some(p) = lib.items.get(i) {
                    p.apply(&mut next);
                }
            }
            Action::Refresh => lib.scan(),
            Action::Folder => {
                if std::fs::create_dir_all(dir()).is_ok() {
                    smooth_platform::util::open(&dir().to_string_lossy());
                } else {
                    lib.feedback = "Could not open the Packs folder".into();
                }
            }
            Action::Save(style, widgets) => {
                let name = self.st.draft(Field::PackName).trim().to_string();
                let p = Pack::capture(&next, &name, style, widgets);
                let lib = &mut self.st.library;
                if name.is_empty() || name.chars().count() > 36 {
                    lib.feedback = "Enter a name with 1–36 characters".into();
                } else if lib.items.len() >= 64 {
                    lib.feedback = "Move a pack out of the folder first".into();
                } else {
                    match p.export(&dir()) {
                        Ok(()) => {
                            lib.scan();
                            lib.feedback = format!("Saved {name} in Packs");
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => lib.feedback = "That name already exists. Choose another.".into(),
                        Err(e) => lib.feedback = e.to_string(),
                    }
                }
            }
        }
        if next != self.st.cfg {
            self.st.library.previous = Some(Pack::capture(&self.st.cfg, "Previous", true, true));
            self.set(|cfg| *cfg = next);
            self.st.drafts.insert(Field::Accent, smooth_core::edit::TextBox::new(&self.st.cfg.look.accent));
        }
        self.dirty |= topic::VIEW;
    }
}
