//! Tabs that play, as the extension in the browser tells them.
//!
//! The browser starts a copy of this program and speaks to it over its standard input and output. That copy only
//! passes everything on, through a pipe, to the shell that is running. It ends when either of them does.
use crate::image::{self, Pixels};
use smooth_core::pages::{self, Message, Page};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::CreateEventW;
use windows::Win32::System::IO::*;

/// Both ends read and write at the same time. An ordinary handle would make the writer wait for the reader.
struct Pipe(HANDLE);
unsafe impl Send for Pipe {}
unsafe impl Sync for Pipe {}
impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
impl Pipe {
    /// Each data folder has a shell of its own.
    fn name() -> HSTRING {
        let id = crate::util::data_dir().to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        HSTRING::from(format!(r"\\.\pipe\smooth-tabs-{id:016x}"))
    }
    /// Do something that ends later, and wait for it.
    fn wait(&self, f: impl FnOnce(*mut OVERLAPPED) -> Result<()>) -> Result<usize> {
        unsafe {
            let event = CreateEventW(None, true, false, None)?;
            let mut o = OVERLAPPED { hEvent: event, ..Default::default() };
            let mut n = 0;
            let r = match f(&mut o) {
                Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => Err(e),
                _ => GetOverlappedResult(self.0, &o, &mut n, true),
            };
            let _ = CloseHandle(event);
            r.map(|_| n as usize)
        }
    }
    fn read(&self, buf: &mut [u8]) -> Result<usize> {
        self.wait(|o| unsafe { ReadFile(self.0, Some(buf), None, Some(o)) })
    }
    fn write(&self, mut b: &[u8]) -> Result<()> {
        while !b.is_empty() {
            let n = self.wait(|o| unsafe { WriteFile(self.0, Some(b), None, Some(o)) })?;
            b = &b[n..];
        }
        Ok(())
    }
    /// The shell's end. `first`: nobody else may have taken the name.
    fn listen(name: &HSTRING, first: bool) -> Result<Pipe> {
        let mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { Default::default() };
        let h = unsafe { CreateNamedPipeW(name, mode, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 1 << 16, 1 << 16, 0, None) };
        if h.is_invalid() {
            return Err(Error::from_thread());
        }
        Ok(Pipe(h))
    }
    fn accept(&self) -> Result<()> {
        match self.wait(|o| unsafe { ConnectNamedPipe(self.0, Some(o)) }) {
            Err(e) if e.code() != ERROR_PIPE_CONNECTED.to_hresult() => Err(e),
            _ => Ok(()),
        }
    }
    fn open(name: &HSTRING) -> Result<Pipe> {
        unsafe {
            let _ = WaitNamedPipeW(name, 1000);
            // It may not act in our name, whoever is at the other end.
            let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
            CreateFileW(name, GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None).map(Pipe)
        }
    }
}

/// The copy that the browser has started. Returns when there is nothing left to pass on.
pub fn relay() {
    // Without a shell there is nobody to tell. The extension tries again later.
    let Ok(pipe) = Pipe::open(&Pipe::name()).map(Arc::new) else { return };
    let back = pipe.clone();
    std::thread::spawn(move || {
        let mut buf = [0; 4096];
        let mut out = std::io::stdout();
        while let Ok(n @ 1..) = back.read(&mut buf) {
            if out.write_all(&buf[..n]).and_then(|_| out.flush()).is_err() {
                break;
            }
        }
        std::process::exit(0);
    });
    let mut buf = vec![0; 1 << 16];
    while let Ok(n @ 1..) = std::io::stdin().read(&mut buf) {
        if pipe.write(&buf[..n]).is_err() {
            break;
        }
    }
}

/// A tab with its pictures.
#[derive(Clone)]
pub(crate) struct Tab {
    pub key: u64,
    /// The program of its browser.
    pub app: String,
    pub page: Page,
    /// When its position was true.
    pub at: Instant,
    pub cover: Option<Arc<Pixels>>,
    pub icon: Option<Arc<Pixels>>,
}

struct Link {
    n: u32,
    app: String,
    pipe: Arc<Pipe>,
    pages: Vec<Page>,
    at: Instant,
    pictures: HashMap<String, Arc<Pixels>>,
}

/// All browsers that are connected.
#[derive(Clone, Default)]
pub(crate) struct Tabs(Arc<Mutex<Vec<Link>>>);

/// Keys of tabs have this bit, so they never meet those of other players.
pub(crate) const TAB: u64 = 1 << 63;

