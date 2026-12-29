//! Wire protocol for Smooth Controller.
//!
//! - Control plane: versioned JSON messages (`ControlMessage`) carried over a reliable,
//!   TLS 1.3-encrypted QUIC bidirectional stream.
//! - Data plane: fixed 32-byte little-endian binary datagrams (`InputPacket`) with zero
//!   heap allocation on the hot path, integrity checksum, sequence deduplication, and
//!   monotonic timestamps.
//! - Safety: `HeartbeatWatchdog` neutralizes inputs if valid packets stop arriving
//!   within 150–250 ms (default 200 ms).

use controller_core::{GamepadState, RawGamepadState};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const PROTOCOL_VERSION: u8 = 1;
pub const INPUT_MAGIC: u16 = 0x5343; // "SC"
pub const INPUT_PACKET_LEN: usize = 32;
pub const DEFAULT_PORT: u16 = 47821;
pub const DEFAULT_TICK_HZ: u16 = 60;
pub const MIN_TICK_HZ: u16 = 60;
pub const MAX_TICK_HZ: u16 = 120;
pub const DEFAULT_WATCHDOG_TIMEOUT_MS: u64 = 200;
pub const MAX_CONTROL_FRAME_LEN: usize = 64 * 1024;
pub const QR_URI_SCHEME: &str = "smooth-ctrl://pair";

pub mod flags {
    pub const NONE: u8 = 0;
    pub const HEARTBEAT: u8 = 1 << 0;
    pub const NEUTRAL: u8 = 1 << 1;
}

/// Errors produced when decoding protocol messages or datagrams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProtocolError {
    BadLength(usize),
    BadMagic(u16),
    UnsupportedVersion(u8),
    BadChecksum,
    InvalidPayload(String),
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadLength(n) => write!(f, "invalid packet length: {n}"),
            Self::BadMagic(m) => write!(f, "invalid packet magic: {m:#06x}"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported protocol version: {v}"),
            Self::BadChecksum => write!(f, "input packet checksum mismatch"),
            Self::InvalidPayload(s) => write!(f, "invalid payload: {s}"),
        }
    }
}

impl std::error::Error for ProtocolError {}

/// Compact 32-byte binary input snapshot sent over unreliable QUIC datagrams.
///
/// Layout (little-endian):
/// - `[0..2]`   magic (`0x5343`)
/// - `[2]`      version (`1`)
/// - `[3]`      flags (`flags::*`)
/// - `[4..8]`   seq (`u32`)
/// - `[8..16]`  timestamp_us (`u64`, monotonic from client)
/// - `[16..18]` buttons (`u16` XInput mask)
/// - `[18]`     left_trigger (`u8`)
/// - `[19]`     right_trigger (`u8`)
/// - `[20..22]` left_x (`i16`)
/// - `[22..24]` left_y (`i16`)
/// - `[24..26]` right_x (`i16`)
/// - `[26..28]` right_y (`i16`)
/// - `[28..30]` session_tag (`u16`, truncated binding tag)
/// - `[30..32]` checksum (`u16`, FNV-1a fold over bytes `[0..30]`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputPacket {
    pub seq: u32,
    pub timestamp_us: u64,
    pub session_tag: u16,
    pub flags: u8,
    pub state: RawGamepadState,
}

impl InputPacket {
    pub fn from_state(seq: u32, timestamp_us: u64, session_tag: u16, state: GamepadState) -> Self {
        let mut s = state;
        s.sanitize();
        let f = if s.is_neutral() { flags::NEUTRAL } else { flags::NONE };
        Self { seq, timestamp_us, session_tag, flags: f, state: s.to_raw() }
    }

    pub const fn heartbeat(seq: u32, timestamp_us: u64, session_tag: u16) -> Self {
        Self {
            seq,
            timestamp_us,
            session_tag,
            flags: flags::HEARTBEAT | flags::NEUTRAL,
            state: RawGamepadState { buttons: 0, left_trigger: 0, right_trigger: 0, left_x: 0, left_y: 0, right_x: 0, right_y: 0 },
        }
    }

