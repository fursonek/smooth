//! The languages of the keyboard: which there are, which one the window in front is typed into with, and changing it.
use crate::util::{hwnd, text};
use crate::Post;
use smooth_core::keyboard::{label, next, sign, writes_two_ways, Layout};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::TextServices::*;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Profile {
    id: isize,
    profile_type: u32,
    langid: u16,
    clsid: GUID,
    guid_profile: GUID,
    hkl: HKL,
}

fn tip_id(langid: u16, clsid: &GUID, guid_profile: &GUID) -> isize {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in clsid.to_u128().to_le_bytes().into_iter().chain(guid_profile.to_u128().to_le_bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    // Keep the low 16 bits equal to `langid` so `writes_two_ways` and `sign` work unchanged.
    (((h << 16) & 0x3FFF_FFFF_FFFF_0000) | 0x4000_0000_0000_0000 | u64::from(langid)) as isize
}

fn fmt_guid(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7]
    )
}

fn profile_key(p: &TF_INPUTPROCESSORPROFILE) -> String {
    if p.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
        format!("{:04x}:{{{}}}{{{}}}", p.langid, fmt_guid(&p.clsid), fmt_guid(&p.guidProfile))
    } else {
        let layout_id = (p.hkl.0 as usize >> 16) as u32 & 0xFFFF;
        format!("{:04x}:{:08x}", p.langid, layout_id)
    }
}

/// Order of enabled input methods from `HKCU\Control Panel\International\User Profile`, matching Windows's Win+Space list.
fn user_profile_order() -> Vec<String> {
    let base = r"Control Panel\International\User Profile";
    let mut langs = vec![];
    unsafe {
        let mut hk = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(base), None, KEY_READ, &mut hk).is_ok() {
            let mut len = 0u32;
            let mut ty = REG_NONE;
            if RegQueryValueExW(hk, w!("Languages"), None, Some(&mut ty), None, Some(&mut len)).is_ok() && len > 0 {
                let mut buf = vec![0u16; (len as usize).div_ceil(2)];
                if RegQueryValueExW(hk, w!("Languages"), None, Some(&mut ty), Some(buf.as_mut_ptr().cast()), Some(&mut len)).is_ok() {
                    for s in buf.split(|&c| c == 0) {
                        if !s.is_empty() {
                            langs.push(String::from_utf16_lossy(s));
                        }
                    }
                }
            }
            let _ = RegCloseKey(hk);
        }
    }
    let mut out = vec![];
    for lang in langs {
        let sub = format!(r"{base}\{lang}");
        let mut pairs: Vec<(u32, String)> = vec![];
        unsafe {
            let mut hk = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(&sub), None, KEY_READ, &mut hk).is_ok() {
                let mut idx = 0u32;
                loop {
                    let mut name = [0u16; 256];
                    let mut nlen = name.len() as u32;
                    let mut val = 0u32;
                    let mut vlen = size_of::<u32>() as u32;
                    let mut ty = REG_NONE;
                    let err = RegEnumValueW(hk, idx, Some(PWSTR(name.as_mut_ptr())), &mut nlen, None, Some(&mut ty.0), Some((&mut val as *mut u32).cast()), Some(&mut vlen));
                    if err != ERROR_SUCCESS {
                        break;
                    }
                    idx += 1;
                    let key_name = String::from_utf16_lossy(&name[..nlen as usize]);
                    if ty == REG_DWORD && key_name.contains(':') {
                        pairs.push((val, key_name.to_lowercase()));
                    }
                }
                let _ = RegCloseKey(hk);
            }
        }
        pairs.sort_by_key(|(ord, _)| *ord);
        out.extend(pairs.into_iter().map(|(_, k)| k));
    }
    out
}

