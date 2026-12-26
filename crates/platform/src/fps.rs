//! Non-invasive real-time frame-rate measurement via ETW Present events.
//!
//! Uses `Microsoft-Windows-DXGI` and `Microsoft-Windows-DxgKrnl` event providers
//! with zero code injection, zero graphics API hooking, and zero elevation prompts.
//! If Windows denies session creation (`ERROR_ACCESS_DENIED`), the monitor stops
//! immediately and reports `FpsStatus::NeedsAccess`.
use smooth_core::perf::{FpsStatus, FpsWindow};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Instant;
use windows::core::GUID;
use windows::Win32::Foundation::ERROR_ACCESS_DENIED;
use windows::Win32::System::Diagnostics::Etw::*;

/// `Microsoft-Windows-DXGI` provider GUID.
const DXGI_PROVIDER: GUID = GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9);
/// `Microsoft-Windows-DxgKrnl` provider GUID.
const DXGKRNL_PROVIDER: GUID = GUID::from_u128(0x802ec45a_1e99_4b83_9920_87c98277ba9d);

/// Present_Start event ID in `Microsoft-Windows-DXGI`.
const DXGI_PRESENT_START: u16 = 42;
/// Present_Info event ID in `Microsoft-Windows-DxgKrnl`.
const DXGKRNL_PRESENT: u16 = 184;

/// Unique ETW session name owned by Smooth.
const SESSION_NAME: &str = "SmoothPerfFps";

const STATUS_OFF: u8 = 0;
const STATUS_ACTIVE: u8 = 1;
const STATUS_NEEDS_ACCESS: u8 = 2;
const STATUS_UNAVAILABLE: u8 = 3;

static WINDOW: OnceLock<Mutex<FpsWindow>> = OnceLock::new();
static ORIGIN: OnceLock<Instant> = OnceLock::new();

fn window() -> &'static Mutex<FpsWindow> {
    WINDOW.get_or_init(|| Mutex::new(FpsWindow::new()))
}

fn now_secs() -> f64 {
    ORIGIN.get_or_init(Instant::now).elapsed().as_secs_f64()
}

fn status_code(s: FpsStatus) -> u8 {
    match s {
        FpsStatus::Off => STATUS_OFF,
        FpsStatus::Active => STATUS_ACTIVE,
        FpsStatus::NeedsAccess => STATUS_NEEDS_ACCESS,
        FpsStatus::Unavailable => STATUS_UNAVAILABLE,
    }
}

fn decode_status(v: u8) -> FpsStatus {
    match v {
        STATUS_ACTIVE => FpsStatus::Active,
        STATUS_NEEDS_ACCESS => FpsStatus::NeedsAccess,
        STATUS_UNAVAILABLE => FpsStatus::Unavailable,
        _ => FpsStatus::Off,
    }
}

/// Returns whether an ETW event record represents a frame presentation.
fn is_present_event(provider: &GUID, id: u16) -> bool {
    (*provider == DXGI_PROVIDER && id == DXGI_PRESENT_START) || (*provider == DXGKRNL_PROVIDER && id == DXGKRNL_PRESENT)
}

struct Shared {
    target_pid: AtomicU32,
    status: AtomicU8,
    stop: AtomicBool,
    trace_handle: Mutex<Option<CONTROLTRACE_HANDLE>>,
    consumer_handle: Mutex<Option<PROCESSTRACE_HANDLE>>,
}

/// Active ETW FPS monitor. Dropping it stops the trace session and frees resources.
pub struct Monitor {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Monitor {
    /// Start listening for Present events. Never prompts for elevation.
    pub fn start(initial_pid: u32) -> Monitor {
        if let Ok(mut w) = window().lock() {
            w.set_pid(initial_pid);
        }
        let shared = Arc::new(Shared {
            target_pid: AtomicU32::new(initial_pid),
            status: AtomicU8::new(STATUS_OFF),
            stop: AtomicBool::new(false),
            trace_handle: Mutex::new(None),
            consumer_handle: Mutex::new(None),
        });
        let bg = shared.clone();
        let thread = std::thread::Builder::new().name("fps-etw".into()).spawn(move || run_etw(bg)).ok();
        if thread.is_none() {
            shared.status.store(status_code(FpsStatus::Unavailable), Relaxed);
        }
        Monitor { shared, thread }
    }

    /// Update the foreground process whose frame rate should be measured.
    pub fn set_pid(&self, pid: u32) {
        if self.shared.target_pid.swap(pid, Relaxed) != pid {
            if let Ok(mut w) = window().lock() {
                w.set_pid(pid);
            }
        }
    }

    /// Latest measured FPS and telemetry status. Never fabricates readings.
    pub fn snapshot(&self) -> (Option<f32>, FpsStatus) {
        let status = decode_status(self.shared.status.load(Relaxed));
        if status != FpsStatus::Active {
            return (None, status);
        }
        let fps = window().lock().ok().and_then(|mut w| w.fps(now_secs()));
        (fps, status)
    }

