//! The resolution, the refresh rate and the scale of each screen, and what several screens show together.
use crate::util::text;
use windows::core::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    /// `\\.\DISPLAY1`.
    pub device: String,
    /// What it is called, if it says so.
    pub label: String,
    pub monitor: isize,
    pub size: (u32, u32),
    pub rate: u32,
    /// The largest first.
    pub sizes: Vec<(u32, u32)>,
    /// For the size in use, the fastest first.
    pub rates: Vec<u32>,
    /// In percent; none where Windows does not tell.
    pub scale: Option<u32>,
    pub scales: Vec<u32>,
    /// The one Windows would choose.
    pub best: u32,
}

/// What several screens do, as under Win+P.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Together {
    First,
    Same,
    Wide,
    Second,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Mode(String, (u32, u32), u32),
    Together(Together),
}
/// How it was, to go back to.
#[derive(Clone)]
pub enum Undo {
    Mode(String, Box<DEVMODEW>),
    Together(Together),
}

/// The steps of the scale. Windows counts from the one it recommends.
const STEPS: [u32; 12] = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];
/// Not documented, though many tools for it do the same. So what comes back is always checked.
const GET_SCALE: i32 = -3;
const SET_SCALE: i32 = -4;
#[repr(C)]
struct Scale {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    least: i32,
    now: i32,
    most: i32,
}
#[repr(C)]
struct SetScale {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    to: i32,
}

/// The steps there are, the one in use and the one that is recommended, from three numbers relative to that.
fn steps(least: i32, now: i32, most: i32) -> Option<(&'static [u32], u32, u32)> {
    let best = usize::try_from(-least).ok()?;
    let last = best.checked_add(usize::try_from(most).ok()?)?;
    let now = usize::try_from(best as i32 + now.clamp(least, most)).ok()?;
    Some((STEPS.get(..=last)?, *STEPS.get(now)?, *STEPS.get(best)?))
}

fn blank() -> DEVMODEW {
    DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() }
}
fn current(device: &HSTRING) -> Option<DEVMODEW> {
    let mut m = blank();
    unsafe { EnumDisplaySettingsExW(device, ENUM_CURRENT_SETTINGS, &mut m, ENUM_DISPLAY_SETTINGS_FLAGS(0)) }.as_bool().then_some(m)
}
fn modes(device: &HSTRING) -> Vec<DEVMODEW> {
    (0..)
        .map_while(|n| {
            let mut m = blank();
            unsafe { EnumDisplaySettingsExW(device, ENUM_DISPLAY_SETTINGS_MODE(n), &mut m, ENUM_DISPLAY_SETTINGS_FLAGS(0)) }.as_bool().then_some(m)
        })
        // Nobody wants fewer colours, or half a picture at a time.
        .filter(|m| m.dmBitsPerPel == 32 && unsafe { m.Anonymous2.dmDisplayFlags } & DM_INTERLACED.0 == 0)
        .collect()
}

fn paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    unsafe {
        let (mut n, mut k) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut k).is_err() {
            return vec![];
        }
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); k as usize]);
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut k, modes.as_mut_ptr(), None).is_err() {
            return vec![];
        }
        paths.truncate(n as usize);
        paths
    }
}
fn header<T>(kind: i32, adapter: LUID, id: u32) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(kind), size: size_of::<T>() as u32, adapterId: adapter, id }
}
/// What Windows calls the source of the picture on a screen.
fn source(device: &str) -> Option<(LUID, u32)> {
    paths().into_iter().map(|p| (p.sourceInfo.adapterId, p.sourceInfo.id)).find(|(adapter, id)| {
        let kind = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME.0;
        let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME { header: header::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(kind, *adapter, *id), ..Default::default() };
        unsafe { DisplayConfigGetDeviceInfo(&mut s.header) == 0 && text(&s.viewGdiDeviceName) == device }
    })
}
fn scale(device: &str) -> Option<(LUID, u32, Scale)> {
    let (adapter, id) = source(device)?;
    let mut s = Scale { header: header::<Scale>(GET_SCALE, adapter, id), least: 0, now: 0, most: 0 };
    (unsafe { DisplayConfigGetDeviceInfo(&mut s.header) } == 0).then_some((adapter, id, s))
}

