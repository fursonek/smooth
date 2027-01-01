//! Reads the lists that programs hand to the taskbar for the menu of their button.
use crate::image::Pixels;
use crate::util::{reg_u32, take};
use smooth_core::jumps::{appdata_path, file_name, is_image_file, is_indirect, is_local_icon, package_icon, parse_package_icon, Group, Jump, PackageIcon};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use windows::core::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;

/// `System.Title`.
const TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9), pid: 2 };
/// Packaged-app jump-list logo URI (`ms-appx:///...`).
const LOGO: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 29 };

/// What the program with that id offers; nothing if it never did.
pub fn read(id: &str) -> Vec<Group> {
    let Some(dir) = std::env::var_os("APPDATA") else { return vec![] };
    let file = std::path::Path::new(&dir).join(r"Microsoft\Windows\Recent\CustomDestinations").join(file_name(id));
    match std::fs::metadata(&file) {
        Ok(m) if m.len() < 4 << 20 => std::fs::read(&file).map(|b| parse(&b)).unwrap_or_default(),
        _ => vec![],
    }
}
/// The files Windows itself remembers for that program, the last one first. Takes a while.
pub fn recent(id: &str) -> Vec<String> {
    const MOST: u32 = 20;
    // "Show recently opened items" in the settings of Windows.
    if reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "Start_TrackDocs") == Some(0) {
        return vec![];
    }
    let list = || -> Result<Vec<String>> {
        unsafe {
            let of: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
            of.SetAppID(&HSTRING::from(id))?;
            let all: IObjectArray = of.GetList(ADLT_RECENT, MOST)?;
            let path = |i| all.GetAt::<IShellItem>(i).and_then(|f| f.GetDisplayName(SIGDN_FILESYSPATH)).map(take);
            Ok((0..all.GetCount()?).filter_map(|i| path(i).ok()).collect())
        }
    };
    // Looking for one on the network or on a stick could wake something up.
    let fixed = crate::stats::fixed();
    let here = |f: &String| matches!(f.as_bytes(), [d, b':', b'\\', ..] if fixed.contains(&(d.to_ascii_uppercase() as char)));
    list().unwrap_or_default().into_iter().filter(|f| here(f) && Path::new(f).is_file()).collect()
}

/// Turns a Windows indirect string (`@dll,-id[;vN]` or `@{pkg?ms-resource://...}`) into the text it names.
/// Results are cached in memory so repeated right-clicks do not re-enter PRI/DLL lookup.
/// Unresolvable indirect references return empty so raw resource syntax is never shown to the user;
/// ordinary `@`-prefixed names are left untouched.
fn resolve(s: String) -> String {
    if !is_indirect(&s) {
        return s;
    }
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(g) = cache.lock() {
        if let Some(hit) = g.get(&s) {
            return hit.clone();
        }
    }
    let mut buf = [0u16; 1024];
    let out = if unsafe { SHLoadIndirectString(&HSTRING::from(&s), &mut buf, None) }.is_ok() { crate::util::text(&buf) } else { String::new() };
    if let Ok(mut g) = cache.lock() {
        if g.len() >= 256 {
            g.clear();
        }
        g.insert(s, out.clone());
    }
    out
}

/// Expands environment variables such as `%SystemRoot%` in an icon path.
fn expand(s: String) -> String {
    if !s.contains('%') {
        return s;
    }
    let mut buf = [0u16; 1024];
    let n = unsafe { ExpandEnvironmentStringsW(&HSTRING::from(&s), Some(&mut buf)) };
    if n == 0 || n as usize > buf.len() {
        return s;
    }
    let out = crate::util::text(&buf);
    if out.is_empty() {
        s
    } else {
        out
    }
}

fn load_shortcut_icon(path: &str, index: i32, px: i32, light: bool) -> Option<Pixels> {
    if let Some(pkg) = parse_package_icon(path) {
        let (aumid, file) = match pkg {
            PackageIcon::Appx { aumid, rel } => (aumid, crate::apps::package_asset(aumid, rel)),
            PackageIcon::AppData { aumid, state, rel } => {
                let local = std::env::var_os("LOCALAPPDATA").map(|v| v.to_string_lossy().into_owned()).unwrap_or_default();
                (aumid, appdata_path(&local, aumid, state, rel).filter(|p| Path::new(p).is_file()))
            }
        };
        if let Some(file) = file {
            if let Ok(p) = crate::image::load(&file, px as u32) {
                return Some(crate::image::trim(p));
            }
        }
        return crate::apps::icon(aumid, px, light);
    }
    // Packaged app id (e.g. `SpotifyAB.SpotifyMusic_...!Spotify`).
    if index == 0 && path.contains('!') && !path.contains(['\\', '/']) {
        return crate::apps::icon(path, px, light);
    }
    let path = expand(resolve(path.to_string()));
    if path.is_empty() || !is_local_icon(&path, &crate::stats::fixed()) {
        return None;
    }
    if index == 0 && is_image_file(&path) {
        crate::image::load(&path, px as u32).ok().map(crate::image::trim)
    } else {
        crate::apps::in_file(&HSTRING::from(&path), index, px)
            .map(crate::image::trim)
            // Chromium browsers (Edge, Chrome) store jump-list favicons as `.ico` files with a `.tmp` extension.
            .or_else(|| (index == 0).then(|| crate::image::load(&path, px as u32).ok().map(crate::image::trim)).flatten())
    }
}

