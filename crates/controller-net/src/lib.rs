//! QUIC + TLS 1.3 transport for Smooth Controller.
//!
//! Security model:
//! - Host generates a fresh self-signed Ed25519/ECDSA TLS 1.3 certificate on startup.
//! - The lowercase hex SHA-256 fingerprint of the DER certificate is embedded in the QR
//!   pairing code (`QrPairingPayload::fp`).
//! - Clients pin that exact SHA-256 fingerprint inside a custom `ServerCertVerifier` so
//!   connections are strictly authenticated and encrypted with TLS 1.3 without a central CA.
//! - After TLS handshake, the client sends a `PairRequest` containing the one-time random
//!   session token and 6-digit PIN. The host holds the request in `PendingApproval` until
//!   the user explicitly approves or rejects it on Windows.
//! - Rate-limiting locks out repeated invalid pairing attempts.
//! - Controller state snapshots travel as compact 32-byte QUIC unreliable datagrams for
//!   minimal head-of-line blocking and low latency.

use controller_core::GamepadState;
use controller_protocol::{
    ControlMessage, HeartbeatWatchdog, InputPacket, LatencyTracker, ProtocolError, QrPairingPayload, DEFAULT_TICK_HZ, DEFAULT_WATCHDOG_TIMEOUT_MS, MAX_CONTROL_FRAME_LEN, PROTOCOL_VERSION,
};
use quinn::{ClientConfig, Connection, Endpoint, RecvStream, SendStream, ServerConfig, TransportConfig};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, watch};

const ALPN: &[u8] = b"smooth-ctrl/1";
const MAX_PAIR_ATTEMPTS: u32 = 5;
const PAIR_SESSION_TTL_MS: u64 = 5 * 60 * 1000;

/// Generated ephemeral TLS 1.3 identity and pairing credentials for one host session.
#[derive(Clone, Debug)]
pub struct HostIdentity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    pub fingerprint_hex: String,
    pub session_id: String,
    pub token: String,
    pub pin: String,
    pub session_tag: u16,
    pub expires_at_unix_ms: u64,
}

impl HostIdentity {
    pub fn generate() -> Result<Self, String> {
        let cert = rcgen::generate_simple_self_signed(vec!["smooth-controller.local".into()]).map_err(|e| format!("cert generation failed: {e}"))?;
        let cert_der = cert.cert.der().to_vec();
        let key_der = cert.signing_key.serialize_der();
        let fingerprint_hex = sha256_hex(&cert_der);

        let sid = random_hex(16)?;
        let tok = random_hex(32)?;
        let pin = random_pin()?;
        let session_tag = controller_protocol::derive_session_tag(&sid, &tok);
        let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;

        Ok(Self { cert_der, key_der, fingerprint_hex, session_id: sid, token: tok, pin, session_tag, expires_at_unix_ms: now_ms + PAIR_SESSION_TTL_MS })
    }

    pub fn pairing_payload(&self, host_ip: &str, port: u16, host_name: &str) -> QrPairingPayload {
        QrPairingPayload {
            v: PROTOCOL_VERSION,
            host: host_ip.into(),
            port,
            fp: self.fingerprint_hex.clone(),
            sid: self.session_id.clone(),
            tok: self.token.clone(),
            pin: self.pin.clone(),
            name: host_name.into(),
            exp: self.expires_at_unix_ms,
        }
    }

    pub fn is_expired(&self) -> bool {
        let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        now_ms > self.expires_at_unix_ms
    }
}

/// Live events emitted from the QUIC host to the Windows shell / backend.
#[derive(Clone, Debug)]
pub enum HostEvent {
    Listening { port: u16 },
    PendingApproval { device_name: String, device_model: String, remote_addr: SocketAddr },
    Connected { device_name: String, remote_addr: SocketAddr },
    State { state: GamepadState, seq: u32, rate_hz: f32, latency_ms: Option<f32> },
    WatchdogNeutralized,
    Disconnected { reason: String },
    Error(String),
}

/// Commands from the Windows dashboard to the running QUIC host.
#[derive(Clone, Debug)]
pub enum HostCommand {
    Approve { active_profile: String, tick_hz: u16 },
    Reject { reason: String },
    Disconnect { reason: String },
    ProfileChanged { profile_id: String, profile_name: String },
    Stop,
}

fn crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    #[allow(deprecated)]
    let p = rustls::crypto::ring::default_provider();
    Arc::new(p)
}

