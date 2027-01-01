use crate::hid::{self, Coll, Dev};
use crate::Post;
use smooth_core::cells::{self, Cell, Kind};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::LibraryLoader::*;

pub fn start(post: Post<Vec<Cell>>) -> Sender<()> {
    let (tx, rx) = channel();
    crate::util::thread("cells", move || {
        let mut mouse = None;
        while rx.recv().is_ok() {
            while rx.try_recv().is_ok() {}
            post(look(&mut mouse));
        }
    });
    tx
}

pub fn read() -> Vec<Cell> {
    look(&mut None)
}

/// `mouse` is the last level of a Keychron mouse, and when that was.
fn look(mouse: &mut Option<(Cell, Instant)>) -> Vec<Cell> {
    let hid = hid::list();
    let mut out = vec![];
    bluetooth(&mut out);
    playstation(&hid, &mut out);
    logitech(&hid, &mut out);
    centurion(&hid, &mut out);
    keychron(&hid, &mut out, mouse);
    razer(&hid, &mut out);
    hyperx(&hid, &mut out);
    steelseries(&hid, &mut out);
    generic(&hid, &mut out);
    xbox(&mut out);
    cells::merge(out)
}

fn push(out: &mut Vec<Cell>, id: String, name: String, kind: Kind, percent: u8, charging: bool, coarse: bool) {
    if name.is_empty() || percent > 100 {
        return;
    }
    out.push(Cell { id, name, kind, percent, charging, coarse });
}

/// Windows remembers the last level of a device that is switched off, so only those that are connected count.
fn bluetooth(out: &mut Vec<Cell>) {
    for d in crate::net::paired().into_iter().filter(|d| d.connected) {
        let Some(percent) = d.battery.and_then(|b| cells::generic_level(b, false)) else { continue };
        use smooth_core::bluetooth::DeviceKind;
        let kind = match d.kind {
            DeviceKind::Headphones => Kind::Headset,
            DeviceKind::Keyboard => Kind::Keyboard,
            DeviceKind::Mouse => Kind::Mouse,
            DeviceKind::Gamepad => Kind::Gamepad,
            DeviceKind::Phone => Kind::Phone,
            DeviceKind::Speaker | DeviceKind::Other => cells::kind_from_name(&d.name),
        };
        push(out, format!("bt:{}", d.name), d.name, kind, percent, false, false);
    }
}

fn playstation(hid: &[Coll], out: &mut Vec<Cell>) {
    for c in hid.iter().filter(|c| c.vid == 0x054C && c.page == 0x01 && c.usage == 0x05) {
        let ds4 = matches!(c.pid, 0x05C4 | 0x09CC | 0x0BA0);
        let sense = matches!(c.pid, 0x0CE6 | 0x0DF2);
        if !ds4 && !sense {
            continue;
        }
        let Some(dev) = Dev::open(&c.path, false).or_else(|| Dev::feature_only(&c.path)) else { continue };
        let mut buf = vec![0u8; c.input.max(64) as usize];
        if !dev.get_input(&mut buf) {
            continue;
        }
        let parsed = if ds4 { cells::ds4(&buf) } else { cells::dualsense(&buf) };
        let Some((percent, charging)) = parsed else { continue };
        let name = if ds4 {
            "DualShock 4"
        } else if c.pid == 0x0DF2 {
            "DualSense Edge"
        } else {
            "DualSense"
        };
        push(out, format!("ps:{}:{}", c.pid, c.path), name.into(), Kind::Gamepad, percent, charging, false);
    }
}

fn logitech(hid: &[Coll], out: &mut Vec<Cell>) {
    let mut seen = std::collections::HashSet::new();
    for c in hid.iter().filter(|c| c.vid == 0x046D && (c.output == 7 || c.output == 20 || c.feature >= 7)) {
        if !seen.insert((c.vid, c.pid)) {
            continue;
        }
        let short = hid.iter().find(|x| x.vid == c.vid && x.pid == c.pid && x.output == 7);
        let long = hid.iter().find(|x| x.vid == c.vid && x.pid == c.pid && x.output == 20);
        let Some(dev) = short.or(long).or(Some(c)).and_then(|x| Dev::open(&x.path, true).or_else(|| Dev::feature_only(&x.path))) else { continue };
        let long_dev = long.and_then(|x| Dev::open(&x.path, true));
        for idx in [0xFFu8, 1, 2, 3, 4, 5, 6] {
            let Some((percent, charging, name, kind)) = hidpp(&dev, long_dev.as_ref(), idx, c) else { continue };
            push(out, format!("logi:{:04x}:{:04x}:{idx}", c.vid, c.pid), name, kind, percent, charging, false);
        }
    }
}

