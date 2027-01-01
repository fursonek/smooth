// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Transfer buffer and socket tuning constants for AirDrop sending & receiving.

use std::time::{SystemTime, UNIX_EPOCH};

pub const TCP_SEND_BUDGET: usize = 4096 * 1024;
pub const TCP_RECV_BUDGET: usize = 4096 * 1024;
pub const HTTP_READ: usize = 256 * 1024;
pub const FILE_READ: usize = 512 * 1024;
pub const FLUSH_THRESHOLD: usize = 64 * 1024;
pub const DISK_WRITE: usize = 512 * 1024;

pub fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn casefold(name: &str) -> String {
    name.to_lowercase()
}

pub fn size(_proto: &str, key: &str) -> usize {
    match key {
        "tcpSend" => TCP_SEND_BUDGET,
        "tcpReceive" => TCP_RECV_BUDGET,
        "httpRead" => HTTP_READ,
        "fileRead" => FILE_READ,
        "diskWrite" => DISK_WRITE,
        _ => 256 * 1024,
    }
}

pub fn socket_observed(_tx: usize, _rx: usize) {}
