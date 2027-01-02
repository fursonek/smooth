//! Fetches files: in parts over some connections, goes on where it was, and puts up with a bad line. Several threads are at it while
//! something comes, and none otherwise.
use crate::web::{request_path, Handle};
use smooth_core::fetch::{name, numbered, split, Download, Offer, Part, State};
use std::fs::File;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, HANDLE};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, MoveFileExW, FILE_SHARE_READ, MOVE_FILE_FLAGS};
use windows::Win32::System::Ioctl::FSCTL_SET_SPARSE;
use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Shell::UrlCombineW;

/// How often it is told how far it is, and how often what is here is surely on the disk.
const TELL: Duration = Duration::from_millis(500);
const KEEP: Duration = Duration::from_secs(10);
/// So many times nothing at all may come before it is given up. The waits between them get longer, up to a minute.
const TRIES: u32 = 12;

/// Holds a download back from outside.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicU8>);
impl Stop {
    pub fn pause(&self) {
        let _ = self.0.compare_exchange(0, 1, Relaxed, Relaxed);
    }
    /// What is here of it goes, too.
    pub fn drop_it(&self) {
        self.0.store(2, Relaxed);
    }
    pub(crate) fn on(&self) -> bool {
        self.0.load(Relaxed) != 0
    }
    pub(crate) fn dropped(&self) -> bool {
        self.0.load(Relaxed) == 2
    }
}

/// How a download stands.
pub struct Said {
    pub d: Download,
    /// What it says is here is surely on the disk, so that it can be written down.
    pub kept: bool,
    /// It will say no more.
    pub over: bool,
}

/// Fetches it, or goes on with it. `with`: what the browser has handed over, as long as that is remembered. The first thing said comes once
/// the server has agreed to send what was expected.
pub fn start(d: Download, with: Option<Offer>, connections: usize, said: impl Fn(Said) + Send + Sync + 'static) -> Stop {
    let stop = Stop::default();
    let s = stop.clone();
    crate::util::thread("download", move || {
        let d = whole(d, &with.unwrap_or_default(), connections.clamp(1, 16), &s, &|d: &Download, kept| said(Said { d: d.clone(), kept, over: false }));
        said(Said { d, kept: true, over: true });
    });
    stop
}
/// What is here of one that nobody fetches right now.
pub fn throw_away(d: &Download) {
    if d.state != State::Done {
        let _ = std::fs::remove_file(d.draft());
    }
}

enum Bad {
    /// It may work the next time, after so many seconds if the server has said so.
    Lost(String),
    /// The server has enough to do, and says for how many seconds if it likes.
    Busy(String, Option<u64>),
    /// It will not.
    Never(String),
}
impl From<Error> for Bad {
    fn from(e: Error) -> Self {
        let code = e.code().0 as u32 & 0xffff;
        // Windows has no texts of its own for these.
        match code {
            12007 => Bad::Lost("The server cannot be found".into()),
            12002 => Bad::Lost("The server does not answer".into()),
            12029 | 12030 | 12152 => Bad::Lost("The connection was lost".into()),
            12175 | 12037 | 12038 | 12044 | 12045 | 12057 | 12157 | 12169 | 12170 | 12179 => Bad::Never("The connection is not secure".into()),
            12005 | 12006 => Bad::Never("This is not an address".into()),
            _ => Bad::Lost(format!("The connection was lost ({code})")),
        }
    }
}
fn disk(e: std::io::Error) -> Bad {
    Bad::Never(match e.raw_os_error() {
        Some(112 | 39) => NO_ROOM.into(),
        _ => e.to_string(),
    })
}
pub(crate) const NO_ROOM: &str = "There is not enough room on the disk";

/// A server that has begun to answer.
struct Answer {
    // In this order they are closed.
    request: Handle,
    _to: Handle,
    url: String,
    code: u32,
}
impl Answer {
    fn header(&self, which: u32) -> Option<String> {
        unsafe {
            let mut n = 0u32;
            let _ = WinHttpQueryHeaders(self.request.0, which, None, None, &mut n, std::ptr::null_mut());
            let mut b = vec![0u16; n as usize / 2 + 1];
            n = b.len() as u32 * 2;
            WinHttpQueryHeaders(self.request.0, which, None, Some(b.as_mut_ptr() as _), &mut n, std::ptr::null_mut()).ok()?;
            Some(crate::util::text(&b))
        }
    }
    fn size(&self) -> Option<u64> {
        self.header(WINHTTP_QUERY_CONTENT_LENGTH)?.trim().parse().ok()
    }
    /// From where to where it is, both included, and of how much.
    fn range(&self) -> Option<(u64, u64, Option<u64>)> {
        range(&self.header(WINHTTP_QUERY_CONTENT_RANGE)?)
    }
    fn tag(&self) -> String {
        // A weak one only says that it is about the same.
        self.header(WINHTTP_QUERY_ETAG).filter(|t| !t.starts_with("W/")).or_else(|| self.header(WINHTTP_QUERY_LAST_MODIFIED)).unwrap_or_default()
    }
    fn bad(&self) -> Bad {
        let t = match self.code {
            401 | 403 | 407 => "The website does not allow it. Start it once more from the browser",
            404 | 410 => "The file is no longer there",
            408 | 425 | 429 | 500.. => {
                let wait = self.header(WINHTTP_QUERY_RETRY_AFTER).and_then(|s| s.trim().parse().ok());
                return Bad::Busy(format!("The server is busy ({})", self.code), wait);
            }
            c => return Bad::Never(format!("The server answered with {c}")),
        };
        Bad::Never(t.into())
    }
}
fn range(h: &str) -> Option<(u64, u64, Option<u64>)> {
    let (at, of) = h.trim().strip_prefix("bytes")?.trim().split_once('/')?;
    let (a, b) = at.split_once('-')?;
    let (a, b) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    (a <= b).then_some((a, b, of.trim().parse().ok()))
}