fn hidpp(short: &Dev, long: Option<&Dev>, idx: u8, coll: &Coll) -> Option<(u8, bool, String, Kind)> {
    let ask = |feat: u8, func: u8, params: &[u8]| match hidpp_call(short, long, idx, feat, func, params) {
        Said::This(p) => Some(p),
        _ => None,
    };
    let feature = |id: u16| ask(0x00, 0x00, &id.to_be_bytes()).and_then(|p| p.first().copied()).filter(|i| *i != 0);
    // One question finds out whether anybody is there, so that an empty place is not waited for again and again.
    let unified = match hidpp_call(short, long, idx, 0x00, 0x00, &0x1004u16.to_be_bytes()) {
        Said::This(p) => p.first().copied().filter(|i| *i != 0),
        Said::No => None,
        Said::Nothing => return None,
    };
    let (percent, charging) = match unified {
        Some(f) => cells::hidpp_unified(&ask(f, 0x10, &[])?)?,
        None => cells::hidpp_status(&ask(feature(0x1000)?, 0x00, &[])?)?,
    };
    let mut name = coll.product.clone();
    let mut kind = cells::kind_from_hid(coll.page, coll.usage);
    if let Some(f) = feature(0x0005) {
        if let Some(p) = ask(f, 0x00, &[]) {
            let n = *p.first().unwrap_or(&0) as usize;
            let mut got = String::new();
            let mut at = 0u8;
            while got.len() < n && at < 32 {
                let Some(chunk) = ask(f, 0x10, &[at]) else { break };
                for b in &chunk {
                    if *b == 0 || got.len() >= n {
                        break;
                    }
                    got.push(*b as char);
                    at = at.saturating_add(1);
                }
                if chunk.first().is_none_or(|b| *b == 0) {
                    break;
                }
            }
            if !got.is_empty() {
                name = got;
            }
        }
        if let Some(p) = ask(f, 0x20, &[]) {
            kind = match p.first().copied().unwrap_or(255) {
                0 | 2 => Kind::Keyboard,
                3..=5 => Kind::Mouse,
                8 => Kind::Headset,
                12 => Kind::Gamepad,
                _ => kind,
            };
        }
    }
    if name.is_empty() {
        name = "Logitech".into();
    }
    Some((percent, charging, name, cells::kind_of(kind, "")))
}

enum Said {
    This(Vec<u8>),
    No,
    /// Nobody there, or fast asleep.
    Nothing,
}

fn hidpp_call(short: &Dev, long: Option<&Dev>, idx: u8, feat: u8, func: u8, params: &[u8]) -> Said {
    // Not those that the programs of Logitech use.
    static NUMBER: AtomicU8 = AtomicU8::new(0);
    let number = 8 + NUMBER.fetch_add(1, Relaxed) % 8;
    let mut msg = vec![0u8; if long.is_some() { 20 } else { 7 }];
    msg[..4].copy_from_slice(&[if long.is_some() { 0x11 } else { 0x10 }, idx, feat, func | number]);
    for (to, b) in msg[4..].iter_mut().zip(params) {
        *to = *b;
    }
    let dev = long.unwrap_or(short);
    if !dev.write(&msg) && !dev.set_feature(&msg) {
        return Said::Nothing;
    }
    // A keyboard needs more than a second to wake up.
    let until = Instant::now() + Duration::from_millis(1800);
    let mut buf = [0u8; 20];
    while Instant::now() < until {
        // A receiver says in the short form that nobody is there, also when it was asked in the long one.
        for d in long.into_iter().chain([short]) {
            let Some(n) = d.read(&mut buf, 20) else { continue };
            match cells::hidpp_answer(&msg, &buf[..n.min(buf.len())]) {
                Some(Ok(p)) => return Said::This(p.to_vec()),
                Some(Err(())) => return Said::No,
                None => {}
            }
        }
    }
    Said::Nothing
}

/// Write `asked` and read until `answer` knows a report.
fn talk<T>(dev: &Dev, asked: &[u8], ms: u64, answer: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
    if !dev.write(asked) {
        return None;
    }
    let until = Instant::now() + Duration::from_millis(ms);
    let mut buf = [0u8; 64];
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        let n = dev.read(&mut buf, left.as_millis() as u32 + 1)?;
        if let Some(a) = answer(&buf[..n.min(buf.len())]) {
            return Some(a);
        }
    }
    None
}