    /// Encodes into a stack-allocated 32-byte array (zero heap allocation).
    pub fn encode(&self) -> [u8; INPUT_PACKET_LEN] {
        let mut b = [0u8; INPUT_PACKET_LEN];
        b[0..2].copy_from_slice(&INPUT_MAGIC.to_le_bytes());
        b[2] = PROTOCOL_VERSION;
        b[3] = self.flags;
        b[4..8].copy_from_slice(&self.seq.to_le_bytes());
        b[8..16].copy_from_slice(&self.timestamp_us.to_le_bytes());
        b[16..18].copy_from_slice(&self.state.buttons.to_le_bytes());
        b[18] = self.state.left_trigger;
        b[19] = self.state.right_trigger;
        b[20..22].copy_from_slice(&self.state.left_x.to_le_bytes());
        b[22..24].copy_from_slice(&self.state.left_y.to_le_bytes());
        b[24..26].copy_from_slice(&self.state.right_x.to_le_bytes());
        b[26..28].copy_from_slice(&self.state.right_y.to_le_bytes());
        b[28..30].copy_from_slice(&self.session_tag.to_le_bytes());
        let sum = checksum16(&b[0..30]);
        b[30..32].copy_from_slice(&sum.to_le_bytes());
        b
    }

    /// Decodes and validates a raw datagram slice.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() != INPUT_PACKET_LEN {
            return Err(ProtocolError::BadLength(bytes.len()));
        }
        let magic = u16::from_le_bytes([bytes[0], bytes[1]]);
        if magic != INPUT_MAGIC {
            return Err(ProtocolError::BadMagic(magic));
        }
        let ver = bytes[2];
        if ver != PROTOCOL_VERSION {
            return Err(ProtocolError::UnsupportedVersion(ver));
        }
        let expected = checksum16(&bytes[0..30]);
        let actual = u16::from_le_bytes([bytes[30], bytes[31]]);
        if expected != actual {
            return Err(ProtocolError::BadChecksum);
        }
        Ok(Self {
            flags: bytes[3],
            seq: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            timestamp_us: u64::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]]),
            state: RawGamepadState {
                buttons: u16::from_le_bytes([bytes[16], bytes[17]]) & controller_core::btn::ALL_MASK,
                left_trigger: bytes[18],
                right_trigger: bytes[19],
                left_x: i16::from_le_bytes([bytes[20], bytes[21]]),
                left_y: i16::from_le_bytes([bytes[22], bytes[23]]),
                right_x: i16::from_le_bytes([bytes[24], bytes[25]]),
                right_y: i16::from_le_bytes([bytes[26], bytes[27]]),
            },
            session_tag: u16::from_le_bytes([bytes[28], bytes[29]]),
        })
    }

    pub fn to_gamepad_state(&self) -> GamepadState {
        if (self.flags & flags::NEUTRAL) != 0 {
            GamepadState::neutral()
        } else {
            GamepadState::from_raw(self.state)
        }
    }
}

