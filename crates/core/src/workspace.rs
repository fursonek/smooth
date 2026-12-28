//! A workspace keeps the frontmost visible window of each app. No titles, arguments or handles.
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub app: String,
    pub display: String,
    // Fractions of the usable area, so the bar can move and the resolution can change.
    bounds: [f32; 4],
    pub maximized: bool,
}

impl Slot {
    pub fn capture(app: &str, display: &str, area: Rect, window: Rect, maximized: bool) -> Option<Self> {
        if app.is_empty() || area.w <= 0.0 || area.h <= 0.0 || window.w <= 0.0 || window.h <= 0.0 {
            return None;
        }
        let bounds = [(window.x - area.x) / area.w, (window.y - area.y) / area.h, window.w / area.w, window.h / area.h];
        Some(Self { app: app.into(), display: display.into(), bounds, maximized })
    }

    pub fn place(&self, area: Rect) -> Rect {
        let [x, y, w, h] = self.bounds;
        let w = (w * area.w).round().clamp(1.0, area.w);
        let h = (h * area.h).round().clamp(1.0, area.h);
        rect(area.x + (x * area.w).round().clamp(0.0, area.w - w), area.y + (y * area.h).round().clamp(0.0, area.h - h), w, h)
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Workspaces {
    pub named: BTreeMap<String, Vec<Slot>>,
    /// None until the user asks to remember windows across starts.
    pub session: Option<Vec<Slot>>,
    #[serde(skip)]
    pub previous: Vec<Slot>,
}

impl Workspaces {
    pub fn started(&mut self) {
        self.previous = self.session.clone().unwrap_or_default();
    }

    pub fn remember(&mut self, slots: Vec<Slot>) -> bool {
        // Empty desktops are common at sign-out and startup.
        if let Some(current) = &mut self.session {
            if !slots.is_empty() && *current != slots {
                *current = slots;
                return true;
            }
        }
        false
    }
}

/// Only IDs from the current Start list may be launched. Ignore duplicate entries in an edited file.
pub fn plan(slots: &mut Vec<Slot>, installed: impl Fn(&str) -> bool, running: impl Fn(&str) -> bool) -> (Vec<String>, usize) {
    let mut launch = vec![];
    let mut seen = HashSet::new();
    let mut missing = 0;
    slots.retain(|slot| {
        if !seen.insert(slot.app.clone()) {
            return false;
        }
        if !installed(&slot.app) {
            missing += 1;
            return false;
        }
        if !running(&slot.app) {
            launch.push(slot.app.clone());
        }
        true
    });
    (launch, missing)
}

/// Match the complete command, including languages in which it takes several words.
pub fn query<'a>(q: &'a str, translated: &str) -> Option<&'a str> {
    ["workspace", translated].into_iter().find_map(|command| {
        let mut rest = q.trim();
        for word in command.split_whitespace() {
            let (next, tail) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            if next.to_lowercase() != word.to_lowercase() {
                return None;
            }
            rest = tail.trim_start();
        }
        Some(rest)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(app: &str) -> Slot {
        Slot::capture(app, "left", rect(-2000., 50., 2000., 1000.), rect(-1000., 300., 1000., 500.), false).unwrap()
    }

    #[test]
    fn different_resolution_and_work_area() {
        assert_eq!(slot("A").place(rect(0., 40., 1400., 800.)), rect(700., 240., 700., 400.));
        let area = rect(-800., 0., 800., 600.);
        let large = Slot::capture("A", "left", area, rect(-900., 550., 1200., 400.), false).unwrap();
        assert_eq!(large.place(area), rect(-800., 200., 800., 400.));
        assert!(Slot::capture("A", "left", Rect::default(), area, false).is_none());
    }

    #[test]
    fn only_remember_when_asked_and_leave_the_previous_session_alone() {
        let mut spaces = Workspaces::default();
        assert!(!spaces.remember(vec![slot("A")]));
        spaces.session = Some(vec![slot("A")]);
        spaces.started();
        assert!(!spaces.remember(vec![]));
        assert!(!spaces.remember(vec![slot("A")]));
        assert!(spaces.remember(vec![slot("B")]));
        assert_eq!(spaces.previous, [slot("A")]);
        let mut loaded: Workspaces = serde_json::from_str(&serde_json::to_string(&spaces).unwrap()).unwrap();
        assert!(loaded.previous.is_empty());
        loaded.started();
        assert_eq!(loaded.previous, [slot("B")]);
    }

    #[test]
    fn launch_only_missing_known_apps_once() {
        let mut slots = vec![slot("A"), slot("B"), slot("B"), slot("gone")];
        let (launch, missing) = plan(&mut slots, |a| matches!(a, "A" | "B"), |a| a == "A");
        assert_eq!(launch, ["B"]);
        assert_eq!(missing, 1);
        assert_eq!(slots, [slot("A"), slot("B")]);
    }

    #[test]
    fn the_command_is_a_whole_word() {
        assert_eq!(query("Workspace  Evening study ", "Bureau"), Some("Evening study"));
        assert_eq!(query("bureau", "Bureau"), Some(""));
        assert_eq!(query("espace de travail Étude", "Espace de travail"), Some("Étude"));
        assert_eq!(query("workspace.exe", "Bureau"), None);
    }
}
