//! Local Wi-Fi HTTP file-transfer engine for Quick Share.
//!
//! Security model:
//! - Binds only to the selected active private LAN IPv4 interface on an ephemeral port.
//! - Uses `BCryptGenRandom` for 128-bit session tokens, 6-digit pairing codes, device tokens,
//!   and random file IDs.
//! - Exposes only files explicitly selected for the active session; never reads paths from URLs.
//! - Requires explicit user approval on the PC before an authenticated device can download.
//! - Streams files directly from disk in 64 KiB chunks (no full-file buffering in RAM).
//! - Stops cleanly when sharing ends and does not modify Windows Firewall rules.
use smooth_core::quickshare::{
    can_zip, constant_time_eq, content_disposition, crc32_update, encode_qr, format_bytes, has_traversal, is_valid_file_id, mime_for_name, mobile_page_html, parse_device_label, parse_range,
    pick_lan_interface, sanitize_filename, zip_central_header, zip_data_descriptor, zip_end_record, zip_local_header, DeviceInfo, DeviceStatus, LanCandidate, RateLimiter, SharedFile,
};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
use windows::Win32::NetworkManagement::IpHelper::{GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};

const CHUNK_BYTES: usize = 64 * 1024;
const MAX_HEADER_BYTES: usize = 8 * 1024;
const MAX_BODY_BYTES: usize = 2 * 1024;
const MAX_CONNECTIONS: usize = 16;
const IF_TYPE_IEEE80211: u32 = 71;
const IF_TYPE_LOOPBACK: u32 = 24;

#[derive(Clone, Debug)]
pub struct SessionInfo {
    pub url: String,
    pub host_label: String,
    pub adapter_name: String,
    pub wireless: bool,
    pub local_only: bool,
    pub pair_code: String,
    pub expires_at: Instant,
    pub files: Vec<SharedFile>,
    pub qr_side: usize,
    pub qr_modules: Vec<bool>,
}

#[derive(Clone, Debug)]
pub enum Event {
    DeviceRequested(DeviceInfo),
    TransferStarted { file_id: String, file_name: String, total: u64, device: String },
    Progress { file_id: String, file_name: String, transferred: u64, total: u64, speed_bps: f64 },
    Completed { file_id: String, file_name: String, bytes: u64 },
    TransferFailed { file_id: String, file_name: String, error: String },
    Expired,
}

#[derive(Clone)]
struct StoredFile {
    meta: SharedFile,
    path: PathBuf,
}

struct DeviceRecord {
    info: DeviceInfo,
    token: String,
}

struct SharedState {
    session_token: String,
    pair_code: String,
    expires_at: Instant,
    files: Vec<StoredFile>,
    file_map: HashMap<String, usize>,
    has_zip: bool,
    devices: HashMap<String, DeviceRecord>,
    limiter: RateLimiter,
    shutdown: AtomicBool,
    cancel_transfers: AtomicBool,
    active_conns: AtomicUsize,
}

impl SharedState {
    fn is_expired(&self) -> bool {
        Instant::now() >= self.expires_at
    }

    fn secs_left(&self) -> u64 {
        self.expires_at.saturating_duration_since(Instant::now()).as_secs()
    }

    fn find_device_by_token(&self, token: &str) -> Option<DeviceInfo> {
        if token.is_empty() {
            return None;
        }
        self.devices.values().find(|d| constant_time_eq(d.token.as_bytes(), token.as_bytes())).map(|d| d.info.clone())
    }
}

pub struct ServerHandle {
    pub info: SessionInfo,
    state: Arc<Mutex<SharedState>>,
    shutdown: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

impl ServerHandle {
    /// Starts a new Quick Share session bound to the best active private LAN IPv4 interface.
    pub fn start(paths: &[PathBuf], ttl: Duration, post: Arc<dyn Fn(Event) + Send + Sync>) -> Result<Self, String> {
        let candidates = lan_interfaces();
        let chosen = pick_lan_interface(&candidates);
        let (bind_ip, adapter_name, wireless, local_only) = match chosen {
            Some(c) => (c.ip, c.name, c.wireless, false),
            None => (Ipv4Addr::LOCALHOST, "Loopback".into(), false, true),
        };
        Self::start_on(bind_ip, adapter_name, wireless, local_only, paths, ttl, post)
    }

