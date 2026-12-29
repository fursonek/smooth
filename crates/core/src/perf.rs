//! Pure logic for the Performance Island: overlay visibility, monitor selection,
//! GPU adapter aggregation, sliding-window FPS calculation, and formatting.
use crate::config::PerfMode;
use crate::i18n;
use std::collections::{BTreeMap, VecDeque};

/// Availability status of non-invasive ETW frame-rate telemetry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FpsStatus {
    /// Telemetry is stopped (island disabled or hidden).
    #[default]
    Off,
    /// ETW session is running and listening for foreground Present events.
    Active,
    /// Windows denied starting the ETW session (requires Performance Log Users or admin).
    NeedsAccess,
    /// ETW session failed to start or is unsupported on this system.
    Unavailable,
}

/// Decides which single monitor (if any) should display the Performance Island.
/// Guarantees at most one island across multi-monitor setups.
pub fn target_monitor(mode: PerfMode, main: isize, active_monitor: isize, covered: &[isize], monitors: &[isize]) -> Option<isize> {
    if monitors.is_empty() {
        return None;
    }
    let valid = |id: isize| monitors.contains(&id);
    match mode {
        PerfMode::Off => None,
        PerfMode::Everywhere => {
            if valid(active_monitor) {
                Some(active_monitor)
            } else if valid(main) {
                Some(main)
            } else {
                monitors.first().copied()
            }
        }
        PerfMode::Fullscreen => {
            if valid(active_monitor) && covered.contains(&active_monitor) {
                Some(active_monitor)
            } else {
                covered.iter().copied().find(|id| valid(*id))
            }
        }
    }
}

/// Top-center rectangle calculation for the Performance Island.
/// Keeps it centered horizontally at the top and avoids overlapping a visible top bar.
pub fn top_center_rect(screen_w: f32, screen_h: f32, size: (f32, f32), margin: f32, top_bar_bottom: f32) -> (f32, f32, f32, f32) {
    let w = size.0.min((screen_w - margin * 2.0).max(1.0));
    let h = size.1.min((screen_h - margin * 2.0).max(1.0));
    let x = ((screen_w - w) / 2.0).round();
    let min_y = if top_bar_bottom > 0.0 { top_bar_bottom + margin } else { margin };
    let y = min_y.min((screen_h - h - margin).max(margin)).round();
    (x, y, w, h)
}

/// Parses a Windows PDH GPU Engine instance name such as
/// `pid_1234_luid_0x00000000_0x00012ABC_phys_0_eng_0_engtype_3D`
/// into `(adapter_luid, engine_type)`.
pub fn parse_gpu_instance(name: &str) -> Option<(u64, &str)> {
    let luid_part = name.split("luid_").nth(1)?;
    let mut parts = luid_part.split('_');
    let high_s = parts.next()?;
    let low_s = parts.next()?;
    let high_hex = high_s.strip_prefix("0x").or_else(|| high_s.strip_prefix("0X")).unwrap_or(high_s);
    let low_hex = low_s.strip_prefix("0x").or_else(|| low_s.strip_prefix("0X")).unwrap_or(low_s);
    let high = u32::from_str_radix(high_hex, 16).ok()?;
    let low = u32::from_str_radix(low_hex, 16).ok()?;
    let engtype = name.split("engtype_").nth(1).unwrap_or("");
    Some((((high as u64) << 32) | (low as u64), engtype))
}

