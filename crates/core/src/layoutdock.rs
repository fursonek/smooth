//! LayoutDock. The full layout handle, not just its language, identifies a keyboard.
use crate::config::Bar;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub id: isize,
    pub label: String,
    pub name: String,
}

/// Sort the loaded keyboards, never inventing a keyboard from a stale preference.
/// CTF stores the low 32 bits of the handle, including the device.
pub fn ordered(mut ids: Vec<isize>, preferences: &[(u16, Vec<u32>)]) -> Vec<isize> {
    ids.sort_by_key(|&id| {
        let rank = preferences.iter().position(|(lang, _)| *lang == id as u16).unwrap_or(usize::MAX);
        let variant = preferences.get(rank).and_then(|(_, profiles)| profiles.iter().position(|&p| p == id as u32));
        (rank, variant.unwrap_or(usize::MAX))
    });
    ids
}

/// EN becomes EN-US / EN-GB only when necessary, then EN-US1 / EN-US2.
pub fn catalog(entries: Vec<(isize, String, String, String)>) -> Vec<Layout> {
    let labels: Vec<_> =
        entries.iter().map(|(_, base, region, _)| if !region.is_empty() && entries.iter().filter(|e| e.1 == *base).count() > 1 { format!("{base}-{region}") } else { base.clone() }).collect();
    entries
        .into_iter()
        .enumerate()
        .map(|(i, (id, _, _, name))| {
            let mut label = labels[i].clone();
            if labels.iter().filter(|s| **s == label).count() > 1 {
                let n = labels[..i].iter().filter(|s| **s == label).count() + 1;
                label.push_str(&n.to_string());
            }
            Layout { id, label, name }
        })
        .collect()
}

#[derive(Default)]
pub struct History {
    recent: Vec<isize>,
    current: Option<isize>,
}

impl History {
    pub fn available(&mut self, layouts: &[Layout]) {
        self.recent.retain(|&id| layouts.iter().any(|l| l.id == id));
        self.current = self.current.filter(|id| self.recent.contains(id));
        for l in layouts {
            if !self.recent.contains(&l.id) {
                self.recent.push(l.id);
            }
        }
    }
    /// Only an observed layout can be current. A request alone is not a change.
    pub fn observe(&mut self, id: isize) -> bool {
        let Some(index) = self.recent.iter().position(|&x| x == id) else { return false };
        self.recent[..=index].rotate_right(1);
        self.current.replace(id) != Some(id)
    }
    pub fn current(&self) -> Option<isize> {
        self.current
    }
    pub fn previous(&self) -> Option<isize> {
        self.current.and_then(|_| self.recent.get(1).copied())
    }
}

