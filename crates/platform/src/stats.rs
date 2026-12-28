//! Processor, memory, disks, network traffic. Read only while something shows them.
mod nvidia;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Disk {
    pub letter: char,
    pub label: String,
    pub free: u64,
    pub total: u64,
    /// How much of the time the drive it is on was at work, 0–1.
    pub busy: f32,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stats {
    /// 0–1.
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disks: Vec<Disk>,
    /// The graphics card, when asked for; all `None` when it was not.
    pub gpu: smooth_core::gpu::Gpu,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub exe: String,
    pub cpu: f32,
    pub memory: u64,
}

#[derive(Default)]
pub struct Sampler {
    cpu: (u64, u64),
    net: Option<(u64, u64, Instant)>,
    /// Idle time and clock of each drive, by its number.
    drives: HashMap<u32, (i64, i64)>,
    /// `(creation_time, kernel + user)` per PID for `top()`.
    per_process: HashMap<u32, (u64, u64)>,
    process_total: u64,
    top_at: Option<Instant>,
    /// The PDH query of GPU engine use, opened on the first reading.
    gpu_query: Option<windows::Win32::System::Performance::PDH_HQUERY>,
    gpu_counter: Option<windows::Win32::System::Performance::PDH_HCOUNTER>,
    gpu_vram_counter: Option<windows::Win32::System::Performance::PDH_HCOUNTER>,
    nvidia: Option<nvidia::Nvidia>,
    /// The D3DKMT adapter handle of the card being shown, and its LUID.
    temp_adapter: Option<(u32, (u32, u32))>,
}

impl Drop for Sampler {
    fn drop(&mut self) {
        if let Some(q) = self.gpu_query.take() {
            unsafe {
                let _ = windows::Win32::System::Performance::PdhCloseQuery(q);
            }
        }
        if let Some((h, _)) = self.temp_adapter.take() {
            unsafe {
                let _ = windows::Wdk::Graphics::Direct3D::D3DKMTCloseAdapter(&windows::Wdk::Graphics::Direct3D::D3DKMT_CLOSEADAPTER { hAdapter: h });
            }
        }
    }
}

fn ft(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
fn cpu_times() -> (u64, u64) {
    let (mut i, mut k, mut u) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
    }
    // Kernel time includes idle time.
    (ft(i), ft(k) + ft(u))
}

impl Sampler {
    pub fn sample(&mut self, disks: bool, disk_activity: bool, gpu: bool) -> Stats {
        let (idle, total) = cpu_times();
        let (di, dt) = (idle.saturating_sub(self.cpu.0), total.saturating_sub(self.cpu.1));
        let first = self.cpu.1 == 0;
        self.cpu = (idle, total);
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut m);
        }
        let (rx, tx) = traffic();
        let now = Instant::now();
        let (mut down, mut up) = (0.0, 0.0);
        if let Some((r0, t0, at)) = self.net {
            let s = (now - at).as_secs_f64().max(0.001);
            (down, up) = (rx.saturating_sub(r0) as f64 / s, tx.saturating_sub(t0) as f64 / s);
        }
        self.net = Some((rx, tx, now));
        let mut list = if disks { self::disks() } else { vec![] };
        if disk_activity && !list.is_empty() {
            self.activity(&mut list);
        } else {
            self.drives.clear();
        }
        Stats {
            cpu: if first || dt == 0 { 0.0 } else { 1.0 - di as f32 / dt as f32 },
            mem_used: m.ullTotalPhys - m.ullAvailPhys,
            mem_total: m.ullTotalPhys,
            disks: list,
            gpu: if gpu { self.gpu() } else { Default::default() },
            down,
            up,
        }
    }

    /// Partitions of one drive share its activity, as in Task Manager.
    fn activity(&mut self, disks: &mut [Disk]) {
        let mut seen = std::collections::HashMap::new();
        for d in disks {
            let Some(n) = drive(d.letter) else { continue };
            let Some(now) = seen.get(&n).copied().or_else(|| drive_times(n)) else { continue };
            seen.insert(n, now);
            d.busy = self.drives.get(&n).map_or(0.0, |was| busy(*was, now));
        }
        self.drives = seen;
    }

    /// One reading of the graphics card. Load and dedicated memory from PDH,
    /// the memory total (dedicated only, never shared system memory) from
    /// DXGI, temperature from the kernel adapter perf data.
    fn gpu(&mut self) -> smooth_core::gpu::Gpu {
        let (total, luid, is_nvidia) = adapter();
        let load = self.gpu_load(luid);
        let used = self.gpu_dedicated(luid);
        let temp_c = luid.and_then(|l| self.gpu_temp(l, is_nvidia));
        let mut gpu = smooth_core::gpu::Gpu { load, vram_used: used, vram_total: total, temp_c, ..Default::default() };
        if is_nvidia {
            if let Some(card) = &self.nvidia {
                card.sample(&mut gpu);
            }
        }
        gpu
    }

    /// GPU load as Task Manager reckons it for this adapter: engines of a
    /// type added, the busiest type taken (see `core::gpu::load_from_engines`).
    fn gpu_load(&mut self, luid: Option<(u32, u32)>) -> Option<f32> {
        let c = self.gpu_counter.or_else(|| {
            let c = self.add_counter(w!(r"\GPU Engine(*)\Utilization Percentage"))?;
            self.gpu_counter = Some(c);
            Some(c)
        })?;
        smooth_core::gpu::load_from_engines(&self.gpu_values(c)?, luid)
    }

    // DXGI CurrentUsage is per-process. Never substitute that or another GPU's usage.
    fn gpu_dedicated(&mut self, luid: Option<(u32, u32)>) -> Option<u64> {
        let c = self.gpu_vram_counter.or_else(|| {
            let c = self.add_counter(w!(r"\GPU Adapter Memory(*)\Dedicated Usage"))?;
            self.gpu_vram_counter = Some(c);
            Some(c)
        })?;
        smooth_core::gpu::dedicated_for(&self.gpu_values(c)?, luid?)
    }

    /// Core temperature as the kernel adapter perf data tells it, in tenths
    /// of a degree. Only an adapter we could open gives one.
    fn gpu_temp(&mut self, luid: (u32, u32), is_nvidia: bool) -> Option<f32> {
        use windows::Wdk::Graphics::Direct3D::*;
        unsafe {
            if !matches!(self.temp_adapter, Some((_, l)) if l == luid) {
                self.nvidia = None;
                if let Some((h, _)) = self.temp_adapter.take() {
                    let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: h });
                }
                let mut open = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: windows::Win32::Foundation::LUID { LowPart: luid.0, HighPart: luid.1 as i32 }, hAdapter: 0 };
                if D3DKMTOpenAdapterFromLuid(&mut open).0 != 0 {
                    return None;
                }
                self.temp_adapter = Some((open.hAdapter, luid));
                if is_nvidia {
                    self.nvidia = nvidia::Nvidia::open(open.hAdapter);
                }
            }
            let h = self.temp_adapter?.0;
            let mut perf = D3DKMT_ADAPTER_PERFDATA::default();
            let mut query = D3DKMT_QUERYADAPTERINFO {
                hAdapter: h,
                Type: KMTQAITYPE_ADAPTERPERFDATA,
                pPrivateDriverData: std::ptr::from_mut(&mut perf).cast(),
                PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
            };
            if D3DKMTQueryAdapterInfo(&mut query).0 != 0 {
                return None;
            }
            smooth_core::gpu::temp_c(perf.Temperature)
        }
    }

    fn add_counter(&mut self, path: windows::core::PCWSTR) -> Option<windows::Win32::System::Performance::PDH_HCOUNTER> {
        use windows::Win32::System::Performance::*;
        unsafe {
            let q = self.ensure_gpu_query()?;
            let mut c = PDH_HCOUNTER::default();
            if PdhAddEnglishCounterW(q, path, 0, &mut c) != 0 {
                return None;
            }
            // A first collection primes percentage counters, which need two looks.
            let _ = PdhCollectQueryData(q);
            Some(c)
        }
    }

    fn ensure_gpu_query(&mut self) -> Option<windows::Win32::System::Performance::PDH_HQUERY> {
        use windows::Win32::System::Performance::*;
        unsafe {
            if self.gpu_query.is_none() {
                let mut q = PDH_HQUERY::default();
                if PdhOpenQueryW(PCWSTR::null(), 0, &mut q) != 0 {
                    return None;
                }
                self.gpu_query = Some(q);
            }
            self.gpu_query
        }
    }

    /// Every instance of a PDH counter, freshly collected, names included.
    fn gpu_values(&mut self, c: windows::Win32::System::Performance::PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
        use windows::Win32::System::Performance::*;
        unsafe {
            if PdhCollectQueryData(self.gpu_query?) != 0 {
                return None;
            }
            let mut size = 0u32;
            let mut count = 0u32;
            PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if size == 0 {
                return None;
            }
            let mut buf = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); (size as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>())];
            if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut count, Some(buf.as_mut_ptr())) != 0 {
                return None;
            }
            let mut out = Vec::with_capacity(count as usize);
            for it in buf.get(..count as usize)? {
                if it.FmtValue.CStatus <= 1 && it.FmtValue.Anonymous.doubleValue.is_finite() {
                    let name = if it.szName.is_null() { String::new() } else { it.szName.to_string().unwrap_or_default() };
                    out.push((name, it.FmtValue.Anonymous.doubleValue));
                }
            }
            Some(out)
        }
    }

    /// Drop cached per-process timings so reopening the widget starts fresh.
    pub fn clear_top(&mut self) {
        self.per_process.clear();
        self.process_total = 0;
        self.top_at = None;
    }

    /// The hungriest programs, processes of one program added together.
    pub fn top(&mut self, n: usize, by_memory: bool) -> Vec<Process> {
        let now = Instant::now();
        // When the widget was closed (e.g. with no stats island on the bar), old deltas are stale.
        if self.top_at.is_some_and(|t| now.saturating_duration_since(t) > Duration::from_secs(5)) {
            self.clear_top();
        }
        let mut by_exe: HashMap<String, (f32, u64)> = HashMap::new();
        let mut seen = HashMap::with_capacity(self.per_process.len());
        let (_, total) = cpu_times();
        let dt = total.saturating_sub(self.process_total).max(1);
        let mut buf = [0u16; 1024];
        unsafe {
            let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return vec![] };
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(s, &mut e).is_ok();
            while more {
                let pid = e.th32ProcessID;
                if let Some(p) = (pid > 4).then(|| OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()).flatten() {
                    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
                    let _ = GetProcessMemoryInfo(p, &mut c as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32);
                    let (mut a, mut b, mut k, mut u) = Default::default();
                    let _ = GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u);
                    let mut len = buf.len() as u32;
                    let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).map(|_| String::from_utf16_lossy(&buf[..len as usize])).unwrap_or_default();
                    let _ = CloseHandle(p);
                    let (created, used) = (ft(a), ft(k) + ft(u));
                    let cpu = process_cpu(self.per_process.get(&pid).copied(), created, used, dt);
                    seen.insert(pid, (created, used));
                    if !exe.is_empty() {
                        let entry = by_exe.entry(exe).or_insert((0.0, 0));
                        entry.0 += cpu;
                        entry.1 += c.PrivateUsage as u64;
                    }
                }
                more = Process32NextW(s, &mut e).is_ok();
            }
            let _ = CloseHandle(s);
        }
        self.per_process = seen;
        self.process_total = total;
        self.top_at = Some(now);
        let mut out: Vec<Process> = by_exe.into_iter().map(|(exe, (cpu, memory))| Process { exe, cpu, memory }).collect();
        if by_memory {
            out.sort_by_key(|p| std::cmp::Reverse(p.memory));
        } else {
            out.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)));
        }
        out.truncate(n);
        out
    }
}

