//! Reads the lists that programs hand to the taskbar for the menu of their button.
use crate::util::{reg_u32, take};
use smooth_core::jumps::{file_name, kept_name, Group, Jump};
use smooth_core::tasks::EXPLORER;
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;

/// `System.Title`.
const TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9), pid: 2 };

/// What the program with that id offers; nothing if it never did.
pub fn read(id: &str) -> Vec<Group> {
    let Some(dir) = std::env::var_os("APPDATA") else { return vec![] };
    let file = std::path::Path::new(&dir).join(r"Microsoft\Windows\Recent\CustomDestinations").join(file_name(id));
    match std::fs::metadata(&file) {
        Ok(m) if m.len() < 4 << 20 => std::fs::read(&file).map(|b| parse(&b)).unwrap_or_default(),
        _ => vec![],
    }
}
/// What was pinned to the list of that program, such as the folders of Explorer. Windows has no function that tells.
pub fn pinned(id: &str) -> Vec<Jump> {
    const MOST: usize = 8;
    let list = || {
        let dir = std::env::var_os("APPDATA")?;
        stream(&Path::new(&dir).join(r"Microsoft\Windows\Recent\AutomaticDestinations").join(kept_name(id)), w!("DestList"))
    };
    let fixed = crate::stats::fixed();
    let paths = smooth_core::jumps::pinned(&list().unwrap_or_default()).into_iter().filter_map(|p| match p.strip_prefix("knownfolder:") {
        Some(folder) => known_folder(folder),
        None => Some(p),
    });
    let there = paths.filter(|p| on_fixed(p, &fixed) && Path::new(p).exists());
    // Explorer opens no files, but shows folders.
    let exe = if id == EXPLORER { crate::util::explorer() } else { String::new() };
    there.take(MOST).map(|p| Jump { label: shown_name(&p), args: if exe.is_empty() { p } else { format!("\"{p}\"") }, exe: exe.clone() }).collect()
}
/// Looking for something on the network or on a stick could wake it up.
fn on_fixed(path: &str, fixed: &[char]) -> bool {
    matches!(path.as_bytes(), [d, b':', b'\\', ..] if fixed.contains(&(d.to_ascii_uppercase() as char)))
}
fn known_folder(id: &str) -> Option<String> {
    unsafe {
        let id = CLSIDFromString(&HSTRING::from(id)).ok()?;
        SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok().map(take)
    }
}
/// In the language of Windows, as Explorer writes it.
fn shown_name(path: &str) -> String {
    let name = || unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(path), None)?.GetDisplayName(SIGDN_NORMALDISPLAY) };
    name().map(take).unwrap_or_else(|_| path.to_string())
}
/// Read from a copy in memory: Explorer writes to the file whenever it likes.
fn stream(file: &Path, name: PCWSTR) -> Option<Vec<u8>> {
    const MOST: u64 = 16 << 20;
    if std::fs::metadata(file).ok()?.len() > MOST {
        return None;
    }
    let b = std::fs::read(file).ok()?;
    unsafe {
        let copy = CreateILockBytesOnHGlobal(None, true).ok()?;
        copy.WriteAt(0, b.as_ptr() as _, b.len() as u32, None).ok()?;
        let all = StgOpenStorageOnILockBytes(&copy, None, STGM_READ | STGM_SHARE_EXCLUSIVE, None, None).ok()?;
        let s = all.OpenStream(name, None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0).ok()?;
        let mut about = STATSTG::default();
        s.Stat(&mut about, STATFLAG_NONAME).ok()?;
        let mut out = vec![0; about.cbSize.min(MOST) as usize];
        let mut n = 0;
        s.Read(out.as_mut_ptr() as _, out.len() as u32, Some(&mut n)).ok().ok()?;
        out.truncate(n as usize);
        Some(out)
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
    let fixed = crate::stats::fixed();
    list().unwrap_or_default().into_iter().filter(|f| on_fixed(f, &fixed) && Path::new(f).is_file()).collect()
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
            let label = l.cast::<IPropertyStore>().and_then(|s| s.GetValue(&TITLE)).map(|v| v.to_string()).unwrap_or_default();
            let (mut exe, mut args) = ([0u16; 1024], [0u16; 4096]);
            let _ = l.GetPath(&mut exe, std::ptr::null_mut(), 0);
            let _ = l.GetArguments(&mut args);
            // One that leads to no program is of no use here.
            let exe = crate::util::text(&exe);
            Some(Jump { label: if exe.is_empty() { String::new() } else { label }, exe, args: crate::util::text(&args) })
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
            let (title, n) = match r.u32()? {
                0 => (r.text()?, r.u32()?),
                // Recent or frequent files, which Windows keeps elsewhere.
                1 => (String::new(), r.u32().map(|_| 0)?),
                2 => (String::new(), r.u32()?),
                _ => return None,
            };
            let mut g = Group { title, jumps: vec![] };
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
    #[ignore = "shows what is on this computer"]
    fn pinned_on_this_computer() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for id in [EXPLORER, "Microsoft.VisualStudioCode", "nothing"] {
            let since = std::time::Instant::now();
            let all = pinned(id);
            println!("{id}: {} in {:?}", all.len(), since.elapsed());
        }
    }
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
            let j = Jump { label: "Project [SSH: box]".into(), exe: r"C:\Windows\explorer.exe".into(), args: "--folder x".into() };
            let want = [Group::default(), Group { title: String::new(), jumps: vec![j.clone()] }, Group { title: "Recent".into(), jumps: vec![j.clone(), j] }];
            assert_eq!(parse(&file), want);
            // Cut off anywhere it gives what came before, and never more.
            for n in 0..file.len() {
                assert!(parse(&file[..n]).len() <= 3);
            }
            let mut other = file;
            other[32] ^= 1;
            assert_eq!(parse(&other), [Group::default(), Group::default()]);
        }
    }
}