/// A switch is about a particular focused control. Don't block new input while waiting for it.
pub struct Request<T> {
    target: T,
    from: isize,
    pub to: isize,
    since: Instant,
    tried_parent: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Check {
    Done,
    Wait(u64),
    TryParent,
    Expired,
}

impl<T: PartialEq> Request<T> {
    pub fn new(target: T, from: isize, to: isize, since: Instant) -> Self {
        Self { target, from, to, since, tried_parent: false }
    }
    pub fn check(&mut self, target: T, actual: isize, now: Instant) -> Check {
        if target != self.target || actual != self.from {
            // Confirmed, another layout won, or the user changed focus.
            return Check::Done;
        }
        let age = now.saturating_duration_since(self.since);
        if age >= Duration::from_millis(750) {
            Check::Expired
        } else if age < Duration::from_millis(100) {
            Check::Wait(35)
        } else if !self.tried_parent {
            self.tried_parent = true;
            Check::TryParent
        } else {
            Check::Wait(100)
        }
    }
}

/// Read only the settings that still make sense on a Smooth bar.
pub fn import(bar: &mut Bar, ini: &str) {
    if bar.layout_hotkey.is_some() {
        return;
    }
    let mut section = "";
    let mut binding = None;
    let mut monitor = None;
    for line in ini.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
        } else if let Some((key, value)) = line.split_once('=') {
            match (section, key.trim()) {
                ("[Hotkey]", "Binding") => binding = value.trim().parse().ok(),
                ("[Widget]", "Monitor") => monitor = Some(value.trim()),
                _ => {}
            }
        }
    }
    if binding.is_some() || monitor.is_some() {
        bar.layout_hotkey = Some(binding.unwrap_or(0x14)); // Caps Lock in older versions.
        bar.layout_monitor = monitor.unwrap_or_default().into();
        bar.show_layoutdock(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(id: isize, base: &str, region: &str) -> (isize, String, String, String) {
        (id, base.into(), region.into(), base.into())
    }
    #[test]
    fn device_and_region_are_distinct_and_unknowns_stay_in_load_order() {
        let ids = ordered(vec![0x419, 0x40f, 0x10409, 0x809, 0x409], &[(0x409, vec![0x409, 0x20409]), (0x809, vec![])]);
        assert_eq!(ids, [0x409, 0x10409, 0x809, 0x419, 0x40f]);
        let v = catalog(vec![entry(1, "EN", "US"), entry(2, "EN", "US"), entry(3, "EN", "GB"), entry(4, "RU", "RU")]);
        assert_eq!(v.iter().map(|l| l.label.as_str()).collect::<Vec<_>>(), ["EN-US1", "EN-US2", "EN-GB", "RU"]);
    }
    #[test]
    fn recent_pair_follows_confirmed_changes_and_prunes_unloaded_variants() {
        let v = catalog(vec![entry(0x409, "EN", "US"), entry(0x10409, "EN", "US"), entry(0x419, "RU", "RU")]);
        let mut h = History::default();
        h.available(&v);
        assert_eq!(h.current(), None);
        for id in [0x419, 0x409, 0x10409] {
            assert!(h.observe(id));
        }
        assert!(!h.observe(0x10409) && !h.observe(999));
        assert_eq!(h.previous(), Some(0x409));
        h.observe(h.previous().unwrap());
        assert_eq!(h.previous(), Some(0x10409));
        h.available(&v[1..]);
        assert_eq!(h.current(), None);
        h.observe(0x419);
        assert_eq!(h.previous(), Some(0x10409));
        h.available(&v[2..]);
        assert_eq!(h.previous(), None);
    }
    #[test]
    fn inline_editors_get_one_retry_without_redirecting_to_a_new_focus() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut req = Request::new("edit", 1, 2, start);
        assert_eq!(req.check("edit", 1, after(25)), Check::Wait(35));
        assert_eq!(req.check("new edit", 1, after(110)), Check::Done);
        assert_eq!(req.check("edit", 2, after(110)), Check::Done);
        assert_eq!(req.check("edit", 3, after(110)), Check::Done);
        assert_eq!(req.check("edit", 1, after(110)), Check::TryParent);
        assert_eq!(req.check("edit", 1, after(220)), Check::Wait(100));
        assert_eq!(req.check("edit", 1, after(800)), Check::Expired);
    }

    #[test]
    fn migration_never_overrides_a_later_choice() {
        use crate::config::{Config, Island};
        let mut cfg = Config::default();
        let ini = "[Widget]\r\nMonitor=\\\\.\\DISPLAY1\r\n[Hotkey]\r\nBinding=327680\r\n";
        import(&mut cfg.bar, ini);
        assert_eq!(cfg.bar.layout_hotkey, Some(5 << 16));
        assert_eq!(cfg.bar.layout_monitor, r"\\.\DISPLAY1");
        assert!(cfg.bar.order.windows(2).any(|p| p == [Island::LayoutDock, Island::Status]));
        cfg.bar.show_layoutdock(false);
        cfg.bar.layout_hotkey = Some(0);
        let mut saved = Config::parse(&toml::to_string(&cfg).unwrap());
        import(&mut saved.bar, ini);
        assert_eq!(saved, cfg);
    }
}
