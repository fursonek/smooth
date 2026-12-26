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

/// What to do with one key event. No system calls, so it can be tested.
#[derive(Debug)]
struct Machine {
    win: bool,
    /// By a finger, not by a program.
    by_hand: bool,
    /// Windows itself has seen a Win key held during this press.
    win_async: bool,
    /// Hardware timestamp when `win` became true.
    win_at: u32,
    /// Something else was pressed while Win was down, and Windows saw it.
    used: bool,
    /// Something was pressed and we kept it, so Windows thinks Win was pressed alone.
    kept: bool,
    /// Windows does not know that Win is down: this is the key, until a shortcut of Windows needs it. A masking key would not
    /// do, since it does not get through while some games are open.
    back: Option<u16>,
    /// When a key was last seen.
    seen: u32,
    alt: bool,
    shift: bool,
    alt_kept: bool,
    down: [bool; 256],
    /// Keys whose press never got to Windows.
    eaten: [bool; 256],
}
impl Default for Machine {
    fn default() -> Self {
        Self {
            win: false,
            by_hand: false,
            win_async: false,
            win_at: 0,
            used: false,
            kept: false,
            back: None,
            seen: 0,
            alt: false,
            shift: false,
            alt_kept: false,
            down: [false; 256],
            eaten: [false; 256],
        }
    }
}
#[derive(Debug, PartialEq, Default)]
struct Verdict {
    swallow: bool,
    /// Slip a meaningless key in, so that releasing Win or Alt does not count as pressing it alone.
    mask: bool,
    key: Option<Key>,
    /// Press this Windows key for Windows after all, and then the key at hand.
    replay: Option<u16>,
    /// Win+L does not work with made-up keys.
    lock: bool,
}
struct On {
    win: bool,
    alt_tab: bool,
    volume: bool,
    clips: bool,
    switching: bool,
}

/// The modifiers as Windows sees them.
#[derive(Clone, Copy)]
struct Held {
    win: bool,
    alt: bool,
    shift: bool,
    ctrl: bool,
}

