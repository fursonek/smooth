//! Jump lists: what an app puts into the menu of its taskbar button, such as the tabs a browser closed last, and the files
//! Windows remembers for it.
//!
//! Windows keeps two files per app, both named after a checksum of the name it knows the app by. One has what the app itself
//! put together, a row of groups full of shortcuts. The other has the files and folders opened with it, pinned ones first.
//! There is no official way to ask for the list of another program, but the files have looked the same since Windows 10.
use crate::image::{self, Pixels};
use crate::util::{take, text};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Variant::VT_EMPTY;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON, SHOW_WINDOW_CMD, SW_SHOWNORMAL};

/// What stands above a group.
#[derive(Clone, Debug, PartialEq)]
pub enum Name {
    Pinned,
    Recent,
    Frequent,
    Tasks,
    /// In the words of the app.
    Own(String),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub title: String,
    /// The file or folder, if it is one that was opened with the app.
    pub path: String,
    /// The whole shortcut, as Windows stored it.
    link: Arc<[u8]>,
}
impl Item {
    /// One that only has a name, for demonstrations and tests.
    pub fn new(title: &str, path: &str) -> Self {
        Self { title: title.into(), path: path.into(), link: Arc::new([]) }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: Name,
    pub items: Vec<Item>,
}

/// As many as Windows shows unless told otherwise, the pinned ones and the tasks not counted.
const MOST: usize = 10;
const MOST_PINNED: usize = 8;
const MOST_TASKS: usize = 8;
const ICON: i32 = 32;

/// The checksum Windows names the files after: CRC-64 of the name in capitals.
fn checksum(app: &str) -> u64 {
    app.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes).fold(u64::MAX, |sum, b| {
        let mut c = (sum ^ b as u64) & 0xFF;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x92C6_4265_D321_39A4 } else { c >> 1 };
        }
        c ^ (sum >> 8)
    })
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn words(b: &[u8], at: usize, n: usize) -> Option<String> {
    let b = b.get(at..at + n * 2)?;
    Some(text(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()))
}

/// A group in the file of the app: its name, and where its shortcuts begin and how many there are.
#[derive(Debug, PartialEq)]
struct Part {
    name: Name,
    at: usize,
    count: usize,
}
const END: [u8; 4] = 0xBABF_FBABu32.to_le_bytes();
fn parts(b: &[u8]) -> Vec<Part> {
    let mut out = vec![];
    if u32_at(b, 0) != Some(2) {
        return out;
    }
    let mut at = 12;
    for _ in 0..u32_at(b, 4).unwrap_or(0).min(50) {
        let part = || -> Option<Option<Part>> {
            Some(match u32_at(b, at)? {
                0 => {
                    let n = u16_at(b, at + 4)?;
                    let end = at + 6 + n * 2;
                    Some(Part { name: Name::Own(words(b, at + 6, n)?), at: end + 4, count: u32_at(b, end)? as usize })
                }
                // One of the lists Windows keeps itself.
                1 => match u32_at(b, at + 4)? {
                    1 => Some(Part { name: Name::Frequent, at: at + 8, count: 0 }),
                    2 => Some(Part { name: Name::Recent, at: at + 8, count: 0 }),
                    _ => None,
                },
                2 => Some(Part { name: Name::Tasks, at: at + 8, count: u32_at(b, at + 4)? as usize }),
                _ => return None,
            })
        };
        let Some(part) = part() else { break };
        out.extend(part);
        // Every group ends with the same four bytes.
        let Some(end) = b.get(at..).and_then(|rest| rest.windows(4).position(|w| w == END)) else { break };
        at += end + 4;
    }
    out
}

