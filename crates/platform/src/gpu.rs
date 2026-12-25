use std::collections::HashMap;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Performance::*;

#[derive(Default)]
pub struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    memory: PDH_HCOUNTER,
    adapter: Option<Adapter>,
    misses: u8,
}

impl Drop for Gpu {
    fn drop(&mut self) {
        if !self.query.0.is_null() {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}

impl Gpu {
    pub fn sample(&mut self, details: bool) -> (Vec<(String, f32)>, Details) {
        let mut samples = self.read().unwrap_or_default();
        if self.adapter.is_none() && !samples.is_empty() {
            self.adapter = choose(adapters(), &samples);
        }
        let Some(adapter) = self.adapter.as_ref() else { return Default::default() };
        samples.retain(|(name, _)| adapter.matches(name));
        if samples.is_empty() {
            self.misses += 1;
            if self.misses >= 3 {
                self.adapter = None;
                self.misses = 0;
            }
            return Default::default();
        }
        self.misses = 0;
        let info = if details { details_for(&samples, self.memory, adapter) } else { Details::default() };
        (engines(samples.into_iter()), info)
    }

    fn read(&mut self) -> Option<Vec<(String, f64)>> {
        unsafe {
            if self.query.0.is_null() {
                if PdhOpenQueryW(PCWSTR::null(), 0, &mut self.query) != 0 {
                    return None;
                }
                if PdhAddEnglishCounterW(self.query, w!(r"\GPU Engine(*)\Utilization Percentage"), 0, &mut self.counter) != 0 {
                    *self = Self::default();
                    return None;
                }
                PdhAddEnglishCounterW(self.query, w!(r"\GPU Adapter Memory(*)\Dedicated Usage"), 0, &mut self.memory);
            }
            if PdhCollectQueryData(self.query) != 0 {
                *self = Self::default();
                return None;
            }
            values(self.counter)
        }
    }
}

fn values(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
    if counter.0.is_null() {
        return None;
    }
    unsafe {
        let (mut bytes, mut count) = (0, 0);
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None) != PDH_MORE_DATA {
            return None;
        }
        // PDH stores the names after the aligned array in this same buffer.
        let mut items = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>())];
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(items.as_mut_ptr())) != 0 {
            return None;
        }
        Some(
            items
                .get(..count as usize)?
                .iter()
                .filter_map(|item| {
                    if item.FmtValue.CStatus > 1 || item.szName.is_null() {
                        return None;
                    }
                    Some((item.szName.to_string().ok()?, item.FmtValue.Anonymous.doubleValue))
                })
                .collect(),
        )
    }
}

// Sum processes on the same hardware engine, then take the busiest engine per type.
fn engines(samples: impl Iterator<Item = (String, f64)>) -> Vec<(String, f32)> {
    let mut totals = HashMap::new();
    for (name, value) in samples {
        if !value.is_finite() || value < 0.0 {
            continue;
        }
        if let Some((_, engine)) = name.split_once("_luid_") {
            *totals.entry(engine.to_owned()).or_insert(0.0) += value;
        }
    }
    let mut types = HashMap::new();
    for (engine, value) in totals {
        if let Some((_, kind)) = engine.split_once("_engtype_") {
            let peak = types.entry(kind.replace('_', " ")).or_insert(0.0f32);
            *peak = peak.max((value as f32 / 100.0).min(1.0));
        }
    }
    let mut sorted: Vec<_> = types.into_iter().collect();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    sorted
}

#[test]
fn separate_adapters_and_parallel_engines() {
    let data = [
        ("pid_1_luid_a_phys_0_eng_0_engtype_3D", 35.),
        ("pid_2_luid_a_phys_0_eng_0_engtype_3D", 40.),
        ("pid_1_luid_b_phys_0_eng_0_engtype_3D", 60.),
        ("pid_1_luid_a_phys_0_eng_1_engtype_Copy", 12.),
        ("invalid", 99.),
    ];
    assert_eq!(engines(data.into_iter().map(|(k, v)| (k.into(), v))), vec![("3D".into(), 0.75), ("Copy".into(), 0.12)]);
}

