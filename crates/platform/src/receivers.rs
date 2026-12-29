//! 2.4 GHz battery reports. Protocols adapted from ferloom/BatteryHub v2.9
//! src/drivers/{atk_hub,rapoo,evision}.rs, GPL-3.0-or-later.
mod hid;
use hid::{HidColl, HidDev};
use std::sync::mpsc::{channel, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub percent: u8,
    pub charging: bool,
}
use smooth_core::bluetooth::DeviceKind;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receiver {
    pub name: &'static str,
    pub kind: DeviceKind,
    pub level: Option<Level>,
}
pub type Levels = Vec<Receiver>;

const GENERIC: &str = "Wireless Gaming Keyboard";
fn evision(c: &HidColl) -> bool {
    (c.vid, c.pid, c.page(), c.usage()) == (0x320f, 0x5088, 0xff1c, 0x92) && c.in_len() >= 10 && c.out_len() >= 32 && hid::product(c).is_some_and(|name| name.eq_ignore_ascii_case(GENERIC))
}
fn evision_level(r: &[u8], seq: u8) -> Option<Level> {
    match r {
        [4, n, 0, 0x1a, _, 0, 0, _, p @ 1..=100, s @ 0..=2, ..] if *n == seq => Some(Level { percent: *p, charging: *s != 0 }),
        _ => None,
    }
}
fn idle() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut i).as_bool() && windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime) >= 800 }
}
// Some 5088 keyboards echo the request before a delayed reply. Only query while idle.
// A separate worker keeps mouse reports flowing even during the long response window.
fn probe(c: HidColl, tx: Sender<Option<Level>>, stop: std::sync::mpsc::Receiver<()>) {
    let Some(d) = HidDev::open(&c) else { return };
    let start = Instant::now();
    let mut next = start;
    let mut seq = 1;
    while start.elapsed() < Duration::from_secs(23) && matches!(stop.try_recv(), Err(TryRecvError::Empty)) {
        if Instant::now() >= next && idle() {
            let variant = if seq == 1 { 0 } else { 6 };
            if !d.write(&[4, seq, 0, 0x1a, variant]) {
                break;
            }
            next = Instant::now() + Duration::from_millis(if seq == 1 { 2500 } else { 1500 });
            seq = 0x20;
        }
        let before = Instant::now();
        if let Some(r) = d.read(200) {
            if let Some(v) = evision_level(&r, 1).or_else(|| evision_level(&r, 0x20)) {
                let _ = tx.send(Some(v));
                return;
            }
        } else if before.elapsed() < Duration::from_millis(100) {
            break;
        }
    }
    let _ = tx.send(None);
}
struct Probe {
    _stop: Sender<()>,
    result: std::sync::mpsc::Receiver<Option<Level>>,
}
fn start_probe(c: HidColl) -> Option<Probe> {
    let (tx, result) = channel();
    let (_stop, stop) = channel();
    thread::Builder::new().name("keyboard battery".into()).spawn(move || probe(c, tx, stop)).ok()?;
    Some(Probe { _stop, result })
}

fn keyboard(c: &HidColl) -> bool {
    (c.vid, c.pid, c.page(), c.usage()) == (0x373b, 0x11ff, 0xff60, 0x61) && c.out_len() >= 33 && c.in_len() >= 11
}
fn mouse(c: &HidColl) -> bool {
    (c.vid, c.pid, c.page(), c.usage(), c.in_len()) == (0x24ae, 0x1870, 0xff00, 2, 7)
}
fn atk(r: &[u8]) -> Option<Level> {
    match r {
        [0xaa, _, id, _, _, 2, 0, _, p @ 1..=100, s, ..] if *id != 255 => Some(Level { percent: *p, charging: *s == 2 }),
        _ => None,
    }
}
fn rapoo(r: &[u8]) -> Option<Level> {
    match r {
        [0xbb, 0xb0, _, _, _, s, p @ 1..=100] => Some(Level { percent: *p, charging: s & 2 != 0 }),
        _ => None,
    }
}
fn query(c: &HidColl) -> Option<Level> {
    let d = HidDev::open(c)?;
    if !d.write(&[0, 0xaa, 0x10, 0, 0, 0, 1]) {
        return None;
    }
    thread::sleep(Duration::from_millis(50));
    if !d.write(&[0, 0xaa, 0x30, 0, 0, 0, 2]) {
        return None;
    }
    let end = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < end {
        let r = d.read(end.saturating_duration_since(Instant::now()).as_millis() as u32)?;
        if let Some(v) = atk(&r) {
            return Some(v);
        }
    }
    None
}

