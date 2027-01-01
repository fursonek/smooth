// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Structured event bus for AirDrop discovery and send progress.
//! Supports both typed Rust channel subscribers (for library / Smooth capsule embedding)
//! and optional JSON-lines stdout emission.

use serde_json::{Map, Value};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::{broadcast, oneshot};

pub const PROTOCOL: u32 = 1;
pub const PROGRESS_GAP: Duration = Duration::from_millis(100);

enum Output {
    Event(Value),
    Fence(oneshot::Sender<()>),
}

pub struct Events {
    writer: Option<std::sync::mpsc::SyncSender<Output>>,
    bus: broadcast::Sender<Value>,
    #[cfg(test)]
    pub(crate) capture: Option<Arc<Mutex<Vec<u8>>>>,
    pub closed: Arc<AtomicBool>,
}

fn line(value: &Value, batch: &mut Vec<u8>) {
    if serde_json::to_writer(&mut *batch, value).is_ok() {
        batch.push(b'\n');
    }
}

impl Events {
    /// Creates an in-memory event bus without writing to stdout (for library / CLI consumers).
    pub fn channel() -> Arc<Self> {
        let (bus, _) = broadcast::channel(512);
        Arc::new(Self {
            writer: None,
            bus,
            #[cfg(test)]
            capture: None,
            closed: Arc::new(AtomicBool::new(false)),
        })
    }

    #[cfg(test)]
    pub(crate) fn captured() -> (Arc<Self>, Arc<Mutex<Vec<u8>>>) {
        let (bus, _) = broadcast::channel(512);
        let buf = Arc::new(Mutex::new(Vec::new()));
        let ev = Arc::new(Self {
            writer: None,
            bus,
            capture: Some(buf.clone()),
            closed: Arc::new(AtomicBool::new(false)),
        });
        (ev, buf)
    }

    /// Creates an event bus that also writes JSON-lines to stdout.
    pub fn stdout() -> Arc<Self> {
        let (tx, rx) = std::sync::mpsc::sync_channel(128);
        let (bus, _) = broadcast::channel(512);
        let closed = Arc::new(AtomicBool::new(false));
        let failed = closed.clone();
        std::thread::Builder::new()
            .name("airdrop-events".into())
            .spawn(move || {
                let mut batch = Vec::with_capacity(4096);
                let mut out = std::io::stdout();
                while let Ok(first) = rx.recv() {
                    batch.clear();
                    let mut fence = None;
                    for item in std::iter::once(first).chain(rx.try_iter().take(31)) {
                        match item {
                            Output::Event(v) => line(&v, &mut batch),
                            Output::Fence(done) => {
                                fence = Some(done);
                                break;
                            }
                        }
                        if batch.len() >= 64 * 1024 {
                            break;
                        }
                    }
                    if out.write_all(&batch).and_then(|_| out.flush()).is_err() {
                        failed.store(true, Ordering::Release);
                        break;
                    }
                    if let Some(done) = fence {
                        let _ = done.send(());
                    }
                    if batch.capacity() > 256 * 1024 {
                        batch = Vec::with_capacity(4096);
                    }
                }
            })
            .expect("start event writer");
        Arc::new(Self {
            writer: Some(tx),
            bus,
            #[cfg(test)]
            capture: None,
            closed,
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Value> {
        self.bus.subscribe()
    }

    pub async fn drain(&self) {
        let (tx, rx) = oneshot::channel();
        if let Some(writer) = &self.writer {
            if writer.send(Output::Fence(tx)).is_ok() {
                let _ = tokio::time::timeout(Duration::from_secs(2), rx).await;
            }
        }
    }

    pub fn say(&self, event: &str, fields: Value) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let mut m = match fields {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        m.insert("event".into(), Value::String(event.into()));
        let progress = event == "send"
            && m.get("state").and_then(Value::as_str) == Some("sending")
            && m.get("done").and_then(Value::as_u64).is_some_and(|n| n > 0);
        let value = Value::Object(m);
        #[cfg(test)]
        if let Some(cap) = &self.capture {
            let mut bytes = Vec::new();
            line(&value, &mut bytes);
            cap.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(&bytes);
        }
        let _ = self.bus.send(value.clone());
        if let Some(tx) = &self.writer {
            let item = Output::Event(value);
            if progress {
                let _ = tx.try_send(item);
            } else if tx.send(item).is_err() {
                self.closed.store(true, Ordering::Release);
            }
        }
    }
}

pub(crate) fn progress_gap(total: Option<u64>) -> Duration {
    match total {
        Some(n) if n >= 1024 * 1024 * 1024 => Duration::from_millis(200),
        Some(n) if n <= 1024 * 1024 => Duration::from_millis(50),
        _ => PROGRESS_GAP,
    }
}