pub fn screens() -> Vec<Screen> {
    let names = crate::util::monitor_names();
    let all = crate::util::monitors().into_iter().filter_map(|m| {
        let device = HSTRING::from(&m.name);
        let now = current(&device)?;
        let size = (now.dmPelsWidth, now.dmPelsHeight);
        let modes = modes(&device);
        let mut sizes: Vec<_> = modes.iter().map(|m| (m.dmPelsWidth, m.dmPelsHeight)).filter(|s| *s == size || s.0 >= 800 && s.1 >= 600).collect();
        sizes.sort_by(|a, b| b.cmp(a));
        sizes.dedup();
        let mut rates: Vec<_> = modes.iter().filter(|m| (m.dmPelsWidth, m.dmPelsHeight) == size).map(|m| m.dmDisplayFrequency).collect();
        rates.sort_by(|a, b| b.cmp(a));
        rates.dedup();
        let s = scale(&m.name).and_then(|s| steps(s.2.least, s.2.now, s.2.most));
        Some(Screen {
            label: names.get(&m.name).map(|n| n.label.clone()).unwrap_or_default(),
            device: m.name,
            monitor: m.id,
            size,
            rate: now.dmDisplayFrequency,
            sizes,
            rates,
            scale: s.map(|s| s.1),
            scales: s.map(|s| s.0.to_vec()).unwrap_or_default(),
            best: s.map_or(0, |s| s.2),
        })
    });
    all.collect()
}

/// The rate to go to with another size: the same as now, or else the fastest there is.
fn rate(of: &[u32], now: u32) -> Option<u32> {
    of.iter().copied().find(|r| *r == now).or(of.iter().copied().max())
}
/// Another size, with a rate that goes with it.
pub fn resize(s: &Screen, to: (u32, u32)) -> Option<Change> {
    let all = modes(&HSTRING::from(&s.device));
    let rates: Vec<_> = all.iter().filter(|m| (m.dmPelsWidth, m.dmPelsHeight) == to).map(|m| m.dmDisplayFrequency).collect();
    Some(Change::Mode(s.device.clone(), to, rate(&rates, s.rate)?))
}

fn set(device: &str, mode: &DEVMODEW, flags: CDS_TYPE) -> std::result::Result<(), String> {
    match unsafe { ChangeDisplaySettingsExW(&HSTRING::from(device), Some(mode), None, flags, None) } {
        DISP_CHANGE_SUCCESSFUL => Ok(()),
        DISP_CHANGE_RESTART => Err("Windows wants to restart the computer for that".into()),
        _ => Err("The screen or its graphics card does not accept that".into()),
    }
}
fn mode(device: &str, size: (u32, u32), hz: u32) -> Option<DEVMODEW> {
    let mut m = modes(&HSTRING::from(device)).into_iter().find(|m| (m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency) == (size.0, size.1, hz))?;
    m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;
    Some(m)
}
/// Whether the screen would accept it. Nothing changes.
pub fn accepts(device: &str, size: (u32, u32), hz: u32) -> bool {
    mode(device, size, hz).is_some_and(|m| set(device, &m, CDS_TEST).is_ok())
}
/// Try something out. Windows itself does not write a mode down before `keep`, so a restart brings the old one back too.
pub fn change(c: &Change) -> std::result::Result<Undo, String> {
    match c {
        Change::Mode(device, size, hz) => {
            let was = current(&HSTRING::from(device)).ok_or("The screen is not there any more")?;
            let m = mode(device, *size, *hz).ok_or("The screen does not have that any more")?;
            set(device, &m, CDS_TEST)?;
            set(device, &m, CDS_TYPE(0))?;
            Ok(Undo::Mode(device.clone(), Box::new(was)))
        }
        Change::Together(t) => {
            let was = together().ok_or("Windows does not say how the screens are used")?;
            put_together(*t)?;
            Ok(Undo::Together(was))
        }
    }
}
/// It looks right, so it stays.
pub fn keep(u: &Undo) -> std::result::Result<(), String> {
    match u {
        Undo::Mode(device, _) => {
            let mut now = current(&HSTRING::from(device)).ok_or("The screen is not there any more")?;
            now.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;
            set(device, &now, CDS_UPDATEREGISTRY)
        }
        Undo::Together(_) => Ok(()),
    }
}
pub fn undo(u: &Undo) -> std::result::Result<(), String> {
    match u {
        Undo::Mode(device, was) => set(device, was, CDS_TYPE(0)).or_else(|_| {
            // What is written down is what was there before, unless another program had changed it.
            match unsafe { ChangeDisplaySettingsExW(&HSTRING::from(device), None, None, CDS_TYPE(0), None) } {
                DISP_CHANGE_SUCCESSFUL => Ok(()),
                _ => Err("The old resolution did not come back. Signing out brings it back".into()),
            }
        }),
        Undo::Together(was) => put_together(*was),
    }
}

