//! Sending to a phone with Quick Share. A word over Bluetooth wakes phones up, they announce themselves in
//! the local network, and everything else goes there directly, locked with a key only the two know.
use crate::crypt::{self, Aes, Pair};
use crate::util::thread;
use crate::Post;
use smooth_core::share::{self as wire, Heard, Hearing, Item, Load, Part, Said, Why};
use std::collections::HashSet;
use std::ffi::c_void;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Result, HSTRING, PWSTR};
use windows::Devices::Bluetooth::Advertisement::*;
use windows::Storage::Streams::DataWriter;
use windows::Win32::NetworkManagement::Dns::*;

/// Windows has taken the question and answers later.
const DNS_REQUEST_PENDING: i32 = 9506;

#[derive(Clone, Debug, PartialEq)]
pub struct Phone {
    /// What it is called in the network; another one each time it shows up.
    pub id: String,
    pub name: String,
    pub kind: u8,
    pub at: SocketAddr,
    /// It has read our QR code.
    pub invited: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Found(Phone),
    Lost(String),
    /// Connected. Both show this number, and the phone asks its owner.
    Asking(String),
    /// So many bytes of so many.
    Sent(u64, u64),
    Done,
    Failed(Why),
}

/// The key behind the QR code on show.
pub struct Code {
    pair: Pair,
    token: [u8; 16],
    names: [u8; 16],
    pub link: String,
}
impl Code {
    pub fn new() -> Result<Code> {
        let pair = Pair::to_sign()?;
        let key = [&[0, 0, 2 | pair.y[31] & 1][..], &pair.x].concat();
        let half = |info: &[u8]| crypt::derive(&key, &[], info).map(|k| std::array::from_fn(|i| k[i]));
        Ok(Code { token: half(b"advertisingContext")?, names: half(b"encryptionKey")?, link: wire::link(&key), pair })
    }
    /// The name of a device that has read it; empty if it told us that already.
    fn invited(&self, said: &[u8]) -> Option<String> {
        if said == self.token {
            return Some(String::new());
        }
        let name = crypt::open(&self.names, &self.token, said).ok()?;
        Some(String::from_utf8_lossy(&name).chars().filter(|c| !c.is_control()).take(60).collect())
    }
}

// Finding.

/// Looks for phones for as long as it lives.
pub struct Finder {
    _stop: Sender<()>,
}
struct Seen {
    /// Nobody listens any more once this is gone.
    post: Mutex<Option<Post<Event>>>,
    code: Option<Arc<Code>>,
    known: Mutex<HashSet<String>>,
}

pub fn find(code: Option<Arc<Code>>, post: Post<Event>) -> Finder {
    let (stop, stopped) = channel::<()>();
    let seen = Arc::new(Seen { post: Mutex::new(Some(post)), code, known: Default::default() });
    thread("phones", move || {
        // Without Bluetooth there are still the phones that are awake, and those that read the code.
        let call = call().ok();
        loop {
            let browse = browse(&seen);
            // A question gets lost now and then, so it is asked again while somebody looks at the list.
            let end = stopped.recv_timeout(Duration::from_secs(6));
            if let Some(b) = browse {
                unsafe { DnsServiceBrowseCancel(&b) };
            }
            if !matches!(end, Err(RecvTimeoutError::Timeout)) {
                break;
            }
        }
        *seen.post.lock().unwrap() = None;
        if let Some(c) = call {
            let _ = c.Stop();
        }
    });
    Finder { _stop: stop }
}

/// Phones announce themselves only once somebody nearby says this.
fn call() -> Result<BluetoothLEAdvertisementPublisher> {
    let mut b = [0u8; 26];
    b[..7].copy_from_slice(&[0x2c, 0xfe, 0xfc, 0x12, 0x8e, 0x01, 0x42]);
    b[16..].copy_from_slice(&crypt::random::<10>()?);
    let w = DataWriter::new()?;
    w.WriteBytes(&b)?;
    const SERVICE_DATA: u8 = 0x16;
    let a = BluetoothLEAdvertisement::new()?;
    a.DataSections()?.Append(&BluetoothLEAdvertisementDataSection::Create(SERVICE_DATA, &w.DetachBuffer()?)?)?;
    let p = BluetoothLEAdvertisementPublisher::Create(&a)?;
    p.Start()?;
    Ok(p)
}