/// Read the native `IconFile` and `IconIndex` for a TSF TIP from `HKLM\SOFTWARE\Microsoft\CTF\TIP\...`.
fn tip_icon_key(langid: u16, clsid: &GUID, guid_profile: &GUID) -> String {
    let path = format!(r"SOFTWARE\Microsoft\CTF\TIP\{{{}}}\LanguageProfile\0x0000{:04X}\{{{}}}", fmt_guid(clsid).to_uppercase(), langid, fmt_guid(guid_profile).to_uppercase());
    let Some(raw) = crate::util::reg_text(HKEY_LOCAL_MACHINE, &path, "IconFile").filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let mut buf = vec![0u16; 1024];
    unsafe { ExpandEnvironmentStringsW(&HSTRING::from(&raw), Some(&mut buf)) };
    let file = text(&buf);
    if file.is_empty() {
        return String::new();
    }
    let idx = crate::util::reg_u32(HKEY_LOCAL_MACHINE, &path, "IconIndex").unwrap_or(0) as i32;
    format!("ime:{file},{idx}")
}

/// Enumerate all enabled Windows TSF input profiles (both TIPs like Sogou/MS Pinyin and plain keyboard layouts).
fn tsf_profiles(mgr: &ITfInputProcessorProfileMgr, profs: &ITfInputProcessorProfiles) -> Vec<(Profile, Layout)> {
    let Ok(en) = (unsafe { mgr.EnumProfiles(0) }) else { return vec![] };
    let order = user_profile_order();
    let mut raw: Vec<(usize, Profile, Layout)> = vec![];
    let mut seen: Vec<isize> = vec![];
    loop {
        let mut batch = [TF_INPUTPROCESSORPROFILE::default(); 8];
        let mut got = 0u32;
        if unsafe { en.Next(&mut batch, &mut got) }.is_err() || got == 0 {
            break;
        }
        for p in &batch[..got as usize] {
            if p.dwFlags & TF_IPP_FLAG_ENABLED == 0 || p.langid == 0 {
                continue;
            }
            if p.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR && p.catid != GUID_TFCAT_TIP_KEYBOARD {
                continue;
            }
            if p.dwProfileType != TF_PROFILETYPE_INPUTPROCESSOR && p.dwProfileType != TF_PROFILETYPE_KEYBOARDLAYOUT {
                continue;
            }
            let id = if p.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
                tip_id(p.langid, &p.clsid, &p.guidProfile)
            } else {
                p.hkl.0 as isize
            };
            if id == 0 || seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let mut l = Layout { id, language: locale(p.langid as isize, LOCALE_SISO639LANGNAME), region: locale(p.langid as isize, LOCALE_SISO3166CTRYNAME), ..Default::default() };
            if p.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
                let desc = unsafe { profs.GetLanguageProfileDescription(&p.clsid, p.langid, &p.guidProfile) }.ok().map(|b| b.to_string()).unwrap_or_default();
                l.name = if !desc.is_empty() { desc } else { locale(p.langid as isize, LOCALE_SLOCALIZEDDISPLAYNAME) };
                l.icon_key = tip_icon_key(p.langid, &p.clsid, &p.guidProfile);
            } else {
                let lang_name = locale(p.langid as isize, LOCALE_SLOCALIZEDDISPLAYNAME);
                let kb = keyboard(id);
                l.name = [Some(lang_name).filter(|s| !s.is_empty()), kb].into_iter().flatten().collect::<Vec<_>>().join(", ");
            }
            if l.language.is_empty() {
                l.language = l.name.chars().take(2).collect();
            }
            let pk = profile_key(p);
            let rank = order.iter().position(|k| *k == pk).unwrap_or(usize::MAX);
            raw.push((rank, Profile { id, profile_type: p.dwProfileType, langid: p.langid, clsid: p.clsid, guid_profile: p.guidProfile, hkl: p.hkl }, l));
        }
    }
    raw.sort_by_key(|(rank, _, _)| *rank);
    let mut layouts: Vec<Layout> = raw.iter().map(|(_, _, l)| l.clone()).collect();
    label(&mut layouts);
    raw.into_iter().zip(layouts).map(|((_, p, _), l)| (p, l)).collect()
}

