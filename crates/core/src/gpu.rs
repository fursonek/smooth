//! What the graphics card reports, and how it is shown.
use crate::config::GpuShows;
use crate::i18n::{decimal_comma, percent};

/// One reading of the GPU. `None` where Windows did not say.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gpu {
    /// 0–1.
    pub load: Option<f32>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub temp_c: Option<f32>,
    pub power_mw: Option<u32>,
    pub core_mhz: Option<u32>,
    pub memory_mhz: Option<u32>,
    pub fan_percent: Option<u32>,
}

impl Gpu {
    /// The reading `mode` asks for, or `—` when there is none.
    pub fn shown(&self, mode: GpuShows, fahrenheit: bool) -> String {
        match mode {
            GpuShows::Power => self.power_mw.map_or_else(dash, |mw| format!("{} W", (u64::from(mw) + 500) / 1000)),
            GpuShows::Fan => self.fan_percent.map_or_else(dash, percent),
            GpuShows::CoreClock => self.core_mhz.map_or_else(dash, |v| format!("{v} MHz")),
            GpuShows::MemoryClock => self.memory_mhz.map_or_else(dash, |v| format!("{v} MHz")),
            GpuShows::Load => self.load.map_or(dash(), load_text),
            GpuShows::Vram => self.vram_text(),
            GpuShows::Temperature => self.temp_c.map_or(dash(), |t| temp_text(t, fahrenheit)),
        }
    }
    /// How much of the memory is taken, 0–1; nothing when either number is missing.
    pub fn vram_fraction(&self) -> Option<f32> {
        match (self.vram_used, self.vram_total) {
            (Some(used), Some(total)) if total > 0 => Some((used as f32 / total as f32).clamp(0.0, 1.0)),
            _ => None,
        }
    }
    fn vram_text(&self) -> String {
        match self.vram_used {
            None => dash(),
            Some(used) => match self.vram_total.filter(|t| *t > used) {
                Some(total) => format!("{} / {}", bytes(used), bytes(total)),
                None => bytes(used),
            },
        }
    }
}

fn dash() -> String {
    "—".into()
}

/// One graphics adapter as the platform found it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub dedicated: u64,
    /// `(low, high)` of its LUID, in DXGI order. PDH prints the high part first.
    pub luid: (u32, u32),
    pub software: bool,
}

/// The adapter to show: the real one with the most dedicated memory, so a
/// discrete card wins over an integrated one. Nothing when there is none.
pub fn pick_adapter(adapters: &[Adapter]) -> Option<usize> {
    adapters.iter().enumerate().filter(|(_, a)| !a.software && a.dedicated > 0).max_by_key(|(_, a)| a.dedicated).map(|(i, _)| i)
}

/// The LUID in a PDH instance name (`LUID_0x00000000_0x0000D9F4` style).
pub fn luid_of(name: &str) -> Option<(u32, u32)> {
    let at = name.find("luid_").or_else(|| name.find("LUID_"))?;
    let rest = &name[at + 5..];
    let mut parts = rest.split('_');
    let hex = |s: &str| u32::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).ok();
    let high = hex(parts.next()?)?;
    Some((hex(parts.next()?)?, high))
}

/// Dedicated bytes summed over the instances of one adapter.
pub fn dedicated_for(items: &[(String, f64)], luid: (u32, u32)) -> Option<u64> {
    let mut sum = 0f64;
    let mut any = false;
    for (name, v) in items {
        if v.is_finite() && *v >= 0.0 && luid_of(name) == Some(luid) {
            sum += v;
            any = true;
        }
    }
    any.then_some(sum as u64)
}

/// A temperature in tenths of a degree, as the driver reports it.
pub fn temp_c(deci: u32) -> Option<f32> {
    (1..=2000).contains(&deci).then_some(deci as f32 / 10.0)
}

/// The engine type in a PDH instance name (`..._engtype_3D`), as written.
pub fn engtype_of(name: &str) -> Option<&str> {
    name.split("engtype_").nth(1)
}

