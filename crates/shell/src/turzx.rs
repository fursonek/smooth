//! The one TURZX display worker. The settings own its configuration; this small bridge hands changes to it.
use smooth_core::config::Config;
use std::sync::{Mutex, OnceLock};

static SERVICE: OnceLock<Mutex<Option<smooth_turzx::Worker>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<smooth_turzx::Worker>> {
    SERVICE.get_or_init(|| Mutex::new(None))
}

pub fn start(cfg: &Config) {
    let mut lock = slot().lock().unwrap_or_else(|e| e.into_inner());
    if lock.is_none() {
        *lock = Some(smooth_turzx::Worker::new(cfg));
    }
}

pub fn update(cfg: &Config) {
    if let Some(worker) = slot().lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        worker.update(cfg);
    }
}

pub fn stop() {
    if let Some(worker) = slot().lock().unwrap_or_else(|e| e.into_inner()).take() {
        worker.stop();
    }
}

pub fn status() -> smooth_turzx::Status {
    slot().lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|w| w.status()).unwrap_or_default()
}
