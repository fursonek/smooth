//! Workspaces use Start's existing search, app identities and window change notifications.
use crate::app::{App, Tick};
use crate::state::{Act, Field, Hit, IconRef, State};
use crate::ui::g;
use smooth_core::edit::TextBox;
use smooth_core::i18n::{plural, tr};
use smooth_core::workspace::{query, Slot};
use smooth_platform::{apps, util, wins};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub enum Command {
    Name,
    Save(String),
    Open(Option<String>),
    Delete(String),
    Remember(bool),
}

fn count(n: usize) -> String {
    plural(n as u64, "window", "windows")
}

pub fn results(st: &State, q: &str, hits: &mut Vec<Hit>) {
    let Some(name) = query(q, tr("Workspace")) else { return };
    let spaces = &st.workspaces;
    let hit = |title: &str, sub: &str, icon, cmd, score| Hit { title: title.into(), sub: sub.into(), icon: IconRef::Glyph(icon), act: Act::Workspace(cmd), kind: tr("Workspace"), more: vec![], score };
    let mut exact = false;
    let key = name.to_lowercase();
    for (label, slots) in &spaces.named {
        let lower = label.to_lowercase();
        if !lower.starts_with(&key) {
            continue;
        }
        exact |= lower == key;
        let mut h = hit(label, &count(slots.len()), g::WINDOW, Command::Open(Some(label.clone())), if lower == key { 990 } else { 950 });
        h.more.push((g::EDIT, tr("Update workspace"), Act::Workspace(Command::Save(label.clone()))));
        h.more.push((g::DELETE, tr("Delete"), Act::Workspace(Command::Delete(label.clone()))));
        hits.push(h);
    }
    if name.is_empty() {
        let mut create = hit(tr("Save workspace"), tr("Open apps"), g::ADD, Command::Name, 960);
        let on = spaces.session.is_some();
        create.more.push((g::CLOCK, if on { tr("Forget last session") } else { tr("Remember last session") }, Act::Workspace(Command::Remember(!on))));
        hits.push(create);
        if !spaces.previous.is_empty() {
            let mut last = hit(tr("Last session"), &count(spaces.previous.len()), g::CLOCK, Command::Open(None), 990);
            last.more.push((g::DELETE, tr("Forget last session"), Act::Workspace(Command::Remember(false))));
            hits.push(last);
        }
    } else if !exact && name.chars().count() <= 48 {
        hits.push(hit(name, tr("Save workspace"), g::ADD, Command::Save(name.into()), 970));
    }
}

/// One launch at most per missing app. The window list tells us when it appears.
pub struct Restore {
    pending: Vec<Slot>,
    started: bool,
    until: Instant,
    placed: usize,
    failed: usize,
}

impl App {
    fn capture(&self) -> Vec<Slot> {
        let screens = util::monitors();
        let mut slots = vec![];
        for win in &self.st.wins {
            if win.minimized {
                continue;
            }
            let Some(id) = self.st.owner.get(&win.hwnd) else { continue };
            if slots.iter().any(|s: &Slot| &s.app == id) || self.st.app(id).is_none() {
                continue;
            }
            if let Some(slot) = screens.iter().find(|m| m.id == win.monitor).and_then(|m| wins::snapshot(win, id, m)) {
                slots.push(slot);
            }
        }
        slots.sort_by(|a, b| a.app.cmp(&b.app));
        slots
    }

    fn save_workspaces(&mut self) {
        self.unsaved.workspaces = true;
        self.after(Tick::Save, 400);
    }

    pub fn remember_windows(&mut self) {
        if self.st.workspaces.session.is_some() && self.restoring.is_none() {
            let slots = self.capture();
            if self.st.workspaces.remember(slots) {
                self.save_workspaces();
            }
        }
    }

    pub fn workspace(&mut self, cmd: Command) {
        if !matches!(cmd, Command::Name) {
            self.close(true);
        }
        match cmd {
            Command::Name => {
                let next = (1..).find(|n| !self.st.workspaces.named.contains_key(&n.to_string())).unwrap();
                let prefix = format!("{} ", tr("Workspace"));
                let mut field = TextBox::new(&format!("{prefix}{next}"));
                field.anchor = prefix.chars().count();
                self.st.drafts.insert(Field::Search, field);
                self.set_field(Some(Field::Search));
                self.edited(Field::Search);
                return;
            }
            Command::Open(name) => {
                if self.restoring.is_some() {
                    return;
                }
                let spaces = &self.st.workspaces;
                let pending = match name {
                    Some(n) => spaces.named.get(&n).cloned().unwrap_or_default(),
                    None => spaces.previous.clone(),
                };
                self.restoring = Some(Restore { pending, started: false, until: Instant::now() + Duration::from_secs(12), placed: 0, failed: 0 });
                self.place_windows();
                return;
            }
            Command::Save(name) => {
                let slots = self.capture();
                if slots.is_empty() {
                    self.say(tr("Workspace"), tr("No visible apps"));
                    return;
                }
                self.say(&name, &count(slots.len()));
                self.st.workspaces.named.insert(name, slots);
            }
            Command::Delete(name) => {
                self.st.workspaces.named.remove(&name);
            }
            Command::Remember(on) => {
                self.st.workspaces.session = on.then(|| self.capture());
                self.st.workspaces.previous.clear();
                self.say(tr("Last session"), if on { tr("On") } else { tr("Off") });
            }
        }
        self.save_workspaces();
    }

    pub fn place_windows(&mut self) {
        let Some(job) = &mut self.restoring else { return };
        // Start may still be loading when a layout is chosen just after sign-in.
        let st = &self.st;
        if !job.started && !st.apps.is_empty() && Instant::now() < job.until {
            let (launch, missing) = smooth_core::workspace::plan(&mut job.pending, |id| st.app(id).is_some(), |id| st.owner.values().any(|a| a == id));
            job.started = true;
            job.failed = missing;
            if !launch.is_empty() {
                util::thread("workspace", move || {
                    for id in launch {
                        apps::launch(&id, false);
                    }
                });
            }
        }
        let screens = util::monitors();
        job.pending.retain(|slot| {
            if !job.started {
                return true;
            }
            let Some(w) = st.wins.iter().filter(|w| st.owner.get(&w.hwnd) == Some(&slot.app)).min_by_key(|w| w.minimized) else { return true };
            if wins::restore(w, slot, &screens) {
                job.placed += 1;
            } else {
                job.failed += 1;
            }
            false
        });
        if job.pending.is_empty() || Instant::now() >= job.until {
            let msg = if job.failed + job.pending.len() > 0 { tr("Some apps could not be restored") } else { tr("Workspace") };
            let body = count(job.placed);
            self.restoring = None;
            self.cancel(Tick::PlaceWindows);
            self.say(msg, &body);
            if self.st.workspaces.session.is_some() {
                self.later(Tick::RememberWindows, 3000);
            }
        } else {
            let until = job.until;
            self.at(Tick::PlaceWindows, until);
        }
    }
}
