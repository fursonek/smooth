//! Quick Share, the way Android phones speak it: what goes over the wire, and what comes back. Keys and
//! sockets are in `platform`. Written after the notes of the NearDrop project on the protocol.
use std::path::{Path, PathBuf};

/// What can be sent.
#[derive(Clone, Debug, PartialEq)]
pub enum Load {
    Files(Vec<String>),
    Text(String),
}

/// Why nothing arrived.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// It was there a moment ago, but does not answer.
    Unreachable,
    Refused,
    NoSpace,
    /// Nobody touched the phone.
    NoAnswer,
    Unsupported,
    /// Stopped on the phone.
    Stopped,
    /// The connection broke, or something was said that makes no sense.
    Broken,
    /// This one could not be read.
    File(String),
    TooMany,
    Nothing,
}

/// More files than this are a mistake, such as a whole drive.
pub const MOST: usize = 1000;

// Protocol buffers, as far as they are needed.

/// A message being written.
#[derive(Clone, Debug, Default)]
pub struct Out(pub Vec<u8>);
fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v > 127 {
        out.push(v as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
}
impl Out {
    pub fn num(mut self, field: u32, v: u64) -> Self {
        varint(&mut self.0, (field as u64) << 3);
        varint(&mut self.0, v);
        self
    }
    pub fn bytes(mut self, field: u32, b: &[u8]) -> Self {
        varint(&mut self.0, (field as u64) << 3 | 2);
        varint(&mut self.0, b.len() as u64);
        self.0.extend_from_slice(b);
        self
    }
    pub fn msg(self, field: u32, m: Out) -> Self {
        self.bytes(field, &m.0)
    }
}

/// A message that was read. It comes from another device, so nothing about it is taken for granted.
#[derive(Clone, Debug, Default)]
pub struct In<'a>(Vec<(u32, Val<'a>)>);
#[derive(Clone, Copy, Debug)]
enum Val<'a> {
    Num(u64),
    Bytes(&'a [u8]),
}
impl<'a> In<'a> {
    pub fn read(mut b: &'a [u8]) -> Option<In<'a>> {
        fn varint(b: &mut &[u8]) -> Option<u64> {
            let mut v = 0u64;
            for i in 0..10 {
                let (first, rest) = b.split_first()?;
                *b = rest;
                v |= ((first & 127) as u64) << (7 * i);
                if first & 128 == 0 {
                    return Some(v);
                }
            }
            None
        }
        let mut all = vec![];
        while !b.is_empty() {
            let tag = varint(&mut b)?;
            let field = u32::try_from(tag >> 3).ok()?;
            let skip = match tag & 7 {
                0 => {
                    all.push((field, Val::Num(varint(&mut b)?)));
                    continue;
                }
                1 => 8,
                2 => usize::try_from(varint(&mut b)?).ok()?,
                5 => 4,
                _ => return None,
            };
            let (part, rest) = b.split_at_checked(skip)?;
            b = rest;
            if tag & 7 == 2 {
                all.push((field, Val::Bytes(part)));
            }
        }
        Some(In(all))
    }
    /// The last one counts, as the format says.
    pub fn num(&self, field: u32) -> Option<u64> {
        self.0.iter().rev().find_map(|(f, v)| match v {
            Val::Num(n) if *f == field => Some(*n),
            _ => None,
        })
    }
    pub fn bytes(&self, field: u32) -> Option<&'a [u8]> {
        self.0.iter().rev().find_map(|(f, v)| match v {
            Val::Bytes(b) if *f == field => Some(*b),
            _ => None,
        })
    }
    pub fn msg(&self, field: u32) -> Option<In<'a>> {
        In::read(self.bytes(field)?)
    }
}

// Who is there.

#[derive(Clone, Debug, PartialEq)]
pub struct Endpoint {
    /// 1 phone, 2 tablet, 3 laptop, 4 car, 5 foldable, 6 glasses.
    pub kind: u8,
    /// Not there when the device does not want to be seen by everyone.
    pub name: Option<String>,
    /// What it has read from our QR code, in its own words.
    pub code: Option<Vec<u8>>,
}

