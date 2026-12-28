//! The worker reads the selected file or repository. Applying it and uploading
//! both require a second click, with the same settings the user reviewed.
use crate::app::{file, App};
use crate::jobs::Msg;
use crate::state::{Page, What};
use crate::views::topic;
use smooth_core::cloud::{self, Remote};
use smooth_core::transfer::{export_to, read_config, Prepared, Result, Snapshot, BACKUP, LOCAL_CHANGE};
use smooth_core::{config::Config, i18n::tr, store};
use smooth_platform::{github, util};

const MARKER: &str = "config-sync.json";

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
    Staged(Prepared, Box<Config>),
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
    last: Option<String>,
}
impl Manager {
    pub fn example(cfg: &Config, upload: bool, changed: bool) -> Self {
        let remote = Remote::example();
        let pending = upload.then(|| Review { action: Upload, before: Box::new(cfg.clone()), after: None });
        let last = if changed { None } else { remote.revision.clone() };
        Self { remote: Some(remote), backup: true, pending, last, ..Default::default() }
    }
    pub fn init(&mut self) {
        self.backup = file(BACKUP).is_file();
        self.last = std::fs::read(file(MARKER)).ok().and_then(|v| serde_json::from_slice(&v).ok());
    }
    pub fn can_upload(&self) -> bool {
        self.remote.as_ref().is_some_and(|r| r.revision.is_none() || r.revision == self.last)
    }
    fn remember(&mut self) {
        if let Some(sha) = self.remote.as_ref().and_then(|r| r.revision.clone()) {
            // A missing marker requires another download before overwriting a file.
            let _ = store::save(&file(MARKER), &sha);
            self.last = Some(sha);
        }
    }
}

fn work(action: Action, cfg: &Config, remote: Option<&Remote>) -> Result<Outcome> {
    match action {
        Connect => cloud::connect(&mut github::session(None)?).map(Outcome::Connected),
        Upload | Download => {
            let previous = remote.ok_or(cloud::LOGIN)?;
            let mut api = github::session(Some(previous))?;
            if action == Upload {
                return cloud::push(&mut api, previous, &Snapshot::of(cfg)?).map(Outcome::Uploaded);
            }
            let (r, s) = cloud::download(&mut api, previous)?;
            Ok(Outcome::Loaded(Box::new(s.apply(cfg)?), Some(r)))
        }
        Restore => Ok(Outcome::Loaded(Box::new(read_config(&file(BACKUP))?.apply(cfg)?), None)),
        Export | Import => {
            let Some(path) = crate::pick::settings_file(action == Export).map_err(|_| "Could not open the file dialog.")? else { return Ok(Outcome::Cancelled) };
            if action == Export {
                export_to(cfg, &path, &util::data_dir())?;
                Ok(Outcome::Exported)
            } else {
                Ok(Outcome::Loaded(Box::new(read_config(&path)?.apply(cfg)?), None))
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
            Cancel => mgr.pending = None,
            Confirm => {
                let Some(review) = mgr.pending.take() else { return };
                if *review.before != self.st.cfg {
                    mgr.error = true;
                    mgr.notice = LOCAL_CHANGE;
                    return;
                }
                if review.action != Upload || mgr.can_upload() {
                    self.launch_transfer(review.action, review.after);
                }
            }
            _ if mgr.pending.is_some() => {}
            Upload => {
                if mgr.can_upload() {
                    mgr.pending = Some(Review { action, before: Box::new(self.st.cfg.clone()), after: None });
                }
            }
            _ => self.launch_transfer(action, None),
        }
    }
    fn launch_transfer(&mut self, action: Action, replacement: Option<Box<Config>>) {
        let cfg = Box::new(self.st.cfg.clone());
        let remote = self.st.manager.remote.clone();
        self.st.manager.busy = Some(action);
        let link = self.link.clone();
        if util::try_thread("settings transfer", move || {
            let result = match replacement {
                Some(next) => Prepared::stage(&util::data_dir(), &cfg, &next).map(|stage| Outcome::Staged(stage, next)),
                None => work(action, &cfg, remote.as_ref()),
            };
            link.send(Msg::SettingsTransfer(cfg, result));
        })
        .is_err()
        {
            self.st.manager.busy = None;
            self.st.manager.error = true;
            self.st.manager.notice = "Try again";
        }
    }
    fn finish_transfer(&mut self, action: Action, original: Box<Config>, answer: Outcome) -> Result<&'static str> {
        let mgr = &mut self.st.manager;
        Ok(match answer {
            Outcome::Cancelled => "",
            Outcome::Connected(remote) => {
                mgr.remote = Some(remote);
                ""
            }
            Outcome::Exported => "Settings exported.",
            Outcome::Uploaded(remote) => {
                mgr.remote = Some(remote);
                mgr.remember();
                if *original == self.st.cfg {
                    "Settings uploaded."
                } else {
                    "Uploaded. Newer local changes are not synced."
                }
            }
            Outcome::Loaded(next, source) => {
                if let Some(remote) = source {
                    mgr.remote = Some(remote);
                }
                if *original != self.st.cfg {
                    return Err(LOCAL_CHANGE);
                }
                if *next == self.st.cfg {
                    if action == Download {
                        mgr.remember();
                    }
                    "Settings are already identical."
                } else {
                    mgr.pending = Some(Review { action, before: original, after: Some(next) });
                    "Review the change in Settings."
                }
            }
            Outcome::Staged(prepared, next) => {
                if *original != self.st.cfg {
                    return Err(LOCAL_CHANGE);
                }
                prepared.commit()?;
                self.set(|c| *c = *next);
                self.unsaved.config = false;
                self.st.manager.backup = true;
                if action == Download {
                    self.st.manager.remember();
                }
                "Settings applied. Previous settings backed up."
            }
        })
    }
    pub fn transfer_done(&mut self, original: Box<Config>, answer: Result<Outcome>) {
        let Some(action) = self.st.manager.busy.take() else { return };
        if self.panel() == Some(&What::Settings(Page::Manage)) {
            self.show_focus(None);
        }
        let result = answer.and_then(|answer| self.finish_transfer(action, original, answer));
        let mgr = &mut self.st.manager;
        mgr.error = result.is_err();
        if mgr.error && matches!(action, Connect | Upload | Download) {
            mgr.remote = None;
        }
        let message = match result {
            Ok(s) | Err(s) => s,
        };
        mgr.notice = message;
        self.dirty |= topic::VIEW;
        if self.panel().is_none() && matches!(action, Import | Export) {
            self.open(What::Settings(Page::Manage), None, None);
        } else if self.panel() != Some(&What::Settings(Page::Manage)) && !message.is_empty() {
            self.say(tr("Backups"), tr(message));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_computers_and_unseen_revisions_require_a_download() {
        let mut mgr = Manager::default();
        assert!(!mgr.can_upload());
        mgr.remote = Some(Remote::example());
        assert!(!mgr.can_upload());
        mgr.last = Some("old".into());
        assert!(!mgr.can_upload());
        mgr.last = mgr.remote.as_ref().unwrap().revision.clone();
        assert!(mgr.can_upload());
        mgr.remote.as_mut().unwrap().revision = None;
        assert!(mgr.can_upload());
    }
}
