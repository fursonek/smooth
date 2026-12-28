//! The names of all files on a disk: how they are kept, how what has changed gets in, and how a few of them are found.
//!
//! Folders are listed one at a time, and the list of each stays together: the names in small letters, one per line, which
//! makes them one long text to look through, with the last change and the size of each kept apart. `Base` is such a list in
//! a file. It never changes and need not be in memory: Windows brings the parts that are looked at, and takes them back by
//! itself. A folder in which something has changed is listed anew, and its new list, kept in memory, stands in for the old
//! one, until there are so many of them that all goes into a new file.
use crate::date::DAY;
use crate::query::{Limits, Query};
use memchr::memmem::Finder;
use memchr::{memchr, memchr_iter, memrchr};
use std::collections::{BinaryHeap, HashMap};
use std::io::{Error, Result, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const MAGIC: &[u8; 8] = b"SmoothF1";
const LATER: &[u8; 8] = b"SmoothL1";
const HEAD: usize = 64;
/// Bytes for each folder in the file: the folder it is in, where its names begin, its first entry, where its own name
/// begins, and whether it is quiet.
const FOLDER: usize = 20;
/// The size of a folder, which has none.
const NO_SIZE: u8 = u8::MAX;
/// How many are worth a closer look in the end. Some may be gone by then, or not quite have the size.
pub const BEST: usize = 400;

/// Something in a folder, as Windows tells it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub id: u64,
    pub folder: bool,
    pub hidden: bool,
    pub size: u64,
    /// Minutes since 1970 in UTC.
    pub changed: u32,
}

/// Where a folder is, and whether what is in it is rarely what somebody looks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub up: u32,
    pub title: String,
    pub quiet: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    names: Vec<u8>,
    changed: Vec<u32>,
    sizes: Vec<u8>,
}
impl List {
    pub fn new(entries: &[Entry]) -> List {
        let mut l = List::default();
        for e in entries {
            fold(&e.name, &mut l.names);
            l.names.push(b'\n');
            l.changed.push(e.changed);
            l.sizes.push(if e.folder { NO_SIZE } else { bits(e.size) });
        }
        l
    }
}

/// In small letters, but always as many letters as before, so that Windows still takes it for the same name.
fn fold(text: &str, out: &mut Vec<u8>) {
    for c in text.chars() {
        let mut low = c.to_lowercase();
        let c = match (low.next(), low.next()) {
            (Some(l), None) => l,
            _ => c,
        };
        out.extend(if c == '\n' { ' ' } else { c }.encode_utf8(&mut [0; 4]).as_bytes());
    }
}
fn folded(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    fold(text, &mut out);
    out
}
/// How many binary digits a size has. One byte is enough to leave out nearly all files that are too small or too large.
fn bits(size: u64) -> u8 {
    (u64::BITS - size.leading_zeros()) as u8
}

/// Folders whose files come after all others: nobody made them by hand.
pub fn quiet(title: &str, hidden: bool) -> bool {
    const NAMES: [&str; 8] = ["node_modules", "windows", "program files", "program files (x86)", "programdata", "appdata", "target", "__pycache__"];
    hidden || title.starts_with(['.', '$']) || NAMES.iter().any(|n| n.eq_ignore_ascii_case(title))
}
/// Folders that are left out: what was thrown away, second names of what is elsewhere in Windows, and the inside of Git.
pub fn skipped(up: &str, title: &str) -> bool {
    let is = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    is(title, "$recycle.bin") || is(title, "system volume information") || is(up, "windows") && is(title, "winsxs") || is(up, ".git") && is(title, "objects")
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..).and_then(|b| b.first_chunk()).map_or(0, |c| u32::from_le_bytes(*c))
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..).and_then(|b| b.first_chunk()).map_or(0, |c| u64::from_le_bytes(*c))
}

/// How far the journal of the disk has been followed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    pub journal: u64,
    pub next: u64,
}