const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
pub fn base64(b: &[u8]) -> String {
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
        out.extend((0..=c.len()).map(|i| ABC[(n >> (18 - 6 * i) & 63) as usize] as char));
    }
    out
}
pub fn unbase64(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut n, mut bits) = (vec![], 0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        n = n << 6 | ABC.iter().position(|a| *a == c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
            n &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The `n` entry of what a device announces.
pub fn endpoint(n: &str) -> Option<Endpoint> {
    let b = unbase64(n)?;
    let (head, mut rest) = b.split_at_checked(17)?;
    let mut name = None;
    if head[0] & 0x10 == 0 {
        let (len, r) = rest.split_first()?;
        let (text, r) = r.split_at_checked(*len as usize)?;
        // It is going to be drawn on the bar.
        let t: String = String::from_utf8_lossy(text).chars().filter(|c| !c.is_control()).take(60).collect();
        name = Some(t.trim().to_string()).filter(|t| !t.is_empty());
        rest = r;
    }
    let mut code = None;
    while let [kind, len, r @ ..] = rest {
        let Some((v, r)) = r.split_at_checked(*len as usize) else { break };
        if *kind == 1 {
            code = Some(v.to_vec());
        }
        rest = r;
    }
    Some(Endpoint { kind: head[0] >> 1 & 7, name, code })
}
/// The same about ourselves: a computer with this name.
pub fn about_us(name: &str, noise: &[u8; 16]) -> Vec<u8> {
    let mut end = name.len().min(120);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    let mut b = vec![3 << 1];
    b.extend_from_slice(noise);
    b.push(end as u8);
    b.extend_from_slice(&name.as_bytes()[..end]);
    b
}
/// What the QR code says. `key` is a public key: two zeros and the short form of the point.
pub fn link(key: &[u8]) -> String {
    format!("https://quickshare.google/qrcode#key={}", base64(key))
}
/// The four digits both sides show.
pub fn pin(auth: &[u8]) -> String {
    let (mut hash, mut times) = (0i32, 1i32);
    for b in auth {
        hash = (hash + *b as i8 as i32 * times) % 9973;
        times = times * 31 % 9973;
    }
    format!("{:04}", hash.abs())
}

// Connecting.

fn offline(kind: u64, field: u32, m: Out) -> Vec<u8> {
    Out::default().num(1, 1).msg(2, Out::default().num(1, kind).msg(field, m)).0
}
pub fn hello(id: &str, name: &str, info: &[u8]) -> Vec<u8> {
    // Wi-Fi is the only way we know.
    offline(1, 2, Out::default().bytes(1, id.as_bytes()).bytes(2, name.as_bytes()).num(5, 5).bytes(6, info))
}
pub fn agreed() -> Vec<u8> {
    const WINDOWS: u64 = 3;
    offline(2, 3, Out::default().num(1, 0).num(3, 1).msg(4, Out::default().num(1, WINDOWS)))
}
pub fn alive(answer: bool) -> Vec<u8> {
    offline(5, 6, Out::default().num(1, answer as u64))
}
pub fn bye() -> Vec<u8> {
    offline(6, 7, Out::default())
}
/// Has the other side agreed to talk?
pub fn is_agreed(b: &[u8]) -> bool {
    let read = || {
        let f = In::read(b)?.msg(2)?;
        Some(f.num(1)? == 2 && f.msg(3)?.num(3)? == 1)
    };
    read().unwrap_or(false)
}

/// Numbers of keys are signed there, so a high first bit needs a zero before it.
fn signed(n: &[u8]) -> Vec<u8> {
    let n = &n[n.iter().position(|b| *b != 0).unwrap_or(n.len())..];
    let mut v = if n.first().is_none_or(|b| *b > 127) { vec![0] } else { vec![] };
    v.extend_from_slice(n);
    v
}
/// The third message of the handshake. It is made first, as the first one promises it.
pub fn finish(x: &[u8; 32], y: &[u8; 32]) -> Vec<u8> {
    let key = Out::default().num(1, 1).msg(2, Out::default().bytes(1, &signed(x)).bytes(2, &signed(y)));
    Out::default().num(1, 4).msg(2, Out::default().msg(1, key)).0
}
const P256_SHA512: u64 = 100;
pub fn init(random: &[u8; 32], promise: &[u8; 64]) -> Vec<u8> {
    let promise = Out::default().num(1, P256_SHA512).bytes(2, promise);
    Out::default().num(1, 2).msg(2, Out::default().num(1, 1).bytes(2, random).msg(3, promise).bytes(4, b"AES_256_CBC-HMAC_SHA256")).0
}
/// The key of the other side, from the second message.
pub fn their_key(b: &[u8]) -> Option<[u8; 64]> {
    let m = In::read(b)?;
    let s = m.msg(2).filter(|_| m.num(1) == Some(3))?;
    if s.num(1)? != 1 || s.bytes(2)?.len() != 32 || s.num(3)? != P256_SHA512 {
        return None;
    }
    let point = s.msg(4)?.msg(2)?;
    let mut key = [0; 64];
    for (field, to) in [1, 2].into_iter().zip(key.chunks_mut(32)) {
        let n = point.bytes(field)?;
        let n = &n[n.iter().position(|b| *b != 0).unwrap_or(n.len())..];
        to.get_mut(32usize.checked_sub(n.len())?..)?.copy_from_slice(n);
    }
    Some(key)
}

// What is said once nobody else can listen.

/// Around every message: its number, so that none can be repeated or left out.
pub fn numbered(seq: i32, m: &[u8]) -> Vec<u8> {
    Out::default().bytes(1, m).num(2, seq as u64).0
}
pub fn unnumbered(b: &[u8], seq: i32) -> Option<&[u8]> {
    let m = In::read(b)?;
    m.bytes(1).filter(|_| m.num(2) == Some(seq as u64))
}
/// What is locked goes together with how it was locked, and this is what gets signed.
pub fn locked(iv: &[u8; 16], body: &[u8]) -> Vec<u8> {
    let how = Out::default().num(1, 1).num(2, 2).bytes(5, iv).msg(6, Out::default().num(1, 13).num(2, 1));
    Out::default().msg(1, how).bytes(2, body).0
}
pub fn sealed(locked: &[u8], sum: &[u8; 32]) -> Vec<u8> {
    Out::default().bytes(1, locked).bytes(2, sum).0
}
/// What was signed, and the signature.
pub fn unsealed(b: &[u8]) -> Option<(&[u8], &[u8])> {
    let m = In::read(b)?;
    Some((m.bytes(1)?, m.bytes(2)?))
}
pub fn unlocked(b: &[u8]) -> Option<([u8; 16], &[u8])> {
    let m = In::read(b)?;
    Some((m.msg(1)?.bytes(5)?.try_into().ok()?, m.bytes(2)?))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Bytes = 1,
    File = 2,
}
/// What kind of message it is, in the numbers of the protocol. For the log.
pub fn kind(b: &[u8]) -> (u64, u64) {
    let f = In::read(b).and_then(|m| m.msg(2)).unwrap_or_default();
    (f.num(1).unwrap_or(0), f.msg(4).and_then(|p| p.num(1)).unwrap_or(0))
}
/// A piece of something. The last one is empty and only says so. Files have a name.
pub fn piece(id: i64, part: Part, name: &str, total: u64, offset: u64, body: Option<&[u8]>) -> Vec<u8> {
    let head = Out::default().num(1, id as u64).num(2, part as u64).num(3, total).num(4, 0);
    let head = if name.is_empty() { head } else { head.bytes(5, name.as_bytes()) };
    let chunk = Out::default().num(1, body.is_none() as u64).num(2, offset).bytes(3, body.unwrap_or_default());
    offline(3, 4, Out::default().num(1, 1).msg(2, head).msg(3, chunk))
}

fn sharing(kind: u64, field: u32, m: Out) -> Vec<u8> {
    Out::default().num(1, 1).msg(2, Out::default().num(1, kind).msg(field, m)).0
}
/// We are nobody the phone knows, but we may own the QR code it has just read.
pub fn who(noise: &[u8; 78], proof: Option<&[u8; 64]>) -> Vec<u8> {
    let m = Out::default().bytes(1, &noise[..72]).bytes(2, &noise[72..]);
    sharing(3, 4, if let Some(p) = proof { m.bytes(4, p) } else { m })
}
pub fn unable() -> Vec<u8> {
    sharing(4, 5, Out::default().num(1, 3))
}
pub fn cancel() -> Vec<u8> {
    Out::default().num(1, 1).msg(2, Out::default().num(1, 6)).0
}

/// One thing in the list of what is about to come.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: i64,
    pub name: String,
    pub size: u64,
}
pub fn files(list: &[Item]) -> Vec<u8> {
    let m = list.iter().fold(Out::default(), |m, f| {
        let mime = mime(&f.name);
        let kind = match mime.split('/').next() {
            Some("image") => 1,
            Some("video") => 2,
            Some("audio") => 4,
            _ if mime == APK => 3,
            _ => 0,
        };
        m.msg(1, Out::default().bytes(1, f.name.as_bytes()).num(2, kind).num(3, f.id as u64).num(4, f.size).bytes(5, mime.as_bytes()).num(6, f.id as u64))
    });
    sharing(1, 2, m)
}
pub fn text(id: i64, t: &str) -> Vec<u8> {
    let (kind, title) = match address(t) {
        Some(l) => (2, l.split_once("://").map_or(l, |l| l.1).split(['/', '?', '#']).next().unwrap_or_default().to_string()),
        None => (1, t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect()),
    };
    sharing(1, 2, Out::default().msg(2, Out::default().bytes(2, title.as_bytes()).num(3, kind).num(4, id as u64).num(5, t.len() as u64).num(6, id as u64)))
}
fn address(t: &str) -> Option<&str> {
    let t = t.trim();
    ((t.starts_with("https://") || t.starts_with("http://")) && !t.contains(char::is_whitespace)).then_some(t)
}

/// What the phone says about sharing.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Who,
    Known,
    Answer(Result<(), Why>),
    Cancel,
    Other,
}
pub fn said(b: &[u8]) -> Option<Said> {
    let f = In::read(b)?.msg(2)?;
    Some(match f.num(1)? {
        3 => Said::Who,
        4 => Said::Known,
        6 => Said::Cancel,
        2 => Said::Answer(match f.msg(3)?.num(1).unwrap_or(0) {
            1 => Ok(()),
            3 => Err(Why::NoSpace),
            4 => Err(Why::Unsupported),
            5 => Err(Why::NoAnswer),
            _ => Err(Why::Refused),
        }),
        _ => Said::Other,
    })
}