/// Runs the QUIC TLS 1.3 controller host server until `HostCommand::Stop` is sent.
pub async fn run_host_server(
    identity: HostIdentity,
    bind_ip: IpAddr,
    port: u16,
    host_name: String,
    mut cmd_rx: mpsc::UnboundedReceiver<HostCommand>,
    event_tx: mpsc::UnboundedSender<HostEvent>,
) -> Result<(), String> {
    let server_cfg = build_server_config(&identity)?;
    let bind_addr = SocketAddr::new(bind_ip, port);
    let endpoint = Endpoint::server(server_cfg, bind_addr).map_err(|e| format!("failed to bind QUIC host on {bind_addr}: {e}"))?;
    let local_port = endpoint.local_addr().map(|a| a.port()).unwrap_or(bind_addr.port());
    let _ = event_tx.send(HostEvent::Listening { port: local_port });

    let mut failed_attempts = 0u32;

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(HostCommand::Stop) | None => {
                        endpoint.close(0u32.into(), b"host stopped");
                        return Ok(());
                    }
                    Some(HostCommand::Disconnect { .. } | HostCommand::Reject { .. }) => {}
                    Some(_) => {}
                }
            }
            incoming = endpoint.accept() => {
                let Some(inc) = incoming else {
                    return Ok(());
                };
                if failed_attempts >= MAX_PAIR_ATTEMPTS {
                    let _ = event_tx.send(HostEvent::Error("too many failed pairing attempts; regenerate session".into()));
                    inc.refuse();
                    continue;
                }
                let conn = match inc.await {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = event_tx.send(HostEvent::Error(format!("handshake failed: {e}")));
                        continue;
                    }
                };
                let remote = conn.remote_address();
                let res = handle_connection(
                    conn,
                    remote,
                    &identity,
                    &host_name,
                    &mut cmd_rx,
                    &event_tx,
                    &mut failed_attempts,
                ).await;
                if let Err(e) = res {
                    let _ = event_tx.send(HostEvent::Disconnected { reason: e });
                }
                // Check if Stop was requested while handling the client
                if let Ok(HostCommand::Stop) = cmd_rx.try_recv() {
                    endpoint.close(0u32.into(), b"host stopped");
                    return Ok(());
                }
            }
        }
    }
}

