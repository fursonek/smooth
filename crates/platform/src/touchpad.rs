//! Takes the touchpad gestures that have a counterpart here, and gives them back. `core/touchpad.rs` says which.
use crate::keys::{self, Key};
use crate::util::{data_dir, hwnd, reg_delete, reg_set_u32, reg_u32};
use crate::Post;
use smooth_core::store;
use smooth_core::touchpad::{plan, Move, Saved, Swipe, Values, Want, COUNT, VALUES};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad";

/// Explorer reads the registry only when it starts. This is how the settings of Windows tell it that something has changed.
/// Microsoft does not document it, so nothing is taken unless Explorer says that it holds what we have written.
#[interface("4214f6fa-eb36-4e2f-9ca2-23fdc1832df7")]
unsafe trait IMemory: IUnknown {
    fn changed(&self, id: u32) -> HRESULT;
    fn flag(&self, id: u32, out: *mut BOOL) -> HRESULT;
    fn number(&self, id: u32, out: *mut u32) -> HRESULT;
}
const SHELL: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
const MEMORY: GUID = GUID::from_u128(0x53660488_8855_460b_a9ab_5cfc6b5012ca);

fn memory() -> Option<IMemory> {
    unsafe { CoCreateInstance::<_, IServiceProvider>(&SHELL, None, CLSCTX_LOCAL_SERVER).and_then(|s| s.QueryService(&MEMORY)) }.ok()
}
fn held(m: &IMemory) -> Option<[u32; COUNT]> {
    let mut out = [0; COUNT];
    for (v, (_, id)) in out.iter_mut().zip(VALUES) {
        unsafe { m.number(id, v) }.ok().ok()?;
    }
    Some(out)
}
fn agrees(held: &[u32; COUNT], with: &Values) -> bool {
    held.iter().zip(with).all(|(h, w)| w.is_none_or(|w| w == *h))
}

fn note() -> PathBuf {
    data_dir().join("touchpad.json")
}
fn read() -> Values {
    VALUES.map(|(name, _)| reg_u32(HKEY_CURRENT_USER, KEY, name))
}
/// Write what is different, and let Explorer know.
fn write(to: &Values) -> bool {
    let now = read();
    let mut ok = true;
    let memory = memory();
    for (i, (name, id)) in VALUES.into_iter().enumerate().filter(|(i, _)| now[*i] != to[*i]) {
        match to[i] {
            Some(v) => ok &= reg_set_u32(HKEY_CURRENT_USER, KEY, name, v).is_ok(),
            None => reg_delete(HKEY_CURRENT_USER, KEY, name),
        }
        if let Some(m) = &memory {
            let _ = unsafe { m.changed(id) };
        }
    }
    ok
}

thread_local! {
    static WANT: Cell<Want> = const { Cell::new(Want { search: false, notes: false, switch: false }) };
    /// What was wanted and what was there when we last looked. The same again needs no answer: every one of our own changes
    /// comes back as news.
    static SEEN: Cell<Option<(Want, Values)>> = const { Cell::new(None) };
}

/// Take what is wanted and leave the rest. Asks Explorer, so on the thread for that.
fn settle() {
    let want = WANT.get();
    let now = read();
    if SEEN.get() == Some((want, now)) {
        return;
    }
    if !(want == Want::default() && !note().exists()) {
        restore();
        let took = take(want);
        keys::GESTURES.store(took, Relaxed);
        if !took {
            restore();
        }
    }
    SEEN.set(Some((want, read())));
}
fn take(want: Want) -> bool {
    let user = read();
    let Some(m) = memory() else { return false };
    // Another version of Windows may count differently. Then nothing is touched.
    let Some(ours) = held(&m).filter(|h| agrees(h, &user)).map(|h| plan(&h, want)) else { return false };
    if ours == Values::default() || store::save(&note(), &Saved { user, ours }).is_err() {
        return false;
    }
    // The first gesture may come before Explorer has answered.
    keys::GESTURES.store(true, Relaxed);
    write(&std::array::from_fn(|i| ours[i].or(user[i]))) && held(&m).is_some_and(|h| agrees(&h, &ours))
}