/// Writes a new file. The names go out at once, and only the little that is known of each folder stays in memory.
pub struct Builder<W> {
    to: W,
    names: u64,
    files: u32,
    changed: Vec<u8>,
    sizes: Vec<u8>,
    folders: Vec<u8>,
    ids: Vec<(u64, u32)>,
    titles: Vec<u8>,
}
impl<W: Write + Seek> Builder<W> {
    pub fn new(mut to: W) -> Result<Self> {
        to.write_all(&[0; HEAD])?;
        Ok(Self { to, names: 0, files: 0, changed: vec![], sizes: vec![], folders: vec![], ids: vec![], titles: vec![] })
    }
    pub fn files(&self) -> u32 {
        self.files
    }
    /// The first one is the disk itself. Returns its number.
    pub fn add(&mut self, id: u64, at: &Place, list: &List) -> Result<u32> {
        let full = || Error::other("more names than there is room for");
        let n = self.ids.len() as u32;
        let (names, titles) = (u32::try_from(self.names).map_err(|_| full())?, u32::try_from(self.titles.len()).map_err(|_| full())?);
        for v in [at.up, names, self.files, titles, at.quiet as u32] {
            self.folders.extend(v.to_le_bytes());
        }
        self.titles.extend(at.title.as_bytes());
        self.ids.push((id, n));
        self.to.write_all(&list.names)?;
        self.names += list.names.len() as u64;
        self.files = self.files.checked_add(list.sizes.len() as u32).ok_or_else(full)?;
        self.changed.extend(list.changed.iter().flat_map(|c| c.to_le_bytes()));
        self.sizes.extend(&list.sizes);
        Ok(n)
    }
    pub fn finish(mut self, stamp: u64, mark: Mark) -> Result<W> {
        self.ids.sort_unstable();
        for part in [&self.changed, &self.sizes, &self.folders] {
            self.to.write_all(part)?;
        }
        self.to.write_all(&self.ids.iter().flat_map(|i| i.0.to_le_bytes()).collect::<Vec<_>>())?;
        self.to.write_all(&self.ids.iter().flat_map(|i| i.1.to_le_bytes()).collect::<Vec<_>>())?;
        self.to.write_all(&self.titles)?;
        // The head comes last, so that nobody takes half a file for a whole one.
        self.to.seek(SeekFrom::Start(0))?;
        let mut head = MAGIC.to_vec();
        for v in [stamp, mark.journal, mark.next, self.names, self.titles.len() as u64] {
            head.extend(v.to_le_bytes());
        }
        head.extend((self.ids.len() as u32).to_le_bytes());
        head.extend(self.files.to_le_bytes());
        self.to.write_all(&head)?;
        self.to.flush()?;
        Ok(self.to)
    }
}

pub type Bytes = Box<dyn AsRef<[u8]> + Send + Sync>;

pub struct Base {
    data: Bytes,
    stamp: u64,
    mark: Mark,
    folders: usize,
    files: usize,
    names: usize,
    titles: usize,
}
impl Base {
    /// `None` when it is not a whole file of this kind.
    pub fn open(data: Bytes) -> Option<Base> {
        let b = (*data).as_ref();
        if b.get(..8)? != MAGIC {
            return None;
        }
        let (names, titles) = (usize::try_from(u64_at(b, 32)).ok()?, usize::try_from(u64_at(b, 40)).ok()?);
        let (folders, files) = (u32_at(b, 48) as usize, u32_at(b, 52) as usize);
        let whole = HEAD.checked_add(names)?.checked_add(files * 5 + folders * (FOLDER + 12))?.checked_add(titles)?;
        if folders == 0 || whole != b.len() {
            return None;
        }
        Some(Base { stamp: u64_at(b, 8), mark: Mark { journal: u64_at(b, 16), next: u64_at(b, 24) }, folders, files, names, titles, data })
    }
    fn bytes(&self) -> &[u8] {
        (*self.data).as_ref()
    }
    fn after_names(&self) -> usize {
        HEAD + self.names
    }
    fn after_files(&self) -> usize {
        self.after_names() + self.files * 5
    }
    /// One of the numbers of a folder. Behind the last folder is where everything ends.
    fn number(&self, folder: usize, which: usize) -> usize {
        if folder >= self.folders {
            return [0, self.names, self.files, self.titles, 0][which];
        }
        u32_at(self.bytes(), self.after_files() + folder * FOLDER + which * 4) as usize
    }
    fn names(&self, from: usize, to: usize) -> &[u8] {
        self.bytes()[HEAD..HEAD + self.names].get(self.number(from, 1)..self.number(to, 1)).unwrap_or_default()
    }
    fn changed(&self, entry: usize) -> u32 {
        u32_at(self.bytes(), self.after_names() + entry * 4)
    }
    fn size(&self, entry: usize) -> u8 {
        self.bytes().get(self.after_names() + self.files * 4 + entry).copied().unwrap_or(0)
    }
    fn place(&self, folder: usize) -> Place {
        let titles = &self.bytes()[self.bytes().len() - self.titles..];
        let title = titles.get(self.number(folder, 3)..self.number(folder + 1, 3)).unwrap_or_default();
        Place { up: self.number(folder, 0) as u32, title: String::from_utf8_lossy(title).into_owned(), quiet: self.number(folder, 4) != 0 }
    }
    fn list(&self, folder: usize) -> List {
        let entries = self.number(folder, 2)..self.number(folder + 1, 2).min(self.files);
        List { names: self.names(folder, folder + 1).to_vec(), changed: entries.clone().map(|e| self.changed(e)).collect(), sizes: entries.map(|e| self.size(e)).collect() }
    }
    /// The ids of the folders in order, each with its number.
    fn id(&self, at: usize) -> (u64, u32) {
        let ids = self.after_files() + self.folders * FOLDER;
        (u64_at(self.bytes(), ids + at * 8), u32_at(self.bytes(), ids + self.folders * 8 + at * 4))
    }
    fn find(&self, id: u64) -> Option<u32> {
        let (mut lo, mut hi) = (0, self.folders);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let (it, folder) = self.id(mid);
            match it.cmp(&id) {
                std::cmp::Ordering::Equal => return Some(folder),
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
            }
        }
        None
    }
}

/// A folder in which something has changed since the file was written, or that is new.
#[derive(Clone, Debug, PartialEq)]
struct Later {
    /// Zero for one that is in the file, where its id is as well.
    id: u64,
    at: Place,
    list: List,
}

/// Which list of a folder in the file counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    There,
    Later,
    Gone,
}