/// A file or folder that was opened with the app.
#[derive(Clone, Debug, PartialEq)]
struct Opened {
    /// The name of the stream with the shortcut.
    stream: String,
    path: String,
    pinned: Option<u32>,
    times: f32,
}
/// The list in the file of Windows, the last one opened first.
fn opened(b: &[u8]) -> Vec<Opened> {
    let mut out = vec![];
    let (Some(version), Some(count)) = (u32_at(b, 0), u32_at(b, 4)) else { return out };
    // Since Windows 10 there is more in front of the path, and something behind it.
    let (path, more) = if version >= 3 { (128, 4) } else { (112, 0) };
    let mut at = 32;
    for _ in 0..count.min(5000) {
        let one = || {
            let n = u16_at(b, at + path)?;
            let pin = u32_at(b, at + 108)?;
            let one = Opened { stream: format!("{:x}", u32_at(b, at + 88)?), path: words(b, at + path + 2, n)?, pinned: (pin != u32::MAX).then_some(pin), times: f32::from_bits(u32_at(b, at + 96)?) };
            Some((one, at + path + 2 + n * 2 + more))
        };
        let Some((one, next)) = one() else { break };
        out.push(one);
        at = next;
    }
    out
}

struct Storage(IStorage);
impl Storage {
    /// From a copy in memory: Explorer writes to the file whenever it likes.
    fn open(path: &Path) -> Option<Self> {
        let b = std::fs::read(path).ok()?;
        unsafe {
            let bytes = CreateILockBytesOnHGlobal(None, true).ok()?;
            let mut n = 0;
            bytes.WriteAt(0, b.as_ptr() as *const _, b.len() as u32, Some(&mut n)).ok()?;
            StgOpenStorageOnILockBytes(&bytes, None, STGM_READ | STGM_SHARE_EXCLUSIVE, None, None).ok().map(Self)
        }
    }
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        unsafe {
            let s = self.0.OpenStream(&HSTRING::from(name), None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0).ok()?;
            let mut about = STATSTG::default();
            s.Stat(&mut about, STATFLAG_NONAME).ok()?;
            let mut b = vec![0u8; about.cbSize.min(16 << 20) as usize];
            let mut n = 0;
            s.Read(b.as_mut_ptr() as *mut _, b.len() as u32, Some(&mut n)).ok().ok()?;
            b.truncate(n as usize);
            Some(b)
        }
    }
}

/// What a Store app is to be told, known to Windows as `System.AppUserModel.ActivationContext`.
const FOR_STORE_APPS: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 20 };
struct Link(IShellLinkW);
impl Link {
    /// Returns the shortcut and how many bytes it took.
    fn load(b: &[u8]) -> Option<(Self, usize)> {
        unsafe {
            let from = SHCreateMemStream(Some(b))?;
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            l.cast::<IPersistStream>().ok()?.Load(&from).ok()?;
            let mut at = 0;
            from.Seek(0, STREAM_SEEK_CUR, Some(&mut at)).ok()?;
            Some((Self(l), at as usize))
        }
    }
    fn words(&self, get: impl Fn(&IShellLinkW, &mut [u16]) -> Result<()>) -> String {
        let mut b = vec![0u16; 32_768];
        get(&self.0, &mut b).map(|_| text(&b)).unwrap_or_default()
    }
    fn path(&self) -> String {
        self.words(|l, b| unsafe { l.GetPath(b, std::ptr::null_mut(), 0) })
    }
    fn args(&self) -> String {
        self.words(|l, b| unsafe { l.GetArguments(b) })
    }
    fn dir(&self) -> String {
        self.words(|l, b| unsafe { l.GetWorkingDirectory(b) })
    }
    fn prop(&self, k: &PROPERTYKEY) -> String {
        let get = || unsafe {
            let v = self.0.cast::<IPropertyStore>().ok()?.GetValue(k).ok()?;
            (v.vt() != VT_EMPTY).then(|| PropVariantToStringAlloc(&v).map(take).ok()).flatten()
        };
        get().unwrap_or_default()
    }
    fn list(&self) -> Option<IdList> {
        let p = unsafe { self.0.GetIDList() }.ok()?;
        (!p.is_null()).then_some(IdList(p))
    }
    /// A line between two tasks and not a task.
    fn line(&self) -> bool {
        !matches!(self.prop(&PKEY_AppUserModel_IsDestListSeparator).as_str(), "" | "0")
    }
    fn title(&self) -> String {
        let own = spelled_out(&self.prop(&PKEY_Title));
        if !own.is_empty() {
            return own;
        }
        let shown = self.list().and_then(|l| unsafe { SHGetNameFromIDList(l.0, SIGDN_NORMALDISPLAY) }.ok()).map(take).unwrap_or_default();
        if !shown.is_empty() {
            return shown;
        }
        let path = self.path();
        path.trim_end_matches('\\').rsplit('\\').next().unwrap_or_default().to_string()
    }
    fn icon(&self) -> Option<Pixels> {
        let index = std::cell::Cell::new(0);
        let at = self.words(|l, b| unsafe { l.GetIconLocation(b, index.as_ptr()) });
        if !at.is_empty() {
            if let Some(p) = icon_in(&expand(&at), index.get()) {
                return Some(p);
            }
        }
        let list = self.list()?;
        crate::apps::icon_of(&unsafe { SHCreateItemFromIDList(list.0) }.ok()?, ICON)
    }
}
struct IdList(*mut ITEMIDLIST);
impl Drop for IdList {
    fn drop(&mut self) {
        unsafe { ILFree(Some(self.0)) }
    }
}

