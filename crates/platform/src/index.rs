//! The names of all files on the disks of this computer, without a service and without an administrator.
//!
//! The first time every folder is listed, which takes a minute or two for millions of files and happens in the background.
//! After that the journal that NTFS keeps by itself says in which folders something has changed, and only those are listed
//! again. Nobody watches anything in between: the journal is read when a search is opened, and now and then so that it does
//! not run over. What is kept is mapped from a file, see `smooth_core::index`.
use crate::files::Hit;
use crate::util;
use smooth_core::date::Date;
use smooth_core::index::*;
use smooth_core::query;
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::BufWriter;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, PoisonError, RwLock};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
use windows::Win32::System::IO::DeviceIoControl;

struct Disk {
    letter: char,
    index: Index,
    file: PathBuf,
    /// How far the journal had been followed when that was last written down.
    saved: u64,
}

static DISKS: RwLock<Vec<Disk>> = RwLock::new(vec![]);
/// Only one at a time changes anything.
static BUSY: Mutex<()> = Mutex::new(());
static WANTED: AtomicBool = AtomicBool::new(false);
/// How many files and folders have been found so far, while a disk is read for the first time.
static FOUND: AtomicU32 = AtomicU32::new(0);

/// How many files and folders are known, and whether a disk is still being read.
pub fn state() -> (usize, bool) {
    match FOUND.load(Relaxed) {
        0 => (DISKS.read().unwrap_or_else(PoisonError::into_inner).iter().map(|d| d.index.files()).sum(), false),
        n => (n as usize, true),
    }
}

/// Bring the lists up to date, and make those that are missing. Takes from a few milliseconds to a few minutes, and returns
/// at once when somebody else is at it. `false`: nothing has changed.
pub fn update() -> bool {
    WANTED.store(true, Relaxed);
    let Ok(_one) = BUSY.try_lock() else { return false };
    let mut changed = false;
    for letter in crate::stats::fixed() {
        let Some(volume) = Volume::open(letter) else { continue };
        let known = || DISKS.read().unwrap_or_else(PoisonError::into_inner).iter().any(|d| d.letter == letter);
        if !known() {
            if let Some(d) = load(letter) {
                DISKS.write().unwrap_or_else(PoisonError::into_inner).push(d);
            }
        }
        changed |= match follow(&volume) {
            Some(changed) => {
                keep(&volume, false);
                changed
            }
            // There is no list yet, or the journal does not go back far enough. An old list is better than none until then.
            None => read(&volume).is_some(),
        };
    }
    if !WANTED.load(Relaxed) {
        forget();
    }
    changed
}
/// Write down what has changed, before the program ends.
pub fn save() {
    let Ok(_one) = BUSY.try_lock() else { return };
    let letters: Vec<char> = DISKS.read().unwrap_or_else(PoisonError::into_inner).iter().map(|d| d.letter).collect();
    letters.into_iter().filter_map(Volume::open).for_each(|v| keep(&v, true));
}
/// Nobody is searching any more: let go of what was brought in for it. It stays at hand for as long as nobody else needs the memory.
pub fn rest() {
    for d in DISKS.read().unwrap_or_else(PoisonError::into_inner).iter() {
        let b = d.index.mapped();
        // For pages that were never locked, unlocking them takes them away, and says that this was an error.
        let _ = unsafe { VirtualUnlock(b.as_ptr() as *const _, b.len()) };
    }
}
/// Nobody wants it any more: the lists go, also from the disk.
pub fn off() {
    WANTED.store(false, Relaxed);
    // Whoever is at it notices, and does this in the end.
    if let Ok(_one) = BUSY.try_lock() {
        forget();
    }
}
fn forget() {
    DISKS.write().unwrap_or_else(PoisonError::into_inner).clear();
    for f in kept(None) {
        let _ = std::fs::remove_file(f);
    }
}

