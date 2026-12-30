//! Connecting Bluetooth headphones and speakers. Windows has no call for it: its own list asks the driver of the sound
//! device to do it, and so does this. Whatever makes no sound connects by itself when it is switched on. Letting go works for
//! every device but the low-energy ones, whose connection Windows keeps to itself.
use crate::util::take;
use windows::core::*;
use windows::Win32::Devices::Bluetooth::{BluetoothFindFirstRadio, BluetoothFindNextRadio, BluetoothFindRadioClose, BLUETOOTH_FIND_RADIO_PARAMS};
use windows::Win32::Devices::Properties::DEVPKEY_Device_ContainerId;
use windows::Win32::Foundation::{CloseHandle, HANDLE, PROPERTYKEY};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToGUID;
use windows::Win32::System::Com::*;
use windows::Win32::System::IO::DeviceIoControl;

/// An output or a microphone. Headphones usually have more than one.
pub struct End {
    /// The device it is a part of. This number is the same everywhere in Windows, and a name is not.
    pub of: u128,
    /// Whether the device is there for sound right now.
    pub open: bool,
    pub(crate) driver: String,
}
impl End {
    pub(crate) fn bluetooth(&self) -> bool {
        self.driver.to_lowercase().contains("bth")
    }
}

fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}
pub(crate) fn end(d: &IMMDevice) -> Result<End> {
    const OF: PROPERTYKEY = PROPERTYKEY { fmtid: DEVPKEY_Device_ContainerId.fmtid, pid: DEVPKEY_Device_ContainerId.pid };
    unsafe {
        let of = PropVariantToGUID(&d.OpenPropertyStore(STGM_READ)?.GetValue(&OF)?)?;
        let t: IDeviceTopology = d.Activate(CLSCTX_ALL, None)?;
        Ok(End { of: of.to_u128(), open: d.GetState()? == DEVICE_STATE_ACTIVE, driver: take(t.GetConnector(0)?.GetDeviceIdConnectedTo()?) })
    }
}
/// All of them, also those of devices that are not connected.
pub fn ends() -> Vec<End> {
    let all = || unsafe {
        let c = devices()?.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))?;
        // One that does not answer must not hide the others.
        Ok::<_, Error>((0..c.GetCount()?).filter_map(|i| end(&c.Item(i).ok()?).ok()).collect())
    };
    all().unwrap_or_default()
}

/// Ask a paired device to connect or to let go. That takes a moment, and only `ends` tells whether it has worked.
/// `false`: nobody took the request. `address`: as in `Bluetooth`.
pub fn ask(device: u128, on: bool, address: u64) -> bool {
    let id = if on { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT };
    let p = KSIDENTIFIER { Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: id.0 as u32, Flags: KSPROPERTY_TYPE_GET } } };
    let Ok(all) = devices() else { return false };
    let mut any = false;
    for e in ends().iter().filter(|e| e.of == device) {
        let one = || unsafe {
            let k: IKsControl = all.GetDevice(&HSTRING::from(&e.driver))?.Activate(CLSCTX_ALL, None)?;
            k.KsProperty(&p, size_of_val(&p) as u32, std::ptr::null_mut(), 0, &mut 0)
        };
        any |= one().is_ok();
    }
    // Otherwise remote control of the player, or a keyboard, would hold on to the connection.
    if !on && address != 0 {
        any |= hang_up(address);
    }
    any
}

/// End the connection to an address, on whichever radio has it.
fn hang_up(address: u64) -> bool {
    /// `IOCTL_BTH_DISCONNECT_DEVICE`; not in the metadata.
    const DISCONNECT: u32 = 0x0041_000c;
    let mut done = false;
    unsafe {
        let mut radio = HANDLE::default();
        let p = BLUETOOTH_FIND_RADIO_PARAMS { dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32 };
        let Ok(find) = BluetoothFindFirstRadio(&p, &mut radio) else { return false };
        loop {
            let mut n = 0;
            done |= DeviceIoControl(radio, DISCONNECT, Some(&address as *const u64 as _), 8, None, 0, Some(&mut n), None).is_ok();
            let _ = CloseHandle(radio);
            if BluetoothFindNextRadio(find, &mut radio).is_err() {
                break;
            }
        }
        let _ = BluetoothFindRadioClose(find);
    }
    done
}