    pub fn stop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        stop_handles(&self.shared);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.shared.status.store(STATUS_OFF, Relaxed);
        if let Ok(mut w) = window().lock() {
            w.clear();
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop();
    }
}

fn props_buffer(session_name: &[u16]) -> (Vec<u8>, usize) {
    let header_size = size_of::<EVENT_TRACE_PROPERTIES>();
    let name_bytes = std::mem::size_of_val(session_name);
    let total = header_size + name_bytes;
    let mut buf = vec![0u8; total];
    let p = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
    unsafe {
        (*p).Wnode.BufferSize = total as u32;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        // QPC clock resolution for monotonic frame intervals.
        (*p).Wnode.ClientContext = 1;
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        (*p).BufferSize = 64;
        (*p).MinimumBuffers = 2;
        (*p).MaximumBuffers = 8;
        (*p).FlushTimer = 1;
        (*p).LoggerNameOffset = header_size as u32;
        std::ptr::copy_nonoverlapping(session_name.as_ptr(), buf.as_mut_ptr().add(header_size) as *mut u16, session_name.len());
    }
    (buf, total)
}

fn wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn stop_handles(shared: &Shared) {
    let name = wide_nul(SESSION_NAME);
    if let Ok(mut ch) = shared.consumer_handle.lock() {
        if let Some(h) = ch.take() {
            unsafe {
                let _ = CloseTrace(h);
            }
        }
    }
    if let Ok(mut th) = shared.trace_handle.lock() {
        if let Some(h) = th.take() {
            let (mut buf, _) = props_buffer(&name);
            unsafe {
                let _ = ControlTraceW(h, windows::core::PCWSTR(name.as_ptr()), buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES, EVENT_TRACE_CONTROL_STOP);
            }
        }
    }
}

unsafe extern "system" fn on_record(record: *mut EVENT_RECORD) {
    if record.is_null() {
        return;
    }
    let header = unsafe { &(*record).EventHeader };
    if !is_present_event(&header.ProviderId, header.EventDescriptor.Id) {
        return;
    }
    let pid = header.ProcessId;
    if pid == 0 {
        return;
    }
    let ts = now_secs();
    if let Ok(mut w) = window().try_lock() {
        w.record(pid, ts);
    }
}

fn run_etw(shared: Arc<Shared>) {
    let name = wide_nul(SESSION_NAME);
    let (mut buf, _) = props_buffer(&name);
    // Clean up any stale session with the same name left behind by a prior crash.
    unsafe {
        let _ = ControlTraceW(CONTROLTRACE_HANDLE { Value: 0 }, windows::core::PCWSTR(name.as_ptr()), buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES, EVENT_TRACE_CONTROL_STOP);
    }
    let (mut start_buf, _) = props_buffer(&name);
    let mut handle = CONTROLTRACE_HANDLE { Value: 0 };
    let err = unsafe { StartTraceW(&mut handle, windows::core::PCWSTR(name.as_ptr()), start_buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
    if err.0 != 0 {
        let next = if err == ERROR_ACCESS_DENIED { FpsStatus::NeedsAccess } else { FpsStatus::Unavailable };
        shared.status.store(status_code(next), Relaxed);
        return;
    }
    if let Ok(mut th) = shared.trace_handle.lock() {
        *th = Some(handle);
    }
    // Enable DXGI Present events (low overhead: only Present keyword bit 0x1).
    let dxgi_err = unsafe { EnableTraceEx2(handle, &DXGI_PROVIDER, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_INFORMATION as u8, 0, 0, 0, None) };
    let dxgk_err = unsafe { EnableTraceEx2(handle, &DXGKRNL_PROVIDER, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_INFORMATION as u8, 0x0001, 0, 0, None) };
    if dxgi_err.0 != 0 && dxgk_err.0 != 0 {
        stop_handles(&shared);
        let next = if dxgi_err == ERROR_ACCESS_DENIED || dxgk_err == ERROR_ACCESS_DENIED { FpsStatus::NeedsAccess } else { FpsStatus::Unavailable };
        shared.status.store(status_code(next), Relaxed);
        return;
    }
    if shared.stop.load(Relaxed) {
        stop_handles(&shared);
        return;
    }

    let mut name_mut = name.clone();
    let mut log = EVENT_TRACE_LOGFILEW { LoggerName: windows::core::PWSTR(name_mut.as_mut_ptr()), ..Default::default() };
    log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    log.Anonymous2.EventRecordCallback = Some(on_record);
    let consumer = unsafe { OpenTraceW(&mut log) };
    if consumer.Value == u64::MAX {
        stop_handles(&shared);
        shared.status.store(status_code(FpsStatus::Unavailable), Relaxed);
        return;
    }
    if let Ok(mut ch) = shared.consumer_handle.lock() {
        *ch = Some(consumer);
    }
    shared.status.store(status_code(FpsStatus::Active), Relaxed);
    unsafe {
        let _ = ProcessTrace(&[consumer], None, None);
    }
    stop_handles(&shared);
    if !shared.stop.load(Relaxed) {
        shared.status.store(status_code(FpsStatus::Unavailable), Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_present_events() {
        assert!(is_present_event(&DXGI_PROVIDER, DXGI_PRESENT_START));
        assert!(is_present_event(&DXGKRNL_PROVIDER, DXGKRNL_PRESENT));
        assert!(!is_present_event(&DXGI_PROVIDER, 1));
        assert!(!is_present_event(&GUID::zeroed(), DXGI_PRESENT_START));
    }
}
