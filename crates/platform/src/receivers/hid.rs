//! HID transport adapted from ferloom/BatteryHub v2.9 src/hid.rs (GPL-3.0-or-later).
//! Restricted to the supported receiver interfaces. No feature commands or input hooks.
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteStatus {
    NotSent,
    Unconfirmed,
    Complete,
}

/// One HID top-level collection.
#[derive(Clone, Debug, Default)]
pub struct HidColl {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub usage_id: u16,
    pub input_len: u16,
    pub output_len: u16,
}

impl HidColl {
    pub fn page(&self) -> u16 {
        self.usage_page
    }
    pub fn usage(&self) -> u16 {
        self.usage_id
    }
    pub fn in_len(&self) -> u16 {
        self.input_len
    }
    pub fn out_len(&self) -> u16 {
        self.output_len
    }
}
fn open_raw(path: &str, access: u32, overlapped: bool) -> Option<HANDLE> {
    let flags = if overlapped { FILE_FLAG_OVERLAPPED } else { FILE_FLAGS_AND_ATTRIBUTES(0) };
    unsafe { CreateFileW(&HSTRING::from(path), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, flags, None).ok().filter(|h| !h.is_invalid()) }
}
pub fn enum_hid() -> Vec<HidColl> {
    let mut out = Vec::new();
    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(di) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else {
            return out;
        };
        let mut ifd = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
        let mut i = 0;
        while SetupDiEnumDeviceInterfaces(di, None, &guid, i, &mut ifd).is_ok() {
            i += 1;
            let mut need = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(di, &ifd, None, 0, Some(&mut need), None);
            if need == 0 {
                continue;
            }
            // u32-aligned buffer for the variable-length detail struct.
            let mut buf = vec![0u32; (need as usize).div_ceil(4)];
            let det = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*det).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(di, &ifd, Some(det), need, None, None).is_err() {
                continue;
            }
            let path_ptr = (*det).DevicePath.as_ptr();
            let path = PCWSTR(path_ptr).to_string().unwrap_or_default();
            let id = path.to_ascii_lowercase();
            if !id.contains("vid_373b&pid_11ff") && !id.contains("vid_24ae&pid_1870") && !id.contains("vid_320f&pid_5088") {
                continue;
            }
            let Some(h) = open_raw(&path, 0, false) else { continue };
            let mut c = HidColl { path, ..Default::default() };
            let mut a = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
            if HidD_GetAttributes(h, &mut a) {
                c.vid = a.VendorID;
                c.pid = a.ProductID;
            }
            let mut pp = PHIDP_PREPARSED_DATA::default();
            if HidD_GetPreparsedData(h, &mut pp) {
                let mut caps = HIDP_CAPS::default();
                let _ = HidP_GetCaps(pp, &mut caps);
                c.usage_page = caps.UsagePage;
                c.usage_id = caps.Usage;
                c.input_len = caps.InputReportByteLength;
                c.output_len = caps.OutputReportByteLength;
                let _ = HidD_FreePreparsedData(pp);
            }
            let _ = CloseHandle(h);
            out.push(c);
        }
        let _ = SetupDiDestroyDeviceInfoList(di);
    }
    out
}

/// An open HID collection. Closed on drop.
pub struct HidDev {
    h: HANDLE,
    overlapped: bool,
    c: HidColl,
}