/// Which gestures are ours from now on.
pub fn want(w: Want) {
    crate::taskbar::ask(move || {
        WANT.set(w);
        settle();
    });
}
/// Something in the settings of Windows has changed, maybe a gesture.
pub fn look() {
    crate::taskbar::ask(settle);
}
/// Explorer has started. If it was not there before, nothing could be taken.
pub fn look_again() {
    crate::taskbar::ask(|| {
        if !keys::GESTURES.load(Relaxed) {
            SEEN.set(None);
            settle();
        }
    });
}
/// Give all of them back. `taskbar::finish` waits for it.
pub fn give_back() {
    want(Want::default());
}
/// Put back what was there before. Safe to call at any time, from any process, but it waits for Explorer.
pub fn restore() {
    if !note().exists() {
        return;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let saved: Saved = store::load(&note());
    if write(&saved.back(&read())) {
        let _ = std::fs::remove_file(note());
    }
}

/// A touchpad that is there: how to read its reports, and for each finger where it is found and how far it can go.
struct Pad {
    device: isize,
    data: Vec<u64>,
    fingers: Vec<(u16, i32, i32)>,
}
const GENERIC: u16 = 1;
const DIGITIZER: u16 = 0xD;
const TOUCHPAD: u16 = 5;
const X: u16 = 0x30;
const TIP: u16 = 0x42;
const CONTACTS: u16 = 0x54;

impl Pad {
    fn open(device: HANDLE) -> Option<Pad> {
        unsafe {
            let mut n = 0;
            GetRawInputDeviceInfoW(Some(device), RIDI_PREPARSEDDATA, None, &mut n);
            let mut data = vec![0u64; (n as usize).div_ceil(8)];
            if n == 0 || GetRawInputDeviceInfoW(Some(device), RIDI_PREPARSEDDATA, Some(data.as_mut_ptr() as _), &mut n) == u32::MAX {
                return None;
            }
            let p = PHIDP_PREPARSED_DATA(data.as_ptr() as isize);
            let mut caps = HIDP_CAPS::default();
            HidP_GetCaps(p, &mut caps).ok().ok()?;
            let mut n = caps.NumberInputValueCaps;
            let mut values = vec![HIDP_VALUE_CAPS::default(); n as usize];
            HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut n, p).ok().ok()?;
            values.truncate(n as usize);
            let usage = |c: &HIDP_VALUE_CAPS| if c.IsRange { c.Anonymous.Range.UsageMin } else { c.Anonymous.NotRange.Usage };
            let fingers = values.iter().filter(|c| c.UsagePage == GENERIC && usage(c) == X && c.LogicalMax > c.LogicalMin).map(|c| (c.LinkCollection, c.LogicalMin, c.LogicalMax)).collect();
            Some(Pad { device: device.0 as isize, data, fingers })
        }
    }
    fn report(&self, r: &mut [u8], swipe: &mut Swipe) -> Option<Move> {
        let p = PHIDP_PREPARSED_DATA(self.data.as_ptr() as isize);
        unsafe {
            let mut count = 0;
            let _ = HidP_GetUsageValue(HidP_Input, DIGITIZER, None, CONTACTS, &mut count, p, r);
            let contacts = self.fingers.iter().filter_map(|&(link, min, max)| {
                let mut x = 0;
                HidP_GetUsageValue(HidP_Input, GENERIC, Some(link), X, &mut x, p, r).ok().ok()?;
                let (mut on, mut n) = ([0; 8], 8);
                let touches = HidP_GetUsages(HidP_Input, DIGITIZER, Some(link), on.as_mut_ptr(), &mut n, p, r).is_ok() && on[..n as usize].contains(&TIP);
                Some((touches, (x as i32 - min) as f32 / (max - min) as f32))
            });
            swipe.report(count, contacts)
        }
    }
}

/// A touchpad says something all the time while a finger is on it. After that long without a word they are gone.
const QUIET: u32 = 250;

