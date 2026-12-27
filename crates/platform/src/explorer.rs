//! Resolve File Explorer tabs on a COM worker. Never infer a directory
//! from a caption: different windows can show identically named folders.
use crate::util::hwnd;
use crate::wins;
use smooth_core::folders::path_key;
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn directory(tab: &IWebBrowser2) -> Result<String> {
    unsafe {
        let doc: IShellFolderViewDual = tab.Document()?.cast()?;
        let folder: Folder2 = doc.Folder()?.cast()?;
        Ok(folder.Self_()?.Path()?.to_string())
    }
}

fn active(h: isize, tab: &IWebBrowser2) -> Result<bool> {
    unsafe {
        // Background tabs also report WS_VISIBLE. Explorer raises the
        // selected ShellTabWindowClass to the front of the child Z-order.
        let front = FindWindowExW(Some(hwnd(h)), None, w!("ShellTabWindowClass"), None)?;
        let browser: IShellBrowser = tab.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        Ok(browser.GetWindow()? == front)
    }
}

/// A confirmed location with no matching pin is distinct from a missing
/// view. Unrelated paths never leave this worker.
pub type Locations = HashMap<isize, Option<String>>;

fn lookup(windows: &[(isize, u32)], pins: &[String]) -> Result<Locations> {
    let targets: HashMap<_, _> = pins.iter().map(|p| (path_key(p), p)).collect();
    let mut found = HashMap::new();
    let mut tabs = HashMap::<isize, Vec<IWebBrowser2>>::new();
    unsafe {
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        for i in 0..all.Count()? {
            let Ok(tab) = all.Item(&VARIANT::from(i)).and_then(|t| t.cast::<IWebBrowser2>()) else { continue };
            let Ok(h) = tab.HWND().map(|h| h.0) else { continue };
            if windows.contains(&(h, wins::pid(hwnd(h)))) {
                tabs.entry(h).or_default().push(tab);
            }
        }
    }
    for (h, group) in tabs {
        // All tabs share the top-level HWND. In a multi-tab window use
        // only a uniquely identifiable foreground tab.
        let mut current = group.iter().filter(|tab| group.len() == 1 || active(h, tab).unwrap_or(false));
        let Some(tab) = current.next() else { continue };
        if current.next().is_some() {
            continue;
        }
        let Ok(path) = directory(tab) else { continue };
        found.insert(h, targets.get(&path_key(&path)).copied().cloned());
    }
    Ok(found)
}

/// Called on a fresh thread. Explorer's tab window interfaces need an STA.
pub fn pinned(windows: &[(isize, u32)], pins: &[String]) -> Option<Locations> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()? };
    let found = lookup(windows, pins);
    unsafe { CoUninitialize() };
    found.ok()
}