struct Web<'a> {
    session: Handle,
    with: &'a Offer,
    /// The page it was started from, and the address it was asked for at first.
    page: &'a str,
    first: &'a str,
}
/// What an address says: whether it is encrypted, the host, the port and the path.
struct Address {
    safe: bool,
    host: String,
    port: u16,
    path: Vec<u16>,
}
fn address(url: &str) -> Option<Address> {
    let wide: Vec<u16> = url.encode_utf16().filter(|c| *c >= 32).collect();
    if wide.is_empty() {
        return None;
    }
    let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
    unsafe {
        WinHttpCrackUrl(&wide, 0, &mut u).ok()?;
        // SAFETY: the host lies inside wide.
        let host = String::from_utf16_lossy(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        let after = u.lpszHostName.0.offset_from(wide.as_ptr()) as usize + u.dwHostNameLength as usize;
        Some(Address { safe: u.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS, host: host.to_lowercase(), port: u.nPort, path: request_path(&wide[after..]) })
    }
}
/// Which page is named to a server as the one that led to it: in full only to its own, and never from an encrypted one to one that is not.
fn led_by(page: &str, to: &Address) -> Option<String> {
    let p = address(page)?;
    if p.safe && !to.safe {
        return None;
    }
    if p.host == to.host && p.port == to.port && p.safe == to.safe {
        return page.split('#').next().map(str::to_string);
    }
    let (kind, usual) = if p.safe { ("https", 443) } else { ("http", 80) };
    Some(if p.port == usual { format!("{kind}://{}/", p.host) } else { format!("{kind}://{}:{}/", p.host, p.port) })
}
impl<'a> Web<'a> {
    fn new(with: &'a Offer, page: &'a str, first: &'a str) -> std::result::Result<Self, Bad> {
        let agent = if with.agent.is_empty() { concat!("Smooth/", env!("CARGO_PKG_VERSION")) } else { &with.agent };
        unsafe {
            let session = Handle::new(WinHttpOpen(&HSTRING::from(agent), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 20_000)?;
            Ok(Web { session, with, page, first })
        }
    }
    /// Asks for what lies from `at` on, up to but without `to`. Where it is sent on to, it follows.
    fn ask(&self, url: &str, span: Option<(u64, Option<u64>)>, tag: &str) -> std::result::Result<Answer, Bad> {
        let mut url = url.to_string();
        for _ in 0..10 {
            let a = self.once(&url, span, tag)?;
            if !matches!(a.code, 301 | 302 | 303 | 307 | 308) {
                return Ok(a);
            }
            let to = a.header(WINHTTP_QUERY_LOCATION).and_then(|l| joined(&url, &l)).ok_or_else(|| Bad::Never("The server leads nowhere".into()))?;
            if url.to_lowercase().starts_with("https:") && !to.to_lowercase().starts_with("https:") {
                return Err(Bad::Never("The server leads to a connection that is not secure".into()));
            }
            url = to;
        }
        Err(Bad::Never("The server leads round in circles".into()))
    }
    fn once(&self, url: &str, span: Option<(u64, Option<u64>)>, tag: &str) -> std::result::Result<Answer, Bad> {
        let to = address(url).ok_or_else(|| Bad::Never("This is not an address".into()))?;
        // What the browser would send is for the one it would send it to, and never goes unencrypted where it was not meant to.
        let same = address(self.first).is_some_and(|f| f.host == to.host && f.port == to.port && f.safe == to.safe);
        let mut lines = vec!["Accept: */*".to_string(), "Accept-Encoding: identity".into()];
        if let Some((from, end)) = span {
            lines.push(format!("Range: bytes={from}-{}", end.map(|e| (e - 1).to_string()).unwrap_or_default()));
            if !tag.is_empty() {
                lines.push(format!("If-Range: {tag}"));
            }
        }
        if same && !self.with.cookies.is_empty() {
            lines.push(format!("Cookie: {}", self.with.cookies));
        }
        lines.extend(led_by(self.page, &to).map(|p| format!("Referer: {p}")));
        let lines: Vec<u16> = lines.iter().map(|l| l.chars().filter(|c| !c.is_control()).collect::<String>() + "\r\n").collect::<String>().encode_utf16().collect();
        unsafe {
            let c = Handle::new(WinHttpConnect(self.session.0, &HSTRING::from(&to.host), to.port, 0))?;
            let flags = if to.safe { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
            let r = Handle::new(WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from_wide(&to.path), None, None, std::ptr::null(), flags))?;
            WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_le_bytes()))?;
            if !self.with.cookies.is_empty() {
                WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&WINHTTP_DISABLE_COOKIES.to_le_bytes()))?;
            }
            WinHttpAddRequestHeaders(r.0, &lines, WINHTTP_ADDREQ_FLAG_ADD)?;
            WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
            WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
            let (mut code, mut n) = (0u32, 4u32);
            WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
            Ok(Answer { request: r, _to: c, url: url.into(), code })
        }
    }
}
/// Where an address leads that is seen from another one.
fn joined(base: &str, to: &str) -> Option<String> {
    let mut b = vec![0u16; 16_384];
    let mut n = b.len() as u32;
    unsafe { UrlCombineW(&HSTRING::from(base), &HSTRING::from(to), Some(PWSTR(b.as_mut_ptr())), &mut n, 0).ok()? };
    let u = crate::util::text(&b);
    let low = u.to_lowercase();
    (low.starts_with("http://") || low.starts_with("https://")).then_some(u)
}

