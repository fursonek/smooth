//! Windows GPU Engine performance counters. A new query needs two samples.
use smooth_core::gpu::Sample;
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Performance::*;

#[derive(Default)]
pub(super) struct Monitor {
    query: Option<Query>,
    failed: Option<Instant>,
    pub sample: Sample,
}

struct Query {
    handle: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W>,
}

impl Drop for Query {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.handle) };
    }
}

impl Monitor {
    pub fn read(&mut self, visible: bool, rank: bool) -> Option<f32> {
        self.sample = Sample::default();
        if !visible {
            self.query = None;
            return None;
        }
        if self.failed.is_some_and(|at| at.elapsed().as_secs() < 30) {
            return None;
        }
        if let Some(query) = &mut self.query {
            if let Some(sample) = query.read(rank) {
                self.sample = sample;
                return self.sample.load;
            }
        }
        self.query = Query::open();
        self.failed = self.query.is_none().then(Instant::now);
        None
    }
}

impl Query {
    fn open() -> Option<Self> {
        unsafe {
            let mut handle = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut handle) != 0 {
                return None;
            }
            let mut q = Self { handle, counter: Default::default(), buffer: vec![] };
            if PdhAddEnglishCounterW(handle, w!(r"\GPU Engine(*)\Utilization Percentage"), 0, &mut q.counter) != 0 || PdhCollectQueryData(handle) != 0 {
                return None;
            }
            Some(q)
        }
    }

    fn read(&mut self, rank: bool) -> Option<Sample> {
        unsafe {
            if PdhCollectQueryData(self.handle) != 0 {
                return None;
            }
            let (mut bytes, mut count) = (0, 0);
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None) != PDH_MORE_DATA || bytes == 0 || bytes > 16 * 1024 * 1024 {
                return None;
            }
            // PDH appends the UTF-16 names to the aligned array. Consume them before reusing it.
            self.buffer.resize((bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()), Default::default());
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(self.buffer.as_mut_ptr())) != 0 {
                return None;
            }
            let mut idle_seen = false;
            Some(Sample::collect(
                self.buffer.get(..count as usize)?.iter().filter_map(|row| {
                    if row.FmtValue.CStatus > 1 || row.szName.is_null() {
                        return None;
                    }
                    let v = row.FmtValue.Anonymous.doubleValue;
                    if !v.is_finite() || v < 0.0 {
                        return None;
                    }
                    // Hundreds of idle clients can exist. One valid zero is enough
                    // to distinguish an idle GPU from an unsupported counter.
                    if v == 0.0 && idle_seen {
                        return None;
                    }
                    let name = row.szName.to_string().ok()?;
                    idle_seen |= v == 0.0 && name.contains("_engtype_");
                    Some((name, v))
                }),
                rank,
            ))
        }
    }
}