/// The card to show: its dedicated memory total (never the shared system
/// memory a budget folds in), its LUID, and whether it supports NVIDIA telemetry.
/// A discrete card wins over an integrated one by dedicated memory.
fn adapter() -> (Option<u64>, Option<(u32, u32)>, bool) {
    use smooth_core::gpu::Adapter;
    use windows::Win32::Graphics::Dxgi::*;
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return (None, None, false) };
        let mut found: Vec<(Adapter, bool)> = vec![];
        for i in 0..16u32 {
            let Ok(adapter) = factory.EnumAdapters1(i) else { break };
            let Ok(desc) = adapter.GetDesc1() else { continue };
            let software = desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0;
            let info = Adapter { dedicated: desc.DedicatedVideoMemory as u64, luid: (desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart as u32), software };
            found.push((info, desc.VendorId == 0x10de));
        }
        let Some(at) = smooth_core::gpu::pick_adapter(&found.iter().map(|(a, _)| *a).collect::<Vec<_>>()) else { return (None, None, false) };
        let (info, nvidia) = &found[at];
        ((info.dedicated > 0).then_some(info.dedicated), Some(info.luid), *nvidia)
    }
}

fn process_cpu(old: Option<(u64, u64)>, created: u64, used: u64, dt: u64) -> f32 {
    match old {
        // Ignore a reused PID so a new process does not inherit an old one's CPU delta.
        Some((old_created, old_used)) if old_created == created && dt > 0 => used.saturating_sub(old_used) as f32 / dt as f32,
        _ => 0.0,
    }
}