    /// Starts a Quick Share server bound to a specific IPv4 address (used by `start` and tests).
    pub fn start_on(bind_ip: Ipv4Addr, adapter_name: String, wireless: bool, local_only: bool, paths: &[PathBuf], ttl: Duration, post: Arc<dyn Fn(Event) + Send + Sync>) -> Result<Self, String> {
        if paths.is_empty() {
            return Err("No files selected".into());
        }
        let mut files = Vec::with_capacity(paths.len());
        let mut file_map = HashMap::with_capacity(paths.len());
        let mut used_names: HashMap<String, usize> = HashMap::new();
        for p in paths {
            let meta = std::fs::metadata(p).map_err(|e| format!("Cannot read file: {e}"))?;
            if !meta.is_file() {
                continue;
            }
            let raw_name = p.file_name().and_then(|n| n.to_str()).unwrap_or("file");
            let mut safe = sanitize_filename(raw_name);
            let count = used_names.entry(safe.clone()).or_insert(0);
            if *count > 0 {
                safe = match safe.rsplit_once('.') {
                    Some((stem, ext)) => format!("{stem} ({}).{ext}", *count + 1),
                    None => format!("{safe} ({})", *count + 1),
                };
            }
            *count += 1;
            let id = random_hex(8)?;
            let sf = SharedFile { id: id.clone(), mime: mime_for_name(&safe).to_string(), name: safe, size: meta.len() };
            file_map.insert(id, files.len());
            files.push(StoredFile { meta: sf, path: p.clone() });
        }
        if files.is_empty() {
            return Err("No readable files selected".into());
        }

        let listener = TcpListener::bind((bind_ip, 0)).map_err(|e| format!("Could not start local server: {e}"))?;
        let port = listener.local_addr().map_err(|e| format!("Could not read local port: {e}"))?.port();
        listener.set_nonblocking(true).map_err(|e| format!("Could not configure local server: {e}"))?;

        let session_token = random_hex(16)?;
        let pair_code = random_pin()?;
        let expires_at = Instant::now() + ttl;
        let public_files: Vec<SharedFile> = files.iter().map(|f| f.meta.clone()).collect();
        let has_zip = can_zip(&public_files);
        let url = format!("http://{bind_ip}:{port}/#t={session_token}&c={pair_code}");
        let (qr_side, qr_modules) = encode_qr(&url).ok_or_else(|| "Could not generate QR code".to_string())?;

        let info = SessionInfo { url, host_label: format!("{bind_ip}:{port}"), adapter_name, wireless, local_only, pair_code: pair_code.clone(), expires_at, files: public_files, qr_side, qr_modules };

        let shutdown = Arc::new(AtomicBool::new(false));
        let cancel = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(SharedState {
            session_token,
            pair_code,
            expires_at,
            files,
            file_map,
            has_zip,
            devices: HashMap::new(),
            limiter: RateLimiter::new(5, Duration::from_secs(60)),
            shutdown: AtomicBool::new(false),
            cancel_transfers: AtomicBool::new(false),
            active_conns: AtomicUsize::new(0),
        }));

        let st_clone = state.clone();
        let sh_clone = shutdown.clone();
        let cx_clone = cancel.clone();
        let accept_thread = std::thread::Builder::new()
            .name("quick-share".into())
            .spawn(move || accept_loop(listener, st_clone, sh_clone, cx_clone, post))
            .map_err(|e| format!("Could not start Quick Share thread: {e}"))?;

        Ok(ServerHandle { info, state, shutdown, cancel, accept_thread: Some(accept_thread) })
    }

    /// Explicitly approve a pending device so it may download session files.
    pub fn approve_device(&self, id: &str) {
        if let Ok(mut s) = self.state.lock() {
            if let Some(d) = s.devices.get_mut(id) {
                d.info.status = DeviceStatus::Approved;
            }
        }
    }

    /// Explicitly deny a device and revoke its download access.
    pub fn deny_device(&self, id: &str) {
        if let Ok(mut s) = self.state.lock() {
            if let Some(d) = s.devices.get_mut(id) {
                d.info.status = DeviceStatus::Denied;
            }
        }
    }

    /// Cancels all in-flight transfers without closing the session.
    pub fn cancel_transfers(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Ok(s) = self.state.lock() {
            s.cancel_transfers.store(true, Ordering::SeqCst);
        }
    }

    /// Shuts down the HTTP listener and aborts active transfers cleanly.
    pub fn stop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        self.cancel.store(true, Ordering::SeqCst);
        if let Ok(s) = self.state.lock() {
            s.shutdown.store(true, Ordering::SeqCst);
            s.cancel_transfers.store(true, Ordering::SeqCst);
        }
        if let Some(t) = self.accept_thread.take() {
            let _ = t.join();
        }
    }

    #[cfg(test)]
    pub fn host_addr(&self) -> SocketAddr {
        self.info.host_label.parse().unwrap()
    }

    #[cfg(test)]
    pub fn session_token(&self) -> String {
        self.state.lock().unwrap().session_token.clone()
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

fn accept_loop(listener: TcpListener, state: Arc<Mutex<SharedState>>, shutdown: Arc<AtomicBool>, cancel: Arc<AtomicBool>, post: Arc<dyn Fn(Event) + Send + Sync>) {
    while !shutdown.load(Ordering::SeqCst) {
        let expired = state.lock().map(|s| s.is_expired()).unwrap_or(true);
        if expired {
            post(Event::Expired);
            shutdown.store(true, Ordering::SeqCst);
            cancel.store(true, Ordering::SeqCst);
            break;
        }
        match listener.accept() {
            Ok((stream, peer)) => {
                let active = state.lock().map(|s| s.active_conns.load(Ordering::Relaxed)).unwrap_or(MAX_CONNECTIONS);
                if active >= MAX_CONNECTIONS {
                    let mut st = stream;
                    let _ = write_json(&mut st, 503, "Service Unavailable", r#"{"error":"Busy"}"#);
                    continue;
                }
                if let Ok(s) = state.lock() {
                    s.active_conns.fetch_add(1, Ordering::Relaxed);
                }
                let st_c = state.clone();
                let sh_c = shutdown.clone();
                let cx_c = cancel.clone();
                let post_c = post.clone();
                let _ = std::thread::Builder::new().name("qs-conn".into()).spawn(move || {
                    handle_conn(stream, peer, st_c.clone(), sh_c, cx_c, post_c);
                    if let Ok(s) = st_c.lock() {
                        s.active_conns.fetch_sub(1, Ordering::Relaxed);
                    }
                });
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(60));
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(80));
            }
        }
    }
}