impl Tabs {
    fn links(&self) -> MutexGuard<'_, Vec<Link>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn list(&self) -> Vec<Tab> {
        let links = self.links();
        links
            .iter()
            .flat_map(|l| {
                l.pages.iter().filter(|p| !p.title.is_empty()).map(|p| {
                    let get = |k: &Option<String>| l.pictures.get(k.as_ref()?).cloned();
                    Tab { key: TAB | (l.n as u64) << 32 | p.tab as u64, app: l.app.clone(), at: l.at, cover: get(&p.cover), icon: get(&p.icon), page: p.clone() }
                })
            })
            .collect()
    }
    pub fn send(&self, key: u64, action: &str, value: f64) {
        let pipe = self.links().iter().find(|l| TAB | (l.n as u64) << 32 == key & !(u32::MAX as u64)).map(|l| l.pipe.clone());
        if let Some(p) = pipe {
            let _ = p.write(&pages::command(key as u32, action, value));
        }
    }
    fn take(&self, n: u32, m: Message) {
        let mut links = self.links();
        let Some(l) = links.iter_mut().find(|l| l.n == n) else { return };
        match m {
            // Only names of programs, for that is what it is used as.
            Message::Hello { browser } if browser.len() < 20 && browser.chars().all(|c| c.is_ascii_alphanumeric()) => l.app = format!("{browser}.exe"),
            Message::Hello { .. } => {}
            Message::Players { players } => {
                (l.pages, l.at) = (players, Instant::now());
            }
            Message::Picture { key, data } => {
                if l.pictures.len() >= 80 {
                    // The extension would send it again under another name, so only what is out of use goes.
                    let used: Vec<&String> = l.pages.iter().flat_map(|p| [&p.cover, &p.icon]).flatten().collect();
                    l.pictures.retain(|k, _| used.contains(&k));
                }
                if let Some(p) = pages::base64(&data).and_then(|b| image::decode(&b, 400).ok()) {
                    l.pictures.insert(key, Arc::new(p));
                }
            }
        }
    }
    /// Wait for browsers. `changed` is called after everything that is new.
    pub fn serve(&self, changed: impl Fn() + Clone + Send + 'static) {
        self.serve_as(Pipe::name(), changed)
    }
    fn serve_as(&self, name: HSTRING, changed: impl Fn() + Clone + Send + 'static) {
        let all = self.clone();
        crate::util::thread("tabs", move || {
            let mut n = 0;
            // Nobody but us may use the name; if somebody does, there is nothing to be had here.
            while let Ok(pipe) = Pipe::listen(&name, n == 0).map(Arc::new) {
                n += 1;
                if pipe.accept().is_err() {
                    continue;
                }
                let (all, changed) = (all.clone(), changed.clone());
                crate::util::thread("tab", move || {
                    all.links().push(Link { n, app: String::new(), pipe: pipe.clone(), pages: vec![], at: Instant::now(), pictures: HashMap::new() });
                    let (mut buf, mut got) = (vec![0; 1 << 16], vec![]);
                    'on: while let Ok(k @ 1..) = pipe.read(&mut buf) {
                        got.extend_from_slice(&buf[..k]);
                        loop {
                            match pages::next(&mut got) {
                                Ok(Some(m)) => {
                                    if let Some(m) = pages::read(&m) {
                                        let show = matches!(m, Message::Players { .. });
                                        all.take(n, m);
                                        if show {
                                            changed();
                                        }
                                    }
                                }
                                Ok(None) => break,
                                Err(pages::Stranger) => break 'on,
                            }
                        }
                    }
                    all.links().retain(|l| l.n != n);
                    changed();
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn a_browser_comes_plays_and_goes() {
        let name = HSTRING::from(format!(r"\\.\pipe\smooth-test-{}", std::process::id()));
        let tabs = Tabs::default();
        let (tx, rx) = channel();
        tabs.serve_as(name.clone(), move || {
            let _ = tx.send(());
        });
        let mut pipe = Pipe::open(&name);
        for _ in 0..50 {
            if pipe.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
            pipe = Pipe::open(&name);
        }
        let pipe = pipe.unwrap();
        let say = |s: &str| pipe.write(&[&(s.len() as u32).to_le_bytes()[..], s.as_bytes()].concat()).unwrap();
        say(r#"{"type":"hello","browser":"brave"}"#);
        say(r#"{"type":"players","players":[{"tab":5,"title":"Rain","playing":true},{"tab":6,"title":"Snow"}]}"#);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let list = tabs.list();
        assert_eq!(list.iter().map(|t| (t.app.as_str(), t.page.title.as_str())).collect::<Vec<_>>(), [("brave.exe", "Rain"), ("brave.exe", "Snow")]);
        // While the other end waits for more, a command goes the other way.
        tabs.send(list[1].key, "pause", 0.0);
        let mut buf = [0; 200];
        let n = pipe.read(&mut buf).unwrap();
        let got = pages::next(&mut buf[..n].to_vec()).unwrap().unwrap();
        assert!(String::from_utf8(got).unwrap().contains(r#""tab":6"#));
        drop(pipe);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(tabs.list().is_empty());
    }
}