/// Fast non-cryptographic 16-bit integrity checksum (transport is already TLS 1.3 authenticated).
#[inline]
fn checksum16(data: &[u8]) -> u16 {
    let mut h: u32 = 0x811C_9DC5;
    for &byte in data {
        h ^= byte as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    ((h >> 16) ^ (h & 0xFFFF)) as u16
}

/// Derives a 16-bit session tag from session credentials to guard against stale datagrams.
pub fn derive_session_tag(session_id: &str, token_hex: &str) -> u16 {
    let mut h: u32 = 0x811C_9DC5;
    for &byte in session_id.as_bytes().iter().chain(token_hex.as_bytes()) {
        h ^= byte as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    ((h >> 16) ^ (h & 0xFFFF)) as u16
}

/// Pairing payload encoded into the Windows host QR code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QrPairingPayload {
    pub v: u8,
    pub host: String,
    pub port: u16,
    /// Lowercase hex SHA-256 fingerprint of the host's self-signed TLS 1.3 certificate.
    pub fp: String,
    /// Random hex session identifier.
    pub sid: String,
    /// Random hex one-time pairing token.
    pub tok: String,
    /// 6-digit human-readable pairing PIN.
    pub pin: String,
    /// Host display name.
    pub name: String,
    /// Session expiry timestamp in Unix milliseconds.
    pub exp: u64,
}

impl QrPairingPayload {
    /// Encodes as a compact `smooth-ctrl://pair?...` URI suitable for QR scanning.
    pub fn to_uri(&self) -> String {
        format!(
            "{QR_URI_SCHEME}?v={}&h={}&p={}&fp={}&sid={}&tok={}&pin={}&n={}&exp={}",
            self.v,
            pct_encode(&self.host),
            self.port,
            pct_encode(&self.fp),
            pct_encode(&self.sid),
            pct_encode(&self.tok),
            pct_encode(&self.pin),
            pct_encode(&self.name),
            self.exp,
        )
    }

    /// Parses a `smooth-ctrl://pair?...` URI or raw JSON payload.
    pub fn parse(input: &str) -> Result<Self, ProtocolError> {
        let trimmed = input.trim();
        if trimmed.starts_with('{') {
            let p: Self = serde_json::from_str(trimmed).map_err(|e| ProtocolError::InvalidPayload(e.to_string()))?;
            p.validate()?;
            return Ok(p);
        }
        let rest = trimmed.strip_prefix(QR_URI_SCHEME).and_then(|s| s.strip_prefix('?')).ok_or_else(|| ProtocolError::InvalidPayload("unrecognized pairing URI".into()))?;
        let mut v = None;
        let mut host = None;
        let mut port = None;
        let mut fp = None;
        let mut sid = None;
        let mut tok = None;
        let mut pin = None;
        let mut name = String::new();
        let mut exp = 0u64;

        for pair in rest.split('&') {
            let (k, val) = pair.split_once('=').ok_or_else(|| ProtocolError::InvalidPayload("malformed query pair".into()))?;
            let decoded = pct_decode(val)?;
            match k {
                "v" => v = decoded.parse::<u8>().ok(),
                "h" => host = Some(decoded),
                "p" => port = decoded.parse::<u16>().ok(),
                "fp" => fp = Some(decoded),
                "sid" => sid = Some(decoded),
                "tok" => tok = Some(decoded),
                "pin" => pin = Some(decoded),
                "n" => name = decoded,
                "exp" => exp = decoded.parse::<u64>().unwrap_or(0),
                _ => {}
            }
        }
        let payload = Self {
            v: v.ok_or_else(|| ProtocolError::InvalidPayload("missing version".into()))?,
            host: host.ok_or_else(|| ProtocolError::InvalidPayload("missing host".into()))?,
            port: port.ok_or_else(|| ProtocolError::InvalidPayload("missing port".into()))?,
            fp: fp.ok_or_else(|| ProtocolError::InvalidPayload("missing fingerprint".into()))?,
            sid: sid.ok_or_else(|| ProtocolError::InvalidPayload("missing session id".into()))?,
            tok: tok.ok_or_else(|| ProtocolError::InvalidPayload("missing token".into()))?,
            pin: pin.ok_or_else(|| ProtocolError::InvalidPayload("missing pin".into()))?,
            name,
            exp,
        };
        payload.validate()?;
        Ok(payload)
    }

    pub fn validate(&self) -> Result<(), ProtocolError> {
        if self.v != PROTOCOL_VERSION {
            return Err(ProtocolError::UnsupportedVersion(self.v));
        }
        if self.host.is_empty() || self.port == 0 {
            return Err(ProtocolError::InvalidPayload("invalid host or port".into()));
        }
        if self.fp.len() != 64 || !self.fp.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(ProtocolError::InvalidPayload("certificate fingerprint must be 64 hex chars".into()));
        }
        if self.sid.len() < 16 || self.tok.len() < 32 {
            return Err(ProtocolError::InvalidPayload("session credentials too short".into()));
        }
        if !is_valid_pin(&self.pin) {
            return Err(ProtocolError::InvalidPayload("PIN must be 6 ASCII digits".into()));
        }
        Ok(())
    }

    pub fn session_tag(&self) -> u16 {
        derive_session_tag(&self.sid, &self.tok)
    }
}