/// What the threads share.
struct Work {
    d: Download,
    /// Parts nobody is at.
    free: Vec<usize>,
    busy: usize,
    end: Option<std::result::Result<(), String>>,
}
struct Shared<'a> {
    work: Mutex<Work>,
    bell: Condvar,
    file: &'a File,
    web: &'a Web<'a>,
    stop: &'a Stop,
    /// Where it was found in the end.
    url: &'a str,
}
impl Shared<'_> {
    fn lock(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn end(&self, w: &mut Work, how: std::result::Result<(), String>) {
        w.end.get_or_insert(how);
        self.bell.notify_all();
    }

    /// One thread: takes a part, fetches it, and takes the next.
    fn run(&self, mut open: Option<(usize, Answer)>) {
        // How often in a row nothing came of it.
        let mut lost = 0;
        loop {
            let (i, answer) = match open.take() {
                Some((i, a)) => (i, Some(a)),
                None => {
                    let mut w = self.lock();
                    if w.end.is_some() || self.stop.on() {
                        return;
                    }
                    let Some(i) = w.free.pop() else { return };
                    w.busy += 1;
                    (i, None)
                }
            };
            let was = self.lock().d.parts[i].at;
            let r = self.part(i, answer);
            let mut w = self.lock();
            w.busy -= 1;
            if w.end.is_some() || self.stop.on() {
                return;
            }
            match r {
                Ok(()) if w.free.is_empty() && w.busy == 0 => return self.end(&mut w, Ok(())),
                Ok(()) => {}
                Err(bad) => {
                    w.free.push(i);
                    if w.d.again && w.d.parts[i].at > was {
                        lost = 0;
                    }
                    lost += 1;
                    // One more was too much for the server, and others get on with it. Where only the line broke off, this one
                    // comes back, or a long download would go on with a single connection.
                    if w.busy > 0 && (lost > TRIES || !matches!(bad, Bad::Lost(_))) {
                        return;
                    }
                    let (why, wait) = match bad {
                        Bad::Never(why) => return self.end(&mut w, Err(why)),
                        Bad::Lost(why) => (why, None),
                        Bad::Busy(why, wait) => (why, wait),
                    };
                    if lost > TRIES {
                        return self.end(&mut w, Err(why));
                    }
                    let until = Instant::now() + pause(lost - 1, wait);
                    // Another one may finish it meanwhile.
                    while w.end.is_none() && !self.stop.on() && Instant::now() < until {
                        w = self.bell.wait_timeout(w, Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()).0;
                    }
                }
            }
        }
    }

    fn part(&self, i: usize, answer: Option<Answer>) -> std::result::Result<(), Bad> {
        let (p, again, tag, size) = {
            let w = self.lock();
            (w.d.parts[i], w.d.again, w.d.tag.clone(), w.d.size)
        };
        if p.done() {
            return Ok(());
        }
        let a = match answer {
            Some(a) => a,
            None if again => {
                let span = Some((p.at, size.map(|_| p.to)));
                let mut a = self.web.ask(self.url, span, &tag)?;
                // Where it was found may hold only for a while. The first address leads there anew.
                if a.code != 206 && self.url != self.web.first {
                    a = self.web.ask(self.web.first, span, &tag)?;
                }
                match a.code {
                    206 if a.range().is_some_and(|r| r.0 == p.at && (r.2.is_none() || size.is_none() || r.2 == size)) => a,
                    200 | 206 | 416 => return Err(Bad::Never("The file on the server has changed".into())),
                    _ => return Err(a.bad()),
                }
            }
            // From the beginning.
            None => {
                let a = self.web.ask(self.web.first, None, "")?;
                if a.code != 200 {
                    return Err(a.bad());
                }
                let mut w = self.lock();
                let size = a.size();
                (w.d.size, w.d.parts[i]) = (size, Part { from: 0, to: size.unwrap_or(u64::MAX), at: 0 });
                a
            }
        };
        let mut b = vec![0u8; 128 << 10];
        loop {
            let (at, to) = {
                let w = self.lock();
                if w.end.is_some() || self.stop.on() {
                    return Ok(());
                }
                (w.d.parts[i].at, w.d.parts[i].to)
            };
            let want = (to - at).min(b.len() as u64) as u32;
            if want == 0 {
                return Ok(());
            }
            let mut n = 0;
            unsafe { WinHttpReadData(a.request.0, b.as_mut_ptr() as _, want, &mut n)? };
            if n == 0 {
                // All of it, as far as anybody knows.
                if to == u64::MAX {
                    let mut w = self.lock();
                    (w.d.size, w.d.parts[i].to) = (Some(at), at);
                    return Ok(());
                }
                return Err(Bad::Lost("The connection was lost".into()));
            }
            let mut left = &b[..n as usize];
            let mut to = at;
            while !left.is_empty() {
                let n = self.file.seek_write(left, to).map_err(disk)?;
                (left, to) = (&left[n..], to + n as u64);
            }
            let mut w = self.lock();
            w.d.parts[i].at = to;
        }
    }
}