fn icon_in(path: &str, index: i32) -> Option<Pixels> {
    unsafe {
        let mut h = HICON::default();
        SHDefExtractIconW(&HSTRING::from(path), index, 0, Some(&mut h), None, ICON as u32).ok().ok()?;
        if h.is_invalid() {
            return None;
        }
        let p = image::from_hicon(h);
        let _ = DestroyIcon(h);
        p.map(image::trim)
    }
}
fn expand(s: &str) -> String {
    let mut b = vec![0u16; 32_768];
    unsafe { ExpandEnvironmentStringsW(&HSTRING::from(s), Some(&mut b)) };
    text(&b)
}
/// Names can also say where to find the name, in the language of Windows.
fn spelled_out(s: &str) -> String {
    if !s.starts_with('@') {
        return s.trim().into();
    }
    let mut b = vec![0u16; 1024];
    unsafe { SHLoadIndirectString(&HSTRING::from(s), &mut b, None) }.map(|_| text(&b).trim().to_string()).unwrap_or_default()
}

fn item(b: &[u8], path: &str) -> Option<(Item, usize)> {
    let (l, n) = Link::load(b)?;
    let title = if l.line() { String::new() } else { l.title() };
    Some((Item { title, path: path.into(), link: b[..n].into() }, n))
}
/// Reading the pictures takes longer than the rest.
pub fn icon(i: &Item) -> Option<Pixels> {
    Link::load(&i.link)?.0.icon()
}
/// Some apps leave addresses in their list that only mean something to them.
fn readable(i: &Item) -> bool {
    let address = i.title.split_once(':').is_some_and(|(scheme, rest)| scheme.len() > 1 && !rest.starts_with(' ') && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)));
    !(i.title.is_empty() || address && !i.title.contains(' '))
}
/// The shortcuts of one group.
fn items(b: &[u8], p: &Part, most: usize) -> Vec<Item> {
    const LINK: [u8; 16] = [1, 0x14, 2, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
    let mut out: Vec<Item> = vec![];
    let mut at = p.at;
    for _ in 0..p.count {
        if out.len() == most || b.get(at..at + 16) != Some(&LINK) {
            break;
        }
        let Some((i, n)) = item(&b[at + 16..], "") else { break };
        if !i.title.is_empty() {
            out.push(i);
        }
        at += 16 + n;
    }
    out
}

fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Recent"))
}
/// How many of each group fit when there is only room for some. Everybody gets the same unless they have less.
fn share(sizes: &[usize], most: usize) -> Vec<usize> {
    let mut out = vec![0; sizes.len()];
    let mut left = most;
    while left > 0 && out.iter().zip(sizes).any(|(o, s)| o < s) {
        for (o, s) in out.iter_mut().zip(sizes) {
            if *o < *s && left > 0 {
                *o += 1;
                left -= 1;
            }
        }
    }
    out
}