/// Aggregates raw PDH `(instance_name, percent_0_to_100)` samples into per-adapter
/// utilization `(luid, 0.0..=1.0)` and overall system GPU utilization (`0.0..=1.0`).
///
/// Mirrors Windows Task Manager: sums engine instances within each `(adapter, engtype)`
/// pair (clamped to 100%), takes the busiest engine type per adapter, and returns the
/// peak adapter utilization as the headline GPU reading.
pub fn aggregate_gpu_samples<'a>(samples: impl IntoIterator<Item = (&'a str, f64)>) -> (Option<f32>, Vec<(u64, f32)>) {
    let mut buckets: BTreeMap<(u64, &'a str), f64> = BTreeMap::new();
    for (name, pct) in samples {
        if !pct.is_finite() || pct < 0.0 {
            continue;
        }
        let Some((luid, eng)) = parse_gpu_instance(name) else { continue };
        *buckets.entry((luid, eng)).or_insert(0.0) += pct;
    }
    if buckets.is_empty() {
        return (None, vec![]);
    }
    let mut per_adapter: BTreeMap<u64, f32> = BTreeMap::new();
    for ((luid, _), sum_pct) in buckets {
        let clamped = (sum_pct / 100.0).clamp(0.0, 1.0) as f32;
        per_adapter.entry(luid).and_modify(|cur| *cur = cur.max(clamped)).or_insert(clamped);
    }
    let adapters: Vec<(u64, f32)> = per_adapter.into_iter().collect();
    let overall = adapters.iter().map(|(_, u)| *u).fold(0.0f32, f32::max);
    (Some(overall), adapters)
}

/// Sliding-window frame presentation timestamp tracker for genuine FPS calculation.
#[derive(Default)]
pub struct FpsWindow {
    pid: u32,
    /// Timestamps in seconds (monotonic clock).
    frames: VecDeque<f64>,
}

impl FpsWindow {
    /// Window duration over which FPS is averaged.
    pub const WINDOW_SECS: f64 = 1.0;
    /// If no frame arrived within this time, report `None` instead of stale FPS.
    pub const STALE_SECS: f64 = 2.0;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_pid(&mut self, pid: u32) {
        if self.pid != pid {
            self.pid = pid;
            self.frames.clear();
        }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Record a frame presentation timestamp (in monotonic seconds) for `pid`.
    pub fn record(&mut self, pid: u32, ts_secs: f64) {
        if pid == 0 || pid != self.pid || !ts_secs.is_finite() {
            return;
        }
        // Reset on backwards timestamp jump.
        if self.frames.back().is_some_and(|&last| ts_secs < last) {
            self.frames.clear();
        }
        self.frames.push_back(ts_secs);
        self.prune(ts_secs);
    }

    /// Compute the measured FPS as of `now_secs`. Returns `None` when fewer than
    /// two frames exist in the window or frames have gone stale.
    pub fn fps(&mut self, now_secs: f64) -> Option<f32> {
        self.prune(now_secs);
        let &last = self.frames.back()?;
        if now_secs - last > Self::STALE_SECS {
            self.frames.clear();
            return None;
        }
        let n = self.frames.len();
        if n < 2 {
            return None;
        }
        let first = *self.frames.front()?;
        let span = last - first;
        if span <= 1e-6 {
            return None;
        }
        let rate = (n - 1) as f64 / span;
        (rate.is_finite() && rate > 0.0 && rate <= 2000.0).then_some(rate as f32)
    }

    pub fn clear(&mut self) {
        self.frames.clear();
    }

    fn prune(&mut self, now_secs: f64) {
        let cutoff = now_secs - Self::WINDOW_SECS;
        while self.frames.front().is_some_and(|&t| t < cutoff) {
            self.frames.pop_front();
        }
        // Hard cap to avoid unbounded memory under extreme frame rates.
        while self.frames.len() > 2400 {
            self.frames.pop_front();
        }
    }
}

/// Formats an optional FPS measurement. Unavailable readings are always `"—"`.
pub fn format_fps(fps: Option<f32>) -> String {
    match fps {
        Some(v) if v.is_finite() && v > 0.0 => format!("{}", v.round() as u32),
        _ => "—".into(),
    }
}

/// Formats an optional 0–1 utilization percentage. Unavailable readings are always `"—"`.
pub fn format_percent(v: Option<f32>) -> String {
    match v {
        Some(p) if p.is_finite() => format!("{}%", (p.clamp(0.0, 1.0) * 100.0).round() as u32),
        _ => "—".into(),
    }
}

/// Formats bytes/second automatically as `KB/s`, `MB/s`, or `GB/s`.
pub fn format_speed(bytes_per_sec: f64) -> String {
    let bps = if bytes_per_sec.is_finite() && bytes_per_sec > 0.0 { bytes_per_sec } else { 0.0 };
    let (v, unit) = if bps >= 1_073_741_824.0 {
        (bps / 1_073_741_824.0, "GB/s")
    } else if bps >= 1_048_576.0 {
        (bps / 1_048_576.0, "MB/s")
    } else {
        (bps / 1024.0, "KB/s")
    };
    let s = if unit == "KB/s" || v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    let s = if i18n::decimal_comma() { s.replace('.', ",") } else { s };
    format!("{s} {unit}")
}

/// Formats a compact hardware adapter label for multi-GPU breakdowns.
pub fn format_adapter_luid(luid: u64, index: usize) -> String {
    let _ = luid;
    format!("GPU {}", index + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_monitor_never_duplicates_and_respects_mode() {
        let mons = [10, 20];
        assert_eq!(target_monitor(PerfMode::Off, 10, 20, &[20], &mons), None);
        assert_eq!(target_monitor(PerfMode::Everywhere, 10, 20, &[], &mons), Some(20));
        assert_eq!(target_monitor(PerfMode::Everywhere, 10, 99, &[], &mons), Some(10));
        assert_eq!(target_monitor(PerfMode::Everywhere, 99, 98, &[], &mons), Some(10));
        assert_eq!(target_monitor(PerfMode::Fullscreen, 10, 20, &[], &mons), None);
        assert_eq!(target_monitor(PerfMode::Fullscreen, 10, 20, &[20], &mons), Some(20));
        assert_eq!(target_monitor(PerfMode::Fullscreen, 10, 10, &[20], &mons), Some(20));
        assert_eq!(target_monitor(PerfMode::Fullscreen, 10, 10, &[99], &mons), None);
        assert_eq!(target_monitor(PerfMode::Everywhere, 10, 10, &[], &[]), None);
    }

    #[test]
    fn top_center_clears_top_bar_when_present() {
        let (x, y, w, h) = top_center_rect(1920.0, 1080.0, (420.0, 38.0), 8.0, 0.0);
        assert_eq!((x, y, w, h), (750.0, 8.0, 420.0, 38.0));
        let (_, y2, _, _) = top_center_rect(1920.0, 1080.0, (420.0, 38.0), 8.0, 54.0);
        assert_eq!(y2, 62.0);
        let (xs, _, ws, _) = top_center_rect(300.0, 600.0, (420.0, 38.0), 8.0, 0.0);
        assert_eq!((xs, ws), (8.0, 284.0));
    }

    #[test]
    fn gpu_instance_parsing_and_multi_gpu_aggregation() {
        let a = "pid_444_luid_0x00000000_0x00012ABC_phys_0_eng_0_engtype_3D";
        let b = "pid_555_luid_0x00000000_0x00012ABC_phys_0_eng_0_engtype_3D";
        let c = "pid_444_luid_0x00000000_0x00012ABC_phys_0_eng_1_engtype_Copy";
        let d = "pid_777_luid_0x00000000_0x00020001_phys_0_eng_0_engtype_3D";
        assert_eq!(parse_gpu_instance(a), Some((0x0001_2ABC, "3D")));
        assert_eq!(parse_gpu_instance("invalid"), None);
        let (overall, gpus) = aggregate_gpu_samples([(a, 30.0), (b, 45.0), (c, 20.0), (d, 15.0)]);
        assert_eq!(gpus.len(), 2);
        assert!((overall.unwrap() - 0.75).abs() < 1e-4);
        assert!((gpus[0].1 - 0.75).abs() < 1e-4);
        assert!((gpus[1].1 - 0.15).abs() < 1e-4);
        // Sums over 100% clamp to 1.0; invalid values ignored.
        let (clamped, _) = aggregate_gpu_samples([(a, 80.0), (b, 60.0), (d, f64::NAN), (d, -5.0)]);
        assert_eq!(clamped, Some(1.0));
        assert_eq!(aggregate_gpu_samples([]), (None, vec![]));
    }

    #[test]
    fn fps_window_computes_real_rate_and_expires_when_stale() {
        let mut w = FpsWindow::new();
        w.set_pid(42);
        assert_eq!(w.fps(1.0), None);
        // 60 fps over 1 second (61 frames, 60 intervals).
        for i in 0..=60 {
            w.record(42, 10.0 + i as f64 / 60.0);
        }
        // Frames from another PID are ignored.
        w.record(99, 10.5);
        let fps = w.fps(11.0).unwrap();
        assert!((fps - 60.0).abs() < 0.5, "got {fps}");
        // Stale after STALE_SECS.
        assert_eq!(w.fps(13.5), None);
        // Switching PID resets history.
        w.record(42, 20.0);
        w.record(42, 20.016);
        w.set_pid(100);
        assert_eq!(w.fps(20.02), None);
    }

    #[test]
    fn formatting_never_fabricates_unavailable_metrics() {
        i18n::set_language("en");
        assert_eq!(format_fps(None), "—");
        assert_eq!(format_fps(Some(143.6)), "144");
        assert_eq!(format_fps(Some(0.0)), "—");
        assert_eq!(format_percent(None), "—");
        assert_eq!(format_percent(Some(0.416)), "42%");
        assert_eq!(format_speed(0.0), "0 KB/s");
        assert_eq!(format_speed(512.0 * 1024.0), "512 KB/s");
        assert_eq!(format_speed(1.5 * 1_048_576.0), "1.5 MB/s");
        assert_eq!(format_speed(125.4 * 1_048_576.0), "125 MB/s");
        i18n::set_language("pl");
        assert_eq!(format_speed(1.5 * 1_048_576.0), "1,5 MB/s");
        i18n::set_language("en");
    }
}
