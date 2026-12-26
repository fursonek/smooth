//! Out-of-process theming for other windows' frames and Windows' app theme.
//!
//! No code is injected into other processes. Title bars and borders are styled through DWM,
//! and File Explorer / file picker interiors follow `AppsUseLightTheme` when syncing is enabled.
//! Anything modified is recorded in `theme.txt` first so exit, the guard process or `--restore`
//! can put it back.
use crate::util::{self, data_dir, hwnd, id};
use smooth_core::store::write_atomic;
use smooth_core::theme::{should_theme_window, Backup, WindowChrome};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_CLOAKED, DWMWA_COLOR_DEFAULT, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetWindow, GetWindowLongW, GetWindowThreadProcessId, IsWindow, IsWindowVisible, PeekMessageW, SendMessageTimeoutW, SetWindowPos, SystemParametersInfoW, GA_ROOT,
    GWL_EXSTYLE, GWL_STYLE, GW_OWNER, HWND_BROADCAST, MSG, PM_NOREMOVE, PM_QS_SENDMESSAGE, SMTO_ABORTIFHUNG, SPI_GETHIGHCONTRAST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, WM_SETTINGCHANGE,
};

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const APPS_LIGHT: &str = "AppsUseLightTheme";
const WIN_VER: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const BROADCAST_TIMEOUT_MS: u32 = 500;
const PRUNE_AT: usize = 256;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static WORKER: OnceLock<Sender<Cmd>> = OnceLock::new();

enum Cmd {
    Apply(Option<WindowChrome>, Option<bool>),
    Shown(isize, String),
    Restore(Sender<()>),
}

fn note() -> PathBuf {
    data_dir().join("theme.txt")
}
fn has_backup() -> bool {
    note().exists()
}
fn load_backup() -> Backup {
    std::fs::read_to_string(note()).map_or_else(|_| Backup::default(), |t| Backup::parse(&t))
}
fn save_backup(b: &Backup) -> bool {
    if b.is_empty() {
        let _ = std::fs::remove_file(note());
        true
    } else {
        write_atomic(&note(), b.format().as_bytes()).is_ok()
    }
}

/// Fast check used by the window event hook when window theming is disabled.
pub fn active() -> bool {
    ACTIVE.load(Relaxed)
}

fn build() -> u32 {
    static BUILD: OnceLock<u32> = OnceLock::new();
    *BUILD.get_or_init(|| util::reg_text(HKEY_LOCAL_MACHINE, WIN_VER, "CurrentBuildNumber").and_then(|s| s.trim().parse().ok()).unwrap_or(0))
}
fn supports_dark_titlebar() -> bool {
    build() >= 19041
}
fn supports_frame_colors() -> bool {
    build() >= 22000
}

fn high_contrast() -> bool {
    unsafe {
        let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as _), Default::default()).is_ok() && hc.dwFlags.contains(HCF_HIGHCONTRASTON)
    }
}

fn read_dark_mode(h: HWND) -> Option<bool> {
    if !supports_dark_titlebar() {
        return None;
    }
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &mut v as *mut _ as _, 4).ok().map(|()| v != 0) }
}

fn cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut _ as _, 4);
    }
    v != 0
}

fn eligible(h: HWND, class: &str) -> bool {
    unsafe {
        if !IsWindow(Some(h)).as_bool() || !IsWindowVisible(h).as_bool() || cloaked(h) || GetAncestor(h, GA_ROOT) != h {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return false;
        }
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        let ex_style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let has_owner = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        should_theme_window(class, style, ex_style, has_owner)
    }
}

fn each_eligible(mut f: impl FnMut(HWND)) {
    unsafe extern "system" fn visit(h: HWND, l: LPARAM) -> BOOL {
        let out = unsafe { &mut *(l.0 as *mut Vec<HWND>) };
        let c = crate::wins::class(h);
        if eligible(h, &c) {
            out.push(h);
        }
        BOOL(1)
    }
    let mut wins = Vec::<HWND>::new();
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut wins as *mut _ as isize));
    }
    for h in wins {
        f(h);
    }
}

fn apply_window(h: HWND, chrome: WindowChrome) -> bool {
    let mut ok = false;
    unsafe {
        if supports_dark_titlebar() {
            let dark = BOOL(i32::from(chrome.dark));
            ok |= DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4).is_ok();
        }
        if supports_frame_colors() {
            for (attr, col) in [(DWMWA_CAPTION_COLOR, chrome.caption), (DWMWA_TEXT_COLOR, chrome.text), (DWMWA_BORDER_COLOR, chrome.border)] {
                ok |= DwmSetWindowAttribute(h, attr, &col as *const _ as _, 4).is_ok();
            }
        } else if ok {
            // Windows 10 does not always repaint already-open title bars until the frame refreshes.
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
    }
    ok
}