/// The names Windows may know an app by. A program without a name of its own goes by its path, with a number in front instead
/// of the folder if that is a well-known one.
pub fn names(id: &str, exe: &str) -> Vec<String> {
    let mut out = vec![];
    if !id.is_empty() && !id.contains(":\\") {
        out.push(id.to_string());
    }
    for path in [id, exe].into_iter().filter(|p| p.contains(":\\") && p.to_lowercase().ends_with(".exe")) {
        for f in [FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86, FOLDERID_System, FOLDERID_SystemX86, FOLDERID_Windows] {
            let Some(dir) = unsafe { SHGetKnownFolderPath(&f, KF_FLAG_DEFAULT, None) }.ok().map(take) else { continue };
            if let Some(rest) = path.get(dir.len()..).filter(|r| r.starts_with('\\') && path[..dir.len()].eq_ignore_ascii_case(&dir)) {
                out.push(format!("{{{f:?}}}{rest}"));
                break;
            }
        }
        out.push(path.to_string());
    }
    out.dedup();
    out
}

/// The jump list of the first of these names that has one.
pub fn list(names: &[String]) -> Vec<Group> {
    let Some(folder) = folder() else { return vec![] };
    names.iter().map(|n| read(&folder, n)).find(|g| !g.is_empty()).unwrap_or_default()
}
fn read(folder: &Path, name: &str) -> Vec<Group> {
    let sum = checksum(name);
    let own = std::fs::read(folder.join(format!(r"CustomDestinations\{sum:x}.customDestinations-ms"))).unwrap_or_default();
    let kept = Storage::open(&folder.join(format!(r"AutomaticDestinations\{sum:x}.automaticDestinations-ms")));
    let mut files = kept.as_ref().and_then(|k| k.read("DestList")).map(|b| opened(&b)).unwrap_or_default();
    // What is gone cannot be opened. Do not wake a sleeping network share to find out.
    files.retain(|f| !f.path.contains(":\\") || Path::new(&f.path).exists());
    let load = |v: Vec<&Opened>| -> Vec<Item> {
        let Some(k) = &kept else { return vec![] };
        v.into_iter().filter_map(|f| Some(item(&k.read(&f.stream)?, &f.path)?.0)).filter(readable).collect()
    };

    let mut parts = parts(&own);
    if parts.is_empty() && !files.is_empty() {
        parts.push(Part { name: Name::Recent, at: 0, count: 0 });
    }
    let mut pinned: Vec<&Opened> = files.iter().filter(|f| f.pinned.is_some()).collect();
    pinned.sort_by_key(|f| f.pinned);
    pinned.truncate(MOST_PINNED);
    let recent: Vec<&Opened> = files.iter().filter(|f| f.pinned.is_none()).collect();
    let mut frequent = recent.clone();
    frequent.sort_by(|a, b| b.times.total_cmp(&a.times));

    let sizes: Vec<usize> = parts
        .iter()
        .map(|p| match p.name {
            Name::Tasks => 0,
            Name::Recent | Name::Frequent => recent.len(),
            _ => p.count,
        })
        .collect();
    let room = share(&sizes, MOST);
    let mut out = vec![Group { name: Name::Pinned, items: load(pinned) }];
    for (p, room) in parts.into_iter().zip(room) {
        let items = match &p.name {
            Name::Recent => load(recent.iter().take(room).copied().collect()),
            Name::Frequent => load(frequent.iter().take(room).copied().collect()),
            Name::Tasks => items(&own, &p, MOST_TASKS),
            _ => items(&own, &p, room),
        };
        let name = match p.name {
            Name::Own(n) => Name::Own(spelled_out(&n)),
            n => n,
        };
        out.push(Group { name, items });
    }
    // The tasks come last, as Windows has it.
    out.sort_by_key(|g| g.name == Name::Tasks);
    out.retain(|g| !g.items.is_empty());
    out
}
/// Windows makes up a path for the link of a Store app. Running that says it worked, and nothing opens.
fn from_store(app: &str, path: &str) -> bool {
    app.contains('!') && !Path::new(path).is_file()
}