fn browse(seen: &Arc<Seen>) -> Option<DNS_SERVICE_CANCEL> {
    // Windows may still answer after it was told to stop, and does not say when it is through. So it keeps
    // a share of this for good: a few hundred bytes for each question.
    let seen = Arc::into_raw(seen.clone());
    let q = DNS_SERVICE_BROWSE_REQUEST {
        Version: DNS_QUERY_REQUEST_VERSION1.0,
        InterfaceIndex: 0,
        QueryName: w!("_FC9F5ED42C8A._tcp.local"),
        Anonymous: DNS_SERVICE_BROWSE_REQUEST_0 { pBrowseCallback: Some(answered) },
        pQueryContext: seen.cast_mut().cast(),
    };
    let mut c = DNS_SERVICE_CANCEL::default();
    (unsafe { DnsServiceBrowse(&q, &mut c) } == DNS_REQUEST_PENDING).then_some(c)
}
unsafe extern "system" fn answered(_: u32, seen: *const c_void, list: *const DNS_RECORDW) {
    let seen = &*seen.cast::<Seen>();
    let mut r = list;
    while let Some(x) = r.as_ref() {
        if x.wType == DNS_TYPE_PTR.0 && !x.Data.PTR.pNameHost.is_null() {
            let id = x.Data.PTR.pNameHost.to_string().unwrap_or_default();
            if x.dwTtl == 0 {
                if seen.known.lock().unwrap().remove(&id) {
                    seen.tell(Event::Lost(id));
                }
            } else if seen.known.lock().unwrap().insert(id.clone()) && !seen.look_up(&id) {
                seen.known.lock().unwrap().remove(&id);
            }
        }
        r = x.pNext;
    }
    if !list.is_null() {
        DnsFree(Some(list.cast()), DnsFreeRecordList);
    }
}
struct Wanted {
    seen: Arc<Seen>,
    id: String,
    name: HSTRING,
}
impl Seen {
    fn tell(&self, e: Event) {
        let post = self.post.lock().unwrap().clone();
        if let Some(p) = post {
            p(e);
        }
    }
    /// Ask where it is and what it says about itself.
    ///
    /// # Safety
    /// `self` must be in an `Arc`, one share of which is never given back.
    unsafe fn look_up(&self, id: &str) -> bool {
        let me: *const Seen = self;
        Arc::increment_strong_count(me);
        let ask = Box::into_raw(Box::new(Wanted { seen: Arc::from_raw(me), id: id.into(), name: id.into() }));
        let q = DNS_SERVICE_RESOLVE_REQUEST {
            Version: DNS_QUERY_REQUEST_VERSION1.0,
            InterfaceIndex: 0,
            QueryName: PWSTR((*ask).name.as_ptr().cast_mut()),
            pResolveCompletionCallback: Some(found),
            pQueryContext: ask.cast(),
        };
        let mut c = DNS_SERVICE_CANCEL::default();
        let ok = DnsServiceResolve(&q, &mut c) == DNS_REQUEST_PENDING;
        if !ok {
            drop(Box::from_raw(ask));
        }
        ok
    }
    fn phone(&self, id: &str, i: &DNS_SERVICE_INSTANCE) -> Option<Phone> {
        let ip = unsafe { i.ip4Address.as_ref() }?;
        let n = (0..i.dwPropertyCount as usize).find_map(|k| unsafe {
            let (key, value) = (*i.keys.add(k), *i.values.add(k));
            (!key.is_null() && !value.is_null() && key.to_string().ok()? == "n").then(|| value.to_string().ok())?
        })?;
        let e = wire::endpoint(&n)?;
        let invited = self.code.as_ref().and_then(|c| c.invited(e.code.as_deref()?));
        // One that wants to stay hidden stays so, unless its owner has just shown us otherwise.
        let name = e.name.or_else(|| invited.clone().filter(|n| !n.is_empty()))?;
        Some(Phone { id: id.into(), name, kind: e.kind, at: (Ipv4Addr::from(ip.to_ne_bytes()), i.wPort).into(), invited: invited.is_some() })
    }
}
unsafe extern "system" fn found(_: u32, ask: *const c_void, i: *const DNS_SERVICE_INSTANCE) {
    let ask = Box::from_raw(ask.cast_mut().cast::<Wanted>());
    match i.as_ref().and_then(|i| ask.seen.phone(&ask.id, i)) {
        Some(p) => ask.seen.tell(Event::Found(p)),
        // Maybe the next time.
        None => drop(ask.seen.known.lock().unwrap().remove(&ask.id)),
    }
    if !i.is_null() {
        DnsServiceFreeInstance(i);
    }
}

