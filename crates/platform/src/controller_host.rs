//! High-level Windows controller host service integrating `controller-net`,
//! LAN IP detection, QR matrix generation, user pairing approval, watchdog
//! neutralization, and the `VirtualGamepadBackend`.

use crate::controller_backend::{self, DeviceStatus, DriverDiagnostics, DriverStatus, NoopBackend, ViGEmBackend, VirtualGamepadBackend};
use crate::Post;
use controller_core::GamepadState;
use controller_net::{self, HostCommand, HostEvent, HostIdentity};
use controller_profiles::{DRIVING_PROFILE_ID, STANDARD_PROFILE_ID};
use controller_protocol::DEFAULT_PORT;
use qrcode::{Color as QrColor, QrCode};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tokio::sync::mpsc;

/// Rendered QR matrix ready to paint onto Smooth's Glass canvas (no image crate needed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrMatrix {
    pub width: usize,
    /// Row-major modules: `true` = dark module.
    pub modules: Vec<bool>,
}

impl QrMatrix {
    pub fn encode(data: &str) -> Result<Self, String> {
        let code = QrCode::new(data.as_bytes()).map_err(|e| format!("QR encode failed: {e}"))?;
        let width = code.width();
        let modules = code.to_colors().into_iter().map(|c| c == QrColor::Dark).collect();
        Ok(Self { width, modules })
    }

    #[inline]
    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        self.modules.get(y * self.width + x).copied().unwrap_or(false)
    }
}

/// High-level server phase displayed by Smooth's Controller dashboard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ServerPhase {
    #[default]
    Stopped,
    Starting,
    WaitingForPhone,
    PendingApproval {
        device_name: String,
        device_model: String,
        remote_addr: String,
    },
    Connected {
        device_name: String,
        remote_addr: String,
    },
    Error(String),
}

/// Immutable snapshot copied to `smooth-shell`'s UI state whenever host status changes.
#[derive(Clone, Debug)]
pub struct HostSnapshot {
    pub phase: ServerPhase,
    pub host_ip: String,
    pub port: u16,
    pub pin: String,
    pub pairing_uri: String,
    pub qr: Option<QrMatrix>,
    pub active_profile_id: String,
    pub active_profile_name: String,
    pub tick_hz: u16,
    pub input_rate_hz: f32,
    pub latency_ms: Option<f32>,
    pub last_state: GamepadState,
    pub driver: DriverStatus,
    pub device: DeviceStatus,
    pub diagnostics: DriverDiagnostics,
    pub test_mode: bool,
    pub status_note: String,
}

impl Default for HostSnapshot {
    fn default() -> Self {
        let driver = controller_backend::probe_vigembus();
        let diagnostics = controller_backend::diagnostics(DeviceStatus::Unplugged);
        Self {
            phase: ServerPhase::Stopped,
            host_ip: detect_lan_ip().to_string(),
            port: DEFAULT_PORT,
            pin: String::new(),
            pairing_uri: String::new(),
            qr: None,
            active_profile_id: STANDARD_PROFILE_ID.into(),
            active_profile_name: "Standard Controller".into(),
            tick_hz: 60,
            input_rate_hz: 0.0,
            latency_ms: None,
            last_state: GamepadState::neutral(),
            driver,
            device: DeviceStatus::Unplugged,
            diagnostics,
            test_mode: false,
            status_note: String::new(),
        }
    }
}

/// High-level Windows controller host controller owned by `smooth-shell`.
pub struct ControllerHost {
    state: Arc<Mutex<HostSnapshot>>,
    cmd_tx: Option<mpsc::UnboundedSender<HostCommand>>,
    worker: Option<JoinHandle<()>>,
    post: Post<HostSnapshot>,
    active_profile_id: String,
    tick_hz: u16,
}

impl ControllerHost {
    pub fn new(post: Post<HostSnapshot>) -> Self {
        Self { state: Arc::new(Mutex::new(HostSnapshot::default())), cmd_tx: None, worker: None, post, active_profile_id: STANDARD_PROFILE_ID.into(), tick_hz: 60 }
    }

