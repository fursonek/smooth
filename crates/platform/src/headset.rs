//! Connecting Bluetooth headphones and speakers. Windows has no call for it: its own list asks the driver of the sound
//! device to do it, and so does this. Whatever makes no sound connects by itself when it is switched on.
use crate::util::take;
use windows::core::*;
use windows::Win32::Devices::Properties::DEVPKEY_Device_ContainerId;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToGUID;
use windows::Win32::System::Com::*;

/// An output or a microphone. Headphones usually have more than one.
pub struct End {
    /// The device it is a part of. This number is the same everywhere in Windows, and a name is not.
    pub of: u128,
    /// Whether the device is there for sound right now.
    pub open: bool,
    pub(crate) driver: String,
}

fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}
fn end(d: &IMMDevice) -> Result<End> {
    const OF: PROPERTYKEY = PROPERTYKEY { fmtid: DEVPKEY_Device_ContainerId.fmtid, pid: DEVPKEY_Device_ContainerId.pid };
    unsafe {
        let of = PropVariantToGUID(&d.OpenPropertyStore(STGM_READ)?.GetValue(&OF)?)?;
        let t: IDeviceTopology = d.Activate(CLSCTX_ALL, None)?;
        Ok(End { of: of.to_u128(), open: d.GetState()? == DEVICE_STATE_ACTIVE, driver: take(t.GetConnector(0)?.GetDeviceIdConnectedTo()?) })
    }
}

/// A headset has a microphone and sometimes several outputs. Prefer its active default output.
pub(crate) fn output_for_container(container: GUID) -> Result<Option<String>> {
    use windows::Win32::Storage::EnhancedStorage::PKEY_Devices_ContainerId;
    unsafe {
        let e = devices()?;
        let default = e.GetDefaultAudioEndpoint(eRender, eMultimedia).and_then(|d| d.GetId()).map(take).ok();
        let outputs = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let endpoints = (0..outputs.GetCount()?).filter_map(|i| {
            let d = outputs.Item(i).ok()?;
            let value = d.OpenPropertyStore(STGM_READ).ok()?.GetValue(&PKEY_Devices_ContainerId).ok()?;
            Some((PropVariantToGUID(&value).ok()?, take(d.GetId().ok()?)))
        });
        Ok(select_output(container, default.as_deref(), endpoints))
    }
}

fn select_output(container: GUID, default: Option<&str>, endpoints: impl Iterator<Item = (GUID, String)>) -> Option<String> {
    endpoints.filter(|(id, _)| *id == container && *id != GUID::zeroed()).min_by_key(|(_, endpoint)| Some(endpoint.as_str()) != default).map(|(_, endpoint)| endpoint)
}

#[test]
fn device_settings_only_use_outputs_of_the_selected_device() {
    let (a, b) = (GUID::from_u128(1), GUID::from_u128(2));
    let outputs = || [(a, "stereo".into()), (b, "speakers".into()), (a, "chat".into()), (GUID::zeroed(), "unknown".into())].into_iter();
    assert_eq!(select_output(a, Some("chat"), outputs()).as_deref(), Some("chat"));
    assert_eq!(select_output(a, Some("speakers"), outputs()).as_deref(), Some("stereo"));
    assert_eq!(select_output(b, None, outputs()).as_deref(), Some("speakers"));
    assert_eq!(select_output(GUID::zeroed(), None, outputs()), None);
    assert_eq!(select_output(GUID::from_u128(3), Some("chat"), outputs()), None);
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
/// `false`: nobody took the request.
pub fn ask(device: u128, on: bool) -> bool {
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
    any
}
