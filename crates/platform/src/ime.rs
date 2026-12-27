//! input methods: the ones set up, the one in use and its mode
//!
//! Windows announces a switch only to programs that load every input method into themselves, so this one looks when it is told that something may have changed
use crate::util::{language_name, reg_keys, reg_text, text};
use crate::Post;
use smooth_core::ime::{self, Id, Input, Keyboard, Method, Mode};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SNATIVELANGUAGENAME};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    /// something may have changed (true: a text field of the shell has the keyboard)
    Look(bool),
    /// read the list again, too
    List,
    /// switch to it (true: once a panel of the shell has given the keyboard back)
    Use(Id, bool),
    /// write signs of the language (true) or letters (false)
    Native(bool),
}

/// how long programs take to follow a switch, in milliseconds (most, slow ones)
const FOLLOW: [u64; 2] = [60, 300];
/// how long a program may think about its mode
const PATIENCE: u32 = 100;
// Not in the headers for programs, but every version of Windows answers them
const GET_CONVERSION: u32 = 1;
const GET_OPEN: u32 = 5;

/// watch the input method, report every change of it
pub fn start(post: Post<Input>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("input method", move || {
        let Ok(windows) = Profiles::open() else { return };
        let mut input = Input::default();
        let mut last = None;
        let mut seen = None;
        let (mut ours, mut listed) = (false, false);
        // Next look at the end
        let mut looks = vec![Instant::now()];
        loop {
            let next = match looks.last() {
                Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(Cmd::Look(own)) => ours = own,
                Ok(Cmd::List) => listed = false,
                Ok(Cmd::Use(id, wait)) => {
                    if wait {
                        program();
                    }
                    windows.activate(&id);
                }
                Ok(Cmd::Native(on)) => {
                    if let Some((h, lang)) = program().zip(input.method().map(|m| m.id.lang)) {
                        write_native(h, lang, on);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    looks.pop();
                    let before = input.method().map(|m| m.id);
                    let active = windows.active();
                    // One that is not in the list has been set up since
                    if !listed || active != seen && !input.methods.iter().any(|m| Some(m.id) == active) {
                        input.methods = windows.list();
                    }
                    (listed, seen) = (true, active);
                    // A panel of the shell has no mode of its own: the program below comes back with the one it had
                    let front = focus().filter(|(_, own)| ours || !own).map(|(h, _)| h);
                    input.current = ime::current(&input.methods, active, front.and_then(language));
                    if front.is_some() || input.method().map(|m| m.id) != before {
                        input.mode = front.and_then(mode);
                    }
                    if last.as_ref() != Some(&input) {
                        last = Some(input.clone());
                        post(input.clone());
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let now = Instant::now();
            looks = FOLLOW.iter().rev().map(|ms| now + Duration::from_millis(*ms)).collect();
        }
    });
    tx
}

/// window with the keyboard and whether it is one of ours
fn focus() -> Option<(HWND, bool)> {
    unsafe {
        let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let _ = GetGUIThreadInfo(0, &mut g);
        let h = [g.hwndFocus, g.hwndActive, GetForegroundWindow()].into_iter().find(|h| !h.is_invalid())?;
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        Some((h, pid == GetCurrentProcessId()))
    }
}
/// window of a program with the keyboard (waits until the panel of the shell has given it back)
fn program() -> Option<HWND> {
    for _ in 0..20 {
        if let Some((h, false)) = focus() {
            // Its text field needs a little longer, or it keeps the mode of the method before (60 ms were enough)
            std::thread::sleep(Duration::from_millis(150));
            return Some(h);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    None
}

/// language a window types in
fn language(h: HWND) -> Option<u16> {
    // A console belongs to the program in it, and that has no keyboard of its own
    if crate::wins::class(h) == "ConsoleWindowClass" {
        return None;
    }
    let layout = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(h, None)) };
    Some(layout.0 as usize as u16).filter(|l| *l != 0)
}
/// None: the window does not answer, like those of an administrator
fn mode(h: HWND) -> Option<Mode> {
    Some(Mode { open: ask(h, GET_OPEN, 0)? != 0, conversion: ask(h, GET_CONVERSION, 0)? as u32 })
}
/// ask the input method of a window, or tell it something
fn ask(h: HWND, what: u32, value: u32) -> Option<usize> {
    unsafe {
        let ime = ImmGetDefaultIMEWnd(h);
        if ime.is_invalid() {
            return None;
        }
        let mut answer = 0;
        let sent = SendMessageTimeoutW(ime, WM_IME_CONTROL, WPARAM(what as usize), LPARAM(value as isize), SMTO_ABORTIFHUNG, PATIENCE, Some(&mut answer));
        (sent.0 != 0).then_some(answer)
    }
}
fn write_native(h: HWND, lang: u16, on: bool) {
    ask(h, IMC_SETOPENSTATUS, on as u32);
    if let Some(m) = mode(h).filter(|m| on && !m.native()) {
        // Microsoft Pinyin keeps its letters when it is only switched on
        ask(h, IMC_SETCONVERSIONMODE, m.to_native(lang));
    }
}

/// input methods as Windows keeps them
struct Profiles {
    all: ITfInputProcessorProfileMgr,
    names: ITfInputProcessorProfiles,
}
impl Profiles {
    fn open() -> Result<Self> {
        let all: ITfInputProcessorProfileMgr = unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)? };
        Ok(Self { names: all.cast()?, all })
    }
    /// enabled methods, in the order the user has put them
    fn list(&self) -> Vec<Method> {
        let mut out = vec![];
        let Ok(all) = (unsafe { self.all.EnumProfiles(0) }) else { return out };
        loop {
            let (mut p, mut n) = ([TF_INPUTPROCESSORPROFILE::default()], 0);
            if unsafe { all.Next(&mut p, &mut n) }.is_err() || n == 0 {
                return out;
            }
            let p = &p[0];
            let on = p.dwFlags & (TF_IPP_FLAG_ENABLED | TF_IPP_FLAG_SUBSTITUTEDBYINPUTPROCESSOR) == TF_IPP_FLAG_ENABLED;
            // Speech and handwriting are listed as well
            if on && (p.dwProfileType == TF_PROFILETYPE_KEYBOARDLAYOUT || p.catid == GUID_TFCAT_TIP_KEYBOARD) {
                out.push(self.describe(p));
            }
        }
    }
    fn describe(&self, p: &TF_INPUTPROCESSORPROFILE) -> Method {
        let id = id(p);
        let tag = language_name(id.lang);
        let name = if id.kind == TF_PROFILETYPE_KEYBOARDLAYOUT {
            keyboard_name(id.layout)
        } else {
            unsafe { self.names.GetLanguageProfileDescription(&p.clsid, p.langid, &p.guidProfile) }.ok().map(|n| n.to_string())
        };
        let language = native_name(&tag);
        Method { id, name: name.filter(|n| !n.is_empty()).unwrap_or_else(|| language.clone()), tag, language }
    }
    fn active(&self) -> Option<Id> {
        let mut p = TF_INPUTPROCESSORPROFILE::default();
        unsafe { self.all.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut p) }.ok()?;
        Some(id(&p))
    }
    /// switch every program to this one, as Win+Space does
    fn activate(&self, id: &Id) {
        let (class, profile) = (GUID::from_u128(id.class), GUID::from_u128(id.profile));
        let r = unsafe { self.all.ActivateProfile(id.kind, id.lang, &class, &profile, HKL(id.layout as _), TF_IPPMF_FORSESSION | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE) };
        if let Err(e) = r {
            eprintln!("cannot switch the input method: {e}");
        }
    }
}
fn id(p: &TF_INPUTPROCESSORPROFILE) -> Id {
    Id { kind: p.dwProfileType, lang: p.langid, class: p.clsid.to_u128(), profile: p.guidProfile.to_u128(), layout: p.hkl.0 as usize }
}

/// name of a language in that language (`日本語` for `ja-JP`)
fn native_name(tag: &str) -> String {
    let mut name = [0u16; 128];
    unsafe { GetLocaleInfoEx(&HSTRING::from(tag), LOCALE_SNATIVELANGUAGENAME, Some(&mut name)) };
    text(&name)
}
/// name of a plain keyboard, as the settings of Windows have it
fn keyboard_name(layout: usize) -> Option<String> {
    const ALL: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";
    let path = match ime::keyboard(layout) {
        Keyboard::Key(n) => format!(r"{ALL}\{n:08x}"),
        Keyboard::Variant(n) => {
            let has = |k: &String| reg_text(HKEY_LOCAL_MACHINE, &format!(r"{ALL}\{k}"), "Layout Id").is_some_and(|v| u16::from_str_radix(&v, 16) == Ok(n));
            format!(r"{ALL}\{}", reg_keys(HKEY_LOCAL_MACHINE, ALL).into_iter().find(has)?)
        }
    };
    let translated = reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Display Name").and_then(|name| {
        let mut b = [0u16; 128];
        unsafe { SHLoadIndirectString(&HSTRING::from(name), &mut b, None) }.ok()?;
        Some(text(&b))
    });
    translated.or_else(|| reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Text"))
}
