// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Per-discovery, in-memory controller for adaptive buffer and timeout planning.

use std::time::{Duration, Instant};

const MIB: u64 = 1 << 20;
const HISTORY: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Queued,
    Preflight,
    Connect,
    Ask,
    Stream,
    Receipt,
}

impl Phase {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Preflight => "preflight",
            Self::Connect => "connect",
            Self::Ask => "ask",
            Self::Stream => "upload",
            Self::Receipt => "receipt",
        }
    }
}

#[derive(Default)]
pub(crate) struct History {
    last: Option<Instant>,
    rate: u64,
    latency: Duration,
    jitter: Duration,
    bad: u8,
    clean: u8,
    reduced: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Plan {
    pub read: usize,
    pub send_buffer: usize,
    pub connect: Duration,
    pub receipt: Duration,
}

impl History {
    fn fresh(&self, now: Instant) -> bool {
        self.last
            .is_some_and(|last| now.checked_duration_since(last).is_some_and(|d| d < HISTORY))
    }

    pub(crate) fn sample_latency(&mut self, t: Duration, now: Instant) {
        if !self.fresh(now) {
            *self = Self::default();
        }
        let t = t.min(Duration::from_secs(60));
        if self.latency.is_zero() {
            self.latency = t;
            self.jitter = t / 2;
        } else {
            self.jitter = (self.jitter * 3 + self.latency.abs_diff(t)) / 4;
            self.latency = (self.latency * 7 + t) / 8;
        }
        self.last = Some(now);
    }

    fn evidence(&mut self, degraded: bool) {
        if degraded {
            self.clean = 0;
            self.bad = self.bad.saturating_add(1);
            if self.bad >= 2 {
                self.reduced = true;
            }
        } else {
            self.bad = 0;
            self.clean = self.clean.saturating_add(1);
            if self.clean >= 3 {
                self.reduced = false;
            }
        }
    }

    pub(crate) fn failed(&mut self) {
        let now = Instant::now();
        if !self.fresh(now) {
            *self = Self::default();
        }
        self.last = Some(now);
        self.evidence(true);
    }

    pub(crate) fn completed(&mut self, wire: u64, elapsed: Duration, stalls: u64) {
        if wire < 4 * MIB || elapsed < Duration::from_millis(100) {
            return;
        }
        let measured = (wire as f64 / elapsed.as_secs_f64()).min((2048 * MIB) as f64) as u64;
        self.evidence(stalls >= 3 || (self.rate != 0 && measured * 2 < self.rate));
        self.rate = if self.rate == 0 {
            measured
        } else {
            (self.rate * 3 + measured) / 4
        };
        self.last = Some(Instant::now());
    }

    pub(crate) fn plan(&self, now: Instant, discover: Duration, total: u64, pressure: bool) -> Plan {
        let warm = self.fresh(now);
        let reduced = warm && self.reduced;
        let rtt = if warm && !self.latency.is_zero() {
            self.latency
        } else {
            discover
        };
        let variation = if warm { self.jitter } else { Duration::ZERO };
        let connect = (rtt * 4 + variation * 4).clamp(Duration::from_secs(10), Duration::from_secs(30));
        let receipt = (connect * 2).max(Duration::from_secs(30));
        let mut read = if total <= 64 * 1024 || reduced {
            64 * 1024
        } else {
            128 * 1024
        };
        if pressure {
            read = read.min(64 * 1024);
        }
        let mut send_buffer = if total <= MIB { 512 * 1024 } else { 8 * MIB };
        if warm && self.rate != 0 && (reduced || pressure) {
            let bdp = (self.rate as f64 * rtt.as_secs_f64() * 4.) as u64;
            send_buffer = send_buffer.min(bdp.clamp(MIB, 8 * MIB));
        }
        if pressure {
            send_buffer = send_buffer.min(2 * MIB);
        }
        Plan {
            read,
            send_buffer: send_buffer as usize,
            connect,
            receipt,
        }
    }
}

pub(crate) fn confidence(age: Duration, failures: u32, reluctant: bool, verified: bool) -> u32 {
    let freshness = 32u32.saturating_sub(age.as_secs().min(32) as u32);
    (freshness + if verified { 64 } else { 0 })
        .saturating_sub(failures.min(4) * 6 + if reluctant { 8 } else { 0 })
}

pub(crate) fn memory() -> &'static tokio::sync::Semaphore {
    static MEMORY: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(64);
    &MEMORY
}

pub(crate) fn pressure() -> bool {
    memory().available_permits() < 32
}