pub struct Index {
    base: Base,
    is: Vec<Is>,
    later: HashMap<u32, Later>,
    new: HashMap<u64, u32>,
    next: u32,
    pub mark: Mark,
}

/// A folder that nobody has looked into yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Unread {
    pub id: u64,
    pub at: Place,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hit {
    /// Smaller is better.
    pub key: u64,
    /// The folder it is in.
    pub up: u32,
    /// In small letters.
    pub name: String,
    pub folder: bool,
}

impl Index {
    pub fn new(base: Base) -> Index {
        Index { is: vec![Is::There; base.folders], later: HashMap::new(), new: HashMap::new(), next: base.folders as u32, mark: base.mark, base }
    }
    /// How many files and folders were there when the file was written.
    pub fn files(&self) -> usize {
        self.base.files
    }
    /// The file, as it is mapped.
    pub fn mapped(&self) -> &[u8] {
        self.base.bytes()
    }
    pub fn find(&self, id: u64) -> Option<u32> {
        self.new.get(&id).copied().or_else(|| self.base.find(id).filter(|f| self.is.get(*f as usize).is_some_and(|i| *i != Is::Gone)))
    }
    pub fn place(&self, folder: u32) -> Option<Place> {
        match self.is.get(folder as usize) {
            Some(Is::There) => Some(self.base.place(folder as usize)),
            Some(Is::Gone) => None,
            _ => self.later.get(&folder).map(|l| l.at.clone()),
        }
    }
    /// `None` for a folder that is not there any more.
    pub fn path(&self, folder: u32) -> Option<String> {
        let (mut at, mut parts) = (folder, vec![]);
        loop {
            let p = self.place(at)?;
            parts.push(p.title);
            if at == 0 {
                break;
            }
            // Deeper than a path can be: the file is damaged and goes round in circles.
            if parts.len() > 1 << 14 {
                return None;
            }
            at = p.up;
        }
        parts.reverse();
        Some(parts.join("\\"))
    }
    /// What is in a folder now. Returns the folders in it that are new.
    pub fn put(&mut self, folder: u32, entries: &[Entry]) -> Vec<Unread> {
        let Some(at) = self.place(folder) else { return vec![] };
        let id = self.later.get(&folder).map_or(0, |l| l.id);
        self.set(folder, Later { id, at: at.clone(), list: List::new(entries) });
        self.inside(folder, &at, entries)
    }
    /// A new folder and what is in it. Returns the folders in it that are new as well.
    pub fn add(&mut self, new: &Unread, entries: &[Entry]) -> Vec<Unread> {
        if self.place(new.at.up).is_none() || self.find(new.id).is_some() {
            return vec![];
        }
        let n = self.next;
        self.next += 1;
        self.new.insert(new.id, n);
        self.later.insert(n, Later { id: new.id, at: new.at.clone(), list: List::new(entries) });
        self.inside(n, &new.at, entries)
    }
    fn set(&mut self, folder: u32, l: Later) {
        if let Some(is) = self.is.get_mut(folder as usize) {
            *is = Is::Later;
        }
        self.later.insert(folder, l);
    }
    fn inside(&mut self, folder: u32, at: &Place, entries: &[Entry]) -> Vec<Unread> {
        let mut unread = vec![];
        for e in entries.iter().filter(|e| e.folder && e.id != 0 && !skipped(&at.title, &e.name)) {
            let place = Place { up: folder, title: e.name.clone(), quiet: at.quiet || quiet(&e.name, e.hidden) };
            match self.find(e.id) {
                None => unread.push(Unread { id: e.id, at: place }),
                // It has come from elsewhere or has another name, and what is in it came along.
                Some(n) if n != 0 && self.place(n).is_some_and(|p| (p.up, &p.title) != (folder, &e.name)) => {
                    let (id, list) = self.later.remove(&n).map_or_else(|| (0, self.base.list(n as usize)), |l| (l.id, l.list));
                    self.set(n, Later { id, at: place, list });
                }
                _ => {}
            }
        }
        unread
    }
    /// These folders are gone, and everything below them.
    pub fn remove(&mut self, folders: &[u32]) {
        let mut lost = 0;
        for f in folders {
            if *f != 0 && self.there(*f) {
                self.forget(*f);
                lost += 1;
            }
        }
        // A folder is nearly always behind the one it is in, so there is rarely more than one round that finds any.
        while lost > 0 {
            lost = 0;
            for f in 1..self.base.folders {
                if self.is[f] == Is::There && !self.there(self.base.number(f, 0) as u32) {
                    self.is[f] = Is::Gone;
                    lost += 1;
                }
            }
            let orphans: Vec<u32> = self.later.iter().filter(|(f, l)| **f != 0 && !self.there(l.at.up)).map(|(f, _)| *f).collect();
            lost += orphans.len();
            orphans.into_iter().for_each(|f| self.forget(f));
        }
    }
    fn there(&self, folder: u32) -> bool {
        self.is.get(folder as usize).map_or_else(|| self.later.contains_key(&folder), |i| *i != Is::Gone)
    }
    fn forget(&mut self, folder: u32) {
        if let Some(l) = self.later.remove(&folder) {
            self.new.remove(&l.id);
        }
        if let Some(is) = self.is.get_mut(folder as usize) {
            *is = Is::Gone;
        }
    }
    /// So much has changed that a new file is worth it.
    pub fn stale(&self) -> bool {
        let new: usize = self.later.values().map(|l| l.list.names.len()).sum();
        new > (self.base.names / 4).clamp(4 << 20, 12 << 20)
    }
    /// All of it as it is now, for a new file.
    pub fn write<W: Write + Seek>(&self, to: W, stamp: u64) -> Result<W> {
        let mut to = Builder::new(to)?;
        let mut ids = vec![0u64; self.base.folders];
        for (id, folder) in (0..self.base.folders).map(|i| self.base.id(i)) {
            if let Some(i) = ids.get_mut(folder as usize) {
                *i = id;
            }
        }
        let mut new: Vec<u32> = self.later.keys().copied().filter(|f| *f as usize >= self.base.folders).collect();
        new.sort_unstable();
        let all: Vec<u32> = (0..self.base.folders as u32).filter(|f| self.there(*f)).chain(new).collect();
        let number: HashMap<u32, u32> = all.iter().zip(0..).map(|(f, n)| (*f, n)).collect();
        for f in all {
            let lost = || Error::other("a folder without a place");
            let mut place = self.place(f).ok_or_else(lost)?;
            place.up = *number.get(&place.up).ok_or_else(lost)?;
            match self.later.get(&f) {
                Some(l) => to.add(ids.get(f as usize).copied().unwrap_or(l.id), &place, &l.list)?,
                None => to.add(ids[f as usize], &place, &self.base.list(f as usize))?,
            };
        }
        to.finish(stamp, self.mark)
    }
    /// What has changed since the file was written, to be kept next to it.
    pub fn later(&self) -> Vec<u8> {
        let mut out = LATER.to_vec();
        for v in [self.base.stamp, self.mark.journal, self.mark.next] {
            out.extend(v.to_le_bytes());
        }
        let gone: Vec<u32> = (0..self.base.folders as u32).filter(|f| self.is[*f as usize] == Is::Gone).collect();
        out.extend((gone.len() as u32).to_le_bytes());
        out.extend(gone.iter().flat_map(|f| f.to_le_bytes()));
        out.extend(self.next.to_le_bytes());
        for (f, l) in &self.later {
            out.extend(l.id.to_le_bytes());
            for v in [*f, l.at.up, l.at.quiet as u32, l.at.title.len() as u32, l.list.names.len() as u32, l.list.sizes.len() as u32] {
                out.extend(v.to_le_bytes());
            }
            out.extend(l.at.title.as_bytes());
            out.extend(&l.list.names);
            out.extend(l.list.changed.iter().flat_map(|c| c.to_le_bytes()));
            out.extend(&l.list.sizes);
        }
        out
    }
    /// Go on from what was kept. `None`, and nothing has happened, when it belongs to another file or is damaged.
    pub fn restore(&mut self, mut b: &[u8]) -> Option<()> {
        fn cut<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
            let (a, rest) = b.split_at_checked(n)?;
            *b = rest;
            Some(a)
        }
        let long = |b: &mut &[u8]| Some(u64_at(cut(b, 8)?, 0));
        let short = |b: &mut &[u8]| Some(u32_at(cut(b, 4)?, 0));
        if cut(&mut b, 8)? != LATER || long(&mut b)? != self.base.stamp {
            return None;
        }
        let mark = Mark { journal: long(&mut b)?, next: long(&mut b)? };
        let mut is = vec![Is::There; self.base.folders];
        for _ in 0..short(&mut b)? {
            *is.get_mut(short(&mut b)? as usize)? = Is::Gone;
        }
        let next = short(&mut b)?;
        let (mut later, mut new) = (HashMap::new(), HashMap::new());
        while !b.is_empty() {
            let id = long(&mut b)?;
            let mut n = [0u32; 6];
            for v in &mut n {
                *v = short(&mut b)?;
            }
            let [f, up, quiet, title, names, files] = n;
            if f >= next || up >= next {
                return None;
            }
            let title = String::from_utf8(cut(&mut b, title as usize)?.to_vec()).ok()?;
            let names = cut(&mut b, names as usize)?.to_vec();
            let changed = cut(&mut b, files as usize * 4)?.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
            let list = List { names, changed, sizes: cut(&mut b, files as usize)?.to_vec() };
            match is.get_mut(f as usize) {
                Some(is) => *is = Is::Later,
                None => _ = new.insert(id, f),
            }
            later.insert(f, Later { id, at: Place { up, title, quiet: quiet != 0 }, list });
        }
        (self.is, self.later, self.new, self.next, self.mark) = (is, later, new, next, mark);
        Some(())
    }

    /// The best of what fits, best first. `current` says whether anybody still wants to know.
    pub fn search(&self, ask: &Ask, current: &(dyn Fn() -> bool + Sync)) -> Vec<Hit> {
        // Folders that are next to each other in the file, about as many names in every piece.
        const PIECE: usize = 1 << 20;
        let (mut cuts, mut names) = (vec![0], 0);
        for f in 1..self.base.folders {
            let here = self.base.number(f, 1);
            if here > names + PIECE {
                names = here;
                cuts.push(f);
            }
        }
        cuts.push(self.base.folders);
        let (turn, all) = (AtomicUsize::new(0), Mutex::new(vec![]));
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(cuts.len());
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    let mut look = Look::new(self, ask);
                    while current() {
                        match cuts.get(turn.fetch_add(1, Ordering::Relaxed)..) {
                            Some([from, to, ..]) => look.piece(*from, *to),
                            // The last turn is for what is in memory.
                            Some([_]) => self.later.iter().for_each(|(f, l)| look.later(*f, l)),
                            _ => break,
                        }
                    }
                    all.lock().unwrap_or_else(|e| e.into_inner()).extend(look.best);
                });
            }
        });
        let mut hits = all.into_inner().unwrap_or_else(|e| e.into_inner());
        hits.sort_unstable();
        hits.dedup();
        hits.into_iter().take(BEST).collect()
    }
}