/// What comes from the phone, put back together.
#[derive(Default)]
pub struct Hearing(Vec<(u64, Vec<u8>)>);
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Said(Said),
    /// All of the thing with this id is there.
    Got(i64),
    /// It wants to know whether we are still there.
    Ping,
    Bye,
    Nothing,
}
impl Hearing {
    /// `None`: this is not how a phone talks.
    pub fn hear(&mut self, b: &[u8]) -> Option<Heard> {
        const LONGEST: usize = 1 << 20;
        let f = In::read(b)?.msg(2)?;
        Some(match f.num(1)? {
            3 => {
                let m = f.msg(4)?;
                let about = m.msg(2).and_then(|h| h.num(1)).unwrap_or(0) as i64;
                match (m.num(1), m.msg(4).and_then(|c| c.num(1))) {
                    (Some(1), _) => {}
                    // Newer phones have a packet of its own for this, without a chunk; older ones a word.
                    (Some(3), _) | (Some(2), Some(3)) => return Some(Heard::Got(about)),
                    // It went wrong there, or is not wanted any more.
                    (Some(2), Some(1 | 2)) => return Some(Heard::Said(Said::Cancel)),
                    _ => return Some(Heard::Nothing),
                }
                let (head, chunk) = (m.msg(2)?, m.msg(3)?);
                if head.num(2) != Some(Part::Bytes as u64) {
                    return Some(Heard::Nothing);
                }
                let id = head.num(1)?;
                let at = self.0.iter().position(|p| p.0 == id).unwrap_or_else(|| {
                    self.0.push((id, vec![]));
                    self.0.len() - 1
                });
                let all = &mut self.0[at].1;
                if chunk.num(2).unwrap_or(0) != all.len() as u64 {
                    return None;
                }
                all.extend_from_slice(chunk.bytes(3).unwrap_or_default());
                if self.0.iter().map(|p| p.1.len()).sum::<usize>() > LONGEST || self.0.len() > 64 {
                    return None;
                }
                if chunk.num(1).unwrap_or(0) & 1 == 0 {
                    return Some(Heard::Nothing);
                }
                Heard::Said(said(&self.0.swap_remove(at).1)?)
            }
            5 if f.msg(6).and_then(|k| k.num(1)) != Some(1) => Heard::Ping,
            6 => Heard::Bye,
            _ => Heard::Nothing,
        })
    }
}