/// GPU load the way Task Manager reckons it: engines of one type added
/// together, the busiest type taken, clamped to 0–1. When the instances
/// carry adapter IDs, exclude readings from other cards.
pub fn load_from_engines(items: &[(String, f64)], luid: Option<(u32, u32)>) -> Option<f32> {
    let matching = luid.is_some() && items.iter().any(|(n, _)| luid_of(n).is_some());
    let mut by_type: Vec<(&str, f64)> = vec![];
    let mut any = false;
    for (name, v) in items {
        if !v.is_finite() || *v < 0.0 {
            continue;
        }
        if matching && luid_of(name) != luid {
            continue;
        }
        any = true;
        let kind = engtype_of(name).unwrap_or("");
        match by_type.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, sum)) => *sum += v,
            None => by_type.push((kind, *v)),
        }
    }
    any.then(|| (by_type.iter().map(|(_, s)| *s).fold(0.0f64, f64::max) / 100.0).clamp(0.0, 1.0) as f32)
}

/// How hot the card runs, in the words the popover badges it with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thermal {
    Normal,
    Warm,
    Hot,
}

pub fn thermal(celsius: f32) -> Thermal {
    if celsius < 65.0 {
        Thermal::Normal
    } else if celsius <= 80.0 {
        Thermal::Warm
    } else {
        Thermal::Hot
    }
}

/// One sample into a load history, the oldest falling off the end.
pub fn push_history(hist: &mut std::collections::VecDeque<f32>, v: f32, cap: usize) {
    if cap == 0 || !v.is_finite() {
        return;
    }
    hist.push_back(v.clamp(0.0, 1.0));
    while hist.len() > cap {
        hist.pop_front();
    }
}

/// GPU load as a percentage, `42%` in words.
pub fn load_text(load: f32) -> String {
    if load.is_finite() {
        percent((load.clamp(0.0, 1.0) * 100.0).round() as u32)
    } else {
        dash()
    }
}

/// Core temperature in whole degrees, converted when asked.
pub fn temp_text(celsius: f32, fahrenheit: bool) -> String {
    if !celsius.is_finite() {
        return dash();
    }
    let v = if fahrenheit { celsius * 1.8 + 32.0 } else { celsius };
    format!("{}°{}", v.round() as i32, if fahrenheit { "F" } else { "C" })
}

