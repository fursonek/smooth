//! A picture, an animated GIF or a video without its sound, as pictures one after the other.
//!
//! It is made for narrow places: of each picture only the part that can be seen is handed over.
use crate::image::{copy_out, load, wic, Pixels};
use crate::Post;
use std::cell::RefCell;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::Graphics::Dxgi::IDXGIDevice3;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::LibraryLoader::*;

/// The longest side of what moves. Anything larger costs more than a bar is worth.
pub const MOST: u32 = 1920;
/// Nor more often than this, in the units of a video.
const OFTEN: i64 = 310_000;
/// One picture of a video if it does not say how long.
const USUAL: Duration = Duration::from_millis(33);
/// How long after something went wrong on the way it is tried again.
const ANEW: Duration = Duration::from_secs(1);
/// How long a still picture is held after another part of it was wanted.
const HELD: Duration = Duration::from_secs(3);
/// By then most videos show something.
const LIGHT: Duration = Duration::from_secs(1);
/// What is short enough is kept, in bytes, and nothing has to be decoded from the second time on.
const KEPT: usize = 64 << 20;

/// The places it is for: the narrowest and the widest as width by height, and which part is wanted where not all of it
/// fits, from 0 (left, top) to 1. `zoom`: so many times as large as it has to be to cover them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub narrow: f32,
    pub wide: f32,
    pub at: (f32, f32),
    pub zoom: f32,
    /// The width of the widest and the height of the highest of them, in pixels. Nothing is handed over much larger than
    /// it is shown.
    pub room: (f32, f32),
}
impl Cut {
    /// All of it, whatever its shape.
    const ALL: Cut = Cut { narrow: 0.0, wide: f32::MAX, at: (0.0, 0.0), zoom: 1.0, room: (640.0, 400.0) };
    /// What can be seen in any of those places of a picture of that shape, in parts of it: x, y, width and height.
    pub fn seen(self, shape: f32) -> (f32, f32, f32, f32) {
        let one = |a: f32| if a >= shape { (1.0, shape / a) } else { (a / shape, 1.0) };
        let (a, b, zoom) = (one(self.narrow.max(0.001)), one(self.wide.max(0.001)), self.zoom.max(1.0));
        let (w, h) = (a.0.max(b.0) / zoom, a.1.max(b.1) / zoom);
        (self.at.0.clamp(0.0, 1.0) * (1.0 - w), self.at.1.clamp(0.0, 1.0) * (1.0 - h), w, h)
    }
    /// The same for one of `w`×`h`, in whole pixels.
    fn of(self, w: u32, h: u32) -> (u32, u32, u32, u32) {
        let (_, _, sw, sh) = self.seen(w as f32 / h as f32);
        let size = |part: f32, all: u32| ((part * all as f32 - 0.01).ceil() as u32).clamp(1, all);
        let (cw, ch) = (size(sw, w), size(sh, h));
        let at = |at: f32, left: u32| (left as f32 * at.clamp(0.0, 1.0)).round() as u32;
        (at(self.at.0, w - cw), at(self.at.1, h - ch), cw, ch)
    }
    /// How large a part of `cw`×`ch` of one of `w`×`h` has to be for what is shown.
    fn sharp(self, (w, h): (u32, u32), (cw, ch): (u32, u32)) -> (u32, u32) {
        let k = self.zoom.max(1.0) * (self.room.0 / w as f32).max(self.room.1 / h as f32);
        // A little less is not worth the blur of it.
        if k > 0.9 {
            return (cw, ch);
        }
        let size = |v: u32| ((v as f32 * k).ceil() as u32).clamp(1, v);
        (size(cw), size(ch))
    }
}

/// All of a picture, small, and how large it really is.
pub struct Whole {
    pub small: Pixels,
    pub size: (u32, u32),
}

#[derive(Debug)]
pub enum Fault {
    TooLarge,
    Other(Error),
}
impl From<Error> for Fault {
    fn from(e: Error) -> Fault {
        Fault::Other(e)
    }
}
type Played<T> = std::result::Result<T, Fault>;

struct State {
    cut: Cut,
    rests: bool,
    over: bool,
    /// Not fetched yet. An error is the last thing that comes.
    next: Option<Played<Pixels>>,
    whole: Option<Whole>,
}
struct Shared {
    state: Mutex<State>,
    woken: Condvar,
}
/// Plays from the beginning again and again until it is dropped.
pub struct Reel(Arc<Shared>);

impl Reel {
    /// `post` says that there is something to `take`. The first picture comes even if it `rests`.
    pub fn play(path: &str, cut: Cut, rests: bool, post: Post<()>) -> Reel {
        let shared = Arc::new(Shared { state: Mutex::new(State { cut, rests, over: false, next: None, whole: None }), woken: Condvar::new() });
        let (path, s) = (path.to_string(), shared.clone());
        crate::util::thread("reel", move || {
            let mut went = false;
            while let Err(e) = run(&path, &s, &post, &mut went) {
                // It played, so the file is fine. A graphics card that starts anew takes everything along, for a moment.
                if !std::mem::take(&mut went) {
                    return s.hand(Err(e), &post);
                }
                if s.pause(ANEW) {
                    return;
                }
            }
        });
        Reel(shared)
    }
    fn change(&self, f: impl FnOnce(&mut State) -> bool) {
        if f(&mut self.0.state.lock().unwrap()) {
            self.0.woken.notify_all();
        }
    }
    pub fn aim(&self, cut: Cut) {
        self.change(|s| std::mem::replace(&mut s.cut, cut) != cut);
    }
    /// Stay with the picture that is there, which costs nothing.
    pub fn rest(&self, on: bool) {
        self.change(|s| std::mem::replace(&mut s.rests, on) != on);
    }
    pub fn take(&self) -> Option<Played<Pixels>> {
        self.0.state.lock().unwrap().next.take()
    }
    /// Comes with the first picture, and once more after a while: many a video begins in the dark.
    pub fn whole(&self) -> Option<Whole> {
        self.0.state.lock().unwrap().whole.take()
    }
}
impl Drop for Reel {
    fn drop(&mut self) {
        self.change(|s| {
            s.over = true;
            true
        });
    }
}

