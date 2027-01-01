//! On-demand HTTPS measurements to Cloudflare. No user files, cookies,
//! telemetry uploads or external programs. Reuse a warmed connection per lane.
use super::Handle;
use smooth_core::speed::{delay, mbps, next_size, DOWN, LANES, TARGET, UP};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING};
use windows::Win32::Networking::WinHttp::*;

const BLOCK: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Latency,
    Download,
    Upload,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measurements {
    pub phase: Phase,
    pub fraction: f32,
    pub latency: Option<f64>,
    pub jitter: Option<f64>,
    pub download: Option<f64>,
    pub upload: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Cancelled,
    Timeout,
    Network,
    Invalid,
}
type Result<T> = std::result::Result<T, Problem>;
impl From<windows::core::Error> for Problem {
    fn from(e: windows::core::Error) -> Self {
        if e.code().0 as u32 & 0xffff == ERROR_WINHTTP_TIMEOUT {
            Self::Timeout
        } else {
            Self::Network
        }
    }
}

#[derive(Clone, Copy)]
struct Guard<'a> {
    cancel: &'a AtomicBool,
    until: Instant,
}
impl Guard<'_> {
    fn check(self) -> Result<()> {
        if self.cancel.load(Relaxed) {
            Err(Problem::Cancelled)
        } else if Instant::now() >= self.until {
            Err(Problem::Timeout)
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Copy)]
struct Part {
    phase: Phase,
    size: u32,
}
struct Connection {
    server: Handle,
    _session: Handle,
    payload: Vec<u8>,
}
impl Connection {
    fn open(seed: u32) -> Result<Self> {
        unsafe {
            let session = Handle::new(WinHttpOpen(w!("Smooth"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            WinHttpSetTimeouts(session.0, 4500, 5000, 5500, 6500)?;
            let server = Handle::new(WinHttpConnect(session.0, w!("speed.cloudflare.com"), 443, 0))?;
            // Synthetic test bytes, generated locally and never read from disk.
            let mut x = seed + 1;
            let payload = (0..BLOCK)
                .map(|_| {
                    x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                    (x >> 24) as u8
                })
                .collect();
            Ok(Self { server, _session: session, payload })
        }
    }

    fn exchange(&self, part: Part, guard: Guard<'_>) -> Result<()> {
        guard.check()?;
        let up = part.phase == Phase::Upload;
        let method = if up { w!("POST") } else { w!("GET") };
        let path = if up { HSTRING::from("/__up") } else { HSTRING::from(format!("/__down?bytes={}", part.size)) };
        unsafe {
            let request = Handle::new(WinHttpOpenRequest(self.server.0, method, &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH))?;
            let r = request.0;
            let disable = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES;
            WinHttpSetOption(Some(r), WINHTTP_OPTION_DISABLE_FEATURE, Some(&disable.to_ne_bytes()))?;
            let mut headers = String::from("Accept-Encoding: identity\r\nCache-Control: no-cache, no-store\r\n");
            if up {
                headers.push_str("Content-Type: application/octet-stream\r\n");
            }
            let headers = headers.encode_utf16().collect::<Vec<_>>();
            let mut left = if up { part.size } else { 0 };
            WinHttpSendRequest(r, Some(&headers), None, 0, left, 0)?;
            while left > 0 {
                guard.check()?;
                let mut written = 0;
                WinHttpWriteData(r, Some(self.payload.as_ptr().cast()), left.min(BLOCK as u32), &mut written)?;
                if written == 0 || written > left {
                    return Err(Problem::Invalid);
                }
                left -= written;
            }
            guard.check()?;
            WinHttpReceiveResponse(r, std::ptr::null_mut())?;
            let (mut status, mut len) = (0u32, 4u32);
            WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some((&mut status as *mut u32).cast()), &mut len, std::ptr::null_mut())?;
            if status != 200 {
                return Err(Problem::Network);
            }
            if up {
                // Counting bytes accepted by the local TCP buffer alone can
                // dramatically overstate uplink speed. Check the edge's receipt.
                let (mut received, mut len) = (0u32, 4u32);
                WinHttpQueryHeaders(r, WINHTTP_QUERY_CUSTOM | WINHTTP_QUERY_FLAG_NUMBER, w!("cf-meta-upload-bytes"), Some((&mut received as *mut u32).cast()), &mut len, std::ptr::null_mut())
                    .map_err(|_| Problem::Invalid)?;
                if received != part.size {
                    return Err(Problem::Invalid);
                }
            }
            let expected = if up { 0 } else { part.size };
            let mut data = vec![0u8; BLOCK];
            let mut total = 0u32;
            loop {
                guard.check()?;
                let mut read = 0;
                WinHttpReadData(r, data.as_mut_ptr().cast(), BLOCK as u32, &mut read)?;
                if read == 0 {
                    break;
                }
                total += read;
                if total > expected {
                    return Err(Problem::Invalid);
                }
            }
            if total != expected {
                return Err(Problem::Invalid);
            }
        }
        guard.check()
    }
}

struct Lane {
    send: Sender<Part>,
    receive: Receiver<Result<()>>,
}
fn batch(lanes: &[Lane], part: Part, guard: Guard<'_>) -> Result<Duration> {
    guard.check()?;
    let start = Instant::now();
    for lane in lanes {
        lane.send.send(part).map_err(|_| Problem::Network)?;
    }
    for lane in lanes {
        lane.receive.recv_timeout(guard.until.saturating_duration_since(Instant::now())).map_err(|_| Problem::Timeout)??;
    }
    guard.check()?;
    Ok(start.elapsed())
}
fn measure(lanes: &[Lane], guard: Guard<'_>, mut report: impl FnMut(Measurements)) -> Result<Measurements> {
    let mut m = Measurements::default();
    let ping = Part { phase: Phase::Latency, size: 0 };
    // Exclude DNS, proxy negotiation and the first TLS handshake from latency.
    batch(lanes, ping, guard)?;
    let mut samples = [0.0; 5];
    for (i, s) in samples.iter_mut().enumerate() {
        *s = batch(&lanes[..1], ping, guard)?.as_secs_f64() * 1000.0;
        m.fraction = (i + 1) as f32 * 0.032;
        report(m);
    }
    let (median, jitter) = delay(&samples);
    m.latency = Some(median);
    m.jitter = Some(jitter);
    for (phase, limit, offset) in [(Phase::Download, DOWN, 0.16f32), (Phase::Upload, UP, 0.58)] {
        m.phase = phase;
        m.fraction = offset;
        report(m);
        let (mut sent, mut elapsed) = (0, 0.0);
        for round in 0..4 {
            let size = next_size(sent, limit, elapsed, round);
            if size == 0 {
                break;
            }
            // Aggregate across concurrent connections using wall time once.
            elapsed += batch(lanes, Part { phase, size }, guard)?.as_secs_f64();
            sent += size;
            let value = Some(mbps(sent, elapsed));
            if phase == Phase::Download {
                m.download = value;
            } else {
                m.upload = value;
            }
            let progress = (sent as f32 / limit as f32).max((elapsed / TARGET).min(1.0) as f32);
            m.fraction = (offset + 0.42 * progress).min(1.0);
            report(m);
        }
    }
    m.fraction = 1.0;
    Ok(m)
}

pub fn run(cancel: &AtomicBool, report: impl FnMut(Measurements)) -> Result<Measurements> {
    let guard = Guard { cancel, until: Instant::now() + Duration::from_secs(38) };
    guard.check()?;
    std::thread::scope(|scope| {
        let mut lanes = Vec::new();
        for n in 0..LANES {
            let (send, requests) = channel();
            let (results, receive) = channel();
            scope.spawn(move || {
                let connection = Connection::open(n as u32);
                while let Ok(part) = requests.recv() {
                    let result = match &connection {
                        Ok(c) => c.exchange(part, guard),
                        Err(e) => Err(*e),
                    };
                    if results.send(result).is_err() || result.is_err() {
                        break;
                    }
                }
            });
            lanes.push(Lane { send, receive });
        }
        measure(&lanes, guard, report)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_before_start_does_not_connect() {
        assert_eq!(run(&AtomicBool::new(true), |_| panic!("no progress")), Err(Problem::Cancelled));
    }
    #[test]
    #[ignore = "native HTTPS endpoint check using only 64 KB in each direction"]
    fn native_probe() {
        let guard = Guard { cancel: &AtomicBool::new(false), until: Instant::now() + Duration::from_secs(22) };
        let c = Connection::open(1).unwrap();
        for (phase, size) in [(Phase::Latency, 0), (Phase::Download, 64000), (Phase::Upload, 64000)] {
            c.exchange(Part { phase, size }, guard).unwrap();
            println!("{phase:?} verified {size} bytes");
        }
    }
}