fn whole(mut d: Download, with: &Offer, connections: usize, stop: &Stop, said: &(dyn Fn(&Download, bool) + Sync)) -> Download {
    let (url, page) = (d.url.clone(), d.page.clone());
    let end = Web::new(with, &page, &url).and_then(|web| {
        // Until the first answer. The browser waits for this one, so it is told at once if it does not work.
        let (mut tries, fresh) = (0, d.parts.is_empty());
        loop {
            match begin(&mut d, &web, connections) {
                Err(ref e @ (Bad::Lost(_) | Bad::Busy(..))) if !fresh && tries < TRIES && !stop.on() => {
                    sleep(stop, pause(tries, if let Bad::Busy(_, wait) = e { *wait } else { None }));
                    tries += 1;
                }
                Err(_) if stop.on() => return Ok(()),
                Err(e) => return Err(e),
                Ok((file, open)) => return go_on(&mut d, &web, file, open, connections, stop, said),
            }
        }
    });
    if stop.dropped() {
        let _ = std::fs::remove_file(d.draft());
    }
    d.state = match end {
        Err(Bad::Never(why) | Bad::Lost(why) | Bad::Busy(why, _)) => State::Failed(why),
        // Whoever pauses it at the very end has it anyway.
        Ok(()) if stop.dropped() || stop.on() && (d.parts.is_empty() || d.parts.iter().any(|p| !p.done())) => State::Paused,
        Ok(()) => match finish(&mut d) {
            Ok(()) => State::Done,
            Err(why) => State::Failed(why),
        },
    };
    d
}