async fn handle_connection(
    conn: Connection,
    remote: SocketAddr,
    identity: &HostIdentity,
    host_name: &str,
    cmd_rx: &mut mpsc::UnboundedReceiver<HostCommand>,
    event_tx: &mpsc::UnboundedSender<HostEvent>,
    failed_attempts: &mut u32,
) -> Result<(), String> {
    let (mut send, mut recv) = conn.accept_bi().await.map_err(|e| format!("control stream open failed: {e}"))?;

    let req = tokio::time::timeout(Duration::from_secs(10), read_control_msg(&mut recv)).await.map_err(|_| "pair request timed out".to_string())??;

    let ControlMessage::PairRequest { protocol_version, device_name, device_model, session_id, token, pin } = req else {
        return Err("expected pair_request".into());
    };

    if protocol_version != PROTOCOL_VERSION {
        let _ = write_control_msg(&mut send, &ControlMessage::PairRejected { reason: "incompatible protocol version".into() }).await;
        return Err("incompatible protocol version".into());
    }

    if identity.is_expired() {
        let _ = write_control_msg(&mut send, &ControlMessage::PairRejected { reason: "pairing session expired".into() }).await;
        return Err("pairing session expired".into());
    }

    let creds_ok = constant_time_eq(session_id.as_bytes(), identity.session_id.as_bytes())
        && constant_time_eq(token.as_bytes(), identity.token.as_bytes())
        && constant_time_eq(pin.as_bytes(), identity.pin.as_bytes());
    if !creds_ok {
        *failed_attempts = failed_attempts.saturating_add(1);
        let _ = write_control_msg(&mut send, &ControlMessage::PairRejected { reason: "invalid session credentials or PIN".into() }).await;
        let _ = send.finish();
        tokio::time::sleep(Duration::from_millis(60)).await;
        conn.close(1u32.into(), b"invalid credentials");
        return Err("invalid pairing credentials".into());
    }

    *failed_attempts = 0;
    write_control_msg(&mut send, &ControlMessage::PairPending { host_name: host_name.into() }).await?;
    let _ = event_tx.send(HostEvent::PendingApproval { device_name: device_name.clone(), device_model, remote_addr: remote });

    // Wait for explicit user approval on Windows.
    let (active_profile, tick_hz) = loop {
        tokio::select! {
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(HostCommand::Approve { active_profile, tick_hz }) => {
                        break (active_profile, tick_hz.clamp(60, 120));
                    }
                    Some(HostCommand::Reject { reason }) => {
                        let _ = write_control_msg(&mut send, &ControlMessage::PairRejected { reason: reason.clone() }).await;
                        conn.close(1u32.into(), b"rejected");
                        return Err(reason);
                    }
                    Some(HostCommand::Stop) | None => {
                        conn.close(0u32.into(), b"host stopped");
                        return Err("host stopped".into());
                    }
                    _ => {}
                }
            }
            closed = conn.closed() => {
                return Err(format!("client disconnected before approval: {closed}"));
            }
        }
    };

    write_control_msg(
        &mut send,
        &ControlMessage::PairApproved {
            host_name: host_name.into(),
            session_id: identity.session_id.clone(),
            session_tag: identity.session_tag,
            active_profile,
            tick_hz: tick_hz.max(DEFAULT_TICK_HZ),
            watchdog_timeout_ms: DEFAULT_WATCHDOG_TIMEOUT_MS,
        },
    )
    .await?;

    let _ = event_tx.send(HostEvent::Connected { device_name, remote_addr: remote });

    let epoch = Instant::now();
    let mut watchdog = HeartbeatWatchdog::new(DEFAULT_WATCHDOG_TIMEOUT_MS);
    let mut wd_interval = tokio::time::interval(Duration::from_millis(25));
    let mut rate_window_start = Instant::now();
    let mut packets_in_window = 0u32;
    let mut current_rate_hz = 0.0f32;
    let mut latency = LatencyTracker::default();
    let mut last_neutralized = false;

    loop {
        tokio::select! {
            dg = conn.read_datagram() => {
                let bytes = match dg {
                    Ok(b) => b,
                    Err(e) => {
                        let _ = event_tx.send(HostEvent::WatchdogNeutralized);
                        return Err(format!("datagram closed: {e}"));
                    }
                };
                if let Ok(pkt) = InputPacket::decode(&bytes) {
                    if pkt.session_tag != identity.session_tag {
                        continue;
                    }
                    let now_ms = epoch.elapsed().as_millis() as u64;
                    if !watchdog.accept_packet(pkt.seq, now_ms) {
                        continue;
                    }
                    last_neutralized = false;
                    packets_in_window += 1;
                    let el = rate_window_start.elapsed().as_secs_f32();
                    if el >= 0.5 {
                        current_rate_hz = packets_in_window as f32 / el;
                        packets_in_window = 0;
                        rate_window_start = Instant::now();
                    }
                    let _ = event_tx.send(HostEvent::State {
                        state: pkt.to_gamepad_state(),
                        seq: pkt.seq,
                        rate_hz: current_rate_hz,
                        latency_ms: latency.average_ms(),
                    });
                }
            }
            msg = read_control_msg(&mut recv) => {
                match msg {
                    Ok(ControlMessage::Ping { seq, client_time_us }) => {
                        let host_time_us = epoch.elapsed().as_micros() as u64;
                        let _ = write_control_msg(&mut send, &ControlMessage::Pong { seq, client_time_us, host_time_us }).await;
                        latency.record_rtt_us(conn.rtt().as_micros() as u64);
                    }
                    Ok(ControlMessage::Disconnect { reason }) => {
                        let _ = event_tx.send(HostEvent::WatchdogNeutralized);
                        conn.close(0u32.into(), b"client disconnect");
                        return Err(reason);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        let _ = event_tx.send(HostEvent::WatchdogNeutralized);
                        return Err(e);
                    }
                }
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(HostCommand::ProfileChanged { profile_id, profile_name }) => {
                        let _ = write_control_msg(&mut send, &ControlMessage::ProfileChanged { profile_id, profile_name }).await;
                    }
                    Some(HostCommand::Disconnect { reason } | HostCommand::Reject { reason }) => {
                        let _ = write_control_msg(&mut send, &ControlMessage::Disconnect { reason: reason.clone() }).await;
                        let _ = event_tx.send(HostEvent::WatchdogNeutralized);
                        conn.close(0u32.into(), b"disconnected by host");
                        return Err(reason);
                    }
                    Some(HostCommand::Stop) | None => {
                        let _ = event_tx.send(HostEvent::WatchdogNeutralized);
                        conn.close(0u32.into(), b"host stopped");
                        return Err("host stopped".into());
                    }
                    Some(HostCommand::Approve { .. }) => {}
                }
            }
            _ = wd_interval.tick() => {
                let now_ms = epoch.elapsed().as_millis() as u64;
                if watchdog.check_expired(now_ms) && !last_neutralized {
                    last_neutralized = true;
                    current_rate_hz = 0.0;
                    let _ = event_tx.send(HostEvent::WatchdogNeutralized);
                }
            }
        }
    }
}

