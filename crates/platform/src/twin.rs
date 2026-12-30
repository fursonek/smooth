//! The sound of one output on a second one as well.
//!
//! Windows sends a program's sound to one output. This listens to what that output plays and plays it again on another.
//! The second one is therefore always a little behind, and each has a clock of its own, so now and then a piece is
//! played a hair faster or slower.
use crate::util::take;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// How much is kept in hand, in milliseconds. Less would run dry whenever the computer is busy.
const HAND: f32 = 60.0;
/// The longest delay one can ask for, in milliseconds.
pub const MOST: u32 = 400;

#[derive(Clone, Copy, Debug, Default)]
pub struct Report {
    pub seconds: f32,
    /// Sound that was copied, in seconds.
    pub copied: f32,
    /// How often there was nothing to play although the first output went on.
    pub dry: u32,
    /// Samples left out and repeated to keep in step.
    pub skipped: u32,
    pub repeated: u32,
    /// Times a whole piece was left out because too much had piled up.
    pub jumps: u32,
    /// The least and the most that was in hand, in milliseconds, after the first second.
    pub least: f32,
    pub most: f32,
}

/// Sound on its way from one output to the other, sample after sample, with all channels side by side.
struct Queue {
    s: VecDeque<f32>,
    channels: usize,
    rate: f32,
}
impl Queue {
    fn frames(&self, ms: f32) -> usize {
        (ms.max(0.0) / 1000.0 * self.rate) as usize
    }
    fn len(&self) -> usize {
        self.s.len() / self.channels
    }
    fn silence(&mut self, frames: usize) {
        self.s.extend(std::iter::repeat_n(0.0, frames * self.channels));
    }
    /// The next `n` frames, made from one more (−1) or one less (1) if `fix` says so. Stretched over all of them, for a
    /// single sample that is missing can be heard as a tick.
    fn take(&mut self, n: usize, fix: i32, out: &mut Vec<f32>) {
        out.clear();
        let from = (n as i32 - fix) as usize;
        if fix == 0 || n < 64 || self.len() < from {
            let n = n.min(self.len()) * self.channels;
            out.extend(self.s.drain(..n));
            return;
        }
        let step = (from - 1) as f32 / (n - 1) as f32;
        for i in 0..n {
            let at = i as f32 * step;
            let (a, t) = ((at as usize).min(from - 2), at - (at as usize).min(from - 2) as f32);
            for k in 0..self.channels {
                let (x, y) = (self.s[a * self.channels + k], self.s[(a + 1) * self.channels + k]);
                out.push(x + (y - x) * t);
            }
        }
        self.s.drain(..from * self.channels);
    }
    /// Leave out `gone` frames, blending what was with what comes.
    fn skip(&mut self, gone: usize) {
        let gone = gone.min(self.len());
        let blend = self.frames(5.0).min(self.len() - gone);
        for i in 0..blend {
            let t = i as f32 / blend as f32;
            for k in 0..self.channels {
                let (old, at) = (self.s[i * self.channels + k], (gone + i) * self.channels + k);
                self.s[at] = old + (self.s[at] - old) * t;
            }
        }
        self.s.drain(..gone * self.channels);
    }
    /// Wait for `more` frames, fading out before and in again after.
    fn pause(&mut self, more: usize) {
        let blend = self.frames(5.0).min(self.len()).min(more);
        let head: Vec<f32> = self.s.iter().take(blend * self.channels).copied().collect();
        for i in 0..blend * self.channels {
            self.s[i] *= (i / self.channels) as f32 / blend as f32;
        }
        for _ in 0..(more - blend) * self.channels {
            self.s.push_front(0.0);
        }
        for (i, v) in head.iter().enumerate().rev() {
            self.s.push_front(v * (1.0 - (i / self.channels) as f32 / blend as f32));
        }
    }
}

/// Is there too much (−1) or too little (1) in hand? In milliseconds.
fn correct(hand: f32, aim: f32) -> i32 {
    match hand - aim {
        d if d > 25.0 => -1,
        d if d < -25.0 => 1,
        _ => 0,
    }
}

fn device(id: &str) -> Result<IMMDevice> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        e.GetDevice(&HSTRING::from(id))
    }
}
/// The format sound is mixed in; freed when it goes.
struct Format(*mut WAVEFORMATEX);
impl Drop for Format {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0 as _)) }
    }
}