/// The PRO X 2 headset does not speak HID++.
fn centurion(hid: &[Coll], out: &mut Vec<Cell>) {
    for c in hid.iter().filter(|c| c.vid == 0x046D && c.pid == 0x0AF7 && c.page == 0xFFA0 && c.output == 64) {
        let Some(dev) = Dev::open(&c.path, true) else { continue };
        if let Some(Some((percent, charging))) = talk(&dev, &cells::centurion_ask(), 1500, cells::centurion) {
            push(out, format!("logi:{:04x}:{:04x}", c.vid, c.pid), "PRO X 2 LIGHTSPEED".into(), Kind::Headset, percent, charging, false);
            return;
        }
    }
}

fn keychron(hid: &[Coll], out: &mut Vec<Cell>, last: &mut Option<(Cell, Instant)>) {
    let ask = |a: u8, b: u8| {
        let mut m = [0u8; 64];
        (m[0], m[1]) = (a, b);
        m
    };
    let mut there = false;
    let mut all: Vec<_> = hid.iter().filter(|c| cells::keychron_talks(c.vid, c.pid, c.page, c.input, c.output)).collect();
    // On its cable the mouse is there twice, and only there it knows that it charges.
    all.sort_by_key(|c| matches!(c.pid, 0xD026 | 0xD028));
    for c in all {
        there = true;
        let Some(dev) = Dev::open(&c.path, true) else { continue };
        let Some(Some((percent, charging))) = talk(&dev, &ask(0xB3, 0x06), 500, cells::keychron) else { continue };
        let mut name = cells::keychron_name(c.pid);
        if matches!(c.pid, 0xD026 | 0xD028) {
            let paired = talk(&dev, &ask(0xB5, 0x03), 500, cells::keychron_paired);
            name = cells::keychron_name(paired.unwrap_or(0));
        }
        let cell = Cell { id: format!("keychron:{:04x}:{:04x}", c.vid, c.pid), name: name.into(), kind: Kind::Mouse, percent, charging, coarse: false };
        *last = Some((cell.clone(), Instant::now()));
        out.push(cell);
        return;
    }
    // It sleeps after a few minutes and then says nothing. Its level is still what it was.
    match last {
        Some((cell, at)) if there && at.elapsed() < Duration::from_secs(3600) => out.push(Cell { charging: false, ..cell.clone() }),
        _ => *last = None,
    }
}

fn razer(hid: &[Coll], out: &mut Vec<Cell>) {
    let mut seen = std::collections::HashSet::new();
    let mut cols: Vec<_> = hid.iter().filter(|c| c.vid == 0x1532 && c.feature == 91).collect();
    cols.sort_by_key(|c| (c.pid, !(c.page == 0x01 && c.usage == 0x02)));
    for c in cols {
        if seen.contains(&c.pid) {
            continue;
        }
        let Some(dev) = Dev::feature_only(&c.path).or_else(|| Dev::open(&c.path, true)) else { continue };
        let mut got = None;
        let mut talked = false;
        for tid in [0x1F, 0x9F, 0x3F, 0xFF, 0x08] {
            match razer_cmd(&dev, tid, 0x07, 0x80) {
                Razer::Battery(args) => {
                    talked = true;
                    let raw = args.get(1).copied().unwrap_or(0);
                    if raw == 0 {
                        continue;
                    }
                    let charging = matches!(razer_cmd(&dev, tid, 0x07, 0x84), Razer::Battery(a) if a.get(1).copied() == Some(1));
                    got = Some((cells::razer_percent(raw), charging));
                    break;
                }
                Razer::Heard => talked = true,
                Razer::Silent => {}
            }
        }
        if talked {
            seen.insert(c.pid);
        }
        let Some((percent, charging)) = got else { continue };
        let name = razer_name(&c.product);
        let kind = cells::kind_of(cells::kind_from_hid(c.page, c.usage), &name);
        push(out, format!("razer:{:04x}:{:04x}", c.vid, c.pid), name, kind, percent, charging, false);
    }
}

fn razer_name(product: &str) -> String {
    let mut name = product.to_string();
    loop {
        let before = name.clone();
        for suf in [" Dongle", " (Wired)", " (Wireless)", " Wireless Receiver", " Receiver", " HyperSpeed Dongle"] {
            if let Some(n) = name.strip_suffix(suf) {
                name = n.to_string();
            }
        }
        if name == before {
            break;
        }
    }
    if name.is_empty() {
        "Razer".into()
    } else {
        name
    }
}

enum Razer {
    Battery(Vec<u8>),
    Heard,
    Silent,
}

