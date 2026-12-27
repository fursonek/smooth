//! One battery request for a BlackShark V2 Pro 2020 USB receiver.
//! Protocol reference: https://github.com/HeyOkay/HaloBattery/blob/4a93e87b3b85b51cb686a01e49bf3a84082a210e/providers/blackshark2020.py
use smooth_core::blackshark::{decode, Battery};
use std::thread::sleep;
use std::time::Duration;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};

#[link(name = "cfgmgr32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CM_Get_Device_Interface_List_SizeW(size: *mut u32, class: *const GUID, id: *const u16, flags: u32) -> u32;
    fn CM_Get_Device_Interface_ListW(class: *const GUID, id: *const u16, list: *mut u16, size: u32, flags: u32) -> u32;
}

#[link(name = "hid", kind = "raw-dylib")]
unsafe extern "system" {
    fn HidD_GetHidGuid(guid: *mut GUID);
    fn HidD_SetFeature(handle: HANDLE, buffer: *const u8, len: u32) -> u8;
    fn HidD_GetFeature(handle: HANDLE, buffer: *mut u8, len: u32) -> u8;
}

const HEADSET: &str = r"\\?\hid#vid_1532&pid_0528&mi_03&col03#";

fn query(handle: HANDLE) -> Battery {
    let mut request = [0u8; 64];
    request[..9].copy_from_slice(&[0xff, 10, 0, 0xfd, 4, 18, 0xf1, 2, 5]);
    // SAFETY: the caller holds the handle for this transaction. Both buffers
    // include the report ID and match the lengths passed to Windows.
    unsafe {
        if HidD_SetFeature(handle, request.as_ptr(), 64) == 0 {
            return Battery::Unavailable;
        }
        for _ in 0..5 {
            sleep(Duration::from_millis(100));
            let mut reply = [0u8; 64];
            reply[0] = 0xff;
            if HidD_GetFeature(handle, reply.as_mut_ptr(), 64) == 0 {
                break;
            }
            let result = decode(&reply);
            if result != Battery::Unavailable {
                return result;
            }
        }
    }
    Battery::Unavailable
}

/// None means the receiver is absent. An attached receiver with a sleeping
/// headset gets a row with a retry button. Run only on a background thread.
pub fn read() -> Option<Battery> {
    let mut class = GUID::default();
    let mut size = 0;
    let null = std::ptr::null();
    // SAFETY: the two calls use the same count in UTF-16 units. A hotplug
    // changing the required size simply defers detection until next time.
    let paths = unsafe {
        HidD_GetHidGuid(&mut class);
        if CM_Get_Device_Interface_List_SizeW(&mut size, &class, null, 0) != 0 || !(1..=1_048_576).contains(&size) {
            return None;
        }
        let mut paths = vec![0u16; size as usize];
        if CM_Get_Device_Interface_ListW(&class, null, paths.as_mut_ptr(), size, 0) != 0 {
            return None;
        }
        paths
    };
    for path in paths.split_inclusive(|v| *v == 0) {
        if path.last() != Some(&0) {
            continue;
        }
        let name = String::from_utf16_lossy(path).to_ascii_lowercase();
        if !name.starts_with(HEADSET) {
            continue;
        }
        // SAFETY: the exact product, interface and collection matched above.
        // The path is NUL-terminated. Request zero file access and share the device.
        return Some(unsafe {
            match CreateFileW(PCWSTR(path.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None) {
                Ok(handle) => {
                    let value = query(handle);
                    let _ = CloseHandle(handle);
                    value
                }
                Err(_) => Battery::Unavailable,
            }
        });
    }
    None
}
