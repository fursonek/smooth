//! Processor, memory, disks, network traffic. Read only while something shows them.
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Power::{CallNtPowerInformation, ProcessorInformation};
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
    /// Effective CPU clock in MHz, when requested and available.
    pub cpu_mhz: Option<u32>,
    /// GPU utilization (0–1) for the primary hardware adapter, when requested and available.
    pub gpu: Option<f32>,
    /// Dedicated GPU VRAM in bytes for that same adapter.
    pub vram_used: Option<u64>,
    pub vram_total: u64,
    pub gpu_name: String,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disks: Vec<Disk>,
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
    pdh: Option<Pdh>,
    pdh_tried: bool,
    gpu_info: Option<GpuInfo>,
    gpu_tried: bool,
    /// 8-byte aligned scratch buffer for `PDH_FMT_COUNTERVALUE_ITEM_W`.
    gpu_buf: Vec<u64>,
}

struct GpuInfo {
    /// Lowercase PDH instance fragment, e.g. `luid_0x00000000_0x00012345`.
    luid_tag: String,
    vram_total: u64,
    name: String,
}

struct Pdh {
    query: PDH_HQUERY,
    cpu_perf: PDH_HCOUNTER,
    gpu_eng: PDH_HCOUNTER,
    gpu_mem: PDH_HCOUNTER,
    base_mhz: u32,
}

unsafe impl Send for Pdh {}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe {
            let _ = PdhCloseQuery(self.query);
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPowerInfo {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    mhz_limit: u32,
    max_idle_state: u32,
    current_idle_state: u32,
}

fn cpu_power() -> Option<(u32, u32)> {
    let mut sys = SYSTEM_INFO::default();
    unsafe { GetSystemInfo(&mut sys) };
    let n = sys.dwNumberOfProcessors.max(1) as usize;
    let mut info = vec![ProcessorPowerInfo::default(); n];
    let status = unsafe { CallNtPowerInformation(ProcessorInformation, None, 0, Some(info.as_mut_ptr() as _), (n * size_of::<ProcessorPowerInfo>()) as u32) };
    status.is_ok().then(|| (info[0].max_mhz, info[0].current_mhz))
}

fn pdh_items(counter: PDH_HCOUNTER, buf: &mut Vec<u64>, mut f: impl FnMut(&str, f64)) -> bool {
    if counter.is_invalid() {
        return false;
    }
    unsafe {
        let (mut size, mut count) = (0u32, 0u32);
        let _ = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
        if size == 0 {
            return false;
        }
        let words = (size as usize).div_ceil(size_of::<u64>());
        buf.resize(words, 0);
        let status = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W));
        if status != 0 {
            return false;
        }
        let items = std::slice::from_raw_parts(buf.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W, count as usize);
        let mut any = false;
        for it in items {
            if it.FmtValue.CStatus != 0 || it.szName.is_null() {
                continue;
            }
            if let Ok(name) = it.szName.to_string() {
                any = true;
                f(&name, it.FmtValue.Anonymous.doubleValue.max(0.0));
            }
        }
        any
    }
}

/// Primary hardware GPU metadata (LUID, dedicated VRAM capacity, display name) via DXGI.
fn primary_gpu() -> Option<GpuInfo> {
    unsafe {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        let mut best: Option<GpuInfo> = None;
        let mut i = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            i += 1;
            let Ok(desc) = adapter.GetDesc1() else { continue };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let total = desc.DedicatedVideoMemory as u64;
            if best.as_ref().is_some_and(|b| b.vram_total >= total) {
                continue;
            }
            let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..end]);
            let luid = desc.AdapterLuid;
            let luid_tag = format!("luid_0x{:08x}_0x{:08x}", luid.HighPart as u32, luid.LowPart);
            best = Some(GpuInfo { luid_tag, vram_total: total, name });
        }
        best
    }
}