/// `None` when there are no lists, and somebody else has to be asked.
pub fn search(query: &str, max: usize, current: &(dyn Fn() -> bool + Sync)) -> Option<Vec<Hit>> {
    let disks = DISKS.read().unwrap_or_else(PoisonError::into_inner);
    if disks.is_empty() {
        return None;
    }
    let Some(ask) = Ask::new(&query::parse(query, Date::of(util::local_now())), &util::to_utc) else { return Some(vec![]) };
    let mut found: Vec<_> = disks.iter().flat_map(|d| d.index.search(&ask, current).into_iter().map(move |h| (h.key, d, h))).collect();
    found.sort_by_key(|f| f.0);
    let real = found.into_iter().take_while(|_| current()).filter_map(|(_, d, h)| {
        let folder = d.index.path(h.up)?;
        // Shortcuts to apps are found as apps.
        if folder.contains(r"\Start Menu\") {
            return None;
        }
        let (name, size) = look(&format!("{folder}\\{}", h.name))?;
        (!ask.sized() || ask.fits(size)).then(|| Hit { path: format!("{folder}\\{name}"), name, folder: h.folder })
    });
    Some(real.take(max).collect())
}
/// The name as it is written, and the size, of what is still there.
fn look(path: &str) -> Option<(String, u64)> {
    let mut d = WIN32_FIND_DATAW::default();
    unsafe {
        let h = FindFirstFileExW(&HSTRING::from(format!(r"\\?\{path}")), FindExInfoBasic, &mut d as *mut _ as _, FindExSearchNameMatch, None, FIND_FIRST_EX_FLAGS(0)).ok()?;
        let _ = FindClose(h);
    }
    Some((util::text(&d.cFileName), (d.nFileSizeHigh as u64) << 32 | d.nFileSizeLow as u64))
}