fn traffic() -> (u64, u64) {
    unsafe {
        // Only the interface that leads to the internet; virtual ones would count twice.
        let mut i = 0u32;
        if GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut i) != 0 {
            return (0, 0);
        }
        let mut row = MIB_IF_ROW2 { InterfaceIndex: i, ..Default::default() };
        if GetIfEntry2(&mut row).is_err() {
            return (0, 0);
        }
        (row.InOctets, row.OutOctets)
    }
}

/// The part of the time between two readings of (idle time, clock) that was not idle.
fn busy(was: (i64, i64), now: (i64, i64)) -> f32 {
    let (idle, time) = (now.0 - was.0, now.1 - was.1);
    if time <= 0 {
        return 0.0;
    }
    (1.0 - idle as f64 / time as f64).clamp(0.0, 1.0) as f32
}
/// Ask a drive something that needs no rights and does not wake it up.
fn ask<T: Default>(path: &str, code: u32) -> Option<T> {
    unsafe {
        let h = CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let (mut out, mut n) = (T::default(), 0u32);
        let done = DeviceIoControl(h, code, None, 0, Some(&mut out as *mut T as _), size_of::<T>() as u32, Some(&mut n), None);
        let _ = CloseHandle(h);
        done.ok().map(|_| out)
    }
}
/// The number of the drive a letter is on. A volume over several drives has none.
fn drive(letter: char) -> Option<u32> {
    ask::<STORAGE_DEVICE_NUMBER>(&format!(r"\\.\{letter}:"), IOCTL_STORAGE_GET_DEVICE_NUMBER).map(|d| d.DeviceNumber)
}
fn drive_times(n: u32) -> Option<(i64, i64)> {
    ask::<DISK_PERFORMANCE>(&format!(r"\\.\PhysicalDrive{n}"), IOCTL_DISK_PERFORMANCE).map(|p| (p.IdleTime, p.QueryTime))
}

