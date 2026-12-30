//! Find the Steam installation of Wallpaper Engine and its running process.
use smooth_core::engine::Display;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;

/// Return the monitor's device interface path, without relying on display order.
/// Wallpaper Engine's managed monitor map uses these IDs even after a remote
/// session changes which display Windows calls primary.
fn monitor_interface(name: &str) -> Option<String> {
    use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW, DISPLAY_DEVICE_ACTIVE};
    use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;
    let name = HSTRING::from(name);
    let mut found = None;
    for i in 0..16 {
        let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        if !unsafe { EnumDisplayDevicesW(&name, i, &mut d, EDD_GET_DEVICE_INTERFACE_NAME) }.as_bool() {
            break;
        }
        if d.StateFlags.0 & DISPLAY_DEVICE_ACTIVE.0 != 0 {
            let id = crate::util::text(&d.DeviceID);
            if !id.is_empty() && found.replace(id).is_some() {
                // Several physical sinks on a cloned display are ambiguous.
                return None;
            }
        }
    }
    found
}

/// Only consider Wallpaper Engine from a local Steam library. Workshop content
/// and the installed application can live in different libraries.
pub fn engine_folders() -> Option<(PathBuf, Vec<PathBuf>)> {
    let steam: Vec<_> = crate::apps::steam_libs().into_iter().filter(|p| p.is_absolute() && p.to_str().is_some_and(|s| s.as_bytes().get(1) == Some(&b':'))).map(|p| p.join("steamapps")).collect();
    let folder = steam.iter().map(|d| d.join(r"common\wallpaper_engine")).find(|d| ["wallpaper64.exe", "wallpaper32.exe"].iter().any(|name| d.join(name).is_file()))?;
    let workshop = steam.iter().map(|d| d.join(r"workshop\content\431960")).filter(|d| d.is_dir()).collect();
    Some((folder, workshop))
}

/// Route commands to the running Steam copy, never to an executable selected
/// by a workshop project. Avoid a process snapshot when the PID is still valid.
pub fn running_engine(root: &Path, known: Option<u32>) -> Option<(u32, PathBuf)> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let matches = |pid| -> Option<(u32, PathBuf)> {
        let path = PathBuf::from(crate::util::process_path(pid)?);
        let valid = ["wallpaper32.exe", "wallpaper64.exe"].iter().any(|exe| path.to_string_lossy().replace('/', "\\").eq_ignore_ascii_case(&root.join(exe).to_string_lossy().replace('/', "\\")));
        valid.then_some((pid, path))
    };
    if let Some(pair) = known.and_then(matches) {
        return Some(pair);
    }
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            let exe = crate::util::text(&e.szExeFile);
            if exe.eq_ignore_ascii_case("wallpaper64.exe") || exe.eq_ignore_ascii_case("wallpaper32.exe") {
                found = matches(e.th32ProcessID);
                if found.is_some() {
                    break;
                }
            }
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(s);
        found
    }
}

pub fn displays() -> Vec<Display> {
    crate::util::monitors().into_iter().map(|m| Display { id: m.id, device: monitor_interface(&m.name), name: m.name, w: m.w, h: m.h }).collect()
}
