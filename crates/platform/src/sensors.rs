//! Temperatures and the graphics cards. Read only while something shows them.
//!
//! The iGPU island reads Intel graphics. The dGPU island reads NVIDIA graphics.
//! A missing sensor stays empty. The bar keeps the numbers it already had.
use crate::util;
use windows::core::{w, BSTR, PCSTR};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeSecurity, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOLE_AUTHENTICATION_CAPABILITIES, RPC_C_AUTHN_LEVEL_CALL, RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{VARIANT, VT_I2, VT_I4, VT_INT, VT_R8, VT_UI2, VT_UI4};
use windows::Win32::System::Wmi::{IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gpu {
    pub name: String,
    /// 0–1.
    pub util: f32,
    pub temp: Option<f32>,
    pub mem_used: u64,
    pub mem_total: u64,
}

#[derive(Default)]
pub struct Reader {
    nvml: Option<Nvml>,
    pdh: Option<Pdh>,
    wmi: Option<IWbemServices>,
    wmi_tried: bool,
}

impl Reader {
    pub fn sample(&mut self) -> (Option<f32>, Option<Gpu>, Option<Gpu>) {
        let adapters = adapters();
        if self.nvml.is_none() {
            self.nvml = Nvml::load();
        }
        if self.pdh.is_none() {
            self.pdh = Pdh::load();
        }
        if let Some(pdh) = self.pdh.as_mut() {
            pdh.collect();
        }
        let mut igpu = None;
        let mut dgpu = None;
        for adapter in adapters {
            if adapter.vendor == 0x8086 && igpu.is_none() {
                igpu = self.read_adapter(&adapter);
            } else if adapter.vendor == 0x10DE && dgpu.is_none() {
                dgpu = self.read_adapter(&adapter);
            }
        }
        (self.cpu_temp(), igpu, dgpu)
    }

    fn read_adapter(&mut self, adapter: &Adapter) -> Option<Gpu> {
        if adapter.vendor == 0x10DE {
            if let Some(gpu) = self.nvml.as_ref().and_then(Nvml::read) {
                return Some(gpu);
            }
        }
        let (util, used) = self.pdh.as_ref().map(|p| p.read(&adapter.luid)).unwrap_or((0.0, 0));
        let total = if adapter.vendor == 0x10DE { adapter.dedicated } else { adapter.dedicated + adapter.shared };
        (total > 0).then_some(Gpu { name: adapter.name.clone(), util, temp: None, mem_used: used, mem_total: total })
    }

    fn cpu_temp(&mut self) -> Option<f32> {
        if let Some(wmi) = self.wmi() {
            if let Some(t) = acpi_cpu(wmi) {
                return Some(t);
            }
        }
        helper_cpu()
    }

    fn wmi(&mut self) -> Option<&IWbemServices> {
        if !self.wmi_tried {
            self.wmi_tried = true;
            self.wmi = connect_wmi();
        }
        self.wmi.as_ref()
    }
}

struct Nvml {
    count: unsafe extern "C" fn(*mut u32) -> i32,
    handle: unsafe extern "C" fn(u32, *mut usize) -> i32,
    util: unsafe extern "C" fn(usize, *mut NvmlUtil) -> i32,
    memory: unsafe extern "C" fn(usize, *mut NvmlMemory) -> i32,
    temp: unsafe extern "C" fn(usize, u32, *mut u32) -> i32,
    name: unsafe extern "C" fn(usize, *mut u8, u32) -> i32,
}

#[repr(C)]
struct NvmlUtil {
    gpu: u32,
    memory: u32,
}
#[repr(C)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

impl Nvml {
    fn load() -> Option<Self> {
        unsafe {
            let lib = LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(GetProcAddress(lib, PCSTR(c"nvmlInit_v2".as_ptr().cast()))?);
            if init() != 0 {
                return None;
            }
            let count: unsafe extern "C" fn(*mut u32) -> i32 = std::mem::transmute(GetProcAddress(lib, PCSTR(c"nvmlDeviceGetCount_v2".as_ptr().cast()))?);
            let handle: unsafe extern "C" fn(u32, *mut usize) -> i32 = std::mem::transmute(GetProcAddress(lib, PCSTR(c"nvmlDeviceGetHandleByIndex_v2".as_ptr().cast()))?);
            let util: unsafe extern "C" fn(usize, *mut NvmlUtil) -> i32 = std::mem::transmute(GetProcAddress(lib, PCSTR(c"nvmlDeviceGetUtilizationRates".as_ptr().cast()))?);
            let memory: unsafe extern "C" fn(usize, *mut NvmlMemory) -> i32 = std::mem::transmute(GetProcAddress(lib, PCSTR(c"nvmlDeviceGetMemoryInfo".as_ptr().cast()))?);
            let temp: unsafe extern "C" fn(usize, u32, *mut u32) -> i32 = std::mem::transmute(GetProcAddress(lib, PCSTR(c"nvmlDeviceGetTemperature".as_ptr().cast()))?);
            let name: unsafe extern "C" fn(usize, *mut u8, u32) -> i32 = std::mem::transmute(GetProcAddress(lib, PCSTR(c"nvmlDeviceGetName".as_ptr().cast()))?);
            Some(Self { count, handle, util, memory, temp, name })
        }
    }

    fn read(&self) -> Option<Gpu> {
        unsafe {
            let mut n = 0u32;
            if (self.count)(&mut n) != 0 || n == 0 {
                return None;
            }
            let mut device = 0usize;
            if (self.handle)(0, &mut device) != 0 {
                return None;
            }
            let mut util = NvmlUtil { gpu: 0, memory: 0 };
            let mut mem = NvmlMemory { total: 0, free: 0, used: 0 };
            let mut temp = 0u32;
            let mut name = [0u8; 96];
            let _ = (self.util)(device, &mut util);
            let _ = (self.memory)(device, &mut mem);
            let temp = ((self.temp)(device, 0, &mut temp) == 0).then_some(temp as f32);
            let name = if (self.name)(device, name.as_mut_ptr(), name.len() as u32) == 0 {
                String::from_utf8_lossy(&name[..name.iter().position(|b| *b == 0).unwrap_or(name.len())]).into_owned()
            } else {
                String::new()
            };
            (mem.total > 0).then_some(Gpu { name, util: (util.gpu as f32 / 100.0).clamp(0.0, 1.0), temp, mem_used: mem.used, mem_total: mem.total })
        }
    }
}

struct Adapter {
    name: String,
    vendor: u32,
    dedicated: u64,
    shared: u64,
    luid: String,
}

fn adapters() -> Vec<Adapter> {
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return vec![] };
        let mut raw = vec![];
        for i in 0..8 {
            let Ok(adapter) = factory.EnumAdapters1(i) else { break };
            let Ok(desc) = adapter.GetDesc1() else { continue };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            raw.push(desc);
        }
        raw.into_iter()
            .map(|desc| Adapter {
                name: util::text(&desc.Description),
                vendor: desc.VendorId,
                dedicated: desc.DedicatedVideoMemory as u64,
                shared: desc.SharedSystemMemory as u64,
                luid: format!("luid_0x{:08x}_0x{:08x}", desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart),
            })
            .collect()
    }
}