    pub fn snapshot(&self) -> HostSnapshot {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn is_running(&self) -> bool {
        self.cmd_tx.is_some()
    }

    pub fn start(&mut self) {
        self.stop();

        let identity = match HostIdentity::generate() {
            Ok(id) => id,
            Err(e) => {
                self.update(|s| {
                    s.phase = ServerPhase::Error(e.clone());
                    s.status_note = e;
                });
                return;
            }
        };

        let lan_ip = detect_lan_ip();
        let host_name = pc_hostname();
        let payload = identity.pairing_payload(&lan_ip.to_string(), DEFAULT_PORT, &host_name);
        let uri = payload.to_uri();
        let qr = QrMatrix::encode(&uri).ok();

        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();

        let state_arc = self.state.clone();
        let post = self.post.clone();
        let pin = identity.pin.clone();
        let profile_id = self.active_profile_id.clone();
        let profile_name = profile_name(&profile_id).to_string();
        let tick_hz = self.tick_hz;

        {
            if let Ok(mut s) = state_arc.lock() {
                s.phase = ServerPhase::Starting;
                s.host_ip = lan_ip.to_string();
                s.port = DEFAULT_PORT;
                s.pin = pin.clone();
                s.pairing_uri = uri.clone();
                s.qr = qr;
                s.active_profile_id = profile_id;
                s.active_profile_name = profile_name;
                s.tick_hz = tick_hz;
                s.input_rate_hz = 0.0;
                s.latency_ms = None;
                s.last_state = GamepadState::neutral();
                s.diagnostics = controller_backend::diagnostics(DeviceStatus::Unplugged);
                s.driver = s.diagnostics.driver.clone();
                s.status_note.clear();
                post(s.clone());
            }
        }

        let handle = std::thread::Builder::new().name("smooth-controller-host".into()).spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() else {
                push_err(&state_arc, &post, "failed to create QUIC runtime".into());
                return;
            };

            let mut backend: Box<dyn VirtualGamepadBackend> = {
                let b = ViGEmBackend::new();
                if b.driver_status().is_available() {
                    Box::new(b)
                } else {
                    Box::new(NoopBackend::new("ViGEmBus driver not available"))
                }
            };

            rt.block_on(async move {
                let server_task = tokio::spawn(controller_net::run_host_server(identity, IpAddr::V4(Ipv4Addr::UNSPECIFIED), DEFAULT_PORT, host_name, cmd_rx, ev_tx));

                let mut last_ui_push = std::time::Instant::now();
                while let Some(ev) = ev_rx.recv().await {
                    match ev {
                        HostEvent::Listening { port } => {
                            if let Ok(mut s) = state_arc.lock() {
                                s.port = port;
                                s.phase = ServerPhase::WaitingForPhone;
                                post(s.clone());
                            }
                        }
                        HostEvent::PendingApproval { device_name, device_model, remote_addr } => {
                            if let Ok(mut s) = state_arc.lock() {
                                s.phase = ServerPhase::PendingApproval { device_name, device_model, remote_addr: remote_addr.to_string() };
                                post(s.clone());
                            }
                        }
                        HostEvent::Connected { device_name, remote_addr } => {
                            let dev = match backend.plug() {
                                Ok(d) => d,
                                Err(e) => {
                                    if let Ok(mut s) = state_arc.lock() {
                                        s.status_note = e;
                                    }
                                    DeviceStatus::Failed
                                }
                            };
                            let diag = controller_backend::diagnostics(dev);
                            if let Ok(mut s) = state_arc.lock() {
                                s.phase = ServerPhase::Connected { device_name, remote_addr: remote_addr.to_string() };
                                s.device = dev;
                                s.driver = diag.driver.clone();
                                s.diagnostics = diag;
                                post(s.clone());
                            }
                        }
                        HostEvent::State { state, seq: _, rate_hz, latency_ms } => {
                            let _ = backend.submit(&state);
                            if let Ok(mut s) = state_arc.lock() {
                                s.last_state = state;
                                s.input_rate_hz = rate_hz;
                                s.latency_ms = latency_ms;
                                if last_ui_push.elapsed().as_millis() >= 66 {
                                    last_ui_push = std::time::Instant::now();
                                    post(s.clone());
                                }
                            }
                        }
                        HostEvent::WatchdogNeutralized => {
                            let _ = backend.neutralize();
                            if let Ok(mut s) = state_arc.lock() {
                                s.last_state = GamepadState::neutral();
                                s.input_rate_hz = 0.0;
                                s.status_note = "Input neutralized (heartbeat watchdog)".into();
                                post(s.clone());
                            }
                        }
                        HostEvent::Disconnected { reason } => {
                            backend.unplug();
                            let diag = controller_backend::diagnostics(DeviceStatus::Unplugged);
                            if let Ok(mut s) = state_arc.lock() {
                                s.phase = ServerPhase::WaitingForPhone;
                                s.device = DeviceStatus::Unplugged;
                                s.last_state = GamepadState::neutral();
                                s.input_rate_hz = 0.0;
                                s.latency_ms = None;
                                s.diagnostics = diag;
                                s.status_note = reason;
                                post(s.clone());
                            }
                        }
                        HostEvent::Error(e) => {
                            if let Ok(mut s) = state_arc.lock() {
                                s.status_note = e;
                                post(s.clone());
                            }
                        }
                    }
                }

                backend.unplug();
                let _ = server_task.await;
            });
        });