fn razer_cmd(dev: &Dev, tid: u8, class: u8, id: u8) -> Razer {
    let mut rep = vec![0u8; 91];
    rep[2] = tid;
    rep[6] = 0x02;
    rep[7] = class;
    rep[8] = id;
    rep[89] = cells::razer_crc(&rep[1..]);
    let mut send = true;
    let mut heard = false;
    for attempt in 0..8 {
        if send && !dev.set_feature(&rep) {
            return Razer::Silent;
        }
        std::thread::sleep(std::time::Duration::from_millis(if attempt == 0 { 60 } else { 80 }));
        let mut resp = vec![0u8; 91];
        if !dev.get_feature(&mut resp) {
            send = true;
            continue;
        }
        if resp[2] != tid || resp[7] != class || resp[8] != id {
            send = true;
            continue;
        }
        heard = true;
        match resp[1] {
            0x01 => send = false,
            0x02 => return Razer::Battery(resp[9..89].to_vec()),
            0x04 => send = true,
            _ => return Razer::Heard,
        }
    }
    if heard {
        Razer::Heard
    } else {
        Razer::Silent
    }
}

fn hyperx(hid: &[Coll], out: &mut Vec<Cell>) {
    let mut seen = std::collections::HashSet::new();
    for c in hid {
        if !seen.insert((c.vid, c.pid)) {
            continue;
        }
        let reading = match (c.vid, c.pid) {
            (0x03F0, 0x0FCC | 0x05B7 | 0x0C9D | 0x0AC1) if c.output == 62 && c.input == 62 => cloud3(c),
            (0x03F0, 0x069F | 0x0995 | 0x0795) if c.page >= 0xFF00 && c.output >= 62 && c.input >= 62 => cloud3(c),
            (0x03F0, 0x0696 | 0x018B | 0x0C8C) if c.page == 0xFF90 && c.usage == 0x0303 => cloud2(c),
            (0x03F0, 0x098D) if c.page >= 0xFF00 && c.output >= 3 => alpha(c),
            _ => None,
        };
        let Some((name, percent, charging)) = reading else {
            seen.remove(&(c.vid, c.pid));
            continue;
        };
        push(out, format!("hyperx:{:04x}:{:04x}", c.vid, c.pid), name, Kind::Headset, percent, charging, false);
    }
}

fn cloud3(c: &Coll) -> Option<(String, u8, bool)> {
    let dev = Dev::open(&c.path, true)?;
    let connected = hyperx_ask(&dev, c, &[0x66, 0x82], 800, |r| cells::hyperx_cloud3(r, 0x82).is_some())?;
    if connected.get(2).copied().unwrap_or(0) == 0 {
        return None;
    }
    let charging = hyperx_ask(&dev, c, &[0x66, 0x8A], 800, |r| cells::hyperx_cloud3(r, 0x8A).is_some()).and_then(|r| r.get(2).copied()) == Some(1);
    let level = hyperx_ask(&dev, c, &[0x66, 0x89], 800, |r| cells::hyperx_cloud3(r, 0x89).is_some())?;
    let percent = cells::generic_level(*level.get(4)?, charging)?;
    let name = if matches!(c.pid, 0x069F | 0x0995 | 0x0795) {
        "HyperX Cloud II Core Wireless"
    } else if c.pid == 0x0AC1 {
        "HyperX Cloud Flight 2 Wireless"
    } else {
        "HyperX Cloud III Wireless"
    };
    Some((name.into(), percent, charging))
}

fn cloud2(c: &Coll) -> Option<(String, u8, bool)> {
    let dev = Dev::open(&c.path, true)?;
    let level = hyperx_ask(&dev, c, &[0x06, 0xFF, 0xBB, 0x02], 1000, |r| cells::hyperx_cloud2(r, 0x02).is_some())?;
    let charging = hyperx_ask(&dev, c, &[0x06, 0xFF, 0xBB, 0x03], 1000, |r| cells::hyperx_cloud2(r, 0x03).is_some()).and_then(|r| r.get(4).copied()) == Some(1);
    let percent = cells::generic_level(*level.get(7)?, charging)?;
    Some(("HyperX Cloud II Wireless".into(), percent, charging))
}

fn alpha(c: &Coll) -> Option<(String, u8, bool)> {
    let dev = Dev::open(&c.path, true)?;
    let link = hyperx_ask(&dev, c, &[0x21, 0xBB, 0x03], 1000, |r| cells::hyperx_alpha(r, 0x03).is_some())?;
    if link.get(3).copied() == Some(0x01) {
        return None;
    }
    let charging = hyperx_ask(&dev, c, &[0x21, 0xBB, 0x0C], 1000, |r| cells::hyperx_alpha(r, 0x0C).is_some()).and_then(|r| r.get(3).copied()) == Some(0x01);
    let level = hyperx_ask(&dev, c, &[0x21, 0xBB, 0x0B], 1000, |r| cells::hyperx_alpha(r, 0x0B).is_some())?;
    let percent = cells::generic_level(*level.get(3)?, charging)?;
    Some(("HyperX Cloud Alpha Wireless".into(), percent, charging))
}

