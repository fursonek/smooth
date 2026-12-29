//! Battery of a mouse behind an ATK USB receiver.
use smooth_core::bluetooth::{atk_battery, Bluetooth, DeviceKind};
use windows::core::*;
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::HumanInterfaceDevice::HidDevice;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::*;

/// Only the CompX control collection on known ATK mouse dongles. Other ATK devices use different commands.
pub fn selector() -> Result<HSTRING> {
    let receivers = [0x101a, 0x101b, 0x1031, 0x1040, 0x10c9, 0x11d9, 0x11fe, 0x1303];
    let mut filters = vec![];
    for pid in receivers {
        filters.push(format!("({})", HidDevice::GetDeviceSelectorVidPid(0xff02, 2, 0x373b, pid)?));
    }
    Ok(HSTRING::from(filters.join(" OR ")))
}

pub fn receivers() -> Result<Vec<Bluetooth>> {
    let all = DeviceInformation::FindAllAsyncAqsFilter(&selector()?)?.join()?;
    let mouse = |info: DeviceInformation| {
        // A dongle stays plugged in while its mouse is asleep or switched off.
        let battery = info.Id().ok().and_then(|path| battery(&path).ok().flatten());
        Bluetooth { name: "ATK Mouse".into(), kind: DeviceKind::Mouse, connected: battery.is_some(), battery, ..Default::default() }
    };
    Ok(all.into_iter().map(mouse).collect())
}

fn battery(path: &HSTRING) -> Result<Option<u8>> {
    // A fresh handle gets only new input reports. Share it with the manufacturer's software.
    unsafe {
        let handle = CreateFileW(path, GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None)?;
        let level = query(handle);
        let _ = CloseHandle(handle);
        level
    }
}

fn query(handle: HANDLE) -> Result<Option<u8>> {
    // Report 8, command 4 (read power), trailing checksum.
    let mut report = [8, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x49];
    transfer(handle, &mut report, true)?;
    for _ in 0..4 {
        transfer(handle, &mut report, false)?;
        if let Some(level) = atk_battery(&report) {
            return Ok(Some(level));
        }
    }
    Ok(None)
}

// Only one transfer is in flight on this handle. Finish even a cancelled request before its buffers go away.
fn transfer(handle: HANDLE, bytes: &mut [u8], write: bool) -> Result<()> {
    unsafe {
        let mut op = OVERLAPPED::default();
        let mut count = 0;
        let result = if write { WriteFile(handle, Some(bytes), None, Some(&mut op)) } else { ReadFile(handle, Some(bytes), None, Some(&mut op)) };
        if let Err(e) = result {
            if e.code() != ERROR_IO_PENDING.to_hresult() {
                return Err(e);
            }
        }
        if let Err(e) = GetOverlappedResultEx(handle, &op, &mut count, 350, false) {
            let _ = CancelIoEx(handle, Some(&op));
            let _ = GetOverlappedResult(handle, &op, &mut count, true);
            return Err(e);
        }
        if count as usize != bytes.len() {
            return Err(Error::from_hresult(E_FAIL));
        }
        Ok(())
    }
}

#[test]
#[ignore = "requires an awake ATK mouse on a supported USB receiver"]
fn live_receiver() {
    unsafe {
        use windows::Win32::System::Com::*;
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
    }
    let mice = receivers().unwrap();
    assert!(mice.iter().any(|m| m.connected), "{mice:?}");
}
