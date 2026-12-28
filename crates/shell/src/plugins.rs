//! Plugins: which there are, which of them run, and what they say.
use crate::app::{file, App};
use crate::jobs::Msg;
use crate::state::Field;
use crate::views::topic;
use smooth_core::config::{Config, Island};
use smooth_core::i18n::tr;
use smooth_core::plugins::{self, Face, Id, Manifest};
use smooth_platform::plugins::{start, Event};
use std::path::PathBuf;

/// The island that is part of this program.
pub const CLAWD: &str = "claude";

pub fn dir() -> PathBuf {
    file("plugins")
}

/// The plugins in the folder, or what is wrong with them.
fn found() -> Vec<(Id, Result<Manifest, String>)> {
    let all = std::fs::read_dir(dir()).into_iter().flatten().flatten();
    let mut v: Vec<_> = all
        .filter_map(|f| {
            let id = Id::new(&f.file_name().to_string_lossy())?;
            Some((id, plugins::manifest(id, &std::fs::read_to_string(f.path().join("plugin.toml")).ok()?)))
        })
        .collect();
    // Clawd comes with this program. A folder of the same name with a `plugin.toml` in it takes his place.
    if let (Some(id), Ok(exe)) = (Id::new(CLAWD), std::env::current_exe()) {
        if !v.iter().any(|p| p.0 == id) && std::fs::create_dir_all(dir().join(CLAWD)).is_ok() {
            let about = tr("What Claude Code is doing, and its limits").into();
            v.push((id, Ok(Manifest { name: "Clawd".into(), about, command: vec![exe.to_string_lossy().into(), "--clawd".into()] })));
        }
    }
    v.sort_by_key(|p| p.0.name());
    v
}

/// Those that are switched on, whatever their order.
pub fn on(c: &Config) -> Vec<Id> {
    let mut v: Vec<_> = c.bar.order.iter().filter_map(|i| if let Island::Plugin(id) = i { Some(*id) } else { None }).collect();
    v.sort();
    v
}

impl App {
    /// Look what is there, start what is on the bar and end the rest.
    pub fn plugins(&mut self) {
        self.st.plugins = found();
        let wanted: Vec<_> = on(&self.st.cfg).into_iter().filter_map(|id| Some((id, self.st.plugin(id)?.command.clone()))).collect();
        self.running.retain(|id, _| wanted.iter().any(|w| w.0 == *id));
        self.st.faces.retain(|id, _| wanted.iter().any(|w| w.0 == *id));
        for (id, command) in wanted {
            // One that has ended stays that way until it is asked for again.
            if self.st.faces.contains_key(&id) {
                continue;
            }
            self.runs += 1;
            let (run, link) = (self.runs, self.link.clone());
            let face = match start(dir().join(id.name()), command, move |e| link.send(Msg::Plugin(id, run, e))) {
                Ok(p) => {
                    self.running.insert(id, (run, p));
                    Ok(Face::default())
                }
                Err(e) => Err(e.to_string()),
            };
            self.st.faces.insert(id, face);
        }
        self.dirty |= topic::PLUGINS | topic::VIEW;
    }
    pub fn plugin_said(&mut self, id: Id, run: u32, e: Event) {
        // The last words of a copy that was switched off already.
        if self.running.get(&id).is_none_or(|p| p.0 != run) {
            return;
        }
        let face = match e {
            Event::Line(l) => match plugins::face(&l) {
                Some(f) => Ok(f),
                None => return,
            },
            Event::End(why) => {
                self.running.remove(&id);
                Err(why)
            }
        };
        if self.st.faces.get(&id) != Some(&face) {
            // Words that were meant for one question must not answer the next.
            let asks = |f: Option<&Result<plugins::Face, String>>| f.and_then(|f| f.as_ref().ok()).map(|f| f.field.id.clone());
            if asks(self.st.faces.get(&id)) != asks(Some(&face)) {
                if self.st.field == Some(Field::Plugin(id)) {
                    self.set_field(None);
                }
                self.st.drafts.remove(&Field::Plugin(id));
            }
            self.st.faces.insert(id, face);
            self.dirty |= topic::PLUGINS;
        }
    }
    pub fn click_plugin(&self, id: Id, what: &str) {
        if let Some(p) = self.running.get(&id) {
            p.1.send(plugins::click(what));
        }
    }
    pub fn write_plugin(&self, id: Id, to: &str, text: &str) {
        if let Some(p) = self.running.get(&id) {
            p.1.send(plugins::written(to, text));
        }
    }
    pub fn restart_plugin(&mut self, id: Id) {
        self.running.remove(&id);
        self.st.faces.remove(&id);
        self.plugins();
    }
}
