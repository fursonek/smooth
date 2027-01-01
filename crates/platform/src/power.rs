//! Battery, power modes and plans, screen brightness.
use crate::Post;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use windows::core::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemServices::{GUID_POWERSCHEME_PERSONALITY, NO_SUBGROUP_GUID};
use windows::Win32::System::IO::DeviceIoControl;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub plugged: bool,
    pub saver: bool,
    pub minutes: Option<u32>,
}
pub fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    // 128: no battery; 255: unknown.
    (s.BatteryFlag & 128 == 0 && s.BatteryFlag != 255 && s.BatteryLifePercent <= 100).then_some(Battery {
        percent: s.BatteryLifePercent,
        charging: s.BatteryFlag & 8 != 0,
        plugged: s.ACLineStatus == 1,
        saver: s.SystemStatusFlag == 1,
        minutes: (s.BatteryLifeTime != u32::MAX).then_some(s.BatteryLifeTime / 60),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Efficiency,
    Balanced,
    Performance,
}
const EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const BETTER: GUID = GUID::from_u128(0x3af9b8d9_7c97_431d_ad78_34a8bfea439f);
const BEST: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

fn powrprof(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    static DLL: OnceLock<Option<isize>> = OnceLock::new();
    let h = (*DLL.get_or_init(|| unsafe { LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().map(|h| h.0 as isize) }))?;
    unsafe { GetProcAddress(HMODULE(h as _), name) }
}
type Read = unsafe extern "system" fn(*mut GUID) -> u32;
type Write = unsafe extern "system" fn(*const GUID) -> u32;
/// What reads and writes the mode, belonging together. Newer versions of Windows remember one for the mains and one for
/// the battery, and what is in effect may be another: reading that would undo every choice in the interface.
fn modes() -> Option<(Read, Write)> {
    let own = match ac_plugged().unwrap_or(true) {
        true => (s!("PowerGetUserConfiguredACPowerMode"), s!("PowerSetUserConfiguredACPowerMode")),
        false => (s!("PowerGetUserConfiguredDCPowerMode"), s!("PowerSetUserConfiguredDCPowerMode")),
    };
    let set = s!("PowerSetActiveOverlayScheme");
    [own, (s!("PowerGetActualOverlayScheme"), set), (s!("PowerGetEffectiveOverlayScheme"), set)].into_iter().find_map(|(get, set)| unsafe {
        Some((std::mem::transmute::<unsafe extern "system" fn() -> isize, Read>(powrprof(get)?), std::mem::transmute::<unsafe extern "system" fn() -> isize, Write>(powrprof(set)?)))
    })
}
/// The slider in Windows' power settings. `None` when the current plan has no modes.
pub fn mode() -> Option<Mode> {
    let mut g = GUID::zeroed();
    (active_plan().is_none_or(|p| has_modes(&p)) && unsafe { modes()?.0(&mut g) } == 0).then_some(match g {
        EFFICIENCY => Mode::Efficiency,
        BEST | BETTER => Mode::Performance,
        _ => Mode::Balanced,
    })
}
fn set_mode(m: Mode) {
    let g = match m {
        Mode::Efficiency => EFFICIENCY,
        Mode::Balanced => GUID::zeroed(),
        Mode::Performance => BEST,
    };
    if let Some((_, write)) = modes() {
        unsafe { write(&g) };
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub id: u128,
    pub name: String,
    pub active: bool,
}
fn active_plan() -> Option<GUID> {
    unsafe {
        let mut p = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut p).is_err() || p.is_null() {
            return None;
        }
        let g = *p;
        let _ = LocalFree(Some(HLOCAL(p as _)));
        Some(g)
    }
}
/// Every plan is of one of three kinds, also those of its maker: saving, fast or balanced. Only the last has modes, but
/// asked for the mode of another one Windows says "balanced".
fn has_modes(plan: &GUID) -> bool {
    let mut kind = 2;
    let _ = unsafe { PowerReadACValueIndex(None, Some(plan), Some(&NO_SUBGROUP_GUID), Some(&GUID_POWERSCHEME_PERSONALITY), &mut kind) };
    kind == 2
}
pub fn plans() -> Vec<Plan> {
    unsafe {
        let active = active_plan();
        let mut out = vec![];
        for i in 0.. {
            let (mut g, mut n) = (GUID::zeroed(), 16u32);
            if PowerEnumerate(None, None, None, ACCESS_SCHEME, i, Some(&mut g as *mut _ as _), &mut n).is_err() {
                break;
            }
            let (mut b, mut n) = ([0u16; 256], 512u32);
            if PowerReadFriendlyName(None, Some(&g), None, None, Some(b.as_mut_ptr() as _), &mut n).is_ok() {
                out.push(Plan { id: g.to_u128(), name: crate::util::text(&b), active: Some(g) == active });
            }
        }
        out
    }
}
fn set_plan(id: u128) {
    let _ = unsafe { PowerSetActiveScheme(None, Some(&GUID::from_u128(id))) };
}

#[derive(Clone, Copy, Debug)]
pub enum Pick {
    Refresh,
    Mode(Mode),
    Plan(u128),
}
/// Sets and tells the mode and the plans away from the interface: Windows takes a third of a second to say which mode is on.
pub fn schemes(post: Post<(Option<Mode>, Vec<Plan>)>) -> Sender<Pick> {
    let (tx, rx) = channel::<Pick>();
    crate::util::thread("schemes", move || {
        let mut next = rx.recv().ok();
        while let Some(first) = next {
            for p in std::iter::once(first).chain(rx.try_iter()) {
                match p {
                    Pick::Refresh => {}
                    Pick::Mode(m) => set_mode(m),
                    Pick::Plan(id) => set_plan(id),
                }
            }
            let now = (mode(), plans());
            // What was picked meanwhile makes this answer an old one.
            next = rx.try_recv().ok();
            if next.is_none() {
                post(now);
                next = rx.recv().ok();
            }
        }
    });
    tx
}

/// One screen whose brightness can be changed, 0–1.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub monitor: isize,
    pub level: f32,
}
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Refresh,
    Set(isize, f32),
}