/// Copy until `stop`, `delay` milliseconds later than need be. Both are ids of outputs. Blocks; COM must be ready on
/// this thread.
pub fn copy(from: &str, to: &str, delay: &AtomicU32, stop: &AtomicBool) -> Result<Report> {
    unsafe {
        let ear: IAudioClient = device(from)?.Activate(CLSCTX_ALL, None)?;
        let f = Format(ear.GetMixFormat()?);
        let (channels, rate, bits) = ((*f.0).nChannels as usize, (*f.0).nSamplesPerSec as f32, (*f.0).wBitsPerSample);
        // The shared mix is always 32-bit float.
        if bits != 32 || channels == 0 {
            return Err(windows::Win32::Foundation::E_NOTIMPL.into());
        }
        ear.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, f.0, None)?;
        let mouth: IAudioClient = device(to)?.Activate(CLSCTX_ALL, None)?;
        mouth.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 3_000_000, 0, f.0, None)?;
        let (cap, out): (IAudioCaptureClient, IAudioRenderClient) = (ear.GetService()?, mouth.GetService()?);
        let size = mouth.GetBufferSize()?;
        let mut queue = Queue { s: VecDeque::new(), channels, rate };
        let mut piece: Vec<f32> = vec![];
        let mut r = Report { least: f32::MAX, ..Default::default() };
        let (begun, mut heard) = (Instant::now(), Instant::now());
        let hand_over = |piece: &[f32]| -> Result<()> {
            let n = (piece.len() / channels) as u32;
            let p = out.GetBuffer(n)? as *mut f32;
            std::ptr::copy_nonoverlapping(piece.as_ptr(), p, piece.len());
            out.ReleaseBuffer(n, 0)
        };
        // Come in gently, for a song may be in full swing.
        let mut loud = 0.0f32;
        ear.Start()?;
        mouth.Start()?;
        while !stop.load(Relaxed) {
            // Without a sound there is less to do.
            std::thread::sleep(Duration::from_millis(if heard.elapsed() < Duration::from_secs(2) { 5 } else { 20 }));
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                    queue.silence(n as usize);
                } else {
                    queue.s.extend(std::slice::from_raw_parts(p as *const f32, n as usize * channels));
                }
                cap.ReleaseBuffer(n)?;
                r.copied += n as f32 / rate;
                heard = Instant::now();
            }
            let aim = HAND + delay.load(Relaxed).min(MOST) as f32;
            let waiting = mouth.GetCurrentPadding()?;
            let hand = (waiting as f32 + queue.len() as f32) / rate * 1000.0;
            let settled = begun.elapsed() > Duration::from_secs(1);
            let live = heard.elapsed() < Duration::from_millis(50);
            if settled && live {
                r.least = r.least.min(hand);
                r.most = r.most.max(hand);
                r.dry += (waiting == 0) as u32;
            }
            // Where nothing plays nothing is heard either. Silence keeps the second output awake and the distance right.
            if !live && hand < aim {
                queue.silence(queue.frames(aim - hand));
            } else if hand > aim + 60.0 {
                // Both outputs start in their own time, and what piled up until then would stay for good.
                queue.skip(queue.frames(hand - aim));
                r.jumps += 1;
            } else if hand < aim - 60.0 {
                queue.pause(queue.frames(aim - hand));
                r.jumps += 1;
            }
            // Only as much as is needed, for what has been handed over cannot be taken back.
            let room = (queue.frames(HAND) as u32).min(size).saturating_sub(waiting);
            let n = (room as usize).min(queue.len());
            if n == 0 {
                continue;
            }
            let fix = if settled && live && n > 64 { correct(hand, aim) } else { 0 };
            queue.take(n, fix, &mut piece);
            r.skipped += (fix < 0) as u32;
            r.repeated += (fix > 0) as u32;
            if loud < 1.0 {
                for f in piece.chunks_mut(channels) {
                    f.iter_mut().for_each(|s| *s *= loud);
                    loud = (loud + 20.0 / rate).min(1.0);
                }
            }
            hand_over(&piece)?;
        }
        // And go gently.
        let n = queue.frames(20.0).min(queue.len()).min((size - mouth.GetCurrentPadding()?) as usize);
        if n > 0 {
            queue.take(n, 0, &mut piece);
            for (i, f) in piece.chunks_mut(channels).enumerate() {
                f.iter_mut().for_each(|s| *s *= 1.0 - i as f32 / n as f32);
            }
            hand_over(&piece)?;
            std::thread::sleep(Duration::from_millis(HAND as u64 + 30));
        }
        ear.Stop()?;
        mouth.Stop()?;
        r.seconds = begun.elapsed().as_secs_f32();
        Ok(r)
    }
}

