use windows::core::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

#[derive(Clone, Debug)]
pub struct Coll {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub page: u16,
    pub usage: u16,
    pub input: u16,
    pub output: u16,
    pub feature: u16,
    pub product: String,
}

pub fn list() -> Vec<Coll> {
    unsafe {
        let guid = HidD_GetHidGuid();
        let di = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        let Ok(di) = di else { return vec![] };
        let mut out = vec![];
        for i in 0.. {
            let mut ifd = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(di, None, &guid, i, &mut ifd).is_err() {
                break;
            }
            let mut need = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(di, &ifd, None, 0, Some(&mut need), None);
            if need < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
                continue;
            }
            let mut buf = vec![0u8; need as usize];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(di, &ifd, Some(detail), need, None, None).is_err() {
                continue;
            }
            let path = PCWSTR((*detail).DevicePath.as_ptr()).to_string().unwrap_or_default();
            if path.is_empty() {
                continue;
            }
            if let Some(c) = open_info(&path) {
                out.push(c);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(di);
        out
    }
}

fn open_info(path: &str) -> Option<Coll> {
    unsafe {
        let h = CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
        let mut attr = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
        let mut vid = 0;
        let mut pid = 0;
        if HidD_GetAttributes(h, &mut attr) {
            vid = attr.VendorID;
            pid = attr.ProductID;
        }
        let mut product = [0u16; 128];
        let name = if HidD_GetProductString(h, product.as_mut_ptr() as _, (product.len() * 2) as u32) { crate::util::text(&product) } else { String::new() };
        let mut data = PHIDP_PREPARSED_DATA::default();
        let caps = if HidD_GetPreparsedData(h, &mut data) {
            let mut caps = HIDP_CAPS::default();
            let ok = HidP_GetCaps(data, &mut caps).is_ok();
            let _ = HidD_FreePreparsedData(data);
            ok.then_some(caps)
        } else {
            None
        };
        let _ = CloseHandle(h);
        let caps = caps?;
        Some(Coll {
            path: path.into(),
            vid,
            pid,
            page: caps.UsagePage,
            usage: caps.Usage,
            input: caps.InputReportByteLength,
            output: caps.OutputReportByteLength,
            feature: caps.FeatureReportByteLength,
            product: name,
        })
    }
}

pub struct Dev {
    h: HANDLE,
    event: HANDLE,
}

impl Dev {
    pub fn open(path: &str, write: bool) -> Option<Dev> {
        unsafe {
            let access = if write { GENERIC_READ.0 | GENERIC_WRITE.0 } else { GENERIC_READ.0 };
            let h = CreateFileW(&HSTRING::from(path), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None)
                .or_else(|_| CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None))
                .ok()?;
            // Closed with the rest when there is no event.
            let mut dev = Dev { h, event: HANDLE::default() };
            dev.event = CreateEventW(None, true, false, PCWSTR::null()).ok()?;
            Some(dev)
        }
    }
    pub fn feature_only(path: &str) -> Option<Dev> {
        unsafe {
            let h = CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
            Some(Dev { h, event: HANDLE::default() })
        }
    }
    pub fn get_feature(&self, report: &mut [u8]) -> bool {
        unsafe { HidD_GetFeature(self.h, report.as_mut_ptr() as _, report.len() as u32) }
    }
    pub fn set_feature(&self, report: &[u8]) -> bool {
        unsafe { HidD_SetFeature(self.h, report.as_ptr() as _, report.len() as u32) }
    }
    pub fn get_input(&self, report: &mut [u8]) -> bool {
        unsafe { HidD_GetInputReport(self.h, report.as_mut_ptr() as _, report.len() as u32) }
    }
    pub fn write(&self, data: &[u8]) -> bool {
        self.io(true, data.as_ptr() as _, data.len() as u32, 200).is_some()
    }
    pub fn read(&self, buf: &mut [u8], ms: u32) -> Option<usize> {
        self.io(false, buf.as_mut_ptr() as _, buf.len() as u32, ms)
    }
    fn io(&self, write: bool, ptr: *mut core::ffi::c_void, len: u32, ms: u32) -> Option<usize> {
        unsafe {
            if self.event.is_invalid() {
                return None;
            }
            let _ = ResetEvent(self.event);
            let mut ov = OVERLAPPED { hEvent: self.event, ..Default::default() };
            let mut n = 0u32;
            let started = if write {
                WriteFile(self.h, Some(std::slice::from_raw_parts(ptr as *const u8, len as usize)), Some(&mut n), Some(&mut ov))
            } else {
                ReadFile(self.h, Some(std::slice::from_raw_parts_mut(ptr as *mut u8, len as usize)), Some(&mut n), Some(&mut ov))
            };
            if started.is_err() && GetLastError() != ERROR_IO_PENDING {
                return None;
            }
            if WaitForSingleObject(self.event, ms) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.h, Some(&ov));
            }
            // Windows writes to `ov` and the buffer until the request is over, also when it was cancelled. Only then may they go.
            GetOverlappedResult(self.h, &ov, &mut n, true).ok()?;
            Some(n as usize)
        }
    }
    pub fn preparsed<T>(&self, f: impl FnOnce(PHIDP_PREPARSED_DATA) -> T) -> Option<T> {
        unsafe {
            let mut data = PHIDP_PREPARSED_DATA::default();
            if !HidD_GetPreparsedData(self.h, &mut data) {
                return None;
            }
            let out = f(data);
            let _ = HidD_FreePreparsedData(data);
            Some(out)
        }
    }
}