impl Pdh {
    fn open() -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            let mut cpu_perf = PDH_HCOUNTER::default();
            let mut gpu_eng = PDH_HCOUNTER::default();
            let mut gpu_mem = PDH_HCOUNTER::default();
            let _ = PdhAddEnglishCounterW(query, &HSTRING::from(r"\Processor Information(_Total)\% Processor Performance"), 0, &mut cpu_perf);
            let _ = PdhAddEnglishCounterW(query, &HSTRING::from(r"\GPU Engine(*)\Utilization Percentage"), 0, &mut gpu_eng);
            let _ = PdhAddEnglishCounterW(query, &HSTRING::from(r"\GPU Adapter Memory(*)\Dedicated Usage"), 0, &mut gpu_mem);
            // Prime rate counters so the next sample has a baseline.
            let _ = PdhCollectQueryData(query);
            let base_mhz = cpu_power().map_or(0, |p| p.0);
            Some(Self { query, cpu_perf, gpu_eng, gpu_mem, base_mhz })
        }
    }
    fn read(&mut self, buf: &mut Vec<u64>, want_clock: bool, luid_tag: Option<&str>) -> (Option<u32>, Option<f32>, Option<u64>) {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return (want_clock.then(|| cpu_power().map(|p| p.1)).flatten().filter(|m| *m > 0), None, None);
            }
            let cpu_mhz = if want_clock {
                let mut val = PDH_FMT_COUNTERVALUE::default();
                if !self.cpu_perf.is_invalid() && self.base_mhz > 0 && PdhGetFormattedCounterValue(self.cpu_perf, PDH_FMT_DOUBLE, None, &mut val) == 0 {
                    Some((self.base_mhz as f64 * (val.Anonymous.doubleValue / 100.0)).round().clamp(0.0, u32::MAX as f64) as u32)
                } else {
                    cpu_power().map(|p| p.1).filter(|m| *m > 0)
                }
            } else {
                None
            };
            let (gpu, vram_used) = if let Some(tag) = luid_tag {
                // Filter strictly to the selected adapter's LUID, sum per engine type, and take the busiest (like Task Manager).
                let mut by_eng: HashMap<String, f64> = HashMap::new();
                let ok_eng = pdh_items(self.gpu_eng, buf, |name, v| {
                    let low = name.to_ascii_lowercase();
                    if !low.contains(tag) {
                        return;
                    }
                    let eng = low.split("engtype_").nth(1).unwrap_or("other").to_string();
                    *by_eng.entry(eng).or_default() += v;
                });
                let load = (ok_eng && !by_eng.is_empty()).then(|| by_eng.values().copied().fold(0.0f64, f64::max).clamp(0.0, 100.0) as f32 / 100.0);

                // Dedicated VRAM usage from the exact same adapter LUID as vram_total and gpu_name.
                let mut mem: Option<u64> = None;
                pdh_items(self.gpu_mem, buf, |name, v| {
                    if name.to_ascii_lowercase().contains(tag) {
                        let bytes = v as u64;
                        mem = Some(mem.map_or(bytes, |m| m.max(bytes)));
                    }
                });
                (load, mem)
            } else {
                (None, None)
            };
            (cpu_mhz, gpu, vram_used)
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
    pub fn sample(&mut self, disks: bool, disk_activity: bool, cpu_clock: bool, gpu: bool) -> Stats {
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
        let (cpu_mhz, gpu_load, vram_used, vram_total, gpu_name) = if cpu_clock || gpu {
            if gpu && !self.gpu_tried {
                self.gpu_tried = true;
                self.gpu_info = primary_gpu();
            }
            if !self.pdh_tried {
                self.pdh_tried = true;
                self.pdh = Pdh::open();
            }
            let tag = gpu.then(|| self.gpu_info.as_ref().map(|g| g.luid_tag.as_str())).flatten();
            let (mhz, load, used) = match self.pdh.as_mut() {
                Some(p) => p.read(&mut self.gpu_buf, cpu_clock, tag),
                None => (cpu_clock.then(|| cpu_power().map(|p| p.1)).flatten().filter(|m| *m > 0), None, None),
            };
            let (total, name) = if gpu { self.gpu_info.as_ref().map_or((0, String::new()), |g| (g.vram_total, g.name.clone())) } else { (0, String::new()) };
            (mhz, load, used, total, name)
        } else {
            // Release PDH query and cached buffer when nothing displays clock or GPU.
            self.pdh = None;
            self.pdh_tried = false;
            self.gpu_buf.clear();
            (None, None, None, 0, String::new())
        };
        Stats {
            cpu: if first || dt == 0 { 0.0 } else { 1.0 - di as f32 / dt as f32 },
            cpu_mhz,
            gpu: gpu_load,
            vram_used,
            vram_total,
            gpu_name,
            mem_used: m.ullTotalPhys - m.ullAvailPhys,
            mem_total: m.ullTotalPhys,
            disks: list,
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
        let mut s = Sampler { process_total: 123, top_at: Some(Instant::now()), ..Default::default() };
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
        let out = s.sample(false, false, false, false);
        assert!(out.cpu_mhz.is_none() && out.gpu.is_none() && out.vram_used.is_none() && s.pdh.is_none());
        assert!(out.disks.is_empty());
        assert!(s.drives.is_empty());
    }
}
