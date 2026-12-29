//! Batteries of wireless devices that Windows knows nothing about: their receivers answer when asked.
//!
//! Only products in `RECEIVERS` are ever opened, and they are only asked for their state.
use smooth_core::bluetooth::DeviceKind;
use smooth_core::devices::{compx, ultimate2, Answer, Reading};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

struct Product {
    id: &'static str,
    name: &'static str,
    kind: DeviceKind,
    /// Vendor and product, as they stand in the path of the device: the receiver, the cable.
    paths: &'static [&'static str],
    /// The usage page and the usage of the part that answers, and the least length of its reports.
    talks: &'static [(u16, u16)],
    least: u16,
    ask: fn(&Hid) -> Answer,
}

const RECEIVERS: &[Product] = &[
    Product {
        id: "vxe-r1",
        name: "VXE Dragonfly R1",
        kind: DeviceKind::Mouse,
        paths: &["vid_3554&pid_f58a", "vid_3554&pid_f58c", "vid_373b&pid_1272"],
        talks: &[(0xff02, 2)],
        least: 17,
        ask: compx_mouse,
    },
    Product {
        id: "8bitdo-ultimate2",
        name: "8BitDo Ultimate 2",
        kind: DeviceKind::Gamepad,
        paths: &["vid_2dc8&pid_310b", "vid_2dc8&pid_6012", "vid_2dc8&pid_6013"],
        talks: &[(0xff7a, 1), (0xffa0, 1)],
        least: 64,
        ask: ultimate2_pad,
    },
];

/// Ask everything once. Takes up to a second or two if something does not answer.
pub fn read() -> Vec<Reading> {
    let mut out = vec![];
    let paths = interfaces();
    for p in RECEIVERS {
        for which in p.paths {
            let mut parts = paths.iter().filter(|x| x.contains(which)).peekable();
            if parts.peek().is_none() {
                continue;
            }
            let answer = parts.filter_map(|x| Hid::open(x, p)).map(|h| (p.ask)(&h)).find(|a| *a != Answer::Silent).unwrap_or(Answer::Silent);
            out.push(Reading { id: p.id.into(), name: p.name.into(), kind: p.kind, answer });
        }
    }
    out
}

fn compx_mouse(h: &Hid) -> Answer {
    // The receiver answers for a mouse that sleeps, with a level that means nothing.
    if h.ask(&compx::ask(compx::ONLINE), |r| compx::answers(compx::ONLINE, r)).is_some_and(|r| !compx::online(&r)) {
        return Answer::Silent;
    }
    h.ask(&compx::ask(compx::BATTERY), |r| compx::answers(compx::BATTERY, r)).and_then(|r| compx::battery(&r)).unwrap_or(Answer::Silent)
}

fn ultimate2_pad(h: &Hid) -> Answer {
    let ask = |what: &[u8]| h.ask(what, |r| ultimate2::answers(what, r));
    let wired = ask(ultimate2::INFO).is_some_and(|r| ultimate2::wired(&r));
    if !wired && ask(ultimate2::LINK).is_some_and(|r| !ultimate2::linked(&r)) {
        return Answer::Silent;
    }
    ask(ultimate2::BATTERY).and_then(|r| ultimate2::battery(&r, wired)).unwrap_or(Answer::Silent)
}

/// The paths of all input devices, in lower case.
fn interfaces() -> Vec<String> {
    unsafe {
        let guid = HidD_GetHidGuid();
        // The list may grow between the two calls.
        for _ in 0..3 {
            let mut n = 0;
            if CM_Get_Device_Interface_List_SizeW(&mut n, &guid, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
                break;
            }
            let mut b = vec![0u16; n as usize];
            match CM_Get_Device_Interface_ListW(&guid, PCWSTR::null(), &mut b, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) {
                CR_SUCCESS => return b.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf16_lossy(s).to_lowercase()).collect(),
                CR_BUFFER_SMALL => continue,
                _ => break,
            }
        }
        vec![]
    }
}

/// One part of a device, open for questions.
struct Hid {
    file: Owned<HANDLE>,
    event: Owned<HANDLE>,
    read: usize,
    write: usize,
}

impl Hid {
    /// `None` if it is not the part that answers, or another program keeps it to itself.
    fn open(path: &str, p: &Product) -> Option<Hid> {
        unsafe {
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
            let path = HSTRING::from(path);
            // Without any access this disturbs nobody, and tells which part it is.
            let look = Owned::new(CreateFileW(&path, 0, share, None, OPEN_EXISTING, Default::default(), None).ok()?);
            let mut data = PHIDP_PREPARSED_DATA::default();
            if !HidD_GetPreparsedData(*look, &mut data) {
                return None;
            }
            let mut c = HIDP_CAPS::default();
            let ok = HidP_GetCaps(data, &mut c) == HIDP_STATUS_SUCCESS;
            let _ = HidD_FreePreparsedData(data);
            if !ok || !p.talks.contains(&(c.UsagePage, c.Usage)) || c.InputReportByteLength < p.least || c.OutputReportByteLength < p.least {
                return None;
            }
            Some(Hid {
                file: Owned::new(CreateFileW(&path, GENERIC_READ.0 | GENERIC_WRITE.0, share, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?),
                event: Owned::new(CreateEventW(None, true, false, None).ok()?),
                read: c.InputReportByteLength as usize,
                write: c.OutputReportByteLength as usize,
            })
        }
    }

    /// Send a report and wait for the one that answers it; others may come in between.
    fn ask(&self, what: &[u8], answers: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        let mut out = vec![0; self.write];
        out[..what.len()].copy_from_slice(what);
        unsafe {
            let _ = HidD_FlushQueue(*self.file);
        }
        let end = Instant::now() + Duration::from_millis(400);
        self.finish(end, |o| unsafe { WriteFile(*self.file, Some(&out), None, Some(o)) })?;
        let mut r = vec![0; self.read];
        while Instant::now() < end {
            let n = self.finish(end, |o| unsafe { ReadFile(*self.file, Some(&mut r), None, Some(o)) })?;
            if answers(&r[..n]) {
                r.truncate(n);
                return Some(r);
            }
        }
        None
    }

    /// Run one transfer to its end, or call it off at `end`. Returns only when Windows is done with the buffers.
    fn finish(&self, end: Instant, start: impl FnOnce(*mut OVERLAPPED) -> Result<()>) -> Option<usize> {
        unsafe {
            let mut o = OVERLAPPED { hEvent: *self.event, ..Default::default() };
            if let Err(e) = start(&mut o) {
                if e.code() != ERROR_IO_PENDING.to_hresult() {
                    return None;
                }
            }
            let left = end.saturating_duration_since(Instant::now()).as_millis() as u32;
            if WaitForSingleObject(*self.event, left) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(*self.file, Some(&o));
            }
            let mut n = 0;
            GetOverlappedResult(*self.file, &o, &mut n, true).ok()?;
            Some(n as usize)
        }
    }
}