/// A disk, for its journal and for opening folders by their id.
struct Volume {
    letter: char,
    root: File,
    id: u64,
}
impl Volume {
    /// `None` for a disk without a journal, which is any that is not NTFS.
    fn open(letter: char) -> Option<Volume> {
        let share = (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0;
        let root = OpenOptions::new().access_mode(FILE_TRAVERSE.0).share_mode(share).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(format!(r"{letter}:\")).ok()?;
        let mut i = BY_HANDLE_FILE_INFORMATION::default();
        unsafe { GetFileInformationByHandle(HANDLE(root.as_raw_handle()), &mut i) }.ok()?;
        let v = Volume { letter, root, id: (i.nFileIndexHigh as u64) << 32 | i.nFileIndexLow as u64 };
        v.journal().map(|_| v)
    }
    fn control(&self, code: u32, ask: &[u8], answer: &mut [u64]) -> Option<usize> {
        let mut n = 0;
        let ask = (!ask.is_empty()).then_some((ask.as_ptr() as *const _, ask.len() as u32));
        unsafe {
            DeviceIoControl(HANDLE(self.root.as_raw_handle()), code, ask.map(|a| a.0), ask.map_or(0, |a| a.1), Some(answer.as_mut_ptr() as _), size_of_val(answer) as u32, Some(&mut n), None).ok()?;
        }
        Some(n as usize)
    }
    /// Its id, the first record that is still there, where the next one will be, and how long it may get.
    fn journal(&self) -> Option<[u64; 4]> {
        let mut b = [0u64; 10];
        let n = self.control(FSCTL_QUERY_USN_JOURNAL, &[], &mut b)?;
        (n >= 56).then_some([b[0], b[1], b[2], b[5]])
    }
    fn mark(&self) -> Option<Mark> {
        self.journal().map(|[journal, _, next, _]| Mark { journal, next })
    }

    /// What has happened since. `None` when the journal does not say any more.
    fn news(&self, since: Mark) -> Option<News> {
        let [journal, first, end, _] = self.journal()?;
        if journal != since.journal || since.next < first || since.next > end {
            return None;
        }
        let mut news = News { mark: since, ..Default::default() };
        let mut b = vec![0u64; 1 << 15];
        while news.mark.next < end {
            // Whose names these are is kept from those who are not administrators, but not where it was.
            let ask = READ_USN_JOURNAL_DATA_V0 { StartUsn: news.mark.next as i64, ReasonMask: REASONS, UsnJournalID: journal, ..Default::default() };
            let ask = unsafe { std::slice::from_raw_parts(&ask as *const _ as *const u8, size_of_val(&ask)) };
            let n = self.control(FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, ask, &mut b)?;
            let bytes = unsafe { std::slice::from_raw_parts(b.as_ptr() as *const u8, n) };
            let next = b[0];
            records(bytes.get(8..)?, &mut news);
            if next <= news.mark.next {
                break;
            }
            news.mark.next = next;
        }
        Some(news)
    }

    fn list(&self, id: u64, buf: &mut [u64]) -> Option<Vec<Entry>> {
        let what = FILE_ID_DESCRIPTOR { dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32, Type: FileIdType, Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: id as i64 } };
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let mut out = vec![];
        unsafe {
            let h = OpenFileById(HANDLE(self.root.as_raw_handle()), &what, FILE_LIST_DIRECTORY.0, share, None, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).ok()?;
            let folder = File::from_raw_handle(h.0);
            loop {
                match GetFileInformationByHandleEx(HANDLE(folder.as_raw_handle()), FileIdBothDirectoryInfo, buf.as_mut_ptr() as _, size_of_val(buf) as u32) {
                    Ok(()) => entries(std::slice::from_raw_parts(buf.as_ptr() as *const u8, size_of_val(buf)), &mut out),
                    Err(e) if e.code() == ERROR_NO_MORE_FILES.to_hresult() => return Some(out),
                    Err(_) => return None,
                }
            }
        }
    }
}

/// Everything that makes a list look different: files that come, go, get another name, or are written to.
const REASONS: u32 = USN_REASON_DATA_OVERWRITE
    | USN_REASON_DATA_EXTEND
    | USN_REASON_DATA_TRUNCATION
    | USN_REASON_FILE_CREATE
    | USN_REASON_FILE_DELETE
    | USN_REASON_RENAME_NEW_NAME
    | USN_REASON_RENAME_OLD_NAME
    | USN_REASON_HARD_LINK_CHANGE
    | USN_REASON_REPARSE_POINT_CHANGE
    | USN_REASON_BASIC_INFO_CHANGE;

#[derive(Debug, Default, PartialEq)]
struct News {
    mark: Mark,
    /// Folders in which something has changed.
    folders: HashSet<u64>,
    gone: HashSet<u64>,
    /// Folders with another name or place, and where they are.
    moved: HashMap<u64, u64>,
}
fn number<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> {
    b.get(at..)?.first_chunk().copied()
}
/// One `USN_RECORD_V2` after the other.
fn records(mut b: &[u8], news: &mut News) {
    let mut one = || {
        let r = b.get(..u32::from_le_bytes(number(b, 0)?) as usize).filter(|r| r.len() >= 60)?;
        b = &b[r.len()..];
        if u16::from_le_bytes(number(r, 4)?) == 2 {
            let (id, up) = (u64::from_le_bytes(number(r, 8)?), u64::from_le_bytes(number(r, 16)?));
            let (why, is) = (u32::from_le_bytes(number(r, 40)?), u32::from_le_bytes(number(r, 52)?));
            news.folders.insert(up);
            if is & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
                if why & USN_REASON_FILE_DELETE != 0 {
                    news.gone.insert(id);
                } else if why & USN_REASON_RENAME_NEW_NAME != 0 {
                    news.moved.insert(id, up);
                }
            }
        }
        Some(())
    };
    while one().is_some() {}
}
/// One `FILE_ID_BOTH_DIR_INFO` after the other.
fn entries(b: &[u8], out: &mut Vec<Entry>) {
    let mut at = 0;
    let mut one = || {
        let e = b.get(at..)?;
        let next = u32::from_le_bytes(number(e, 0)?) as usize;
        let is = u32::from_le_bytes(number(e, 56)?);
        let name = e.get(104..)?.get(..u32::from_le_bytes(number(e, 60)?) as usize)?;
        let name = String::from_utf16_lossy(&name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>());
        if name != "." && name != ".." {
            let folder = is & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
            // For these the tag is where the size of the extended attributes would be. One that stands for another place would
            // list what is there twice, or for ever. The folders of a cloud are of another kind.
            const ELSEWHERE: u32 = 0x2000_0000;
            let link = is & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && u32::from_le_bytes(number(e, 64)?) & ELSEWHERE != 0;
            out.push(Entry {
                name,
                id: if folder && !link { u64::from_le_bytes(number(e, 96)?) } else { 0 },
                folder,
                hidden: is & FILE_ATTRIBUTE_HIDDEN.0 != 0,
                size: u64::from_le_bytes(number(e, 40)?),
                changed: minutes(i64::from_le_bytes(number(e, 24)?)),
            });
        }
        at += next;
        (next > 0).then_some(())
    };
    while one().is_some() {}
}
/// From tenths of a microsecond since 1601.
fn minutes(filetime: i64) -> u32 {
    u32::try_from((filetime / 10_000_000 - 11_644_473_600) / 60).unwrap_or(0)
}

/// Follow the journal. `None` when there is no list or the journal does not go back that far, or else whether anything has changed.
fn follow(v: &Volume) -> Option<bool> {
    fn with<T>(v: &Volume, f: impl FnOnce(&mut Index) -> T) -> Option<T> {
        DISKS.write().unwrap_or_else(PoisonError::into_inner).iter_mut().find(|d| d.letter == v.letter).map(|d| f(&mut d.index))
    }
    let news = v.news(with(v, |i| i.mark)?)?;
    let known: Vec<(u64, u32)> = with(v, |i| news.folders.iter().filter_map(|id| Some((*id, i.find(*id)?))).collect())?;
    let mut buf = vec![0u64; 1 << 13];
    let mut unread = vec![];
    // Whoever searches meanwhile only waits for a list to be put in, and not for the disk.
    for (id, n) in known {
        if let Some(entries) = v.list(id, &mut buf) {
            unread.extend(with(v, |i| i.put(n, &entries))?);
        }
    }
    while let Some(u) = unread.pop() {
        if !WANTED.load(Relaxed) {
            return Some(false);
        }
        let entries = v.list(u.id, &mut buf).unwrap_or_default();
        unread.extend(with(v, |i| i.add(&u, &entries))?);
    }
    with(v, |i| {
        let away = news.moved.iter().filter(|(_, up)| i.find(**up).is_none()).map(|(id, _)| id);
        let gone: Vec<u32> = news.gone.iter().chain(away).filter_map(|id| i.find(*id)).collect();
        i.remove(&gone);
        i.mark = news.mark;
    })?;
    Some(!news.folders.is_empty())
}

/// List every folder of a disk.
fn read(v: &Volume) -> Option<()> {
    struct Work {
        unread: Vec<Unread>,
        busy: usize,
    }
    let mark = v.mark()?;
    let stamp = stamp();
    let file = path(v.letter, stamp, "idx");
    std::fs::create_dir_all(util::data_dir()).ok()?;
    let to = Mutex::new(Builder::new(BufWriter::with_capacity(1 << 20, File::create(&file).ok()?)).ok()?);
    let work = Mutex::new(Work { unread: vec![Unread { id: v.id, at: Place { up: 0, title: format!("{}:", v.letter), quiet: false } }], busy: 0 });
    let (more, failed) = (Condvar::new(), AtomicBool::new(false));
    // Half of the processor at most, and whatever else wants it goes first.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 4);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
                let mut buf = vec![0u64; 1 << 13];
                loop {
                    let mut w = work.lock().unwrap_or_else(PoisonError::into_inner);
                    let next = loop {
                        if failed.load(Relaxed) || !WANTED.load(Relaxed) {
                            break None;
                        }
                        match w.unread.pop() {
                            Some(u) => break Some(u),
                            None if w.busy == 0 => break None,
                            None => w = more.wait(w).unwrap_or_else(PoisonError::into_inner),
                        }
                    };
                    let Some(u) = next else { break more.notify_all() };
                    w.busy += 1;
                    drop(w);
                    let entries = v.list(u.id, &mut buf).unwrap_or_default();
                    let list = List::new(&entries);
                    let mut t = to.lock().unwrap_or_else(PoisonError::into_inner);
                    let n = t.add(u.id, &u.at, &list);
                    FOUND.store(t.files().max(1), Relaxed);
                    drop(t);
                    let mut w = work.lock().unwrap_or_else(PoisonError::into_inner);
                    w.busy -= 1;
                    match n {
                        Ok(n) => {
                            let inside = entries.into_iter().filter(|e| e.id != 0 && !skipped(&u.at.title, &e.name));
                            w.unread.extend(inside.map(|e| Unread { id: e.id, at: Place { up: n, quiet: u.at.quiet || quiet(&e.name, e.hidden), title: e.name } }));
                        }
                        // The disk is full.
                        Err(_) => failed.store(true, Relaxed),
                    }
                    drop(w);
                    more.notify_all();
                }
            });
        }
    });
    FOUND.store(0, Relaxed);
    let to = to.into_inner().unwrap_or_else(PoisonError::into_inner);
    let whole = !failed.load(Relaxed) && WANTED.load(Relaxed) && to.finish(stamp, mark).is_ok();
    let Some(index) = whole.then(|| open(&file)).flatten() else {
        let _ = std::fs::remove_file(&file);
        return None;
    };
    put(v.letter, index, file);
    Some(())
}
/// Use a new list from now on. The file of the old one can only go once nobody looks at it.
fn put(letter: char, index: Index, file: PathBuf) {
    let new = Disk { letter, saved: index.mark.next, index, file };
    let mut disks = DISKS.write().unwrap_or_else(PoisonError::into_inner);
    match disks.iter_mut().find(|d| d.letter == letter) {
        Some(d) => *d = new,
        None => disks.push(new),
    }
    let used: Vec<_> = disks.iter().map(|d| d.file.clone()).collect();
    drop(disks);
    for f in kept(Some(letter)).into_iter().filter(|f| !used.contains(f)) {
        let _ = std::fs::remove_file(f);
    }
}
/// Write down what has changed: `now`, or when the journal might run over before the next time.
fn keep(v: &Volume, now: bool) {
    let disks = DISKS.read().unwrap_or_else(PoisonError::into_inner);
    let (Some(d), Some([.., long])) = (disks.iter().find(|d| d.letter == v.letter), v.journal()) else { return };
    if d.index.stale() {
        let stamp = stamp();
        let file = path(v.letter, stamp, "idx");
        let new = File::create(&file).and_then(|f| d.index.write(BufWriter::with_capacity(1 << 20, f), stamp).map(drop)).ok().and_then(|_| open(&file));
        drop(disks);
        match new {
            Some(index) => put(v.letter, index, file),
            None => _ = std::fs::remove_file(file),
        }
    } else if d.index.mark.next > d.saved + if now { 0 } else { long / 4 } {
        let (file, to, next, kept) = (d.file.with_extension("new"), d.file.with_extension("tmp"), d.index.mark.next, d.index.later());
        drop(disks);
        if std::fs::write(&to, kept).and_then(|_| std::fs::rename(&to, file)).is_ok() {
            if let Some(d) = DISKS.write().unwrap_or_else(PoisonError::into_inner).iter_mut().find(|d| d.letter == v.letter) {
                d.saved = next;
            }
        }
    }
}

