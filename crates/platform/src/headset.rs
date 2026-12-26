//! Connecting Bluetooth headphones and speakers. Windows has no call for it; its own list asks the driver of the
//! sound device to do it, and so does this. Whatever makes no sound connects by itself when it is switched on.
use crate::util::take;
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_ContainerId;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::System::Com::*;

/// `KSPROPSETID_BtAudio` with its two requests, from ksmedia.h.
const BT_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
const RECONNECT: u32 = 0;
const DISCONNECT: u32 = 1;

/// The driver behind an output or a microphone, if it is one of Bluetooth.
fn driver(all: &IMMDeviceEnumerator, d: &IMMDevice) -> Result<IKsControl> {
    unsafe {
        let t: IDeviceTopology = d.Activate(CLSCTX_ALL, None)?;
        let id = take(t.GetConnector(0)?.GetDeviceIdConnectedTo()?);
        if !id.to_lowercase().contains("bth") {
            return Err(Error::empty());
        }
        all.GetDevice(&HSTRING::from(id))?.Activate(CLSCTX_ALL, None)
    }
}
/// Everything that makes or takes sound over Bluetooth, with the device it is part of. Headphones usually have two.
fn all() -> Result<Vec<(String, IKsControl)>> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let c = e.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))?;
        let mut out = vec![];
        for i in 0..c.GetCount()? {
            // One that does not answer must not hide the others.
            let one = || {
                let d = c.Item(i)?;
                let k = driver(&e, &d)?;
                let of = d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_ContainerId)?.to_string();
                Ok::<_, Error>((plain(&of), k))
            };
            out.extend(one());
        }
        Ok(out)
    }
}
/// The number of a device, however it was written.
pub fn plain(id: &str) -> String {
    id.trim_matches(['{', '}']).to_lowercase()
}

/// The devices that can be asked.
pub fn list() -> Vec<String> {
    let mut v: Vec<String> = all().unwrap_or_default().into_iter().map(|x| x.0).collect();
    v.sort();
    v.dedup();
    v
}
/// Ask a device to connect or to let go. It takes a moment, and whether it works shows only then.
/// `false`: there was nobody to ask.
pub fn ask(device: &str, on: bool) -> bool {
    let mut any = false;
    for (_, k) in all().unwrap_or_default().iter().filter(|x| x.0 == device) {
        let p = KSIDENTIFIER { Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 { Set: BT_AUDIO, Id: if on { RECONNECT } else { DISCONNECT }, Flags: KSPROPERTY_TYPE_GET } } };
        let mut n = 0;
        any |= unsafe { k.KsProperty(&p, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut::<c_void>(), 0, &mut n) }.is_ok();
    }
    any
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_number_for_one_device() {
        assert_eq!(super::plain("{ABCD-12}"), super::plain("abcd-12"));
    }
}