/// Whether it can be played. Takes a moment.
pub fn check(path: &str) -> Played<()> {
    Player::new(path, Cut { narrow: 30.0, wide: 30.0, at: (0.5, 0.5), zoom: 1.0, room: (1000.0, 50.0) }).map(|_| ())
}

impl Shared {
    fn hand(&self, p: Played<Pixels>, post: &Post<()>) {
        // Whoever is slow gets the latest, and is told once.
        if self.state.lock().unwrap().next.replace(p).is_none() {
            post(());
        }
    }
    /// Do nothing for that long. `true`: it is over.
    fn pause(&self, time: Duration) -> bool {
        self.woken.wait_timeout_while(self.state.lock().unwrap(), time, |s| !s.over).unwrap().0.over
    }
    /// Wait until `due`, or for as long as it rests. Returns early with something else to cut. `None`: it is over.
    fn wait(&self, due: Option<Instant>, was: Cut) -> Option<Cut> {
        let mut s = self.state.lock().unwrap();
        loop {
            if s.over {
                return None;
            }
            if s.cut != was {
                return Some(s.cut);
            }
            let left = due.map(|d| d.saturating_duration_since(Instant::now()));
            s = match left {
                Some(t) if t.is_zero() => return Some(was),
                None => self.woken.wait(s).unwrap(),
                // A sleep is exact to the millisecond, this is not.
                Some(t) if t > Duration::from_millis(60) => self.woken.wait_timeout(s, t - Duration::from_millis(30)).unwrap().0,
                Some(t) => {
                    drop(s);
                    std::thread::sleep(t);
                    self.state.lock().unwrap()
                }
            };
        }
    }
    fn rests(&self) -> bool {
        self.state.lock().unwrap().rests
    }
}

/// `went`: it got further than the first picture.
fn run(path: &str, s: &Shared, post: &Post<()>, went: &mut bool) -> Played<()> {
    let cut = s.state.lock().unwrap().cut;
    let mut p = Player::new(path, cut)?;
    s.state.lock().unwrap().whole = p.whole()?;
    s.hand(Ok(p.show()), post);
    let (mut due, mut dark) = (Instant::now(), Some(Duration::ZERO));
    loop {
        // Nothing to do until somebody wants something else.
        if !p.moves() || s.rests() {
            let mut now = s.state.lock().unwrap();
            while !now.over && now.cut == p.cut && (now.rests || !p.moves()) {
                // While somebody tries one part after the other it is not read each time.
                if p.holds() {
                    let (n, late) = s.woken.wait_timeout(now, HELD).unwrap();
                    now = n;
                    if late.timed_out() {
                        p.let_go();
                    }
                } else {
                    now = s.woken.wait(now).unwrap();
                }
            }
            if now.over {
                return Ok(());
            }
            let cut = now.cut;
            drop(now);
            if cut != p.cut {
                p.aim(cut)?;
                s.hand(Ok(p.show()), post);
            }
            continue;
        }
        let gap = p.step()?;
        due = (due + gap).max(Instant::now());
        *went = true;
        dark = dark.map(|d| d + gap);
        if dark.is_some_and(|d| d >= LIGHT) {
            dark = None;
            if let Some(w) = p.whole()? {
                s.state.lock().unwrap().whole = Some(w);
            }
        }
        match s.wait(Some(due), p.cut) {
            Some(c) if c != p.cut => p.aim(c)?,
            Some(_) => {}
            None => return Ok(()),
        }
        s.hand(Ok(p.show()), post);
    }
}

/// The part of a picture that is wanted, the way it came.
enum Slice {
    Plain(Pixels),
    /// See `coloured`.
    Video(Vec<u8>, (u32, u32), Colours),
}
impl Slice {
    fn bytes(&self) -> usize {
        match self {
            Slice::Plain(p) => p.bgra.len(),
            Slice::Video(v, ..) => v.len(),
        }
    }
    fn pixels(&self) -> Pixels {
        match self {
            Slice::Plain(p) => p.clone(),
            Slice::Video(v, size, c) => coloured(v, *size, *c),
        }
    }
}

struct Player {
    path: String,
    /// Closed once all of it is kept.
    source: Option<Source>,
    cut: Cut,
    /// The pictures so far, each with how long after the one before it comes.
    kept: Vec<(Duration, Slice)>,
    bytes: usize,
    keeps: Keeps,
    /// The one that is there, if it is not among those: then it is `kept[at]`.
    now: Option<Slice>,
    at: usize,
}
#[derive(PartialEq)]
enum Keeps {
    /// From its next beginning on.
    Later,
    Now,
    All,
    /// There are too many.
    Never,
}
impl Player {
    fn new(path: &str, cut: Cut) -> Played<Player> {
        let mut p = Player { path: path.into(), source: None, cut, kept: vec![], bytes: 0, keeps: Keeps::Later, now: None, at: 0 };
        p.open()?;
        Ok(p)
    }
    fn open(&mut self) -> Played<()> {
        self.source = Some(Source::open(&self.path)?);
        self.step().map(|_| ())
    }
    fn moves(&self) -> bool {
        match &self.source {
            Some(s) => s.moves(),
            None => self.kept.len() > 1,
        }
    }
    /// Go on to the next picture. Returns how long after the one before it comes.
    fn step(&mut self) -> Played<Duration> {
        let Some(source) = &mut self.source else {
            self.at = (self.at + 1) % self.kept.len();
            return Ok(self.kept[self.at].0);
        };
        let (gap, anew) = source.next()?;
        if anew && self.keeps == Keeps::Now {
            (self.source, self.keeps, self.at) = (None, Keeps::All, 0);
            self.kept[0].0 = gap;
            self.kept.shrink_to_fit();
            return Ok(gap);
        }
        let slice = source.slice(self.cut)?;
        if anew && self.keeps == Keeps::Later {
            self.keeps = Keeps::Now;
        }
        if self.keeps == Keeps::Now {
            self.bytes += slice.bytes();
            if self.bytes <= KEPT {
                self.at = self.kept.len();
                self.kept.push((gap, slice));
                self.now = None;
                return Ok(gap);
            }
            self.keeps = Keeps::Never;
            self.kept = vec![];
        }
        self.now = Some(slice);
        Ok(gap)
    }
    /// Another part of it is wanted from now on.
    fn aim(&mut self, cut: Cut) -> Played<()> {
        self.cut = cut;
        (self.kept, self.bytes, self.keeps, self.at) = (vec![], 0, Keeps::Later, 0);
        match &self.source {
            Some(s) => self.now = Some(s.slice(cut)?),
            None => self.open()?,
        }
        Ok(())
    }
    /// `None` once the file is closed.
    fn whole(&self) -> Played<Option<Whole>> {
        let Some(source) = &self.source else { return Ok(None) };
        let all = source.slice(Cut::ALL)?.pixels();
        let k = (640.0 / all.w as f32).min(400.0 / all.h as f32).min(1.0);
        let small = all.shrink((all.w as f32 * k).round() as u32, (all.h as f32 * k).round() as u32);
        Ok(Some(Whole { small, size: source.size()? }))
    }
    fn holds(&self) -> bool {
        matches!(&self.source, Some(Source::Still(_, p)) if p.borrow().is_some())
    }
    fn let_go(&self) {
        if let Some(Source::Still(_, p)) = &self.source {
            p.take();
        }
    }
    fn show(&self) -> Pixels {
        self.now.as_ref().unwrap_or_else(|| &self.kept[self.at].1).pixels()
    }
}