/// Client connection events reported to the Android (or test) UI.
#[derive(Clone, Debug)]
pub enum ClientEvent {
    Connecting,
    WaitingApproval { host_name: String },
    Connected { host_name: String, tick_hz: u16 },
    LatencyMs(f32),
    Rejected(String),
    Disconnected(String),
}

/// Runs the QUIC TLS 1.3 client loop, pinning the SHA-256 fingerprint from the QR code.
pub async fn run_client(
    pairing: QrPairingPayload,
    device_name: String,
    device_model: String,
    mut state_rx: watch::Receiver<GamepadState>,
    mut stop_rx: watch::Receiver<bool>,
    event_tx: mpsc::UnboundedSender<ClientEvent>,
) -> Result<(), String> {
    let _ = event_tx.send(ClientEvent::Connecting);
    pairing.validate().map_err(|e| e.to_string())?;

    let client_cfg = build_client_config(&pairing.fp)?;
    let bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);
    let mut endpoint = Endpoint::client(bind_addr).map_err(|e| format!("client bind failed: {e}"))?;
    endpoint.set_default_client_config(client_cfg);

    let remote_ip: IpAddr = pairing.host.parse().map_err(|e| format!("invalid host IP '{}': {e}", pairing.host))?;
    let remote = SocketAddr::new(remote_ip, pairing.port);
    let conn = endpoint.connect(remote, "smooth-controller.local").map_err(|e| format!("connect init failed: {e}"))?.await.map_err(|e| format!("connect failed: {e}"))?;

    let (mut send, mut recv) = conn.open_bi().await.map_err(|e| format!("open stream failed: {e}"))?;

    write_control_msg(
        &mut send,
        &ControlMessage::PairRequest { protocol_version: PROTOCOL_VERSION, device_name, device_model, session_id: pairing.sid.clone(), token: pairing.tok.clone(), pin: pairing.pin.clone() },
    )
    .await?;

    let (session_tag, tick_hz) = loop {
        match read_control_msg(&mut recv).await? {
            ControlMessage::PairPending { host_name } => {
                let _ = event_tx.send(ClientEvent::WaitingApproval { host_name });
            }
            ControlMessage::PairApproved { host_name, session_tag, tick_hz, .. } => {
                let _ = event_tx.send(ClientEvent::Connected { host_name, tick_hz });
                break (session_tag, tick_hz.clamp(60, 120));
            }
            ControlMessage::PairRejected { reason } => {
                let _ = event_tx.send(ClientEvent::Rejected(reason.clone()));
                return Err(reason);
            }
            ControlMessage::Disconnect { reason } => {
                let _ = event_tx.send(ClientEvent::Disconnected(reason.clone()));
                return Err(reason);
            }
            _ => {}
        }
    };

    let epoch = Instant::now();
    let mut seq = 1u32;
    let mut ping_seq = 1u32;
    let mut send_tick = tokio::time::interval(Duration::from_micros(1_000_000 / tick_hz as u64));
    let mut ping_tick = tokio::time::interval(Duration::from_millis(500));

    loop {
        tokio::select! {
            _ = stop_rx.changed() => {
                if *stop_rx.borrow() {
                    // Send a final neutral packet before closing.
                    let neutral = InputPacket::from_state(seq, epoch.elapsed().as_micros() as u64, session_tag, GamepadState::neutral());
                    let _ = conn.send_datagram(neutral.encode().to_vec().into());
                    let _ = write_control_msg(&mut send, &ControlMessage::Disconnect { reason: "user disconnected".into() }).await;
                    conn.close(0u32.into(), b"bye");
                    let _ = event_tx.send(ClientEvent::Disconnected("Disconnected".into()));
                    return Ok(());
                }
            }
            _ = send_tick.tick() => {
                let st = *state_rx.borrow_and_update();
                let ts = epoch.elapsed().as_micros() as u64;
                let pkt = InputPacket::from_state(seq, ts, session_tag, st);
                seq = seq.wrapping_add(1);
                if conn.send_datagram(pkt.encode().to_vec().into()).is_err() {
                    let _ = event_tx.send(ClientEvent::Disconnected("Connection lost".into()));
                    return Err("datagram send failed".into());
                }
            }
            _ = ping_tick.tick() => {
                let now_us = epoch.elapsed().as_micros() as u64;
                let _ = write_control_msg(&mut send, &ControlMessage::Ping { seq: ping_seq, client_time_us: now_us }).await;
                ping_seq = ping_seq.wrapping_add(1);
            }
            msg = read_control_msg(&mut recv) => {
                match msg {
                    Ok(ControlMessage::Pong { client_time_us, .. }) => {
                        let now_us = epoch.elapsed().as_micros() as u64;
                        let rtt_ms = now_us.saturating_sub(client_time_us) as f32 / 1000.0;
                        let _ = event_tx.send(ClientEvent::LatencyMs(rtt_ms));
                    }
                    Ok(ControlMessage::Disconnect { reason }) => {
                        let _ = event_tx.send(ClientEvent::Disconnected(reason.clone()));
                        return Err(reason);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        let _ = event_tx.send(ClientEvent::Disconnected(e.clone()));
                        return Err(e);
                    }
                }
            }
        }
    }
}