/// Loads the registered file-type icon of a literal document path without expanding `%` or decoding full images.
pub fn doc_icon(path: &str, px: i32, light: bool) -> Option<Pixels> {
    if !is_local_icon(path, &crate::stats::fixed()) {
        return None;
    }
    crate::apps::icon(path, px, light)
}

/// Loads the icon of a jump-list shortcut straight from its file or library (falling back to `fallback`
/// if the explicit location is missing or unreadable), adapted for dark or light glass.
pub fn icon(path: &str, index: i32, fallback: &str, px: i32, light: bool) -> Option<Pixels> {
    let p = load_shortcut_icon(path, index, px, light).or_else(|| (!fallback.is_empty()).then(|| load_shortcut_icon(fallback, 0, px, light)).flatten())?;
    let lit = if light { crate::image::for_light(&p) } else { crate::image::for_dark(&p) };
    Some(lit.unwrap_or(p))
}

struct Reader(IStream);
impl Reader {
    fn bytes(&self, b: &mut [u8]) -> Option<()> {
        let mut n = 0;
        unsafe { self.0.Read(b.as_mut_ptr() as _, b.len() as u32, Some(&mut n)) }.ok().ok()?;
        (n as usize == b.len()).then_some(())
    }
    fn u32(&self) -> Option<u32> {
        let mut b = [0; 4];
        self.bytes(&mut b)?;
        Some(u32::from_le_bytes(b))
    }
    fn text(&self) -> Option<String> {
        let mut n = [0; 2];
        self.bytes(&mut n)?;
        let mut b = vec![0; u16::from_le_bytes(n) as usize * 2];
        self.bytes(&mut b)?;
        Some(String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()))
    }
    /// A shortcut, after the class it is of. Any other class ends the reading: the file does not say how long things are,
    /// and it must not choose what gets loaded.
    fn link(&self) -> Option<Jump> {
        let mut class = [0; 16];
        self.bytes(&mut class)?;
        let mut known = [0; 16];
        known[..4].copy_from_slice(&ShellLink.data1.to_le_bytes());
        known[4..6].copy_from_slice(&ShellLink.data2.to_le_bytes());
        known[6..8].copy_from_slice(&ShellLink.data3.to_le_bytes());
        known[8..].copy_from_slice(&ShellLink.data4);
        if class != known {
            return None;
        }
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            l.cast::<IPersistStream>().ok()?.Load(&self.0).ok()?;
            let ps = l.cast::<IPropertyStore>().ok();
            let prop = |k: &PROPERTYKEY| ps.as_ref().and_then(|s| s.GetValue(k).ok()).map(|v| v.to_string()).unwrap_or_default();
            let (mut exe, mut args, mut icon, mut icon_index) = ([0u16; 1024], [0u16; 4096], [0u16; 1024], 0i32);
            let _ = l.GetPath(&mut exe, std::ptr::null_mut(), 0);
            let _ = l.GetArguments(&mut args);
            let _ = l.GetIconLocation(&mut icon, &mut icon_index);
            // One that leads to no program is of no use here.
            let exe = crate::util::text(&exe);
            if exe.is_empty() {
                return Some(Jump::default());
            }
            let label = resolve(prop(&TITLE));
            let aumid = prop(&PKEY_AppUserModel_ID);
            // Leave icon path expansion and package-asset resolution to the background picture loader.
            let icon_raw = crate::util::text(&icon);
            let (icon, icon_index) = if !icon_raw.is_empty() {
                (icon_raw, icon_index)
            } else {
                let pkg = package_icon(&aumid, &prop(&LOGO));
                if !pkg.is_empty() {
                    (pkg, 0)
                } else if !aumid.is_empty() {
                    (aumid, 0)
                } else {
                    (exe.clone(), 0)
                }
            };
            Some(Jump { label, exe, args: crate::util::text(&args), icon, icon_index })
        }
    }
}

