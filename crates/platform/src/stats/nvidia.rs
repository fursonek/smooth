//! Optional, read-only NVIDIA telemetry. Bind the driver by PCI address, never by enumeration order.
use smooth_core::gpu::Gpu;
use windows::core::{s, w};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

type Device = *mut std::ffi::c_void;
type Lifecycle = unsafe extern "C" fn() -> i32;
type Reading = unsafe extern "C" fn(Device, *mut u32) -> i32;
type Sensor = unsafe extern "C" fn(Device, u32, *mut u32) -> i32;
type Lookup = unsafe extern "C" fn(*const i8, *mut Device) -> i32;

struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

pub(super) struct Nvidia {
    _library: Library,
    shutdown: Lifecycle,
    device: Device,
    power: Option<Reading>,
    fan: Option<Reading>,
    clock: Option<Sensor>,
    temperature: Option<Sensor>,
}

impl Drop for Nvidia {
    fn drop(&mut self) {
        unsafe {
            (self.shutdown)();
        }
    }
}

impl Nvidia {
    pub(super) fn open(handle: u32) -> Option<Self> {
        let mut addr = D3DKMT_ADAPTERADDRESS::default();
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: handle,
            Type: KMTQAITYPE_ADAPTERADDRESS,
            pPrivateDriverData: std::ptr::from_mut(&mut addr).cast(),
            PrivateDriverDataSize: size_of::<D3DKMT_ADAPTERADDRESS>() as u32,
        };
        // The driver owns the opaque device until shutdown. The module stays loaded
        // for the lifetime of every function pointer, including on failed lookup.
        unsafe {
            if D3DKMTQueryAdapterInfo(&mut query).0 != 0 {
                return None;
            }
            let pci = std::ffi::CString::new(format!("{:02x}:{:02x}.{:x}", addr.BusNumber, addr.DeviceNumber, addr.FunctionNumber)).ok()?;
            let lib = Library(LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?);
            macro_rules! symbol {
                ($name:literal, $ty:ty) => {
                    GetProcAddress(lib.0, s!($name)).map(|p| std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(p))
                };
            }
            let init = symbol!("nvmlInit_v2", Lifecycle)?;
            let shutdown = symbol!("nvmlShutdown", Lifecycle)?;
            let lookup = symbol!("nvmlDeviceGetHandleByPciBusId_v2", Lookup)?;
            if init() != 0 {
                return None;
            }
            let mut card = Self {
                shutdown,
                device: std::ptr::null_mut(),
                power: symbol!("nvmlDeviceGetPowerUsage", Reading),
                fan: symbol!("nvmlDeviceGetFanSpeed", Reading),
                clock: symbol!("nvmlDeviceGetClockInfo", Sensor),
                temperature: symbol!("nvmlDeviceGetTemperature", Sensor),
                _library: lib,
            };
            if lookup(pci.as_ptr(), &mut card.device) != 0 || card.device.is_null() {
                return None;
            }
            Some(card)
        }
    }

    pub(super) fn sample(&self, gpu: &mut Gpu) {
        let read = |f: Option<Reading>| {
            let mut v = 0;
            (unsafe { f?(self.device, &mut v) } == 0).then_some(v)
        };
        let sensor = |f: Option<Sensor>, kind| {
            let mut v = 0;
            (unsafe { f?(self.device, kind, &mut v) } == 0).then_some(v)
        };
        gpu.power_mw = read(self.power);
        gpu.fan_percent = read(self.fan);
        gpu.core_mhz = sensor(self.clock, 0); // NVML_CLOCK_GRAPHICS
        gpu.memory_mhz = sensor(self.clock, 2); // NVML_CLOCK_MEM
        if gpu.temp_c.is_none() {
            gpu.temp_c = sensor(self.temperature, 0).map(|t| t as f32);
        }
    }
}