/// `3.2 GB` style, short.
pub fn bytes(n: u64) -> String {
    let (v, u) = match n {
        n if n >= 1 << 40 => (n as f64 / 1099511627776.0, "TB"),
        n if n >= 1 << 30 => (n as f64 / 1073741824.0, "GB"),
        n if n >= 1 << 20 => (n as f64 / 1048576.0, "MB"),
        n if n >= 1 << 10 => (n as f64 / 1024.0, "KB"),
        n => return format!("{n} B"),
    };
    let s = if v >= 100.0 || u == "KB" { format!("{v:.0}") } else { format!("{v:.1}") };
    let s = if decimal_comma() { s.replace('.', ",") } else { s };
    format!("{s} {u}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Bar, Config};

    fn gpu(load: Option<f32>, used: Option<u64>, total: Option<u64>, temp: Option<f32>) -> Gpu {
        Gpu { load, vram_used: used, vram_total: total, temp_c: temp, ..Default::default() }
    }

    #[test]
    fn power_rounds_milliwatts_and_missing_sensors_are_not_zero() {
        let mut g = Gpu { power_mw: Some(124_499), core_mhz: Some(2520), memory_mhz: Some(11201), fan_percent: Some(0), ..Gpu::default() };
        assert_eq!(g.shown(GpuShows::Power, false), "124 W");
        g.power_mw = Some(124_500);
        assert_eq!(g.shown(GpuShows::Power, false), "125 W");
        assert_eq!(g.shown(GpuShows::CoreClock, false), "2520 MHz");
        assert_eq!(g.shown(GpuShows::MemoryClock, false), "11201 MHz");
        assert_eq!(g.shown(GpuShows::Fan, false), percent(0));
        assert_eq!(Gpu::default().shown(GpuShows::Power, false), "—");
    }

    #[test]
    fn combined_metrics_are_unique_and_keep_a_primary_reading() {
        use GpuShows::*;
        let mut b: Bar = toml::from_str("gpu = 'load'\ngpu_extra = ['power', 'load', 'power']").unwrap();
        b.toggle_gpu_metric(Temperature);
        assert_eq!(b.gpu_metrics().collect::<Vec<_>>(), [Load, Temperature, Power]);
        b.toggle_gpu_metric(Load);
        b.toggle_gpu_metric(Temperature);
        b.toggle_gpu_metric(Power);
        assert_eq!(b.gpu_metrics().collect::<Vec<_>>(), [Power]);
        let saved: Bar = toml::from_str(&toml::to_string(&b).unwrap()).unwrap();
        assert_eq!(saved.gpu, Power);
    }

    #[test]
    fn load_is_a_rounded_clamped_percentage() {
        let g = gpu(Some(0.424), None, None, None);
        assert_eq!(g.shown(GpuShows::Load, false), load_text(0.424));
        assert!(g.shown(GpuShows::Load, false).ends_with("42%") || g.shown(GpuShows::Load, false).ends_with("%42"));
        assert_eq!(load_text(1.7), load_text(1.0));
        assert_eq!(load_text(-0.5), load_text(0.0));
        assert_eq!(load_text(f32::NAN), "—");
    }

    #[test]
    fn a_missing_reading_is_a_dash_in_every_mode() {
        let g = Gpu::default();
        for mode in GpuShows::ALL {
            assert_eq!(g.shown(*mode, false), "—", "{mode:?}");
            assert_eq!(g.shown(*mode, true), "—", "{mode:?}");
        }
    }

    #[test]
    fn vram_shows_used_and_total_when_both_are_known() {
        let g = gpu(None, Some(3_200_000_000), Some(16 << 30), None);
        let shown = g.shown(GpuShows::Vram, false);
        assert!(shown.contains("GB"), "{shown}");
        assert_eq!(shown.split(" / ").count(), 2, "{shown}");
        assert_eq!(g.vram_fraction(), Some(3_200_000_000u64 as f32 / (16u64 << 30) as f32));
        // No (useful) total: the used memory alone.
        let g = gpu(None, Some(1 << 30), None, None);
        assert_eq!(g.shown(GpuShows::Vram, false), bytes(1 << 30));
        assert_eq!(g.vram_fraction(), None);
        let g = gpu(None, Some(1 << 30), Some(1 << 30), None);
        assert_eq!(g.shown(GpuShows::Vram, false), bytes(1 << 30));
    }

    #[test]
    fn temperature_converts_when_asked() {
        let g = gpu(None, None, None, Some(58.4));
        assert_eq!(g.shown(GpuShows::Temperature, false), "58°C");
        assert_eq!(g.shown(GpuShows::Temperature, true), "137°F");
        assert_eq!(temp_text(f32::NAN, false), "—");
    }

    #[test]
    fn bytes_are_short() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1536), "2 KB");
        assert!(bytes(3_200_000_000).ends_with("GB"));
        assert_eq!(bytes(1 << 40), "1.0 TB");
    }

    #[test]
    fn a_discrete_adapter_wins_over_an_integrated_one() {
        let ad = |dedicated, luid, software| Adapter { dedicated, luid, software };
        let list = [ad(2 << 30, (1, 1), false), ad(8 << 30, (2, 2), false), ad(64 << 30, (3, 3), true)];
        assert_eq!(pick_adapter(&list), Some(1));
        assert_eq!(pick_adapter(&list[..1]), Some(0));
        assert_eq!(pick_adapter(&[ad(8 << 30, (1, 1), true)]), None);
        assert_eq!(pick_adapter(&[ad(0, (1, 1), false)]), None);
        assert_eq!(pick_adapter(&[]), None);
    }

    #[test]
    fn luids_are_read_out_of_pdh_instance_names() {
        assert_eq!(luid_of("LUID_0x00000000_0x0000D9F4"), Some((0xD9F4, 0)));
        assert_eq!(luid_of("gpu_LUID_0x0000AB12_0x00000034_eng"), Some((0x34, 0xAB12)));
        assert_eq!(luid_of("pid_42_luid_0x00000000_0x0000d9f4_phys_0_eng_2"), Some((0xd9f4, 0)));
        let idle = [("luid_0x00000000_0x0000d9f4_phys_0".to_owned(), 0.0)];
        assert_eq!(dedicated_for(&idle, (0xd9f4, 0)), Some(0));
        assert_eq!(load_from_engines(&idle, Some((42, 0))), None);
        assert_eq!(luid_of("phys_0_eng_0"), None);
        assert_eq!(luid_of("LUID_nope"), None);
        let items = [("LUID_0x00000000_0x00000002".to_string(), 3.0e9), ("LUID_0x00000000_0x00000001".to_string(), 9.0e9), ("LUID_0x00000000_0x00000002".to_string(), 1.0e9)];
        assert_eq!(dedicated_for(&items, (2, 0)), Some(4_000_000_000));
        assert_eq!(dedicated_for(&items, (7, 7)), None);
    }

    #[test]
    fn temperature_comes_in_tenths_of_a_degree() {
        assert_eq!(temp_c(400), Some(40.0));
        assert_eq!(temp_c(585), Some(58.5));
        assert_eq!(temp_c(0), None);
        assert_eq!(temp_c(2001), None);
    }

    #[test]
    fn load_is_the_busiest_engine_type_not_the_sum_of_everything() {
        let items: Vec<(String, f64)> = [
            ("LUID_0x00000000_0x00000002_phys_0_eng_0_engtype_3D", 30.0),
            ("LUID_0x00000000_0x00000002_phys_0_eng_1_engtype_3D", 9.0),
            ("LUID_0x00000000_0x00000002_phys_0_eng_2_engtype_Copy", 20.0),
            ("LUID_0x00000000_0x00000002_phys_0_eng_3_engtype_VideoDecode", 5.0),
            ("LUID_0x00000000_0x00000001_phys_0_eng_0_engtype_3D", 90.0),
        ]
        .into_iter()
        .map(|(n, v)| (n.into(), v))
        .collect();
        // 3D engines of the chosen adapter add to 39; the other adapter's 90 is not ours.
        assert_eq!(load_from_engines(&items, Some((2, 0))), Some(0.39));
        // No LUID asked for: every 3D engine adds up, past a hundred, clamped.
        assert_eq!(load_from_engines(&items, None), Some(1.0));
        // Names without a LUID (one adapter) are all taken.
        let plain: Vec<(String, f64)> = [("phys_0_eng_0_engtype_3D", 44.0), ("phys_0_eng_1_engtype_Compute", 10.0)].into_iter().map(|(n, v)| (n.into(), v)).collect();
        assert_eq!(load_from_engines(&plain, Some((2, 0))), Some(0.44));
        assert_eq!(engtype_of("x_engtype_VideoEncode"), Some("VideoEncode"));
        // Idle is a reading too; nothing at all is not.
        assert_eq!(load_from_engines(&[("e_engtype_3D".into(), 0.0)], None), Some(0.0));
        assert_eq!(load_from_engines(&[], None), None);
        assert_eq!(load_from_engines(&[("e_engtype_3D".into(), f64::NAN)], None), None);
        // Over a hundred of one type clamps.
        assert_eq!(load_from_engines(&[("e_engtype_3D".into(), 80.0), ("f_engtype_3D".into(), 80.0)], None), Some(1.0));
    }

    #[test]
    fn thermal_bands_break_at_65_and_80() {
        assert_eq!(thermal(40.0), Thermal::Normal);
        assert_eq!(thermal(64.9), Thermal::Normal);
        assert_eq!(thermal(65.0), Thermal::Warm);
        assert_eq!(thermal(80.0), Thermal::Warm);
        assert_eq!(thermal(80.1), Thermal::Hot);
    }

    #[test]
    fn history_is_a_ring_buffer_of_the_last_samples() {
        let mut h = std::collections::VecDeque::new();
        for v in [0.1f32, 0.2, 0.3, 0.4] {
            push_history(&mut h, v, 3);
        }
        assert_eq!(h.iter().copied().collect::<Vec<_>>(), vec![0.2, 0.3, 0.4]);
        push_history(&mut h, 1.7, 3);
        assert_eq!(h.back(), Some(&1.0));
        push_history(&mut h, f32::NAN, 3);
        assert_eq!(h.len(), 3);
    }

    #[test]
    fn the_mode_defaults_to_load_and_parses_from_config_text() {
        assert_eq!(GpuShows::default(), GpuShows::Load);
        assert_eq!(Config::default().bar.gpu, GpuShows::Load);
        let bar: Bar = toml::from_str("gpu = 'temperature'").unwrap();
        assert_eq!(bar.gpu, GpuShows::Temperature);
        let bar: Bar = toml::from_str("gpu = 'vram'").unwrap();
        assert_eq!(bar.gpu, GpuShows::Vram);
        // Anything else in the mode's place would not parse as a mode at all.
        assert!(toml::from_str::<crate::config::GpuShows>("'bogus'").is_err());
    }
}
