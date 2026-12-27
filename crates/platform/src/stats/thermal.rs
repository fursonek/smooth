//! Temperatures from Windows' display driver API and read-only sensor exports.
//! No process launches, network service, hardware writes or elevation.
use smooth_core::temperatures::{celsius, core_temp_cpu, hwinfo_cpu, hwinfo_size};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Memory::*;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Temperatures {
    /// Celsius. Never use a chassis, ACPI zone or GPU reading as CPU temperature.
    pub cpu: Option<i16>,
    pub gpu: Option<i16>,
}

#[derive(Default)]
pub struct Thermals {
    last: Option<(Instant, Temperatures)>,
}

impl Thermals {
    pub fn read(&mut self, visible: bool) -> Temperatures {
        if !visible {
            self.last = None;
            return Temperatures::default();
        }
        if let Some((at, t)) = self.last {
            if at.elapsed() < Duration::from_millis(1800) {
                return t;
            }
        }
        let sample = Temperatures { cpu: hwinfo().or_else(core_temp), gpu: graphics() };
        self.last = Some((Instant::now(), sample));
        sample
    }
}

/// Windows reports tenths of a degree. Skip unsupported/virtual adapters,
/// close every returned handle, and use the hottest valid physical reading.
fn graphics() -> Option<i16> {
    let mut adapters = [D3DKMT_ADAPTERINFO::default(); 16];
    let mut list = D3DKMT_ENUMADAPTERS2 { NumAdapters: adapters.len() as u32, pAdapters: adapters.as_mut_ptr() };
    unsafe {
        D3DKMTEnumAdapters2(&mut list).ok().ok()?;
    }
    let mut hottest = None;
    for adapter in adapters.iter().take(list.NumAdapters as usize) {
        let h = adapter.hAdapter;
        if h == 0 {
            continue;
        }
        let mut data = D3DKMT_ADAPTER_PERFDATA::default();
        let mut query =
            D3DKMT_QUERYADAPTERINFO { hAdapter: h, Type: KMTQAITYPE_ADAPTERPERFDATA, pPrivateDriverData: std::ptr::from_mut(&mut data).cast(), PrivateDriverDataSize: size_of_val(&data) as u32 };
        unsafe {
            let result = D3DKMTQueryAdapterInfo(&mut query);
            let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: h });
            if result.is_ok() {
                hottest = hottest.max(celsius(f64::from(data.Temperature) / 10.0));
            }
        }
    }
    hottest
}

// Copy only a bounded, read-only view. Release each mapping immediately so
// closing a sensor program cannot leave its last sample pinned by Smooth.
fn snapshot(name: PCWSTR, bytes: usize) -> Option<Vec<u8>> {
    if !(1..=4 * 1024 * 1024).contains(&bytes) {
        return None;
    }
    unsafe {
        let mapping = OpenFileMappingW(FILE_MAP_READ.0, false, name).ok()?;
        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, bytes);
        let _ = CloseHandle(mapping);
        if view.Value.is_null() {
            return None;
        }
        let mut copy = vec![0u8; bytes];
        std::ptr::copy_nonoverlapping(view.Value.cast::<u8>(), copy.as_mut_ptr(), bytes);
        let _ = UnmapViewOfFile(view);
        Some(copy)
    }
}

fn hwinfo() -> Option<i16> {
    let name = w!(r"Global\HWiNFO_SENS_SM2");
    let header = snapshot(name, 44)?;
    let end = hwinfo_size(&header)?;
    let data = snapshot(name, end)?;
    if data.get(..44)? != header {
        return None;
    }
    hwinfo_cpu(&data, crate::util::now())
}

fn core_temp() -> Option<i16> {
    let bytes = snapshot(w!("CoreTempMappingObjectEx"), 2686)?;
    core_temp_cpu(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_widget_drops_cached_temperatures() {
        let mut state = Thermals { last: Some((Instant::now(), Temperatures { cpu: Some(41), gpu: Some(51) })) };
        assert_eq!(state.read(true).gpu, Some(51));
        assert_eq!(state.read(false), Temperatures::default());
        assert!(state.last.is_none());
    }
}