/// The switcher is open because of a swipe. Go on as the fingers do, until they leave. Only then does anybody listen to the touchpad.
pub fn follow(post: Post<Key>) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Relaxed) {
        return;
    }
    crate::util::thread("swipe", move || {
        let _ = listen(&post);
        if keys::SWIPING.load(Relaxed) {
            post(Key::SwitchDone);
        }
        BUSY.store(false, Relaxed);
    });
}
fn listen(post: &Post<Key>) -> Result<()> {
    unsafe {
        let h = CreateWindowExW(Default::default(), w!("STATIC"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None)?;
        let register = |flags, to| RegisterRawInputDevices(&[RAWINPUTDEVICE { usUsagePage: DIGITIZER, usUsage: TOUCHPAD, dwFlags: flags, hwndTarget: to }], size_of::<RAWINPUTDEVICE>() as u32);
        let done = register(RIDEV_INPUTSINK, h).map(|()| {
            SetTimer(Some(h), 1, QUIET, None);
            let (mut pad, mut swipe, mut m) = (None, Swipe::default(), MSG::default());
            while GetMessageW(&mut m, None, 0, 0).as_bool() && m.message != WM_TIMER && keys::SWIPING.load(Relaxed) {
                if m.message == WM_INPUT {
                    SetTimer(Some(h), 1, QUIET, None);
                    match input(HRAWINPUT(m.lParam.0 as _), &mut pad, &mut swipe) {
                        Some(Move::Step(back)) if keys::SWIPING.load(Relaxed) => post(Key::Switch(back)),
                        Some(Move::Lift) => break,
                        _ => {}
                    }
                }
                DispatchMessageW(&m);
            }
            let _ = register(RIDEV_REMOVE, HWND::default());
        });
        let _ = DestroyWindow(hwnd(h.0 as isize));
        done
    }
}
unsafe fn input(from: HRAWINPUT, pad: &mut Option<Pad>, swipe: &mut Swipe) -> Option<Move> {
    unsafe {
        let head = size_of::<RAWINPUTHEADER>();
        let mut n = 0;
        GetRawInputData(from, RID_INPUT, None, &mut n, head as u32);
        let mut b = vec![0u64; (n as usize).div_ceil(8)];
        if (n as usize) < head + 8 || GetRawInputData(from, RID_INPUT, Some(b.as_mut_ptr() as _), &mut n, head as u32) == u32::MAX {
            return None;
        }
        let at = b.as_mut_ptr() as *mut u8;
        let h = &*(at as *const RAWINPUTHEADER);
        // The size of a report and how many there are, then the reports.
        let [size, count] = *(at.add(head) as *const [u32; 2]);
        let (size, all) = (size as usize, size as usize * count as usize);
        if h.dwType != RIM_TYPEHID.0 || size == 0 || head + 8 + all > n as usize {
            return None;
        }
        if pad.as_ref().is_none_or(|p| p.device != h.hDevice.0 as isize) {
            *pad = Pad::open(h.hDevice);
        }
        let pad = pad.as_ref()?;
        let reports = std::slice::from_raw_parts_mut(at.add(head + 8), all);
        reports.chunks_exact_mut(size).fold(None, |last, r| pad.report(r, swipe).or(last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "changes the gestures of the touchpad for a moment"]
    fn explorer_counts_the_way_we_do() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let user = read();
        // Something else in each, but nothing that Windows does not know.
        let other: Values = std::array::from_fn(|i| {
            Some(match i % 12 {
                _ if VALUES[i].0.ends_with("KeyParams") => 0xA0 + i as u32,
                n @ (0 | 1) => (1 + n + i / 12 * 2) as u32,
                3 => 1 + i as u32 / 12,
                _ => i as u32 / 2,
            })
        });
        write(&other);
        let there = memory().and_then(|m| held(&m));
        write(&user);
        assert_eq!(there.map(|h| h.map(Some)), Some(other));
        assert_eq!(read(), user);
    }
}
