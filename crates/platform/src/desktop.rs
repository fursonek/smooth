//! Reading and restoring desktop icon positions through Explorer's `IFolderView`.
use smooth_core::desktop::{self, Icon};
use std::ffi::{c_char, c_void, CStr};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IServiceProvider, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET, STRRET_CSTR, STRRET_OFFSET, STRRET_WSTR};
use windows::Win32::UI::Shell::{
    IFolderView, IFolderView2, IShellBrowser, IShellFolder, IShellWindows, SID_STopLevelBrowser, ShellWindows, FWF_AUTOARRANGE, SHGDN_FORPARSING, SVGIO_ALLVIEW, SVSI_POSITIONITEM, SWC_DESKTOP,
    SWFO_NEEDDISPATCH,
};

struct ComGuard {
    uninit: bool,
}
impl ComGuard {
    fn init() -> Option<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Some(Self { uninit: true })
        } else {
            // Thread already initialized with another COM apartment mode; proceed without uninitializing.
            Some(Self { uninit: false })
        }
    }
}
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.uninit {
            unsafe { CoUninitialize() };
        }
    }
}

struct PidlGuard(*mut ITEMIDLIST);
impl PidlGuard {
    fn as_ptr(&self) -> *const ITEMIDLIST {
        self.0
    }
}
impl Drop for PidlGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
        }
    }
}

/// Acquires the desktop `IFolderView` and `IShellFolder`. Returns `None` if unavailable
/// or if Explorer has auto-arrange enabled (never fight the user's auto-arrange setting).
fn folder_view() -> Option<(IFolderView, IShellFolder)> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()?;
        let loc = VARIANT::from(0i32); // CSIDL_DESKTOP
        let mut hwnd = 0i32;
        let disp = windows.FindWindowSW(&loc, &VARIANT::default(), SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH).ok()?;
        let sp: IServiceProvider = disp.cast().ok()?;
        let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).ok()?;
        let view = browser.QueryActiveShellView().ok()?;
        let fv: IFolderView = view.cast().ok()?;
        let fv2: IFolderView2 = fv.cast().ok()?;
        let flags = fv2.GetCurrentFolderFlags().ok()?;
        if flags & (FWF_AUTOARRANGE.0 as u32) != 0 {
            return None;
        }
        let folder: IShellFolder = fv.GetFolder().ok()?;
        Some((fv, folder))
    }
}

fn strret_to_string(strret: &mut STRRET, pidl: *const ITEMIDLIST) -> Option<String> {
    unsafe {
        match strret.uType {
            t if t == STRRET_WSTR.0 as u32 => {
                let p = strret.Anonymous.pOleStr;
                if p.is_null() {
                    return None;
                }
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const c_void));
                s
            }
            t if t == STRRET_CSTR.0 as u32 => {
                let bytes = &strret.Anonymous.cStr;
                Some(CStr::from_bytes_until_nul(bytes).map_or_else(|_| String::from_utf8_lossy(bytes).into_owned(), |c| c.to_string_lossy().into_owned()))
            }
            t if t == STRRET_OFFSET.0 as u32 => {
                if pidl.is_null() {
                    return None;
                }
                let p = (pidl as *const u8).add(strret.Anonymous.uOffset as usize) as *const c_char;
                Some(CStr::from_ptr(p).to_string_lossy().into_owned())
            }
            _ => None,
        }
    }
}

fn item_name(folder: &IShellFolder, pidl: *const ITEMIDLIST) -> Option<String> {
    let mut strret = STRRET::default();
    unsafe { folder.GetDisplayNameOf(pidl, SHGDN_FORPARSING, &mut strret) }.ok()?;
    strret_to_string(&mut strret, pidl)
}

fn read_items(fv: &IFolderView, folder: &IShellFolder) -> Option<Vec<(PidlGuard, Icon)>> {
    let count = unsafe { fv.ItemCount(SVGIO_ALLVIEW) }.ok()?;
    let mut out = Vec::with_capacity(count.max(0) as usize);
    for i in 0..count {
        let raw = unsafe { fv.Item(i) }.ok()?;
        let pidl = PidlGuard(raw);
        let Ok(pt) = (unsafe { fv.GetItemPosition(pidl.as_ptr()) }) else { continue };
        let Some(name) = item_name(folder, pidl.as_ptr()) else { continue };
        out.push((pidl, Icon { name, x: pt.x, y: pt.y }));
    }
    Some(out)
}

/// Captures current desktop icon coordinates. Returns `None` if Explorer is unavailable
/// or auto-arrange is enabled.
pub fn snapshot() -> Option<Vec<Icon>> {
    let _com = ComGuard::init()?;
    let (fv, folder) = folder_view()?;
    Some(read_items(&fv, &folder)?.into_iter().map(|(_, icon)| icon).collect())
}

/// Moves every icon whose position differs from `saved` back in a single batch call.
/// Returns the number of icons repositioned, or `None` if the desktop view is unavailable
/// or auto-arrange is enabled.
pub fn apply(saved: &[Icon]) -> Option<usize> {
    let _com = ComGuard::init()?;
    let (fv, folder) = folder_view()?;
    let items = read_items(&fv, &folder)?;
    let current: Vec<Icon> = items.iter().map(|(_, icon)| icon.clone()).collect();
    let moves = desktop::moved(saved, &current);
    if moves.is_empty() {
        return Some(0);
    }
    let mut pidls: Vec<*const ITEMIDLIST> = Vec::with_capacity(moves.len());
    let mut points: Vec<POINT> = Vec::with_capacity(moves.len());
    for (name, x, y) in moves {
        if let Some((pidl, _)) = items.iter().find(|(_, icon)| icon.name == name) {
            pidls.push(pidl.as_ptr());
            points.push(POINT { x, y });
        }
    }
    if pidls.is_empty() {
        return Some(0);
    }
    let res: Result<()> = unsafe { fv.SelectAndPositionItems(pidls.len() as u32, pidls.as_ptr(), Some(points.as_ptr()), SVSI_POSITIONITEM.0 as u32) };
    res.ok()?;
    Some(pidls.len())
}

/// Polls until Explorer finishes shifting icons after a work-area change, then restores them.
/// Returns early with `0` if nothing moved for 350 ms continuously.
pub fn restore_settled(saved: &[Icon], max_wait: Duration) -> usize {
    if saved.is_empty() {
        return 0;
    }
    let start = Instant::now();
    let mut prev: Option<Vec<Icon>> = None;
    let mut empty_since: Option<Instant> = None;
    while start.elapsed() < max_wait {
        let Some(cur) = snapshot() else { return 0 };
        let has_moves = !desktop::moved(saved, &cur).is_empty();
        if has_moves {
            empty_since = None;
            if prev.as_deref() == Some(cur.as_slice()) {
                let first = apply(saved).unwrap_or(0);
                std::thread::sleep(Duration::from_millis(150));
                let second = apply(saved).unwrap_or(0);
                return first.max(second);
            }
        } else {
            let since = empty_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(350) {
                return 0;
            }
        }
        prev = Some(cur);
        std::thread::sleep(Duration::from_millis(50));
    }
    apply(saved).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "reads the real Windows desktop via Explorer COM"]
    fn snapshot_reads_desktop_icons() {
        let icons = snapshot();
        println!("desktop snapshot: {icons:?}");
    }
}