struct Event(HANDLE);
impl Event {
    fn new() -> Option<Self> {
        unsafe { CreateEventW(None, true, false, PCWSTR::null()).ok().map(Event) }
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
impl HidDev {
    /// Read/write, overlapped.
    pub fn open(c: &HidColl) -> Option<Self> {
        open_raw(&c.path, GENERIC_READ.0 | GENERIC_WRITE.0, true).map(|h| Self { h, overlapped: true, c: c.clone() })
    }
    /// Read only, overlapped: for push-only collections another app may hold.
    pub fn open_read_only(c: &HidColl) -> Option<Self> {
        open_raw(&c.path, GENERIC_READ.0, true).map(|h| Self { h, overlapped: true, c: c.clone() })
    }

    /// Waits for one overlapped operation. On timeout exactly this operation is cancelled
    /// (CancelIoEx with its OVERLAPPED), and the wait for its completion that follows is required:
    /// the buffer and the OVERLAPPED belong to the caller's stack frame, so the kernel must be done
    /// with them before this returns. A cancelled operation ends with ERROR_OPERATION_ABORTED and
    /// gives None; one that completed in the meantime still gives its data.
    fn wait_io(&self, ov: &mut OVERLAPPED, ev: &Event, timeout_ms: u32) -> Option<u32> {
        let mut n = 0u32;
        unsafe {
            if timeout_ms > 0 && WaitForSingleObject(ev.0, timeout_ms) == WAIT_OBJECT_0 {
                return GetOverlappedResult(self.h, ov, &mut n, false).ok().map(|_| n);
            }
            let _ = CancelIoEx(self.h, Some(ov as *const OVERLAPPED));
            match GetOverlappedResult(self.h, ov, &mut n, true) {
                Ok(()) => Some(n),
                Err(e) if e.code() == windows::Win32::Foundation::ERROR_OPERATION_ABORTED.to_hresult() => None,
                Err(_) => None,
            }
        }
    }

    pub fn write(&self, data: &[u8]) -> bool {
        self.write_timeout(data, 500)
    }

    pub fn write_timeout(&self, data: &[u8], timeout_ms: u32) -> bool {
        self.write_status(data, timeout_ms) == WriteStatus::Complete
    }

    /// An overlapped write can reach the device even if its completion is lost or cancelled.
    pub(crate) fn write_status(&self, data: &[u8], timeout_ms: u32) -> WriteStatus {
        let len = self.c.out_len() as usize;
        if !self.overlapped || len == 0 || data.is_empty() {
            return WriteStatus::NotSent;
        }
        let mut buf = vec![0u8; len];
        let n = data.len().min(len);
        buf[..n].copy_from_slice(&data[..n]);
        let Some(ev) = Event::new() else { return WriteStatus::NotSent };
        let mut ov = OVERLAPPED { hEvent: ev.0, ..Default::default() };
        unsafe {
            let r = WriteFile(self.h, Some(&buf), None, Some(&mut ov));
            if r.is_err() && GetLastError() != ERROR_IO_PENDING {
                return WriteStatus::NotSent;
            }
        }
        if self.wait_io(&mut ov, &ev, timeout_ms).is_some() {
            WriteStatus::Complete
        } else {
            WriteStatus::Unconfirmed
        }
    }

    fn strip(tmp: &[u8], got: u32) -> Option<Vec<u8>> {
        if got == 0 {
            return None;
        }
        let off = if tmp[0] == 0 { 1 } else { 0 };
        Some(tmp[off..got as usize].to_vec())
    }

    /// Reads one input report. None on timeout/error.
    pub fn read(&self, timeout_ms: u32) -> Option<Vec<u8>> {
        let r = self.read_raw(timeout_ms)?;
        Self::strip(&r, r.len() as u32)
    }

    /// Like `read`, but keeps a leading zero byte: for handles whose data has no report ID.
    pub fn read_raw(&self, timeout_ms: u32) -> Option<Vec<u8>> {
        let len = self.c.in_len() as usize;
        if !self.overlapped || len == 0 {
            return None;
        }
        let mut tmp = vec![0u8; len];
        let ev = Event::new()?;
        let mut ov = OVERLAPPED { hEvent: ev.0, ..Default::default() };
        unsafe {
            let r = ReadFile(self.h, Some(&mut tmp), None, Some(&mut ov));
            if r.is_err() && GetLastError() != ERROR_IO_PENDING {
                return None;
            }
        }
        let got = self.wait_io(&mut ov, &ev, timeout_ms)?;
        tmp.truncate(got as usize);
        (got > 0).then_some(tmp)
    }
}
impl Drop for HidDev {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.h);
        }
    }
}

pub fn product(c: &HidColl) -> Option<String> {
    let h = open_raw(&c.path, 0, false)?;
    let mut buf = [0u16; 128];
    let ok = unsafe {
        let ok = HidD_GetProductString(h, buf.as_mut_ptr().cast(), 254);
        let _ = CloseHandle(h);
        ok
    };
    ok.then(|| String::from_utf16_lossy(&buf[..buf.iter().position(|x| *x == 0).unwrap_or(buf.len())]).trim().to_owned())
}