// Sending.

/// Stops what is being sent when it is dropped.
pub struct Sending(Arc<AtomicBool>);
impl Drop for Sending {
    fn drop(&mut self) {
        self.0.store(true, SeqCst);
    }
}
pub fn send(to: SocketAddr, what: Load, code: Option<Arc<Code>>, post: Post<Event>) -> Sending {
    let stop = Arc::new(AtomicBool::new(false));
    let s = Sending(stop.clone());
    thread("to a phone", move || {
        let end = match carry(to, what, code, &stop, &post) {
            Ok(()) => Event::Done,
            Err(w) => Event::Failed(w),
        };
        log(&format!("end: {end:?}"));
        // It may have been told already that all is well, and then nobody wants to hear it again.
        if !stop.load(SeqCst) {
            post(end);
        }
    });
    s
}

/// With `SMOOTH_SHARE_LOG` set to a file, the kinds of messages and how it ended are written there, never what was sent.
fn log(s: &str) {
    use std::sync::OnceLock;
    static TO: OnceLock<Option<(Mutex<std::fs::File>, Instant)>> = OnceLock::new();
    let to = TO.get_or_init(|| {
        let p = std::env::var_os("SMOOTH_SHARE_LOG")?;
        Some((Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(p).ok()?), Instant::now()))
    });
    if let Some((f, start)) = to {
        let _ = writeln!(f.lock().unwrap(), "{:9.3} {s}", start.elapsed().as_secs_f32());
    }
}

/// The longest message a phone may send us.
const LONGEST: usize = 5 << 20;
const PIECE: usize = 512 << 10;
/// Both sides give up on one that has been silent for longer.
const ALIVE: Duration = Duration::from_secs(10);