/// Asks for the file, and has one ready that it can go into.
fn begin(d: &mut Download, web: &Web, connections: usize) -> std::result::Result<(File, Option<(usize, Answer)>), Bad> {
    let fresh = d.parts.is_empty();
    let first = d.parts.iter().position(|p| !p.done());
    let here = !fresh && d.again && std::fs::metadata(d.draft()).is_ok_and(|m| d.size.is_none_or(|s| m.len() == s));
    // All of it was here, and only its name was missing.
    if here && first.is_none() {
        return Ok((open(d, false)?, None));
    }
    let i = if here { first.unwrap_or(0) } else { 0 };
    let span = if here { Some((d.parts[i].at, d.size.map(|_| d.parts[i].to))) } else { Some((0, None)) };
    let mut a = web.ask(&d.url, span, if here { &d.tag } else { "" })?;
    // Of a file with nothing in it there is no part, and some do not know what parts are.
    if a.code == 416 || a.code == 206 && a.range().is_none_or(|r| r.0 != span.map_or(0, |s| s.0)) {
        a = web.ask(&d.url, None, "")?;
    }
    if !matches!(a.code, 200 | 206) {
        return Err(a.bad());
    }
    let kind = a.header(WINHTTP_QUERY_CONTENT_TYPE).unwrap_or_default();
    let part = a.range().filter(|_| a.code == 206);
    let size = if a.code == 206 { part.and_then(|r| r.2) } else { a.size() };
    let want = Offer { name: d.name.clone(), kind: d.kind.clone(), size: d.size.filter(|_| fresh), ..Default::default() };
    if !want.fits(&kind, size) {
        return Err(Bad::Never(if d.kind.is_empty() && d.name.is_empty() { "This is a page, and not a file" } else { "The website sends something else. Start it once more from the browser" }.into()));
    }
    if here && a.code == 206 && (size.is_none() || size == d.size) {
        return Ok((open(d, false)?, Some((i, a))));
    }
    // From the beginning: it is new, or another one by now.
    if fresh {
        d.name = name(&d.name, a.header(WINHTTP_QUERY_CONTENT_DISPOSITION).as_deref(), &a.url, &kind);
        d.kind = kind;
    } else if part.is_some_and(|r| r.0 != 0) {
        a = web.ask(&d.url, None, "")?;
        if a.code != 200 {
            return Err(a.bad());
        }
    }
    d.again = a.code == 206 && size.is_some();
    d.size = size;
    d.tag = a.tag();
    d.parts = match size {
        Some(s) if d.again => split(s, connections),
        s => vec![Part { from: 0, to: s.unwrap_or(u64::MAX), at: 0 }],
    };
    let f = open(d, true)?;
    Ok((f, Some((0, a))))
}
fn open(d: &Download, new: bool) -> std::result::Result<File, Bad> {
    std::fs::create_dir_all(&d.folder).map_err(disk)?;
    let f = File::options().write(true).read(true).create(new).truncate(new).share_mode(FILE_SHARE_READ.0).open(d.draft()).map_err(disk)?;
    if new {
        if d.size.is_some_and(|s| !room(&d.folder, s)) {
            drop(f);
            let _ = std::fs::remove_file(d.draft());
            return Err(Bad::Never(NO_ROOM.into()));
        }
        // Or Windows would fill everything before a later part with zeros first.
        sparse(&f);
        if let Some(s) = d.size {
            f.set_len(s).map_err(disk)?;
        }
    }
    Ok(f)
}

