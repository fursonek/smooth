//! Battery levels of 2.4 GHz wireless peripherals read over USB HID.
//!
//! Each supported vendor protocol is queried with overlapped I/O and a short timeout so a sleeping
//! dongle never stalls the network worker thread.
use smooth_core::bluetooth::{Bluetooth, DeviceKind};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

const TIMEOUT_MS: u32 = 150;

/// Connected 2.4 GHz wireless peripherals whose battery percentage can be read right now.
pub fn devices() -> Vec<Bluetooth> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for path in hid_paths() {
        let Some((vid, pid, caps, name)) = inspect(&path) else { continue };
        let key = (vid, pid, name.clone());
        if seen.contains(&key) {
            continue;
        }
        let Some((percent, default_kind)) = query(&path, vid, &caps) else { continue };
        seen.push(key);
        let kind = infer_kind(&name, default_kind);
        let label = if name.is_empty() { format!("2.4G {:04X}:{:04X}", vid, pid) } else { name };
        out.push(Bluetooth { name: label, connected: true, battery: Some(percent), kind, container: 0, audio: false });
    }
    out
}

fn infer_kind(name: &str, fallback: DeviceKind) -> DeviceKind {
    let low = name.to_lowercase();
    if low.contains("mouse") {
        DeviceKind::Mouse
    } else if low.contains("keyboard") || low.contains("kb") || low.contains("n75") || low.contains("v98") {
        DeviceKind::Keyboard
    } else if low.contains("headset") || low.contains("headphone") || low.contains("earbud") || low.contains("earphone") {
        DeviceKind::Headphones
    } else if low.contains("gamepad") || low.contains("controller") {
        DeviceKind::Gamepad
    } else {
        fallback
    }
}