fn active_tsf_id(mgr: &ITfInputProcessorProfileMgr, profiles: &[Profile], fallback_hkl: isize) -> isize {
    let lang = fallback_hkl as u16;
    let mut active = TF_INPUTPROCESSORPROFILE::default();
    if unsafe { mgr.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut active) }.is_ok() && active.langid == lang {
        if let Some(p) = profiles.iter().find(|p| {
            p.profile_type == active.dwProfileType
                && p.langid == active.langid
                && (p.profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT || (p.clsid == active.clsid && p.guid_profile == active.guidProfile))
        }) {
            return p.id;
        }
    }
    profiles.iter().find(|p| p.id == fallback_hkl || p.langid == lang).map_or(fallback_hkl, |p| p.id)
}

fn choose_profile(h: isize, to: isize, mgr: Option<&ITfInputProcessorProfileMgr>, profiles: &[Profile]) -> bool {
    if let (Some(mgr), Some(p)) = (mgr, profiles.iter().find(|p| p.id == to)) {
        // Wait briefly for the target app to regain foreground focus after our panel closes.
        let target = hwnd(h);
        if h != 0 {
            for _ in 0..16 {
                if unsafe { GetForegroundWindow() } == target {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let flags = TF_IPPMF_FORSESSION | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE;
        let (clsid, guid_profile, hkl) = if p.profile_type == TF_PROFILETYPE_INPUTPROCESSOR {
            // Microsoft TSF requires HKL to be NULL when activating a text service profile.
            (p.clsid, p.guid_profile, HKL::default())
        } else {
            (GUID::zeroed(), GUID::zeroed(), p.hkl)
        };
        let ok = unsafe { mgr.ActivateProfile(p.profile_type, p.langid, &clsid, &guid_profile, hkl, flags) }.is_ok();
        if ok {
            if p.profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT && !p.hkl.is_invalid() && h != 0 {
                let (part, thread) = typed_into(target);
                if layout(thread) != Some(p.hkl.0 as isize) {
                    let _ = unsafe { PostMessageW(Some(part), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(p.hkl.0 as isize)) };
                }
            }
            return true;
        }
        if p.profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT && !p.hkl.is_invalid() {
            return choose(h, p.hkl.0 as isize);
        }
        return false;
    }
    choose(h, to)
}

/// The numbers of the layouts the user can choose from. Quick enough to ask at any time.
pub fn ids() -> Vec<isize> {
    let mut all = [HKL::default(); 64];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut all)) };
    all[..n.clamp(0, 64) as usize].iter().map(|k| k.0 as isize).collect()
}