const QUERY: u32 = 0x23_0498;
const SET: u32 = 0x23_049C;
fn ac_plugged() -> Option<bool> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    match s.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
fn panel_level(b: [u8; 3], plugged: Option<bool>) -> f32 {
    let raw = match b[0] {
        1 => b[1],
        2 => b[2],
        _ => {
            if plugged == Some(false) {
                b[2]
            } else {
                b[1]
            }
        }
    };
    raw.min(100) as f32 / 100.0
}
/// The laptop's own panel.
fn panel(set: Option<f32>) -> Option<f32> {
    unsafe {
        let h = CreateFileW(w!(r"\\.\LCD"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let mut n = 0u32;
        let r = if let Some(v) = set {
            let v = v.clamp(0.0, 1.0);
            let p = (v * 100.0).round() as u8;
            let b = [3u8, p, p];
            DeviceIoControl(h, SET, Some(b.as_ptr() as _), 3, None, 0, Some(&mut n), None).ok().map(|_| v)
        } else {
            let mut b = [0u8; 3];
            DeviceIoControl(h, QUERY, None, 0, Some(b.as_mut_ptr() as _), 3, Some(&mut n), None).ok().filter(|_| n == 3).map(|_| panel_level(b, ac_plugged()))
        };
        let _ = CloseHandle(h);
        r
    }
}
thread_local! {
    /// The darkest and the brightest of the monitors that were asked.
    static RANGES: std::cell::RefCell<std::collections::HashMap<isize, (u32, u32)>> = Default::default();
}
/// A monitor on a cable, through DDC/CI. Each call takes tens of milliseconds.
fn external(id: isize, set: Option<f32>) -> Option<f32> {
    unsafe {
        let m = HMONITOR(id as _);
        let mut n = 0;
        GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).ok()?;
        let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
        GetPhysicalMonitorsFromHMONITOR(m, &mut v).ok()?;
        let mut out = None;
        for p in &v {
            let h = p.hPhysicalMonitor;
            // While a slider is dragged there is no time to ask again. Two monitors that show the same can differ.
            let known = RANGES.with_borrow(|r| r.get(&id).copied()).filter(|_| v.len() == 1);
            if let Some((x, (lo, hi))) = set.zip(known) {
                if SetMonitorBrightness(h, lo + ((hi - lo) as f32 * x).round() as u32) != 0 {
                    out = set;
                    continue;
                }
            }
            let (mut lo, mut now, mut hi) = (0, 0, 0);
            if GetMonitorBrightness(h, &mut lo, &mut now, &mut hi) != 0 && hi > lo {
                out = Some((now.saturating_sub(lo)) as f32 / (hi - lo) as f32);
                RANGES.with_borrow_mut(|r| r.insert(id, (lo, hi)));
                if let Some(x) = set {
                    if SetMonitorBrightness(h, lo + ((hi - lo) as f32 * x).round() as u32) != 0 {
                        out = set;
                    }
                }
            }
        }
        let _ = DestroyPhysicalMonitors(&v);
        out
    }
}

/// Is a screen wired into the computer itself, going by how Windows says it is connected?
fn built_in(t: DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY) -> bool {
    [DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED].contains(&t)
}
fn is_built_in_path(tech: DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY, base: Option<DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY>) -> bool {
    built_in(tech) || base.is_some_and(built_in)
}
fn matches_lcd_pdo(monitor_pdo: Option<&str>, lcd_pdo: Option<&str>) -> bool {
    matches!((monitor_pdo, lcd_pdo), (Some(m), Some(l)) if !m.is_empty() && m.eq_ignore_ascii_case(l))
}
fn source_name(p: &DISPLAYCONFIG_PATH_INFO) -> Option<String> {
    let header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
        size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
        adapterId: p.sourceInfo.adapterId,
        id: p.sourceInfo.id,
    };
    let mut n = DISPLAYCONFIG_SOURCE_DEVICE_NAME { header, ..Default::default() };
    // SAFETY: `n` has a valid `DISPLAYCONFIG_DEVICE_INFO_HEADER` sized for `DISPLAYCONFIG_SOURCE_DEVICE_NAME`.
    (unsafe { DisplayConfigGetDeviceInfo(&mut n.header) } == 0).then(|| crate::util::text(&n.viewGdiDeviceName)).filter(|s| !s.is_empty())
}
fn base_type(t: &DISPLAYCONFIG_PATH_TARGET_INFO) -> Option<DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY> {
    let mut info = DISPLAYCONFIG_TARGET_BASE_TYPE { header: header::<DISPLAYCONFIG_TARGET_BASE_TYPE>(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_BASE_TYPE.0, t), ..Default::default() };
    // SAFETY: `info` has a valid `DISPLAYCONFIG_DEVICE_INFO_HEADER` sized for `DISPLAYCONFIG_TARGET_BASE_TYPE`.
    (unsafe { DisplayConfigGetDeviceInfo(&mut info.header) } == 0).then_some(info.baseOutputTechnology)
}
fn target_device_path(t: &DISPLAYCONFIG_PATH_TARGET_INFO) -> Option<Vec<u16>> {
    let mut info = DISPLAYCONFIG_TARGET_DEVICE_NAME { header: header::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME.0, t), ..Default::default() };
    // SAFETY: `info` has a valid `DISPLAYCONFIG_DEVICE_INFO_HEADER` sized for `DISPLAYCONFIG_TARGET_DEVICE_NAME`.
    if unsafe { DisplayConfigGetDeviceInfo(&mut info.header) } != 0 {
        return None;
    }
    info.monitorDevicePath.iter().position(|&c| c == 0).filter(|&i| i > 0).map(|i| info.monitorDevicePath[..=i].to_vec())
}
fn lcd_pdo() -> Option<String> {
    let mut buf = [0u16; 512];
    // SAFETY: `w!("LCD")` is a NUL-terminated UTF-16 string and `buf` is a writable 512-`u16` buffer.
    let n = unsafe { QueryDosDeviceW(w!("LCD"), Some(&mut buf)) } as usize;
    (n > 0 && n <= buf.len()).then(|| crate::util::text(&buf[..n])).filter(|s| !s.is_empty())
}
fn monitor_pdo(device_path: PCWSTR) -> Option<String> {
    struct DevInfo(HDEVINFO);
    impl Drop for DevInfo {
        fn drop(&mut self) {
            // SAFETY: `self.0` is an `HDEVINFO` handle returned by `SetupDiCreateDeviceInfoList` and owned exclusively by `DevInfo`.
            let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }
    if device_path.is_null() {
        return None;
    }
    // SAFETY: `None` arguments request an empty device information set without a parent window.
    let dev = DevInfo(unsafe { SetupDiCreateDeviceInfoList(None, None) }.ok()?);
    let mut iface = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
    // SAFETY: `dev.0` is valid, `device_path` is a non-null NUL-terminated UTF-16 string, and `iface` has `cbSize` initialized.
    unsafe { SetupDiOpenDeviceInterfaceW(dev.0, device_path, 0, Some(&mut iface)) }.ok()?;
    let mut need = 0u32;
    // SAFETY: `dev.0` and `iface` are valid; passing `None` and `0` queries the required detail buffer byte size into `need`.
    let _ = unsafe { SetupDiGetDeviceInterfaceDetailW(dev.0, &iface, None, 0, Some(&mut need), None) };
    if need < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
        return None;
    }
    let mut buf = vec![0u64; (need as usize).div_ceil(8)];
    let detail = buf.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
    // SAFETY: `buf` is 8-byte aligned and at least `size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>()` bytes long.
    unsafe { (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 };
    let mut info = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
    // SAFETY: `dev.0` and `iface` are valid, `detail` points to a writable `need`-byte buffer with `cbSize` set, and `info` has `cbSize` initialized.
    unsafe { SetupDiGetDeviceInterfaceDetailW(dev.0, &iface, Some(detail), need, None, Some(&mut info)) }.ok()?;
    let mut prop_need = 0u32;
    // SAFETY: `dev.0` and `info` are valid; passing `None` queries the required property buffer size in bytes.
    let _ = unsafe { SetupDiGetDeviceRegistryPropertyW(dev.0, &info, SPDRP_PHYSICAL_DEVICE_OBJECT_NAME, None, None, Some(&mut prop_need)) };
    if prop_need == 0 {
        return None;
    }
    let mut prop_bytes = vec![0u8; prop_need as usize];
    // SAFETY: `dev.0` and `info` are valid and `prop_bytes` is sized to `prop_need` bytes.
    unsafe { SetupDiGetDeviceRegistryPropertyW(dev.0, &info, SPDRP_PHYSICAL_DEVICE_OBJECT_NAME, None, Some(&mut prop_bytes), Some(&mut prop_need)) }.ok()?;
    prop_bytes.truncate(prop_need as usize);
    Some(crate::util::utf16(&prop_bytes)).filter(|s| !s.is_empty())
}
/// The names (`\\.\DISPLAY1`) of the screens in use that are built in. `None` when Windows does not say.
fn built_in_names() -> Option<Vec<String>> {
    let (mut np, mut nm) = (0, 0);
    // SAFETY: `np` and `nm` are valid mutable `u32` out-parameters for `GetDisplayConfigBufferSizes`.
    unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) }.ok().ok()?;
    let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize]);
    // SAFETY: `paths` and `modes` are allocated with `np` and `nm` elements as returned by `GetDisplayConfigBufferSizes`.
    unsafe { QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None) }.ok().ok()?;
    paths.truncate(np as usize);
    let mut out: Vec<String> = paths.iter().filter(|p| is_built_in_path(p.targetInfo.outputTechnology, base_type(&p.targetInfo))).filter_map(source_name).collect();
    if out.is_empty() {
        if let Some(lcd) = lcd_pdo() {
            out.extend(paths.iter().filter_map(|p| {
                let pdo = target_device_path(&p.targetInfo).and_then(|d| monitor_pdo(PCWSTR(d.as_ptr())));
                matches_lcd_pdo(pdo.as_deref(), Some(&lcd)).then(|| source_name(p)).flatten()
            }));
        }
    }
    Some(out)
}
/// The monitor that is the laptop's own panel. It need not be the main one: with a big screen on the desk it seldom is.
fn own_panel(all: &[crate::util::Monitor], names: Option<&[String]>) -> Option<isize> {
    let found = match names {
        Some(n) => all.iter().find(|m| n.contains(&m.name)).map(|m| m.id),
        None => all.iter().find(|m| m.primary || all.len() == 1).map(|m| m.id),
    };
    // A MUX laptop in dGPU-only mode can report its internal panel as an external DisplayPort target, leaving no
    // built-in path. With only one screen there is no doubt that it is the panel; on a desktop `\\.\LCD` fails
    // harmlessly and the other paths are tried.
    found.or_else(|| (all.len() == 1).then(|| all[0].id))
}

