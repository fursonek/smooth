//! The keys the shell answers instead of Windows. The hook has a thread to itself: whatever the
//! rest of the program does, typing stays immediate.
use crate::Post;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// The Windows key on its own.
    Win,
    /// Win+1…9, counted from 0; with Shift: a new window.
    App(usize, bool),
    Quick,
    Tray,
    Search,
    /// Win+V: what was copied.
    Clips,
    /// Alt+Tab pressed; true goes backwards.
    Switch(bool),
    /// Alt released: go to the chosen window.
    SwitchDone,
    /// A key pressed while the switcher is open.
    SwitchKey(u16),
    VolumeUp,
    VolumeDown,
    Mute,
    /// A Windows input-language shortcut may have just run. Check the actual layout.
    InputLayoutHint,
}

pub static WIN: AtomicBool = AtomicBool::new(false);
pub static ALT_TAB: AtomicBool = AtomicBool::new(false);
pub static VOLUME: AtomicBool = AtomicBool::new(false);
pub static CLIPS: AtomicBool = AtomicBool::new(false);
/// Set by the shell while the window switcher is open.
pub static SWITCHING: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
/// When keys for a screenshot were pressed last, in milliseconds since the start of Windows; 0 for never.
static SNIP: AtomicU64 = AtomicU64::new(0);

/// Seconds since keys for a screenshot were pressed: Print Screen or Win+Shift+S.
pub fn since_snip() -> Option<u64> {
    let t = SNIP.load(Relaxed);
    (t != 0).then(|| unsafe { GetTickCount64() }.saturating_sub(t) / 1000)
}

/// Read the input language of the foreground window, not of our own UI thread.
/// Shell-language and activation notifications tell us when to check this value. Querying the
/// foreground thread rather than trusting a notification’s layout also works when windows have
/// different input languages. No extra keyboard hooks or shortcuts are needed.
pub fn foreground_input_language() -> Option<u16> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let thread = GetWindowThreadProcessId(hwnd, None);
        if thread == 0 {
            return None;
        }
        let hkl = GetKeyboardLayout(thread);
        // The low word of an HKL is its LANGID; the high word may designate a variant.
        (!hkl.0.is_null()).then_some(hkl.0 as usize as u16)
    }
}

/// Resolve a label only after the foreground input language has changed.
pub fn input_language_label(lang: u16) -> String {
    if matches!(lang & 0x03ff, 0x09 | 0x19) {
        return smooth_core::input_language::label(lang, "");
    }
    let mut name = [0u16; 16];
    use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SISO639LANGNAME};
    let len = unsafe { GetLocaleInfoW(u32::from(lang), LOCALE_SISO639LANGNAME, Some(&mut name)) };
    let iso = if len > 0 { crate::util::text(&name) } else { String::new() };
    smooth_core::input_language::label(lang, &iso)
}

