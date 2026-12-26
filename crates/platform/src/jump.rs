//! Jump lists: what Windows offers on a right click on a taskbar button.
use crate::util::{take, text};
use windows::core::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Jump {
    pub title: String,
    pub path: String,
    pub args: String,
}

#[derive(Clone, Debug, Default)]
pub struct JumpList {
    /// What the program offers itself: its tasks and its own categories.
    pub tasks: Vec<Jump>,
    pub recent: Vec<Jump>,
}

const MOST: usize = 8;

pub fn read(app_id: &str) -> JumpList {
    JumpList { tasks: custom(app_id), recent: recent(app_id).unwrap_or_default() }
}

fn link(l: &IShellLinkW) -> Option<Jump> {
    unsafe {
        let (mut path, mut args) = ([0u16; 1024], [0u16; 2048]);
        l.GetPath(&mut path, std::ptr::null_mut(), 0).ok()?;
        l.GetArguments(&mut args).ok()?;
        let mut title = l.cast::<IPropertyStore>().ok().and_then(|s| s.GetValue(&PKEY_Title).ok()).map(|v| v.to_string()).unwrap_or_default();
        // A name that lives in a library of the program.
        if title.starts_with('@') {
            let mut b = [0u16; 512];
            title = if SHLoadIndirectString(&HSTRING::from(&title), &mut b, None).is_ok() { text(&b) } else { String::new() };
        }
        let path = text(&path);
        // Separators have neither a name nor anything to start.
        (!title.is_empty() && !path.is_empty()).then(|| Jump { title, path, args: text(&args) })
    }
}

fn recent(app_id: &str) -> Result<Vec<Jump>> {
    unsafe {
        let lists: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
        lists.SetAppID(&HSTRING::from(app_id))?;
        let all: IObjectArray = lists.GetList(ADLT_RECENT, MOST as u32)?;
        let mut out = vec![];
        for i in 0..all.GetCount()? {
            if let Ok(item) = all.GetAt::<IShellItem>(i) {
                let Ok(path) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) else { continue };
                let Ok(title) = item.GetDisplayName(SIGDN_NORMALDISPLAY) else { continue };
                out.push(Jump { title: take(title), path: take(path), args: String::new() });
            } else if let Ok(l) = all.GetAt::<IShellLinkW>(i) {
                out.extend(link(&l));
            }
        }
        Ok(out)
    }
}

/// The name of the file Windows keeps an app's own list in: a CRC-64 of its id.
fn hash(app_id: &str) -> u64 {
    app_id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes).fold(u64::MAX, |crc, b| {
        (0..8).fold(crc ^ b as u64, |c, _| if c & 1 == 1 { c >> 1 ^ 0x92C6_4265_D321_39A4 } else { c >> 1 })
    })
}

/// That file is a row of ordinary shortcuts with a little in between.
fn custom(app_id: &str) -> Vec<Jump> {
    // The header every shortcut begins with: its size and its class.
    const HEAD: [u8; 20] = [0x4C, 0, 0, 0, 0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
    let Some(dir) = std::env::var_os("APPDATA") else { return vec![] };
    let file = std::path::PathBuf::from(dir).join(format!(r"Microsoft\Windows\Recent\CustomDestinations\{:x}.customDestinations-ms", hash(app_id)));
    let Ok(data) = std::fs::read(file) else { return vec![] };
    let mut out: Vec<Jump> = vec![];
    for (at, _) in data.windows(HEAD.len()).enumerate().filter(|w| w.1 == HEAD) {
        let load = || -> Option<Jump> {
            unsafe {
                let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
                let stream = SHCreateMemStream(Some(&data[at..]))?;
                l.cast::<IPersistStream>().ok()?.Load(&stream).ok()?;
                link(&l)
            }
        };
        if let Some(j) = load() {
            if !out.contains(&j) && out.len() < MOST * 2 {
                out.push(j);
            }
        }
    }
    out
}