/// Windows counts the brightness of ordinary content on an HDR screen in thousandths of 80 nits.
/// Its own slider has a hundred steps, from 80 to 480 nits.
const DIMMEST: u32 = 1000;
const STEP: u32 = 50;
fn level_of(white: u32) -> f32 {
    (white.saturating_sub(DIMMEST) as f32 / STEP as f32 / 100.0).min(1.0)
}
fn white_of(level: f32) -> u32 {
    DIMMEST + STEP * (level.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// `DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO_2`, which tells HDR from a wide range of colours.
#[repr(C)]
struct ColorInfo {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    flags: u32,
    encoding: u32,
    bits: u32,
    mode: u32,
}
#[repr(C)]
struct SetWhite {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    white: u32,
    last: u8,
}
const COLOR_INFO: i32 = 15;
const HDR: u32 = 2;
/// Not documented, though Twinkle Tray uses it too. So the answer is always checked.
const SET_WHITE: i32 = 0xFFFF_FFEE_u32 as i32;
static REFUSED: AtomicBool = AtomicBool::new(false);

fn header<T>(kind: i32, t: &DISPLAYCONFIG_PATH_TARGET_INFO) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(kind), size: size_of::<T>() as u32, adapterId: t.adapterId, id: t.id }
}
/// Whether a target shows HDR right now. Versions of Windows without the newer question only know "advanced colour".
fn shows_hdr(t: &DISPLAYCONFIG_PATH_TARGET_INFO) -> bool {
    unsafe {
        let mut c = ColorInfo { header: header::<ColorInfo>(COLOR_INFO, t), flags: 0, encoding: 0, bits: 0, mode: 0 };
        if DisplayConfigGetDeviceInfo(&mut c.header) == 0 {
            return c.mode == HDR;
        }
        let kind = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO.0;
        let mut c = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO { header: header::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(kind, t), ..Default::default() };
        DisplayConfigGetDeviceInfo(&mut c.header) == 0 && c.Anonymous.value & 2 != 0
    }
}
/// Which picture goes to which screen.
fn paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    unsafe {
        let (mut n, mut k) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut k) != ERROR_SUCCESS {
            return vec![];
        }
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); k as usize]);
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut k, modes.as_mut_ptr(), None) != ERROR_SUCCESS {
            return vec![];
        }
        paths.truncate(n as usize);
        paths
    }
}
/// Do two screens show the same picture, as a laptop and a projector do?
pub fn duplicated() -> bool {
    let paths = paths();
    let source = |p: &DISPLAYCONFIG_PATH_INFO| (p.sourceInfo.adapterId.HighPart, p.sourceInfo.adapterId.LowPart, p.sourceInfo.id);
    paths.iter().enumerate().any(|(i, p)| paths[..i].iter().any(|q| source(q) == source(p)))
}
/// The targets behind a screen on a cable that shows HDR; more than one when it is duplicated.
fn hdr_targets(m: isize) -> Vec<DISPLAYCONFIG_PATH_TARGET_INFO> {
    let Some(screen) = crate::util::monitors().into_iter().find(|s| s.id == m) else { return vec![] };
    let paths = paths();
    unsafe {
        let here = |p: &DISPLAYCONFIG_PATH_INFO| {
            let header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: p.sourceInfo.adapterId,
                id: p.sourceInfo.id,
            };
            let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME { header, ..Default::default() };
            DisplayConfigGetDeviceInfo(&mut s.header) == 0 && crate::util::text(&s.viewGdiDeviceName) == screen.name
        };
        // The panel of a laptop keeps its own brightness, with HDR too.
        paths.iter().filter(|p| here(p)).map(|p| p.targetInfo).filter(|t| !built_in(t.outputTechnology) && shows_hdr(t)).collect()
    }
}
/// A screen that shows HDR. Some of them take a brightness over the cable and then do nothing with it, so
/// this is the one Windows has for ordinary content, as in Settings → Display → HDR.
fn hdr(m: isize, set: Option<f32>) -> Option<f32> {
    if REFUSED.load(Ordering::Relaxed) {
        return None;
    }
    let mut out = None;
    for t in hdr_targets(m) {
        unsafe {
            if let Some(v) = set {
                let s = SetWhite { header: header::<SetWhite>(SET_WHITE, &t), white: white_of(v), last: 1 };
                if DisplayConfigSetDeviceInfo(&s.header) != 0 {
                    REFUSED.store(true, Ordering::Relaxed);
                    return None;
                }
                out = set;
            } else {
                let kind = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL.0;
                let mut w = DISPLAYCONFIG_SDR_WHITE_LEVEL { header: header::<DISPLAYCONFIG_SDR_WHITE_LEVEL>(kind, &t), ..Default::default() };
                if DisplayConfigGetDeviceInfo(&mut w.header) == 0 {
                    out = Some(level_of(w.SDRWhiteLevel));
                }
            }
        }
    }
    out
}

