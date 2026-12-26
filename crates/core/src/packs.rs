//! Portable visual preferences. Never serialize the full configuration into a pack.
use crate::config::*;
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    path::Path,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
    pub finish: Finish,
    pub theme: Theme,
    pub accent: String,
    pub glass: Glass,
    pub tint: f32,
    pub blur: u8,
    pub shine: u8,
    pub visualizer: Visualizer,
    pub corners: u8,
    pub icon_size: f32,
    pub spacing: u8,
    pub zoom: u8,
    pub magnify: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Widgets {
    pub order: Vec<Island>,
    pub media: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    pub version: u8,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<Style>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widgets: Option<Widgets>,
}
impl Pack {
    pub fn capture(c: &Config, name: &str, style: bool, widgets: bool) -> Self {
        let (l, b, h) = (&c.look, &c.bar, &c.home);
        Self {
            version: 1,
            name: name.to_owned(),
            style: style.then(|| Style {
                finish: l.finish,
                theme: l.theme,
                accent: l.accent.clone(),
                glass: l.glass,
                tint: l.tint,
                blur: l.blur,
                shine: l.shine,
                visualizer: l.visualizer,
                corners: b.corners,
                icon_size: b.icon_size,
                spacing: b.slot,
                zoom: b.zoom,
                magnify: b.magnify,
            }),
            widgets: widgets.then(|| Widgets { order: b.order.clone(), media: h.media, timer: h.timer, stash: h.stash, todo: h.todo, notifications: h.notifications, calendar: h.calendar }),
        }
    }
    pub fn apply(&self, c: &mut Config) {
        let (l, b, h) = (&mut c.look, &mut c.bar, &mut c.home);
        if let Some(s) = &self.style {
            l.finish = s.finish;
            l.theme = s.theme;
            l.accent = s.accent.clone();
            l.glass = s.glass;
            l.tint = s.tint;
            l.blur = s.blur;
            l.shine = s.shine;
            l.visualizer = s.visualizer;
            b.corners = s.corners;
            b.icon_size = s.icon_size;
            b.slot = s.spacing;
            b.zoom = s.zoom;
            b.magnify = s.magnify;
        }
        if let Some(w) = &self.widgets {
            b.order = w.order.clone();
            h.media = w.media;
            h.timer = w.timer;
            h.stash = w.stash;
            h.todo = w.todo;
            h.notifications = w.notifications;
            h.calendar = w.calendar;
        }
        c.repair();
    }
    fn validate(&self) -> io::Result<()> {
        let mut cfg = Config::default();
        self.apply(&mut cfg);
        if self.version != 1
            || self.name.trim().is_empty()
            || self.name.chars().count() > 36
            || self.name.chars().any(char::is_control)
            || (self.style.is_none() && self.widgets.is_none())
            || *self != Self::capture(&cfg, &self.name, self.style.is_some(), self.widgets.is_some())
        {
            return Err(io::Error::other("Invalid pack or unsupported version"));
        }
        Ok(())
    }
    pub fn read(path: &Path) -> io::Result<Self> {
        let mut data = vec![];
        std::fs::File::open(path)?.take(32769).read_to_end(&mut data)?;
        if data.len() > 32768 {
            return Err(io::Error::other("Pack exceeds 32 KB"));
        }
        let p: Self = serde_json::from_slice(&data)?;
        p.validate()?;
        Ok(p)
    }
    pub fn export(&self, dir: &Path) -> io::Result<()> {
        self.validate()?;
        let name = self.name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect::<String>();
        std::fs::create_dir_all(dir)?;
        let mut f = std::fs::File::create_new(dir.join(format!("Smooth-{name}.smooth.json")))?;
        f.write_all(&serde_json::to_vec_pretty(self)?)?;
        f.sync_all()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_packs_never_include_private_data() {
        let mut c = Config::default();
        c.general.name = "PRIVATE".into();
        c.feeds.calendars.push("PRIVATE".into());
        c.bar.folders[0].push("PRIVATE".into());
        c.look.accent = "#123abc".into();
        c.bar.order.push(Island::Notes);
        let p = Pack::capture(&c, "test", true, true);
        p.validate().unwrap();
        let s = serde_json::to_string(&p).unwrap();
        assert!(!s.contains("PRIVATE"));
        let mut target = Config::default();
        target.general.name = "mine".into();
        target.feeds.clipboard = false;
        serde_json::from_str::<Pack>(&s).unwrap().apply(&mut target);
        assert_eq!(target.general.name, "mine");
        assert!(!target.feeds.clipboard);
        assert_eq!(p, Pack::capture(&target, "test", true, true));
    }
    #[test]
    fn refuse_unknown_and_unsafe_fields() {
        let mut p = Pack::capture(&Config::default(), "demo", true, true);
        p.style.as_mut().unwrap().accent = "not a colour".into();
        assert!(p.validate().is_err());
        let mut v = serde_json::to_value(p).unwrap();
        v["command"] = "ignored".into();
        assert!(serde_json::from_value::<Pack>(v).is_err());
    }
}