/// A window and its focused child from before the shell took the keyboard. Remember the IDs so
/// a stale or recycled HWND cannot turn a selection into a message to another application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputTarget {
    pub window: isize,
    thread: u32,
    pid: u32,
    focus: isize,
    focus_thread: u32,
    focus_pid: u32,
}
impl InputTarget {
    pub fn capture(window: isize) -> Option<Self> {
        unsafe {
            let h = crate::util::hwnd(window);
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(h, Some(&mut pid));
            if thread == 0 || pid == GetCurrentProcessId() {
                return None;
            }
            let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            let focus = if GetGUIThreadInfo(thread, &mut info).is_ok() && (info.hwndFocus == h || IsChild(h, info.hwndFocus).as_bool()) { info.hwndFocus } else { h };
            let mut focus_pid = 0;
            let focus_thread = GetWindowThreadProcessId(focus, Some(&mut focus_pid));
            if focus_thread == 0 || focus_pid == GetCurrentProcessId() {
                return None;
            }
            Some(Self { window, thread, pid, focus: crate::util::id(focus), focus_thread, focus_pid })
        }
    }
    pub fn valid(self) -> bool {
        unsafe {
            let h = crate::util::hwnd(self.window);
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid)) == self.thread && pid == self.pid
        }
    }
    fn recipient(self) -> Option<HWND> {
        if !self.valid() {
            return None;
        }
        unsafe {
            let h = crate::util::hwnd(self.window);
            let focus = crate::util::hwnd(self.focus);
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(focus, Some(&mut pid));
            if thread == self.focus_thread && pid == self.focus_pid && (focus == h || IsChild(h, focus).as_bool()) {
                Some(focus)
            } else {
                // The old control vanished. Never send to a recycled handle.
                Some(h)
            }
        }
    }
    pub fn current(self) -> Option<isize> {
        let h = self.recipient()?;
        unsafe {
            let thread = GetWindowThreadProcessId(h, None);
            let layout = GetKeyboardLayout(thread);
            (thread != 0 && !layout.0.is_null()).then_some(layout.0 as isize)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputLayout {
    pub id: isize,
    pub name: String,
}

fn loaded_layouts() -> Vec<HKL> {
    unsafe {
        let count = GetKeyboardLayoutList(None);
        if count <= 0 {
            return vec![];
        }
        let mut layouts = vec![HKL::default(); count as usize];
        let n = GetKeyboardLayoutList(Some(&mut layouts));
        layouts.truncate(n.max(0) as usize);
        layouts.retain(|h| !h.0.is_null());
        layouts
    }
}

/// The high word is the device ID. Special layouts use Fxxx, whose low twelve bits match the
/// registry's Layout Id. Default layouts repeat their LANGID; IMEs can have an E-prefixed KLID.
fn layout_registry_key(hkl: isize, names: &[String], layout_id: impl Fn(&str) -> Option<u16>) -> Option<&str> {
    let (lang, device) = (hkl as u16, ((hkl as usize >> 16) & 0xffff) as u16);
    let exact = format!("{:08X}", hkl as u32);
    let default = format!("0000{lang:04X}");
    let matches_id = |k: &String| layout_id(k) == Some(device & 0x0fff);
    if device == lang {
        names.iter().find(|k| k.eq_ignore_ascii_case(&default))
    } else if device & 0xf000 == 0xf000 {
        let suffix = format!("{lang:04X}");
        names.iter().find(|k| k.to_uppercase().ends_with(&suffix) && matches_id(k)).or_else(|| names.iter().find(|k| matches_id(k)))
    } else {
        names.iter().find(|k| k.eq_ignore_ascii_case(&exact))
    }
    .map(String::as_str)
}

fn layout_registry_name(hkl: isize, names: &[String]) -> Option<String> {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    const ROOT: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";
    let key = layout_registry_key(hkl, names, |k| {
        let path = format!(r"{ROOT}\{k}");
        crate::util::reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Id").and_then(|v| u16::from_str_radix(v.trim(), 16).ok())
    })?;
    let path = format!(r"{ROOT}\{key}");
    if let Some(indirect) = crate::util::reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Display Name") {
        use windows::Win32::UI::Shell::SHLoadIndirectString;
        let mut buf = [0u16; 256];
        if unsafe { SHLoadIndirectString(&windows::core::HSTRING::from(indirect), &mut buf, None) }.is_ok() {
            let text = crate::util::text(&buf);
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    crate::util::reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Text")
}

/// Enumerate only when opening the menu. Do not activate layouts on the shell thread to name them.
pub fn input_layouts() -> Vec<InputLayout> {
    use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SLOCALIZEDDISPLAYNAME};
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let names = crate::util::reg_keys(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts");
    let mut layouts = vec![];
    for h in loaded_layouts() {
        let id = h.0 as isize;
        if layouts.iter().any(|l: &InputLayout| l.id == id) {
            continue;
        }
        let mut buf = [0u16; 128];
        let lang = if unsafe { GetLocaleInfoW(u32::from(id as u16), LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut buf)) } > 0 { crate::util::text(&buf) } else { input_language_label(id as u16) };
        let name = layout_registry_name(id, &names).filter(|n| !n.is_empty()).map_or_else(|| format!("{lang} · {:08X}", id as u32), |n| format!("{lang} · {n}"));
        layouts.push(InputLayout { id, name });
    }
    // Even custom or otherwise indistinguishable registrations remain individually selectable.
    let labels: Vec<_> = layouts.iter().map(|l| l.name.clone()).collect();
    for layout in &mut layouts {
        if labels.iter().filter(|n| **n == layout.name).count() > 1 {
            layout.name = format!("{:08X} · {}", layout.id as u32, layout.name);
        }
    }
    layouts
}

/// Ask the original application to change its own input language. WM_INPUTLANGCHANGEREQUEST is
/// advisory: an application may reject the request. The indicator always reads Windows afterwards.
pub fn request_input_layout(target: InputTarget, layout: isize) -> bool {
    if !loaded_layouts().iter().any(|h| h.0 as isize == layout) {
        return false;
    }
    let Some(h) = target.recipient() else {
        return false;
    };
    unsafe { PostMessageW(Some(h), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(layout)).is_ok() }
}

/// What to do with one key event. No system calls, so it can be tested.
#[derive(Debug)]
struct Machine {
    win: bool,
    /// Something else was pressed while Win was down, and Windows saw it.
    used: bool,
    /// Something was pressed and we kept it, so Windows thinks Win was pressed alone.
    kept: bool,
    alt: bool,
    shift: bool,
    alt_kept: bool,
    layout_hints: LayoutHints,
    down: [bool; 256],
    /// Keys whose press never got to Windows.
    eaten: [bool; 256],
}
impl Default for Machine {
    fn default() -> Self {
        Self { win: false, used: false, kept: false, alt: false, shift: false, alt_kept: false, layout_hints: LayoutHints::default(), down: [false; 256], eaten: [false; 256] }
    }
}
#[derive(Debug, PartialEq, Default)]
struct Verdict {
    swallow: bool,
    /// Slip a meaningless key in, so that releasing Win or Alt does not count as pressing it alone.
    mask: bool,
    key: Option<Key>,
}
struct On {
    win: bool,
    alt_tab: bool,
    volume: bool,
    clips: bool,
    switching: bool,
}

/// The modifiers as Windows sees them.
struct Held {
    win: bool,
    alt: bool,
    shift: bool,
    ctrl: bool,
}

/// A hint, not a keyboard-layout switch. Keep track of candidate modifier chords until their
/// releases, since Windows can apply a layout on either press or release. No ordinary keys are
/// recorded or reported by this detector and its result never decides whether a key is swallowed.
#[derive(Debug, Default)]
struct LayoutHints {
    alt_shift: bool,
    ctrl_shift: bool,
    shift_pending: bool,
    win_space: bool,
}
impl LayoutHints {
    fn event(&mut self, vk: u16, down: bool, held: &Held) -> bool {
        match VIRTUAL_KEY(vk) {
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => {
                self.alt_shift |= held.alt;
                self.ctrl_shift |= held.ctrl;
                self.shift_pending |= self.alt_shift || self.ctrl_shift;
                if down {
                    self.shift_pending
                } else {
                    std::mem::take(&mut self.shift_pending)
                }
            }
            VK_LMENU | VK_RMENU | VK_MENU => {
                self.alt_shift |= down && held.shift;
                self.shift_pending |= down && held.shift;
                if down {
                    self.alt_shift
                } else {
                    std::mem::take(&mut self.alt_shift)
                }
            }
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => {
                self.ctrl_shift |= down && held.shift;
                self.shift_pending |= down && held.shift;
                if down {
                    self.ctrl_shift
                } else {
                    std::mem::take(&mut self.ctrl_shift)
                }
            }
            VK_SPACE if held.win => {
                self.win_space = true;
                true
            }
            VK_SPACE if !down => self.win_space,
            VK_LWIN | VK_RWIN if !down => std::mem::take(&mut self.win_space),
            _ => false,
        }
    }
}

impl Machine {
    /// Some releases never arrive: after Win+L they go to the lock screen, and a program
    /// running as administrator keeps its keys to itself. Without this the letters typed next
    /// would be taken for shortcuts.
    fn agree(&mut self, vk: u16, h: Held) {
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN | VK_LMENU | VK_RMENU | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL) {
            // These change with this very event.
            return;
        }
        self.win &= h.win;
        self.alt &= h.alt;
        self.shift &= h.shift;
        if !h.ctrl {
            self.down[VK_LCONTROL.0 as usize] = false;
            self.down[VK_RCONTROL.0 as usize] = false;
        }
        if !h.win {
            self.down[VK_LWIN.0 as usize] = false;
            self.down[VK_RWIN.0 as usize] = false;
        }
    }
    /// A release has to go where the press went. If Windows saw one and not the other, the key
    /// would stay down for every program.
    fn step(&mut self, vk: u16, down: bool, on: &On) -> Verdict {
        let i = vk as usize & 255;
        let was = std::mem::replace(&mut self.down[i], down);
        let mut out = self.decide(vk, down, was, on);
        if !down {
            out.swallow = std::mem::take(&mut self.eaten[i]);
        } else if !out.swallow {
            self.eaten[i] = false;
        } else if !was {
            self.eaten[i] = true;
        }
        out
    }
    fn decide(&mut self, vk: u16, down: bool, was: bool, on: &On) -> Verdict {
        let v = VIRTUAL_KEY(vk);
        let mut out = Verdict::default();
        match v {
            VK_LWIN | VK_RWIN => {
                if down {
                    if !was {
                        (self.win, self.used, self.kept) = (true, false, false);
                    }
                } else {
                    self.win = false;
                    if !self.used && (on.win || self.kept) {
                        out.mask = true;
                        if !self.kept {
                            out.key = Some(Key::Win);
                        }
                    }
                }
                return out;
            }
            VK_LMENU | VK_RMENU | VK_MENU => {
                if !down {
                    if on.switching {
                        out.key = Some(Key::SwitchDone);
                    }
                    out.mask = std::mem::take(&mut self.alt_kept);
                }
                self.alt = down;
                if self.win {
                    self.used = true;
                }
                return out;
            }
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => {
                self.shift = down;
                return out;
            }
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => {
                self.used |= self.win && down;
                return out;
            }
            _ => {}
        }
        if on.volume && !self.win {
            let k = match v {
                VK_VOLUME_UP => Some(Key::VolumeUp),
                VK_VOLUME_DOWN => Some(Key::VolumeDown),
                VK_VOLUME_MUTE => Some(Key::Mute),
                _ => None,
            };
            if let Some(k) = k {
                return Verdict { swallow: true, mask: false, key: (down && !(was && k == Key::Mute)).then_some(k) };
            }
        }
        if v == VK_TAB && self.alt && !self.win && on.alt_tab {
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::Switch(self.shift)) };
        }
        if on.switching && self.alt {
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::SwitchKey(vk)) };
        }
        if self.win {
            if !self.alt && !self.down[VK_LCONTROL.0 as usize] && !self.down[VK_RCONTROL.0 as usize] {
                let k = match vk {
                    0x56 if on.clips && !self.shift => Some(Key::Clips),
                    _ if !on.win => None,
                    0x31..=0x39 => Some(Key::App(vk as usize - 0x31, self.shift)),
                    0x41 if !self.shift => Some(Key::Quick),
                    0x42 if !self.shift => Some(Key::Tray),
                    // Win+Shift+S is a screenshot and stays with Windows.
                    0x53 | 0x51 if !self.shift => Some(Key::Search),
                    _ => None,
                };
                if let Some(k) = k {
                    self.kept = true;
                    return Verdict { swallow: true, mask: false, key: (down && !was).then_some(k) };
                }
            }
            if down {
                self.used = true;
            }
        }
        out
    }
}

