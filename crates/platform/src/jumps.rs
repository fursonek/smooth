//! Reads the lists that programs hand to the taskbar for the menu of their button.
use crate::util::{reg_u32, take};
use smooth_core::jumps::{auto_file_name, combine, file_name, Group, Jump};
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::{IStorage, StgOpenStorage};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;

/// `System.Title`.
const TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9), pid: 2 };

/// What the program with that id offers (pinned + custom + automatic recent); nothing if it never did.
pub fn read(id: &str) -> Vec<Group> {
    let Some(dir) = std::env::var_os("APPDATA") else { return vec![] };
    let recent_dir = std::path::Path::new(&dir).join(r"Microsoft\Windows\Recent");
    let custom_file = recent_dir.join("CustomDestinations").join(file_name(id));
    let custom = match std::fs::metadata(&custom_file) {
        Ok(m) if m.len() < 4 << 20 => std::fs::read(&custom_file).map(|b| parse(&b)).unwrap_or_default(),
        _ => vec![],
    };
    let auto_file = recent_dir.join("AutomaticDestinations").join(auto_file_name(id));
    let (pinned, auto_recent) = read_automatic(&auto_file);
    combine(pinned, auto_recent, custom)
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
    // Skip UNC network shares to avoid waking offline servers, but keep mounted local/cloud drive letters (C:, F:, G:).
    let local_drive = |f: &String| matches!(f.as_bytes(), [d, b':', b'\\', ..] if d.is_ascii_alphabetic());
    list().unwrap_or_default().into_iter().filter(|f| local_drive(f) && Path::new(f).is_file()).collect()
}

fn fallback_label(desc: &str, args: &str, path: &str) -> String {
    let pick = |raw: &str| -> String {
        let s = raw.trim().trim_matches('"');
        if s.is_empty() {
            return String::new();
        }
        let tail = s.rsplit(['\\', '/']).next().unwrap_or(s);
        let decoded = tail.replace("%20", " ").replace("%23", "#");
        // Trim common document extensions for cleaner display like Windows Jump Lists.
        Path::new(&decoded).file_stem().and_then(|x| x.to_str()).unwrap_or(&decoded).to_string()
    };
    for cand in [desc, args, path] {
        let name = pick(cand);
        if !name.is_empty() {
            return name;
        }
    }
    String::new()
}

unsafe fn load_shell_link(stream: &IStream) -> Option<Jump> {
    let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
    l.cast::<IPersistStream>().ok()?.Load(stream).ok()?;
    let title = l.cast::<IPropertyStore>().and_then(|s| s.GetValue(&TITLE)).map(|v| v.to_string()).unwrap_or_default();
    let (mut path_buf, mut args_buf, mut desc_buf) = ([0u16; 1024], [0u16; 4096], [0u16; 1024]);
    let _ = l.GetPath(&mut path_buf, std::ptr::null_mut(), 0);
    let _ = l.GetArguments(&mut args_buf);
    let _ = l.GetDescription(&mut desc_buf);
    let path = crate::util::text(&path_buf);
    let args = crate::util::text(&args_buf);
    let desc = crate::util::text(&desc_buf);
    if path.is_empty() && args.is_empty() {
        return None;
    }
    let label = if !title.trim().is_empty() { title } else { fallback_label(&desc, &args, &path) };
    // A direct document shortcut has no arguments and does not point to an executable.
    let is_doc = args.is_empty() && !path.is_empty() && !path.to_ascii_lowercase().ends_with(".exe");
    if is_doc {
        Some(Jump { label, exe: String::new(), args: path })
    } else {
        Some(Jump { label: if path.is_empty() { String::new() } else { label }, exe: path, args })
    }
}

