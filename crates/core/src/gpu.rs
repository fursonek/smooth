//! A GPU exposes one counter per client and engine. Add clients on the same
//! physical engine, then use the busiest engine across all adapters.
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
pub struct Sample {
    pub load: Option<f32>,
    clients: Vec<(u32, String, f64)>,
    names: HashMap<u32, String>,
}

/// What the graph shows. Windows can miss a reading, which should not cost the ones before it.
#[derive(Default)]
pub struct History {
    samples: VecDeque<f32>,
    misses: u8,
}

impl History {
    const LEN: usize = 60;
    /// So many misses in a row mean that there is nothing to show any more.
    const MISSES: u8 = 3;

    /// Take a reading and tell what to show: after a miss, the last one still stands.
    pub fn add(&mut self, load: Option<f32>) -> Option<f32> {
        if let Some(load) = load {
            self.misses = 0;
            self.samples.push_back(load);
            if self.samples.len() > Self::LEN {
                self.samples.pop_front();
            }
        } else {
            self.misses = (self.misses + 1).min(Self::MISSES);
            if self.misses == Self::MISSES {
                self.samples.clear();
            }
        }
        self.samples.back().copied()
    }

    /// Nothing has been read yet, and it is too early to say that nothing can be.
    pub fn waiting(&self) -> bool {
        self.samples.is_empty() && self.misses < Self::MISSES
    }

    pub fn samples(&self) -> &VecDeque<f32> {
        &self.samples
    }
}

/// Right-align the latest samples without allocating on every bar redraw.
pub fn recent<const N: usize>(history: &VecDeque<f32>) -> [f32; N] {
    let mut samples = [0.0; N];
    for (slot, value) in samples.iter_mut().rev().zip(history.iter().rev()) {
        *slot = *value;
    }
    samples
}

fn fraction(value: f64) -> f32 {
    (value / 100.0).clamp(0.0, 1.0) as f32
}

impl Sample {
    pub fn collect(rows: impl Iterator<Item = (String, f64)>, rank: bool) -> Self {
        let mut sample = Sample::default();
        let mut engines = HashMap::<String, f64>::new();
        for (instance, value) in rows {
            if !value.is_finite() || value < 0.0 {
                continue;
            }
            let Some((client, id)) = instance.split_once("_luid_") else { continue };
            let Some((engine, _)) = id.split_once("_engtype_") else { continue };
            if !engine.contains("_phys_") || !engine.contains("_eng_") {
                continue;
            }
            *engines.entry(engine.into()).or_default() += value;
            if rank && value > 0.0 {
                if let Some(pid) = client.strip_prefix("pid_").and_then(|s| s.parse().ok()) {
                    sample.clients.push((pid, engine.into(), value));
                    sample.names.entry(pid).or_default();
                }
            }
        }
        sample.load = engines.values().copied().reduce(f64::max).map(fraction);
        sample
    }

    /// Use the existing process snapshot, including clients below the CPU top six.
    pub fn name(&mut self, pid: u32, get: impl FnOnce() -> String) {
        if let Some(name) = self.names.get_mut(&pid) {
            *name = get();
        }
    }

    pub fn ranking(&self, limit: usize) -> Vec<(String, f32)> {
        let mut engines = HashMap::new();
        for (pid, engine, value) in &self.clients {
            if let Some(exe) = self.names.get(pid).filter(|s| !s.is_empty()) {
                *engines.entry((exe, engine)).or_insert(0.0_f64) += value;
            }
        }
        let mut peaks = HashMap::new();
        for ((exe, _), v) in engines {
            let peak = peaks.entry(exe).or_insert(0.0_f64);
            *peak = peak.max(v);
        }
        let mut ranked: Vec<_> = peaks.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        ranked.into_iter().take(limit).map(|(exe, value)| (exe.clone(), fraction(value))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histories_pad_at_startup_and_drop_the_oldest_samples() {
        let samples = [0.2, 0.4, 0.6].into();
        assert_eq!(recent::<4>(&samples), [0.0, 0.2, 0.4, 0.6]);
        assert_eq!(recent::<2>(&samples), [0.4, 0.6]);
    }

    #[test]
    fn a_missed_reading_keeps_the_graph_until_the_third_in_a_row() {
        let mut h = History::default();
        assert_eq!((h.add(Some(0.2)), h.add(Some(0.4))), (Some(0.2), Some(0.4)));
        assert_eq!((h.add(None), h.add(None)), (Some(0.4), Some(0.4)));
        assert_eq!(h.add(Some(0.6)), Some(0.6));
        assert_eq!(h.samples(), &[0.2, 0.4, 0.6]);
        assert_eq!((h.add(None), h.add(None), h.add(None)), (Some(0.6), Some(0.6), None));
        assert!(h.samples().is_empty());
        assert_eq!(h.add(Some(0.1)), Some(0.1));
    }

    #[test]
    fn a_first_reading_is_awaited_before_it_is_given_up() {
        let mut h = History::default();
        assert!(h.waiting());
        assert_eq!((h.add(None), h.add(None)), (None, None));
        assert!(h.waiting());
        h.add(None);
        assert!(!h.waiting());
        h.add(Some(0.0));
        assert!(!h.waiting());
    }

    #[test]
    fn a_history_holds_a_minute_of_readings() {
        let mut h = History::default();
        for i in 0..100 {
            h.add(Some(i as f32));
        }
        assert_eq!((h.samples().len(), h.samples()[0]), (History::LEN, 40.0));
    }

    #[test]
    fn clients_share_an_engine_but_not_an_adapter_or_a_copy_queue() {
        let rows = [
            ("pid_9_luid_a_phys_0_eng_0_engtype_3d".into(), 24.0),
            ("pid_8_luid_a_phys_0_eng_0_engtype_3d".into(), 31.0),
            ("pid_8_luid_b_phys_0_eng_0_engtype_3d".into(), 41.0),
            ("pid_8_luid_a_phys_0_eng_1_engtype_copy".into(), 45.0),
            ("pid_12_luid_a_phys_0_eng_0_engtype_3d".into(), 11.0),
            ("pid_18_luid_a_phys_0_eng_0_engtype_3d".into(), 0.0),
        ];
        let mut sample = Sample::collect(rows.into_iter(), true);
        assert_eq!(sample.load, Some(0.66));
        assert!(sample.ranking(6).is_empty());
        for pid in [8, 9] {
            sample.name(pid, || "browser".into());
        }
        sample.name(12, || "other".into());
        sample.name(18, || panic!("idle client"));
        assert_eq!(sample.ranking(6), vec![("browser".into(), 0.55), ("other".into(), 0.11)]);
        assert_eq!(sample.ranking(1).len(), 1);
    }

    #[test]
    fn distinguish_an_idle_engine_from_a_missing_reading() {
        let read = |v| Sample::collect(std::iter::once(("pid_9_luid_a_phys_0_eng_0_engtype_3d".into(), v)), false);
        assert_eq!(read(f64::NAN).load, None);
        assert_eq!(read(0.0).load, Some(0.0));
        assert_eq!(read(120.0).load, Some(1.0));
        assert!(read(50.0).ranking(6).is_empty());
    }
}
