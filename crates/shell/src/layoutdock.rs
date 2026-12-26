//! The keyboard island shares the shell's event loop, keyboard hook and settings.
use crate::app::{App, Tick};
use crate::state::{Page, What};
use crate::views::topic;
use crate::win;
use smooth_core::config::{Bar, Island};
use smooth_core::i18n::tr;
use smooth_core::layoutdock::{Check, History, Layout, Request};
use smooth_platform::{keys, layoutdock as os};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Default)]
pub struct Dock {
    pub layouts: Vec<Layout>,
    pub history: History,
    pub screens: Vec<(isize, String)>,
    pub standalone: bool,
    pub recording: bool,
    pub conflict: bool,
    pub page: usize,
    pub registration: Option<(u32, i32)>,
    loaded: Vec<isize>,
    last_scan: Option<Instant>,
    pending: Option<Request<os::Target>>,
}

pub fn migrate(bar: &mut Bar) -> bool {
    if bar.layout_hotkey.is_some() || std::env::var_os("SMOOTH_HOME").is_some() {
        return false;
    }
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        if let Ok(ini) = std::fs::read_to_string(PathBuf::from(dir).join("LayoutDock/settings.ini")) {
            smooth_core::layoutdock::import(bar, &ini);
        }
    }
    let imported = bar.layout_hotkey.is_some();
    bar.layout_hotkey.get_or_insert(0);
    imported
}

impl Dock {
    pub fn shown_on(&self, name: &str, monitor: isize) -> bool {
        name.is_empty() || self.screens.iter().find(|s| s.1.eq_ignore_ascii_case(name)).or(self.screens.first()).is_some_and(|s| s.0 == monitor)
    }
}

impl App {
    pub fn check_layouts(&mut self) {
        // Moving a window may run the shell's normal two-second check much more often.
        if self.st.dock.last_scan.is_some_and(|t| t.elapsed().as_secs() < 2) {
            self.observe_layout();
        } else {
            self.refresh_layouts(false);
        }
    }

    /// The Windows preference order can change without loading a new keyboard.
    pub fn refresh_layouts(&mut self, force: bool) {
        if !self.st.cfg.bar.order.contains(&Island::LayoutDock) && self.panel() != Some(&What::Settings(Page::LayoutDock)) {
            self.st.dock.pending = None;
            return;
        }
        let dock = &mut self.st.dock;
        dock.last_scan = Some(Instant::now());
        let loaded = os::installed();
        if loaded.is_empty() {
            // Keep the previous snapshot through a transient enumeration failure.
            return;
        }
        let standalone = os::standalone();
        let keys_changed = standalone != dock.standalone || (loaded.len() >= 2) != (dock.loaded.len() >= 2);
        dock.standalone = standalone;
        if force || loaded != dock.loaded {
            dock.layouts = os::layouts(&loaded);
            dock.loaded = loaded;
            dock.history.available(&dock.layouts);
            dock.page = 0;
            smooth_core::i18n::set_typed(&smooth_platform::util::typed_languages());
            self.dirty |= topic::LAYOUTS;
        }
        if keys_changed {
            self.take_keys();
            self.dirty |= topic::LAYOUTS;
        }
        self.observe_layout();
    }

    /// The shell hook and foreground notifications are hints, not proof of a switch.
    pub fn observe_layout(&mut self) {
        if self.st.dock.layouts.is_empty() || !self.st.cfg.bar.order.contains(&Island::LayoutDock) {
            self.st.dock.pending = None;
            return;
        }
        let Some((target, actual)) = os::focused() else {
            self.st.dock.pending = None;
            return;
        };
        self.note_layout(actual);
        let Some(mut request) = self.st.dock.pending.take() else { return };
        if !self.st.dock.loaded.contains(&request.to) {
            return;
        }
        let delay = match request.check(target, actual, Instant::now()) {
            Check::Done => return,
            Check::Expired => return self.say("LayoutDock", tr("That did not work")),
            Check::Wait(ms) => ms,
            Check::TryParent => {
                target.request(request.to, true);
                100
            }
        };
        self.st.dock.pending = Some(request);
        self.after(Tick::Layout, delay);
    }

    fn note_layout(&mut self, id: isize) {
        let dock = &mut self.st.dock;
        if dock.history.observe(id) {
            dock.page = 0;
            self.dirty |= topic::LAYOUTS;
        }
    }

    pub fn switch_layout(&mut self, choice: Option<isize>) {
        if !self.st.cfg.bar.order.contains(&Island::LayoutDock) {
            return;
        }
        let Some((target, from)) = os::focused() else { return };
        if !self.st.dock.loaded.contains(&from) {
            self.refresh_layouts(true);
        }
        self.note_layout(from);
        let dock = &mut self.st.dock;
        dock.pending = None;
        let Some(to) = choice.or_else(|| dock.history.previous()) else { return };
        if to == from || !dock.loaded.contains(&to) || !dock.loaded.contains(&from) {
            return;
        }
        if target.request(to, false) {
            dock.pending = Some(Request::new(target, from, to, Instant::now()));
            self.later(Tick::Layout, 25);
        } else {
            self.say("LayoutDock", tr("Windows did not allow it"));
        }
    }

    /// Leave all shortcuts to the standalone copy while it owns them, including at logon.
    pub fn bind_layout_key(&mut self) -> bool {
        let bar = &self.st.cfg.bar;
        let dock = &mut self.st.dock;
        let enabled = !self.run.trial && !self.run.hands_off && !self.game && !dock.standalone && dock.layouts.len() > 1 && bar.order.contains(&Island::LayoutDock);
        let binding = if enabled { bar.layout_hotkey.unwrap_or(0) } else { 0 };
        let hook = matches!(binding, keys::CAPS | keys::ALT_SHIFT);
        let custom = if hook { 0 } else { binding };
        dock.conflict = !os::valid_shortcut(custom) || !win::layout_hotkey(self.host, &mut dock.registration, custom);
        keys::LAYOUT.store(if hook { binding } else { 0 }, Relaxed);
        hook
    }

    /// Only keys delivered to the settings window are candidates for a custom binding.
    pub fn record_layout_key(&mut self, key: VIRTUAL_KEY, mods: u32) {
        if os::modifier(key) {
            return;
        }
        self.st.dock.recording = false;
        self.dirty |= topic::LAYOUTS;
        if key == VK_ESCAPE {
            return;
        }
        let binding = (mods << 16) | u32::from(key.0);
        if !os::valid_shortcut(binding) {
            self.st.dock.conflict = true;
            return;
        }
        let was = self.st.cfg.bar.layout_hotkey;
        self.set(|c| c.bar.layout_hotkey = Some(binding));
        if self.st.dock.conflict {
            self.set(|c| c.bar.layout_hotkey = was);
            self.st.dock.conflict = true;
        }
    }
}