enum Source {
    /// Read again when another part of it is wanted, which is seldom. Then it is held for a moment.
    Still(String, RefCell<Option<Pixels>>),
    Gif(Box<Gif>),
    Video(Video),
}
impl Source {
    fn open(path: &str) -> Played<Source> {
        // An address would be opened too.
        if !std::path::Path::new(path).is_file() {
            return Err(Error::from(ERROR_FILE_NOT_FOUND).into());
        }
        unsafe {
            let f = wic()?;
            match f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand) {
                Ok(d) if d.GetContainerFormat()? == GUID_ContainerFormatGif && d.GetFrameCount()? > 1 => Ok(Source::Gif(Box::new(Gif::new(f, d)?))),
                Ok(_) => Ok(Source::Still(path.into(), RefCell::default())),
                Err(_) => Ok(Source::Video(Video::open(path)?)),
            }
        }
    }
    fn moves(&self) -> bool {
        !matches!(self, Source::Still(..))
    }
    /// Go on to the next picture. Returns how long after the one before it comes, and whether it is the first of all.
    fn next(&mut self) -> Played<(Duration, bool)> {
        match self {
            Source::Still(..) => Ok((Duration::ZERO, true)),
            Source::Gif(g) => g.next(),
            Source::Video(v) => v.next(),
        }
    }
    fn size(&self) -> Played<(u32, u32)> {
        Ok(match self {
            Source::Still(path, _) => crate::image::size(path)?,
            Source::Gif(g) => (g.canvas.w, g.canvas.h),
            Source::Video(v) => v.size,
        })
    }
    fn slice(&self, cut: Cut) -> Played<Slice> {
        match self {
            Source::Still(path, held) => {
                let p = held.take().map_or_else(|| load(path, 2560), Ok)?;
                let part = piece(&p, cut);
                held.replace(Some(p));
                Ok(Slice::Plain(part))
            }
            Source::Gif(g) => Ok(Slice::Plain(piece(&g.canvas, cut))),
            Source::Video(v) => v.slice(cut),
        }
    }
}
fn piece(p: &Pixels, cut: Cut) -> Pixels {
    let (x, y, w, h) = cut.of(p.w, p.h);
    let row = |n: u32| &p.bgra[((n * p.w + x) * 4) as usize..][..w as usize * 4];
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    (y..y + h).for_each(|n| bgra.extend_from_slice(row(n)));
    let to = cut.sharp((p.w, p.h), (w, h));
    if to == (w, h) {
        return Pixels { w, h, bgra };
    }
    Pixels { w: to.0, h: to.1, bgra: smaller::<4>(&bgra, (w, h), to) }
}