/// Places of it that were never written to take no room, and no time.
pub fn sparse(f: &File) {
    let _ = unsafe { DeviceIoControl(HANDLE(f.as_raw_handle()), FSCTL_SET_SPARSE, None, 0, None, 0, None, None) };
}
/// Whether there is so much free where that folder is. If nobody knows, it is tried.
pub(crate) fn room(folder: &str, size: u64) -> bool {
    let mut free = 0u64;
    let known = unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder), Some(&mut free), None, None) }.is_ok();
    !known || size <= free
}
/// Longer each time, unless the server has said how long.
fn pause(tries: u32, said: Option<u64>) -> Duration {
    Duration::from_secs(said.unwrap_or(1 << tries.min(6)).clamp(1, 60))
}
pub(crate) fn sleep(stop: &Stop, long: Duration) {
    let until = Instant::now() + long;
    while !stop.on() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn go_on(d: &mut Download, web: &Web, file: File, open: Option<(usize, Answer)>, connections: usize, stop: &Stop, said: &(dyn Fn(&Download, bool) + Sync)) -> std::result::Result<(), Bad> {
    d.state = State::Runs;
    said(d, true);
    let Some(open) = open else { return Ok(()) };
    let url = open.1.url.clone();
    // The first one comes first.
    let free: Vec<usize> = (0..d.parts.len()).rev().filter(|i| *i != open.0 && !d.parts[*i].done()).collect();
    let threads = if d.again { connections.min(free.len() + 1) } else { 1 };
    let work = Mutex::new(Work { d: d.clone(), free, busy: 1, end: None });
    let all = Shared { work, bell: Condvar::new(), file: &file, web, stop, url: &url };
    // The computer stays awake for it, but not the screen.
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
    std::thread::scope(|s| {
        let a = &all;
        s.spawn(move || a.run(Some(open)));
        for _ in 1..threads {
            s.spawn(move || a.run(None));
        }
        let mut kept = Instant::now();
        let mut w = all.lock();
        while w.end.is_none() && !stop.on() {
            w = all.bell.wait_timeout(w, TELL).unwrap_or_else(|e| e.into_inner()).0;
            let now = w.d.clone();
            drop(w);
            let keep = kept.elapsed() >= KEEP;
            if keep {
                let _ = file.sync_data();
                kept = Instant::now();
            }
            said(&now, keep);
            w = all.lock();
        }
    });
    unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    let w = all.work.into_inner().unwrap_or_else(|e| e.into_inner());
    *d = w.d;
    file.sync_data().map_err(disk)?;
    match w.end {
        Some(Err(why)) => Err(Bad::Never(why)),
        _ => Ok(()),
    }
}

/// It is all here: it gets its name.
pub(crate) fn finish(d: &mut Download) -> std::result::Result<(), String> {
    let draft = d.draft();
    let m = std::fs::metadata(&draft).map_err(|e| e.to_string())?;
    if d.parts.iter().any(|p| !p.done()) || m.is_file() && d.size.is_some_and(|s| s != m.len()) {
        return Err("The file is not complete".into());
    }
    mark_all(Path::new(&draft), if d.torrent.is_empty() { &d.url } else { "about:internet" });
    let name = d.name.clone();
    for n in 1..1000 {
        if n > 1 {
            d.name = numbered(&name, n);
        }
        // Never over another one.
        match unsafe { MoveFileExW(&HSTRING::from(&draft), &HSTRING::from(d.path()), MOVE_FILE_FLAGS(0)) } {
            Ok(()) => {
                d.ended = crate::util::now();
                return Ok(());
            }
            Err(e) if [ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS].iter().any(|x| x.to_hresult() == e.code()) => {}
            // A folder of that name says it like this.
            Err(_) if Path::new(&d.path()).exists() => {}
            Err(e) => return Err(e.message()),
        }
    }
    Err("There are too many files of that name".into())
}
fn mark_all(p: &Path, url: &str) {
    match std::fs::read_dir(p) {
        Ok(all) => all.flatten().for_each(|e| mark_all(&e.path(), url)),
        Err(_) => mark(&p.to_string_lossy(), url),
    }
}
/// Notes that it comes from the internet, so that Windows looks at it and asks before it starts.
pub fn mark(path: &str, url: &str) {
    let from: String = url.split(['?', '#']).next().unwrap_or_default().chars().filter(|c| !c.is_control()).collect();
    let _ = std::fs::write(format!("{path}:Zone.Identifier"), format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={from}\r\n"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// What a server of the tests does wrong.
    #[derive(Clone, Copy, Default, PartialEq)]
    struct Way {
        no_ranges: bool,
        no_size: bool,
        /// Every answer breaks off after so many bytes.
        cut: Option<usize>,
        /// More connections than this are turned away.
        most: usize,
        /// The first so many answers break off at once.
        broken: usize,
        slow: bool,
        page: bool,
    }
    struct Server {
        at: String,
        heard: Arc<Mutex<Vec<String>>>,
        data: Arc<Mutex<(Vec<u8>, &'static str)>>,
    }
    fn data(n: usize, seed: u32) -> Vec<u8> {
        let mut x = seed;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .collect()
    }
    fn server(body: Vec<u8>, way: Way) -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let s = Server { at: format!("http://127.0.0.1:{}", l.local_addr().unwrap().port()), heard: Arc::default(), data: Arc::new(Mutex::new((body, "\"one\""))) };
        let (heard, data, now) = (s.heard.clone(), s.data.clone(), Arc::new(AtomicUsize::new(0)));
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let (heard, data, now) = (heard.clone(), data.clone(), now.clone());
                std::thread::spawn(move || {
                    let n = now.fetch_add(1, Ordering::SeqCst) + 1;
                    let _ = answer(c, way, &heard, &data, way.most > 0 && n > way.most);
                    now.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        s
    }
    fn answer(mut c: TcpStream, way: Way, heard: &Mutex<Vec<String>>, data: &Mutex<(Vec<u8>, &'static str)>, busy: bool) -> std::io::Result<()> {
        let mut head = String::new();
        let mut r = BufReader::new(c.try_clone()?);
        while r.read_line(&mut head)? > 2 {}
        let nth = {
            let mut h = heard.lock().unwrap();
            h.push(head.clone());
            h.len()
        };
        let get = |k: &str| head.lines().find_map(|l| l.strip_prefix(k)).map(str::to_string);
        // Not the very first: the browser waits for that one.
        if nth > 1 && nth <= way.broken {
            return Ok(());
        }
        if busy {
            return c.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        if head.starts_with("GET /away") {
            return c.write_all(b"HTTP/1.1 302 Found\r\nLocation: /there/file.bin\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        if head.starts_with("GET /other") {
            // The same machine by another name.
            let port = c.local_addr()?.port();
            return c.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:{port}/file.bin\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
        }
        if head.starts_with("GET /gone") {
            return c.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        let (body, tag) = data.lock().unwrap().clone();
        let fits = get("If-Range: ").is_none_or(|t| t == tag);
        let span = get("Range: bytes=").filter(|_| !way.no_ranges && fits).map(|r| {
            let (a, b) = r.split_once('-').unwrap();
            (a.parse::<usize>().unwrap(), b.parse::<usize>().map_or(body.len(), |b| b + 1))
        });
        if span.is_some_and(|s| s.0 >= body.len()) {
            return c.write_all(b"HTTP/1.1 416 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        let (from, to) = span.unwrap_or((0, body.len()));
        let mut h = if span.is_some() { format!("HTTP/1.1 206 Part\r\nContent-Range: bytes {from}-{}/{}\r\n", to - 1, body.len()) } else { "HTTP/1.1 200 OK\r\n".into() };
        h += &format!("ETag: {tag}\r\nContent-Type: {}\r\nConnection: close\r\n", if way.page { "text/html" } else { "application/octet-stream" });
        if !way.no_size {
            h += &format!("Content-Length: {}\r\n", to - from);
        }
        c.write_all(format!("{h}\r\n").as_bytes())?;
        let b = &body[from..to];
        for (i, p) in b[..way.cut.map_or(b.len(), |n| n.min(b.len()))].chunks(64 << 10).enumerate() {
            c.write_all(p)?;
            if way.slow && i % 2 == 0 {
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        Ok(())
    }
    fn dir(name: &str) -> String {
        let d = std::env::temp_dir().join(format!("smooth-fetch-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.to_string_lossy().into_owned()
    }
    fn new(url: String, folder: &str) -> Download {
        Download { id: 1, url, folder: folder.into(), ..Default::default() }
    }
    fn run(d: Download, with: Offer, n: usize) -> Download {
        whole(d, &with, n, &Stop::default(), &|_, _| {})
    }
    fn files(d: &str) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn comes_in_parts_and_is_the_same() {
        let (body, to) = (data(20 << 20, 1), dir("parts"));
        let s = server(body.clone(), Way { slow: true, ..Way::default() });
        let d = run(new(format!("{}/file.bin", s.at), &to), Offer::default(), 4);
        assert_eq!((&d.state, d.name.as_str(), d.size), (&State::Done, "file.bin", Some(20 << 20)));
        assert!(std::fs::read(d.path()).unwrap() == body);
        assert!(s.heard.lock().unwrap().len() >= d.parts.len() && d.parts.len() > 3);
        assert!(std::fs::read_to_string(format!("{}:Zone.Identifier", d.path())).unwrap().contains("ZoneId=3"));
        // The next one of that name goes beside it.
        let d = run(new(format!("{}/file.bin", s.at), &to), Offer::default(), 1);
        assert_eq!((d.name.as_str(), files(&to)), ("file (2).bin", vec!["file (2).bin".to_string(), "file.bin".into()]));
    }
    #[test]
    fn servers_that_can_less() {
        let body = data(6 << 20, 2);
        for (i, way) in [Way { no_ranges: true, ..Way::default() }, Way { no_ranges: true, no_size: true, ..Way::default() }, Way { most: 1, slow: true, ..Way::default() }].into_iter().enumerate() {
            let (s, to) = (server(body.clone(), way), dir(&format!("less{i}")));
            let d = run(new(format!("{}/file.bin", s.at), &to), Offer::default(), 4);
            assert_eq!((&d.state, d.size), (&State::Done, Some(6 << 20)), "{i}");
            assert!(std::fs::read(d.path()).unwrap() == body, "{i}");
        }
        let (s, to) = (server(vec![], Way::default()), dir("empty"));
        s.data.lock().unwrap().0.clear();
        let d = run(new(format!("{}/file.bin", s.at), &to), Offer::default(), 4);
        assert_eq!((d.state, files(&to)), (State::Done, vec!["file.bin".to_string()]));
    }
    #[test]
    fn a_line_that_breaks_off_is_taken_up_again() {
        let (body, to) = (data(5 << 20, 3), dir("cut"));
        let s = server(body.clone(), Way { cut: Some(2 << 20), ..Way::default() });
        let d = run(new(format!("{}/file.bin", s.at), &to), Offer::default(), 1);
        assert_eq!(d.state, State::Done);
        assert!(std::fs::read(d.path()).unwrap() == body);
    }
    #[test]
    fn all_connections_come_back() {
        let (body, to) = (data(48 << 20, 8), dir("back"));
        let s = server(body.clone(), Way { broken: 4, slow: true, ..Way::default() });
        let (most, t) = (Mutex::new(0), Instant::now());
        // Parts that are begun but not done are those somebody is at.
        let d = whole(new(format!("{}/file.bin", s.at), &to), &Offer::default(), 4, &Stop::default(), &|d, _| {
            let n = d.parts.iter().filter(|p| p.at > p.from && !p.done()).count();
            let mut m = most.lock().unwrap();
            *m = n.max(*m);
        });
        assert_eq!(d.state, State::Done);
        assert!(std::fs::read(d.path()).unwrap() == body);
        assert!(most.into_inner().unwrap() >= 3, "{:?}", t.elapsed());
    }
    #[test]
    fn pauses_and_goes_on() {
        let (body, to) = (data(12 << 20, 4), dir("pause"));
        let s = server(body.clone(), Way { slow: true, ..Way::default() });
        let stop = Stop::default();
        let halt = |d: &Download, _| {
            if d.have() > 2 << 20 {
                stop.pause()
            }
        };
        let mut d = whole(new(format!("{}/file.bin", s.at), &to), &Offer::default(), 2, &stop, &halt);
        assert!(d.state == State::Paused && d.have() > 2 << 20 && d.have() < 12 << 20, "{:?}", d.state);
        let (had, asked) = (d.have(), s.heard.lock().unwrap().len());
        let first = Mutex::new(None);
        d = whole(d, &Offer::default(), 2, &Stop::default(), &|d, _| {
            first.lock().unwrap().get_or_insert(d.have());
        });
        assert_eq!((d.state.clone(), first.into_inner().unwrap()), (State::Done, Some(had)));
        assert!(std::fs::read(d.path()).unwrap() == body && s.heard.lock().unwrap().len() > asked);
    }
    #[test]
    fn a_file_that_has_changed_comes_anew() {
        let (body, to) = (data(16 << 20, 5), dir("changed"));
        let s = server(data(16 << 20, 6), Way { slow: true, ..Way::default() });
        let stop = Stop::default();
        let halt = |d: &Download, _| {
            if d.have() > 1 << 20 {
                stop.pause()
            }
        };
        let d = whole(new(format!("{}/file.bin", s.at), &to), &Offer::default(), 2, &stop, &halt);
        assert_eq!(d.state, State::Paused);
        *s.data.lock().unwrap() = (body.clone(), "\"two\"");
        let d = run(d, Offer::default(), 2);
        assert_eq!(d.state, State::Done);
        assert!(std::fs::read(d.path()).unwrap() == body, "no mixture of both");
    }
    #[test]
    fn what_is_dropped_leaves_nothing() {
        let to = dir("drop");
        let s = server(data(8 << 20, 7), Way { slow: true, ..Way::default() });
        let stop = Stop::default();
        whole(new(format!("{}/file.bin", s.at), &to), &Offer::default(), 2, &stop, &|d: &Download, _| {
            if d.have() > 0 {
                stop.drop_it()
            }
        });
        assert!(files(&to).is_empty());
    }
    #[test]
    fn what_the_browser_knows_goes_only_where_it_belongs() {
        let (s, to) = (server(data(1000, 8), Way::default()), dir("cookies"));
        let with = || Offer { cookies: "key=secret".into(), agent: "Browser/1".into(), ..Default::default() };
        let d = run(Download { page: format!("{}/page?q=1", s.at), ..new(format!("{}/away", s.at), &to) }, with(), 4);
        assert_eq!((d.state, d.name.as_str()), (State::Done, "file.bin"));
        {
            let h = s.heard.lock().unwrap();
            assert!(h.len() == 2 && h.iter().all(|h| h.contains("Cookie: key=secret") && h.contains("User-Agent: Browser/1") && h.contains("/page?q=1")), "{h:?}");
        }
        s.heard.lock().unwrap().clear();
        let d = run(Download { page: format!("{}/page?q=1", s.at), ..new(format!("{}/other", s.at), &to) }, with(), 4);
        assert_eq!(d.state, State::Done);
        let h = s.heard.lock().unwrap();
        assert!(h[0].contains("secret") && !h[1].contains("secret") && !h[1].contains("q=1"), "{h:?}");
    }
    #[test]
    fn what_is_not_the_file_is_not_taken() {
        let (s, to) = (server(data(1000, 9), Way { page: true, ..Way::default() }), dir("page"));
        for d in [Download { kind: "application/zip".into(), ..new(format!("{}/a.zip", s.at), &to) }, new(format!("{}/a", s.at), &to), new(format!("{}/gone", s.at), &to)] {
            assert!(matches!(run(d, Offer::default(), 4).state, State::Failed(_)));
        }
        let s = server(data(1000, 9), Way::default());
        assert!(matches!(run(Download { size: Some(999), ..new(format!("{}/a.zip", s.at), &to) }, Offer::default(), 4).state, State::Failed(_)));
        assert!(matches!(run(new("file:///c:/windows/win.ini".into(), &to), Offer::default(), 4).state, State::Failed(_)));
        assert!(files(&to).is_empty());
    }
    #[test]
    fn a_range_says_where_it_is() {
        assert_eq!(range("bytes 0-9/100"), Some((0, 9, Some(100))));
        assert_eq!(range("bytes 5-9/*"), Some((5, 9, None)));
        assert_eq!((range("bytes */100"), range("bytes 9-5/100"), range("")), (None, None, None));
    }
    #[test]
    fn where_it_was_found_is_told_sparingly() {
        let to = |u| address(u).unwrap();
        assert_eq!(led_by("https://a.b/x?y=1#z", &to("https://a.b/f")), Some("https://a.b/x?y=1".into()));
        assert_eq!(led_by("https://a.b/x?y=1", &to("https://c.d/f")), Some("https://a.b/".into()));
        assert_eq!((led_by("https://a.b/x", &to("http://a.b/f")), led_by("", &to("http://a.b/f"))), (None, None));
        assert_eq!(joined("https://a.b/c/d?e", "../f"), Some("https://a.b/f".into()));
        assert_eq!(joined("https://a.b/c", "file:///c:/x"), None);
    }
}