fn stamp() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
fn path(letter: char, stamp: u64, ending: &str) -> PathBuf {
    util::data_dir().join(format!("files-{}-{stamp}.{ending}", letter.to_ascii_lowercase()))
}
/// The files with the list of one disk, or of all.
fn kept(letter: Option<char>) -> Vec<PathBuf> {
    let start = letter.map_or("files-".into(), |l| format!("files-{}-", l.to_ascii_lowercase()));
    let ours = |p: &Path| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&start)) && p.extension().is_some_and(|e| ["idx", "new", "tmp"].iter().any(|x| e == *x));
    std::fs::read_dir(util::data_dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| ours(p)).collect()
}
fn open(file: &Path) -> Option<Index> {
    Some(Index::new(Base::open(Box::new(Map::open(file)?))?))
}
fn load(letter: char) -> Option<Disk> {
    let mut files: Vec<PathBuf> = kept(Some(letter)).into_iter().filter(|p| p.extension().is_some_and(|e| e == "idx")).collect();
    // The time is in the name.
    files.sort();
    files.into_iter().rev().find_map(|file| {
        let mut index = open(&file)?;
        if let Ok(b) = std::fs::read(file.with_extension("new")) {
            index.restore(&b);
        }
        Some(Disk { letter, saved: index.mark.next, index, file })
    })
}