        self.cmd_tx = Some(cmd_tx);
        self.worker = handle.ok();
    }

    pub fn stop(&mut self) {
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.send(HostCommand::Stop);
        }
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        self.update(|s| {
            s.phase = ServerPhase::Stopped;
            s.device = DeviceStatus::Unplugged;
            s.last_state = GamepadState::neutral();
            s.input_rate_hz = 0.0;
            s.latency_ms = None;
            s.qr = None;
            s.pin.clear();
            s.pairing_uri.clear();
            s.diagnostics = controller_backend::diagnostics(DeviceStatus::Unplugged);
            s.driver = s.diagnostics.driver.clone();
        });
    }

    pub fn regenerate_session(&mut self) {
        self.start();
    }

    pub fn approve(&self) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(HostCommand::Approve { active_profile: self.active_profile_id.clone(), tick_hz: self.tick_hz });
        }
    }

    pub fn reject(&self) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(HostCommand::Reject { reason: "Rejected on PC".into() });
        }
    }

    pub fn disconnect(&self) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(HostCommand::Disconnect { reason: "Disconnected by PC".into() });
        }
    }

    pub fn set_profile(&mut self, id: String) {
        self.active_profile_id = id.clone();
        let name = profile_name(&id).to_string();
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(HostCommand::ProfileChanged { profile_id: id.clone(), profile_name: name.clone() });
        }
        self.update(|s| {
            s.active_profile_id = id;
            s.active_profile_name = name;
        });
    }

    pub fn toggle_test_mode(&mut self) {
        self.update(|s| s.test_mode = !s.test_mode);
    }

    pub fn refresh_diagnostics(&self) {
        self.update(|s| {
            s.diagnostics = controller_backend::diagnostics(s.device);
            s.driver = s.diagnostics.driver.clone();
        });
    }

    fn update(&self, f: impl FnOnce(&mut HostSnapshot)) {
        if let Ok(mut s) = self.state.lock() {
            f(&mut s);
            (self.post)(s.clone());
        }
    }
}

impl Drop for ControllerHost {
    fn drop(&mut self) {
        self.stop();
    }
}

fn push_err(state: &Arc<Mutex<HostSnapshot>>, post: &Post<HostSnapshot>, msg: String) {
    if let Ok(mut s) = state.lock() {
        s.phase = ServerPhase::Error(msg.clone());
        s.status_note = msg;
        post(s.clone());
    }
}

fn profile_name(id: &str) -> &'static str {
    match id {
        DRIVING_PROFILE_ID => "Driving Controller",
        _ => "Standard Controller",
    }
}

/// Detects the primary outbound LAN IPv4 address using a non-transmitting UDP route probe.
pub fn detect_lan_ip() -> Ipv4Addr {
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("192.0.2.1:80").is_ok() {
            if let Ok(std::net::SocketAddr::V4(addr)) = sock.local_addr() {
                if !addr.ip().is_loopback() && !addr.ip().is_unspecified() {
                    return *addr.ip();
                }
            }
        }
    }
    Ipv4Addr::LOCALHOST
}

fn pc_hostname() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Smooth PC".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_matrix_encodes_pairing_uri() {
        let m = QrMatrix::encode("smooth-ctrl://pair?v=1&h=192.168.1.10&p=47821").unwrap();
        assert!(m.width >= 21);
        assert_eq!(m.modules.len(), m.width * m.width);
    }
}
