//! Direct 2.4 GHz / USB HID battery polling without an external daemon.
// Protocols and report layouts ported from BatteryHub v1.1.5 (GPL-3.0, Copyright (C) BatteryHub contributors):
// src/drivers/kysona.cpp, src/drivers/atk_keyboard.cpp and src/hid.cpp
// (https://github.com/krisgfx9/Wireless-Device-Battery-Monitor). Used under GPL-3.0, compatible with Smooth.

use smooth_core::bluetooth::{atkkb_battery, atkkb_request, kysona_reply_is, kysona_request, Bluetooth, DeviceKind, PERIPHERAL_MARK};
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::*;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct DevSet(HDEVINFO);
impl Drop for DevSet {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }
}

#[derive(Clone, Debug)]
struct HidColl {
    path: Vec<u16>,
    vid: u16,
    pid: u16,
    mi: i32,
    page: u16,
    usage: u16,
    in_len: u16,
    out_len: u16,
    feat_len: u16,
    product: String,
}

fn read_wstr(ptr: *const u16, max: usize) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0;
    while len < max && unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) }).trim_end().to_string()
}

fn hex_at(path_lower: &str, tag: &str, digits: usize) -> u32 {
    if let Some(pos) = path_lower.find(tag) {
        let start = pos + tag.len();
        let hex: String = path_lower[start..].chars().take(digits).collect();
        u32::from_str_radix(&hex, 16).unwrap_or(0)
    } else {
        0
    }
}