fn hyperx_ask(dev: &Dev, c: &Coll, req: &[u8], ms: u32, ok: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
    let mut pkt = vec![0u8; c.output.max(req.len() as u16) as usize];
    pkt[..req.len()].copy_from_slice(req);
    if !dev.write(&pkt) {
        return None;
    }
    let mut resp = vec![0u8; c.input.max(8) as usize];
    for _ in 0..6 {
        let n = dev.read(&mut resp, ms)?;
        if ok(&resp[..n.min(resp.len())]) {
            return Some(resp[..n.min(resp.len())].to_vec());
        }
    }
    None
}

fn steelseries(hid: &[Coll], out: &mut Vec<Cell>) {
    for c in hid.iter().filter(|c| c.vid == 0x1038 && c.output > 0) {
        let Some(dev) = Dev::open(&c.path, true) else { continue };
        let mut resp = vec![0u8; c.input.max(8) as usize];
        let queries: &[(&[u8], usize)] = &[(&[0x06, 0x12], 3), (&[0x06, 0x18], 2), (&[0x00, 0xB0], 2)];
        for (req, at) in queries {
            let mut pkt = vec![0u8; c.output as usize];
            let n = req.len().min(pkt.len());
            pkt[..n].copy_from_slice(&req[..n]);
            if !dev.write(&pkt) {
                continue;
            }
            if dev.read(&mut resp, 200).is_none() {
                continue;
            }
            let Some(raw) = resp.get(*at).copied() else { continue };
            if raw == 0 || raw > 100 {
                continue;
            }
            let name = if c.product.is_empty() { "SteelSeries".into() } else { c.product.clone() };
            push(out, format!("ss:{:04x}", c.pid), name.clone(), cells::kind_of(cells::kind_from_hid(c.page, c.usage), &name), raw, false, false);
            break;
        }
    }
}

fn generic(hid: &[Coll], out: &mut Vec<Cell>) {
    let digitizers: Vec<_> = hid.iter().filter(|c| c.page == 0x0D).map(|c| (c.vid, c.pid)).collect();
    for c in hid {
        if c.page == 0x84 || c.page == 0x85 || digitizers.contains(&(c.vid, c.pid)) {
            continue;
        }
        if out.iter().any(|o| o.id.contains(&format!("{:04x}:{:04x}", c.vid, c.pid))) {
            continue;
        }
        let Some(dev) = Dev::feature_only(&c.path).or_else(|| Dev::open(&c.path, false)) else { continue };
        let Some((percent, charging)) = hid::battery_usage(&dev, c.vid, c.input, c.feature) else { continue };
        let name = if c.product.is_empty() { "Wireless device".into() } else { c.product.clone() };
        let kind = cells::kind_of(cells::kind_from_hid(c.page, c.usage), &name);
        push(out, format!("hid:{:04x}:{:04x}:{}", c.vid, c.pid, c.path), name, kind, percent, charging, false);
    }
}

fn xbox(out: &mut Vec<Cell>) {
    unsafe {
        let Ok(dll) = LoadLibraryW(w!("xinput1_4.dll")).or_else(|_| LoadLibraryW(w!("xinput1_3.dll"))) else { return };
        let Some(state) = GetProcAddress(dll, s!("XInputGetState")) else { return };
        let Some(bat) = GetProcAddress(dll, s!("XInputGetBatteryInformation")) else { return };
        let state: unsafe extern "system" fn(u32, *mut XState) -> u32 = std::mem::transmute(state);
        let bat: unsafe extern "system" fn(u32, u8, *mut XBattery) -> u32 = std::mem::transmute(bat);
        for i in 0..4 {
            let mut s = XState::default();
            if state(i, &mut s) != 0 {
                continue;
            }
            let mut b = XBattery::default();
            if bat(i, 0, &mut b) != 0 || b.kind == 0 || b.kind == 1 {
                continue;
            }
            let Some(percent) = cells::xbox(b.level) else { continue };
            push(out, format!("xbox:{i}"), format!("Xbox {}", i + 1), Kind::Gamepad, percent, false, true);
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct XState {
    packet: u32,
    buttons: u16,
    lt: u8,
    rt: u8,
    lx: i16,
    ly: i16,
    rx: i16,
    ry: i16,
}

#[repr(C)]
#[derive(Default)]
struct XBattery {
    kind: u8,
    level: u8,
}