/// A version, how many groups there are, and each group with a kind, a title if it has one, and its shortcuts.
fn parse(b: &[u8]) -> Vec<Group> {
    let mut out = vec![];
    let Some(r) = (unsafe { SHCreateMemStream(Some(b)) }).map(Reader) else { return out };
    let mut groups = || -> Option<()> {
        let (version, n, _) = (r.u32()?, r.u32()?, r.u32()?);
        if version != 2 {
            return None;
        }
        for _ in 0..n {
            let (title, tasks, n) = match r.u32()? {
                0 => (resolve(r.text()?), false, r.u32()?),
                // Recent or frequent files, which Windows keeps elsewhere.
                1 => (String::new(), false, r.u32().map(|_| 0)?),
                2 => (String::new(), true, r.u32()?),
                _ => return None,
            };
            let mut g = Group { title, tasks, jumps: vec![] };
            for _ in 0..n {
                let Some(j) = r.link() else {
                    out.push(g);
                    return None;
                };
                // Lines between tasks are shortcuts to nothing.
                if !j.exe.is_empty() {
                    g.jumps.push(j);
                }
            }
            out.push(g);
            r.u32().filter(|end| *end == 0xBABF_FBAB)?;
        }
        Some(())
    };
    groups();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_groups_of_shortcuts() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(w!(r"C:\Windows\explorer.exe")).unwrap();
            l.SetArguments(w!("--folder x")).unwrap();
            let s = l.cast::<IPropertyStore>().unwrap();
            s.SetValue(&TITLE, &"Project [SSH: box]".into()).unwrap();
            s.Commit().unwrap();
            let m = SHCreateMemStream(None).unwrap();
            l.cast::<IPersistStream>().unwrap().Save(&m, true).unwrap();
            let mut link = vec![0; 1 << 16];
            let mut n = 0;
            m.Seek(0, STREAM_SEEK_SET, None).unwrap();
            m.Read(link.as_mut_ptr() as _, link.len() as u32, Some(&mut n)).unwrap();
            link.truncate(n as usize);
            let class = [1, 0x14, 2, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
            let u = |v: u32| v.to_le_bytes().to_vec();
            let end = u(0xBABF_FBAB);
            let title: Vec<u8> = "Recent".encode_utf16().flat_map(u16::to_le_bytes).collect();
            let file = [
                u(2),
                u(3),
                u(0),
                u(1),
                u(2),
                end.clone(),
                u(2),
                u(1),
                class.to_vec(),
                link.clone(),
                end.clone(),
                u(0),
                vec![6, 0],
                title,
                u(2),
                class.to_vec(),
                link.clone(),
                class.to_vec(),
                link,
                end,
            ]
            .concat();
            let j = Jump { label: "Project [SSH: box]".into(), exe: r"C:\Windows\explorer.exe".into(), args: "--folder x".into(), icon: r"C:\Windows\explorer.exe".into(), icon_index: 0 };
            let want = [Group::default(), Group { title: String::new(), tasks: true, jumps: vec![j.clone()] }, Group { title: "Recent".into(), tasks: false, jumps: vec![j.clone(), j] }];
            assert_eq!(parse(&file), want);
            // Cut off anywhere it gives what came before, and never more.
            for n in 0..file.len() {
                assert!(parse(&file[..n]).len() <= 3);
            }
            let mut other = file;
            other[32] ^= 1;
            assert_eq!(parse(&other), [Group::default(), Group { title: String::new(), tasks: true, jumps: vec![] }]);
        }
    }

    #[test]
    fn resolves_indirect_strings_and_falls_back_on_broken_icons() {
        let resolved = resolve(r"@%SystemRoot%\system32\shell32.dll,-8964".into());
        assert!(!resolved.is_empty() && !resolved.starts_with('@'));
        assert_eq!(resolve(r"@%SystemRoot%\system32\shell32.dll,-8964;v2".into()), resolved);
        assert_eq!(resolve("@types/react".into()), "@types/react");
        assert_eq!(resolve("@{NoSuch.Package_1.0.0.0_x64__0000000000000?ms-resource://NoSuch/Resources/Title}".into()), "");

        assert!(icon(r"%SystemRoot%\system32\shell32.dll", -4, "", 32, false).is_some());
        let explorer = icon(r"C:\Windows\explorer.exe", 0, "", 32, false).unwrap();
        assert_eq!(icon(r"C:\no-such-dir\missing.png", 0, r"C:\Windows\explorer.exe", 32, false), Some(explorer.clone()));
        assert_eq!(icon(r"C:\Windows\System32\shell32.dll", -999999, r"C:\Windows\explorer.exe", 32, false), Some(explorer));
    }
}
