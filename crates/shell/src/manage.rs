//! Settings transfer. File pickers and GitHub work run off the desktop thread.
//! Only this thread applies a reviewed snapshot, after first saving a local rollback.
use crate::app::{file, App};
use crate::cloud::{self, Remote, Result};
use crate::jobs::Msg;
use crate::state::{Page, What};
use crate::views::topic;
use smooth_core::{config::Config, i18n::tr, store, transfer::MAX_SIZE};
use smooth_platform::util;
use std::io::{Read, Write};
use std::path::Path;

const BACKUP: &str = "config.previous.toml";
const MARKER: &str = "config-sync.json";
const WRITE: &str = "Could not save settings. Check the folder and free space.";
const INVALID: &str = "This is not a complete Smooth configuration.";
const LOCAL_CHANGE: &str = "Local settings changed. Start again to review the latest copy.";

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Export,
    Import,
    Restore,
    Connect,
    Upload,
    Download,
    Confirm,
    Cancel,
}
use Action::*;

pub enum Outcome {
    Cancelled,
    Exported,
    Connected(Remote),
    Uploaded(Remote),
    Loaded(Box<Config>, Option<Remote>),
}
pub struct Review {
    pub action: Action,
    before: Box<Config>,
    after: Option<Box<Config>>,
}
#[derive(Default)]
pub struct Manager {
    pub busy: Option<Action>,
    pub pending: Option<Review>,
    pub remote: Option<Remote>,
    pub backup: bool,
    pub notice: &'static str,
    pub error: bool,
    pub changed: bool,
}
impl Manager {
    pub fn init(&mut self) {
        self.backup = file(BACKUP).is_file();
    }
    pub fn can_upload(&self) -> bool {
        self.remote.as_ref().is_some_and(|r| !self.changed || r.revision.is_none())
    }
    fn remember(&mut self) {
        if let Some(r) = &self.remote {
            self.changed = false;
            if let Some(sha) = &r.revision {
                // No credentials, settings or account details are kept in the marker.
                let _ = store::save(&file(MARKER), sha);
            }
        }
    }
    fn connect(&mut self, remote: Remote) {
        let last: Option<String> = std::fs::read(file(MARKER)).ok().and_then(|v| serde_json::from_slice(&v).ok());
        self.changed = remote.revision.is_some() && last.is_some() && last != remote.revision;
        self.remote = Some(remote);
    }
}
fn read_config(path: &Path) -> Result<Box<Config>> {
    if !path.is_file() {
        return Err("Could not open the settings file.");
    }
    let mut bytes = Vec::new();
    let mut reader = std::fs::File::open(path).map_err(|_| "Could not open the settings file.")?.take(MAX_SIZE as u64 + 1);
    reader.read_to_end(&mut bytes).map_err(|_| INVALID)?;
    Config::from_snapshot(&bytes).map(Box::new).ok_or(INVALID)
}
fn export_to(cfg: &Config, path: &Path, home: &Path) -> Result<()> {
    let Some(folder) = path.parent() else { return Err(WRITE) };
    if !path.extension().is_some_and(|s| s.eq_ignore_ascii_case("toml")) {
        return Err("Choose a file ending in .toml.");
    }
    // Never let Save As bypass the review/backup path or overwrite a live data file.
    let dest = folder.canonicalize().map_err(|_| WRITE)?;
    let root = home.canonicalize().map_err(|_| WRITE)?;
    if dest == root || dest.to_string_lossy().eq_ignore_ascii_case(&root.to_string_lossy()) {
        return Err("Choose a folder outside Smooth data.");
    }
    let text = cfg.portable_text().ok_or(INVALID)?;
    let tmp = folder.join(format!(".smooth-{}-{}.tmp", std::process::id(), util::now()));
    let mut f = std::fs::File::create_new(&tmp).map_err(|_| WRITE)?;
    let written = f.write_all(text.as_bytes()).and_then(|_| f.sync_all());
    drop(f);
    if written.and_then(|_| std::fs::rename(&tmp, path)).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err(WRITE);
    }
    Ok(())
}
fn replace(home: &Path, now: &Config, next: &Config) -> Result<()> {
    use std::fs;
    let live = home.join("config.toml");
    let backup = home.join(BACKUP);
    let older = home.join("config.older.toml");
    let staged = home.join("config.incoming.toml");
    const BACKUP_ERROR: &str = "Backup failed. Local settings were not replaced.";
    // The rollback only needs portable values. Private feeds and icons never change on import.
    let rollback = now.portable_text().filter(|t| Config::from_snapshot(t.as_bytes()).as_ref() == Some(&now.portable())).ok_or(BACKUP_ERROR)?;
    next.save(&staged).map_err(|_| WRITE)?;
    let result = (|| {
        let current = fs::read_to_string(&live);
        match current {
            Ok(text) if Config::parse(text.trim_start_matches('\u{feff}')) == *now => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && *now == Config::default() => {}
            _ => return Err(LOCAL_CHANGE),
        }
        let existed = backup.try_exists().map_err(|_| BACKUP_ERROR)?;
        if existed {
            if !backup.is_file() {
                return Err(BACKUP_ERROR);
            }
            fs::rename(&backup, &older).map_err(|_| BACKUP_ERROR)?;
        }
        let result = store::write_atomic(&backup, rollback.as_bytes()).map_err(|_| BACKUP_ERROR).and_then(|()| fs::rename(&staged, &live).map_err(|_| WRITE));
        if result.is_err() {
            if existed {
                // If another process locks the path, the old backup is still in config.older.toml.
                fs::rename(&older, &backup).map_err(|_| BACKUP_ERROR)?;
            } else {
                let _ = fs::remove_file(&backup);
            }
        }
        result
    })();
    if result.is_err() {
        let _ = fs::remove_file(staged);
    }
    result
}
fn work(action: Action, cfg: &Config, target: Option<&Remote>) -> Result<Outcome> {
    match action {
        Connect => cloud::connect().map(Outcome::Connected),
        Upload => cloud::upload(target.ok_or("Connect to GitHub first.")?, cfg).map(Outcome::Uploaded),
        Download => {
            let (r, c) = cloud::download(target.ok_or("Connect to GitHub first.")?)?;
            Ok(Outcome::Loaded(Box::new(c), Some(r)))
        }
        Restore => Ok(Outcome::Loaded(read_config(&file(BACKUP))?, None)),
        Export | Import => {
            let Some(path) = crate::pick::settings_file(action == Export).map_err(|_| "Could not open the file dialog.")? else { return Ok(Outcome::Cancelled) };
            if action == Export {
                export_to(cfg, &path, &util::data_dir())?;
                Ok(Outcome::Exported)
            } else {
                Ok(Outcome::Loaded(read_config(&path)?, None))
            }
        }
        _ => Ok(Outcome::Cancelled),
    }
}