/// What is looked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    /// All of them are somewhere in the name, in small letters.
    words: Vec<Vec<u8>>,
    /// The words the way they were typed, for a name that is just that.
    whole: Vec<u8>,
    /// Parts of the path that end with a backslash.
    paths: Vec<Vec<u8>>,
    /// With the dot, and the end of the line.
    exts: Vec<Vec<u8>>,
    size: Limits<u64>,
    changed: Limits<u32>,
}
impl Ask {
    /// `None` when there is nothing to look for. `to_utc` takes the seconds of the user's own clock.
    pub fn new(q: &Query, to_utc: &dyn Fn(i64) -> i64) -> Option<Ask> {
        let mut ask = Ask { size: q.size, ..Default::default() };
        for w in q.words.replace('"', "").replace(['*', '?'], " ").replace('/', "\\").split_whitespace() {
            let (path, name) = w.rsplit_once('\\').unwrap_or(("", w));
            if !path.is_empty() {
                ask.paths.push(folded(&format!("{path}\\")));
            }
            if !name.is_empty() {
                ask.words.push(folded(name));
            }
        }
        ask.whole = ask.words.join(&b' ');
        ask.exts = q.exts.iter().map(|e| folded(&format!(".{e}")).into_iter().chain(*b"\n").collect()).collect();
        let minutes = |local: i64| u32::try_from(to_utc(local).div_euclid(60)).unwrap_or(0);
        ask.changed = (q.changed.0.map(|d| minutes(d.at(0))), q.changed.1.map(|d| minutes(d.at(0) + DAY).saturating_sub(1)));
        let none = ask.words.is_empty() && ask.paths.is_empty() && ask.exts.is_empty() && ask.size == (None, None) && ask.changed == (None, None);
        (!none).then_some(ask)
    }
    /// The index knows a size only by its number of digits, so somebody has to ask `fits` with the real one.
    pub fn sized(&self) -> bool {
        self.size != (None, None)
    }
    pub fn fits(&self, size: u64) -> bool {
        self.size.0.is_none_or(|n| size >= n) && self.size.1.is_none_or(|n| size <= n)
    }
}

