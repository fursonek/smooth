//! State-of-charge on the USB receiver shipped with the PRO X SUPERLIGHT 2 DEX.
//! Only HID++ vendor collections are used, never mouse or keyboard input reports.
//! Protocol references: Logitech HID++ 2.0 0005/1004; Linux hid-logitech-hidpp;
//! the split short/long endpoints observed on 046d:c54d by dddd-zdf/gear-tray.

enum Reply<'a> {
    Ignore,
    Error,
    Data(&'a [u8]),
}

fn classify_reply<'a>(req: &[u8; 7], p: &'a [u8]) -> Reply<'a> {
    if !matches!((p.first(), p.len()), (Some(0x10), 7) | (Some(0x11), 20)) || p[1] != req[1] {
        return Reply::Ignore;
    }
    match p[2] {
        0x8f | 0xff if p[3..5] == req[2..4] => Reply::Error,
        0x8f | 0xff => Reply::Ignore,
        _ if p[2..4] == req[2..4] => Reply::Data(&p[4..]),
        _ => Reply::Ignore,
    }
}

fn battery_reading(payload: &[u8]) -> Option<(u8, bool)> {
    match *payload {
        // HID++ 0x1004: 1 = charging, 2 = slow charging, 3 = complete.
        [n @ 0..=100, _, state, ..] => Some((n, matches!(state, 1 | 2))),
        _ => None,
    }
}

// Windows gives each HID collection a separate interface path. Keep VID/PID, USB
// interface AND the PnP instance so two identical physical receivers never cross.
fn receiver_key(path: &str) -> Option<String> {
    let path = path.to_ascii_lowercase();
    let mut parts = path.split('#');
    if !parts.next()?.ends_with(r"\hid") {
        return None;
    }
    let model = parts.next()?;
    let instance = parts.next()?;
    if model.is_empty() || instance.is_empty() {
        return None;
    }
    if let Some((model, col)) = model.rsplit_once("&col") {
        let (instance, suffix) = instance.rsplit_once('&')?;
        if col.len() != 2 || !col.bytes().all(|b| b.is_ascii_hexdigit()) || suffix.len() != 4 || !suffix.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return Some(format!("{model}#{instance}"));
    }
    Some(format!("{model}#{instance}"))
}

// Discover feature indices for this connection: the numbers can change at pairing
// or after firmware updates. Only getter functions from these features are used.
fn query_mouse(mut get: impl FnMut(u8, u8, [u8; 3]) -> Option<Vec<u8>>) -> Option<(String, u8, bool)> {
    let mut index = |id: u16| {
        let [hi, lo] = id.to_be_bytes();
        match get(0, 0, [hi, lo, 0])?.first().copied()? {
            0 | 0x8f | 0xff => None,
            value => Some(value),
        }
    };
    let power = index(0x1004)?;
    let identity = index(0x0005)?;
    // Same receiver PID occurs with several products: ask the device for its type.
    if get(identity, 2, [0; 3])?.first().copied()? != 3 {
        return None;
    }
    // getCapabilities: without the state-of-charge flag a zero could just mean
    // that only four broad levels are supported. Never manufacture a percentage.
    if get(power, 0, [0; 3])?.get(1)? & 2 == 0 {
        return None;
    }
    let (percent, charging) = battery_reading(&get(power, 1, [0; 3])?)?;
    let name = (|| {
        let n = *get(identity, 0, [0; 3])?.first()? as usize;
        if !(1..=64).contains(&n) {
            return None;
        }
        let mut bytes = Vec::with_capacity(n);
        while bytes.len() < n {
            let chunk = get(identity, 1, [bytes.len() as u8, 0, 0])?;
            if chunk.is_empty() {
                return None;
            }
            bytes.extend_from_slice(&chunk[..chunk.len().min(n - bytes.len())]);
        }
        let name = String::from_utf8(bytes).ok()?;
        let name = name.trim_matches('\0').trim();
        (!name.is_empty() && !name.chars().any(char::is_control)).then(|| name.to_owned())
    })()
    .unwrap_or_else(|| "Logitech LIGHTSPEED".into());
    Some((name, percent, charging))
}

#[cfg(windows)]
pub use self::win::batteries;

#[cfg(windows)]
mod win {
    use super::{classify_reply, query_mouse, receiver_key, Reply};
    use hidapi::{DeviceInfo, HidApi, HidDevice};
    use smooth_core::bluetooth::{Bluetooth, DeviceKind};
    use std::{
        collections::BTreeMap,
        time::{Duration, Instant},
    };

    const USB_ID: (u16, u16) = (0x046d, 0xc54d);
    const COMMAND_TIMEOUT: Duration = Duration::from_millis(350);
    const SCAN_TIMEOUT: Duration = Duration::from_secs(2);