impl Drop for Dev {
    fn drop(&mut self) {
        unsafe {
            if !self.h.is_invalid() {
                let _ = CloseHandle(self.h);
            }
            if !self.event.is_invalid() {
                let _ = CloseHandle(self.event);
            }
        }
    }
}

pub fn battery_usage(dev: &Dev, vid: u16, input: u16, feature: u16) -> Option<(u8, bool)> {
    dev.preparsed(|data| unsafe {
        for (kind, len) in [(HidP_Feature, feature), (HidP_Input, input)] {
            if len == 0 {
                continue;
            }
            let mut n = 0u16;
            let _ = HidP_GetValueCaps(kind, std::ptr::null_mut(), &mut n, data);
            if n == 0 {
                continue;
            }
            let mut caps = vec![HIDP_VALUE_CAPS::default(); n as usize];
            if HidP_GetValueCaps(kind, caps.as_mut_ptr(), &mut n, data).0 != 0 {
                continue;
            }
            for v in caps.iter().take(n as usize) {
                let usage = if v.IsRange { v.Anonymous.Range.UsageMin } else { v.Anonymous.NotRange.Usage };
                let battery = (v.UsagePage == 0x06 && usage == 0x20) || (v.UsagePage == 0x85 && usage == 0x65);
                if !battery {
                    continue;
                }
                let mut buf = vec![0u8; len as usize];
                buf[0] = v.ReportID;
                let got = if kind == HidP_Feature { dev.get_feature(&mut buf) } else { dev.get_input(&mut buf) };
                if !got {
                    continue;
                }
                let mut val = 0u32;
                if HidP_GetUsageValue(kind, v.UsagePage, Some(v.LinkCollection), usage, &mut val, data, &buf).0 != 0 {
                    continue;
                }
                let Some(pct) = smooth_core::cells::scale_hid(vid, val, v.LogicalMin, v.LogicalMax) else { continue };
                let charging = charge(kind, data, &buf);
                if let Some(p) = smooth_core::cells::generic_level(pct, charging) {
                    return Some((p, charging));
                }
            }
        }
        None
    })?
}

fn charge(kind: HIDP_REPORT_TYPE, data: PHIDP_PREPARSED_DATA, buf: &[u8]) -> bool {
    unsafe {
        for usage in [0x44u16, 0x46, 0xD0] {
            let mut val = 0u32;
            if HidP_GetUsageValue(kind, 0x85, None, usage, &mut val, data, buf).0 == 0 && val != 0 {
                return true;
            }
        }
        false
    }
}
