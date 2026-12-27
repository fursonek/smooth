//! Resolve paired audio devices by container, never by display name.
use windows::core::*;
use windows::Win32::{
    Devices::Properties::DEVPKEY_Device_ContainerId as CONTAINER,
    Foundation::PROPERTYKEY,
    Media::{Audio::*, KernelStreaming::*},
    System::Com::{StructuredStorage::PropVariantToGUID, *},
};

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

pub fn filters() -> Vec<(GUID, String)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(all) = enumerator().and_then(|e| e.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))) else { return out };
        for i in 0..all.GetCount().unwrap_or(0) {
            let item = || -> Result<(GUID, String)> {
                let d = all.Item(i)?;
                let store = d.OpenPropertyStore(STGM_READ)?;
                let key = PROPERTYKEY { fmtid: CONTAINER.fmtid, pid: CONTAINER.pid };
                let value = store.GetValue(&key)?;
                let id = PropVariantToGUID(&value)?;
                let topology: IDeviceTopology = d.Activate(CLSCTX_ALL, None)?;
                let path = crate::util::take(topology.GetConnector(0)?.GetDeviceIdConnectedTo()?);
                Ok((id, path))
            };
            if let Ok(pair) = item() {
                if pair.0 != GUID::zeroed() && !pair.1.is_empty() && !out.contains(&pair) {
                    out.push(pair);
                }
            }
        }
    }
    out
}

fn control(e: &IMMDeviceEnumerator, path: &str) -> Result<IKsControl> {
    unsafe { e.GetDevice(&HSTRING::from(path))?.Activate(CLSCTX_ALL, None) }
}

pub fn request(container: GUID, connect: bool) -> bool {
    let Ok(e) = enumerator() else { return false };
    let id = if connect { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT };
    let prop = KSIDENTIFIER { Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: id.0 as u32, Flags: KSPROPERTY_TYPE_GET } } };
    let mut sent = false;
    for (device, path) in filters() {
        if container != device {
            continue;
        }
        if let Ok(ks) = control(&e, &path) {
            let mut returned = 0;
            sent |= unsafe { ks.KsProperty(&prop, size_of_val(&prop) as u32, std::ptr::null_mut(), 0, &mut returned) }.is_ok();
        }
    }
    sent
}

#[cfg(test)]
pub fn probe(id: GUID) -> usize {
    let e = enumerator().unwrap();
    filters().iter().filter(|(container, path)| *container == id && control(&e, path).is_ok()).count()
}