fn put(s: &mut TcpStream, b: &[u8]) -> std::io::Result<()> {
    // In one go, or the length would travel alone.
    s.write_all(&[&(b.len() as u32).to_be_bytes()[..], b].concat())
}
fn get(s: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut n = [0; 4];
    s.read_exact(&mut n)?;
    let n = u32::from_be_bytes(n) as usize;
    if n > LONGEST {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut b = vec![0; n];
    s.read_exact(&mut b)?;
    Ok(b)
}

/// One direction of the conversation.
struct Lock {
    aes: Aes,
    sum: [u8; 32],
    seq: i32,
}
impl Lock {
    fn new(secret: &[u8; 32], who: &str) -> Result<Lock> {
        let k = crypt::derive(secret, &crypt::sha256(b"D2D")?, who.as_bytes())?;
        let salt = crypt::sha256(b"SecureMessage")?;
        Ok(Lock { aes: Aes::new(&crypt::derive(&k, &salt, b"ENC:2")?)?, sum: crypt::derive(&k, &salt, b"SIG:1")?, seq: 0 })
    }
    fn seal(&mut self, m: &[u8]) -> Result<Vec<u8>> {
        self.seq += 1;
        let iv = crypt::random()?;
        let l = wire::locked(&iv, &self.aes.lock(&iv, &wire::numbered(self.seq, m))?);
        Ok(wire::sealed(&l, &crypt::hmac(&self.sum, &l)?))
    }
    fn open(&mut self, b: &[u8]) -> Option<Vec<u8>> {
        let (l, sum) = wire::unsealed(b)?;
        if !crypt::same(&crypt::hmac(&self.sum, l).ok()?, sum) {
            return None;
        }
        self.seq += 1;
        let (iv, body) = wire::unlocked(l)?;
        wire::unnumbered(&self.aes.unlock(&iv, body).ok()?, self.seq).map(<[u8]>::to_vec)
    }
}
/// What both sides know after the handshake: the number to compare, and the key of the conversation.
fn secrets(shared: &[u8; 32], first: &[u8], second: &[u8]) -> Result<([u8; 32], [u8; 32])> {
    let (key, said) = (crypt::sha256(shared)?, [first, second].concat());
    Ok((crypt::derive(&key, b"UKEY2 v1 auth", &said)?, crypt::derive(&key, b"UKEY2 v1 next", &said)?))
}

struct Talk<'a> {
    s: TcpStream,
    out: Lock,
    heard: Receiver<Heard>,
    stop: &'a AtomicBool,
    /// When we last said something.
    said: Instant,
}
impl Talk<'_> {
    /// Everything is on its way. The phone still has to put it where it belongs, and gives up on all of it if
    /// we leave before that, so it is the one to hang up.
    fn see_off(&mut self, files: &[(std::path::PathBuf, Item)], post: &Post<Event>) -> std::result::Result<(), Why> {
        let (start, mut open, mut told) = (Instant::now(), files.iter().map(|f| f.1.id).collect::<HashSet<_>>(), false);
        while start.elapsed() < Duration::from_secs(60) {
            if self.said.elapsed() > ALIVE {
                self.say(&wire::alive(false))?;
            }
            match self.heard.recv_timeout(Duration::from_millis(200)) {
                Ok(Heard::Said(Said::Cancel)) if !told => return Err(Why::Stopped),
                Ok(Heard::Got(id)) => drop(open.remove(&id)),
                Ok(Heard::Ping) => self.say(&wire::alive(true))?,
                Ok(Heard::Bye) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                _ => {}
            }
            // Not every phone says that it has everything; then silence has to do.
            if !told && (!files.is_empty() && open.is_empty() || start.elapsed() > Duration::from_secs(4)) {
                told = true;
                post(Event::Done);
            }
        }
        let _ = self.say(&wire::bye());
        Ok(())
    }
    fn say(&mut self, m: &[u8]) -> std::result::Result<(), Why> {
        let b = self.out.seal(m).map_err(|_| Why::Broken)?;
        self.said = Instant::now();
        put(&mut self.s, &b).map_err(|_| Why::Broken)
    }
    fn whole(&mut self, id: i64, b: &[u8]) -> std::result::Result<(), Why> {
        let n = b.len() as u64;
        self.say(&wire::piece(id, Part::Bytes, "", n, 0, Some(b)))?;
        self.say(&wire::piece(id, Part::Bytes, "", n, n, None))
    }
    fn share(&mut self, b: &[u8]) -> std::result::Result<(), Why> {
        self.whole(id()?, b)
    }
    /// Deal with what has come. Gives back what was said about sharing.
    fn listen(&mut self, wait: Duration) -> std::result::Result<Option<Said>, Why> {
        if self.stop.load(SeqCst) {
            // Let the phone know, or it would go on waiting.
            let _ = self.share(&wire::cancel()).and_then(|_| self.say(&wire::bye()));
            return Err(Why::Stopped);
        }
        if self.said.elapsed() > ALIVE {
            self.say(&wire::alive(false))?;
        }
        match self.heard.recv_timeout(wait) {
            Ok(Heard::Said(Said::Cancel)) => Err(Why::Stopped),
            Ok(Heard::Said(s)) => Ok(Some(s)),
            Ok(Heard::Ping) => self.say(&wire::alive(true)).map(|_| None),
            Ok(Heard::Nothing | Heard::Got(_)) | Err(RecvTimeoutError::Timeout) => Ok(None),
            Ok(Heard::Bye) | Err(RecvTimeoutError::Disconnected) => Err(Why::Broken),
        }
    }
    fn until<T>(&mut self, limit: Duration, want: impl Fn(Said) -> Option<T>) -> std::result::Result<T, Why> {
        let end = Instant::now() + limit;
        while Instant::now() < end {
            if let Some(x) = self.listen(Duration::from_millis(150))?.and_then(&want) {
                return Ok(x);
            }
        }
        Err(Why::NoAnswer)
    }
}
fn id() -> std::result::Result<i64, Why> {
    crypt::random().map(i64::from_le_bytes).map_err(|_| Why::Broken)
}