struct Pdh {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    dedicated: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
    primed: bool,
}

impl Pdh {
    fn load() -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            let add = |path: &str| {
                let mut counter = PDH_HCOUNTER::default();
                let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
                (PdhAddEnglishCounterW(query, windows::core::PCWSTR(wide.as_ptr()), 0, &mut counter) == 0).then_some(counter)
            };
            let engines = add(r"\GPU Engine(*)\Utilization Percentage")?;
            let dedicated = add(r"\GPU Adapter Memory(*)\Dedicated Usage")?;
            let shared = add(r"\GPU Adapter Memory(*)\Shared Usage")?;
            let mut pdh = Self { query, engines, dedicated, shared, primed: false };
            pdh.collect();
            Some(pdh)
        }
    }

    fn collect(&mut self) {
        unsafe {
            let _ = PdhCollectQueryData(self.query);
        }
        self.primed = true;
    }

    fn read(&self, luid: &str) -> (f32, u64) {
        if !self.primed {
            return (0.0, 0);
        }
        let util = counter_max(self.engines, luid, true).unwrap_or(0.0) / 100.0;
        let used = counter_sum(self.dedicated, luid).unwrap_or(0) + counter_sum(self.shared, luid).unwrap_or(0);
        (util.clamp(0.0, 1.0), used)
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe {
            let _ = PdhCloseQuery(self.query);
        }
    }
}