thread_local! {
    static STATE: RefCell<(Machine, Option<Post<Key>>)> = RefCell::new((Machine::default(), None));
}

const OURS: usize = 0x534d_4f4f;

fn mask_key() {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    unsafe {
        SendInput(&[press(NOTHING, false), press(NOTHING, true)], size_of::<INPUT>() as i32);
    }
}

fn press(v: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: OURS, ..Default::default() } } }
}
/// Press Ctrl+V for the user.
pub fn paste() {
    unsafe {
        SendInput(&[press(VK_CONTROL, false), press(VK_V, false), press(VK_V, true), press(VK_CONTROL, true)], size_of::<INPUT>() as i32);
    }
}
/// Is something held down that would turn Ctrl+V into something else, or Enter, which would repeat?
pub fn busy() -> bool {
    [VK_LWIN, VK_RWIN, VK_SHIFT, VK_CONTROL, VK_MENU, VK_RETURN, VK_V].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != OURS {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let on = On { win: WIN.load(Relaxed), alt_tab: ALT_TAB.load(Relaxed), volume: VOLUME.load(Relaxed), clips: CLIPS.load(Relaxed), switching: SWITCHING.load(Relaxed) };
                let v = STATE.with_borrow_mut(|(m, post)| {
                    let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
                    let v = VIRTUAL_KEY(k.vkCode as u16);
                    if v == VK_SNAPSHOT || down && v == VK_S && held(VK_SHIFT) && (held(VK_LWIN) || held(VK_RWIN)) {
                        SNIP.store(GetTickCount64(), Relaxed);
                    }
                    let modifiers = Held { win: held(VK_LWIN) || held(VK_RWIN), alt: held(VK_MENU), shift: held(VK_SHIFT), ctrl: held(VK_CONTROL) };
                    let layout_hint = m.layout_hints.event(k.vkCode as u16, down, &modifiers);
                    m.agree(k.vkCode as u16, modifiers);
                    if on.switching && !m.alt && !held(VK_MENU) {
                        // Alt was released where we could not see it.
                        SWITCHING.store(false, Relaxed);
                        if let Some(p) = post.as_ref() {
                            p(Key::SwitchDone);
                        }
                    }
                    let v = m.step(k.vkCode as u16, down, &on);
                    if layout_hint && !v.swallow {
                        if let Some(p) = post.as_ref() {
                            p(Key::InputLayoutHint);
                        }
                    }
                    if let (Some(key), Some(p)) = (v.key, post.as_ref()) {
                        // Before the shell gets to it, so the next key already goes to the switcher.
                        if matches!(key, Key::Switch(_)) {
                            SWITCHING.store(true, Relaxed);
                        }
                        p(key);
                    }
                    v
                });
                if v.mask {
                    mask_key();
                }
                if v.swallow {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Install the hook. Does nothing if it is already there.
pub fn start(post: Post<Key>) {
    if THREAD.load(Relaxed) != 0 {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("keys", move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        STATE.set((Machine::default(), Some(post)));
        let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let _ = tx.send(());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {}
        if let Ok(h) = h {
            let _ = UnhookWindowsHookEx(h);
        }
        THREAD.store(0, Relaxed);
    });
    let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
}
/// Remove the hook entirely, for example while a game runs.
pub fn stop() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        for _ in 0..50 {
            if THREAD.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        SWITCHING.store(false, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: On = On { win: true, alt_tab: true, volume: true, clips: true, switching: false };
    fn run(m: &mut Machine, on: &On, keys: &[(u16, bool)]) -> Vec<Verdict> {
        keys.iter().map(|k| m.step(k.0, k.1, on)).collect()
    }
    const LWIN: u16 = VK_LWIN.0;
    const ALT: u16 = VK_LMENU.0;
    const TAB: u16 = VK_TAB.0;

    #[test]
    fn win_alone_opens_start_and_hides_it_from_windows() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        assert!(v.iter().all(|v| !v.swallow));
    }
    #[test]
    fn windows_shortcuts_stay_with_windows() {
        // Win+E, Win+Shift+S
        for keys in [&[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)][..], &[(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)]] {
            assert!(run(&mut Machine::default(), &ALL, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn input_switching_shortcuts_are_left_to_windows() {
        let shift = VK_LSHIFT.0;
        let ctrl = VK_LCONTROL.0;
        let space = VK_SPACE.0;
        for keys in
            [[(ALT, true), (shift, true), (shift, false), (ALT, false)], [(LWIN, true), (space, true), (space, false), (LWIN, false)], [(ctrl, true), (shift, true), (shift, false), (ctrl, false)]]
        {
            assert!(run(&mut Machine::default(), &ALL, &keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn input_layout_hints_cover_chords_and_final_releases_without_ordinary_keys() {
        let mut h = LayoutHints::default();
        let none = Held { win: false, alt: false, shift: false, ctrl: false };
        let alt = Held { alt: true, ..none };
        let shift = Held { shift: true, ..none };
        let both = Held { alt: true, shift: true, ..none };
        assert!(!h.event(VK_LMENU.0, true, &none));
        assert!(h.event(VK_LSHIFT.0, true, &alt));
        assert!(!h.event(VK_A.0, true, &both));
        assert!(h.event(VK_LSHIFT.0, false, &both));
        assert!(h.event(VK_LMENU.0, false, &alt));
        assert!(!h.event(VK_LMENU.0, true, &none));
        assert!(!h.event(VK_LMENU.0, false, &alt));
        // Reverse press order, and release the other modifier first.
        let ctrl_shift = Held { ctrl: true, shift: true, ..none };
        assert!(!h.event(VK_RSHIFT.0, true, &none));
        assert!(h.event(VK_RCONTROL.0, true, &shift));
        assert!(h.event(VK_RCONTROL.0, false, &ctrl_shift));
        assert!(h.event(VK_RSHIFT.0, false, &shift));
        // Win+Space completes on the Windows-key release even if Space was released earlier.
        let win = Held { win: true, ..none };
        assert!(!h.event(VK_LWIN.0, true, &none));
        assert!(h.event(VK_SPACE.0, true, &win));
        assert!(h.event(VK_SPACE.0, false, &win));
        assert!(h.event(VK_LWIN.0, false, &win));
        assert!(!h.event(VK_SPACE.0, true, &none));
        assert!(!h.event(VK_SPACE.0, false, &none));
    }
    #[test]
    fn layout_registry_keys_distinguish_default_special_and_ime() {
        let names = ["00000409", "00000419", "00010409", "00010419", "E0010411"].map(str::to_owned);
        let id = |k: &str| match k {
            "00010409" | "00010419" => Some(2),
            _ => None,
        };
        assert_eq!(layout_registry_key(0x0409_0409, &names, id), Some("00000409"));
        assert_eq!(layout_registry_key(0x0419_0419, &names, id), Some("00000419"));
        assert_eq!(layout_registry_key(0xf002_0409, &names, id), Some("00010409"));
        assert_eq!(layout_registry_key(0xf002_0419, &names, id), Some("00010419"));
        assert_eq!(layout_registry_key(0xe001_0411, &names, id), Some("E0010411"));
        assert_eq!(layout_registry_key(0xf009_0419, &names, id), None);
    }
    #[test]
    fn numbered_apps() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x33, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::App(2, false)) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
    }
    #[test]
    fn what_was_copied() {
        const V: u16 = 0x56;
        let press = [(LWIN, true), (V, true), (V, true), (V, false), (LWIN, false)];
        // With and without the Windows key itself; neither opens the Start menu of Windows afterwards.
        for on in [ALL, On { win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Clips) });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow), (None, true, true));
            assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
        }
        // Otherwise the list of Windows opens, and Win+Shift+V is somebody else's.
        for (on, keys) in [(On { clips: false, ..ALL }, &press[..]), (ALL, &[(LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false)])] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
        // Nothing else is touched when only this is on.
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn alt_tab() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(ALT, true), (TAB, true)]);
        assert_eq!(v[1].key, Some(Key::Switch(false)));
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(TAB, false), (0x31, true), (ALT, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::SwitchKey(0x31)) });
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::SwitchDone) });
    }
    #[test]
    fn releases_follow_their_presses() {
        const CTRL: u16 = VK_LCONTROL.0;
        const W: u16 = 0x57;
        let mut m = Machine::default();
        // AltGr is Ctrl and Alt together; W was held before.
        run(&mut m, &ALL, &[(W, true), (CTRL, true), (VK_RMENU.0, true), (TAB, true)]);
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(W, true), (W, false), (CTRL, false), (TAB, false), (0x31, true), (VK_RMENU.0, false)]);
        assert!(v[0].swallow, "repeats belong to the switcher");
        assert!(!v[1].swallow && !v[2].swallow, "Windows saw these go down");
        assert!(v[3].swallow, "and this one it did not");
        assert!(run(&mut m, &ALL, &[(0x31, false)])[0].swallow, "even when the switcher is gone");
        // Win+3, and Win is let go first: what repeats now is typed.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x33, true), (LWIN, false), (0x33, true), (0x33, false)]);
        assert!(v[1].swallow && !v[3].swallow && !v[4].swallow);
    }
    #[test]
    fn a_release_that_never_came() {
        let mut m = Machine::default();
        // Win+L; Win is let go on the lock screen.
        run(&mut m, &ALL, &[(LWIN, true), (0x4C, true)]);
        m.agree(0x41, Held { win: false, alt: false, shift: false, ctrl: false });
        assert_eq!(m.step(0x41, true, &ALL), Verdict::default(), "just the letter a");
    }
    #[test]
    fn everything_off_changes_nothing() {
        let off = On { win: false, alt_tab: false, volume: false, clips: false, switching: false };
        let v = run(&mut Machine::default(), &off, &[(LWIN, true), (0x31, true), (0x56, true), (LWIN, false), (ALT, true), (TAB, true), (ALT, false), (VK_VOLUME_UP.0, true)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
}