// The receiver can stay present for days after the peripheral has gone away.
fn connected(levels: [Option<Level>; 3]) -> Levels {
    let models = [("ATK YOGO 75 Pro", DeviceKind::Keyboard), ("Rapoo MT760", DeviceKind::Mouse), (GENERIC, DeviceKind::Keyboard)];
    models.into_iter().zip(levels).filter_map(|((name, kind), level)| Some(Receiver { name, kind, level: Some(level?) })).collect()
}

// MT760 only sends while moving. A manual check accepts a recent push, not a long-idle reading.
fn mouse_fresh(age: Duration, manual: bool) -> bool {
    age < Duration::from_secs(if manual { 5 } else { 90 })
}

/// A message requests an immediate scan. Dropping the sender stops the watcher.
pub fn watch(post: crate::Post<(Levels, bool)>) -> Option<Sender<()>> {
    let (tx, rx) = channel();
    thread::Builder::new()
        .name("receiver batteries".into())
        .spawn(move || {
            let mut levels = [None; 3];
            let mut pending: Option<Probe> = None;
            let mut ask = Instant::now();
            let mut unanswered = 0u8;
            let mut sent = None;
            let mut last_mouse = Instant::now();
            let mut reader = None;
            let mut scan = Instant::now();
            let mut manual = false;
            loop {
                match rx.try_recv() {
                    Ok(()) => manual = true,
                    Err(TryRecvError::Disconnected) => break,
                    Err(TryRecvError::Empty) => {}
                }
                if manual || Instant::now() >= scan {
                    let all = hid::enum_hid();
                    if let Some(c) = all.iter().find(|c| evision(c)) {
                        // A shared product ID alone does not justify repeated requests.
                        if unanswered < 2 && pending.is_none() && (Instant::now() >= ask || manual && levels[2].is_some()) {
                            pending = start_probe(c.clone());
                            if manual || pending.is_none() {
                                levels[2] = None;
                            }
                            ask = Instant::now() + Duration::from_secs(120);
                        }
                    } else {
                        pending = None;
                        levels[2] = None;
                        unanswered = 0;
                        ask = Instant::now();
                    }
                    if let Some(c) = all.iter().find(|c| mouse(c)) {
                        if reader.is_none() {
                            reader = HidDev::open_read_only(c);
                        }
                    } else {
                        reader = None;
                        levels[1] = None;
                    }
                    // Both unplugging the receiver and a radio timeout invalidate the last answer.
                    levels[0] = all.iter().find(|c| keyboard(c)).and_then(query);
                    scan = Instant::now() + Duration::from_secs(10);
                }
                if !mouse_fresh(last_mouse.elapsed(), manual) {
                    levels[1] = None;
                }
                if let Some(task) = &pending {
                    match task.result.try_recv() {
                        Ok(Some(v)) => {
                            unanswered = 0;
                            levels[2] = Some(v);
                            ask = Instant::now() + Duration::from_secs(120);
                            pending = None;
                        }
                        Err(TryRecvError::Empty) => {}
                        _ => {
                            levels[2] = None;
                            unanswered += 1;
                            pending = None;
                        }
                    }
                }
                if manual || sent != Some(levels) {
                    post((connected(levels), manual));
                    sent = Some(levels);
                    manual = false;
                }
                if let Some(d) = &reader {
                    let start = Instant::now();
                    if let Some(r) = d.read(400) {
                        if let Some(v) = rapoo(&r) {
                            levels[1] = Some(v);
                            last_mouse = Instant::now();
                        }
                    } else if start.elapsed() < Duration::from_millis(250) {
                        reader = None;
                        levels[1] = None;
                        scan = Instant::now() + Duration::from_secs(2);
                    }
                } else {
                    match rx.recv_timeout(scan.saturating_duration_since(Instant::now()).min(Duration::from_secs(1))) {
                        Ok(()) => manual = true,
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    }
                }
            }
        })
        .ok()?;
    Some(tx)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_and_idle() {
        let on = Some(Level { percent: 73, charging: false });
        let mut readings = [on, on, None];
        assert_eq!(connected(readings).len(), 2);
        readings[0] = None;
        let visible = connected(readings);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].kind, DeviceKind::Mouse);
        assert!(connected([None; 3]).is_empty());
        assert!(mouse_fresh(Duration::from_secs(4), true));
        assert!(!mouse_fresh(Duration::from_secs(6), true));
        assert!(mouse_fresh(Duration::from_secs(6), false));
        assert!(!mouse_fresh(Duration::from_secs(90), false));
    }
    #[test]
    #[ignore = "requires the ATK dongle with the keyboard switched off"]
    fn refresh_offline() {
        assert!(hid::enum_hid().iter().any(keyboard));
        let (tx, rx) = channel();
        let refresh = watch(std::sync::Arc::new(move |v| {
            let _ = tx.send(v);
        }))
        .unwrap();
        for manual in [false, true, true] {
            if manual {
                refresh.send(()).unwrap();
            }
            let deadline = Instant::now() + Duration::from_secs(6);
            loop {
                let (rows, done) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap();
                assert!(!rows.iter().any(|d| d.name == "ATK YOGO 75 Pro"));
                if manual == done {
                    break;
                }
            }
        }
    }
    #[test]
    fn reports() {
        assert_eq!(atk(&[0xaa, 0x30, 0, 0, 0, 2, 0, 0, 90, 2]), Some(Level { percent: 90, charging: true }));
        assert_eq!(atk(&[0xaa, 0x10, 0, 0, 0, 1, 0, 0, 90, 2]), None);
        assert_eq!(atk(&[0xaa, 0x30, 255, 0, 0, 2, 0, 0, 90, 2]), None);
        assert_eq!(rapoo(&[0xbb, 0xb0, 1, 64, 6, 1, 85]), Some(Level { percent: 85, charging: false }));
        assert_eq!(rapoo(&[0xbb, 0xb0, 1, 64, 6, 2, 100]), Some(Level { percent: 100, charging: true }));
        for p in [0, 101, 255] {
            assert_eq!(rapoo(&[0xbb, 0xb0, 1, 64, 6, 1, p]), None);
            assert_eq!(atk(&[0xaa, 0x30, 0, 0, 0, 2, 0, 0, p, 2]), None);
        }
        assert_eq!(rapoo(&[0xbb, 0xb0]), None);
        assert_eq!(atk(&[]), None);
        assert_eq!(evision_level(&[4, 32, 0, 26, 6, 0, 0, 0, 0, 0], 32), None);
        assert_eq!(evision_level(&[4, 32, 0, 26, 0, 0, 0, 0, 81, 1], 32), Some(Level { percent: 81, charging: true }));
        assert_eq!(evision_level(&[4, 32, 0, 26, 0, 0, 0, 0, 81, 1], 1), None);
    }
    #[test]
    #[ignore = "requires both 2.4 GHz receivers and an active mouse"]
    fn hardware() {
        let all = hid::enum_hid();
        println!("ATK interface: {}, Rapoo interface: {}", all.iter().any(keyboard), all.iter().any(mouse));
        let (tx, rx) = channel();
        let _handle = watch(std::sync::Arc::new(move |v| {
            let _ = tx.send(v);
        }))
        .unwrap();
        let end = Instant::now() + Duration::from_secs(120);
        while let Ok((v, _)) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            println!("ATK / Rapoo: {v:?}");
            if ["ATK YOGO 75 Pro", "Rapoo MT760"].iter().all(|name| v.iter().any(|d| d.name == *name && d.level.is_some())) {
                return;
            }
        }
        panic!("Missing real device report");
    }
}