fn carry(to: SocketAddr, what: Load, code: Option<Arc<Code>>, stop: &AtomicBool, post: &Post<Event>) -> std::result::Result<(), Why> {
    // Everything that can go wrong here should do so before the phone is asked.
    let mut files = vec![];
    if let Load::Files(list) = &what {
        for p in wire::gather(list)? {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let Ok(size) = std::fs::File::open(&p).and_then(|f| f.metadata()).map(|m| m.len()) else { return Err(Why::File(name)) };
            files.push((p, Item { id: id()?, name, size }));
        }
    }
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(6)).map_err(|_| Why::Unreachable)?;
    let limit = Some(Duration::from_secs(15));
    let _ = (s.set_nodelay(true), s.set_read_timeout(limit), s.set_write_timeout(limit));
    let (out, mut into, auth) = greet(&mut s)?;
    log("agreed on keys");
    post(Event::Asking(wire::pin(&auth)));

    let (tx, heard) = channel();
    let mut ear = s.try_clone().map_err(|_| Why::Broken)?;
    let _ = ear.set_read_timeout(None);
    thread("from a phone", move || {
        let mut hearing = Hearing::default();
        loop {
            let b = match get(&mut ear) {
                Ok(b) => b,
                Err(e) => return log(&format!("the phone hung up: {:?}", e.kind())),
            };
            let Some(m) = into.open(&b) else { return log("it was not locked as agreed") };
            let h = hearing.hear(&m);
            log(&format!("heard {:?} {h:?}", wire::kind(&m)));
            let Some(h) = h else { return };
            if tx.send(h).is_err() {
                break;
            }
        }
    });
    let mut t = Talk { s, out, heard, stop, said: Instant::now() };
    let r = hand_over(&mut t, &what, &files, &auth, code, post);
    log(&format!("all said: {r:?}"));
    let r = r.and_then(|_| t.see_off(&files, post));
    // Ends the thread that listens, too.
    let _ = t.s.shutdown(Shutdown::Both);
    r
}

/// Agree on keys: one direction, the other, and what the number is made of.
fn greet(s: &mut TcpStream) -> std::result::Result<(Lock, Lock, [u8; 32]), Why> {
    let bad = |_| Why::Broken;
    let name = std::env::var("COMPUTERNAME").unwrap_or("Windows".into());
    let id: String = crypt::random::<4>().map_err(bad)?.iter().map(|b| (b'A' + b % 26) as char).collect();
    put(s, &wire::hello(&id, &name, &wire::about_us(&name, &crypt::random().map_err(bad)?))).map_err(|_| Why::Broken)?;
    let ours = Pair::to_agree().map_err(bad)?;
    let third = wire::finish(&ours.x, &ours.y);
    let first = wire::init(&crypt::random().map_err(bad)?, &crypt::sha512(&third).map_err(bad)?);
    put(s, &first).map_err(|_| Why::Broken)?;
    let second = get(s).map_err(|_| Why::Broken)?;
    let shared = ours.agree(&wire::their_key(&second).ok_or(Why::Broken)?).map_err(bad)?;
    let (auth, next) = secrets(&shared, &first, &second).map_err(bad)?;
    put(s, &third).and_then(|_| put(s, &wire::agreed())).map_err(|_| Why::Broken)?;
    if !wire::is_agreed(&get(s).map_err(|_| Why::Broken)?) {
        return Err(Why::Refused);
    }
    Ok((Lock::new(&next, "client").map_err(bad)?, Lock::new(&next, "server").map_err(bad)?, auth))
}

fn hand_over(t: &mut Talk, what: &Load, files: &[(std::path::PathBuf, Item)], auth: &[u8; 32], code: Option<Arc<Code>>, post: &Post<Event>) -> std::result::Result<(), Why> {
    let soon = Duration::from_secs(20);
    let proof = code.and_then(|c| c.pair.sign(auth).ok());
    let noise = crypt::random().map_err(|_| Why::Broken)?;
    t.share(&wire::who(&noise, proof.as_ref()))?;
    t.until(soon, |s| (s == Said::Who).then_some(()))?;
    t.share(&wire::unable())?;
    t.until(soon, |s| (s == Said::Known).then_some(()))?;
    let words = id()?;
    t.share(&match what {
        Load::Text(x) => wire::text(words, x),
        Load::Files(_) => wire::files(&files.iter().map(|f| f.1.clone()).collect::<Vec<_>>()),
    })?;
    // The phone gives up after a minute by itself.
    t.until(Duration::from_secs(90), |s| if let Said::Answer(a) = s { Some(a) } else { None })??;

    let total = match what {
        Load::Text(x) => x.len() as u64,
        Load::Files(_) => files.iter().map(|f| f.1.size).sum(),
    };
    post(Event::Sent(0, total));
    if let Load::Text(x) = what {
        return t.whole(words, x.as_bytes());
    }
    let (mut sent, mut told, mut buf) = (0, Instant::now(), vec![0; PIECE]);
    for (path, f) in files {
        let bad = |_| Why::File(f.name.clone());
        let mut file = std::fs::File::open(path).map_err(bad)?;
        let mut at = 0;
        while at < f.size {
            t.listen(Duration::ZERO)?;
            let n = (f.size - at).min(PIECE as u64) as usize;
            // The size was promised; a file that has become shorter cannot keep it.
            file.read_exact(&mut buf[..n]).map_err(bad)?;
            t.say(&wire::piece(f.id, Part::File, &f.name, f.size, at, Some(&buf[..n])))?;
            at += n as u64;
            sent += n as u64;
            if told.elapsed() > Duration::from_millis(100) {
                told = Instant::now();
                post(Event::Sent(sent, total));
            }
        }
        t.say(&wire::piece(f.id, Part::File, &f.name, f.size, f.size, None))?;
    }
    post(Event::Sent(total, total));
    Ok(())
}