fn hid_paths() -> Vec<Vec<u16>> {
    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(dev_info) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else {
            return vec![];
        };
        let mut paths = Vec::new();
        let mut idx = 0u32;
        loop {
            let mut iface = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(dev_info, None, &guid, idx, &mut iface).is_err() {
                break;
            }
            idx += 1;
            let mut needed = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(dev_info, &iface, None, 0, Some(&mut needed), None);
            if needed <= 4 || needed > 4096 {
                continue;
            }
            let mut buf = vec![0u8; needed as usize];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(dev_info, &iface, Some(detail), needed, None, None).is_ok() {
                let start = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
                let max_u16 = (needed as usize - (start as usize - buf.as_ptr() as usize)) / 2;
                let slice = std::slice::from_raw_parts(start, max_u16);
                let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                let mut w = slice[..len].to_vec();
                w.push(0);
                paths.push(w);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(dev_info);
        paths
    }
}

fn inspect(path: &[u16]) -> Option<(u16, u16, HIDP_CAPS, String)> {
    unsafe {
        let h = CreateFileW(PCWSTR(path.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
        let mut attr = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
        let ok_attr = HidD_GetAttributes(h, &mut attr);
        let mut caps = HIDP_CAPS::default();
        let mut pp = PHIDP_PREPARSED_DATA::default();
        let ok_caps = HidD_GetPreparsedData(h, &mut pp) && {
            let ok = HidP_GetCaps(pp, &mut caps) == HIDP_STATUS_SUCCESS;
            let _ = HidD_FreePreparsedData(pp);
            ok
        };
        let mut name_buf = [0u16; 128];
        let name = if HidD_GetProductString(h, name_buf.as_mut_ptr() as _, (name_buf.len() * 2) as u32) {
            let len = name_buf.iter().position(|&c| c == 0).unwrap_or(name_buf.len());
            OsString::from_wide(&name_buf[..len]).to_string_lossy().trim().to_string()
        } else {
            String::new()
        };
        let _ = CloseHandle(h);
        (ok_attr && ok_caps).then_some((attr.VendorID, attr.ProductID, caps, name))
    }
}

fn query(path: &[u16], vid: u16, caps: &HIDP_CAPS) -> Option<(u8, DeviceKind)> {
    match (vid, caps.UsagePage, caps.Usage, caps.InputReportByteLength, caps.OutputReportByteLength, caps.FeatureReportByteLength) {
        // Evision / Sonix 2.4G receivers (e.g. VGN N75 Pro, V98 Pro)
        (0x320F, 0xFF1C, 0x0092, 64, 64, _) => query_evision(path).map(|p| (p, DeviceKind::Keyboard)),
        // Compx / VXE / ATK 2.4G & Nearlink receivers (e.g. VGN / VXE R1 / ATK mice)
        (0x3554 | 0x373B, 0xFF02, 0x0002, 17, 17, _) => query_compx(path).map(|p| (p, DeviceKind::Mouse)),
        // Compx 2.4G keyboard receivers exposing battery via Feature Report 0x06 on FF04:0002 (e.g. 3554:FA09)
        (0x3554, 0xFF04, 0x0002, _, _, 8) => query_compx_feat(path).map(|p| (p, DeviceKind::Keyboard)),
        // Logitech HID++ 2.0 2.4G receivers (Unifying / Bolt / Lightspeed)
        (0x046D, 0xFF00, 0x0002, 20, 20, _) => query_hidpp(path).map(|p| (p, DeviceKind::Mouse)),
        _ => None,
    }
}

fn exchange(path: &[u16], out: &[u8], in_len: usize) -> Option<Vec<u8>> {
    unsafe {
        let h = CreateFileW(PCWSTR(path.as_ptr()), FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?;
        let ev = CreateEventW(None, true, false, PCWSTR::null()).ok();
        let Some(ev) = ev else {
            let _ = CloseHandle(h);
            return None;
        };
        let mut ov = OVERLAPPED { hEvent: ev, ..Default::default() };
        let mut written = 0u32;
        let w_ok = match WriteFile(h, Some(out), Some(&mut written), Some(&mut ov)) {
            Ok(()) => true,
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                if WaitForSingleObject(ev, TIMEOUT_MS) == WAIT_OBJECT_0 {
                    GetOverlappedResult(h, &ov, &mut written, false).is_ok()
                } else {
                    let _ = CancelIoEx(h, Some(&ov));
                    false
                }
            }
            Err(_) => false,
        };
        let mut resp = None;
        if w_ok {
            let mut buf = vec![0u8; in_len];
            let mut read = 0u32;
            let mut ov_r = OVERLAPPED { hEvent: ev, ..Default::default() };
            let r_ok = match ReadFile(h, Some(&mut buf), Some(&mut read), Some(&mut ov_r)) {
                Ok(()) => true,
                Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                    if WaitForSingleObject(ev, TIMEOUT_MS) == WAIT_OBJECT_0 {
                        GetOverlappedResult(h, &ov_r, &mut read, false).is_ok()
                    } else {
                        let _ = CancelIoEx(h, Some(&ov_r));
                        false
                    }
                }
                Err(_) => false,
            };
            if r_ok && read as usize >= in_len.min(8) {
                resp = Some(buf);
            }
        }
        let _ = CloseHandle(ev);
        let _ = CloseHandle(h);
        resp
    }
}

fn query_evision(path: &[u16]) -> Option<u8> {
    let mut pkt = [0u8; 64];
    pkt[0] = 0x04;
    pkt[1] = 0x1A;
    pkt[2] = 0x00;
    pkt[3] = 0x1A;
    let resp = exchange(path, &pkt, 64)?;
    if resp.first() == Some(&0x04) && resp.get(1) == Some(&0x1A) {
        let pct = *resp.get(8)?;
        if (1..=100).contains(&pct) {
            return Some(pct);
        }
    }
    None
}

fn query_compx(path: &[u16]) -> Option<u8> {
    let mut pkt = [0u8; 17];
    pkt[0] = 0x08;
    pkt[1] = 0x04;
    let sum: u32 = pkt[0..16].iter().map(|&b| b as u32).sum();
    pkt[16] = (0x55u32.wrapping_sub(sum) & 0xFF) as u8;
    let resp = exchange(path, &pkt, 17)?;
    if resp.first() == Some(&0x08) && resp.get(1) == Some(&0x04) {
        let pct = *resp.get(6)?;
        if (1..=100).contains(&pct) {
            return Some(pct);
        }
    }
    None
}

fn query_compx_feat(path: &[u16]) -> Option<u8> {
    unsafe {
        let h = CreateFileW(PCWSTR(path.as_ptr()), FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
        let mut buf = [0u8; 8];
        buf[0] = 0x06;
        let ok = HidD_GetFeature(h, buf.as_mut_ptr() as _, buf.len() as u32);
        let _ = CloseHandle(h);
        if ok && buf[0] == 0x06 && buf[2] != 0 && (1..=100).contains(&buf[3]) {
            Some(buf[3])
        } else {
            None
        }
    }
}

fn query_hidpp(path: &[u16]) -> Option<u8> {
    // Probe device index 1 via HID++ 2.0 IRoot (0x0000) for UnifiedBattery (0x1004) or BatteryStatus (0x1000).
    for feat_id in [0x1004u16, 0x1000u16] {
        let mut req = [0u8; 20];
        req[0] = 0x11;
        req[1] = 0x01;
        req[2] = 0x00;
        req[3] = 0x0F;
        req[4] = (feat_id >> 8) as u8;
        req[5] = (feat_id & 0xFF) as u8;
        let Some(resp) = exchange(path, &req, 20) else { continue };
        let idx = *resp.get(4)?;
        if idx == 0 {
            continue;
        }
        let mut q = [0u8; 20];
        q[0] = 0x11;
        q[1] = 0x01;
        q[2] = idx;
        q[3] = if feat_id == 0x1004 { 0x1F } else { 0x0F };
        let Some(b) = exchange(path, &q, 20) else { continue };
        let pct = *b.get(4)?;
        if (1..=100).contains(&pct) {
            return Some(pct);
        }
    }
    None
}