impl Machine {
    /// Some releases never arrive: after Win+L they go to the lock screen, and a program
    /// running as administrator keeps its keys to itself. Without this the letters typed next
    /// would be taken for shortcuts.
    fn agree(&mut self, vk: u16, h: Held, now: u32) {
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN | VK_LMENU | VK_RMENU | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL) {
            // These change with this very event.
            return;
        }
        if self.win && self.back.is_none() {
            if h.win {
                self.win_async = true;
            } else if self.win_async || self.used || now.wrapping_sub(self.win_at) >= 2000 {
                self.used = true;
                self.win = false;
                self.win_async = false;
                self.down[VK_LWIN.0 as usize] = false;
                self.down[VK_RWIN.0 as usize] = false;
            }
        }
        self.alt &= h.alt;
        self.shift &= h.shift;
        if !h.ctrl {
            self.down[VK_LCONTROL.0 as usize] = false;
            self.down[VK_RCONTROL.0 as usize] = false;
        }
    }
    fn forget(&mut self) {
        (self.win, self.used, self.back) = (false, true, None);
        self.down[VK_LWIN.0 as usize] = false;
        self.down[VK_RWIN.0 as usize] = false;
    }
    /// Windows cannot be asked about a key it has not seen, so a release that got lost shows only by the time that went by.
    fn expire(&mut self, vk: u16, now: u32) {
        let last = std::mem::replace(&mut self.seen, now);
        if self.back.is_some_and(|win| vk != win) && now.wrapping_sub(last) > 5000 {
            self.forget();
        }
    }
    /// A release has to go where the press went. If Windows saw one and not the other, the key
    /// would stay down for every program.
    fn step(&mut self, vk: u16, down: bool, on: &On, now: u32, injected: bool) -> Verdict {
        let i = vk as usize & 255;
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN) {
            // Whoever keeps Win back for a moment sends it again while the finger is still on it. Without a finger on it,
            // it is a press like any other: from a remote desktop, or the button of a mouse.
            if injected && (self.win && self.by_hand || !down && !self.down[i]) {
                // As long as Windows does not know of Win, it does not learn of it this way either.
                return Verdict { swallow: self.by_hand && self.back.is_some(), ..Default::default() };
            }
            if down && !self.win {
                self.by_hand = !injected;
            }
        }
        let was = std::mem::replace(&mut self.down[i], down);
        let mut out = self.decide(vk, down, was, on, now);
        if !down {
            out.swallow = std::mem::take(&mut self.eaten[i]);
        } else if !out.swallow {
            self.eaten[i] = false;
        } else if !was {
            self.eaten[i] = true;
        }
        out
    }
    /// Windows did not take the made-up keys. It still knows nothing of Win, so the next shortcut and the release are ours too.
    fn refused(&mut self, win: u16) {
        self.back = Some(win);
        self.eaten[win as usize & 255] = true;
    }
    fn decide(&mut self, vk: u16, down: bool, was: bool, on: &On, now: u32) -> Verdict {
        let v = VIRTUAL_KEY(vk);
        let mut out = Verdict::default();
        match v {
            VK_LWIN | VK_RWIN => {
                if down {
                    if !was && !self.win {
                        (self.win, self.win_async, self.used, self.kept, self.win_at) = (true, false, false, false, now);
                        self.back = on.win.then_some(vk);
                    }
                    out.swallow = self.back.is_some();
                } else if !self.down[VK_LWIN.0 as usize] && !self.down[VK_RWIN.0 as usize] {
                    self.win_async = false;
                    let active = std::mem::replace(&mut self.win, false);
                    if self.back.take().is_some() {
                        out.key = (active && !self.used && !self.kept).then_some(Key::Win);
                    } else if active && !self.used && (on.win || self.kept) {
                        out.mask = true;
                        if !self.kept {
                            out.key = Some(Key::Win);
                        }
                    }
                } else if self.back == Some(vk) {
                    // The other one is still held.
                    self.back = Some(if v == VK_LWIN { VK_RWIN.0 } else { VK_LWIN.0 });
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
                return Verdict { swallow: true, key: (down && !(was && k == Key::Mute)).then_some(k), ..Default::default() };
            }
        }
        if v == VK_TAB && self.alt && !self.win && on.alt_tab {
            self.alt_kept = true;
            return Verdict { swallow: true, key: down.then_some(Key::Switch(self.shift)), ..Default::default() };
        }
        if on.switching && self.alt {
            self.alt_kept = true;
            return Verdict { swallow: true, key: down.then_some(Key::SwitchKey(vk)), ..Default::default() };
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
                    return Verdict { swallow: true, key: (down && !was).then_some(k), ..Default::default() };
                }
            }
            if down {
                self.used = true;
            }
            // Windows refused the shortcut, so it does not know about Win: without this a held key would be typed.
            out.swallow = down && was && self.back.is_some() && self.eaten[vk as usize & 255];
            if let (true, false, Some(win)) = (down, was, self.back) {
                self.back = None;
                out.swallow = true;
                let ctrl = self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize];
                if vk == 0x4C && !self.shift && !self.alt && !ctrl {
                    out.lock = true;
                    self.forget();
                } else {
                    out.replay = Some(win);
                    // From here on Windows has it, so it has to see the release too.
                    self.eaten[win as usize] = false;
                }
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
/// Win and the key at hand, for Windows. Win stays down until it is really let go. `false` if Windows refuses:
/// while some games are open it takes no made-up keys from anybody.
fn replay(win: u16, k: &KBDLLHOOKSTRUCT) -> bool {
    let key = |up| {
        let mut i = press(VIRTUAL_KEY(k.vkCode as u16), up);
        unsafe {
            i.Anonymous.ki.wScan = k.scanCode as u16;
            if k.flags.contains(LLKHF_EXTENDED) {
                i.Anonymous.ki.dwFlags |= KEYEVENTF_EXTENDEDKEY;
            }
        }
        i
    };
    let mut w = press(VIRTUAL_KEY(win), false);
    unsafe {
        w.Anonymous.ki.dwFlags |= KEYEVENTF_EXTENDEDKEY;
        SendInput(&[w, key(false), key(true)], size_of::<INPUT>() as i32) != 0
    }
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
                let injected = k.flags.contains(LLKHF_INJECTED);
                let on = On { win: WIN.load(Relaxed), alt_tab: ALT_TAB.load(Relaxed), volume: VOLUME.load(Relaxed), clips: CLIPS.load(Relaxed), switching: SWITCHING.load(Relaxed) };
                let v = STATE.with_borrow_mut(|(m, post)| {
                    let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
                    let v = VIRTUAL_KEY(k.vkCode as u16);
                    if v == VK_SNAPSHOT || down && v == VK_S && held(VK_SHIFT) && (m.back.is_some() || held(VK_LWIN) || held(VK_RWIN)) {
                        SNIP.store(GetTickCount64(), Relaxed);
                    }
                    m.expire(k.vkCode as u16, k.time);
                    m.agree(k.vkCode as u16, Held { win: held(VK_LWIN) || held(VK_RWIN), alt: held(VK_MENU), shift: held(VK_SHIFT), ctrl: held(VK_CONTROL) }, k.time);
                    if on.switching && !m.alt && !held(VK_MENU) {
                        // Alt was released where we could not see it.
                        SWITCHING.store(false, Relaxed);
                        if let Some(p) = post.as_ref() {
                            p(Key::SwitchDone);
                        }
                    }
                    let v = m.step(k.vkCode as u16, down, &on, k.time, injected);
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
                if let Some(win) = v.replay {
                    if !replay(win, k) {
                        let plain = STATE.with_borrow_mut(|(m, _)| {
                            m.refused(win);
                            (!m.alt && !m.down[VK_LCONTROL.0 as usize] && !m.down[VK_RCONTROL.0 as usize]).then_some(m.shift)
                        });
                        if let Some(shift) = plain {
                            crate::shortcuts::perform(k.vkCode as u16, shift);
                        }
                    }
                }
                if v.lock {
                    let _ = windows::Win32::System::Shutdown::LockWorkStation();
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
        keys.iter().map(|k| m.step(k.0, k.1, on, 0, false)).collect()
    }
    const LWIN: u16 = VK_LWIN.0;
    const ALT: u16 = VK_LMENU.0;
    const TAB: u16 = VK_TAB.0;

    #[test]
    fn windows_shortcuts_stay_with_windows() {
        // Win+E, Win+Shift+S
        for keys in [&[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)][..], &[(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)]] {
            let v = run(&mut Machine::default(), &ALL, keys);
            assert_eq!(v.iter().filter(|v| v.replay == Some(LWIN)).count(), 1);
            assert!(v.iter().all(|v| v.key.is_none() && !v.mask));
            assert_eq!(v[v.len() - 1], Verdict::default(), "Windows saw Win go down, so it sees it come up");
            assert!(run(&mut Machine::default(), &On { win: false, ..ALL }, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn numbered_apps() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x33, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, key: Some(Key::App(2, false)), ..Default::default() });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert_eq!(v[4], Verdict { swallow: true, ..Default::default() }, "start must not open afterwards");
    }
    #[test]
    fn what_was_copied() {
        const V: u16 = 0x56;
        let press = [(LWIN, true), (V, true), (V, true), (V, false), (LWIN, false)];
        // With and without the Windows key itself; neither opens the Start menu of Windows afterwards.
        for on in [ALL, On { win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, key: Some(Key::Clips), ..Default::default() });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow), (None, true, true));
            assert_eq!(v[4], Verdict { swallow: on.win, mask: !on.win, ..Default::default() });
        }
        // Otherwise the list of Windows opens, and Win+Shift+V is somebody else's.
        for (on, keys) in [(On { clips: false, ..ALL }, &press[..]), (ALL, &[(LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false)])] {
            let v = run(&mut Machine::default(), &on, keys);
            assert!(v.iter().all(|v| v.key.is_none()) && v.iter().any(|v| v.replay == Some(LWIN)));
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
        assert_eq!(v[1], Verdict { swallow: true, key: Some(Key::SwitchKey(0x31)), ..Default::default() });
        assert_eq!(v[2], Verdict { mask: true, key: Some(Key::SwitchDone), ..Default::default() });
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
        m.agree(0x41, Held { win: false, alt: false, shift: false, ctrl: false }, 100);
        assert_eq!(m.step(0x41, true, &ALL, 100, false), Verdict::default(), "just the letter a");
    }
    #[test]
    fn deferred_win_and_injected_replay_for_win_space() {
        let no_win = Held { win: false, alt: false, shift: false, ctrl: false };
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict { swallow: true, ..Default::default() });
        m.agree(VK_SPACE.0, no_win, 110);
        assert_eq!(m.step(VK_SPACE.0, true, &ALL, 110, false), Verdict { swallow: true, replay: Some(LWIN), ..Default::default() });
        // A downstream hook (e.g. PowerToys) re-injects Win down.
        assert_eq!(m.step(LWIN, true, &ALL, 110, true), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 220, false), Verdict::default());
        m.agree(VK_SPACE.0, no_win, 236);
        assert_eq!(m.step(VK_SPACE.0, false, &ALL, 236, false), Verdict { swallow: true, ..Default::default() }, "it was let go already");
    }
    #[test]
    fn deferred_win_and_injected_replay_for_win_v_passthrough_and_kept() {
        const V: u16 = 0x56;
        let no_win = Held { win: false, alt: false, shift: false, ctrl: false };

        // Passthrough (clips: false): system Win+V opens and releasing Win neither masks nor opens Start.
        let mut m = Machine::default();
        let off = On { clips: false, ..ALL };
        assert_eq!(m.step(LWIN, true, &off, 0, false), Verdict { swallow: true, ..Default::default() });
        m.agree(V, no_win, 200);
        assert_eq!(m.step(V, true, &off, 200, false), Verdict { swallow: true, replay: Some(LWIN), ..Default::default() });
        assert_eq!(m.step(LWIN, true, &off, 200, true), Verdict::default());
        assert_eq!(m.step(V, false, &off, 300, false), Verdict { swallow: true, ..Default::default() });
        assert_eq!(m.step(LWIN, false, &off, 360, false), Verdict::default());

        // Kept (clips: true): Win+V is swallowed and emits Key::Clips; Windows never hears of Win.
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict { swallow: true, ..Default::default() });
        m.agree(V, no_win, 200);
        assert_eq!(m.step(V, true, &ALL, 200, false), Verdict { swallow: true, key: Some(Key::Clips), ..Default::default() });
        assert_eq!(m.step(LWIN, true, &ALL, 200, true), Verdict { swallow: true, ..Default::default() });
        assert_eq!(m.step(V, false, &ALL, 300, false), Verdict { swallow: true, ..Default::default() });
        assert_eq!(m.step(LWIN, false, &ALL, 360, false), Verdict { swallow: true, ..Default::default() });
    }
    #[test]
    fn a_win_key_sent_by_a_program() {
        let mut m = Machine::default();
        let mut sent = |vk, down| m.step(vk, down, &ALL, 0, true);
        assert_eq!(sent(LWIN, true), Verdict { swallow: true, ..Default::default() });
        assert_eq!(sent(LWIN, false), Verdict { swallow: true, key: Some(Key::Win), ..Default::default() });
        sent(LWIN, true);
        assert_eq!(sent(0x56, true), Verdict { swallow: true, key: Some(Key::Clips), ..Default::default() });
        sent(0x56, false);
        assert_eq!(sent(LWIN, false), Verdict { swallow: true, ..Default::default() });
        // The next one is by hand again, and only the finger ends it.
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict { swallow: true, ..Default::default() });
        assert_eq!(m.step(LWIN, false, &ALL, 0, true), Verdict { swallow: true, ..Default::default() });
        assert_eq!(m.step(LWIN, false, &ALL, 0, false).key, Some(Key::Win));
    }
    #[test]
    fn stray_win_release_does_not_open_start() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, false)]);
        assert_eq!(v[0], Verdict::default());
    }
    #[test]
    fn win_held_for_long_is_still_win() {
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict { swallow: true, ..Default::default() });
        // Windows does not report it as held, since it was kept back. That says nothing about the finger.
        m.agree(VK_SPACE.0, Held { win: false, alt: false, shift: false, ctrl: false }, 2500);
        assert_eq!(m.step(VK_SPACE.0, true, &ALL, 2500, false), Verdict { swallow: true, replay: Some(LWIN), ..Default::default() });
        assert_eq!(m.step(VK_SPACE.0, false, &ALL, 2510, false), Verdict { swallow: true, ..Default::default() });
        assert_eq!(m.step(LWIN, false, &ALL, 2520, false), Verdict::default());
    }
    #[test]
    fn both_win_keys_held() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(LWIN, true), (VK_RWIN.0, true), (0x33, true), (VK_RWIN.0, false), (LWIN, false)]);
        assert_eq!(v[2].key, Some(Key::App(2, false)));
        assert!(v.iter().all(|v| v.swallow && !v.mask && v.replay.is_none()));
        assert_eq!(v[4].key, None);
        // The first is let go, and the shortcut goes on with the one that is still down.
        let v = run(&mut m, &ALL, &[(LWIN, true), (VK_RWIN.0, true), (LWIN, false), (0x45, true), (0x45, false), (VK_RWIN.0, false)]);
        assert_eq!((v[2].swallow, v[3].replay), (true, Some(VK_RWIN.0)));
        assert_eq!(v[5], Verdict::default());
    }
    #[test]
    fn windows_never_sees_win_alone() {
        for win in [LWIN, VK_RWIN.0] {
            let mut m = Machine::default();
            for _ in 0..3 {
                let v = run(&mut m, &ALL, &[(win, true), (win, true), (win, false)]);
                assert!(v.iter().all(|v| v.swallow && !v.mask && v.replay.is_none()));
                assert_eq!((v[0].key, v[1].key, v[2].key), (None, None, Some(Key::Win)));
            }
            // Even if this is turned off while the key is down.
            assert!(run(&mut m, &ALL, &[(win, true)])[0].swallow && run(&mut m, &On { win: false, ..ALL }, &[(win, false)])[0].swallow);
        }
    }
    #[test]
    fn shortcuts_while_win_is_kept_back() {
        let mut m = Machine::default();
        // Win+E goes to Windows, and so does the release of Win.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, replay: Some(LWIN), ..Default::default() });
        assert!(v[2].swallow, "it was let go already");
        assert_eq!(v[3], Verdict::default());
        // Win+3 is ours, and nothing opens afterwards.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!(v[1].key, Some(Key::App(2, false)));
        assert_eq!(v[3], Verdict { swallow: true, ..Default::default() });
        // Win+L; the release goes to the lock screen, and the next press counts again.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x4C, true)]);
        assert!(v[1].lock && v[1].swallow && v[1].replay.is_none());
        assert_eq!(run(&mut m, &ALL, &[(LWIN, true), (LWIN, false)])[1].key, Some(Key::Win));
    }
    #[test]
    fn shortcuts_that_windows_refuses() {
        let (left, up) = (VK_LEFT.0, VK_UP.0);
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(LWIN, true), (left, true)]);
        assert_eq!(v[1].replay, Some(LWIN));
        m.refused(LWIN);
        let v = run(&mut m, &ALL, &[(left, true), (left, false), (up, true)]);
        assert_eq!(v[0], Verdict { swallow: true, ..Default::default() }, "holding it neither types nor repeats");
        assert!(v[1].swallow);
        assert_eq!(v[2], Verdict { swallow: true, replay: Some(LWIN), ..Default::default() }, "Win is still down");
        m.refused(LWIN);
        let v = run(&mut m, &ALL, &[(up, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, ..Default::default() }, "Windows never saw it, and nothing opens");
        assert_eq!(run(&mut m, &ALL, &[(up, true)])[0], Verdict::default(), "just the arrow");
        assert_eq!(run(&mut m, &ALL, &[(LWIN, true), (LWIN, false)])[1].key, Some(Key::Win));
    }
    #[test]
    fn a_kept_key_is_not_down_for_ever() {
        let none = || Held { win: false, alt: false, shift: false, ctrl: false };
        let mut m = Machine::default();
        m.expire(LWIN, 100_000);
        m.step(LWIN, true, &ALL, 0, false);
        m.expire(0x33, 100_200);
        m.agree(0x33, none(), 100_200);
        assert_eq!(m.step(0x33, true, &ALL, 0, false).key, Some(Key::App(2, false)), "Windows does not know it, we do");
        m.expire(0x41, 109_000);
        m.agree(0x41, none(), 109_000);
        assert_eq!(m.step(0x41, true, &ALL, 0, false), Verdict::default(), "just the letter a");
        assert_eq!(m.step(LWIN, false, &ALL, 0, false), Verdict { swallow: true, ..Default::default() });
    }
    #[test]
    fn everything_off_changes_nothing() {
        let off = On { win: false, alt_tab: false, volume: false, clips: false, switching: false };
        let v = run(&mut Machine::default(), &off, &[(LWIN, true), (0x31, true), (0x56, true), (LWIN, false), (ALT, true), (TAB, true), (ALT, false), (VK_VOLUME_UP.0, true)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
}