/// The laptop panel is asked as such first; everything else only by way of its own cable, never by way of the panel.
fn level(m: isize, own: Option<isize>, set: Option<f32>) -> Option<f32> {
    (own == Some(m)).then(|| panel(set)).flatten().or_else(|| hdr(m, set)).or_else(|| external(m, set))
}

pub fn brightness(post: Post<Vec<Screen>>) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    crate::util::thread("brightness", move || {
        let mut screens: Vec<Screen> = vec![];
        let own = |all: &[crate::util::Monitor]| own_panel(all, built_in_names().as_deref());
        while let Ok(first) = rx.recv() {
            // A dragged slider sends many values; only the last one for each screen matters.
            let (mut look, mut set) = (false, vec![]);
            for c in std::iter::once(first).chain(rx.try_iter()) {
                match c {
                    Cmd::Refresh => look = true,
                    Cmd::Set(m, v) => {
                        set.retain(|s: &(isize, f32)| s.0 != m);
                        set.push((m, v.clamp(0.0, 1.0)));
                    }
                }
            }
            let mine = if set.is_empty() { None } else { own(&crate::util::monitors()) };
            for (m, v) in set {
                if level(m, mine, Some(v)).is_some() {
                    if let Some(s) = screens.iter_mut().find(|s| s.monitor == m) {
                        s.level = v;
                    }
                }
            }
            if look {
                let all = crate::util::monitors();
                let mine = own(&all);
                screens = all.iter().filter_map(|m| level(m.id, mine, None).map(|level| Screen { monitor: m.id, level })).collect();
                post(screens.clone());
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(id: isize, name: &str, primary: bool) -> crate::util::Monitor {
        crate::util::Monitor { id, name: name.into(), x: 0, y: 0, w: 1920, h: 1200, scale: 1.0, primary }
    }
    #[test]
    fn the_laptop_panel_need_not_be_the_main_screen() {
        let desk = [screen(1, "D2", true), screen(2, "D1", false)];
        assert_eq!(own_panel(&desk, Some(&["D1".to_string()])), Some(2));
        assert_eq!(own_panel(&desk, Some(&[])), None, "lid shut, or a desktop computer");
        assert_eq!(own_panel(&desk, None), Some(1));
        assert_eq!(own_panel(&desk[1..], None), Some(2));
        let only = [screen(1, "D1", true)];
        assert_eq!(own_panel(&only, Some(&[])), Some(1), "MUX laptops can report the panel as an external target");
    }
    #[test]
    fn brightness_of_an_hdr_screen_is_that_of_the_windows_slider() {
        assert_eq!((level_of(1000), level_of(3500), level_of(6000)), (0.0, 0.5, 1.0));
        assert_eq!((white_of(0.0), white_of(0.5), white_of(1.0)), (1000, 3500, 6000));
        assert_eq!((level_of(0), level_of(9000), white_of(-1.0), white_of(2.0)), (0.0, 1.0, 1000, 6000));
        for n in 0..=100 {
            assert_eq!(white_of(level_of(1000 + 50 * n)), 1000 + 50 * n);
        }
    }
    #[test]
    fn panel_brightness_follows_policy_and_power_source() {
        assert_eq!((panel_level([1, 30, 70], Some(true)), panel_level([1, 30, 70], Some(false)), panel_level([1, 30, 70], None)), (0.3, 0.3, 0.3));
        assert_eq!((panel_level([2, 30, 70], Some(true)), panel_level([2, 30, 70], Some(false)), panel_level([2, 30, 70], None)), (0.7, 0.7, 0.7));
        assert_eq!((panel_level([3, 30, 70], Some(true)), panel_level([3, 30, 70], Some(false)), panel_level([3, 30, 70], None)), (0.3, 0.7, 0.3));
        assert_eq!((panel_level([1, 150, 20], Some(false)), panel_level([2, 20, 255], Some(true))), (1.0, 1.0));
        assert_eq!((panel_level([3, 200, 120], Some(true)), panel_level([3, 200, 120], Some(false)), panel_level([3, 200, 120], None)), (1.0, 1.0, 1.0));
    }
    #[test]
    fn there_is_a_way_to_read_the_mode() {
        let (read, _) = modes().unwrap();
        assert_eq!(unsafe { read(&mut GUID::zeroed()) }, 0);
    }
    #[test]
    fn structures_have_the_size_windows_expects() {
        assert_eq!((size_of::<ColorInfo>(), size_of::<SetWhite>()), (36, 28));
    }
    #[test]
    fn mux_panel_matches_by_base_type_or_lcd_pdo() {
        let ext = DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL;
        let internal = DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL;
        assert!(is_built_in_path(ext, Some(internal)));
        assert!(!is_built_in_path(ext, Some(ext)));
        assert!(!is_built_in_path(ext, None));
        assert!(matches_lcd_pdo(Some(r"\Device\000000a2"), Some(r"\DEVICE\000000A2")));
        assert!(!matches_lcd_pdo(Some(r"\Device\000000a3"), Some(r"\Device\000000a2")));
        assert!(!matches_lcd_pdo(Some(r"\Device\000000a2"), None));
        assert!(!matches_lcd_pdo(None, Some(r"\Device\000000a2")));
        assert!(!matches_lcd_pdo(Some(""), Some("")));
    }
}
