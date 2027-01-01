//! No background sampler. The frontend requests only counters it can see.
use crate::{state::State, stats::*};
use std::{collections::HashMap, fs, time::Instant};
#[derive(Default)]
pub struct Sampler {
    cpu: Option<(u64, u64)>,
    net: Option<(Instant, u64, u64)>,
    disk: HashMap<String, (Instant, u64)>,
    proc: HashMap<u32, u64>,
    ticks: u64,
}
fn read(p: &str) -> String {
    fs::read_to_string(p).unwrap_or_default()
}
// A PID from an old menu may have been reused. Pin the target before checking it.
pub fn terminate(instance: smooth_core::stats::Instance) {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let pid = instance.pid;
    if pid <= 1 || instance.started == 0 {
        return;
    }
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        return;
    }
    let handle = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    let line = read(&format!("/proc/{pid}/stat"));
    let start = line.rsplit_once(") ").and_then(|(_, s)| s.split_whitespace().nth(19)?.parse::<u64>().ok());
    if start == Some(instance.started) {
        unsafe {
            libc::syscall(libc::SYS_pidfd_send_signal, handle.as_raw_fd(), libc::SIGTERM, std::ptr::null::<libc::siginfo_t>(), 0);
        }
    }
}
fn nums(s: &str) -> Vec<u64> {
    s.split_whitespace().filter_map(|n| n.parse().ok()).collect()
}
impl Sampler {
    pub fn sample(&mut self, st: &mut State, visible: &[String], top: bool) {
        let want = |k: &str| visible.iter().any(|s| s == k);
        let s = &mut st.stats;
        s.uptime = read("/proc/uptime").split('.').next().and_then(|s| s.parse().ok()).unwrap_or(0);
        if want("Cpu") || top {
            let v = nums(read("/proc/stat").lines().next().unwrap_or_default());
            if v.len() >= 5 {
                let (total, idle) = (v.iter().take(8).sum::<u64>(), v[3] + v[4]);
                if let Some((t, i)) = self.cpu.replace((total, idle)) {
                    let dt = total.saturating_sub(t);
                    if dt > 0 {
                        s.cpu = 1. - (idle.saturating_sub(i) as f32 / dt as f32).min(1.);
                        st.cpu.push_back(s.cpu);
                        st.cpu.keep_latest(90);
                    }
                }
                if top {
                    st.top = self.processes(total);
                }
            }
        }
        if want("Memory") {
            let mem = read("/proc/meminfo");
            let get = |key: &str| mem.lines().find(|l| l.starts_with(key)).and_then(|l| nums(l).first().copied()).unwrap_or(0) * 1024;
            s.mem_total = get("MemTotal:");
            s.mem_used = s.mem_total.saturating_sub(get("MemAvailable:"));
        }
        if want("Network") {
            let raw = read("/proc/net/dev");
            st.adapters = raw.lines().filter_map(|l| l.split_once(':')).map(|(n, _)| n.trim()).filter(|n| *n != "lo").map(|n| Adapter { id: n.into(), name: n.into() }).collect();
            let preferred = st.cfg.bar.adapter.as_str();
            s.adapter = st.adapters.iter().find(|a| a.id == preferred).map(|a| a.id.clone()).unwrap_or_default();
            let (rx, tx) = raw
                .lines()
                .filter_map(|l| l.split_once(':'))
                .filter(|(name, _)| name.trim() != "lo" && (s.adapter.is_empty() || name.trim() == s.adapter))
                .map(|(_, n)| nums(n))
                .filter(|n| n.len() > 8)
                .fold((0, 0), |(a, b), n| (a + n[0], b + n[8]));
            if let Some((t, r, w)) = self.net.replace((Instant::now(), rx, tx)) {
                let dt = t.elapsed().as_secs_f64().max(0.001);
                s.down = rx.saturating_sub(r) as f64 / dt;
                s.up = tx.saturating_sub(w) as f64 / dt;
                st.traffic.push_back((s.down as f32, s.up as f32));
                st.traffic.keep_latest(90);
            }
        }
        if want("Disk") {
            let info = read("/proc/self/mountinfo");
            let mut disks = vec![];
            for l in info.lines() {
                let words: Vec<_> = l.split_whitespace().collect();
                if words.len() < 6 {
                    continue;
                }
                let mount = words[4].replace("\\040", " ");
                if mount != "/" && mount != "/home" && !mount.starts_with("/media/") && !mount.starts_with("/run/media/") && !mount.starts_with("/mnt/") {
                    continue;
                }
                let dev = words[2];
                let path = format!("/sys/dev/block/{dev}/stat");
                if !std::path::Path::new(&path).exists() && mount != "/" {
                    continue;
                }
                let Some(p) = std::ffi::CString::new(mount.as_str()).ok() else { continue };
                let mut v = unsafe { std::mem::zeroed::<libc::statvfs>() };
                if unsafe { libc::statvfs(p.as_ptr(), &mut v) } != 0 {
                    continue;
                }
                let ms = nums(&read(&path)).get(9).copied().unwrap_or(0);
                let busy = self.disk.insert(dev.into(), (Instant::now(), ms)).map_or(0., |(t, last)| (ms.saturating_sub(last) as f32 / (t.elapsed().as_secs_f32() * 1000.).max(1.)).min(1.));
                disks.push(Disk { letter: '/', label: mount, total: v.f_blocks * v.f_frsize, free: v.f_bavail * v.f_frsize, busy })
            }
            disks.sort_by_key(|d| d.label.len());
            s.disks = disks;
        }
    }
    fn processes(&mut self, ticks: u64) -> Vec<Process> {
        let delta = ticks.saturating_sub(self.ticks).max(1);
        self.ticks = ticks;
        let mut procs = HashMap::new();
        let mut list = vec![];
        for p in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Ok(pid) = p.file_name().to_string_lossy().parse() else { continue };
            let line = read(&format!("/proc/{pid}/stat"));
            let Some((name, tail)) = line.rsplit_once(") ") else { continue };
            let fields: Vec<_> = tail.split_whitespace().collect();
            let n = |i: usize| fields.get(i).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let total = n(11) + n(12);
            let memory = n(21) * unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
            if memory == 0 {
                continue;
            }
            let cpu = total.saturating_sub(*self.proc.get(&pid).unwrap_or(&total)) as f32 / delta as f32;
            procs.insert(pid, total);
            let all = if p.metadata().is_ok_and(|m| std::os::unix::fs::MetadataExt::uid(&m) == unsafe { libc::getuid() }) && pid > 1 && pid != std::process::id() && !name.ends_with("(gnome-shell") {
                vec![smooth_core::stats::Instance { pid, started: n(19) }]
            } else {
                vec![]
            };
            list.push(Process { all, exe: name.split_once('(').map_or(name, |s| s.1).into(), memory, cpu, ..Default::default() });
        }
        self.proc = procs;
        list
    }
}
trait Cap {
    fn keep_latest(&mut self, n: usize);
}
impl<T> Cap for std::collections::VecDeque<T> {
    fn keep_latest(&mut self, n: usize) {
        self.drain(..self.len().saturating_sub(n));
    }
}