fn reset_window(h: HWND, orig_dark: Option<bool>) {
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            return;
        }
        if supports_frame_colors() {
            let def = DWMWA_COLOR_DEFAULT;
            for attr in [DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_BORDER_COLOR] {
                let _ = DwmSetWindowAttribute(h, attr, &def as *const _ as _, 4);
            }
        }
        if supports_dark_titlebar() {
            if let Some(dark) = orig_dark {
                let v = BOOL(i32::from(dark));
                let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &v as *const _ as _, 4);
            }
            if !supports_frame_colors() {
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            }
        }
    }
}

fn write_apps_light(value: Option<u32>) -> (bool, bool) {
    let cur = util::reg_u32(HKEY_CURRENT_USER, PERSONALIZE, APPS_LIGHT);
    if cur == value {
        return (true, false);
    }
    match value {
        Some(v) => (util::reg_set_u32(HKEY_CURRENT_USER, PERSONALIZE, APPS_LIGHT, v).is_ok(), true),
        None => {
            util::reg_delete(HKEY_CURRENT_USER, PERSONALIZE, APPS_LIGHT);
            (true, true)
        }
    }
}

fn broadcast_color_set() {
    unsafe {
        let mut out = 0usize;
        let msg = w!("ImmersiveColorSet");
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(msg.as_ptr() as isize), SMTO_ABORTIFHUNG, BROADCAST_TIMEOUT_MS, Some(&mut out));
    }
}

struct Worker {
    backup: Backup,
    touched: HashSet<isize>,
    last_chrome: Option<WindowChrome>,
    last_apps_light: Option<bool>,
}

impl Worker {
    fn new() -> Self {
        Self { backup: load_backup(), touched: HashSet::new(), last_chrome: None, last_apps_light: None }
    }
    fn prune_dead(&mut self) {
        self.touched.retain(|&x| unsafe { IsWindow(Some(hwnd(x))).as_bool() });
        self.backup.dark.retain(|&x, _| unsafe { IsWindow(Some(hwnd(x))).as_bool() });
    }
    fn apply(&mut self, chrome: Option<WindowChrome>, apps_light: Option<bool>) {
        let was = self.backup.clone();
        if high_contrast() {
            ACTIVE.store(false, Relaxed);
            if self.last_apps_light.is_some() || self.last_chrome.is_some() || !self.backup.is_empty() {
                self.restore_apps_light();
                self.reset_windows();
                self.last_apps_light = None;
                self.last_chrome = None;
                if self.backup != was {
                    save_backup(&self.backup);
                }
            }
            return;
        }

        // Snapshot eligible windows' original dark-mode flags before any `WM_SETTINGCHANGE` broadcast
        // so apps that respond to `AppsUseLightTheme` don't race ahead of the backup.
        let chrome_changed = chrome != self.last_chrome;
        let wins = if chrome.is_some() && (chrome_changed || apps_light != self.last_apps_light) {
            let mut list = Vec::new();
            each_eligible(|h| list.push(h));
            if self.backup.dark.len() >= PRUNE_AT {
                self.prune_dead();
            }
            let mut next = self.backup.clone();
            next.windows = true;
            for &h in &list {
                let raw = id(h);
                if let std::collections::btree_map::Entry::Vacant(e) = next.dark.entry(raw) {
                    if let Some(d) = read_dark_mode(h) {
                        e.insert(d);
                    }
                }
            }
            if next != self.backup {
                if !save_backup(&next) {
                    return;
                }
                self.backup = next;
            }
            Some(list)
        } else {
            None
        };

        let mut broadcasted = false;
        if apps_light != self.last_apps_light {
            match apps_light {
                Some(want) => {
                    if self.backup.apps_light.is_none() {
                        let mut next = self.backup.clone();
                        next.apps_light = Some(util::reg_u32(HKEY_CURRENT_USER, PERSONALIZE, APPS_LIGHT));
                        if !save_backup(&next) {
                            return;
                        }
                        self.backup = next;
                    }
                    let (ok, changed) = write_apps_light(Some(u32::from(want)));
                    if ok {
                        self.last_apps_light = Some(want);
                        if changed {
                            broadcast_color_set();
                            broadcasted = true;
                        }
                    }
                }
                None => {
                    self.restore_apps_light();
                    self.last_apps_light = None;
                }
            }
        }

        if chrome_changed || (broadcasted && chrome.is_some()) {
            match chrome {
                Some(c) => {
                    let list = wins.unwrap_or_else(|| {
                        let mut l = Vec::new();
                        each_eligible(|h| l.push(h));
                        l
                    });
                    for h in list {
                        if apply_window(h, c) {
                            self.touched.insert(id(h));
                        }
                    }
                    self.last_chrome = Some(c);
                }
                None => {
                    self.reset_windows();
                    self.last_chrome = None;
                }
            }
        }
        if self.backup != was {
            save_backup(&self.backup);
        }
    }
    fn shown(&mut self, raw: isize, class: &str) {
        let Some(chrome) = self.last_chrome else { return };
        if high_contrast() {
            return;
        }
        let h = hwnd(raw);
        if !eligible(h, class) {
            return;
        }
        if !self.backup.dark.contains_key(&raw) {
            if self.touched.len() >= PRUNE_AT || self.backup.dark.len() >= PRUNE_AT {
                self.prune_dead();
            }
            if let Some(d) = read_dark_mode(h) {
                let mut next = self.backup.clone();
                next.windows = true;
                next.dark.insert(raw, d);
                if !save_backup(&next) {
                    return;
                }
                self.backup = next;
            }
        }
        if apply_window(h, chrome) {
            self.touched.insert(raw);
        }
    }
    fn restore_apps_light(&mut self) {
        if let Some(orig) = self.backup.apps_light {
            let (ok, changed) = write_apps_light(orig);
            if ok {
                self.backup.apps_light = None;
                if changed {
                    broadcast_color_set();
                }
            }
        }
    }
    fn reset_windows(&mut self) {
        let mut seen = HashSet::new();
        for raw in self.touched.drain() {
            seen.insert(raw);
            reset_window(hwnd(raw), self.backup.dark.get(&raw).copied());
        }
        for (&raw, &orig) in &self.backup.dark {
            if seen.insert(raw) {
                reset_window(hwnd(raw), Some(orig));
            }
        }
        if self.backup.windows {
            each_eligible(|h| {
                if !seen.contains(&id(h)) {
                    reset_window(h, None);
                }
            });
        }
        self.backup.dark.clear();
        self.backup.windows = false;
    }
    fn restore_all(&mut self) {
        self.last_chrome = None;
        self.last_apps_light = None;
        ACTIVE.store(false, Relaxed);
        self.restore_apps_light();
        self.reset_windows();
        save_backup(&self.backup);
    }
}