/// Validates a 6-digit numeric pairing PIN.
#[inline]
pub fn is_valid_pin(pin: &str) -> bool {
    pin.len() == 6 && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Reliable control-plane messages exchanged over a QUIC stream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlMessage {
    PairRequest { protocol_version: u8, device_name: String, device_model: String, session_id: String, token: String, pin: String },
    PairPending { host_name: String },
    PairApproved { host_name: String, session_id: String, session_tag: u16, active_profile: String, tick_hz: u16, watchdog_timeout_ms: u64 },
    PairRejected { reason: String },
    Ping { seq: u32, client_time_us: u64 },
    Pong { seq: u32, client_time_us: u64, host_time_us: u64 },
    ProfileChanged { profile_id: String, profile_name: String },
    Disconnect { reason: String },
}

impl ControlMessage {
    pub fn encode_frame(&self) -> Result<Vec<u8>, ProtocolError> {
        let json = serde_json::to_vec(self).map_err(|e| ProtocolError::InvalidPayload(e.to_string()))?;
        if json.len() > MAX_CONTROL_FRAME_LEN {
            return Err(ProtocolError::BadLength(json.len()));
        }
        let mut out = Vec::with_capacity(4 + json.len());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(&json);
        Ok(out)
    }

    pub fn decode_json(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() > MAX_CONTROL_FRAME_LEN {
            return Err(ProtocolError::BadLength(bytes.len()));
        }
        serde_json::from_slice(bytes).map_err(|e| ProtocolError::InvalidPayload(e.to_string()))
    }
}

/// Tracks packet freshness, handles wrap-around sequence comparison, and triggers
/// immediate neutralization when no valid input arrives inside the watchdog timeout.
#[derive(Clone, Debug)]
pub struct HeartbeatWatchdog {
    timeout_ms: u64,
    last_packet_ms: Option<u64>,
    last_seq: Option<u32>,
    timed_out: bool,
    dropped_stale: u64,
}

impl HeartbeatWatchdog {
    pub fn new(timeout_ms: u64) -> Self {
        Self { timeout_ms: timeout_ms.clamp(50, 2000), last_packet_ms: None, last_seq: None, timed_out: false, dropped_stale: 0 }
    }

    pub const fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }

    pub const fn dropped_stale(&self) -> u64 {
        self.dropped_stale
    }

    /// Validates sequence order and records arrival time (`now_ms` monotonic).
    /// Returns `true` if the packet is newer and should be applied.
    pub fn accept_packet(&mut self, seq: u32, now_ms: u64) -> bool {
        if let Some(prev) = self.last_seq {
            // Signed modular difference handles u32 wrap-around cleanly.
            let diff = seq.wrapping_sub(prev) as i32;
            if diff <= 0 {
                self.dropped_stale = self.dropped_stale.saturating_add(1);
                return false;
            }
        }
        self.last_seq = Some(seq);
        self.last_packet_ms = Some(now_ms);
        self.timed_out = false;
        true
    }

    /// Checks whether the watchdog has expired. Returns `true` on transition to timeout
    /// (or while already timed out when previously active).
    pub fn check_expired(&mut self, now_ms: u64) -> bool {
        let Some(last) = self.last_packet_ms else {
            return false;
        };
        if now_ms.saturating_sub(last) >= self.timeout_ms {
            self.timed_out = true;
            return true;
        }
        false
    }

    pub const fn is_timed_out(&self) -> bool {
        self.timed_out
    }

    pub fn reset(&mut self) {
        self.last_packet_ms = None;
        self.last_seq = None;
        self.timed_out = false;
        self.dropped_stale = 0;
    }
}

/// Rolling RTT/latency tracker using recent ping/pong samples.
#[derive(Clone, Debug)]
pub struct LatencyTracker {
    samples: VecDeque<f32>,
    cap: usize,
}

impl Default for LatencyTracker {
    fn default() -> Self {
        Self::new(32)
    }
}

impl LatencyTracker {
    pub fn new(cap: usize) -> Self {
        Self { samples: VecDeque::with_capacity(cap.max(4)), cap: cap.max(4) }
    }

    pub fn record_rtt_us(&mut self, rtt_us: u64) {
        let ms = rtt_us as f32 / 1000.0;
        if self.samples.len() == self.cap {
            self.samples.pop_front();
        }
        self.samples.push_back(ms);
    }

    pub fn average_ms(&self) -> Option<f32> {
        if self.samples.is_empty() {
            return None;
        }
        let sum: f32 = self.samples.iter().sum();
        Some(sum / self.samples.len() as f32)
    }

    pub fn min_ms(&self) -> Option<f32> {
        self.samples.iter().copied().reduce(f32::min)
    }