impl App {
    pub fn manage(&mut self, action: Action) {
        if self.st.manager.busy.is_some() || self.panel() != Some(&What::Settings(Page::Manage)) {
            return;
        }
        self.set_field(None);
        self.show_focus(None);
        let mgr = &mut self.st.manager;
        mgr.error = false;
        mgr.notice = "";
        self.dirty |= topic::VIEW;
        match action {
            Cancel => {
                mgr.pending = None;
            }
            Confirm => {
                let Some(review) = mgr.pending.take() else { return };
                if *review.before != self.st.cfg {
                    mgr.error = true;
                    mgr.notice = LOCAL_CHANGE;
                    return;
                }
                if review.action == Upload {
                    if mgr.can_upload() {
                        self.launch_transfer(Upload);
                    }
                } else if let Some(next) = review.after {
                    if let Err(message) = replace(&util::data_dir(), &self.st.cfg, &next) {
                        mgr.error = true;
                        mgr.notice = message;
                        return;
                    }
                    self.show_focus(None);
                    let reorder = self.st.cfg.bar.pins != next.bar.pins;
                    self.set(|c| *c = *next);
                    if reorder {
                        let pins = self.st.pins().to_vec();
                        smooth_core::tasks::pins_first(&mut self.st.order, &pins);
                        self.windows();
                    }
                    self.unsaved.config = false;
                    let mgr = &mut self.st.manager;
                    mgr.backup = true;
                    if review.action == Download {
                        mgr.remember();
                    }
                    mgr.notice = match review.action {
                        Restore => "Previous settings restored.",
                        Download => "GitHub settings applied. Previous settings backed up.",
                        _ => "Settings imported. Previous settings backed up.",
                    }
                }
            }
            _ if mgr.pending.is_some() => {}
            Upload => {
                if mgr.can_upload() {
                    mgr.pending = Some(Review { action, before: Box::new(self.st.cfg.clone()), after: None });
                }
            }
            _ => self.launch_transfer(action),
        }
    }
    fn launch_transfer(&mut self, action: Action) {
        let cfg = Box::new(self.st.cfg.clone());
        let remote = self.st.manager.remote.clone();
        self.st.manager.busy = Some(action);
        let link = self.link.clone();
        if util::try_thread("settings transfer", move || {
            let result = work(action, &cfg, remote.as_ref());
            link.send(Msg::SettingsTransfer(cfg, result));
        })
        .is_err()
        {
            self.st.manager.busy = None;
            self.st.manager.error = true;
            self.st.manager.notice = "Try again";
        }
    }
    pub fn transfer_done(&mut self, original: Box<Config>, answer: Result<Outcome>) {
        let Some(action) = self.st.manager.busy.take() else { return };
        if self.panel() == Some(&What::Settings(Page::Manage)) {
            self.show_focus(None);
        }
        let mgr = &mut self.st.manager;
        mgr.error = false;
        mgr.notice = match answer {
            Err(message) => {
                if matches!(action, Connect | Upload | Download) {
                    mgr.remote = None;
                    mgr.changed = false;
                }
                mgr.error = true;
                message
            }
            Ok(Outcome::Cancelled) => "",
            Ok(Outcome::Connected(remote)) => {
                mgr.connect(remote);
                if mgr.changed {
                    "GitHub has changed since the last sync. Download first."
                } else {
                    "GitHub account verified."
                }
            }
            Ok(Outcome::Exported) => "Settings exported.",
            Ok(Outcome::Uploaded(remote)) => {
                mgr.remote = Some(remote);
                mgr.remember();
                if *original == self.st.cfg {
                    "Settings saved to your private repository."
                } else {
                    "Uploaded. Newer local changes are not synced."
                }
            }
            Ok(Outcome::Loaded(mut next, source)) => {
                if let Some(remote) = source {
                    mgr.connect(remote);
                }
                next.keep_local(&self.st.cfg);
                if *original != self.st.cfg {
                    mgr.error = true;
                    LOCAL_CHANGE
                } else if *next == self.st.cfg {
                    if action == Download {
                        mgr.remember();
                    }
                    "Settings are already identical."
                } else {
                    mgr.pending = Some(Review { action, before: original, after: Some(next) });
                    "Review the change in Settings."
                }
            }
        };
        self.dirty |= topic::VIEW;
        let message = mgr.notice;
        if self.panel().is_none() && matches!(action, Import | Export) {
            self.open(What::Settings(Page::Manage), None, None);
        } else if self.panel() != Some(&What::Settings(Page::Manage)) && !message.is_empty() {
            self.say(tr("Configuration"), tr(message));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;
    struct Temp(std::path::PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("smooth-settings-{name}-{}-{}", std::process::id(), util::now()));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn import_and_restore_can_be_undone() {
        let tmp = Temp::new("undo");
        let home = &tmp.0;
        let before = Config::default();
        before.save(&home.join("config.toml")).unwrap();
        let mut next = before.clone();
        next.bar.icon_size = 30.;
        replace(home, &before, &next).unwrap();
        assert_eq!(*read_config(&home.join(BACKUP)).unwrap(), before);
        replace(home, &next, &before).unwrap();
        assert_eq!(*read_config(&home.join(BACKUP)).unwrap(), next);
        assert_eq!(*read_config(&home.join("config.toml")).unwrap(), before);
    }
    #[test]
    fn failed_live_write_keeps_the_existing_backup() {
        let tmp = Temp::new("lock");
        let home = &tmp.0;
        let current = Config::default();
        let mut old = current.clone();
        old.bar.icon_size = 21.;
        old.save(&home.join(BACKUP)).unwrap();
        current.save(&home.join("config.toml")).unwrap();
        let guard = fs::OpenOptions::new().read(true).share_mode(1).open(home.join("config.toml")).unwrap();
        assert_eq!(replace(home, &current, &old), Err(WRITE));
        drop(guard);
        assert_eq!(*read_config(&home.join(BACKUP)).unwrap(), old);
        assert_eq!(*read_config(&home.join("config.toml")).unwrap(), current);
    }
    #[test]
    fn external_edit_blocks_replacement() {
        let tmp = Temp::new("changed");
        let home = &tmp.0;
        let current = Config::default();
        let mut newer = current.clone();
        newer.bar.icon_size = 32.;
        newer.save(&home.join("config.toml")).unwrap();
        assert_eq!(replace(home, &current, &current), Err(LOCAL_CHANGE));
        assert_eq!(*read_config(&home.join("config.toml")).unwrap(), newer);
        assert!(!home.join(BACKUP).exists());
    }
    #[test]
    fn export_never_clobbers_live_preferences_or_adjacent_files() {
        let tmp = Temp::new("export");
        let home = tmp.0.join("data");
        fs::create_dir(&home).unwrap();
        let current = Config::default();
        assert!(export_to(&current, &home.join("config.toml"), &home).is_err());
        assert!(export_to(&current, &tmp.0.join("not-settings.exe"), &home).is_err());
        fs::write(tmp.0.join("my.tmp"), b"keep").unwrap();
        export_to(&current, &tmp.0.join("my.toml"), &home).unwrap();
        assert_eq!(fs::read(tmp.0.join("my.tmp")).unwrap(), b"keep");
        assert_eq!(*read_config(&tmp.0.join("my.toml")).unwrap(), current);
    }
}
