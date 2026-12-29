//! The languages of the keyboard: which there are, which one the window in front is typed into with, and changing it.
use crate::util::{hwnd, text};
use crate::Post;
use smooth_core::keyboard::{label, next, sign, writes_two_ways, Layout};
use std::ffi::CString;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const LAYOUTS: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub window: isize,
    pub layouts: Vec<Layout>,
    /// The one in use, always one of these.
    pub id: isize,
    /// What an input method is writing.
    pub sign: Option<&'static str>,
    /// The window cannot be told what to type with. That is so with programs that run as administrator.
    pub refused: bool,
}
impl Now {
    pub fn layout(&self) -> Option<&Layout> {
        self.layouts.iter().find(|l| l.id == self.id)
    }
}

/// The numbers of the layouts the user can choose from. Quick enough to ask at any time.
pub fn ids() -> Vec<isize> {
    let mut all = [HKL::default(); 64];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut all)) };
    all[..n.clamp(0, 64) as usize].iter().map(|k| k.0 as isize).collect()
}

type IcuDisplay = unsafe extern "C" fn(*const u8, *const u8, *mut u16, i32, *mut i32) -> i32;
fn icu(name: PCSTR) -> Option<IcuDisplay> {
    static DLL: OnceLock<Option<isize>> = OnceLock::new();
    let h = (*DLL.get_or_init(|| unsafe { LoadLibraryExW(w!("icu.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().map(|h| h.0 as isize) }))?;
    unsafe { GetProcAddress(HMODULE(h as _), name).map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, IcuDisplay>(f)) }
}

fn locale_tag(id: isize) -> String {
    let mut name = [0u16; 85];
    unsafe {
        if LCIDToLocaleName(id as u32 & 0xFFFF, Some(&mut name), 0) == 0 {
            return String::new();
        }
    }
    text(&name)
}

fn locale(id: isize, what: u32) -> String {
    let tag = locale_tag(id);
    if tag.is_empty() {
        return String::new();
    }
    let mut b = [0u16; 128];
    unsafe {
        if GetLocaleInfoEx(&HSTRING::from(tag), what, Some(&mut b)) == 0 {
            return String::new();
        }
    }
    text(&b)
}

fn icu_name(loc: &str, display: &str, alone: bool) -> Option<String> {
    if loc.is_empty() || display.is_empty() {
        return None;
    }
    let f = icu(if alone { s!("uloc_getDisplayLanguage") } else { s!("uloc_getDisplayName") })?;
    let (loc, display) = (CString::new(loc).ok()?, CString::new(display).ok()?);
    let (mut buf, mut err) = ([0u16; 128], 0i32);
    let n = unsafe { f(loc.as_ptr().cast(), display.as_ptr().cast(), buf.as_mut_ptr(), buf.len() as i32, &mut err) };
    if err > 0 || n <= 0 {
        return None;
    }
    let s = String::from_utf16_lossy(&buf[..(n as usize).min(buf.len())]);
    let mut chars = s.chars();
    Some(match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => s,
    })
}
/// The key in the registry that belongs to a layout. Its number holds the end of the name, or a number given to
/// further keyboards of a language, or it is the whole name of an older input method.
fn key(id: isize) -> Option<String> {
    let (id, which) = (id as u32, id as u32 >> 16);
    match which >> 12 {
        0xE => Some(format!("{id:08x}")),
        0xF => crate::util::reg_keys(HKEY_LOCAL_MACHINE, LAYOUTS)
            .into_iter()
            .find(|k| crate::util::reg_text(HKEY_LOCAL_MACHINE, &format!(r"{LAYOUTS}\{k}"), "Layout Id").and_then(|v| u32::from_str_radix(&v, 16).ok()) == Some(which & 0xFFF)),
        _ => Some(format!("{which:08x}")),
    }
}
/// What tells two keyboards of one language apart, like “Polish (214)”.
fn keyboard(id: isize) -> Option<String> {
    let path = format!(r"{LAYOUTS}\{}", key(id)?);
    let mut b = [0u16; 256];
    let translated = unsafe {
        let mut k = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(&path), None, KEY_READ, &mut k).ok().ok()?;
        let r = RegLoadMUIStringW(k, w!("Layout Display Name"), Some(PWSTR(b.as_mut_ptr())), size_of_val(&b) as u32, None, 0, None);
        let _ = RegCloseKey(k);
        r.is_ok()
    };
    if translated {
        Some(text(&b))
    } else {
        crate::util::reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Text")
    }
}
fn display_name(id: isize, alone: bool, ui_lang: &str) -> String {
    icu_name(&locale_tag(id), ui_lang, alone).unwrap_or_else(|| locale(id, if alone { LOCALE_SLOCALIZEDLANGUAGENAME } else { LOCALE_SLOCALIZEDDISPLAYNAME }))
}
fn list(ids: &[isize], ui_lang: &str) -> Vec<Layout> {
    let one = |id: isize| Layout { id, language: locale(id, LOCALE_SISO639LANGNAME), region: locale(id, LOCALE_SISO3166CTRYNAME), ..Default::default() };
    let mut all: Vec<Layout> = ids.iter().map(|i| one(*i)).collect();
    let named: Vec<(String, bool)> = all
        .iter()
        .map(|l| {
            let alone = all.iter().filter(|o| o.language == l.language).count() == 1;
            let twice = ids.iter().filter(|i| **i as u16 == l.id as u16).count() > 1;
            (display_name(l.id, alone, ui_lang), twice)
        })
        .collect();
    for (l, (name, twice)) in all.iter_mut().zip(named) {
        let keys = if twice || name.is_empty() { keyboard(l.id) } else { None };
        l.name = [Some(name).filter(|n| !n.is_empty()), keys].into_iter().flatten().collect::<Vec<_>>().join(", ");
        if l.language.is_empty() {
            // A language Windows has no code for.
            l.language = l.name.chars().take(2).collect();
        }
    }
    label(&mut all);
    all
}

/// The part of a window that is typed into, and the thread whose keyboard counts there.
fn typed_into(h: HWND) -> (HWND, u32) {
    unsafe {
        let thread = |w| GetWindowThreadProcessId(w, None);
        let own = thread(h);
        if own == 0 {
            // It is gone. Asked about no thread, Windows would tell about whatever is in front.
            return (h, 0);
        }
        if crate::wins::class(h) == "ConsoleWindowClass" {
            // Windows says that a console belongs to the program in it, which has no keyboard. Whoever draws it has one,
            // and the window of the input method is theirs.
            let ime = ImmGetDefaultIMEWnd(h);
            return (h, thread(if ime.is_invalid() { h } else { ime }));
        }
        // Apps from the Store have a frame that belongs to somebody else.
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let focus = GetGUIThreadInfo(own, &mut i).ok().map(|_| i.hwndFocus).filter(|f| !f.is_invalid() && *f != h);
        let to = focus.or_else(|| FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None).ok()).unwrap_or(h);
        (to, thread(to))
    }
}
fn layout(thread: u32) -> Option<isize> {
    let k = unsafe { GetKeyboardLayout(thread) };
    (thread != 0 && !k.is_invalid()).then_some(k.0 as isize)
}
/// Ask the input method of a window whether it is on, and how it writes. A program that hangs is not waited for.
fn mode(h: HWND) -> Option<(bool, u32)> {
    const OPEN: usize = 5;
    const MODE: usize = 1;
    unsafe {
        let ime = ImmGetDefaultIMEWnd(h);
        let ask = |what| {
            let mut answer = 0;
            let sent = SendMessageTimeoutW(ime, WM_IME_CONTROL, WPARAM(what), LPARAM(0), SMTO_ABORTIFHUNG, 100, Some(&mut answer));
            (sent.0 != 0).then_some(answer)
        };
        (!ime.is_invalid()).then_some(())?;
        Some((ask(OPEN)? != 0, ask(MODE)? as u32))
    }
}

/// Let a window type with another layout. False if it cannot be told.
fn choose(h: isize, to: isize) -> bool {
    let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
    let h = hwnd(h);
    unsafe {
        // A menu of ours may only just be giving the keyboard back.
        for _ in 0..20 {
            if GetForegroundWindow() == h {
                break;
            }
            wait(25);
        }
        let (part, thread) = typed_into(h);
        let ask = |w| PostMessageW(Some(w), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(to)).is_ok();
        if !ask(part) {
            return false;
        }
        wait(80);
        // Some fields keep the question to themselves.
        part == h || layout(thread) == Some(to) || ask(h)
    }
}

pub enum Ask {
    /// See what this window is typed into with, once it had time to change.
    Look(isize),
    Choose(isize, isize),
    /// The layout so many places further.
    Next(isize, i32),
}
/// Tells what the keyboard types, whenever it is asked and something is new. Sleeps in between, and ends with the sender.
pub fn start(post: Post<Now>) -> Sender<Ask> {
    // A change comes a moment after the keys for it, and with an input method a longer one.
    const LOOKS: [u64; 2] = [60, 240];
    let (tx, rx) = channel();
    crate::util::thread("keyboard", move || {
        let mut now = Now::default();
        let mut lang = "";
        let (mut window, mut looks) = (0, LOOKS.len());
        loop {
            let ask = match LOOKS.get(looks) {
                Some(ms) => rx.recv_timeout(Duration::from_millis(*ms)),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let mut new = now.clone();
            match ask {
                Err(RecvTimeoutError::Disconnected) => return,
                Ok(ask) => {
                    let (h, to) = match ask {
                        Ask::Look(h) => (h, None),
                        Ask::Choose(h, id) => (h, Some(id)),
                        Ask::Next(h, by) => (h, layout(typed_into(hwnd(h)).1).and_then(|now| next(&ids(), now, by))),
                    };
                    (window, looks) = (h, 0);
                    if let Some(id) = to {
                        new.refused = !choose(h, id);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    looks += 1;
                    new.refused = false;
                    let (part, thread) = typed_into(hwnd(window));
                    // Nothing for a window that is gone, so nobody is asked about it either.
                    if let Some(k) = layout(thread) {
                        let mut all = ids();
                        if !all.contains(&k) {
                            all.push(k);
                        }
                        let tag = smooth_core::i18n::tag();
                        if lang != tag || !new.layouts.iter().map(|l| l.id).eq(all.iter().copied()) {
                            lang = tag;
                            new.layouts = list(&all, tag);
                        }
                        let mode = if writes_two_ways(k) { mode(part) } else { None };
                        (new.window, new.id, new.sign) = (window, k, mode.and_then(|(on, bits)| sign(k, on, bits)));
                    }
                }
            }
            if new != now {
                now = new;
                post(now.clone());
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::id;
    #[test]
    fn languages_and_keyboards_have_names() {
        // Numbers are sign-extended; this is the international keyboard of the United States.
        let all = list(&[0x0409_0409, 0xF001_0409u32 as i32 as isize, 0x0415_0415], "en-US");
        assert_eq!(all.iter().map(|l| l.short.as_str()).collect::<Vec<_>>(), ["EN", "EN²", "PL"]);
        assert_eq!((all[2].language.as_str(), all[2].region.as_str()), ("pl", "PL"));
        assert!(!all[2].name.is_empty() && !all[2].name.contains(['(', ',']), "one word is enough for the only one: {}", all[2].name);
        assert!(all[0].name.contains(", ") && all[1].name.contains(", ") && all[0].name != all[1].name);
        if icu(s!("uloc_getDisplayLanguage")).is_some() {
            let names = |ui: &str, ids: &[isize]| list(ids, ui).into_iter().map(|l| l.name).collect::<Vec<_>>();
            assert_eq!(names("fa-IR", &[0x0409_0409, 0x0429_0429, 0x040C_040C, 0x0419_0419]), ["انگلیسی", "فارسی", "فرانسوی", "روسی"]);
            assert_eq!(names("de-DE", &[0x0409_0409, 0x0429_0429]), ["Englisch", "Persisch"]);
            assert_eq!(names("en-US", &[0x0409_0409, 0x0429_0429]), ["English", "Persian"]);
        }
    }
    #[test]
    fn every_kind_of_layout_is_found_in_the_registry() {
        assert_eq!(key(0x0415_0415).as_deref(), Some("00000415"));
        assert_eq!(key(0xF001_0409u32 as i32 as isize).as_deref(), Some("00020409"));
        assert_eq!(key(0xE001_0411u32 as i32 as isize).as_deref(), Some("e0010411"));
    }
    #[test]
    fn a_window_that_is_gone_says_nothing() {
        let (part, thread) = typed_into(hwnd(0x7FFF_FFF0));
        assert_eq!((id(part), thread, layout(thread)), (0x7FFF_FFF0, 0, None));
        assert!(!ids().is_empty());
    }
}