/// Copying on a thread of its own, until this is dropped.
pub(crate) struct Twin {
    pub from: String,
    pub to: String,
    pub since: Instant,
    stop: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
}
impl Twin {
    /// `wake` is called if it ends by itself, because an output went away or changed.
    pub fn start(from: &str, to: &str, delay: Arc<AtomicU32>, wake: impl FnOnce() + Send + 'static) -> Twin {
        let t = Twin { from: from.into(), to: to.into(), since: Instant::now(), stop: Default::default(), ended: Default::default() };
        let (from, to, stop, ended) = (t.from.clone(), t.to.clone(), t.stop.clone(), t.ended.clone());
        crate::util::thread("twin", move || {
            if copy(&from, &to, &delay, &stop).is_err() && !stop.load(Relaxed) {
                // Windows may still be busy with the change.
                std::thread::sleep(Duration::from_millis(700));
                ended.store(true, Relaxed);
                wake();
            }
        });
        t
    }
    pub fn ended(&self) -> bool {
        self.ended.load(Relaxed)
    }
}
impl Drop for Twin {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

/// A soft tune on one output, to try all this with.
pub fn tune(on: &str, seconds: f32) -> Result<()> {
    unsafe {
        let c: IAudioClient = device(on)?.Activate(CLSCTX_ALL, None)?;
        let f = Format(c.GetMixFormat()?);
        let (channels, rate) = ((*f.0).nChannels as usize, (*f.0).nSamplesPerSec as f32);
        if (*f.0).wBitsPerSample != 32 {
            return Err(windows::Win32::Foundation::E_NOTIMPL.into());
        }
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 2_000_000, 0, f.0, None)?;
        let out: IAudioRenderClient = c.GetService()?;
        let size = c.GetBufferSize()?;
        c.Start()?;
        let begun = Instant::now();
        let mut at = 0u64;
        while begun.elapsed().as_secs_f32() < seconds {
            let n = size - c.GetCurrentPadding()?;
            if n > 0 {
                let p = out.GetBuffer(n)? as *mut f32;
                for i in 0..n as usize {
                    let s = note((at + i as u64) as f64 / rate as f64);
                    for k in 0..channels {
                        *p.add(i * channels + k) = s;
                    }
                }
                out.ReleaseBuffer(n, 0)?;
                at += n as u64;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        c.Stop()
    }
}
/// Four notes a second, each fading away. Quiet, for it goes into somebody's ears.
fn note(t: f64) -> f32 {
    const NOTES: [f64; 8] = [261.63, 329.63, 392.0, 523.25, 440.0, 392.0, 329.63, 293.66];
    let (n, part) = ((t * 4.0) as usize, (t * 4.0).fract());
    // Without corners, which can be heard as ticks.
    let round = |x: f64| x.clamp(0.0, 1.0).powi(2) * (3.0 - 2.0 * x.clamp(0.0, 1.0));
    let fade = round(part * 20.0) * (-part * 3.0).exp() * round((1.0 - part) * 10.0);
    ((t * NOTES[n % 8] * std::f64::consts::TAU).sin() * fade * 0.12) as f32
}

/// Outputs in use: id and name.
pub fn outputs() -> Result<Vec<(String, String)>> {
    use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName as NAME;
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let all = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut out = vec![];
        for i in 0..all.GetCount()? {
            let d = all.Item(i)?;
            let key = windows::Win32::Foundation::PROPERTYKEY { fmtid: NAME.fmtid, pid: NAME.pid };
            out.push((take(d.GetId()?), d.OpenPropertyStore(STGM_READ)?.GetValue(&key)?.to_string()));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_in_step_with_another_clock() {
        // The second output is slower by 200 parts in a million, which is a lot, and looks 100 times a second.
        for drift in [-200.0, 200.0] {
            let mut hand = HAND;
            for _ in 0..100 * 3600 {
                hand += drift / 1e6 * 10.0;
                hand += correct(hand, HAND) as f32 / 48.0;
                assert!((hand - HAND).abs() < 27.0);
            }
        }
    }
    #[test]
    fn the_tune_is_quiet() {
        assert!((0..200_000).all(|i| note(i as f64 / 48000.0).abs() <= 0.12));
    }

    fn wave(n: usize) -> Queue {
        Queue { s: (0..n).flat_map(|i| [(i as f32 * 0.03).sin(), (i as f32 * 0.03).cos()]).collect(), channels: 2, rate: 48000.0 }
    }
    /// The largest step from one sample to the next on the left channel. The wave itself makes 0.03.
    fn step(v: &[f32]) -> f32 {
        v.chunks(2).zip(v[2..].chunks(2)).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max)
    }
    #[test]
    fn corrections_leave_no_ticks() {
        for fix in [-1, 0, 1] {
            let mut q = wave(10_000);
            let (mut all, mut piece) = (vec![], vec![]);
            for _ in 0..10 {
                q.take(480, fix, &mut piece);
                assert_eq!(piece.len(), 960);
                all.extend_from_slice(&piece);
            }
            assert_eq!(q.len() as i32, 10_000 - 10 * (480 - fix));
            assert!(step(&all) < 0.04, "{fix}: {}", step(&all));
        }
        let mut q = wave(10_000);
        q.skip(3333);
        assert_eq!(q.len(), 6667);
        assert!(step(q.s.make_contiguous()) < 0.05);
        let mut q = wave(10_000);
        q.pause(4000);
        assert_eq!(q.len(), 14_000);
        assert!(step(q.s.make_contiguous()) < 0.05);
        // More than there is, or nothing at all.
        q.skip(99_999);
        q.pause(10);
        assert_eq!(q.len(), 10);
    }
}