struct Request {
    method: String,
    raw_path: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut req_line = String::new();
    let mut total_header = 0usize;
    if reader.read_line(&mut req_line).ok()? == 0 {
        return None;
    }
    total_header += req_line.len();
    if total_header > MAX_HEADER_BYTES {
        return None;
    }
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();
    let target = parts.next()?;
    let (raw_path, raw_query) = target.split_once('?').unwrap_or((target, ""));

    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).ok()?;
        if n == 0 {
            break;
        }
        total_header += n;
        if total_header > MAX_HEADER_BYTES {
            return None;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if content_len > MAX_BODY_BYTES {
        return None;
    }
    let mut body = vec![0u8; content_len];
    if content_len > 0 {
        reader.read_exact(&mut body).ok()?;
    }

    let mut query = HashMap::new();
    for pair in raw_query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        query.insert(decode_query(k), decode_query(v));
    }

    Some(Request { method, raw_path: raw_path.to_string(), path: raw_path.to_string(), query, headers, body })
}

fn decode_query(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(v) = u8::from_str_radix(hex, 16) {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                }
                out.push(b'%');
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn handle_conn(mut stream: TcpStream, peer: SocketAddr, state: Arc<Mutex<SharedState>>, shutdown: Arc<AtomicBool>, cancel: Arc<AtomicBool>, post: Arc<dyn Fn(Event) + Send + Sync>) {
    // Winsock accepted sockets inherit non-blocking mode from the listener.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_nodelay(true);
    let Some(req) = read_request(&mut stream) else { return };

    if has_traversal(&req.raw_path) {
        let _ = write_json(&mut stream, 400, "Bad Request", r#"{"error":"Invalid path"}"#);
        return;
    }

    let expired = state.lock().map(|s| s.is_expired()).unwrap_or(true);
    if expired || shutdown.load(Ordering::SeqCst) {
        let _ = write_json(&mut stream, 410, "Gone", r#"{"error":"Session expired"}"#);
        return;
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            let body = mobile_page_html().as_bytes();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; img-src 'self' blob:; base-uri 'none'; frame-ancestors 'none'\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body));
        }
        ("POST", "/api/pair") => handle_pair(&mut stream, peer, &req, &state, &post),
        ("GET", "/api/status") => handle_status(&mut stream, &req, &state),
        ("GET", "/download-all.zip") | ("HEAD", "/download-all.zip") => {
            // Reset per-transfer cancel bit when a new approved download begins.
            cancel.store(false, Ordering::SeqCst);
            handle_zip(&mut stream, &req, &state, &shutdown, &cancel, &post);
        }
        ("GET", p) | ("HEAD", p) if p.starts_with("/download/") => {
            let id = &p["/download/".len()..];
            if !is_valid_file_id(id) {
                let _ = write_json(&mut stream, 400, "Bad Request", r#"{"error":"Invalid file ID"}"#);
                return;
            }
            cancel.store(false, Ordering::SeqCst);
            handle_download(&mut stream, id, &req, &state, &shutdown, &cancel, &post);
        }
        _ => {
            let _ = write_json(&mut stream, 404, "Not Found", r#"{"error":"Not found"}"#);
        }
    }
}

fn handle_pair(stream: &mut TcpStream, peer: SocketAddr, req: &Request, state: &Arc<Mutex<SharedState>>, post: &Arc<dyn Fn(Event) + Send + Sync>) {
    let ip = peer.ip().to_string();
    let now = Instant::now();
    let parsed: serde_json::Value = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(_) => {
            let _ = write_json(stream, 400, "Bad Request", r#"{"error":"Invalid request"}"#);
            return;
        }
    };
    let token = parsed.get("token").and_then(|v| v.as_str()).unwrap_or("");
    let code = parsed.get("code").and_then(|v| v.as_str()).unwrap_or("");
    let ua = req.headers.get("user-agent").map(String::as_str).unwrap_or("");
    let label = parse_device_label(ua);

    let result = {
        let Ok(mut s) = state.lock() else {
            let _ = write_json(stream, 500, "Internal Server Error", r#"{"error":"Server error"}"#);
            return;
        };
        if s.limiter.is_blocked(&ip, now) {
            Err((429, "Too Many Requests", r#"{"error":"Too many failed attempts. Wait a minute and try again."}"#))
        } else if !constant_time_eq(token.as_bytes(), s.session_token.as_bytes()) || !constant_time_eq(code.as_bytes(), s.pair_code.as_bytes()) {
            s.limiter.record_failure(&ip, now);
            Err((403, "Forbidden", r#"{"error":"Invalid pairing credentials"}"#))
        } else {
            s.limiter.clear(&ip);
            let id = match random_hex(6) {
                Ok(x) => x,
                Err(_) => {
                    let _ = write_json(stream, 500, "Internal Server Error", r#"{"error":"RNG error"}"#);
                    return;
                }
            };
            let dt = match random_hex(16) {
                Ok(x) => x,
                Err(_) => {
                    let _ = write_json(stream, 500, "Internal Server Error", r#"{"error":"RNG error"}"#);
                    return;
                }
            };
            let info = DeviceInfo { id: id.clone(), label, ip, status: DeviceStatus::Pending };
            s.devices.insert(id, DeviceRecord { info: info.clone(), token: dt.clone() });
            Ok((info, dt, s.secs_left()))
        }
    };

    match result {
        Ok((info, dt, expires_in)) => {
            post(Event::DeviceRequested(info));
            let body = serde_json::json!({ "device_token": dt, "expires_in": expires_in, "status": "pending" }).to_string();
            let _ = write_json(stream, 200, "OK", &body);
        }
        Err((status, reason, body)) => {
            let _ = write_json(stream, status, reason, body);
        }
    }
}

fn device_token_from_req(req: &Request) -> Option<&str> {
    if let Some(auth) = req.headers.get("authorization") {
        if let Some(t) = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer ")) {
            return Some(t.trim());
        }
    }
    req.query.get("dt").map(String::as_str)
}

fn handle_status(stream: &mut TcpStream, req: &Request, state: &Arc<Mutex<SharedState>>) {
    let Some(dt) = device_token_from_req(req) else {
        let _ = write_json(stream, 401, "Unauthorized", r#"{"error":"Missing device token"}"#);
        return;
    };
    let Ok(s) = state.lock() else { return };
    let Some(dev) = s.find_device_by_token(dt) else {
        let _ = write_json(stream, 401, "Unauthorized", r#"{"error":"Unknown device"}"#);
        return;
    };
    let status = match dev.status {
        DeviceStatus::Pending => "pending",
        DeviceStatus::Approved => "approved",
        DeviceStatus::Denied => "denied",
    };
    let files = if dev.status == DeviceStatus::Approved {
        serde_json::Value::Array(s.files.iter().map(|f| serde_json::json!({ "id": f.meta.id, "name": f.meta.name, "size": f.meta.size, "mime": f.meta.mime })).collect())
    } else {
        serde_json::Value::Array(vec![])
    };
    let body = serde_json::json!({ "status": status, "expires_in": s.secs_left(), "has_zip": s.has_zip, "files": files }).to_string();
    let _ = write_json(stream, 200, "OK", &body);
}

fn handle_download(stream: &mut TcpStream, id: &str, req: &Request, state: &Arc<Mutex<SharedState>>, shutdown: &Arc<AtomicBool>, cancel: &Arc<AtomicBool>, post: &Arc<dyn Fn(Event) + Send + Sync>) {
    let Some(dt) = device_token_from_req(req) else {
        let _ = write_json(stream, 401, "Unauthorized", r#"{"error":"Missing device token"}"#);
        return;
    };
    let (dev, stored) = {
        let Ok(s) = state.lock() else { return };
        let Some(dev) = s.find_device_by_token(dt) else {
            let _ = write_json(stream, 401, "Unauthorized", r#"{"error":"Unknown device"}"#);
            return;
        };
        if dev.status != DeviceStatus::Approved {
            let _ = write_json(stream, 403, "Forbidden", r#"{"error":"Device not approved"}"#);
            return;
        }
        let Some(&idx) = s.file_map.get(id) else {
            let _ = write_json(stream, 404, "Not Found", r#"{"error":"File not found"}"#);
            return;
        };
        (dev, s.files[idx].clone())
    };

    let mut file = match File::open(&stored.path) {
        Ok(f) => f,
        Err(_) => {
            let _ = write_json(stream, 404, "Not Found", r#"{"error":"File is no longer available"}"#);
            post(Event::TransferFailed { file_id: stored.meta.id, file_name: stored.meta.name, error: "File is no longer available".into() });
            return;
        }
    };
    let total = file.metadata().map(|m| m.len()).unwrap_or(stored.meta.size);
    let range = match req.headers.get("range") {
        Some(hdr) => match parse_range(hdr, total) {
            Some(r) => Some(r),
            None => {
                let head = format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nConnection: close\r\n\r\n");
                let _ = stream.write_all(head.as_bytes());
                return;
            }
        },
        None => None,
    };

    let (start, end, status_line) = match range {
        Some((s, e)) => (s, e, "HTTP/1.1 206 Partial Content"),
        None => (0, total.saturating_sub(1), "HTTP/1.1 200 OK"),
    };
    let content_len = if total == 0 { 0 } else { end - start + 1 };
    let disp = content_disposition(&stored.meta.name);
    let mut head = format!(
        "{status_line}\r\nContent-Type: {}\r\nContent-Length: {content_len}\r\nContent-Disposition: {disp}\r\nAccept-Ranges: bytes\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nConnection: close\r\n",
        stored.meta.mime
    );
    if range.is_some() {
        head.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
    }
    head.push_str("\r\n");
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    if req.method == "HEAD" {
        return;
    }
    if start > 0 && file.seek(SeekFrom::Start(start)).is_err() {
        return;
    }

    post(Event::TransferStarted { file_id: stored.meta.id.clone(), file_name: stored.meta.name.clone(), total: content_len, device: dev.label });

    let mut buf = vec![0u8; CHUNK_BYTES];
    let mut sent = 0u64;
    let t0 = Instant::now();
    let mut last_post = t0;
    while sent < content_len {
        if shutdown.load(Ordering::SeqCst) || cancel.load(Ordering::SeqCst) {
            post(Event::TransferFailed { file_id: stored.meta.id, file_name: stored.meta.name, error: "Transfer cancelled".into() });
            return;
        }
        let want = (content_len - sent).min(buf.len() as u64) as usize;
        let n = match file.read(&mut buf[..want]) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                post(Event::TransferFailed { file_id: stored.meta.id, file_name: stored.meta.name, error: format!("Read failed: {e}") });
                return;
            }
        };
        if stream.write_all(&buf[..n]).is_err() {
            post(Event::TransferFailed { file_id: stored.meta.id, file_name: stored.meta.name, error: "Connection interrupted".into() });
            return;
        }
        sent += n as u64;
        if last_post.elapsed() >= Duration::from_millis(100) || sent == content_len {
            last_post = Instant::now();
            let elapsed = t0.elapsed().as_secs_f64().max(0.001);
            post(Event::Progress { file_id: stored.meta.id.clone(), file_name: stored.meta.name.clone(), transferred: sent, total: content_len, speed_bps: sent as f64 / elapsed });
        }
    }
    let _ = stream.flush();
    post(Event::Completed { file_id: stored.meta.id, file_name: stored.meta.name, bytes: sent });
}

fn handle_zip(stream: &mut TcpStream, req: &Request, state: &Arc<Mutex<SharedState>>, shutdown: &Arc<AtomicBool>, cancel: &Arc<AtomicBool>, post: &Arc<dyn Fn(Event) + Send + Sync>) {
    let Some(dt) = device_token_from_req(req) else {
        let _ = write_json(stream, 401, "Unauthorized", r#"{"error":"Missing device token"}"#);
        return;
    };
    let (dev, files, has_zip) = {
        let Ok(s) = state.lock() else { return };
        let Some(dev) = s.find_device_by_token(dt) else {
            let _ = write_json(stream, 401, "Unauthorized", r#"{"error":"Unknown device"}"#);
            return;
        };
        if dev.status != DeviceStatus::Approved {
            let _ = write_json(stream, 403, "Forbidden", r#"{"error":"Device not approved"}"#);
            return;
        }
        (dev, s.files.clone(), s.has_zip)
    };
    if !has_zip {
        let _ = write_json(stream, 400, "Bad Request", r#"{"error":"ZIP unavailable for this selection"}"#);
        return;
    }

    let head = "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Disposition: attachment; filename=\"smooth-quick-share.zip\"\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
    if stream.write_all(head.as_bytes()).is_err() || req.method == "HEAD" {
        return;
    }

    let total_all: u64 = files.iter().map(|f| f.meta.size).sum();
    let label = format!("{} files ({})", files.len(), format_bytes(total_all));
    post(Event::TransferStarted { file_id: "zip".into(), file_name: label.clone(), total: total_all, device: dev.label });

    let mut buf = vec![0u8; CHUNK_BYTES];
    let mut offset: u64 = 0;
    let mut sent_files: u64 = 0;
    let mut central = Vec::new();
    let mut count = 0u16;
    let t0 = Instant::now();
    let mut last_post = t0;

    for stored in &files {
        let mut f = match File::open(&stored.path) {
            Ok(f) => f,
            Err(_) => {
                post(Event::TransferFailed { file_id: "zip".into(), file_name: stored.meta.name.clone(), error: "File is no longer available".into() });
                return;
            }
        };
        let local_offset = offset as u32;
        let lh = zip_local_header(&stored.meta.name);
        if stream.write_all(&lh).is_err() {
            post(Event::TransferFailed { file_id: "zip".into(), file_name: label, error: "Connection interrupted".into() });
            return;
        }
        offset += lh.len() as u64;
        let mut crc = 0u32;
        let mut file_bytes = 0u64;
        loop {
            if shutdown.load(Ordering::SeqCst) || cancel.load(Ordering::SeqCst) {
                post(Event::TransferFailed { file_id: "zip".into(), file_name: label, error: "Transfer cancelled".into() });
                return;
            }
            let n = match f.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) => {
                    post(Event::TransferFailed { file_id: "zip".into(), file_name: label, error: format!("Read failed: {e}") });
                    return;
                }
            };
            crc = crc32_update(crc, &buf[..n]);
            if stream.write_all(&buf[..n]).is_err() {
                post(Event::TransferFailed { file_id: "zip".into(), file_name: label, error: "Connection interrupted".into() });
                return;
            }
            file_bytes += n as u64;
            sent_files += n as u64;
            offset += n as u64;
            if last_post.elapsed() >= Duration::from_millis(100) {
                last_post = Instant::now();
                let elapsed = t0.elapsed().as_secs_f64().max(0.001);
                post(Event::Progress { file_id: "zip".into(), file_name: label.clone(), transferred: sent_files, total: total_all, speed_bps: sent_files as f64 / elapsed });
            }
        }
        let dd = zip_data_descriptor(crc, file_bytes as u32);
        if stream.write_all(&dd).is_err() {
            post(Event::TransferFailed { file_id: "zip".into(), file_name: label, error: "Connection interrupted".into() });
            return;
        }
        offset += dd.len() as u64;
        central.extend_from_slice(&zip_central_header(&stored.meta.name, crc, file_bytes as u32, local_offset));
        count = count.saturating_add(1);
    }
    let cd_offset = offset as u32;
    let cd_size = central.len() as u32;
    let eocd = zip_end_record(count, cd_size, cd_offset);
    if stream.write_all(&central).and_then(|_| stream.write_all(&eocd)).is_err() {
        post(Event::TransferFailed { file_id: "zip".into(), file_name: label, error: "Connection interrupted".into() });
        return;
    }
    let _ = stream.flush();
    post(Event::Completed { file_id: "zip".into(), file_name: label, bytes: sent_files });
}

fn write_json(stream: &mut TcpStream, code: u16, reason: &str, body: &str) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())
}

/// Cryptographically secure random lowercase hex string using Windows `BCryptGenRandom`.
pub fn random_hex(num_bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; num_bytes];
    let st = unsafe { BCryptGenRandom(None, &mut buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if st.is_err() {
        return Err("Windows random generator failed".into());
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(num_bytes * 2);
    for b in buf {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xf) as usize] as char);
    }
    Ok(out)
}

/// Generates a uniform 6-digit numeric pairing PIN using rejection sampling.
fn random_pin() -> Result<String, String> {
    let limit = (u32::MAX / 1_000_000) * 1_000_000;
    loop {
        let mut buf = [0u8; 4];
        let st = unsafe { BCryptGenRandom(None, &mut buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if st.is_err() {
            return Err("Windows random generator failed".into());
        }
        let n = u32::from_le_bytes(buf);
        if n < limit {
            return Ok(format!("{:06}", n % 1_000_000));
        }
    }
}

/// Enumerates active IPv4 local network adapters via `GetAdaptersAddresses`.
/// Works offline on a local Wi-Fi router without requiring internet connectivity.
pub fn lan_interfaces() -> Vec<LanCandidate> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    let mut buf = vec![0u8; size as usize];
    loop {
        let rc = unsafe { GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size) };
        if rc == 0 {
            break;
        }
        if rc == ERROR_BUFFER_OVERFLOW.0 && size <= 512 * 1024 {
            buf.resize(size as usize, 0);
            continue;
        }
        return vec![];
    }

    let mut out = Vec::new();
    let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !cur.is_null() {
        unsafe {
            let a = &*cur;
            if a.OperStatus == IfOperStatusUp && a.IfType != IF_TYPE_LOOPBACK {
                let name = if a.FriendlyName.0.is_null() { String::new() } else { a.FriendlyName.to_string().unwrap_or_default() };
                let wireless = a.IfType == IF_TYPE_IEEE80211;
                let mut uni = a.FirstUnicastAddress;
                while !uni.is_null() {
                    let u = &*uni;
                    let sa = u.Address.lpSockaddr;
                    if !sa.is_null() && (*sa).sa_family == AF_INET {
                        let sin = &*(sa as *const SOCKADDR_IN);
                        let raw = u32::from_be(sin.sin_addr.S_un.S_addr);
                        let ip = Ipv4Addr::from(raw);
                        out.push(LanCandidate { ip, name: name.clone(), wireless, virtual_if: false });
                    }
                    uni = u.Next;
                }
            }
            cur = a.Next;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal SHA-256 (FIPS 180-4) used strictly in tests for end-to-end integrity verification.
    fn sha256(data: &[u8]) -> [u8; 32] {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7,
            0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
            0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
            0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
            0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
        ];
        let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
        let mut msg = data.to_vec();
        let bit_len = (data.len() as u64) * 8;
        msg.push(0x80);
        while (msg.len() % 64) != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&bit_len.to_be_bytes());
        for chunk in msg.as_chunks::<64>().0 {
            let mut w = [0u32; 64];
            for i in 0..16 {
                w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
            }
            let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ ((!e) & g);
                let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let temp2 = s0.wrapping_add(maj);
                hh = g;
                g = f;
                f = e;
                e = d.wrapping_add(temp1);
                d = c;
                c = b;
                b = a;
                a = temp1.wrapping_add(temp2);
            }
            h[0] = h[0].wrapping_add(a);
            h[1] = h[1].wrapping_add(b);
            h[2] = h[2].wrapping_add(c);
            h[3] = h[3].wrapping_add(d);
            h[4] = h[4].wrapping_add(e);
            h[5] = h[5].wrapping_add(f);
            h[6] = h[6].wrapping_add(g);
            h[7] = h[7].wrapping_add(hh);
        }
        let mut out = [0u8; 32];
        for (i, v) in h.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
        }
        out
    }

    fn http_req(addr: SocketAddr, raw: &str) -> (u16, String, Vec<u8>) {
        let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(raw.as_bytes()).unwrap();
        let mut all = Vec::new();
        s.read_to_end(&mut all).unwrap();
        let split = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&all[..split]).into_owned();
        let status: u16 = head.lines().next().unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, head, all[split + 4..].to_vec())
    }

    fn pair(addr: SocketAddr, token: &str, code: &str) -> (u16, serde_json::Value) {
        let body = serde_json::json!({ "token": token, "code": code }).to_string();
        let req = format!(
            "POST /api/pair HTTP/1.1\r\nHost: {addr}\r\nUser-Agent: Mozilla/5.0 (Linux; Android 15) Chrome/131.0\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let (st, _, raw) = http_req(addr, &req);
        (st, serde_json::from_slice(&raw).unwrap())
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("smooth-qs-{tag}-{}-{}", std::process::id(), random_hex(4).unwrap()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn full_transfer_flow_integrity_security_zip_and_shutdown() {
        let dir = temp_dir("flow");
        let p_txt = dir.join("note.txt");
        let p_bin = dir.join("large.bin");
        let p_html = dir.join("unsafe.html");
        let txt_bytes = b"Hello from Smooth Quick Share! \xC5\x81\xC3\xB3d\xC5\xBA";
        let mut bin_bytes = vec![0u8; 3 * 1024 * 1024 + 137];
        for (i, b) in bin_bytes.iter_mut().enumerate() {
            *b = ((i * 31 + 17) & 0xff) as u8;
        }
        let html_bytes = b"<script>alert(1)</script>";
        std::fs::write(&p_txt, txt_bytes).unwrap();
        std::fs::write(&p_bin, &bin_bytes).unwrap();
        std::fs::write(&p_html, html_bytes).unwrap();

        let events = Arc::new(Mutex::new(Vec::<Event>::new()));
        let ev_c = events.clone();
        let mut srv =
            ServerHandle::start_on(Ipv4Addr::LOCALHOST, "Loopback".into(), false, true, &[p_txt, p_bin, p_html], Duration::from_secs(60), Arc::new(move |e| ev_c.lock().unwrap().push(e))).unwrap();
        let addr = srv.host_addr();
        let tok = srv.session_token();
        let code = srv.info.pair_code.clone();

        // Mobile page loads without credentials and includes security headers.
        let (st, head, page) = http_req(addr, &format!("GET / HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 200);
        assert!(head.to_ascii_lowercase().contains("x-content-type-options: nosniff"));
        assert!(String::from_utf8_lossy(&page).contains("Quick Share"));

        // Traversal and invalid file IDs are blocked.
        let (st, _, _) = http_req(addr, &format!("GET /download/../../secret HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 400);
        let (st, _, _) = http_req(addr, &format!("GET /download/%2e%2e/secret HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 400);

        // Unauthorized download fails before pairing.
        let fid_txt = srv.info.files[0].id.clone();
        let fid_bin = srv.info.files[1].id.clone();
        let fid_html = srv.info.files[2].id.clone();
        let (st, _, _) = http_req(addr, &format!("GET /download/{fid_txt} HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 401);

        // Pairing works and starts in Pending state (downloads denied until PC approves).
        let (st, res) = pair(addr, &tok, &code);
        assert_eq!(st, 200);
        let dt = res["device_token"].as_str().unwrap().to_string();
        let (st, _, _) = http_req(addr, &format!("GET /download/{fid_txt}?dt={dt} HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 403);
        let dev_id = events.lock().unwrap().iter().find_map(|e| if let Event::DeviceRequested(d) = e { Some(d.id.clone()) } else { None }).unwrap();

        // Approve device -> status lists files and SHA-256 matches for small, large, and HTML files.
        srv.approve_device(&dev_id);
        let (st, _, raw) = http_req(addr, &format!("GET /api/status?dt={dt} HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 200);
        let status: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(status["status"], "approved");
        assert_eq!(status["files"].as_array().unwrap().len(), 3);

        // Invalid well-formed file ID returns 404.
        let (st, _, _) = http_req(addr, &format!("GET /download/0000000000000000?dt={dt} HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 404);

        // Small file integrity.
        let (st, _, got_txt) = http_req(addr, &format!("GET /download/{fid_txt}?dt={dt} HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 200);
        assert_eq!(sha256(&got_txt), sha256(txt_bytes));

        // Large 3 MiB+ streaming file integrity.
        let (st, _, got_bin) = http_req(addr, &format!("GET /download/{fid_bin}?dt={dt} HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 200);
        assert_eq!(got_bin.len(), bin_bytes.len());
        assert_eq!(sha256(&got_bin), sha256(&bin_bytes));

        // HTML is forced to attachment + octet-stream (never inline executable).
        let (st, head, got_html) = http_req(addr, &format!("GET /download/{fid_html}?dt={dt} HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 200);
        assert!(head.contains("application/octet-stream"));
        assert!(head.contains("attachment;"));
        assert_eq!(got_html, html_bytes);

        // Range request (206) and invalid range (416).
        let (st, head, partial) = http_req(addr, &format!("GET /download/{fid_txt}?dt={dt} HTTP/1.1\r\nHost: {addr}\r\nRange: bytes=0-4\r\n\r\n"));
        assert_eq!(st, 206);
        assert!(head.contains("Content-Range: bytes 0-4/"));
        assert_eq!(&partial, b"Hello");
        let (st, _, _) = http_req(addr, &format!("GET /download/{fid_txt}?dt={dt} HTTP/1.1\r\nHost: {addr}\r\nRange: bytes=9999-\r\n\r\n"));
        assert_eq!(st, 416);

        // Streaming ZIP contains all 3 files with valid signatures.
        let (st, head, zip) = http_req(addr, &format!("GET /download-all.zip?dt={dt} HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 200);
        assert!(head.contains("application/zip"));
        assert_eq!(&zip[0..4], &0x0403_4b50u32.to_le_bytes());
        assert_eq!(&zip[zip.len() - 22..zip.len() - 18], &0x0605_4b50u32.to_le_bytes());
        assert!(zip.windows(8).any(|w| w == b"note.txt"));
        assert!(zip.windows(9).any(|w| w == b"large.bin"));

        // Deny revokes access immediately.
        srv.deny_device(&dev_id);
        let (st, _, _) = http_req(addr, &format!("GET /download/{fid_txt}?dt={dt} HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
        assert_eq!(st, 403);

        // Clean shutdown closes the listening socket.
        srv.stop();
        assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rate_limits_bad_pairing_and_expires_session() {
        let dir = temp_dir("sec");
        let p = dir.join("a.txt");
        std::fs::write(&p, b"data").unwrap();
        let mut srv = ServerHandle::start_on(Ipv4Addr::LOCALHOST, "Loopback".into(), false, true, std::slice::from_ref(&p), Duration::from_secs(60), Arc::new(|_| {})).unwrap();
        let addr = srv.host_addr();
        let tok = srv.session_token();
        for _ in 0..5 {
            assert_eq!(pair(addr, &tok, "000000").0, 403);
        }
        assert_eq!(pair(addr, &tok, &srv.info.pair_code).0, 429);
        srv.stop();

        // Short TTL expires cleanly.
        let mut exp = ServerHandle::start_on(Ipv4Addr::LOCALHOST, "Loopback".into(), false, true, &[p], Duration::from_millis(120), Arc::new(|_| {})).unwrap();
        let addr2 = exp.host_addr();
        std::thread::sleep(Duration::from_millis(220));
        // Accept thread exits on expiry; either 410 or connection refused proves session ended.
        let closed_or_gone = match TcpStream::connect_timeout(&addr2, Duration::from_millis(200)) {
            Err(_) => true,
            Ok(_) => http_req(addr2, &format!("GET / HTTP/1.1\r\nHost: {addr2}\r\n\r\n")).0 == 410,
        };
        assert!(closed_or_gone);
        exp.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn enumerates_windows_lan_interfaces_and_generates_tokens() {
        let _ = lan_interfaces();
        let a = random_hex(16).unwrap();
        let b = random_hex(16).unwrap();
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
        let pin = random_pin().unwrap();
        assert_eq!(pin.len(), 6);
        assert!(pin.bytes().all(|c| c.is_ascii_digit()));
    }
}