fn counter_items(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    unsafe {
        let mut size = 0u32;
        let mut count = 0u32;
        let status = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
        if status != PDH_MORE_DATA || size == 0 {
            return vec![];
        }
        let mut buf = vec![0u8; size as usize];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
            return vec![];
        }
        (0..count as usize)
            .map(|i| {
                let item = &*items.add(i);
                let name = item.szName.to_string().unwrap_or_default().to_lowercase();
                (name, item.FmtValue.Anonymous.doubleValue)
            })
            .collect()
    }
}

fn counter_max(counter: PDH_HCOUNTER, luid: &str, prefer_3d: bool) -> Option<f32> {
    let items = counter_items(counter);
    let mut best = None;
    for (name, value) in &items {
        if !name.contains(luid) {
            continue;
        }
        if prefer_3d && !name.contains("engtype_3d") {
            continue;
        }
        best = Some(best.map_or(*value, |b: f64| b.max(*value)));
    }
    if best.is_none() && prefer_3d {
        return counter_max(counter, luid, false);
    }
    best.map(|v| v as f32)
}

fn counter_sum(counter: PDH_HCOUNTER, luid: &str) -> Option<u64> {
    let mut sum = 0.0;
    let mut any = false;
    for (name, value) in counter_items(counter) {
        if name.contains(luid) {
            sum += value;
            any = true;
        }
    }
    any.then_some(sum.max(0.0) as u64)
}

fn connect_wmi() -> Option<IWbemServices> {
    unsafe {
        let _ = CoInitializeSecurity(None, -1, None, None, RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOLE_AUTHENTICATION_CAPABILITIES(0), None);
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let services = locator.ConnectServer(&BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None).ok()?;
        let _ = CoSetProxyBlanket(&services, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOLE_AUTHENTICATION_CAPABILITIES(0));
        Some(services)
    }
}

fn first(services: &IWbemServices, query: &str) -> Option<IWbemClassObject> {
    unsafe {
        let enumerator = services.ExecQuery(&BSTR::from("WQL"), &BSTR::from(query), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None).ok()?;
        let mut item = [None];
        let mut got = 0u32;
        let _ = enumerator.Next(WBEM_INFINITE, &mut item, &mut got);
        (got > 0).then(|| item[0].clone()).flatten()
    }
}

fn prop(obj: &IWbemClassObject, name: windows::core::PCWSTR) -> Option<VARIANT> {
    unsafe {
        let mut value = VARIANT::default();
        obj.Get(name, 0, &mut value, None, None).ok()?;
        Some(value)
    }
}

fn as_f64(value: &VARIANT) -> Option<f64> {
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        match inner.vt {
            VT_I2 => Some(inner.Anonymous.iVal as f64),
            VT_UI2 => Some(inner.Anonymous.uiVal as f64),
            VT_I4 | VT_INT => Some(inner.Anonymous.lVal as f64),
            VT_UI4 => Some(inner.Anonymous.ulVal as f64),
            VT_R8 => Some(inner.Anonymous.dblVal),
            _ => None,
        }
    }
}

fn acpi_cpu(services: &IWbemServices) -> Option<f32> {
    let inst = first(services, "SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature")?;
    let raw = as_f64(&prop(&inst, w!("CurrentTemperature"))?)?;
    let c = (raw / 10.0 - 273.15) as f32;
    (c > 0.0 && c < 125.0).then_some(c)
}

/// Any elevated helper may write `%LOCALAPPDATA%\Smooth\cpu-temp.txt`. See `docs/cpu-temp-helper.md`.
fn helper_cpu() -> Option<f32> {
    let text = std::fs::read_to_string(util::data_dir().join("cpu-temp.txt")).ok()?;
    let mut temp = None;
    let mut unix_ms = None;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("cpu_temp=") {
            temp = v.parse::<f32>().ok();
        } else if let Some(v) = line.strip_prefix("unix_ms=") {
            unix_ms = v.parse::<u128>().ok();
        }
    }
    let t = temp?;
    let stamp = unix_ms?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    if now.saturating_sub(stamp) > 5000 {
        return None;
    }
    (t > 0.0 && t < 125.0).then_some(t)
}