/// The letters of the disks that are built in, or behave like it.
pub(crate) fn fixed() -> Vec<char> {
    const FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let letters = (0..26u32).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i as u8) as char);
    letters.filter(|l| unsafe { GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) == FIXED }).collect()
}
pub fn disks() -> Vec<Disk> {
    fixed()
        .into_iter()
        .filter_map(|letter| unsafe {
            let root = HSTRING::from(format!("{letter}:\\"));
            let (mut free, mut total) = (0u64, 0u64);
            GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None).ok()?;
            let mut b = [0u16; 64];
            let _ = GetVolumeInformationW(&root, Some(&mut b), None, None, None, None);
            (total > 0).then(|| Disk { letter, label: crate::util::text(&b), free, total, busy: 0.0 })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a Windows NVIDIA GPU with power telemetry"]
    fn live_gpu_power() {
        let mut sampler = Sampler::default();
        assert_eq!(sampler.sample(false, false, false).gpu, Default::default());
        assert!(sampler.nvidia.is_none());
        for _ in 0..5 {
            let gpu = sampler.sample(false, false, true).gpu;
            println!("{gpu:?}");
            assert!(gpu.power_mw.is_some(), "No NVIDIA power reading");
            std::thread::sleep(Duration::from_secs(1));
        }
        assert_eq!(sampler.sample(false, false, false).gpu, Default::default());
    }

    #[test]
    fn activity_is_the_time_not_idle() {
        assert_eq!(busy((0, 0), (75, 100)), 0.25);
        assert_eq!(busy((50, 100), (50, 200)), 1.0);
        // The two clocks are not read at the very same moment.
        assert_eq!(busy((0, 0), (101, 100)), 0.0);
        assert_eq!(busy((10, 100), (10, 100)), 0.0);
        // After a drive was taken out and another has its number.
        assert_eq!(busy((500, 900), (1, 2)), 0.0);
    }
    #[test]
    fn process_cpu_ignores_reused_pids_and_clears_state() {
        assert_eq!(process_cpu(None, 10, 50, 100), 0.0);
        assert_eq!(process_cpu(Some((10, 20)), 10, 45, 100), 0.25);
        assert_eq!(process_cpu(Some((10, 20)), 99, 45, 100), 0.0);
        let mut s = Sampler::default();
        s.process_total = 123;
        s.top_at = Some(Instant::now());
        s.per_process.insert(42, (10, 20));
        s.clear_top();
        assert!(s.per_process.is_empty());
        assert_eq!(s.process_total, 0);
        assert!(s.top_at.is_none());
    }
    #[test]
    fn sample_skips_disks_and_clears_drive_history_when_unused() {
        let mut s = Sampler::default();
        s.drives.insert(0, (10, 20));
        let out = s.sample(false, false, false);
        assert!(out.disks.is_empty());
        assert_eq!(out.gpu, Default::default());
        assert!(s.drives.is_empty());
    }
}