/// Is there a radio that can call phones? For the probe.
pub fn can_call() -> Result<String> {
    let p = call()?;
    std::thread::sleep(Duration::from_millis(700));
    let s = format!("{:?}", p.Status()?);
    p.Stop()?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::share::{In, Out};
    use std::net::TcpListener;

    /// The id, the kind, and all of it.
    type Got = (u64, u64, Vec<u8>);
    /// A phone that says yes or no, and gives back what it got: the number it showed, and the pieces by id.
    ///
    /// Like a real one it says what it has got, needs a moment to put it away, and is not to be left before that.
    fn phone(l: TcpListener, answer: u64, things: usize) -> (String, Vec<Got>) {
        let mut s = l.accept().unwrap().0;
        let hello = get(&mut s).unwrap();
        let hello = In::read(&hello).unwrap().msg(2).unwrap().msg(2).unwrap();
        assert_eq!(hello.num(5), Some(5));
        let first = get(&mut s).unwrap();
        let promise = In::read(&first).unwrap().msg(2).unwrap().msg(3).unwrap().bytes(2).unwrap().to_vec();
        let pair = Pair::to_agree().unwrap();
        // With the leading zero Java writes.
        let n = |b: &[u8]| [&[0][..], b].concat();
        let key = Out::default().num(1, 1).msg(2, Out::default().bytes(1, &n(&pair.x)).bytes(2, &n(&pair.y)));
        let second = Out::default().num(1, 3).msg(2, Out::default().num(1, 1).bytes(2, &[9; 32]).num(3, 100).msg(4, key)).0;
        put(&mut s, &second).unwrap();
        let third = get(&mut s).unwrap();
        assert_eq!(crypt::sha512(&third).unwrap()[..], promise);
        let point = In::read(&third).unwrap().msg(2).unwrap().msg(1).unwrap().msg(2).unwrap();
        let mut theirs = [0; 64];
        for (f, to) in [1, 2].into_iter().zip(theirs.chunks_mut(32)) {
            let b = point.bytes(f).unwrap();
            let b = &b[b.len().saturating_sub(32)..];
            to[32 - b.len()..].copy_from_slice(b);
        }
        let (auth, next) = secrets(&pair.agree(&theirs).unwrap(), &first, &second).unwrap();
        let (mut out, mut into) = (Lock::new(&next, "server").unwrap(), Lock::new(&next, "client").unwrap());
        assert!(wire::is_agreed(&get(&mut s).unwrap()));
        put(&mut s, &wire::agreed()).unwrap();
        let mut had = 0;
        let mut say = |s: &mut TcpStream, b: &[u8], got: Option<u64>| {
            if let Some(id) = got {
                let ack = Out::default().num(1, 3).msg(2, Out::default().num(1, id));
                return put(s, &out.seal(&Out::default().num(1, 1).msg(2, Out::default().num(1, 3).msg(4, ack)).0).unwrap()).unwrap();
            }
            for m in [wire::piece(1, Part::Bytes, "", b.len() as u64, 0, Some(b)), wire::piece(1, Part::Bytes, "", b.len() as u64, b.len() as u64, None)] {
                put(s, &out.seal(&m).unwrap()).unwrap();
            }
        };
        let mut got: Vec<Got> = vec![];
        while let Ok(b) = get(&mut s) {
            let m = into.open(&b).expect("locked as agreed");
            let f = In::read(&m).unwrap().msg(2).unwrap();
            let p = f.msg(4).expect("nobody leaves before the phone");
            let (head, chunk) = (p.msg(2).unwrap(), p.msg(3).unwrap());
            let id = head.num(1).unwrap();
            if !got.iter().any(|g| g.0 == id) {
                got.push((id, head.num(2).unwrap(), vec![]));
            }
            let all = &mut got.iter_mut().find(|g| g.0 == id).unwrap().2;
            assert_eq!(chunk.num(2), Some(all.len() as u64));
            all.extend(chunk.bytes(3).unwrap());
            if chunk.num(1) == Some(1) {
                say(&mut s, &[], Some(id));
                assert_eq!(head.num(3), Some(all.len() as u64));
                let kind = In::read(all).and_then(|m| m.msg(2)?.num(1)).unwrap_or(0);
                match (kind, head.num(2)) {
                    (3, Some(1)) => say(&mut s, &wire::who(&[0; 78], None), None),
                    (4, Some(1)) => say(&mut s, &wire::unable(), None),
                    (1, Some(1)) if got.iter().filter(|g| g.1 == 1).count() == 3 => {
                        let a = Out::default().num(1, 1).msg(2, Out::default().num(1, 2).msg(3, Out::default().num(1, answer)));
                        say(&mut s, &a.0, None);
                        if answer != 1 {
                            break;
                        }
                    }
                    _ if got.len() > 3 => had += 1,
                    _ => {}
                }
                if had == things {
                    s.set_read_timeout(Some(Duration::from_millis(400))).unwrap();
                    let left = get(&mut s).map(|_| ()).map_err(|e| e.kind());
                    assert!(matches!(left, Err(std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut)), "{left:?}");
                    break;
                }
            }
        }
        (wire::pin(&auth), got)
    }
    fn try_it(what: Load, answer: u64) -> (Vec<Event>, String, Vec<Got>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        let things = if let Load::Files(f) = &what { f.len() } else { 1 };
        let p = std::thread::spawn(move || phone(l, answer, things));
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let code = Some(Arc::new(Code::new().unwrap()));
        let _s = send(at, what, code, Arc::new(move |e| drop(tx.lock().unwrap().send(e))));
        let mut all = vec![];
        while let Ok(e) = rx.recv_timeout(Duration::from_secs(20)) {
            let end = matches!(e, Event::Done | Event::Failed(_));
            all.push(e);
            if end {
                break;
            }
        }
        let (pin, got) = p.join().unwrap();
        (all, pin, got)
    }
    #[test]
    fn files_arrive_whole() {
        let dir = std::env::temp_dir().join(format!("smooth-phone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Longer than two pieces, and nothing at all.
        let long: Vec<u8> = (0..PIECE * 2 + 777).map(|i| (i * 7 % 251) as u8).collect();
        let path = |n: &str| dir.join(n).to_string_lossy().into_owned();
        std::fs::write(path("zdjęcie.jpg"), &long).unwrap();
        std::fs::write(path("empty.txt"), "").unwrap();
        let (events, pin, got) = try_it(Load::Files(vec![path("zdjęcie.jpg"), path("empty.txt")]), 1);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(events.first(), Some(&Event::Asking(pin)));
        assert_eq!(events[events.len() - 2..], [Event::Sent(long.len() as u64, long.len() as u64), Event::Done]);
        let files: Vec<_> = got.iter().filter(|g| g.1 == 2).collect();
        assert_eq!(files.len(), 2);
        assert!(files[0].2 == long && files[1].2.is_empty());
    }
    #[test]
    fn words_arrive() {
        let (events, _, got) = try_it(Load::Text("Zażółć gęślą jaźń".into()), 1);
        assert_eq!(events.last(), Some(&Event::Done));
        assert_eq!(got.last().unwrap().2, "Zażółć gęślą jaźń".as_bytes());
    }
    #[test]
    fn a_phone_may_say_no() {
        let (events, _, got) = try_it(Load::Text("x".into()), 2);
        assert_eq!(events.last(), Some(&Event::Failed(Why::Refused)));
        assert_eq!(got.len(), 3);
    }
    #[test]
    fn nobody_there() {
        let at = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let stop = AtomicBool::new(false);
        let r = carry(at, Load::Text("x".into()), None, &stop, &(Arc::new(|_| {}) as Post<Event>));
        assert_eq!(r, Err(Why::Unreachable));
    }
    #[test]
    fn a_code_is_known_again() {
        let c = Code::new().unwrap();
        assert_eq!(c.invited(&c.token), Some(String::new()));
        assert_eq!(c.invited(&[0; 16]), None);
        assert_eq!(c.link.len(), 84);
    }
}