    #[derive(Default)]
    struct Collections<'a> {
        short: Option<&'a DeviceInfo>,
        long: Option<&'a DeviceInfo>,
    }

    struct Transport {
        short: Option<HidDevice>,
        long: Option<HidDevice>,
        end: Instant,
    }

    impl Transport {
        // Every call site below is a named getter. We never send HID setup,
        // pairing, wake, DPI, LED, reporting-rate or firmware commands.
        fn get(&self, slot: u8, feature: u8, function: u8, arg: [u8; 3]) -> Option<Vec<u8>> {
            if Instant::now() >= self.end {
                return None;
            }
            // Avoid the tags used by G HUB (D), firmware (F), Solaar (B) and
            // OpenRGB (7). ROOT replies do not echo the requested feature ID:
            // distinguish our two ROOT queries even if a second Smooth is checking.
            let tag = if feature == 0 && arg == [0, 5, 0] { 0x0c } else { 0x0e };
            let cmd = [0x10, slot, feature, (function << 4) | tag, arg[0], arg[1], arg[2]];
            if let Some(h) = &self.short {
                let n = h.write(&cmd).ok()?;
                // hidapi/windows-native returns zero for a synchronous success.
                if n != 0 && n < cmd.len() {
                    return None;
                }
            } else {
                let mut packet = [0u8; 20];
                packet[..7].copy_from_slice(&cmd);
                packet[0] = 0x11;
                let n = self.long.as_ref()?.write(&packet).ok()?;
                if n != 0 && n < packet.len() {
                    return None;
                }
            }
            let end = (Instant::now() + COMMAND_TIMEOUT).min(self.end);
            let mut buf = [0u8; 64];
            let mut short = self.short.as_ref();
            let mut long = self.long.as_ref();
            while let Some(left) = end.checked_duration_since(Instant::now()) {
                if left.is_zero() || (short.is_none() && long.is_none()) {
                    break;
                }
                // Usually replies arrive on long, even for a short request. Do
                // not let a missing/inaccessible read path mask the healthy one.
                let wait = left.as_millis().clamp(1, 16) as i32;
                let short_timeout = if long.is_some() { 0 } else { wait };
                for (port, timeout) in [(&mut short, short_timeout), (&mut long, wait)] {
                    let Some(handle) = port.as_ref() else { continue };
                    let Ok(n) = handle.read_timeout(&mut buf, timeout) else {
                        *port = None;
                        continue;
                    };
                    match classify_reply(&cmd, &buf[..n]) {
                        Reply::Ignore => {}
                        Reply::Error => return None,
                        Reply::Data(p) => return Some(p.to_vec()),
                    }
                }
            }
            None
        }
    }

    /// A new off-UI-thread snapshot. A disconnected or unreachable mouse does not
    /// create a ring; failure here cannot replace/discard Windows Bluetooth data.
    pub fn batteries() -> Vec<Bluetooth> {
        let end = Instant::now() + SCAN_TIMEOUT;
        let Ok(api) = HidApi::new() else { return vec![] };
        let mut receivers = BTreeMap::<String, Collections>::new();
        for info in api.device_list() {
            if (info.vendor_id(), info.product_id()) != USB_ID || !matches!(info.usage_page(), 0xff00 | 0xff43) || !matches!(info.usage(), 1 | 2) {
                continue;
            }
            let Ok(path) = info.path().to_str() else { continue };
            let Some(key) = receiver_key(path) else { continue };
            let ports = receivers.entry(key).or_default();
            if info.usage() == 1 {
                ports.short.get_or_insert(info);
            } else {
                ports.long.get_or_insert(info);
            }
        }
        let mut mice = Vec::new();
        for ports in receivers.into_values() {
            if Instant::now() >= end {
                break;
            }
            let transport = Transport { short: ports.short.and_then(|info| info.open_device(&api).ok()), long: ports.long.and_then(|info| info.open_device(&api).ok()), end };
            if transport.short.is_none() && transport.long.is_none() {
                continue;
            }
            // On its bundled receiver DEX uses slot 1. A second paired device can
            // occupy slot 2; do not probe all six Unifying slots on each update.
            for slot in [1, 2] {
                if let Some((name, percent, charging)) = query_mouse(|feature, function, arg| transport.get(slot, feature, function, arg)) {
                    mice.push(Bluetooth { name, connected: true, kind: DeviceKind::Mouse, battery: Some(percent), charging, ..Default::default() });
                }
            }
        }
        mice
    }
}

#[cfg(test)]
#[path = "logitech_battery_tests.rs"]
mod tests;