/// Reads pinned items (in pinned order) and recent items from Windows' `.automaticDestinations-ms` OLE compound file.
fn read_automatic(file: &Path) -> (Vec<Jump>, Vec<Jump>) {
    let Ok(meta) = std::fs::metadata(file) else { return (vec![], vec![]) };
    if meta.len() == 0 || meta.len() >= 16 << 20 {
        return (vec![], vec![]);
    }
    unsafe {
        let Ok(stg): Result<IStorage> = StgOpenStorage(&HSTRING::from(file.as_os_str()), None, STGM_READ | STGM_SHARE_DENY_WRITE, None, 0) else {
            return (vec![], vec![]);
        };
        let Ok(dest) = stg.OpenStream(w!("DestList"), None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0) else {
            return (vec![], vec![]);
        };
        let mut stat = STATSTG::default();
        if dest.Stat(&mut stat, STATFLAG_NONAME).is_err() {
            return (vec![], vec![]);
        }
        let size = (stat.cbSize as usize).min(4 << 20);
        if size < 32 {
            return (vec![], vec![]);
        }
        let mut data = vec![0u8; size];
        let mut got = 0u32;
        if dest.Read(data.as_mut_ptr() as _, size as u32, Some(&mut got)).is_err() {
            return (vec![], vec![]);
        }
        data.truncate(got as usize);
        if data.len() < 32 {
            return (vec![], vec![]);
        }
        let ver = u32::from_le_bytes(data[0..4].try_into().unwrap());
        let count = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
        let mut pinned_ids: Vec<(i32, u32)> = vec![];
        let mut recent_ids: Vec<u32> = vec![];
        let mut off = 32usize;
        let fixed = if ver >= 3 { 128usize } else { 112usize };
        let trailer = if ver >= 3 { 4usize } else { 0usize };
        for _ in 0..count {
            if off + fixed + 2 > data.len() {
                break;
            }
            let entry_id = u32::from_le_bytes(data[off + 88..off + 92].try_into().unwrap());
            let pin_pos = i32::from_le_bytes(data[off + 108..off + 112].try_into().unwrap());
            let slen = u16::from_le_bytes(data[off + fixed..off + fixed + 2].try_into().unwrap()) as usize;
            let next = off + fixed + 2 + slen.saturating_mul(2) + trailer;
            if next > data.len() {
                break;
            }
            if pin_pos >= 0 {
                pinned_ids.push((pin_pos, entry_id));
            } else if recent_ids.len() < 12 {
                recent_ids.push(entry_id);
            }
            off = next;
        }
        pinned_ids.sort_by_key(|(pos, _)| *pos);
        let load_entry = |entry_id: u32| -> Option<Jump> {
            let name = HSTRING::from(format!("{entry_id:x}"));
            let stm = stg.OpenStream(&name, None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0).ok()?;
            let j = load_shell_link(&stm)?;
            if j.label.is_empty() {
                None
            } else {
                Some(j)
            }
        };
        let pinned = pinned_ids.into_iter().filter_map(|(_, id)| load_entry(id)).collect();
        let recent = recent_ids.into_iter().filter_map(load_entry).collect();
        (pinned, recent)
    }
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
        unsafe { load_shell_link(&self.0) }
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
                if !j.exe.is_empty() || !j.args.is_empty() {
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

    #[test]
    fn reads_pinned_and_recent_from_automatic_destinations() {
        use windows::Win32::System::Com::StructuredStorage::StgCreateDocfile;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let tmp = std::env::temp_dir().join(format!("smooth-auto-jump-{}.automaticDestinations-ms", std::process::id()));
            let _ = std::fs::remove_file(&tmp);
            {
                let stg = StgCreateDocfile(&HSTRING::from(tmp.as_os_str()), STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, Some(0)).unwrap();
                let write_link = |name: &str, title: &str, args: &str| {
                    let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                    l.SetPath(w!(r"C:\Windows\explorer.exe")).unwrap();
                    l.SetArguments(&HSTRING::from(args)).unwrap();
                    let s = l.cast::<IPropertyStore>().unwrap();
                    s.SetValue(&TITLE, &title.into()).unwrap();
                    s.Commit().unwrap();
                    let stm = stg.CreateStream(&HSTRING::from(name), STGM_CREATE | STGM_WRITE | STGM_SHARE_EXCLUSIVE, 0, 0).unwrap();
                    l.cast::<IPersistStream>().unwrap().Save(&stm, true).unwrap();
                };
                write_link("1a", "Second Pin", "https://example.com/second.xlsx");
                write_link("1b", "First Pin", "https://example.com/first.xlsx");
                write_link("1c", "Recent Doc", "https://example.com/recent.xlsx");

                let mut dest = vec![0u8; 32];
                dest[0..4].copy_from_slice(&6u32.to_le_bytes()); // v6 DestList
                dest[4..8].copy_from_slice(&3u32.to_le_bytes()); // 3 entries
                dest[8..12].copy_from_slice(&2u32.to_le_bytes()); // 2 pinned
                let push_entry = |buf: &mut Vec<u8>, id: u32, pin: i32, key: &str| {
                    let mut entry = vec![0u8; 128];
                    entry[88..92].copy_from_slice(&id.to_le_bytes());
                    entry[108..112].copy_from_slice(&pin.to_le_bytes());
                    let u16s: Vec<u16> = key.encode_utf16().collect();
                    entry.extend_from_slice(&(u16s.len() as u16).to_le_bytes());
                    for w in u16s {
                        entry.extend_from_slice(&w.to_le_bytes());
                    }
                    entry.extend_from_slice(&0u32.to_le_bytes());
                    buf.extend_from_slice(&entry);
                };
                push_entry(&mut dest, 0x1a, 1, "second");
                push_entry(&mut dest, 0x1c, -1, "recent");
                push_entry(&mut dest, 0x1b, 0, "first");
                let stm = stg.CreateStream(w!("DestList"), STGM_CREATE | STGM_WRITE | STGM_SHARE_EXCLUSIVE, 0, 0).unwrap();
                let mut written = 0u32;
                stm.Write(dest.as_ptr() as _, dest.len() as u32, Some(&mut written)).unwrap();
                stg.Commit(STGC_DEFAULT.0 as u32).unwrap();
            }
            let (pinned, recent) = read_automatic(&tmp);
            let _ = std::fs::remove_file(&tmp);
            assert_eq!(pinned.iter().map(|j| j.label.as_str()).collect::<Vec<_>>(), ["First Pin", "Second Pin"]);
            assert_eq!(recent.iter().map(|j| j.label.as_str()).collect::<Vec<_>>(), ["Recent Doc"]);
        }
    }
}
