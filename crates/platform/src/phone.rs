//! The phone Phone Link is linked to, as its Start menu companion card
//! describes it. Read only when Start opens, never polled: the card is a
//! local file, and nothing here touches the network or logs its contents.

use crate::image::{self, Pixels};
use smooth_core::phone::{self, PhoneLink};
use std::path::PathBuf;

/// The card, with its pictures decoded for the interface.
#[derive(Clone, Debug, Default)]
pub struct Phone {
    pub link: PhoneLink,
    pub screen_thumb: Option<Pixels>,
    /// One per recent item, in the same order.
    pub recent_thumbs: Vec<Option<Pixels>>,
}

fn package_dir() -> Option<PathBuf> {
    let packages = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages");
    let exact = packages.join("Microsoft.YourPhone_8wekyb3d8bbwe");
    if exact.is_dir() {
        return Some(exact);
    }
    std::fs::read_dir(&packages).ok()?.flatten().map(|entry| entry.path()).find(|path| path.is_dir() && path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("Microsoft.YourPhone_")))
}

/// A local file Phone Link wrote, if it is a plausible size for one.
fn read_text(path: PathBuf) -> Option<String> {
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 4 * 1024 * 1024 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// Whether Phone Link itself is running. Without it the card is a leftover
/// from an earlier connection, however fresh it looks.
fn host_running() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case("PhoneExperienceHost.exe") {
                    found = true;
                    break;
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

fn decode(url: &Option<String>, max: u32) -> Option<Pixels> {
    image::decode(&phone::picture(url.as_deref()?)?, max).ok()
}

/// Read the companion state. Safe to call on a worker thread; a missing,
/// stale or unreadable card is simply no phone.
pub fn read() -> Phone {
    let mut out = Phone::default();
    let Some(package) = package_dir() else { return out };
    if let Some(text) = read_text(package.join(r"LocalState\StartMenu\StartMenuCompanion.json")) {
        if let Some(link) = phone::companion(&text) {
            out.link = link;
        }
    }
    if out.link.device_name.is_empty() {
        if let Some(name) = read_text(package.join(r"LocalCache\DeviceMetadataStorage.json")).and_then(|text| phone::device_name(&text)) {
            out.link.device_name = name;
        }
    }
    if !host_running() {
        out.link.connected = false;
        out.link.recent.clear();
    }
    if out.link.connected {
        out.screen_thumb = decode(&out.link.screen_thumb, 96);
        out.recent_thumbs = out.link.recent.iter().map(|item| decode(&item.thumb, 64)).collect();
    }
    out
}
