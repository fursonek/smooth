//! Peripheral batteries. Run on a worker: a receiver can take a moment to answer.
mod settings;
pub use settings::open_settings;

use smooth_core::batteries::{self, Battery, Receivers};
use smooth_core::bluetooth::DeviceKind;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Devices::Enumeration::DeviceInformation;
use windows::Gaming::Input::RawGameController;
use windows::System::Power::BatteryStatus;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

pub fn read() -> Receivers {
    let mut found = Receivers::default();
    let mut seen = std::collections::HashSet::new();
    // One device can expose several HID collections and a Bluetooth endpoint.
    const CONTAINER: &HSTRING = h!("System.Devices.ContainerId");
    let props: windows_collections::IIterable<HSTRING> = vec![CONTAINER.clone()].into();
    let hid = h!("System.Devices.InterfaceClassGuid:=\"{4D1E55B2-F16F-11CF-88CB-001111000030}\" AND System.Devices.InterfaceEnabled:=System.StructuredQueryType.Boolean#True");
    if let Ok(interfaces) = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(hid, &props).and_then(|op| op.join()) {
        for d in interfaces {
            let container = d.Properties().and_then(|p| p.Lookup(CONTAINER)).and_then(|v| v.cast::<windows::Foundation::IReference<GUID>>()).and_then(|g| g.Value()).map_or(0, |g| g.to_u128());
            if container != 0 && seen.contains(&container) {
                continue;
            }
            if let Some(b) = from_hid(&d, container) {
                seen.insert(container);
                found.hid.push(b);
            }
        }
    }
    // Windows Gaming Input also covers controllers on the Xbox wireless adapter.
    if let Ok(controllers) = RawGameController::RawGameControllers() {
        found.controllers.extend(controllers.into_iter().filter_map(controller));
    }
    found
}

fn controller(d: RawGameController) -> Option<Battery> {
    let report = d.TryGetBatteryReport().ok()?;
    let status = report.Status().ok()?;
    if status == BatteryStatus::NotPresent {
        return None;
    }
    let full = report.FullChargeCapacityInMilliwattHours().ok()?.Value().ok()?;
    let left = report.RemainingCapacityInMilliwattHours().ok()?.Value().ok()?;
    let percent = batteries::percent(left.into(), 0, full)?;
    Some(Battery { name: d.DisplayName().ok()?.to_string(), kind: DeviceKind::Gamepad, container: 0, percent, charging: status == BatteryStatus::Charging })
}