fn locale(id: isize, what: u32) -> String {
    let (mut name, mut b) = ([0u16; 85], [0u16; 128]);
    unsafe {
        if LCIDToLocaleName(id as u32 & 0xFFFF, Some(&mut name), 0) == 0 || GetLocaleInfoEx(PCWSTR(name.as_ptr()), what, Some(&mut b)) == 0 {
            return String::new();
        }
    }
    text(&b)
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
fn list(ids: &[isize]) -> Vec<Layout> {
    let one = |id: isize| Layout { id, language: locale(id, LOCALE_SISO639LANGNAME), region: locale(id, LOCALE_SISO3166CTRYNAME), ..Default::default() };
    let mut all: Vec<Layout> = ids.iter().map(|i| one(*i)).collect();
    let named: Vec<(String, bool)> = all
        .iter()
        .map(|l| {
            let alone = all.iter().filter(|o| o.language == l.language).count() == 1;
            let twice = ids.iter().filter(|i| **i as u16 == l.id as u16).count() > 1;
            (locale(l.id, if alone { LOCALE_SLOCALIZEDLANGUAGENAME } else { LOCALE_SLOCALIZEDDISPLAYNAME }), twice)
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
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let tsf_mgr: Option<ITfInputProcessorProfileMgr> = unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER).ok() };
        let tsf_profs: Option<ITfInputProcessorProfiles> = tsf_mgr.as_ref().and_then(|m| m.cast().ok());
        let mut profiles: Vec<Profile> = vec![];
        let mut now = Now::default();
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
                        Ask::Next(h, by) => {
                            let next_id = if !profiles.is_empty() {
                                let ids_list: Vec<isize> = profiles.iter().map(|p| p.id).collect();
                                let cur = layout(typed_into(hwnd(h)).1)
                                    .map(|k| tsf_mgr.as_ref().map_or(k, |m| active_tsf_id(m, &profiles, k)))
                                    .unwrap_or(now.id);
                                next(&ids_list, cur, by)
                            } else {
                                layout(typed_into(hwnd(h)).1).and_then(|now| next(&ids(), now, by))
                            };
                            (h, next_id)
                        }
                    };
                    (window, looks) = (h, 0);
                    if let Some(id) = to {
                        new.refused = !choose_profile(h, id, tsf_mgr.as_ref(), &profiles);
                        if !new.refused {
                            new.id = id;
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    looks += 1;
                    new.refused = false;
                    let (part, thread) = typed_into(hwnd(window));
                    // Nothing for a window that is gone, so nobody is asked about it either.
                    if let Some(k) = layout(thread) {
                        if let (Some(mgr), Some(profs)) = (tsf_mgr.as_ref(), tsf_profs.as_ref()) {
                            let tsf = tsf_profiles(mgr, profs);
                            if !tsf.is_empty() {
                                profiles = tsf.iter().map(|(p, _)| *p).collect();
                                let layouts: Vec<Layout> = tsf.into_iter().map(|(_, l)| l).collect();
                                if new.layouts != layouts {
                                    new.layouts = layouts;
                                }
                                let active_id = active_tsf_id(mgr, &profiles, k);
                                let mode = if writes_two_ways(active_id) { mode(part) } else { None };
                                (new.window, new.id, new.sign) = (window, active_id, mode.and_then(|(on, bits)| sign(active_id, on, bits)));
                            } else {
                                profiles.clear();
                                let mut all = ids();
                                if !all.contains(&k) {
                                    all.push(k);
                                }
                                if !new.layouts.iter().map(|l| l.id).eq(all.iter().copied()) {
                                    new.layouts = list(&all);
                                }
                                let mode = if writes_two_ways(k) { mode(part) } else { None };
                                (new.window, new.id, new.sign) = (window, k, mode.and_then(|(on, bits)| sign(k, on, bits)));
                            }
                        } else {
                            let mut all = ids();
                            if !all.contains(&k) {
                                all.push(k);
                            }
                            if !new.layouts.iter().map(|l| l.id).eq(all.iter().copied()) {
                                new.layouts = list(&all);
                            }
                            let mode = if writes_two_ways(k) { mode(part) } else { None };
                            (new.window, new.id, new.sign) = (window, k, mode.and_then(|(on, bits)| sign(k, on, bits)));
                        }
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
        let all = list(&[0x0409_0409, 0xF001_0409u32 as i32 as isize, 0x0415_0415]);
        assert_eq!(all.iter().map(|l| l.short.as_str()).collect::<Vec<_>>(), ["EN", "EN²", "PL"]);
        assert_eq!((all[2].language.as_str(), all[2].region.as_str()), ("pl", "PL"));
        assert!(!all[2].name.is_empty() && !all[2].name.contains(['(', ',']), "one word is enough for the only one: {}", all[2].name);
        assert!(all[0].name.contains(", ") && all[1].name.contains(", ") && all[0].name != all[1].name);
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
    #[test]
    fn tsf_enumerates_enabled_profiles() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let mgr: ITfInputProcessorProfileMgr = unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER).unwrap() };
        let profs: ITfInputProcessorProfiles = mgr.cast().unwrap();
        let all = tsf_profiles(&mgr, &profs);
        assert!(!all.is_empty());
        assert!(all.iter().all(|(p, _)| p.langid != 0));
    }
}