/// One thread that goes through names.
struct Look<'a> {
    index: &'a Index,
    ask: &'a Ask,
    /// What a line must have in it to be looked at; `None` for every line. More than one: any of them.
    needles: Vec<Option<Finder<'a>>>,
    words: Vec<Finder<'a>>,
    /// The last folder that was asked about, and whether its path is right.
    path: (u32, bool),
    best: BinaryHeap<Hit>,
}
impl<'a> Look<'a> {
    fn new(index: &'a Index, ask: &'a Ask) -> Self {
        // The longest word leaves the fewest lines.
        let needles = match ask.words.iter().max_by_key(|w| w.len()) {
            Some(w) => vec![Some(Finder::new(w))],
            None if !ask.exts.is_empty() => ask.exts.iter().map(|e| Some(Finder::new(e))).collect(),
            None => vec![None],
        };
        Look { index, ask, needles, words: ask.words.iter().map(Finder::new).collect(), path: (u32::MAX, false), best: BinaryHeap::new() }
    }
    /// The folders `from..to` of the file.
    fn piece(&mut self, from: usize, to: usize) {
        let base = &self.index.base;
        let (names, zero) = (base.names(from, to), base.number(from, 1));
        for n in 0..self.needles.len() {
            // The folder that `at` is in and where it ends; the entry whose line begins at `line`.
            let (mut folder, mut end, mut entry, mut line, mut at) = (from, base.number(from + 1, 1).saturating_sub(zero), base.number(from, 2), 0, 0);
            while let Some(i) = next(&self.needles[n], names, at) {
                if i >= end {
                    while i >= end && folder + 1 < to {
                        folder += 1;
                        end = base.number(folder + 1, 1).saturating_sub(zero);
                    }
                    (line, entry) = (base.number(folder, 1).saturating_sub(zero), base.number(folder, 2));
                }
                if self.index.is[folder] != Is::There {
                    at = end.max(i + 1);
                    continue;
                }
                let Some((start, stop)) = around(names, line, i) else { break };
                entry += memchr_iter(b'\n', &names[line..start]).count();
                (line, at) = (start, stop + 1);
                self.consider(folder as u32, base.number(folder, 4) != 0, &names[start..stop], base.changed(entry), base.size(entry));
            }
        }
    }
    /// One folder that is in memory.
    fn later(&mut self, folder: u32, l: &Later) {
        for n in 0..self.needles.len() {
            let (names, mut entry, mut line, mut at) = (&l.list.names[..], 0, 0, 0);
            while let Some(i) = next(&self.needles[n], names, at) {
                let Some((start, stop)) = around(names, line, i) else { break };
                entry += memchr_iter(b'\n', &names[line..start]).count();
                (line, at) = (start, stop + 1);
                let (Some(changed), Some(size)) = (l.list.changed.get(entry), l.list.sizes.get(entry)) else { break };
                self.consider(folder, l.at.quiet, &names[start..stop], *changed, *size);
            }
        }
    }
    fn consider(&mut self, up: u32, quiet: bool, name: &[u8], changed: u32, size: u8) {
        let ask = self.ask;
        let folder = size == NO_SIZE;
        let right = self.words.iter().all(|w| w.find(name).is_some())
            && (ask.exts.is_empty() || !folder && ask.exts.iter().any(|e| name.ends_with(&e[..e.len() - 1])))
            && (!ask.sized() || !folder && ask.size.0.is_none_or(|n| size >= bits(n)) && ask.size.1.is_none_or(|n| size <= bits(n)))
            && ask.changed.0.is_none_or(|t| changed >= t)
            && ask.changed.1.is_none_or(|t| changed <= t);
        if !right {
            return;
        }
        // Newer comes first among those that are named alike.
        let key = (quiet as u64) << 40 | self.like(name) << 32 | (u32::MAX - changed) as u64;
        if self.best.len() >= BEST && self.best.peek().is_some_and(|worst| worst.key <= key) || !self.below(up) {
            return;
        }
        self.best.push(Hit { key, up, name: String::from_utf8_lossy(name).into_owned(), folder });
        if self.best.len() > BEST {
            self.best.pop();
        }
    }
    /// How far a name is from what was typed: just that, or that with an ending; begins with it; has it at the start of a word; anywhere.
    fn like(&self, name: &[u8]) -> u64 {
        let Some(first) = self.words.first() else { return 0 };
        match name.strip_prefix(&self.ask.whole[..]) {
            Some([] | [b'.', ..]) => 0,
            Some(_) => 1,
            None => match first.find(name) {
                Some(0) => 2,
                Some(i) if !name[i - 1].is_ascii_alphanumeric() => 2,
                _ => 3,
            },
        }
    }
    fn below(&mut self, up: u32) -> bool {
        if self.ask.paths.is_empty() {
            return true;
        }
        if self.path.0 != up {
            let path = self.index.path(up).map(|p| folded(&format!("{p}\\")));
            self.path = (up, path.is_some_and(|p| self.ask.paths.iter().all(|part| memchr::memmem::find(&p, part).is_some())));
        }
        self.path.1
    }
}
fn next(needle: &Option<Finder>, names: &[u8], at: usize) -> Option<usize> {
    let rest = names.get(at..).filter(|r| !r.is_empty())?;
    needle.as_ref().map_or(Some(0), |n| n.find(rest)).map(|i| at + i)
}
/// The line that `i` is in, which does not begin before `from`.
fn around(names: &[u8], from: usize, i: usize) -> Option<(usize, usize)> {
    let start = memrchr(b'\n', names.get(from..i)?).map_or(from, |n| from + n + 1);
    Some((start, i + memchr(b'\n', &names[i..])?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::Date;
    use crate::query::parse;
    use std::io::Cursor;

    fn entry(name: &str, id: u64, size: u64, changed: u32) -> Entry {
        Entry { name: name.into(), id, folder: id != 0, hidden: false, size, changed }
    }
    fn file(name: &str) -> Entry {
        entry(name, 0, 10, 100)
    }
    fn dir(name: &str, id: u64) -> Entry {
        entry(name, id, 0, 100)
    }
    fn ask(text: &str) -> Option<Ask> {
        Ask::new(&parse(text, Date::new(1970, 1, 1)), &|t| t)
    }
    /// A small disk: `C:` with two projects, and what a program keeps for itself.
    fn disk() -> Index {
        let mut b = Builder::new(Cursor::new(vec![])).unwrap();
        let mut put = |id, up, title: &str, entries: &[Entry]| b.add(id, &Place { up, title: title.into(), quiet: quiet(title, false) }, &List::new(entries)).unwrap();
        assert_eq!(put(5, 0, "C:", &[dir("Work", 10), dir("node_modules", 20), file("Übersicht.PDF")]), 0);
        assert_eq!(put(10, 0, "Work", &[dir("Smooth", 11), entry("report.pdf", 0, 5000, 300), entry("My Report.docx", 0, 9000, 200), entry("report old.pdf", 0, 100, 50)]), 1);
        put(20, 0, "node_modules", &[entry("report.pdf", 0, 1, 900), file("index.js")]);
        put(11, 1, "Smooth", &[file("main.rs"), file("Cargo.toml"), entry("film.mkv", 0, 3 << 30, 10)]);
        let data = b.finish(7, Mark { journal: 1, next: 50 }).unwrap().into_inner();
        Index::new(Base::open(Box::new(data)).unwrap())
    }
    fn find(i: &Index, text: &str) -> Vec<String> {
        let Some(ask) = ask(text) else { return vec!["everything".into()] };
        i.search(&ask, &|| true).into_iter().map(|h| format!("{}\\{}", i.path(h.up).unwrap(), h.name)).collect()
    }

    #[test]
    fn the_best_comes_first_and_what_programs_keep_last() {
        let i = disk();
        assert_eq!(find(&i, "report"), [r"C:\Work\report.pdf", r"C:\Work\report old.pdf", r"C:\Work\my report.docx", r"C:\node_modules\report.pdf"]);
        assert_eq!(find(&i, "RT ep"), [r"C:\Work\report.pdf", r"C:\Work\my report.docx", r"C:\Work\report old.pdf", r"C:\node_modules\report.pdf"], "every word, in any order");
        assert_eq!(find(&i, "smooth"), [r"C:\Work\smooth"]);
        assert_eq!(find(&i, "übers"), [r"C:\übersicht.pdf"]);
        assert_eq!(find(&i, "nothing"), [""; 0]);
        assert_eq!(find(&i, "pdf my"), [""; 0], "both words are in one name");
    }
    #[test]
    fn filters_and_paths() {
        let i = disk();
        assert_eq!(find(&i, "ext:docx,mkv"), [r"C:\Work\my report.docx", r"C:\Work\Smooth\film.mkv"]);
        assert_eq!(find(&i, "report ext:docx"), [r"C:\Work\my report.docx"]);
        assert_eq!(find(&i, "size:>1gb"), [r"C:\Work\Smooth\film.mkv"]);
        assert_eq!(find(&i, "*.toml"), [r"C:\Work\Smooth\cargo.toml"]);
        assert_eq!(find(&i, r"smooth\main"), [r"C:\Work\Smooth\main.rs"]);
        assert_eq!(find(&i, r"work\ main"), [r"C:\Work\Smooth\main.rs"], "also further down");
        assert_eq!(find(&i, "node_modules/"), [r"C:\node_modules\report.pdf", r"C:\node_modules\index.js"]);
        assert_eq!(find(&i, "dm:1970-01-02"), [""; 0]);
        assert_eq!(find(&i, "dm:today").len(), 12);
        assert_eq!(find(&i, "ext:"), ["everything"], "is not asked at all");
        assert_eq!(find(&i, "size:<1gb smooth"), [""; 0], "a folder has no size");
        let sized = ask("size:1kb..2kb").unwrap();
        assert!(sized.sized() && sized.fits(1024) && sized.fits(2048) && !sized.fits(1023) && !sized.fits(2049));
    }
    #[test]
    fn a_folder_listed_anew_stands_in_for_the_old_one() {
        let mut i = disk();
        let work = i.find(10).unwrap();
        let new = i.put(work, &[dir("Smooth", 11), file("letter.txt"), dir("Photos", 12)]);
        assert_eq!(new, [Unread { id: 12, at: Place { up: work, title: "Photos".into(), quiet: false } }]);
        assert_eq!(i.add(&new[0], &[file("beach.jpg"), dir("2025", 13)]).len(), 1);
        assert_eq!(find(&i, "report"), [r"C:\node_modules\report.pdf"]);
        assert_eq!(find(&i, "letter"), [r"C:\Work\letter.txt"]);
        assert_eq!(find(&i, "beach"), [r"C:\Work\Photos\beach.jpg"]);
        assert_eq!(find(&i, "main"), [r"C:\Work\Smooth\main.rs"], "what is below stays");
        assert_eq!(i.add(&new[0], &[]), [], "not twice");
    }
    #[test]
    fn a_folder_takes_what_is_in_it_along() {
        let mut i = disk();
        // From `Work` to the disk itself, with another name.
        i.put(0, &[dir("Work", 10), dir("Shell", 11), dir("node_modules", 20)]);
        i.put(1, &[]);
        assert_eq!(find(&i, "main"), [r"C:\Shell\main.rs"]);
        assert_eq!(i.path(i.find(11).unwrap()).as_deref(), Some(r"C:\Shell"));
        // Once it is in a folder that goes, it is gone too.
        i.put(1, &[dir("Shell", 11)]);
        i.remove(&[1]);
        assert_eq!((find(&i, "main"), i.find(11), i.find(10)), (vec![], None, None));
        assert_eq!(find(&i, "index"), [r"C:\node_modules\index.js"]);
    }
    #[test]
    fn what_is_gone_can_come_back() {
        let mut i = disk();
        i.remove(&[1]);
        assert_eq!(find(&i, "main"), [""; 0]);
        let new = i.put(0, &[dir("Work", 10)]);
        assert_eq!(i.add(&new[0], &[file("main.rs")]), []);
        assert_eq!(find(&i, "main"), [r"C:\Work\main.rs"]);
        i.remove(&[0]);
        assert!(i.path(0).is_some(), "the disk itself never goes");
    }
    /// Everything that can happen, for the two ways to keep it.
    fn lived_in() -> Index {
        let mut i = disk();
        let new = i.put(1, &[dir("Photos", 12), file("letter.txt"), dir("Smooth", 11)]);
        i.add(&new[0], &[file("beach.jpg")]);
        i.remove(&[2]);
        i.mark = Mark { journal: 1, next: 99 };
        i
    }
    const ALL: [&str; 6] = ["r", "e", "beach", "ext:rs,txt", "size:>1gb", "index"];
    #[test]
    fn it_goes_on_where_it_was_the_next_time() {
        let was = lived_in();
        let mut now = disk();
        now.restore(&was.later()).unwrap();
        assert_eq!((now.mark, now.find(12)), (was.mark, was.find(12)));
        for q in ALL {
            assert_eq!(find(&now, q), find(&was, q), "{q}");
        }
    }
    #[test]
    fn a_new_file_has_everything_in_it() {
        let was = lived_in();
        let now = Index::new(Base::open(Box::new(was.write(Cursor::new(vec![]), 8).unwrap().into_inner())).unwrap());
        assert!(now.later.is_empty() && now.mark == was.mark);
        for q in ALL {
            assert_eq!(find(&now, q), find(&was, q), "{q}");
        }
        for i in [5, 10, 11, 12] {
            assert_eq!(now.path(now.find(i).unwrap()), was.path(was.find(i).unwrap()));
        }
        assert_eq!(now.find(20), None);
        // What was kept for one file means nothing to another.
        assert_eq!(disk().restore(&now.later()), None);
    }
    #[test]
    fn a_damaged_file_does_no_harm() {
        let was = lived_in();
        let (whole, later) = (was.write(Cursor::new(vec![]), 7).unwrap().into_inner(), was.later());
        for n in 0..whole.len() {
            assert!(Base::open(Box::new(whole[..n].to_vec())).is_none(), "{n}");
        }
        for n in 0..later.len() {
            let mut i = disk();
            if i.restore(&later[..n]).is_none() {
                assert_eq!(find(&i, "main"), [r"C:\Work\Smooth\main.rs"], "{n}");
            }
        }
        // Whatever the bytes are, there is an answer, if a wrong one.
        for n in 0..whole.len() {
            let mut bad = whole.clone();
            bad[n] ^= 0xff;
            let Some(base) = Base::open(Box::new(bad)) else { continue };
            let mut i = Index::new(base);
            for q in ["e", "ext:rs", "size:>1kb", r"work\ e"] {
                i.search(&ask(q).unwrap(), &|| true).iter().for_each(|h| _ = i.path(h.up));
            }
            let _ = i.write(Cursor::new(vec![]), 9);
            i.remove(&[1]);
        }
    }
    #[test]
    fn many_names_give_what_going_through_them_one_by_one_gives() {
        let mut b = Builder::new(Cursor::new(vec![])).unwrap();
        let mut seed = 1u64;
        let mut some = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 20) % n
        };
        let mut all = vec![];
        for f in 0..9000u32 {
            let title = if f == 0 { "C:".to_string() } else { format!("folder{f}") };
            let n = some(30);
            let entries: Vec<Entry> =
                (0..n).map(|_| entry(&format!("File{} part{}.{}", some(5000), some(90), ["txt", "rs", "pdf"][some(3) as usize]), 0, some(1 << 40), some(1 << 24) as u32)).collect();
            all.extend(entries.iter().map(|e| (f, e.name.to_lowercase(), e.changed, e.size)));
            b.add(f as u64 + 1, &Place { up: f / 7, title, quiet: false }, &List::new(&entries)).unwrap();
        }
        let i = Index::new(Base::open(Box::new(b.finish(1, Mark::default()).unwrap().into_inner())).unwrap());
        assert!(i.base.names > 2 << 20, "more than one piece");
        type Fits = fn(&str, u64) -> bool;
        let asked: [(&str, Fits); 4] = [
            ("file123", |n, _| n.contains("file123")),
            ("part7 file499", |n, _| n.contains("part7") && n.contains("file499")),
            ("file777 ext:rs", |n, _| n.contains("file777") && n.ends_with(".rs")),
            ("part89 size:<100gb", |n, size| n.contains("part89") && bits(size) <= 37),
        ];
        for (q, fits) in asked {
            let hits = i.search(&ask(q).unwrap(), &|| true);
            let mut want: Vec<_> = all.iter().filter(|a| fits(&a.1, a.3)).map(|a| (a.0, a.1.clone())).collect();
            let mut got: Vec<_> = hits.iter().map(|h| (h.up, h.name.clone())).collect();
            assert!(!want.is_empty() && want.len() <= BEST, "{q}: {}", want.len());
            want.sort();
            got.sort();
            assert_eq!(got, want, "{q}");
            assert!(hits.is_sorted_by_key(|h| h.key));
        }
        // Of more than are looked at, the newest.
        let hits = i.search(&ask("ext:pdf").unwrap(), &|| true);
        let mut newest: Vec<u32> = all.iter().filter(|a| a.1.ends_with(".pdf")).map(|a| a.2).collect();
        newest.sort_by_key(|t| std::cmp::Reverse(*t));
        assert_eq!(hits.iter().map(|h| u32::MAX - h.key as u32).collect::<Vec<_>>(), newest[..BEST]);
        assert_eq!(i.search(&ask("file").unwrap(), &|| false), [], "nobody wants to know any more");
    }
    #[test]
    fn a_name_keeps_its_number_of_letters() {
        for (name, low) in [("README", "readme"), ("ÄÖÜ", "äöü"), ("İx", "İx"), ("a\nb", "a b")] {
            assert_eq!(String::from_utf8(folded(name)).unwrap(), low);
        }
    }
}