fn worker() -> &'static Sender<Cmd> {
    WORKER.get_or_init(|| {
        let (tx, rx) = channel::<Cmd>();
        util::thread("theme", move || {
            let mut state = Worker::new();
            for cmd in rx {
                match cmd {
                    Cmd::Apply(chrome, apps_light) => state.apply(chrome, apps_light),
                    Cmd::Shown(h, class) => state.shown(h, &class),
                    Cmd::Restore(done) => {
                        state.restore_all();
                        let _ = done.send(());
                    }
                }
            }
        });
        tx
    })
}

/// Apply the requested DWM window chrome and optional `AppsUseLightTheme` override.
/// Spawns no thread while both options are off and nothing needs restoring.
pub fn apply(chrome: Option<WindowChrome>, apps_light: Option<bool>) {
    if chrome.is_none() && apps_light.is_none() && WORKER.get().is_none() && !has_backup() {
        ACTIVE.store(false, Relaxed);
        return;
    }
    ACTIVE.store(chrome.is_some(), Relaxed);
    let _ = worker().send(Cmd::Apply(chrome, apps_light));
}

/// Notify the theme worker that a top-level window became visible.
pub fn shown(h: isize, class: String) {
    if !ACTIVE.load(Relaxed) {
        return;
    }
    if let Some(tx) = WORKER.get() {
        let _ = tx.send(Cmd::Shown(h, class));
    }
}

/// Restore backed-up Windows theme state, waiting up to `time` if the worker thread is running.
pub fn give_back(time: Duration) {
    ACTIVE.store(false, Relaxed);
    let Some(tx) = WORKER.get() else {
        if has_backup() {
            restore();
        }
        return;
    };
    let (done_tx, done_rx) = channel();
    if tx.send(Cmd::Restore(done_tx)).is_err() {
        return;
    }
    let since = Instant::now();
    loop {
        match done_rx.recv_timeout(Duration::from_millis(5)) {
            Ok(()) => return,
            Err(RecvTimeoutError::Timeout) if since.elapsed() < time => unsafe {
                // Let sent messages finish while we wait, just like `taskbar::finish`.
                let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            },
            Err(_) => return,
        }
    }
}

/// Restore backed-up Windows theme state synchronously. Safe to call from the guard or `--restore`.
pub fn restore() {
    if !has_backup() {
        return;
    }
    ACTIVE.store(false, Relaxed);
    let mut b = load_backup();
    if let Some(orig) = b.apps_light {
        let (ok, changed) = write_apps_light(orig);
        if ok {
            b.apps_light = None;
            if changed {
                broadcast_color_set();
            }
        }
    }
    if b.windows || !b.dark.is_empty() {
        let mut seen = HashSet::new();
        for (&raw, &orig) in &b.dark {
            seen.insert(raw);
            reset_window(hwnd(raw), Some(orig));
        }
        if b.windows {
            each_eligible(|h| {
                if !seen.contains(&id(h)) {
                    reset_window(h, None);
                }
            });
        }
        b.dark.clear();
        b.windows = false;
    }
    save_backup(&b);
}