// What is sent.

const APK: &str = "application/vnd.android.package-archive";
/// The phone decides by this what to open a file with.
pub fn mime(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map_or(String::new(), |e| e.1.to_lowercase());
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "txt" | "log" | "md" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "json" => "application/json",
        "epub" => "application/epub+zip",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "apk" => APK,
        _ => "application/octet-stream",
    }
}
/// The files themselves and those in the folders among them, without following links out of there.
pub fn gather(list: &[String]) -> Result<Vec<PathBuf>, Why> {
    fn add(p: &Path, top: bool, out: &mut Vec<PathBuf>) -> Result<(), Why> {
        let bad = |_| Why::File(p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned());
        let m = if top { std::fs::metadata(p) } else { std::fs::symlink_metadata(p) }.map_err(bad)?;
        if m.is_dir() {
            for e in std::fs::read_dir(p).map_err(bad)? {
                add(&e.map_err(bad)?.path(), false, out)?;
            }
        } else if m.is_file() {
            if out.len() == MOST {
                return Err(Why::TooMany);
            }
            out.push(p.into());
        }
        Ok(())
    }
    let mut out = vec![];
    for p in list {
        add(Path::new(p), true, &mut out)?;
    }
    if out.is_empty() {
        return Err(Why::Nothing);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_and_bytes_come_back() {
        let b = Out::default().num(1, 300).num(3, -5i64 as u64).bytes(16, b"abc").0;
        assert_eq!(b[..3], [8, 0xac, 2]);
        let m = In::read(&b).unwrap();
        assert_eq!((m.num(1), m.num(3).map(|n| n as i64), m.bytes(16), m.num(2)), (Some(300), Some(-5), Some(&b"abc"[..]), None));
    }
    #[test]
    fn rubbish_is_refused() {
        // Cut off anywhere, and with a length that lies.
        let whole = files(&[Item { id: 7, name: "a.png".into(), size: 9 }]);
        for n in 0..whole.len() {
            let _ = (In::read(&whole[..n]), said(&whole[..n]), their_key(&whole[..n]), is_agreed(&whole[..n]), Hearing::default().hear(&whole[..n]));
        }
        assert!(In::read(&[0x0a, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1]).is_none());
        assert!(In::read(&[0xff; 12]).is_none());
        assert_eq!(endpoint("AA"), None);
        assert_eq!(endpoint("?"), None);
    }
    #[test]
    fn base64_without_padding() {
        for (a, b) in [("", ""), ("f", "Zg"), ("fo", "Zm8"), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(a.as_bytes()), b);
            assert_eq!(unbase64(b).unwrap(), a.as_bytes());
        }
        assert_eq!(base64(&[0xfb, 0xff]), "-_8");
    }
    #[test]
    fn devices_say_who_they_are() {
        let mut b = vec![1 << 1];
        b.extend([9; 16]);
        b.push(7);
        b.extend(b"Pixel 9");
        assert_eq!(endpoint(&base64(&b)), Some(Endpoint { kind: 1, name: Some("Pixel 9".into()), code: None }));
        b.extend([2, 1, 0, 1, 3, 5, 6, 7]);
        assert_eq!(endpoint(&base64(&b)).unwrap().code, Some(vec![5, 6, 7]));
        // Hidden: no name, but it has read the code.
        let mut b = vec![2 << 1 | 0x10];
        b.extend([9; 16]);
        b.extend([1, 2, 8, 8]);
        assert_eq!(endpoint(&base64(&b)), Some(Endpoint { kind: 2, name: None, code: Some(vec![8, 8]) }));
        // What we say of ourselves can be read the same way, and a long name is cut between letters.
        let us = endpoint(&base64(&about_us(&"ż".repeat(100), &[1; 16]))).unwrap();
        assert_eq!((us.kind, us.name.unwrap().chars().count()), (3, 60));
    }
    #[test]
    fn the_pin_has_four_digits() {
        assert_eq!(pin(&[]), "0000");
        assert_eq!(pin(&[1, 1]), "0032");
        assert_eq!(pin(&[0xff]), "0001");
        assert_eq!(pin(&[7; 32]).len(), 4);
    }
    #[test]
    fn keys_of_any_length() {
        let server = |x: &[u8], y: &[u8]| {
            let key = Out::default().num(1, 1).msg(2, Out::default().bytes(1, x).bytes(2, y));
            Out::default().num(1, 3).msg(2, Out::default().num(1, 1).bytes(2, &[0; 32]).num(3, 100).msg(4, key)).0
        };
        let long = [&[0][..], &[200; 32]].concat();
        let k = their_key(&server(&long, &[5; 31])).unwrap();
        assert_eq!((k[0], k[31], k[32], k[33]), (200, 200, 0, 5));
        assert_eq!(their_key(&server(&[1; 33], &[5; 32])), None);
        assert_eq!(signed(&[0, 0, 200]), [0, 200]);
        assert_eq!(signed(&[0, 100]), [100]);
    }
    #[test]
    fn an_answer_in_pieces() {
        let yes = sharing(2, 3, Out::default().num(1, 1));
        let mut h = Hearing::default();
        let n = yes.len() as u64;
        assert_eq!(h.hear(&piece(5, Part::Bytes, "", n, 0, Some(&yes[..3]))), Some(Heard::Nothing));
        assert_eq!(h.hear(&piece(5, Part::Bytes, "", n, 3, Some(&yes[3..]))), Some(Heard::Nothing));
        assert_eq!(h.hear(&piece(5, Part::Bytes, "", n, n, None)), Some(Heard::Said(Said::Answer(Ok(())))));
        assert_eq!(h.hear(&piece(6, Part::Bytes, "", n, 4, Some(&yes))), None);
        assert_eq!(h.hear(&alive(false)), Some(Heard::Ping));
        assert_eq!(h.hear(&alive(true)), Some(Heard::Nothing));
        assert_eq!(h.hear(&bye()), Some(Heard::Bye));
        // Received: the way of newer phones, and that of older ones. Neither has a chunk.
        let about = |kind| Out::default().num(1, kind).msg(2, Out::default().num(1, 7).num(2, 2));
        assert_eq!(h.hear(&offline(3, 4, about(3))), Some(Heard::Got(7)));
        assert_eq!(h.hear(&offline(3, 4, about(2).msg(4, Out::default().num(1, 3)))), Some(Heard::Got(7)));
        assert_eq!(h.hear(&offline(3, 4, about(2).msg(4, Out::default().num(1, 1)))), Some(Heard::Said(Said::Cancel)));
        assert_eq!(said(&sharing(2, 3, Out::default().num(1, 3))), Some(Said::Answer(Err(Why::NoSpace))));
        assert_eq!(said(&cancel()), Some(Said::Cancel));
        assert!(is_agreed(&agreed()) && !is_agreed(&bye()));
    }
    #[test]
    fn locked_and_numbered() {
        let l = locked(&[3; 16], b"secret");
        let s = sealed(&l, &[4; 32]);
        let (signed, sum) = unsealed(&s).unwrap();
        assert_eq!((signed, sum), (&l[..], &[4u8; 32][..]));
        assert_eq!(unlocked(signed), Some(([3; 16], &b"secret"[..])));
        let n = numbered(2, b"hi");
        assert_eq!((unnumbered(&n, 2), unnumbered(&n, 3)), (Some(&b"hi"[..]), None));
    }
    #[test]
    fn folders_are_opened() {
        let dir = std::env::temp_dir().join(format!("smooth-share-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("in")).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("in").join("b.txt"), "b").unwrap();
        let path = |p: &Path| p.to_string_lossy().into_owned();
        assert_eq!(gather(&[path(&dir)]).unwrap().len(), 2);
        assert_eq!(gather(&[path(&dir.join("none.txt"))]), Err(Why::File("none.txt".into())));
        assert_eq!(gather(&[]), Err(Why::Nothing));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_link_is_not_just_text() {
        let kind = |t| In::read(&text(1, t)).unwrap().msg(2).unwrap().msg(2).unwrap().msg(2).unwrap().num(3);
        assert_eq!((kind("https://a.b/c"), kind("see https://a.b")), (Some(2), Some(1)));
        assert_eq!((mime("A.JPG"), mime("x.apk"), mime("none")), ("image/jpeg", APK, "application/octet-stream"));
    }
}