/// What becomes of a picture of a GIF before the next one is drawn.
enum Undo {
    Nothing,
    Clear(u32, u32, u32, u32),
    Back(Vec<u8>),
}
struct Gif {
    factory: IWICImagingFactory,
    decoder: IWICBitmapDecoder,
    /// How many there are, and which comes next.
    count: u32,
    at: u32,
    canvas: Pixels,
    undo: Undo,
    lasts: Duration,
}
fn number(q: &IWICMetadataQueryReader, name: PCWSTR) -> Option<u32> {
    let mut v = PROPVARIANT::default();
    unsafe { q.GetMetadataByName(name, &mut v) }.ok()?;
    u32::try_from(&v).ok()
}
impl Gif {
    fn new(factory: IWICImagingFactory, decoder: IWICBitmapDecoder) -> Played<Gif> {
        unsafe {
            let q = decoder.GetMetadataQueryReader()?;
            let (mut w, mut h) = (number(&q, w!("/logscrdesc/Width")).unwrap_or(0), number(&q, w!("/logscrdesc/Height")).unwrap_or(0));
            if w == 0 || h == 0 {
                decoder.GetFrame(0)?.GetSize(&mut w, &mut h)?;
            }
            if w.max(h) > MOST {
                return Err(Fault::TooLarge);
            }
            if w == 0 || h == 0 {
                return Err(Error::from(E_FAIL).into());
            }
            let count = decoder.GetFrameCount()?;
            Ok(Gif { factory, decoder, count, at: 0, canvas: Pixels { w, h, bgra: vec![0; (w * h * 4) as usize] }, undo: Undo::Nothing, lasts: Duration::ZERO })
        }
    }
    fn next(&mut self) -> Played<(Duration, bool)> {
        let (cw, ch) = (self.canvas.w, self.canvas.h);
        if self.at == self.count {
            self.at = 0;
            self.canvas.bgra.fill(0);
            self.undo = Undo::Nothing;
        }
        match std::mem::replace(&mut self.undo, Undo::Nothing) {
            Undo::Nothing => {}
            Undo::Back(b) => self.canvas.bgra = b,
            Undo::Clear(x, y, w, h) => (y..y + h).for_each(|n| self.canvas.bgra[((n * cw + x) * 4) as usize..][..w as usize * 4].fill(0)),
        }
        let anew = self.at == 0;
        let (frame, p) = unsafe {
            let f = self.decoder.GetFrame(self.at)?;
            let (mut w, mut h) = (0, 0);
            f.GetSize(&mut w, &mut h)?;
            // The file says how large each of them is, too.
            if w.max(h) > MOST {
                return Err(Fault::TooLarge);
            }
            let p = copy_out(&self.factory, &f.cast()?, 0)?;
            (f, p)
        };
        self.at += 1;
        let q = unsafe { frame.GetMetadataQueryReader() }.ok();
        let of = |name| q.as_ref().and_then(|q| number(q, name)).unwrap_or(0);
        let (x, y) = (of(w!("/imgdesc/Left")).min(cw), of(w!("/imgdesc/Top")).min(ch));
        let (w, h) = (p.w.min(cw - x), p.h.min(ch - y));
        self.undo = match of(w!("/grctlext/Disposal")) {
            2 => Undo::Clear(x, y, w, h),
            3 => Undo::Back(self.canvas.bgra.clone()),
            _ => Undo::Nothing,
        };
        for n in 0..h {
            let from = p.bgra[(n * p.w * 4) as usize..][..w as usize * 4].as_chunks::<4>().0;
            let to = self.canvas.bgra[(((y + n) * cw + x) * 4) as usize..][..w as usize * 4].as_chunks_mut::<4>().0;
            to.iter_mut().zip(from).filter(|(_, q)| q[3] > 0).for_each(|(t, q)| *t = *q);
        }
        // Like the browsers do: one that is in too great a hurry has not thought about it.
        let lasts = match of(w!("/grctlext/Delay")) {
            0 | 1 => 100,
            n => n as u64 * 10,
        };
        Ok((std::mem::replace(&mut self.lasts, Duration::from_millis(lasts)), anew))
    }
}

const TRACK: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