fn build_server_config(identity: &HostIdentity) -> Result<ServerConfig, String> {
    let cert = CertificateDer::from(identity.cert_der.clone());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key_der.clone()));
    let mut tls = rustls::ServerConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS protocol config failed: {e}"))?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .map_err(|e| format!("TLS server config failed: {e}"))?;
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let quic_tls = quinn::crypto::rustls::QuicServerConfig::try_from(tls).map_err(|e| format!("QUIC server config failed: {e}"))?;
    let mut cfg = ServerConfig::with_crypto(Arc::new(quic_tls));
    let mut transport = TransportConfig::default();
    transport.max_idle_timeout(Some(Duration::from_secs(10).try_into().map_err(|_| "invalid idle timeout".to_string())?));
    transport.datagram_receive_buffer_size(Some(64 * 1024));
    cfg.transport_config(Arc::new(transport));
    Ok(cfg)
}

fn build_client_config(expected_fp_hex: &str) -> Result<ClientConfig, String> {
    let verifier = Arc::new(PinnedFingerprintVerifier(expected_fp_hex.to_ascii_lowercase()));
    let mut tls = rustls::ClientConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS protocol config failed: {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let quic_tls = quinn::crypto::rustls::QuicClientConfig::try_from(tls).map_err(|e| format!("QUIC client config failed: {e}"))?;
    Ok(ClientConfig::new(Arc::new(quic_tls)))
}

#[derive(Debug)]
struct PinnedFingerprintVerifier(String);

impl ServerCertVerifier for PinnedFingerprintVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let actual = sha256_hex(end_entity.as_ref());
        if constant_time_eq(actual.as_bytes(), self.0.as_bytes()) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::BadSignature))
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &crypto_provider().signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &crypto_provider().signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        crypto_provider().signature_verification_algorithms.supported_schemes()
    }
}

async fn write_control_msg(send: &mut SendStream, msg: &ControlMessage) -> Result<(), String> {
    let frame = msg.encode_frame().map_err(|e| e.to_string())?;
    send.write_all(&frame).await.map_err(|e| format!("control write failed: {e}"))
}

async fn read_control_msg(recv: &mut RecvStream) -> Result<ControlMessage, String> {
    let mut len_buf = [0u8; 4];
    recv.read_exact(&mut len_buf).await.map_err(|e| format!("control read failed: {e}"))?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_CONTROL_FRAME_LEN {
        return Err(ProtocolError::BadLength(len).to_string());
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf).await.map_err(|e| format!("control body read failed: {e}"))?;
    ControlMessage::decode_json(&buf).map_err(|e| e.to_string())
}

fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    to_hex(&digest)
}

fn random_hex(num_bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; num_bytes];
    getrandom::getrandom(&mut buf).map_err(|e| format!("rng failed: {e}"))?;
    Ok(to_hex(&buf))
}