pub fn set_scale(device: &str, percent: u32) -> std::result::Result<(), String> {
    let no = || "Windows did not accept that scale".to_string();
    let (adapter, id, s) = scale(device).ok_or_else(no)?;
    let (all, ..) = steps(s.least, s.now, s.most).ok_or_else(no)?;
    let to = all.iter().position(|p| *p == percent).ok_or_else(no)? as i32 + s.least;
    let s = SetScale { header: header::<SetScale>(SET_SCALE, adapter, id), to };
    if unsafe { DisplayConfigSetDeviceInfo(&s.header) } == 0 {
        Ok(())
    } else {
        Err(no())
    }
}

/// How the screens are used now, if Windows knows a word for it.
pub fn together() -> Option<Together> {
    unsafe {
        let (mut n, mut k) = (0, 0);
        GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &mut n, &mut k).ok().ok()?;
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); k as usize]);
        let mut id = DISPLAYCONFIG_TOPOLOGY_ID(0);
        QueryDisplayConfig(QDC_DATABASE_CURRENT, &mut n, paths.as_mut_ptr(), &mut k, modes.as_mut_ptr(), Some(&mut id)).ok().ok()?;
        Some(match id {
            DISPLAYCONFIG_TOPOLOGY_INTERNAL => Together::First,
            DISPLAYCONFIG_TOPOLOGY_CLONE => Together::Same,
            DISPLAYCONFIG_TOPOLOGY_EXTEND => Together::Wide,
            DISPLAYCONFIG_TOPOLOGY_EXTERNAL => Together::Second,
            _ => return None,
        })
    }
}
fn put_together(t: Together) -> std::result::Result<(), String> {
    let t = match t {
        Together::First => SDC_TOPOLOGY_INTERNAL,
        Together::Same => SDC_TOPOLOGY_CLONE,
        Together::Wide => SDC_TOPOLOGY_EXTEND,
        Together::Second => SDC_TOPOLOGY_EXTERNAL,
    };
    if unsafe { SetDisplayConfig(None, None, SDC_APPLY | t) } == 0 {
        Ok(())
    } else {
        Err("Windows could not use the screens that way".into())
    }
}
/// How many screens are plugged in, whether they are in use or not.
pub fn plugged_in() -> usize {
    unsafe {
        let (mut n, mut k) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ALL_PATHS, &mut n, &mut k).is_err() {
            return 0;
        }
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); k as usize]);
        if QueryDisplayConfig(QDC_ALL_PATHS, &mut n, paths.as_mut_ptr(), &mut k, modes.as_mut_ptr(), None).is_err() {
            return 0;
        }
        let there = paths.iter().take(n as usize).filter(|p| p.targetInfo.targetAvailable.as_bool());
        there.map(|p| (p.targetInfo.adapterId.HighPart, p.targetInfo.adapterId.LowPart, p.targetInfo.id)).collect::<std::collections::HashSet<_>>().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_scale_is_counted_from_the_recommended_one() {
        // A 4K screen where 150% is recommended, set to 125%.
        assert_eq!(steps(-2, -1, 3), Some((&STEPS[..6], 125, 150)));
        assert_eq!(steps(0, 0, 3), Some((&STEPS[..4], 100, 100)));
        // A scale of one's own lies beyond the steps.
        assert_eq!(steps(0, 9, 3).unwrap().1, 175);
        assert_eq!(steps(1, 0, 3), None);
        assert_eq!(steps(0, 0, 40), None);
    }
    #[test]
    fn another_size_keeps_the_rate_if_it_can() {
        assert_eq!(rate(&[60, 144, 120], 120), Some(120));
        assert_eq!(rate(&[60, 75], 144), Some(75));
        assert_eq!(rate(&[], 60), None);
    }
    #[test]
    fn every_screen_has_what_it_shows_now() {
        for s in screens() {
            assert!(s.sizes.contains(&s.size) && s.rates.contains(&s.rate), "{s:?}");
            assert!(s.scale.is_none_or(|p| s.scales.contains(&p) && s.scales.contains(&s.best)), "{s:?}");
        }
    }
    /// Only asks; nothing changes.
    #[test]
    #[ignore]
    fn the_modes_of_this_computer() {
        println!("{:?}, {} plugged in", together(), plugged_in());
        for s in screens() {
            println!("{s:?}\n accepts what it has: {}", accepts(&s.device, s.size, s.rate));
            println!(
                " the first other size: {:?}",
                s.sizes.iter().find(|x| **x != s.size).and_then(|x| resize(&s, *x)).map(|c| if let Change::Mode(d, x, r) = c { (x, r, accepts(&d, x, r)) } else { unreachable!() })
            );
        }
    }
}