struct Video {
    reader: IMFSourceReader,
    /// What can be seen of a picture, and what it is stored as: whole blocks, often a little more.
    size: (u32, u32),
    stored: (u32, u32),
    colours: Colours,
    card: Option<ID3D11Device>,
    sample: Option<IMFSample>,
    /// When the one that is there is due, in a video from its beginning.
    at: Option<i64>,
}
/// How the brightness and the two colours of a pixel become red, green and blue, in 1/65536.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Colours {
    black: i32,
    light: i32,
    red: i32,
    green: (i32, i32),
    blue: i32,
}
impl Colours {
    /// `new`: the way of HD video and not that of the television before it. `full`: black is 0 and not 16.
    fn new(new: bool, full: bool) -> Colours {
        let (r, b) = if new { (0.2126, 0.0722) } else { (0.299, 0.114) };
        let (light, colour) = if full { (1.0, 1.0) } else { (255.0 / 219.0, 255.0 / 224.0) };
        let n = |v: f64| (v * 65536.0).round() as i32;
        let (cr, cb) = (2.0 * (1.0 - r) * colour, 2.0 * (1.0 - b) * colour);
        Colours { black: if full { 0 } else { 16 }, light: n(light), red: n(cr), green: (n(cb * b / (1.0 - r - b)), n(cr * r / (1.0 - r - b))), blue: n(cb) }
    }
    /// What the two colours add to blue, green and red.
    fn tone(self, u: u8, v: u8) -> [i32; 3] {
        let (u, v) = (u as i32 - 128, v as i32 - 128);
        [u * self.blue, -u * self.green.0 - v * self.green.1, v * self.red]
    }
    fn put(self, y: u8, add: [i32; 3], to: &mut [u8]) {
        let y = (y as i32 - self.black) * self.light + 32768;
        to.iter_mut().zip(add).for_each(|(to, add)| *to = ((y + add) >> 16).clamp(0, 255) as u8);
    }
}
impl Video {
    fn open(path: &str) -> Played<Video> {
        // A graphics card has a part for this that costs next to nothing. Not every one knows every kind of video.
        Self::with(path, true).or_else(|e| if matches!(e, Fault::TooLarge) { Err(e) } else { Self::with(path, false) })
    }
    fn with(path: &str, card: bool) -> Played<Video> {
        type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
        type Attributes = unsafe extern "system" fn(*mut Option<IMFAttributes>, u32) -> HRESULT;
        type Kind = unsafe extern "system" fn(*mut Option<IMFMediaType>) -> HRESULT;
        type Manager = unsafe extern "system" fn(*mut u32, *mut Option<IMFDXGIDeviceManager>) -> HRESULT;
        type Reader = unsafe extern "system" fn(PCWSTR, *mut core::ffi::c_void, *mut Option<IMFSourceReader>) -> HRESULT;
        unsafe {
            // Not a part of every Windows, and Smooth has to start without it.
            let find = |lib: PCWSTR, name: PCSTR| GetProcAddress(LoadLibraryExW(lib, None, LOAD_LIBRARY_SEARCH_SYSTEM32)?, name).ok_or_else(Error::from_thread);
            let plat = w!("mfplat.dll");
            let startup: Startup = std::mem::transmute(find(plat, s!("MFStartup"))?);
            let attributes: Attributes = std::mem::transmute(find(plat, s!("MFCreateAttributes"))?);
            let kind: Kind = std::mem::transmute(find(plat, s!("MFCreateMediaType"))?);
            let open: Reader = std::mem::transmute(find(w!("mfreadwrite.dll"), s!("MFCreateSourceReaderFromURL"))?);
            static READY: std::sync::Once = std::sync::Once::new();
            READY.call_once(|| {
                let _ = startup(MF_VERSION, MFSTARTUP_LITE);
            });
            let none = || Error::from(E_FAIL);
            let (mut with, mut reader) = (None, None);
            attributes(&mut with, 2).ok()?;
            let with = with.ok_or_else(none)?;
            with.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            let mut used = None;
            if card {
                let manager: Manager = std::mem::transmute(find(plat, s!("MFCreateDXGIDeviceManager"))?);
                let (mut token, mut made, mut device) = (0, None, None);
                manager(&mut token, &mut made).ok()?;
                let flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
                D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut device), None, None)?;
                let (made, device) = (made.ok_or_else(none)?, device.ok_or_else(none)?);
                // Windows works with it on threads of its own.
                let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
                made.ResetDevice(&device, token)?;
                with.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &made)?;
                used = Some(device);
            }
            open(PCWSTR(HSTRING::from(path).as_ptr()), with.as_raw(), &mut reader).ok()?;
            let reader = reader.ok_or_else(none)?;
            // No sound.
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(TRACK, true)?;
            let pair = |t: &IMFMediaType| t.GetUINT64(&MF_MT_FRAME_SIZE).map(|v| ((v >> 32) as u32, v as u32));
            let (w, h) = pair(&reader.GetNativeMediaType(TRACK, 0)?)?;
            if w.max(h) > MOST {
                return Err(Fault::TooLarge);
            }
            let mut want = None;
            kind(&mut want).ok()?;
            let want = want.ok_or_else(none)?;
            want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            // As the decoders have it. To have all of every picture turned into colours costs ten times as much as the part
            // that can be seen.
            want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            reader.SetCurrentMediaType(TRACK, None, &want)?;
            let mut v = Video { reader, size: (w, h), stored: (w, h), colours: Colours::new(true, false), card: used, sample: None, at: None };
            v.kind()?;
            Ok(v)
        }
    }
    /// How its pictures are stored can change along the way, and often does with the first one.
    fn kind(&mut self) -> Played<()> {
        unsafe {
            let t = self.reader.GetCurrentMediaType(TRACK)?;
            let v = t.GetUINT64(&MF_MT_FRAME_SIZE)?;
            self.stored = ((v >> 32) as u32, v as u32);
            let new = t.GetUINT32(&MF_MT_YUV_MATRIX).map_or(self.stored.1 >= 720, |v| v != MFVideoTransferMatrix_BT601.0 as u32);
            self.colours = Colours::new(new, t.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).is_ok_and(|v| v == MFNominalRange_0_255.0 as u32));
            Ok(())
        }
    }
    fn next(&mut self) -> Played<(Duration, bool)> {
        let none = || Fault::from(Error::from(E_FAIL));
        // One without any pictures would begin again forever.
        let (mut again, mut empty) = (false, 0);
        loop {
            let (mut flags, mut at, mut sample) = (0, 0, None);
            unsafe { self.reader.ReadSample(TRACK, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))? };
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(none());
            }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                self.kind()?;
            }
            if let Some(s) = sample {
                let gap = self.at.map(|was| at - was);
                // More of them than anybody can see: leave some out.
                if gap.is_some_and(|g| (0..OFTEN).contains(&g)) {
                    continue;
                }
                (self.sample, self.at) = (Some(s), Some(at));
                let lasts = gap.map_or(USUAL, |g| Duration::from_nanos(g.max(0) as u64 * 100));
                return Ok((lasts.min(Duration::from_secs(10)), gap.is_none()));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                if std::mem::replace(&mut again, true) {
                    return Err(none());
                }
                unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(0i64))? };
                self.at = None;
            }
            empty += 1;
            if empty > 10_000 {
                return Err(none());
            }
        }
    }
    fn slice(&self, cut: Cut) -> Played<Slice> {
        let wrong = || Fault::from(Error::from(E_FAIL));
        let (sw, sh) = self.stored;
        let (w, h) = (self.size.0.min(sw) & !1, self.size.1.min(sh) & !1);
        if w == 0 || h == 0 {
            return Err(wrong());
        }
        // Four pixels share a colour and stay together.
        let (x, y, cw, ch) = cut.of(w, h);
        let (x, y) = (x & !1, y & !1);
        let part = (x, y, ((cw + 1) & !1).min(w - x), ((ch + 1) & !1).min(h - y));
        let to = cut.sharp((w, h), (part.2, part.3));
        let to = ((to.0 + 1) & !1, (to.1 + 1) & !1);
        let out = |v: Vec<u8>| {
            if to == (part.2, part.3) {
                return Ok(Slice::Video(v, to, self.colours));
            }
            let (light, tone) = v.split_at((part.2 * part.3) as usize);
            let mut small = smaller::<1>(light, (part.2, part.3), to);
            small.extend(smaller::<2>(tone, (part.2 / 2, part.3 / 2), (to.0 / 2, to.1 / 2)));
            Ok(Slice::Video(small, to, self.colours))
        };
        unsafe {
            let b = self.sample.as_ref().ok_or_else(wrong)?.ConvertToContiguousBuffer()?;
            if let (Some(d), Ok(b)) = (&self.card, b.cast::<IMFDXGIBuffer>()) {
                return out(fetched(d, &b, part)?);
            }
            let mut first = std::ptr::null_mut();
            let take = |first: *const u8, pitch: u32| {
                let all = std::slice::from_raw_parts(first, pitch as usize * (sh + sh / 2) as usize);
                taken(all, pitch as usize, sh as usize, part)
            };
            let mut v = None;
            if let Ok(b) = b.cast::<IMF2DBuffer>() {
                let mut pitch = 0;
                b.Lock2D(&mut first, &mut pitch)?;
                if !first.is_null() && pitch >= sw as i32 {
                    v = Some(take(first, pitch as u32));
                }
                b.Unlock2D()?;
            } else {
                let mut len = 0;
                b.Lock(&mut first, None, Some(&mut len))?;
                if !first.is_null() && len as u64 >= sw as u64 * (sh as u64 + sh as u64 / 2) {
                    v = Some(take(first, sw));
                }
                b.Unlock()?;
            }
            out(v.ok_or_else(wrong)?)
        }
    }
}
impl Drop for Video {
    fn drop(&mut self) {
        // The driver would keep a good hundred megabytes for the next time, and there is none.
        self.sample = None;
        if let Some(d) = self.card.take() {
            unsafe {
                let _ = self.reader.Flush(TRACK);
                if let Ok(c) = d.GetImmediateContext() {
                    c.ClearState();
                    c.Flush();
                }
                if let Ok(d) = d.cast::<IDXGIDevice3>() {
                    d.Trim();
                }
            }
        }
    }
}
/// A part of a picture on the graphics card. Nothing else of it has to come over.
fn fetched(d: &ID3D11Device, b: &IMFDXGIBuffer, (x, y, w, h): (u32, u32, u32, u32)) -> Result<Vec<u8>> {
    unsafe {
        let mut all: Option<ID3D11Texture2D> = None;
        b.GetResource(&ID3D11Texture2D::IID, &mut all as *mut _ as _)?;
        let all = all.ok_or(Error::from(E_FAIL))?;
        let mut kind = D3D11_TEXTURE2D_DESC::default();
        all.GetDesc(&mut kind);
        let small = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: kind.Format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut mine = None;
        d.CreateTexture2D(&small, None, Some(&mut mine))?;
        let mine = mine.ok_or(Error::from(E_FAIL))?;
        let c = d.GetImmediateContext()?;
        let part = D3D11_BOX { left: x, top: y, front: 0, right: x + w, bottom: y + h, back: 1 };
        c.CopySubresourceRegion(&mine, 0, 0, 0, 0, &all, b.GetSubresourceIndex()?, Some(&part));
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        c.Map(&mine, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let bytes = std::slice::from_raw_parts(m.pData as *const u8, m.RowPitch as usize * (h + h / 2) as usize);
        let v = taken(bytes, m.RowPitch as usize, h as usize, (0, 0, w, h));
        c.Unmap(&mine, 0);
        Ok(v)
    }
}
/// A part of a picture that is stored as the brightness of each pixel, and below all those `lines` two colours for every
/// four pixels. It is stored in the same way, without gaps.
fn taken(all: &[u8], pitch: usize, lines: usize, (x, y, w, h): (u32, u32, u32, u32)) -> Vec<u8> {
    let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
    let rows = (y..y + h).chain((lines + y / 2)..(lines + (y + h) / 2));
    let mut v = Vec::with_capacity(w * h * 3 / 2);
    rows.for_each(|n| v.extend_from_slice(&all[n * pitch + x..][..w]));
    v
}
fn coloured(v: &[u8], (w, h): (u32, u32), c: Colours) -> Pixels {
    let (light, tone) = v.split_at((w * h) as usize);
    let mut bgra = vec![255; (w * h * 4) as usize];
    for (n, (row, light)) in bgra.chunks_exact_mut(w as usize * 4).zip(light.chunks_exact(w as usize)).enumerate() {
        let tone = tone[n / 2 * w as usize..][..w as usize].as_chunks::<2>().0;
        for ((to, light), [u, v]) in row.as_chunks_mut::<8>().0.iter_mut().zip(light.as_chunks::<2>().0).zip(tone) {
            let add = c.tone(*u, *v);
            c.put(light[0], add, &mut to[..3]);
            c.put(light[1], add, &mut to[4..7]);
        }
    }
    Pixels { w, h, bgra }
}
/// Shrink a picture of `N` bytes a pixel by averaging.
fn smaller<const N: usize>(v: &[u8], (w, h): (u32, u32), (tw, th): (u32, u32)) -> Vec<u8> {
    let (w, h, tw, th) = (w as usize, h as usize, tw as usize, th as usize);
    let from = |n: usize, all: usize, to: usize| (n * all / to, ((n + 1) * all / to).max(n * all / to + 1));
    let across: Vec<_> = (0..tw).map(|n| from(n, w, tw)).collect();
    let mut out = Vec::with_capacity(tw * th * N);
    let mut sums = vec![0u32; w * N];
    for y in 0..th {
        let (y0, y1) = from(y, h, th);
        sums.fill(0);
        for row in v.chunks_exact(w * N).take(y1).skip(y0) {
            sums.iter_mut().zip(row).for_each(|(s, p)| *s += *p as u32);
        }
        for (x0, x1) in &across {
            let mut all = [0u32; N];
            sums.as_chunks::<N>().0[*x0..*x1].iter().for_each(|p| (0..N).for_each(|i| all[i] += p[i]));
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            out.extend(all.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    /// As large as it is.
    const ANY: (f32, f32) = (f32::MAX, f32::MAX);
    #[test]
    fn only_what_can_be_seen_is_cut_out() {
        let cut = |narrow, wide, at| Cut { narrow, wide, at: (at, at), zoom: 1.0, room: ANY };
        // A long bar sees a thin slice of a video, and which one is a matter of taste.
        assert_eq!(cut(30.0, 30.0, 0.0).of(1920, 1080), (0, 0, 1920, 64));
        assert_eq!(cut(30.0, 30.0, 1.0).of(1920, 1080), (0, 1016, 1920, 64));
        assert_eq!(cut(30.0, 30.0, 0.5).of(1920, 1080), (0, 508, 1920, 64));
        // Several islands: as much as the shortest needs.
        assert_eq!(cut(3.0, 12.0, 0.5).of(1920, 1080), (0, 220, 1920, 640));
        // An upright bar.
        assert_eq!(cut(0.05, 0.05, 0.5).of(1920, 1080), (933, 0, 54, 1080));
        // Some are flatter than the picture, some are not.
        assert_eq!(cut(0.5, 4.0, 0.5).of(100, 100), (0, 0, 100, 100));
        assert_eq!(cut(0.0, f32::MAX, 9.0).of(1, 1), (0, 0, 1, 1));
        assert_eq!(Cut::ALL.of(1920, 1080), (0, 0, 1920, 1080));
        // Twice as large: half as much each way, and now there is a choice both ways.
        let near = Cut { at: (1.0, 0.0), zoom: 2.0, ..cut(30.0, 30.0, 0.0) };
        assert_eq!(near.of(1920, 1080), (960, 0, 960, 32));
        assert_eq!(near.seen(1920.0 / 1080.0).0, 0.5);
    }
    #[test]
    fn a_part_of_a_part_is_what_one_would_have_seen() {
        // The compositor cuts once more for each island. Together it has to be the same place.
        let (w, h) = (1200u32, 900u32);
        for (at, zoom) in [(0.0, 1.0), (0.3, 1.0), (1.0, 1.0), (0.3, 2.5), (1.0, 2.5)] {
            let own = Cut { narrow: 10.0, wide: 10.0, at: (at, at), zoom, room: ANY }.of(w, h);
            let all = Cut { narrow: 4.0, wide: 20.0, at: (at, at), zoom, room: ANY }.of(w, h);
            let then = Cut { narrow: 10.0, wide: 10.0, at: (at, at), zoom: 1.0, room: ANY }.of(all.2, all.3);
            let apart = |a: u32, b: u32| a.abs_diff(b) <= 2;
            assert!(apart(own.0, all.0 + then.0) && apart(own.1, all.1 + then.1) && apart(own.2, then.2), "{at}: {own:?} {all:?} {then:?}");
        }
    }
    /// Two pictures of 4×2: the left half red for 50 ms, then a blue dot of 1×1 at 3, 1 for 200 ms.
    const GIF: &[u8] = &[
        b'G', b'I', b'F', b'8', b'9', b'a', 4, 0, 2, 0, 0x91, 0, 0, 255, 0, 0, 0, 0, 255, 0, 255, 0, 0, 0, 0, // colours: red, blue, green, clear
        0x21, 0xf9, 4, 1, 5, 0, 3, 0, 0x2c, 0, 0, 0, 0, 4, 0, 2, 0, 0, 2, 5, 0x04, 0xb8, 0x11, 0xe0, 0x56, 0, // 0 0 3 3 twice
        0x21, 0xf9, 4, 5, 20, 0, 3, 0, 0x2c, 3, 0, 1, 0, 1, 0, 1, 0, 0, 2, 2, 0x4c, 0x01, 0, 0x3b,
    ];
    fn on_its_own(f: impl FnOnce() + Send + 'static) {
        let (tell, told) = std::sync::mpsc::channel();
        crate::util::thread("test", move || {
            f();
            tell.send(()).unwrap();
        });
        told.recv().expect("it has failed, see above");
    }
    fn file(name: &str, bytes: &[u8]) -> String {
        let p = std::env::temp_dir().join(format!("smooth-reel-{}-{name}", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        p.to_string_lossy().into()
    }
    #[test]
    fn a_gif_is_put_together_and_begins_again() {
        let path = file("a.gif", GIF);
        let p = path.clone();
        on_its_own(move || {
            let mut s = Source::open(&p).unwrap();
            assert!(s.moves());
            let all = Cut { narrow: 2.0, wide: 2.0, at: (0.5, 0.5), zoom: 1.0, room: ANY };
            let (red, blue, clear) = ([0, 0, 255, 255], [255, 0, 0, 255], [0; 4]);
            let show = |s: &Source| s.slice(all).unwrap().pixels().bgra.as_chunks::<4>().0.to_vec();
            s.next().unwrap();
            assert_eq!(show(&s), [red, red, clear, clear, red, red, clear, clear]);
            assert_eq!(s.next().unwrap(), (Duration::from_millis(50), false));
            assert_eq!(show(&s), [red, red, clear, clear, red, red, clear, blue]);
            assert_eq!(s.next().unwrap(), (Duration::from_millis(200), true));
            assert_eq!(show(&s), [red, red, clear, clear, red, red, clear, clear]);
        });
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn what_is_short_is_read_only_once() {
        let path = file("d.gif", GIF);
        let p = path.clone();
        on_its_own(move || {
            let cut = Cut { narrow: 2.0, wide: 2.0, at: (0.5, 0.5), zoom: 1.0, room: ANY };
            let mut play = Player::new(&p, cut).unwrap();
            let first = play.show().bgra;
            play.step().unwrap();
            let second = play.show().bgra;
            assert!(play.source.is_some() && first != second);
            for _ in 0..3 {
                assert_eq!(play.step().unwrap(), Duration::from_millis(200));
                assert!(play.source.is_none() && play.moves() && play.show().bgra == first);
                assert_eq!(play.step().unwrap(), Duration::from_millis(50));
                assert!(play.show().bgra == second);
            }
            // Another part of it has to be read again.
            play.aim(Cut { narrow: 1.0, wide: 1.0, ..cut }).unwrap();
            assert!(play.source.is_some() && play.show().w == 2);
            play.step().unwrap();
            play.step().unwrap();
            assert!(play.source.is_none() && play.kept.len() == 2);
        });
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn colours_of_a_video() {
        for (new, full) in [(true, false), (false, false), (true, true)] {
            let c = Colours::new(new, full);
            let of = |y, u, v| coloured(&[y, y, y, y, u, v], (2, 2), c).bgra[..4].to_vec();
            let (black, white) = if full { (0, 255) } else { (16, 235) };
            assert_eq!((of(black, 128, 128), of(white, 128, 128)), (vec![0, 0, 0, 255], vec![255; 4]));
        }
        // Red, the way each of them writes it down.
        for (c, (y, u, v)) in [(Colours::new(true, false), (63, 102, 240)), (Colours::new(false, false), (81, 90, 240))] {
            let p = coloured(&[y, y, y, y, u, v], (2, 2), c).bgra;
            let (b, g, r) = (p[12], p[13], p[14]);
            assert!(r > 250 && g < 5 && b < 5, "{r} {g} {b}");
        }
        // Stored ten wide and eight high: a white pixel at 3, 4.
        let mut all = vec![16; 10 * 8];
        all.extend(vec![128; 10 * 4]);
        all[4 * 10 + 3] = 235;
        let part = taken(&all, 10, 8, (2, 4, 4, 2));
        assert_eq!(part.len(), 4 * 3);
        let p = coloured(&part, (4, 2), Colours::new(true, false));
        let white: Vec<_> = p.bgra.as_chunks::<4>().0.iter().map(|p| p[0] == 255).collect();
        assert_eq!(((p.w, p.h), white), ((4, 2), vec![false, true, false, false, false, false, false, false]));
    }
    #[test]
    fn nothing_is_larger_than_it_is_shown() {
        let cut = Cut { narrow: 20.0, wide: 20.0, at: (0.0, 0.0), zoom: 1.0, room: (960.0, 48.0) };
        assert_eq!(cut.sharp((1920, 1080), (1920, 96)), (960, 48));
        assert_eq!(Cut { zoom: 2.0, ..cut }.sharp((1920, 1080), (960, 48)), (960, 48), "half of it, twice as large");
        assert_eq!(cut.sharp((640, 360), (640, 32)), (640, 32), "nor is it blown up");
        // Each pixel is what was in its place.
        assert_eq!(smaller::<1>(&[0, 10, 20, 30, 0, 10, 20, 30], (4, 2), (2, 1)), [5, 25]);
        assert_eq!(smaller::<2>(&[0, 100, 10, 200, 20, 100, 30, 200], (2, 2), (1, 2)), [5, 150, 25, 150]);
        assert_eq!(smaller::<1>(&[7; 35], (7, 5), (3, 2)), [7; 6]);
        let p = Pixels { w: 200, h: 100, bgra: [1, 2, 3, 255].repeat(200 * 100) };
        let small = piece(&p, Cut { narrow: 20.0, wide: 20.0, room: (50.0, 2.5), ..cut });
        assert_eq!((small.w, small.h, &small.bgra[..4]), (50, 3, &[1, 2, 3, 255][..]));
    }
    #[test]
    fn what_cannot_be_played_says_so() {
        let path = file("b.mp4", b"this is no video");
        let p = path.clone();
        on_its_own(move || {
            assert!(check(&p).is_err());
            assert!(check("https://example.com/a.mp4").is_err() && check("").is_err());
        });
        let _ = std::fs::remove_file(path);
    }
    /// `SMOOTH_REEL` names the files, with a semicolon between them. Their first pictures go next to them.
    #[test]
    #[ignore = "needs files of one's own"]
    fn plays_what_is_there() {
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let used = || {
            let mut t = [FILETIME::default(); 4];
            let [a, b, c, d] = &mut t;
            unsafe { GetProcessTimes(GetCurrentProcess(), a, b, c, d) }.unwrap();
            t[2..].iter().map(|t| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64).sum::<u64>() as f64 / 1e7
        };
        for path in std::env::var("SMOOTH_REEL").unwrap().split(';') {
            let p = path.to_string();
            on_its_own(move || {
                let whole = Cut { narrow: 1.0, wide: 1.0, at: (0.0, 0.0), zoom: 1.0, room: ANY };
                match Source::open(&p).and_then(|mut s| s.next().and_then(|_| s.slice(whole).map(|p| p.pixels()))) {
                    Ok(all) => crate::image::save_png(std::path::Path::new(&format!("{p}.png")), &all).unwrap(),
                    Err(e) => println!("{p}: {e:?}"),
                }
            });
            if check_apart(path).is_err() {
                continue;
            }
            let (tell, told) = std::sync::mpsc::channel();
            let tell = Mutex::new(tell);
            let reel = Reel::play(
                path,
                Cut { narrow: 30.0, wide: 30.0, at: (0.5, 0.5), zoom: 1.0, room: ANY },
                false,
                Arc::new(move |()| {
                    let _ = tell.lock().unwrap().send(());
                }),
            );
            let (start, mut before, mut n, mut then) = (Instant::now(), used(), 0, 1);
            while start.elapsed() < Duration::from_secs(6) {
                if start.elapsed() > Duration::from_secs(then) {
                    print!("  {:.1} %", (used() - before) * 100.0);
                    (before, then) = (used(), then + 1);
                }
                if told.recv_timeout(Duration::from_millis(500)).is_ok() {
                    let p = reel.take().unwrap().unwrap();
                    n += 1;
                    if n == 1 {
                        println!("{path}: {}x{}", p.w, p.h);
                    }
                }
            }
            let mut m = windows::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS_EX::default();
            let _ = unsafe { windows::Win32::System::ProcessStatus::GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as _, size_of_val(&m) as u32) };
            println!("  of a core, second by second; {:.1} pictures a second, {} MB", n as f64 / 6.0, m.PrivateUsage >> 20);
            reel.rest(true);
            std::thread::sleep(Duration::from_millis(200));
            let before = used();
            std::thread::sleep(Duration::from_secs(1));
            println!("   at rest {:.1} %", (used() - before) * 100.0);
        }
    }
    fn check_apart(path: &str) -> std::result::Result<(), ()> {
        let p = path.to_string();
        std::thread::spawn(move || {
            let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
            check(&p).map_err(|_| ())
        })
        .join()
        .unwrap()
    }
    #[test]
    fn it_rests_and_goes_on_and_ends() {
        let path = file("c.gif", GIF);
        let (tell, told) = std::sync::mpsc::channel();
        let tell = Mutex::new(tell);
        let cut = Cut { narrow: 2.0, wide: 2.0, at: (0.5, 0.5), zoom: 1.0, room: ANY };
        let reel = Reel::play(
            &path,
            cut,
            true,
            Arc::new(move |()| {
                let _ = tell.lock().unwrap().send(());
            }),
        );
        let wait = |ms| told.recv_timeout(Duration::from_millis(ms)).is_ok();
        assert!(wait(5000), "the first one comes in any case");
        assert_eq!(reel.take().unwrap().unwrap().w, 4);
        assert!(!wait(300) && reel.take().is_none());
        // Something else of it is wanted, and only that comes.
        reel.aim(Cut { narrow: 1.0, wide: 1.0, ..cut });
        assert!(wait(2000));
        assert_eq!(reel.take().unwrap().unwrap().w, 2);
        assert!(!wait(300));
        reel.rest(false);
        for _ in 0..3 {
            assert!(wait(2000) && reel.take().is_some());
        }
        drop(reel);
        // The thread lets go of what it tells with.
        let start = Instant::now();
        while told.recv_timeout(Duration::from_millis(50)) != Err(std::sync::mpsc::RecvTimeoutError::Disconnected) {
            assert!(start.elapsed() < Duration::from_secs(5), "it goes on");
        }
        let _ = std::fs::remove_file(path);
    }
}