    pub fn max_ms(&self) -> Option<f32> {
        self.samples.iter().copied().reduce(f32::max)
    }
}

fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(hex_digit(b >> 4));
            out.push(hex_digit(b & 0x0F));
        }
    }
    out
}

fn pct_decode(s: &str) -> Result<String, ProtocolError> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(ProtocolError::InvalidPayload("truncated escape".into()));
            }
            let hi = from_hex(bytes[i + 1])?;
            let lo = from_hex(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| ProtocolError::InvalidPayload("invalid utf-8".into()))
}

#[inline]
fn hex_digit(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        10..=15 => (b'a' + (n - 10)) as char,
        _ => '0',
    }
}

#[inline]
fn from_hex(b: u8) -> Result<u8, ProtocolError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(ProtocolError::InvalidPayload("invalid hex escape".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use controller_core::btn;

    #[test]
    fn input_packet_roundtrip_and_tamper_detection() {
        let state = GamepadState { buttons: btn::A | btn::X | btn::RB, left_x: -0.75, left_y: 0.5, right_x: 0.25, right_y: -1.0, left_trigger: 0.3, right_trigger: 0.9 };
        let pkt = InputPacket::from_state(42, 123_456_789, 0xABCD, state);
        let mut raw = pkt.encode();
        assert_eq!(raw.len(), INPUT_PACKET_LEN);

        let decoded = InputPacket::decode(&raw).unwrap();
        assert_eq!(decoded.seq, 42);
        assert_eq!(decoded.timestamp_us, 123_456_789);
        assert_eq!(decoded.session_tag, 0xABCD);
        assert_eq!(decoded.state, pkt.state);

        // Flip one byte -> checksum fails
        raw[17] ^= 0x01;
        assert_eq!(InputPacket::decode(&raw), Err(ProtocolError::BadChecksum));
    }

    #[test]
    fn qr_pairing_uri_roundtrip() {
        let p = QrPairingPayload {
            v: PROTOCOL_VERSION,
            host: "192.168.1.42".into(),
            port: DEFAULT_PORT,
            fp: "a".repeat(64),
            sid: "0123456789abcdef".into(),
            tok: "fedcba98765432100123456789abcdef".into(),
            pin: "482913".into(),
            name: "My Gaming PC".into(),
            exp: 1_900_000_000_000,
        };
        let uri = p.to_uri();
        assert!(uri.starts_with(QR_URI_SCHEME));
        let parsed = QrPairingPayload::parse(&uri).unwrap();
        assert_eq!(parsed, p);
    }

    #[test]
    fn watchdog_orders_packets_and_expires() {
        let mut wd = HeartbeatWatchdog::new(200);
        assert!(wd.accept_packet(10, 1000));
        assert!(!wd.accept_packet(9, 1010));
        assert!(!wd.accept_packet(10, 1020));
        assert_eq!(wd.dropped_stale(), 2);
        assert!(!wd.check_expired(1150));
        assert!(wd.check_expired(1200));
        assert!(wd.is_timed_out());
        // Recovery on fresh packet
        assert!(wd.accept_packet(11, 1210));
        assert!(!wd.is_timed_out());
    }

    #[test]
    fn control_message_frame_roundtrip() {
        let msg = ControlMessage::PairApproved {
            host_name: "Smooth PC".into(),
            session_id: "sid12345678901234".into(),
            session_tag: 0x1234,
            active_profile: "driving".into(),
            tick_hz: 60,
            watchdog_timeout_ms: 200,
        };
        let frame = msg.encode_frame().unwrap();
        let len = u32::from_le_bytes(frame[0..4].try_into().unwrap()) as usize;
        let decoded = ControlMessage::decode_json(&frame[4..4 + len]).unwrap();
        assert_eq!(decoded, msg);
    }

    #[test]
    fn latency_tracker_averages() {
        let mut t = LatencyTracker::new(4);
        t.record_rtt_us(2000);
        t.record_rtt_us(4000);
        assert!((t.average_ms().unwrap() - 3.0).abs() < 1e-4);
        assert!((t.min_ms().unwrap() - 2.0).abs() < 1e-4);
        assert!((t.max_ms().unwrap() - 4.0).abs() < 1e-4);
    }
}
