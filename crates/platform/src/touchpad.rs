//! Raw Input Precision Touchpad HID parser and Windows 3-finger swipe suppression.
#![allow(non_snake_case)] // for `IImmersiveSettingsCache::OnSettingChanged`
use smooth_core::touchpad::TouchFrame;
use std::mem::{offset_of, size_of};
use std::path::PathBuf;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, IServiceProvider, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Input::*;
use windows_core::{interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT};

const PTP_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad";
const SWIPE_VALUE: &str = "ThreeFingerSlideEnabled";
const BACKUP_FILE: &str = "touchpad_swipe.txt";
const CLSID_IMMERSIVE_SHELL: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
const SID_IMMERSIVE_SETTINGS_CACHE: GUID = GUID::from_u128(0x53660488_8855_460b_a9ab_5cfc6b5012ca);
#[allow(dead_code)]
const IID_IMMERSIVE_SETTINGS_CACHE: GUID = GUID::from_u128(0x4214f6fa_eb36_4e2f_9ca2_23fdc1832df7);
const SETTING_THREE_FINGER_SLIDE: u32 = 0x11;

#[interface("4214f6fa-eb36-4e2f-9ca2-23fdc1832df7")]
unsafe trait IImmersiveSettingsCache: IUnknown {
    fn OnSettingChanged(&self, id: u32) -> HRESULT;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SwipeBackup {
    Absent,
    Value(u32),
}

impl SwipeBackup {
    fn encode(self) -> String {
        match self {
            Self::Absent => "absent".into(),
            Self::Value(v) => v.to_string(),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let s = text.trim();
        if s == "absent" {
            return Some(Self::Absent);
        }
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<u32>().ok().map(Self::Value)
    }
}

fn backup_path() -> PathBuf {
    crate::util::data_dir().join(BACKUP_FILE)
}

struct ComGuard(bool);

impl ComGuard {
    fn init() -> Option<Self> {
        // SAFETY: Initializes COM on the current thread; `CoUninitialize` is only called on drop if `S_OK` or `S_FALSE`.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Some(Self(true))
        } else if hr == RPC_E_CHANGED_MODE {
            Some(Self(false))
        } else {
            None
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances a successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn notify_settings_cache() -> bool {
    let Some(_com) = ComGuard::init() else {
        return false;
    };
    // SAFETY: `CLSID_IMMERSIVE_SHELL` is an out-of-proc Explorer COM server implementing `IServiceProvider`.
    let Ok(sp) = (unsafe { CoCreateInstance::<_, IServiceProvider>(&CLSID_IMMERSIVE_SHELL, None, CLSCTX_LOCAL_SERVER) }) else {
        return false;
    };
    // SAFETY: `sp` is a valid `IServiceProvider` and `IImmersiveSettingsCache` matches `IID_IMMERSIVE_SETTINGS_CACHE`.
    let Ok(cache) = (unsafe { sp.QueryService::<IImmersiveSettingsCache>(&SID_IMMERSIVE_SETTINGS_CACHE) }) else {
        return false;
    };
    // SAFETY: `cache` is a valid `IImmersiveSettingsCache` proxy; vtable slot 3 is `OnSettingChanged(u32)`.
    unsafe { cache.OnSettingChanged(SETTING_THREE_FINGER_SLIDE) }.is_ok()
}

fn apply_backup(backup: SwipeBackup) {
    match backup {
        SwipeBackup::Absent => crate::util::reg_delete(HKEY_CURRENT_USER, PTP_KEY, SWIPE_VALUE),
        SwipeBackup::Value(v) => {
            let _ = crate::util::reg_set_u32(HKEY_CURRENT_USER, PTP_KEY, SWIPE_VALUE, v);
        }
    }
}

/// Disable Windows' built-in 3-finger touchpad swipe while Smooth handles it, backing up the prior value.
pub fn suppress_windows_swipe() -> bool {
    let path = backup_path();
    if path.exists() {
        if crate::util::reg_set_u32(HKEY_CURRENT_USER, PTP_KEY, SWIPE_VALUE, 0).is_err() {
            return false;
        }
        return notify_settings_cache();
    }
    let cur = crate::util::reg_u32(HKEY_CURRENT_USER, PTP_KEY, SWIPE_VALUE);
    if cur == Some(0) {
        return true;
    }
    let backup = cur.map_or(SwipeBackup::Absent, SwipeBackup::Value);
    if smooth_core::store::write_atomic(&path, backup.encode().as_bytes()).is_err() {
        return false;
    }
    if crate::util::reg_set_u32(HKEY_CURRENT_USER, PTP_KEY, SWIPE_VALUE, 0).is_err() {
        let _ = std::fs::remove_file(&path);
        return false;
    }
    if notify_settings_cache() {
        return true;
    }
    apply_backup(backup);
    let _ = std::fs::remove_file(&path);
    false
}

/// Restore Windows' 3-finger touchpad swipe setting from the backup file if present.
pub fn restore_windows_swipe() {
    let path = backup_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    if let Some(backup) = SwipeBackup::parse(&text) {
        apply_backup(backup);
        let _ = notify_settings_cache();
    }
    let _ = std::fs::remove_file(&path);
}

const USAGE_PAGE_GENERIC: u16 = 0x01;
const USAGE_X: u16 = 0x30;
const USAGE_Y: u16 = 0x31;

const USAGE_PAGE_DIGITIZER: u16 = 0x0D;
const USAGE_TOUCHPAD: u16 = 0x05;
const USAGE_TIP_SWITCH: u16 = 0x42;
const USAGE_CONTACT_COUNT: u16 = 0x54;

/// Register or unregister `hwnd` to receive Raw Input packets from Precision Touchpads.
pub fn register(hwnd: isize, enable: bool) -> bool {
    let rid = RAWINPUTDEVICE {
        usUsagePage: USAGE_PAGE_DIGITIZER,
        usUsage: USAGE_TOUCHPAD,
        dwFlags: if enable { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if enable { crate::util::hwnd(hwnd) } else { HWND::default() },
    };
    // SAFETY: `rid` is a valid, stack-allocated `RAWINPUTDEVICE` slice of length 1.
    unsafe { RegisterRawInputDevices(&[rid], size_of::<RAWINPUTDEVICE>() as u32) }.is_ok()
}

#[repr(C, align(8))]
struct AlignedBuf([u8; 256]);

#[derive(Clone, Copy, Debug)]
struct AxisBounds {
    min: i32,
    max: i32,
}

#[derive(Clone, Copy, Debug)]
struct ContactSlot {
    link_collection: u16,
    x: AxisBounds,
    y: AxisBounds,
}

#[derive(Clone, Debug, Default)]
struct PendingFrame {
    frame: TouchFrame,
    remaining: usize,
}

impl PendingFrame {
    fn push_report(&mut self, contact_count: usize, report_contacts: &[(i32, i32)], slots_len: usize, max_x: i32, max_y: i32) -> Option<TouchFrame> {
        if slots_len == 0 {
            return None;
        }
        if contact_count > 0 {
            let mut frame = TouchFrame::new(&[], max_x, max_y);
            for &(x, y) in report_contacts {
                frame.push(x, y);
            }
            let rem = contact_count.saturating_sub(slots_len);
            if rem > 0 {
                self.frame = frame;
                self.remaining = rem;
                return None;
            }
            self.remaining = 0;
            return Some(frame);
        }
        if self.remaining == 0 {
            return Some(TouchFrame::new(&[], max_x, max_y));
        }
        for &(x, y) in report_contacts {
            self.frame.push(x, y);
        }
        self.remaining = self.remaining.saturating_sub(slots_len);
        if self.remaining == 0 {
            Some(self.frame)
        } else {
            None
        }
    }
}

struct DeviceCaps {
    preparsed: Vec<u64>,
    report_id: u8,
    contact_count_lc: u16,
    slots: Vec<ContactSlot>,
    max_x: i32,
    max_y: i32,
    pending: PendingFrame,
}

impl DeviceCaps {
    fn preparsed(&self) -> PHIDP_PREPARSED_DATA {
        PHIDP_PREPARSED_DATA(self.preparsed.as_ptr() as isize)
    }

    fn load(hdevice: HANDLE) -> Option<Self> {
        let mut size = 0u32;
        // SAFETY: Querying preparsed data byte length with `None` buffer and valid `size` out-pointer.
        let r = unsafe { GetRawInputDeviceInfoW(Some(hdevice), RIDI_PREPARSEDDATA, None, &mut size) };
        if r == u32::MAX || size == 0 {
            return None;
        }
        let mut preparsed = vec![0u64; (size as usize).div_ceil(8)];
        let mut got = size;
        // SAFETY: `preparsed` has capacity for at least `size` bytes and 8-byte alignment for HIDP_PREPARSED_DATA.
        let r = unsafe { GetRawInputDeviceInfoW(Some(hdevice), RIDI_PREPARSEDDATA, Some(preparsed.as_mut_ptr() as *mut _), &mut got) };
        if r == u32::MAX {
            return None;
        }

        let pp = PHIDP_PREPARSED_DATA(preparsed.as_ptr() as isize);
        let mut caps = HIDP_CAPS::default();
        // SAFETY: `pp` points to the validated preparsed data buffer alive for the duration of this function.
        if unsafe { HidP_GetCaps(pp, &mut caps) } != HIDP_STATUS_SUCCESS {
            return None;
        }

        let mut val_len = caps.NumberInputValueCaps;
        let mut val_caps = vec![HIDP_VALUE_CAPS::default(); val_len as usize];
        if val_len > 0 {
            // SAFETY: `val_caps` has length `val_len` matching `caps.NumberInputValueCaps`.
            if unsafe { HidP_GetValueCaps(HidP_Input, val_caps.as_mut_ptr(), &mut val_len, pp) } != HIDP_STATUS_SUCCESS {
                return None;
            }
            val_caps.truncate(val_len as usize);
        }

        let mut btn_len = caps.NumberInputButtonCaps;
        let mut btn_caps = vec![HIDP_BUTTON_CAPS::default(); btn_len as usize];
        if btn_len > 0 {
            // SAFETY: `btn_caps` has length `btn_len` matching `caps.NumberInputButtonCaps`.
            if unsafe { HidP_GetButtonCaps(HidP_Input, btn_caps.as_mut_ptr(), &mut btn_len, pp) } != HIDP_STATUS_SUCCESS {
                return None;
            }
            btn_caps.truncate(btn_len as usize);
        }

        let cc = val_caps.iter().find(|c| c.UsagePage == USAGE_PAGE_DIGITIZER && value_has_usage(c, USAGE_CONTACT_COUNT))?;
        let (report_id, contact_count_lc) = (cc.ReportID, cc.LinkCollection);

        let mut slots: Vec<ContactSlot> = Vec::new();
        for bc in btn_caps.iter().filter(|c| c.LinkCollection != 0 && (report_id == 0 || c.ReportID == report_id)) {
            if bc.UsagePage != USAGE_PAGE_DIGITIZER || !button_has_usage(bc, USAGE_TIP_SWITCH) {
                continue;
            }
            let lc = bc.LinkCollection;
            if slots.iter().any(|s| s.link_collection == lc) {
                continue;
            }
            let x = val_caps
                .iter()
                .find(|v| v.LinkCollection == lc && (report_id == 0 || v.ReportID == report_id) && v.UsagePage == USAGE_PAGE_GENERIC && value_has_usage(v, USAGE_X) && v.LogicalMax > v.LogicalMin);
            let y = val_caps
                .iter()
                .find(|v| v.LinkCollection == lc && (report_id == 0 || v.ReportID == report_id) && v.UsagePage == USAGE_PAGE_GENERIC && value_has_usage(v, USAGE_Y) && v.LogicalMax > v.LogicalMin);
            if let (Some(x), Some(y)) = (x, y) {
                slots.push(ContactSlot { link_collection: lc, x: AxisBounds { min: x.LogicalMin, max: x.LogicalMax }, y: AxisBounds { min: y.LogicalMin, max: y.LogicalMax } });
            }
        }
        slots.sort_by_key(|s| s.link_collection);
        let first = slots.first()?;
        let max_x = axis_span(first.x.min, first.x.max);
        let max_y = axis_span(first.y.min, first.y.max);
        if max_x <= 0 || max_y <= 0 {
            return None;
        }
        Some(Self { preparsed, report_id, contact_count_lc, slots, max_x, max_y, pending: PendingFrame::default() })
    }
}

fn value_has_usage(c: &HIDP_VALUE_CAPS, usage: u16) -> bool {
    if c.IsRange {
        // SAFETY: `c.IsRange` selects the `Range` variant of `HIDP_VALUE_CAPS_0`.
        let r = unsafe { c.Anonymous.Range };
        usage >= r.UsageMin && usage <= r.UsageMax
    } else {
        // SAFETY: `!c.IsRange` selects the `NotRange` variant of `HIDP_VALUE_CAPS_0`.
        unsafe { c.Anonymous.NotRange.Usage == usage }
    }
}

fn button_has_usage(c: &HIDP_BUTTON_CAPS, usage: u16) -> bool {
    if c.IsRange {
        // SAFETY: `c.IsRange` selects the `Range` variant of `HIDP_BUTTON_CAPS_0`.
        let r = unsafe { c.Anonymous.Range };
        usage >= r.UsageMin && usage <= r.UsageMax
    } else {
        // SAFETY: `!c.IsRange` selects the `NotRange` variant of `HIDP_BUTTON_CAPS_0`.
        unsafe { c.Anonymous.NotRange.Usage == usage }
    }
}

fn axis_span(min: i32, max: i32) -> i32 {
    if max <= min {
        0
    } else {
        (max as i64 - min as i64).min(i32::MAX as i64) as i32
    }
}

fn normalize_axis(raw: i32, min: i32, max: i32) -> i32 {
    if max <= min {
        return 0;
    }
    (raw as i64 - min as i64).clamp(0, max as i64 - min as i64).min(i32::MAX as i64) as i32
}

fn tip_pressed(pp: PHIDP_PREPARSED_DATA, lc: u16, report: &mut [u8]) -> bool {
    let mut small = [0u16; 16];
    let mut len = small.len() as u32;
    // SAFETY: `pp` points to cached preparsed data and `small` has length `len`.
    let status = unsafe { HidP_GetUsages(HidP_Input, USAGE_PAGE_DIGITIZER, Some(lc), small.as_mut_ptr(), &mut len, pp, report) };
    if status == HIDP_STATUS_SUCCESS {
        return small[..(len as usize).min(small.len())].contains(&USAGE_TIP_SWITCH);
    }
    if status == HIDP_STATUS_BUFFER_TOO_SMALL {
        let mut big = [0u16; 64];
        let mut big_len = big.len() as u32;
        // SAFETY: `pp` points to cached preparsed data and `big` has length `big_len`.
        if unsafe { HidP_GetUsages(HidP_Input, USAGE_PAGE_DIGITIZER, Some(lc), big.as_mut_ptr(), &mut big_len, pp, report) } == HIDP_STATUS_SUCCESS {
            return big[..(big_len as usize).min(big.len())].contains(&USAGE_TIP_SWITCH);
        }
    }
    false
}

fn read_axis(pp: PHIDP_PREPARSED_DATA, lc: u16, usage: u16, bounds: AxisBounds, report: &[u8]) -> Option<i32> {
    if bounds.min < 0 {
        let mut v = 0i32;
        // SAFETY: `pp` points to cached preparsed data and `v` is a valid out-pointer.
        if unsafe { HidP_GetScaledUsageValue(HidP_Input, USAGE_PAGE_GENERIC, Some(lc), usage, &mut v, pp, report) } != HIDP_STATUS_SUCCESS {
            return None;
        }
        Some(normalize_axis(v, bounds.min, bounds.max))
    } else {
        let mut v = 0u32;
        // SAFETY: `pp` points to cached preparsed data and `v` is a valid out-pointer.
        if unsafe { HidP_GetUsageValue(HidP_Input, USAGE_PAGE_GENERIC, Some(lc), usage, &mut v, pp, report) } != HIDP_STATUS_SUCCESS {
            return None;
        }
        let raw = i32::try_from(v).unwrap_or(bounds.max);
        Some(normalize_axis(raw, bounds.min, bounds.max))
    }
}

#[derive(Default)]
pub struct Parser {
    devices: Vec<(isize, Option<DeviceCaps>)>,
}

impl Parser {
    pub const fn new() -> Self {
        Self { devices: Vec::new() }
    }

    pub fn parse(&mut self, lparam: isize) -> Option<TouchFrame> {
        let mut latest = None;
        self.parse_each(lparam, |frame| latest = Some(frame));
        latest
    }

    pub fn parse_each(&mut self, lparam: isize, mut emit: impl FnMut(TouchFrame)) {
        let hraw = HRAWINPUT(lparam as _);
        let hdr_size = size_of::<RAWINPUTHEADER>() as u32;
        let raw_offset = offset_of!(RAWINPUT, data) + offset_of!(RAWHID, bRawData);
        let mut size = 0u32;
        // SAFETY: Querying raw input packet size with `None` buffer and valid `size` out-pointer.
        let r = unsafe { GetRawInputData(hraw, RID_INPUT, None, &mut size, hdr_size) };
        if r == u32::MAX || (size as usize) < raw_offset {
            return;
        }

        let mut stack_buf = AlignedBuf([0u8; 256]);
        let mut heap_buf: Vec<u64> = Vec::new();
        let buf: &mut [u8] = if (size as usize) <= stack_buf.0.len() {
            &mut stack_buf.0[..size as usize]
        } else {
            heap_buf.resize((size as usize).div_ceil(8), 0);
            // SAFETY: `heap_buf` is valid for `heap_buf.len() * 8 >= size as usize` contiguous bytes.
            unsafe { std::slice::from_raw_parts_mut(heap_buf.as_mut_ptr() as *mut u8, size as usize) }
        };

        let mut copied = size;
        // SAFETY: `buf` is 8-byte aligned and sized for `size` bytes, matching `GetRawInputData` requirements.
        let n = unsafe { GetRawInputData(hraw, RID_INPUT, Some(buf.as_mut_ptr() as *mut _), &mut copied, hdr_size) };
        if n == u32::MAX || (n as usize) < raw_offset || (n as usize) > buf.len() {
            return;
        }

        // SAFETY: `buf` is 8-byte aligned and `buf.len() >= raw_offset >= size_of::<RAWINPUTHEADER>()`.
        let header = unsafe { std::ptr::read(buf.as_ptr().cast::<RAWINPUTHEADER>()) };
        let size_off = offset_of!(RAWINPUT, data) + offset_of!(RAWHID, dwSizeHid);
        let count_off = offset_of!(RAWINPUT, data) + offset_of!(RAWHID, dwCount);
        let dw_size_hid = u32::from_ne_bytes([buf[size_off], buf[size_off + 1], buf[size_off + 2], buf[size_off + 3]]);
        let dw_count = u32::from_ne_bytes([buf[count_off], buf[count_off + 1], buf[count_off + 2], buf[count_off + 3]]);
        if header.dwType != RIM_TYPEHID.0 || dw_size_hid == 0 || dw_count == 0 {
            return;
        }

        let Some(payload_len) = (dw_size_hid as usize).checked_mul(dw_count as usize) else { return };
        let Some(end) = raw_offset.checked_add(payload_len) else { return };
        if end > n as usize {
            return;
        }

        let key = header.hDevice.0 as isize;
        let idx = match self.devices.iter().position(|(id, _)| *id == key) {
            Some(i) => i,
            None => {
                let caps = DeviceCaps::load(header.hDevice);
                self.devices.push((key, caps));
                self.devices.len() - 1
            }
        };
        let Some(caps) = self.devices[idx].1.as_mut() else { return };
        let pp = caps.preparsed();
        let report_len = dw_size_hid as usize;
        let payload = &mut buf[raw_offset..end];

        for report in payload.chunks_exact_mut(report_len) {
            if caps.report_id != 0 && report.first().copied() != Some(caps.report_id) {
                continue;
            }
            let mut cc = 0u32;
            // SAFETY: `pp` points to cached preparsed data and `cc` is a valid out-pointer.
            if unsafe { HidP_GetUsageValue(HidP_Input, USAGE_PAGE_DIGITIZER, Some(caps.contact_count_lc), USAGE_CONTACT_COUNT, &mut cc, pp, report) } != HIDP_STATUS_SUCCESS {
                continue;
            }
            let mut contacts = [(0i32, 0i32); 16];
            let mut count = 0usize;
            for slot in &caps.slots {
                if !tip_pressed(pp, slot.link_collection, report) {
                    continue;
                }
                if let (Some(x), Some(y)) = (read_axis(pp, slot.link_collection, USAGE_X, slot.x, report), read_axis(pp, slot.link_collection, USAGE_Y, slot.y, report)) {
                    if count < contacts.len() {
                        contacts[count] = (x, y);
                        count += 1;
                    }
                }
            }
            if let Some(frame) = caps.pending.push_report(cc as usize, &contacts[..count], caps.slots.len(), caps.max_x, caps.max_y) {
                emit(frame);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_axis_clamps_and_offsets_signed_ranges() {
        assert_eq!(normalize_axis(0, 0, 1000), 0);
        assert_eq!(normalize_axis(500, 0, 1000), 500);
        assert_eq!(normalize_axis(1200, 0, 1000), 1000);
        assert_eq!(normalize_axis(-50, 0, 1000), 0);
        // Signed range [-500, 500] shifts to [0, 1000].
        assert_eq!(normalize_axis(-500, -500, 500), 0);
        assert_eq!(normalize_axis(0, -500, 500), 500);
        assert_eq!(normalize_axis(500, -500, 500), 1000);
        // Invalid bounds return 0.
        assert_eq!(normalize_axis(10, 100, 100), 0);
        assert_eq!(normalize_axis(10, 200, 100), 0);
    }

    #[test]
    fn pending_frame_handles_parallel_and_hybrid_reports() {
        let mut p = PendingFrame::default();
        // Parallel mode: 5 slots, 3 contacts arrive in one report.
        let f = p.push_report(3, &[(10, 20), (30, 40), (50, 60)], 5, 1000, 800).unwrap();
        assert_eq!(f.contacts(), &[(10, 20), (30, 40), (50, 60)]);
        assert_eq!((f.max_x, f.max_y), (1000, 800));

        // Lift-off report (contact_count == 0, remaining == 0).
        let empty = p.push_report(0, &[], 5, 1000, 800).unwrap();
        assert!(empty.is_empty());

        // Hybrid mode: 2 slots per report, 3 contacts split across 2 reports.
        assert!(p.push_report(3, &[(100, 200), (300, 400)], 2, 1000, 800).is_none());
        let f = p.push_report(0, &[(500, 600)], 2, 1000, 800).unwrap();
        assert_eq!(f.contacts(), &[(100, 200), (300, 400), (500, 600)]);

        // Hybrid mode: 5 contacts across 3 reports (2 + 2 + 1).
        assert!(p.push_report(5, &[(1, 1), (2, 2)], 2, 1000, 800).is_none());
        assert!(p.push_report(0, &[(3, 3), (4, 4)], 2, 1000, 800).is_none());
        let f = p.push_report(0, &[(5, 5)], 2, 1000, 800).unwrap();
        assert_eq!(f.contacts(), &[(1, 1), (2, 2), (3, 3), (4, 4), (5, 5)]);

        // Hybrid mode with lifting finger in report 1 (`TipSwitch == 0`):
        // `slots_len = 2`, `contact_count = 3`, report 1 carries 1 pressed contact, report 2 carries 1 pressed contact.
        assert!(p.push_report(3, &[(100, 200)], 2, 1000, 800).is_none());
        let f = p.push_report(0, &[(500, 600)], 2, 1000, 800).unwrap();
        assert_eq!(f.contacts(), &[(100, 200), (500, 600)]);
    }

    #[test]
    fn swipe_backup_round_trips_and_rejects_invalid_input() {
        use windows_core::Interface;
        assert_eq!(IImmersiveSettingsCache::IID, IID_IMMERSIVE_SETTINGS_CACHE);
        assert_eq!(SwipeBackup::Absent.encode(), "absent");
        assert_eq!(SwipeBackup::parse("absent"), Some(SwipeBackup::Absent));
        assert_eq!(SwipeBackup::parse(" absent\n"), Some(SwipeBackup::Absent));

        for v in [0, 1, u32::MAX] {
            let b = SwipeBackup::Value(v);
            assert_eq!(SwipeBackup::parse(&b.encode()), Some(b));
        }
        for bad in ["", "  ", "-1", "+1", "abc", "99999999999999", "Absent"] {
            assert_eq!(SwipeBackup::parse(bad), None, "expected None for {bad:?}");
        }
    }
}