/// Do what an item stands for. `exe`: the program whose list it is, which opens its files.
pub fn open(i: &Item, exe: &str) -> bool {
    let Some((l, _)) = Link::load(&i.link) else { return false };
    let own = exe.contains(":\\") && !exe.to_lowercase().ends_with("\\explorer.exe") && Path::new(exe).is_file();
    if own && !i.path.is_empty() && Path::new(&i.path).is_file() {
        return crate::util::run(exe, &format!("\"{}\"", i.path), false);
    }
    let (mut args, app) = (l.args(), l.prop(&PKEY_AppUserModel_ID));
    if args.is_empty() {
        args = l.prop(&FOR_STORE_APPS);
    }
    unsafe {
        if from_store(&app, &l.path()) {
            let done =
                || CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_ALL)?.ActivateApplication(&HSTRING::from(&app), &HSTRING::from(&args), AO_NONE);
            return done().is_ok();
        }
        let Some(list) = l.list() else { return false };
        let (args, dir) = (HSTRING::from(expand(&args)), HSTRING::from(expand(&l.dir())));
        let mut e = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpParameters: PCWSTR(args.as_ptr()),
            lpDirectory: PCWSTR(dir.as_ptr()),
            nShow: l.0.GetShowCmd().unwrap_or(SHOW_WINDOW_CMD(SW_SHOWNORMAL.0)).0,
            lpIDList: list.0 as *mut _,
            ..Default::default()
        };
        ShellExecuteExW(&mut e).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_named_after_the_app() {
        assert_eq!(checksum("Microsoft.Windows.Explorer"), 0xf01b_4d95_cf55_d32a);
        assert_eq!(checksum("Chrome"), 0x5d69_6d52_1de2_38c3);
        assert_eq!(checksum("chrome"), checksum("CHROME"));
        assert_eq!(checksum(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\notepad.exe"), 0x9b9c_dc69_c1c2_4e2b);
    }
    #[test]
    fn a_store_app_is_told_apart() {
        let real = std::env::current_exe().unwrap();
        assert!(from_store("Some_123!App", r"C:\Users\me\Desktop\Some_123!App"));
        assert!(from_store("Some_123!App", ""));
        assert!(!from_store("Some_123!App", &real.to_string_lossy()));
        assert!(!from_store("Chrome", ""));
    }
    #[test]
    fn a_program_goes_by_its_folder() {
        let windows = std::env::var("SystemRoot").unwrap();
        let n = names("", &format!(r"{windows}\System32\notepad.exe"));
        assert_eq!(n[0].to_uppercase(), r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\NOTEPAD.EXE");
        assert_eq!(names("Chrome", r"D:\Apps\chrome.exe"), ["Chrome", r"D:\Apps\chrome.exe"]);
        assert_eq!(names(r"D:\a.exe", r"D:\a.exe"), [r"D:\a.exe"]);
        assert_eq!(names(r"D:\Some page.lnk", ""), [""; 0]);
    }
    #[test]
    fn groups_of_an_app() {
        let mut b: Vec<u8> = [2u32, 4, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        let put = |b: &mut Vec<u8>, v: &[u32]| v.iter().for_each(|v| b.extend(v.to_le_bytes()));
        put(&mut b, &[1, u32::MAX, 0xBABF_FBAB]);
        put(&mut b, &[0]);
        b.extend([2, 0, b'H', 0, b'i', 0]);
        put(&mut b, &[3, 77, 0xBABF_FBAB, 1, 2, 0xBABF_FBAB, 2, 1, 0xBABF_FBAB]);
        assert_eq!(parts(&b), [Part { name: Name::Own("Hi".into()), at: 38, count: 3 }, Part { name: Name::Recent, at: 54, count: 0 }, Part { name: Name::Tasks, at: 66, count: 1 }]);
        // Cut off anywhere, it is a shorter list and nothing worse.
        for n in 0..b.len() {
            assert!(parts(&b[..n]).len() <= 3);
        }
        assert!(parts(&[9; 400]).is_empty());
    }
    #[test]
    fn files_opened_with_an_app() {
        let entry = |stream: u32, times: f32, pin: u32, path: &str| {
            let mut b = vec![0u8; 128];
            b[88..92].copy_from_slice(&stream.to_le_bytes());
            b[96..100].copy_from_slice(&times.to_le_bytes());
            b[108..112].copy_from_slice(&pin.to_le_bytes());
            b.extend((path.encode_utf16().count() as u16).to_le_bytes());
            b.extend(path.encode_utf16().flat_map(u16::to_le_bytes));
            b.extend([0; 4]);
            b
        };
        let mut b = vec![0u8; 32];
        b[0] = 4;
        b[4] = 2;
        b.extend(entry(26, 1.5, u32::MAX, r"C:\Zażółć.txt"));
        b.extend(entry(3, 9.0, 0, r"C:\b"));
        let v = opened(&b);
        assert_eq!(v[0], Opened { stream: "1a".into(), path: r"C:\Zażółć.txt".into(), pinned: None, times: 1.5 });
        assert_eq!((v[1].stream.as_str(), v[1].pinned, v.len()), ("3", Some(0), 2));
        for n in 0..b.len() {
            assert!(opened(&b[..n]).len() <= 2);
        }
    }
    #[test]
    fn room_is_shared() {
        assert_eq!(share(&[20], 10), [10]);
        assert_eq!(share(&[5, 3], 10), [5, 3]);
        assert_eq!(share(&[9, 0, 2, 9], 10), [4, 0, 2, 4]);
        assert!(share(&[], 10).is_empty());
    }
    /// A shortcut that is written, read back and opened, the way Windows stores them.
    #[test]
    fn a_task_is_run_with_its_arguments() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let dir = std::env::temp_dir().join(format!("smooth jump {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let done = dir.join("done.txt");
        let bytes = unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(&HSTRING::from(expand(r"%SystemRoot%\System32\cmd.exe"))).unwrap();
            l.SetArguments(&HSTRING::from("/c echo yes>done.txt")).unwrap();
            l.SetWorkingDirectory(&HSTRING::from(dir.as_os_str())).unwrap();
            l.SetShowCmd(SHOW_WINDOW_CMD(7)).unwrap();
            let s = SHCreateMemStream(None).unwrap();
            l.cast::<IPersistStream>().unwrap().Save(&s, true).unwrap();
            let mut n = 0;
            s.Seek(0, STREAM_SEEK_CUR, Some(&mut n)).unwrap();
            s.Seek(0, STREAM_SEEK_SET, None).unwrap();
            let mut b = vec![0u8; n as usize];
            s.Read(b.as_mut_ptr() as *mut _, b.len() as u32, None).ok().unwrap();
            b
        };
        let long = [bytes.as_slice(), &[7; 40]].concat();
        let (i, n) = item(&long, "").unwrap();
        assert_eq!((n, i.link.len(), i.title.is_empty()), (bytes.len(), bytes.len(), false), "it knows where it ends");
        assert!(open(&i, ""));
        let there = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            std::fs::read_to_string(&done).is_ok_and(|t| t.trim() == "yes")
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert!(there);
    }
    #[test]
    #[ignore = "shows what is on this computer"]
    fn on_this_computer() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for a in crate::apps::installed() {
            let since = std::time::Instant::now();
            let list = list(&names(&a.id, &a.target));
            if list.is_empty() {
                continue;
            }
            println!("{} in {:?}", a.id, since.elapsed());
            for g in list {
                println!("  {:?}: {}", g.name, g.items.len());
                for i in &g.items {
                    let l = Link::load(&i.link).unwrap().0;
                    assert!(!i.title.is_empty());
                    println!("    icon {:?}, file {}, arguments {}, for a Store app {}", icon(i).map(|p| p.w), !i.path.is_empty(), l.args().len(), l.prop(&FOR_STORE_APPS).len());
                }
            }
        }
    }
}