/// A file as if it were in memory. It is never written to again, only made anew under another name.
struct Map {
    at: MEMORY_MAPPED_VIEW_ADDRESS,
    len: usize,
}
unsafe impl Send for Map {}
unsafe impl Sync for Map {}
impl Map {
    fn open(file: &Path) -> Option<Map> {
        let f = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(file).ok()?;
        let len = usize::try_from(f.metadata().ok()?.len()).ok().filter(|n| *n > 0)?;
        unsafe {
            let m = CreateFileMappingW(HANDLE(f.as_raw_handle()), None, PAGE_READONLY, 0, 0, None).ok()?;
            let at = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
            let _ = CloseHandle(m);
            (!at.Value.is_null()).then_some(Map { at, len })
        }
    }
}
impl AsRef<[u8]> for Map {
    fn as_ref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.at.Value as *const u8, self.len) }
    }
}
impl Drop for Map {
    fn drop(&mut self) {
        let _ = unsafe { UnmapViewOfFile(self.at) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn record(id: u64, up: u64, why: u32, is: u32) -> Vec<u8> {
        let mut r = vec![0u8; 64];
        r[0] = 64;
        r[4] = 2;
        r[8..16].copy_from_slice(&id.to_le_bytes());
        r[16..24].copy_from_slice(&up.to_le_bytes());
        r[40..44].copy_from_slice(&why.to_le_bytes());
        r[52..56].copy_from_slice(&is.to_le_bytes());
        r
    }
    #[test]
    fn the_journal_says_where_something_happened() {
        let dir = FILE_ATTRIBUTE_DIRECTORY.0;
        let b = [
            record(1, 10, USN_REASON_FILE_CREATE, 0),
            record(2, 10, USN_REASON_FILE_DELETE, 0),
            record(3, 11, USN_REASON_FILE_DELETE, dir),
            record(4, 12, USN_REASON_RENAME_NEW_NAME, dir),
            record(4, 13, USN_REASON_RENAME_NEW_NAME, dir),
        ];
        let mut news = News::default();
        records(&b.concat(), &mut news);
        assert_eq!(news, News { mark: Mark::default(), folders: [10, 11, 12, 13].into(), gone: [3].into(), moved: [(4, 13)].into() });
        // Half a record, or one that says it is longer or shorter than it is, is the end.
        for n in 0..64 {
            records(&b[0][..n], &mut News::default());
        }
        let mut short = b.concat();
        short[0] = 0;
        let mut news = News::default();
        records(&short, &mut news);
        assert!(news.folders.is_empty());
    }
    #[test]
    fn a_time_of_a_file_in_minutes() {
        assert_eq!(minutes(116_444_736_000_000_000), 0);
        assert_eq!(minutes(116_444_736_000_000_000 + 90 * 600_000_000), 90);
        assert_eq!((minutes(0), minutes(-1), minutes(i64::MAX)), (0, 0, 0), "what cannot be is nothing");
    }
    /// A folder of its own: what is listed by its id, and what changes there.
    #[test]
    fn a_folder_is_listed_and_followed() {
        let dir = std::env::temp_dir().join(format!("smooth-index-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Inside")).unwrap();
        std::fs::write(dir.join("Größe.TXT"), [0; 1500]).unwrap();
        let id = |p: &Path| {
            let f = OpenOptions::new().access_mode(FILE_TRAVERSE.0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(p).unwrap();
            let mut i = BY_HANDLE_FILE_INFORMATION::default();
            unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut i) }.unwrap();
            (i.nFileIndexHigh as u64) << 32 | i.nFileIndexLow as u64
        };
        // Not every disk has a journal.
        if let Some(v) = dir.to_str().and_then(|d| d.chars().next()).and_then(Volume::open) {
            let mut buf = vec![0u64; 1 << 9];
            let mut l = v.list(id(&dir), &mut buf).unwrap();
            l.sort_by(|a, b| a.name.cmp(&b.name));
            assert_eq!((l.len(), l[0].name.as_str(), l[0].size, l[0].folder, l[0].id), (2, "Größe.TXT", 1500, false, 0));
            assert_eq!((l[1].name.as_str(), l[1].folder, l[1].id), ("Inside", true, id(&dir.join("Inside"))));
            assert!((l[0].changed as i64 - util::now() / 60).abs() <= 1);
            let mark = v.mark().unwrap();
            std::fs::write(dir.join("Inside").join("new.txt"), "x").unwrap();
            let news = v.news(mark).unwrap();
            assert!(news.folders.contains(&id(&dir.join("Inside"))) && news.mark.next > mark.next);
            assert_eq!(v.news(Mark { journal: 1, ..mark }), None, "another journal");
            // More than fits into the buffer at once.
            for n in 0..100 {
                std::fs::write(dir.join("Inside").join(format!("{n}.txt")), "").unwrap();
            }
            assert_eq!(v.list(id(&dir.join("Inside")), &mut buf).unwrap().len(), 101);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn a_name_is_given_as_it_is_written() {
        let file = std::env::temp_dir().join(format!("Smooth-Look-{}.TXT", std::process::id()));
        std::fs::write(&file, [0; 7]).unwrap();
        let low = file.to_str().unwrap().to_lowercase();
        assert_eq!(look(&low), Some((file.file_name().unwrap().to_str().unwrap().into(), 7)));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(look(&low), None);
    }
}