fn enum_hid() -> Vec<HidColl> {
    let mut out = Vec::new();
    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(di) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else { return out };
        let di = DevSet(di);
        for index in 0..4096u32 {
            let mut ifd = SP_DEVICE_INTERFACE_DATA { cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(di.0, None, &guid, index, &mut ifd).is_err() {
                break;
            }
            let mut need = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(di.0, &ifd, None, 0, Some(&mut need), None);
            if (need as usize) < std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() {
                continue;
            }
            let mut buf = vec![0u64; (need as usize).div_ceil(8).max(2)];
            let det = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*det).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let mut info = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiGetDeviceInterfaceDetailW(di.0, &ifd, Some(det), need, None, Some(&mut info)).is_err() {
                continue;
            }
            let path_ptr = std::ptr::addr_of!((*det).DevicePath) as *const u16;
            if path_ptr.is_null() || *path_ptr == 0 {
                continue;
            }
            let path_str = PWSTR(path_ptr as *mut u16).to_string().unwrap_or_default();
            if path_str.is_empty() {
                continue;
            }
            let path_w: Vec<u16> = path_str.encode_utf16().chain(std::iter::once(0)).collect();
            let lower = path_str.to_lowercase();
            if lower.contains("{00001124-0000-1000-8000-00805f9b34fb}") || lower.contains("{00001812-0000-1000-8000-00805f9b34fb}") {
                continue;
            }
            let mut vid = hex_at(&lower, "vid_", 4) as u16;
            let mut pid = hex_at(&lower, "pid_", 4) as u16;
            let mi = if lower.contains("&mi_") { hex_at(&lower, "&mi_", 4) as i32 } else { -1 };
            let Ok(hraw) = CreateFileW(PCWSTR(path_w.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else { continue };
            let h = Handle(hraw);
            let mut attr = HIDD_ATTRIBUTES { Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
            if HidD_GetAttributes(h.0, &mut attr) {
                vid = attr.VendorID;
                pid = attr.ProductID;
            }
            let mut caps = HIDP_CAPS::default();
            let mut got_caps = false;
            let mut pp: PHIDP_PREPARSED_DATA = std::mem::zeroed();
            if HidD_GetPreparsedData(h.0, &mut pp) {
                got_caps = HidP_GetCaps(pp, &mut caps).0 >= 0;
                let _ = HidD_FreePreparsedData(pp);
            }
            if !got_caps {
                continue;
            }
            let mut name_buf = [0u16; 128];
            let product =
                if HidD_GetProductString(h.0, name_buf.as_mut_ptr() as *mut _, (std::mem::size_of_val(&name_buf) - 2) as u32) { read_wstr(name_buf.as_ptr(), name_buf.len()) } else { String::new() };
            out.push(HidColl {
                path: path_w,
                vid,
                pid,
                mi,
                page: caps.UsagePage,
                usage: caps.Usage,
                in_len: caps.InputReportByteLength,
                out_len: caps.OutputReportByteLength,
                feat_len: caps.FeatureReportByteLength,
                product,
            });
        }
    }
    out
}

struct HidDev {
    h: Handle,
    in_len: u16,
    out_len: u16,
}

impl HidDev {
    fn open(c: &HidColl) -> Option<HidDev> {
        unsafe {
            let h = CreateFileW(PCWSTR(c.path.as_ptr()), 0xC0000000u32, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?;
            Some(HidDev { h: Handle(h), in_len: c.in_len, out_len: c.out_len })
        }
    }
    fn flush(&self) {
        unsafe {
            let _ = HidD_FlushQueue(self.h.0);
        }
    }
    fn write(&self, data: &[u8], timeout_ms: u32) -> bool {
        if self.out_len == 0 || data.is_empty() {
            return false;
        }
        unsafe {
            let mut buf = vec![0u8; self.out_len as usize];
            let n = data.len().min(buf.len());
            buf[..n].copy_from_slice(&data[..n]);
            let Ok(ev) = CreateEventW(None, true, false, PCWSTR::null()) else { return false };
            let ev = Handle(ev);
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = ev.0;
            let started = WriteFile(self.h.0, Some(&buf), None, Some(&mut ov)).is_ok() || GetLastError().0 == ERROR_IO_PENDING.0;
            let mut done = false;
            if started {
                if WaitForSingleObject(ev.0, timeout_ms) == WAIT_OBJECT_0 {
                    let mut got = 0u32;
                    done = GetOverlappedResult(self.h.0, &ov, &mut got, false).is_ok();
                } else {
                    let _ = CancelIo(self.h.0);
                    let mut got = 0u32;
                    let _ = GetOverlappedResult(self.h.0, &ov, &mut got, true);
                }
            }
            done
        }
    }
    fn read(&self, timeout_ms: u32) -> Option<Vec<u8>> {
        if self.in_len == 0 || timeout_ms == 0 {
            return None;
        }
        unsafe {
            let mut tmp = vec![0u8; self.in_len as usize];
            let Ok(ev) = CreateEventW(None, true, false, PCWSTR::null()) else { return None };
            let ev = Handle(ev);
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = ev.0;
            let started = ReadFile(self.h.0, Some(&mut tmp), None, Some(&mut ov)).is_ok() || GetLastError().0 == ERROR_IO_PENDING.0;
            let mut done = false;
            let mut got = 0u32;
            if started {
                if WaitForSingleObject(ev.0, timeout_ms) == WAIT_OBJECT_0 {
                    done = GetOverlappedResult(self.h.0, &ov, &mut got, false).is_ok();
                } else {
                    let _ = CancelIo(self.h.0);
                    done = GetOverlappedResult(self.h.0, &ov, &mut got, true).is_ok();
                }
            }
            if !done || got == 0 {
                return None;
            }
            let off = if tmp[0] == 0 { 1 } else { 0 };
            if (got as usize) <= off {
                return None;
            }
            Some(tmp[off..got as usize].to_vec())
        }
    }
}

fn kysona_query(d: &HidDev, cmd: u8) -> Option<Vec<u8>> {
    let req = kysona_request(cmd);
    d.flush();
    if !d.write(&req, 500) {
        return None;
    }
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let r = d.read(left.as_millis().max(1) as u32)?;
        if kysona_reply_is(cmd, &r) {
            return Some(r);
        }
    }
}

const NOT_COMPX: &[u32] = &[
    0x33e40017u32,
    0x33e42708u32,
    0x33e42717u32,
    0x33e43508u32,
    0x33e43517u32,
    0x33e43608u32,
    0x33e43617u32,
    0x33e43708u32,
    0x33e43717u32,
    0x33e43808u32,
    0x33e43817u32,
    0x33e43908u32,
    0x33e43917u32,
    0x33e45308u32,
    0x33e45317u32,
    0x33e45403u32,
    0x33e45404u32,
    0x33e45407u32,
    0x33e45408u32,
    0x33e45417u32,
    0x33e45608u32,
    0x33e45617u32,
    0x33e45703u32,
    0x33e45704u32,
    0x33e45707u32,
    0x33e45708u32,
    0x33e45717u32,
    0x33e45803u32,
    0x33e45804u32,
    0x33e45807u32,
    0x33e45808u32,
    0x33e45817u32,
    0x33e45903u32,
    0x33e45904u32,
    0x33e45907u32,
    0x33e45908u32,
    0x33e45917u32,
    0x33e46808u32,
    0x33e46817u32,
    0x33e47203u32,
    0x33e47204u32,
    0x33e47704u32,
    0x33e47708u32,
    0x33e47713u32,
    0x33e47717u32,
    0x33e47904u32,
    0x33e47908u32,
    0x33e47913u32,
    0x33e47917u32,
    0x33e4ffffu32,
    0x3554fa09u32,
    0x35bba009u32,
    0x35bba209u32,
    0x37102402u32,
    0x37102403u32,
    0x37102404u32,
    0x37102407u32,
    0x37102408u32,
    0x37102502u32,
    0x37102503u32,
    0x37102504u32,
    0x37102506u32,
    0x37102507u32,
    0x37108601u32,
    0x3710f003u32,
    0x373b1028u32,
    0x373b1029u32,
    0x373b10d8u32,
    0x373b10ecu32,
    0x373b10f0u32,
    0x373b10f1u32,
    0x373b112du32,
    0x373b1147u32,
    0x373b1148u32,
    0x373b1154u32,
    0x373b1155u32,
    0x373b1178u32,
    0x373b1196u32,
    0x373b11cau32,
    0x373b11cbu32,
    0x373b11dbu32,
    0x373b11dcu32,
    0x373b1203u32,
    0x373b1204u32,
    0x373b120cu32,
    0x373b1211u32,
    0x373b1213u32,
    0x373b1214u32,
    0x373b1215u32,
    0x373b1216u32,
    0x373b1222u32,
    0x373b1223u32,
    0x373b1224u32,
    0x373b123au32,
    0x373b124cu32,
    0x373b124du32,
    0x373b124fu32,
    0x373b1251u32,
    0x373b1261u32,
    0x373b1262u32,
    0x373b1263u32,
    0x373b1264u32,
    0x373b1268u32,
    0x373b127bu32,
    0x373b1287u32,
    0x373b1288u32,
    0x373b128fu32,
    0x373b1290u32,
    0x373b1291u32,
    0x373b1299u32,
    0x373b129au32,
    0x373b129eu32,
    0x373b129fu32,
    0x373b12a3u32,
    0x373b12b1u32,
    0x373b12cdu32,
    0x373b12ceu32,
    0x373b12d0u32,
    0x373b12d1u32,
    0x373b12d2u32,
    0x373b12d3u32,
    0x373b12d4u32,
    0x373b12d5u32,
    0x373b12d6u32,
    0x373b12d8u32,
    0x373b12d9u32,
    0x373b12dcu32,
    0x373b12deu32,
    0x373b12e1u32,
    0x373b12e3u32,
    0x373b12eau32,
    0x373b12ecu32,
    0x373b12f1u32,
    0x373b12f5u32,
    0x373b1300u32,
    0x373b1301u32,
    0x373b1302u32,
    0x373b1304u32,
    0x373b1305u32,
    0x373b1306u32,
    0x373b1307u32,
    0x373b1308u32,
    0x373b130bu32,
    0x373b130eu32,
    0x373b130fu32,
    0x373b1310u32,
    0x373b1311u32,
    0x373b1312u32,
    0x373b1314u32,
    0x373b1315u32,
    0x373b1324u32,
    0x373b1331u32,
    0x373b1332u32,
    0x373b1337u32,
    0x373b1338u32,
    0x373b133cu32,
    0x373b133du32,
    0x373b133eu32,
    0x373b133fu32,
    0x373b1343u32,
    0x373b1344u32,
    0x373b1345u32,
    0x373b1346u32,
    0x373b1347u32,
    0x373b1348u32,
    0x373b134bu32,
    0x373b134cu32,
    0x373b134du32,
    0x373b134eu32,
    0x373b134fu32,
    0x373b1350u32,
    0x373b1357u32,
    0x373b135bu32,
    0x373b135cu32,
    0x373b135du32,
    0x373b135eu32,
    0x373b1366u32,
    0x373b1367u32,
    0x373b1368u32,
    0x373b1369u32,
    0x373b1371u32,
    0x373b1374u32,
    0x373b1375u32,
    0x373b2151u32,
    0x373b2152u32,
    0x373b215eu32,
    0x37700136u32,
    0x37700194u32,
    0x37700300u32,
    0x3770f101u32,
    0x3770f301u32,
];

fn is_not_compx(vid: u16, pid: u16) -> bool {
    let key = ((vid as u32) << 16) | (pid as u32);
    NOT_COMPX.binary_search(&key).is_ok()
}

struct R1Link {
    rx_vid: u16,
    rx_pid: u16,
    tx_vid: u16,
    tx_pid: u16,
}
const R1_LINKS: &[R1Link] = &[
    R1Link { rx_vid: 0x3554, rx_pid: 0xF58A, tx_vid: 0x3554, tx_pid: 0xF58C },
    R1Link { rx_vid: 0x3554, rx_pid: 0xF58A, tx_vid: 0x373B, tx_pid: 0x1272 },
    R1Link { rx_vid: 0x373B, rx_pid: 0x1085, tx_vid: 0x3554, tx_pid: 0xF58F },
    R1Link { rx_vid: 0x3554, rx_pid: 0xF505, tx_vid: 0x3554, tx_pid: 0xF506 },
];

fn key_ids(vid: u16, pid: u16) -> (u16, u16) {
    if vid == 0x3554 && (pid == 0xFB43 || pid == 0xFB44) {
        return (0x3554, 0xFB44);
    }
    for l in R1_LINKS {
        if (vid == l.rx_vid && pid == l.rx_pid) || (vid == l.tx_vid && pid == l.tx_pid) {
            return (l.rx_vid, l.rx_pid);
        }
    }
    (vid, pid)
}

fn clean_mouse_name(name: &str, vid: u16, pid: u16) -> String {
    if vid == 0x3554 && (pid == 0xF55D || pid == 0xF5D5 || pid == 0xF55E) {
        return "Redragon wireless mouse".into();
    }
    for l in R1_LINKS {
        if (vid == l.rx_vid && pid == l.rx_pid) || (vid == l.tx_vid && pid == l.tx_pid) {
            return "VXE Dragonfly R1".into();
        }
    }
    if vid == 0x3554 && pid == 0xF58E {
        return "VXE Dragonfly R1".into();
    }
    let mut n = name.trim().to_string();
    for suffix in [" Dongle", " Receiver", " 2.4G", " Wireless Receiver"] {
        if n.ends_with(suffix) && n.len() > suffix.len() {
            n.truncate(n.len() - suffix.len());
        }
    }
    if vid == 0x3770 {
        return "Hitscan Hyperlight".into();
    }
    if n.is_empty() {
        if vid == 0x373B {
            "ATK wireless mouse".into()
        } else {
            "Wireless mouse".into()
        }
    } else {
        n
    }
}

fn is_io_mouse_fb40(colls: &[HidColl]) -> bool {
    let mouse = colls.iter().any(|c| c.vid == 0x3554 && c.pid == 0xFB40 && c.mi == 1 && c.page == 0xFF02 && c.usage == 0x0002 && c.in_len == 17 && c.out_len == 17);
    let feature = colls.iter().any(|c| c.vid == 0x3554 && c.pid == 0xFB40 && c.mi == 1 && c.page == 0xFF04 && c.usage == 0x0002 && c.feat_len == 8 && c.in_len == 0 && c.out_len == 0);
    mouse && feature
}

fn fnv1a_64(text: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn container_for(key: &str) -> u128 {
    PERIPHERAL_MARK | u128::from(fnv1a_64(key))
}

const GRACE_SECS: u64 = 24 * 3600;

fn cache_path() -> std::path::PathBuf {
    crate::util::data_dir().join("hid_battery_cache.tsv")
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn load_cache() -> std::collections::HashMap<String, (u8, u64)> {
    let mut map = std::collections::HashMap::new();
    if let Ok(text) = std::fs::read_to_string(cache_path()) {
        for line in text.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() == 3 {
                if let (Ok(p), Ok(t)) = (parts[1].parse::<u8>(), parts[2].parse::<u64>()) {
                    if p <= 100 {
                        map.insert(parts[0].to_string(), (p, t));
                    }
                }
            }
        }
    }
    map
}

fn save_cache(map: &std::collections::HashMap<String, (u8, u64)>) {
    let mut text = String::new();
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    for k in keys {
        let (p, t) = map[k];
        text.push_str(&format!("{k}\t{p}\t{t}\n"));
    }
    let _ = std::fs::write(cache_path(), text);
}

fn poll_kysona_mice(colls: &[HidColl], capture: bool) -> Vec<Bluetooth> {
    let mut out: Vec<Bluetooth> = Vec::new();
    let mut seen_keys = HashSet::new();
    let mut seen_names: Vec<String> = Vec::new();
    let mut cache = load_cache();
    let mut dirty = false;
    let now_unix = unix_now();
    for vendor in [0x3554u16, 0x373B, 0x3770, 0x33E4, 0x3710, 0x35BB, 0x379A] {
        let mut pids: Vec<u16> = Vec::new();
        for c in colls.iter().filter(|c| c.vid == vendor) {
            if !pids.contains(&c.pid) {
                pids.push(c.pid);
            }
        }
        for pid in pids {
            if vendor == 0x379A && pid != 0x3328 && pid != 0x0CEC && pid != 0x3319 {
                continue;
            }
            if is_not_compx(vendor, pid) && !capture {
                continue;
            }
            if vendor == 0x3554 && (pid == 0xFA09 || (pid == 0xFB40 && !is_io_mouse_fb40(colls))) {
                continue;
            }
            if vendor == 0x35BB && !matches!(pid, 0xD3FA..=0xD3FD) {
                continue;
            }
            let mut list: Vec<&HidColl> =
                colls.iter().filter(|c| c.vid == vendor && c.pid == pid && ((c.out_len == 17 && c.in_len == 17) || (c.page >= 0xFF00 && c.out_len >= 17 && c.in_len >= 17))).collect();
            list.sort_by_key(|c| if c.page == 0xFF02 && c.usage == 0x0002 { 0 } else { 1 });
            for c in list {
                let Some(d) = HidDev::open(c) else { continue };
                // Try battery (0x04) directly, and also after an online-status (0x03) ping: some ATK receivers
                // only answer the battery report right after a status handshake, or report online=0 while asleep.
                let online = kysona_query(&d, 0x03).is_some();
                let mut fresh: Option<u8> = None;
                if let Some(r) = kysona_query(&d, 0x04) {
                    if let Some(&pct) = r.get(6) {
                        if pct <= 100 {
                            fresh = Some(pct);
                        }
                    }
                }
                let (kvid, kpid) = key_ids(vendor, pid);
                let uniq = format!("kysona:{kvid:04X}:{kpid:04X}");
                if seen_keys.contains(&uniq) {
                    break;
                }
                let chosen = match fresh {
                    Some(p) => {
                        cache.insert(uniq.clone(), (p, now_unix));
                        dirty = true;
                        Some(p)
                    }
                    None => cache.get(&uniq).filter(|(_, at)| now_unix.saturating_sub(*at) < GRACE_SECS).map(|(p, _)| *p),
                };
                if let Some(batt) = chosen {
                    let name = clean_mouse_name(&c.product, vendor, pid);
                    if seen_names.contains(&name) {
                        break;
                    }
                    seen_names.push(name.clone());
                    seen_keys.insert(uniq.clone());
                    let _ = online;
                    out.push(Bluetooth { name, connected: true, battery: Some(batt), kind: DeviceKind::Mouse, container: container_for(&uniq), audio: false });
                }
                break;
            }
        }
    }
    if dirty {
        save_cache(&cache);
    }
    out
}
// Evision keyboard model table (product string, vgn mode) from BatteryHub atk_keyboard.cpp.
const KB_MODELS: &[(&str, bool)] = &[
    ("ATK V75X 2.4G Dongle", false),
    ("ATK V75X", false),
    ("VGN S99 2.4G Dongle", true),
    ("VGN S99", true),
    ("VGN V98pro V2 2.4G Dongle", true),
    ("VGN V98pro V2", true),
    ("VGN V98 PRO 2.4G Dongle", true),
    ("VGN V98pro", true),
    ("VGN N75 PRO 2.4G Dongle", true),
    ("VGN N75 PRO", true),
    ("VGN VXE75 V2 2.4G Dongle", true),
    ("VGN VXE75 V2", true),
    ("VGN VXE75 2.4G Dongle", true),
    ("VGN VXE75", true),
    ("VXE V87 2.4G Dongle", true),
    ("VXE V87", true),
    ("VXE V87 RGB", true),
    ("Wireless Gaming Keyboard", false),
    ("Rainy 75", false),
];

fn kb_model(product: &str) -> Option<(&'static str, bool)> {
    let p = product.trim_end_matches(' ');
    KB_MODELS.iter().find(|(m, _)| m.eq_ignore_ascii_case(p)).map(|&(name, vgn)| (name, vgn))
}

fn kb_short_name(product: &str) -> String {
    let p = product.trim_end_matches(' ');
    let suffix = " 2.4G Dongle";
    if p.len() > suffix.len() && p[p.len() - suffix.len()..].eq_ignore_ascii_case(suffix) {
        p[..p.len() - suffix.len()].to_string()
    } else {
        p.to_string()
    }
}

struct KbState {
    seq: u16,
    next_ask: Option<Instant>,
    last_percent: Option<u8>,
}

fn kb_state() -> &'static Mutex<KbState> {
    static S: OnceLock<Mutex<KbState>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(KbState { seq: 0, next_ask: None, last_percent: None }))
}

fn poll_keyboards(colls: &[HidColl]) -> Vec<Bluetooth> {
    // Cable (320F:5055) wins over 2.4G receiver (320F:5088).
    for (pid, cable) in [(0x5055u16, true), (0x5088u16, false)] {
        for c in colls.iter().filter(|c| c.vid == 0x320F && c.pid == pid && c.page == 0xFF1C && c.usage == 0x0092) {
            let Some((prod_model, vgn)) = kb_model(&c.product) else { continue };
            let name = kb_short_name(prod_model);
            let mut st = kb_state().lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let ask = cable || st.next_ask.is_none_or(|t| now >= t);
            let mut fresh_percent: Option<u8> = None;
            if ask {
                st.seq = (st.seq % 0xFFFF) + 1;
                let seq = st.seq;
                if let Some(d) = HidDev::open(c) {
                    d.flush();
                    let req = atkkb_request(seq, vgn);
                    if d.write(&req, 500) {
                        let deadline = now + Duration::from_millis(2500);
                        while Instant::now() < deadline {
                            let left = deadline.saturating_duration_since(Instant::now());
                            if left.is_zero() {
                                break;
                            }
                            let slice_ms = left.as_millis().clamp(1, 200) as u32;
                            if let Some(r) = d.read(slice_ms) {
                                if let Some(p) = atkkb_battery(seq, &r) {
                                    fresh_percent = Some(p);
                                    break;
                                }
                            }
                        }
                    }
                }
                if let Some(p) = fresh_percent {
                    st.last_percent = Some(p);
                    st.next_ask = Some(now + Duration::from_secs(600));
                } else {
                    st.next_ask = Some(now + if st.last_percent.is_some() { Duration::from_secs(600) } else { Duration::from_secs(30) });
                }
            }
            let battery = fresh_percent.or(st.last_percent);
            return vec![Bluetooth { name, connected: true, battery, kind: DeviceKind::Keyboard, container: container_for("atk_keyboard:5088"), audio: false }];
        }
    }
    Vec::new()
}

/// Polls 2.4G mice (Kysona / Compx family) and Evision keyboards over USB HID.
/// Runs on a worker thread because HID transactions block with timeouts.
pub fn poll() -> Vec<Bluetooth> {
    let capture = capture_active();
    let colls = enum_hid();
    let mut out = poll_kysona_mice(&colls, capture);
    out.extend(poll_keyboards(&colls));
    out
}

static CAPTURE_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CAPTURE_WAKE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn cap_now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Start a 30-second capture window for new peripherals.
pub fn start_capture() {
    CAPTURE_UNTIL.store(cap_now_ms() + 30_000, std::sync::atomic::Ordering::Relaxed);
    CAPTURE_WAKE.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn capture_active() -> bool {
    cap_now_ms() < CAPTURE_UNTIL.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn wake() {
    CAPTURE_WAKE.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn take_capture_wake() -> bool {
    CAPTURE_WAKE.swap(false, std::sync::atomic::Ordering::Relaxed)
}