fn random_pin() -> Result<String, String> {
    let mut buf = [0u8; 4];
    getrandom::getrandom(&mut buf).map_err(|e| format!("rng failed: {e}"))?;
    let num = u32::from_le_bytes(buf) % 1_000_000;
    Ok(format!("{num:06}"))
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use controller_core::btn;

    #[tokio::test]
    async fn quic_pairing_approval_datagram_and_watchdog_roundtrip() {
        let id = HostIdentity::generate().unwrap();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();

        let server_id = id.clone();
        let server = tokio::spawn(async move { run_host_server(server_id, IpAddr::V4(Ipv4Addr::LOCALHOST), 0, "Test PC".into(), cmd_rx, ev_tx).await });

        let port = match tokio::time::timeout(Duration::from_secs(3), ev_rx.recv()).await.unwrap() {
            Some(HostEvent::Listening { port }) => port,
            None => panic!("server exited early: {:?}", server.await),
            other => panic!("expected Listening, got {other:?}"),
        };

        let pairing = id.pairing_payload("127.0.0.1", port, "Test PC");
        let (state_tx, state_rx) = watch::channel(GamepadState { buttons: btn::A | btn::RB, right_trigger: 0.75, left_x: -0.5, ..GamepadState::neutral() });
        let (stop_tx, stop_rx) = watch::channel(false);
        let (cev_tx, _cev_rx) = mpsc::unbounded_channel();

        let client = tokio::spawn(async move { run_client(pairing, "Pixel Test".into(), "Android".into(), state_rx, stop_rx, cev_tx).await });

        // Wait for pending approval, approve it, and verify State arrives.
        let mut saw_pending = false;
        let mut saw_state = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline && !saw_state {
            if let Ok(Some(ev)) = tokio::time::timeout(Duration::from_millis(500), ev_rx.recv()).await {
                match ev {
                    HostEvent::PendingApproval { device_name, .. } => {
                        assert_eq!(device_name, "Pixel Test");
                        saw_pending = true;
                        cmd_tx.send(HostCommand::Approve { active_profile: "builtin.driving".into(), tick_hz: 60 }).unwrap();
                    }
                    HostEvent::State { state, .. } => {
                        assert!(state.is_pressed(btn::A));
                        assert!(state.is_pressed(btn::RB));
                        assert!((state.right_trigger - 0.75).abs() < 0.02);
                        assert!((state.left_x - (-0.5)).abs() < 0.02);
                        saw_state = true;
                    }
                    _ => {}
                }
            }
        }
        assert!(saw_pending);
        assert!(saw_state);

        // Update state to neutral and stop cleanly.
        let _ = state_tx.send(GamepadState::neutral());
        let _ = stop_tx.send(true);
        let _ = cmd_tx.send(HostCommand::Stop);
        let _ = tokio::time::timeout(Duration::from_secs(3), client).await;
        let _ = tokio::time::timeout(Duration::from_secs(3), server).await;
    }

    #[tokio::test]
    async fn wrong_pin_is_rejected() {
        let id = HostIdentity::generate().unwrap();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        let server_id = id.clone();
        let server = tokio::spawn(async move { run_host_server(server_id, IpAddr::V4(Ipv4Addr::LOCALHOST), 0, "Test PC".into(), cmd_rx, ev_tx).await });
        let port = match tokio::time::timeout(Duration::from_secs(3), ev_rx.recv()).await.unwrap() {
            Some(HostEvent::Listening { port }) => port,
            None => panic!("server exited early: {:?}", server.await),
            other => panic!("expected Listening, got {other:?}"),
        };
        let mut pairing = id.pairing_payload("127.0.0.1", port, "Test PC");
        pairing.pin = if pairing.pin == "000000" { "111111".into() } else { "000000".into() };
        let (_state_tx, state_rx) = watch::channel(GamepadState::neutral());
        let (_stop_tx, stop_rx) = watch::channel(false);
        let (cev_tx, mut cev_rx) = mpsc::unbounded_channel();
        let _ = run_client(pairing, "Bad".into(), "Test".into(), state_rx, stop_rx, cev_tx).await;
        let mut rejected = false;
        while let Ok(ev) = cev_rx.try_recv() {
            if matches!(ev, ClientEvent::Rejected(_)) {
                rejected = true;
            }
        }
        assert!(rejected);
        let _ = cmd_tx.send(HostCommand::Stop);
        let _ = tokio::time::timeout(Duration::from_secs(3), server).await;
    }
}