fn open(path: &HSTRING, access: u32) -> Option<Owned<HANDLE>> {
    unsafe { Some(Owned::new(CreateFileW(path, access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?)) }
}

struct Description(PHIDP_PREPARSED_DATA);
impl Drop for Description {
    fn drop(&mut self) {
        unsafe {
            HidD_FreePreparsedData(self.0);
        }
    }
}

fn from_hid(d: &DeviceInformation, container: u128) -> Option<Battery> {
    let path = d.Id().ok()?;
    let h = open(&path, 0)?;
    let mut attr = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
    let mut caps = HIDP_CAPS::default();
    let mut data = PHIDP_PREPARSED_DATA::default();
    let data = unsafe {
        if !HidD_GetAttributes(*h, &mut attr) || !HidD_GetPreparsedData(*h, &mut data) {
            return None;
        }
        let desc = Description(data);
        HidP_GetCaps(data, &mut caps).ok().ok()?;
        desc
    };
    let (page, usage) = (caps.UsagePage, caps.Usage);
    let (kind, (percent, charging)) = match (attr.VendorID, attr.ProductID, page, usage) {
        (0x3837, 0x100b, 0xff01, 1) if caps.FeatureReportByteLength == 65 => (DeviceKind::Mouse, mouse(*h)?),
        (0x3837, 0x6045, 0xff90, 1) if caps.InputReportByteLength == 64 && caps.OutputReportByteLength == 64 => {
            let dev = open(&path, GENERIC_READ.0 | GENERIC_WRITE.0)?;
            (DeviceKind::Headphones, poll_x9(|buf, write, ms| transfer(*dev, buf, write, ms))?)
        }
        (0x054c, 0x0ce6 | 0x0df2, 1, 5) => {
            let dev = open(&path, GENERIC_READ.0)?;
            let mut buf = vec![0; caps.InputReportByteLength as usize];
            let n = transfer(*dev, &mut buf, false, 250)?;
            (DeviceKind::Gamepad, batteries::dualsense(&buf[..n])?)
        }
        (_, _, 0x84 | 0x85, _) => return None, // UPS and system batteries.
        _ => {
            let kind = match (page, usage) {
                (1, 2) => DeviceKind::Mouse,
                (1, 4 | 5) => DeviceKind::Gamepad,
                (1, 6) => DeviceKind::Keyboard,
                (0x0b, _) => DeviceKind::Headphones,
                _ => DeviceKind::Other,
            };
            (kind, standard(*h, data.0, &caps)?)
        }
    };
    let mut name = [0u16; 128];
    let name = if unsafe { HidD_GetProductString(*h, name.as_mut_ptr().cast(), size_of_val(&name) as u32) } { crate::util::text(&name) } else { d.Name().ok()?.to_string() };
    (!name.is_empty()).then_some(Battery { name, kind, container, percent, charging })
}

/// Ask only collections declaring Battery Strength or Relative State of Charge.
fn standard(h: HANDLE, data: PHIDP_PREPARSED_DATA, caps: &HIDP_CAPS) -> Option<(u8, bool)> {
    for (ty, mut count, len) in [(HidP_Feature, caps.NumberFeatureValueCaps, caps.FeatureReportByteLength), (HidP_Input, caps.NumberInputValueCaps, caps.InputReportByteLength)] {
        if count == 0 || len == 0 {
            continue;
        }
        let mut values = vec![HIDP_VALUE_CAPS::default(); count as usize];
        if unsafe { HidP_GetValueCaps(ty, values.as_mut_ptr(), &mut count, data) }.is_err() {
            continue;
        }
        for v in values.iter().take(count as usize) {
            let usage = match v.UsagePage {
                6 => 0x20,
                0x85 => 0x65,
                _ => continue,
            };
            let matches = unsafe {
                if v.IsRange {
                    let r = v.Anonymous.Range;
                    (r.UsageMin..=r.UsageMax).contains(&usage)
                } else {
                    v.Anonymous.NotRange.Usage == usage
                }
            };
            if !matches {
                continue;
            }
            let mut buf = vec![0; len as usize];
            buf[0] = v.ReportID;
            let got = unsafe {
                if ty == HidP_Feature {
                    HidD_GetFeature(h, buf.as_mut_ptr().cast(), len.into())
                } else {
                    HidD_GetInputReport(h, buf.as_mut_ptr().cast(), len.into())
                }
            };
            if !got {
                continue;
            }
            let mut value = 0;
            if unsafe { HidP_GetUsageValue(ty, v.UsagePage, Some(v.LinkCollection), usage, &mut value, data, &buf) }.is_ok() {
                let mut charging = 0;
                let charging = unsafe { HidP_GetUsageValue(ty, 0x85, None, 0x44, &mut charging, data, &buf) }.is_ok() && charging == 1;
                return Some((batteries::percent(value.into(), v.LogicalMin, v.LogicalMax)?, charging));
            }
        }
    }
    None
}

fn mouse(h: HANDLE) -> Option<(u8, bool)> {
    // The A7 receiver needs a fresh device-info request for each read. Some use the long report.
    for id in [0x11, 0x12] {
        let mut req = [0xffu8; 65];
        req[..2].copy_from_slice(&[id, !0x06]);
        if !unsafe { HidD_SetFeature(h, req.as_ptr().cast(), req.len() as u32) } {
            continue;
        }
        std::thread::sleep(Duration::from_millis(120));
        let mut reply = [0; 65];
        reply[0] = id;
        if unsafe { HidD_GetFeature(h, reply.as_mut_ptr().cast(), reply.len() as u32) } {
            if let Some(level) = batteries::a7(&reply) {
                return Some(level);
            }
        }
    }
    None
}

/// The X9 receiver can answer with just 55 65 0A 00 while the radio link comes up.
/// Ask again on the same handle so a late reply still counts. Budget 1.5 s in total.
fn poll_x9(mut io: impl FnMut(&mut [u8], bool, u32) -> Option<usize>) -> Option<(u8, bool)> {
    let start = Instant::now();
    for attempt in 1..=3 {
        let until = start + Duration::from_millis(500 * attempt);
        let remaining = || until.checked_duration_since(Instant::now()).map(|d| d.as_millis() as u32 + 1);
        let mut buf = [0; 64];
        buf[..3].copy_from_slice(&[0x55, 0x65, 1]);
        if io(&mut buf, true, remaining()?.min(250))? != buf.len() {
            return None;
        }
        while let Some(ms) = remaining() {
            let Some(n) = io(&mut buf, false, ms) else { break };
            match batteries::x9(&buf[..n]) {
                batteries::X9::Level(percent, charging) => return Some((percent, charging)),
                batteries::X9::Offline => return None,
                batteries::X9::Ignore => continue,
            }
        }
    }
    None
}

/// A short, bounded HID request. Even after cancellation Windows owns the buffer until completion.
fn transfer(h: HANDLE, buf: &mut [u8], write: bool, ms: u32) -> Option<usize> {
    unsafe {
        let event = Owned::new(CreateEventW(None, true, false, None).ok()?);
        let mut ov = OVERLAPPED { hEvent: *event, ..Default::default() };
        let mut n = 0;
        let result = if write { WriteFile(h, Some(buf), Some(&mut n), Some(&mut ov)) } else { ReadFile(h, Some(buf), Some(&mut n), Some(&mut ov)) };
        if let Err(e) = result {
            if e.code() != ERROR_IO_PENDING.to_hresult() {
                return None;
            }
            if WaitForSingleObject(*event, ms) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(h, Some(&ov));
            }
            GetOverlappedResult(h, &ov, &mut n, true).ok()?;
        }
        Some(n as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(replies: &[Option<[u8; 4]>]) -> (Option<(u8, bool)>, usize) {
        let mut replies = replies.iter();
        let mut requests = 0;
        let level = poll_x9(|buf, write, _| {
            if write {
                requests += 1;
                assert_eq!(&buf[..3], &[0x55, 0x65, 1]);
                assert!(buf[3..].iter().all(|&b| b == 0));
            } else {
                let reply = replies.next()?.as_ref()?;
                buf[..4].copy_from_slice(reply);
            }
            Some(buf.len())
        });
        (level, requests)
    }

    #[test]
    fn x9_accepts_late_answers_and_retries_after_silence() {
        let pending = Some([0x55, 0x65, 0x0a, 0]);
        let live = Some([0x55, 0x65, 0x32, 2]);
        assert_eq!(query(&[pending, live]), (Some((50, false)), 1));
        assert_eq!(query(&[pending, None, live]), (Some((50, false)), 2));
        assert_eq!(query(&[None, None, live]), (Some((50, false)), 3));
        assert_eq!(query(&[pending, None, pending, None, pending]), (None, 3));
        assert_eq!(query(&[Some([0x55, 0x65, 0, 0x1a]), live]), (None, 1));
    }
}