#[test]
#[ignore = "requires Windows GPU engine counters"]
fn live_gpu() {
    let mut g = Gpu::default();
    g.sample(true);
    let mut names = std::collections::BTreeSet::new();
    for _ in 0..15 {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let (loads, info) = g.sample(true);
        println!("{} {:?} {:?} {:?}", info.name, loads.first(), info.used, info.temperature);
        assert!(!loads.is_empty());
        assert!(!info.name.is_empty());
        names.insert(info.name);
    }
    assert_eq!(names.len(), 1);
    assert!(!names.first().unwrap().contains("Basic Render"));
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Details {
    pub name: String,
    pub used: Option<u64>,
    pub total: u64,
    pub temperature: Option<u32>,
    pub apps: Vec<(String, f32)>,
}

use windows::Win32::Graphics::Dxgi::*;

#[derive(Default)]
struct Adapter {
    id: String,
    index: u32,
    name: String,
    total: u64,
    software: bool,
    luid: windows::Win32::Foundation::LUID,
}
impl Adapter {
    fn matches(&self, name: &str) -> bool {
        name.split_once("_luid_").and_then(|(_, key)| key.split_once("_eng_")).is_some_and(|(id, _)| id.eq_ignore_ascii_case(&self.id))
    }
}

fn adapters() -> Vec<Adapter> {
    let mut list = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return list };
        while let Ok(a) = factory.EnumAdapters1(list.len() as u32) {
            let Ok(d) = a.GetDesc1() else { break };
            let luid = d.AdapterLuid;
            list.push(Adapter {
                index: 0,
                id: format!("0x{:08X}_0x{:08X}", luid.HighPart as u32, luid.LowPart),
                name: String::from_utf16_lossy(&d.Description).trim_end_matches(char::from(0)).into(),
                total: d.DedicatedVideoMemory as u64,
                software: d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || (d.VendorId == 0x1414 && d.DeviceId == 0x8c),
                luid,
            });
        }
    }
    list
}

// Device selection must not depend on instantaneous load, even at idle.
fn choose(devices: Vec<Adapter>, samples: &[(String, f64)]) -> Option<Adapter> {
    devices
        .into_iter()
        .filter(|d| !d.software)
        .filter_map(|mut d| {
            d.index = samples
                .iter()
                .filter_map(|(name, _)| {
                    let (id, rest) = name.split_once("_luid_")?.1.split_once("_phys_")?;
                    if !id.eq_ignore_ascii_case(&d.id) {
                        return None;
                    }
                    rest.split_once("_eng_")?.0.parse::<u32>().ok()
                })
                .min()?;
            d.id.push_str(&format!("_phys_{}", d.index));
            Some(d)
        })
        .max_by_key(|d| d.total)
}

fn details_for(samples: &[(String, f64)], memory: PDH_HCOUNTER, device: &Adapter) -> Details {
    let mut info = Details { name: device.name.clone(), total: device.total, ..Default::default() };
    let adapter = &device.id;

    let mut apps = HashMap::new();
    let mut paths = HashMap::new();
    for (name, v) in samples {
        if *v <= 0.0 {
            continue;
        }
        let Some((pid, engine)) = name.split_once("_luid_") else { continue };
        let Some(pid) = pid.strip_prefix("pid_").and_then(|s| s.parse::<u32>().ok()) else { continue };
        let Some(path) = paths.entry(pid).or_insert_with(|| crate::util::process_path(pid)) else { continue };
        let loads = apps.entry(path.clone()).or_insert_with(HashMap::new);
        *loads.entry(engine).or_insert(0.0f32) += *v as f32 / 100.0;
    }
    info.apps = apps.into_iter().map(|(exe, m)| (exe, m.into_values().fold(0.0, f32::max).min(1.0))).collect();
    info.apps.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    info.apps.truncate(6);
    let id = format!("luid_{adapter}");
    info.used = values(memory).and_then(|rows| rows.into_iter().find(|x| x.0.eq_ignore_ascii_case(&id)).map(|x| x.1 as u64));
    let luid = device.luid;
    use windows::Wdk::Graphics::Direct3D::*;
    unsafe {
        let mut open = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: luid, ..Default::default() };
        if D3DKMTOpenAdapterFromLuid(&mut open).is_ok() {
            let mut data = D3DKMT_ADAPTER_PERFDATA { PhysicalAdapterIndex: device.index, ..Default::default() };
            let mut request =
                D3DKMT_QUERYADAPTERINFO { hAdapter: open.hAdapter, Type: KMTQAITYPE_ADAPTERPERFDATA, pPrivateDriverData: (&raw mut data).cast(), PrivateDriverDataSize: size_of_val(&data) as u32 };
            let result = D3DKMTQueryAdapterInfo(&mut request);
            let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: open.hAdapter });
            if result.is_ok() && (1..=1500).contains(&data.Temperature) {
                info.temperature = Some((data.Temperature + 5) / 10);
            }
        }
    }
    info
}
#[test]
fn software_renderer_never_displaces_hardware() {
    for load in [0., 1., 100.] {
        let devices = vec![
            Adapter { id: "basic".into(), total: u64::MAX, software: true, ..Default::default() },
            Adapter { id: "integrated".into(), total: 1, ..Default::default() },
            Adapter { id: "discrete".into(), total: 8, ..Default::default() },
        ];
        let rows = vec![
            ("pid_1_luid_basic_phys_0_eng_0_engtype_3D".into(), 100.),
            ("pid_2_luid_integrated_phys_0_eng_0_engtype_3D".into(), 80.),
            ("pid_3_luid_discrete_phys_1_eng_0_engtype_3D".into(), load),
        ];
        let chosen = choose(devices, &rows).unwrap();
        assert_eq!(chosen.id, "discrete_phys_1");
        assert_eq!(chosen.index, 1);
        assert_eq!(engines(rows.into_iter().filter(|(n, _)| chosen.matches(n)))[0].1, load as f32 / 100.);
    }
}
