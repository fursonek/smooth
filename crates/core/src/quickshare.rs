//! Pure logic for Quick Share (PC-to-phone local Wi-Fi file transfer):
//! session states, filename safety, traversal guards, rate limiting, MIME types,
//! HTTP Range parsing, QR matrix encoding, streaming STORE-ZIP helpers, LAN selection,
//! and the responsive mobile receiving page.
use qrcode::{Color as QrColor, EcLevel, QrCode};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

/// Upper bound (3.8 GiB) for single-pass 32-bit uncompressed ZIP streaming.
pub const MAX_ZIP_BYTES: u64 = 3_800 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuickSharePhase {
    #[default]
    Idle,
    Ready,
    Connected,
    Completed,
    Expired,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceStatus {
    Pending,
    Approved,
    Denied,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: String,
    pub label: String,
    pub ip: String,
    pub status: DeviceStatus,
}

/// Public file metadata exposed to the mobile browser. Never includes local disk paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedFile {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub mime: String,
}

/// Active LAN candidate for picking the best local interface to bind to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanCandidate {
    pub ip: Ipv4Addr,
    pub name: String,
    pub wireless: bool,
    pub virtual_if: bool,
}

/// Returns `true` for RFC 1918 private LAN IPv4 addresses (excludes loopback and link-local).
pub fn is_private_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    matches!(o, [10, ..] | [192, 168, ..]) || (o[0] == 172 && (16..=31).contains(&o[1]))
}

/// Heuristic for virtual/tunnel adapters that should rank below physical Wi-Fi/Ethernet.
pub fn is_virtual_adapter_name(name: &str) -> bool {
    let s = name.to_ascii_lowercase();
    ["vethernet", "hyper-v", "wsl", "docker", "vmware", "virtualbox", "vbox", "loopback", "tap-", "tun", "tailscale", "zerotier", "wireguard", "hamachi", "radmin", "bluetooth"]
        .iter()
        .any(|k| s.contains(k))
}

/// Chooses the best active local IPv4 interface: non-virtual private Wi-Fi first,
/// then non-virtual private Ethernet, then any private IPv4 as a last resort.
pub fn pick_lan_interface(candidates: &[LanCandidate]) -> Option<LanCandidate> {
    candidates
        .iter()
        .filter(|c| is_private_ipv4(c.ip))
        .min_by_key(|c| {
            let virt = c.virtual_if || is_virtual_adapter_name(&c.name);
            let subnet_rank = match c.ip.octets() {
                [192, 168, ..] => 0,
                [10, ..] => 1,
                _ => 2,
            };
            (virt, !c.wireless, subnet_rank, c.name.to_ascii_lowercase())
        })
        .cloned()
}

/// Constant-time byte comparison for tokens and pairing codes.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Checks that a requested file ID is strictly lowercase alphanumeric/hex (`8..=64` chars).
pub fn is_valid_file_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Detects directory traversal attempts or control bytes in a raw URL path (before or after encoding).
pub fn has_traversal(raw_path: &str) -> bool {
    let lower = raw_path.to_ascii_lowercase();
    raw_path.contains('\0')
        || raw_path.contains('\\')
        || raw_path.contains("..")
        || lower.contains("%2e")
        || lower.contains("%5c")
        || lower.contains("%00")
        || lower.contains("%2f..")
        || lower.contains("..%2f")
        || raw_path.bytes().any(|b| b < 0x20 || b == 0x7f)
}

/// Produces a safe display/download filename with no path separators, traversal sequences,
/// control characters, or Windows-reserved characters.
pub fn sanitize_filename(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    let mut cleaned = String::with_capacity(base.len());
    for ch in base.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ').to_string();
    if trimmed.is_empty() {
        "file".to_string()
    } else if trimmed.chars().count() > 180 {
        let ext = trimmed.rsplit_once('.').filter(|(_, e)| !e.is_empty() && e.len() <= 12).map(|(_, e)| e.to_string());
        let stem_max = 180 - ext.as_ref().map_or(0, |e| e.len() + 1);
        let stem: String = trimmed.chars().take(stem_max).collect();
        match ext {
            Some(e) => format!("{stem}.{e}"),
            None => stem,
        }
    } else {
        trimmed
    }
}

/// Builds a safe RFC 5987 `Content-Disposition: attachment` header value.
pub fn content_disposition(raw_name: &str) -> String {
    let safe = sanitize_filename(raw_name);
    let ascii: String = safe.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') { c } else { '_' }).collect();
    let ascii_fallback = if ascii.trim().is_empty() { "file" } else { ascii.trim() };
    format!("attachment; filename=\"{ascii_fallback}\"; filename*=UTF-8''{}", percent_encode_rfc5987(&safe))
}

/// RFC 5987 percent-encoding for UTF-8 header values.
pub fn percent_encode_rfc5987(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'!' | b'#' | b'$' | b'&' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0xf) as usize] as char);
        }
    }
    out
}

/// Infers a safe MIME type from a filename extension. Unknown extensions fall back to `application/octet-stream`.
pub fn mime_for_name(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "heic" | "heif" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        "pdf" => "application/pdf",
        "txt" | "log" | "md" | "csv" | "json" | "toml" | "yaml" | "yml" => "text/plain; charset=utf-8",
        "zip" => "application/zip",
        "7z" => "application/x-7z-compressed",
        "rar" => "application/vnd.rar",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "apk" => "application/vnd.android.package-archive",
        // Never serve HTML/SVG inline as executable markup.
        _ => "application/octet-stream",
    }
}

/// Parses a single HTTP `Range: bytes=start-end` header against `total`.
/// Returns inclusive `(start, end)` if valid and satisfiable.
pub fn parse_range(header: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    let (start_s, end_s) = spec.split_once('-')?;
    let start_s = start_s.trim();
    let end_s = end_s.trim();
    if start_s.is_empty() {
        let suffix: u64 = end_s.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start: u64 = start_s.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if end_s.is_empty() { total - 1 } else { end_s.parse::<u64>().ok()?.min(total - 1) };
    (start <= end).then_some((start, end))
}

/// Friendly short label for a connecting phone from its `User-Agent` header.
pub fn parse_device_label(ua: &str) -> String {
    let s = ua.to_ascii_lowercase();
    let os = if s.contains("iphone") {
        "iPhone"
    } else if s.contains("ipad") {
        "iPad"
    } else if s.contains("android") {
        "Android"
    } else if s.contains("windows") {
        "Windows"
    } else if s.contains("macintosh") || s.contains("mac os") {
        "Mac"
    } else if s.contains("linux") {
        "Linux"
    } else {
        "Phone"
    };
    let browser = if s.contains("edg/") || s.contains("edga/") || s.contains("edgios/") {
        "Edge"
    } else if s.contains("firefox/") || s.contains("fxios/") {
        "Firefox"
    } else if s.contains("opr/") || s.contains("opera") {
        "Opera"
    } else if s.contains("samsungbrowser/") {
        "Samsung Internet"
    } else if s.contains("chrome/") || s.contains("crios/") {
        "Chrome"
    } else if s.contains("safari/") {
        "Safari"
    } else {
        "Browser"
    };
    format!("{os} · {browser}")
}

/// Sliding-window failed-attempt limiter per client IP.
#[derive(Debug)]
pub struct RateLimiter {
    max_failures: usize,
    window: Duration,
    failures: HashMap<String, Vec<Instant>>,
}

impl RateLimiter {
    pub fn new(max_failures: usize, window: Duration) -> Self {
        Self { max_failures: max_failures.max(1), window, failures: HashMap::new() }
    }

    /// Returns `true` if `ip` is currently blocked due to too many failed attempts.
    pub fn is_blocked(&mut self, ip: &str, now: Instant) -> bool {
        let cutoff = now.checked_sub(self.window);
        if let Some(list) = self.failures.get_mut(ip) {
            if let Some(c) = cutoff {
                list.retain(|t| *t >= c);
            }
            list.len() >= self.max_failures
        } else {
            false
        }
    }

    /// Records a failed pairing attempt for `ip`.
    pub fn record_failure(&mut self, ip: &str, now: Instant) {
        let cutoff = now.checked_sub(self.window);
        let list = self.failures.entry(ip.to_string()).or_default();
        if let Some(c) = cutoff {
            list.retain(|t| *t >= c);
        }
        list.push(now);
    }

    /// Clears recorded failures after a successful pairing.
    pub fn clear(&mut self, ip: &str) {
        self.failures.remove(ip);
    }
}

/// Encodes `text` as a QR code matrix `(side, modules)` using error correction level M.
/// Each entry is `true` for a dark module, in row-major order without quiet zone.
pub fn encode_qr(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M).ok()?;
    let side = code.width();
    let modules = code.into_colors().into_iter().map(|c| c == QrColor::Dark).collect();
    Some((side, modules))
}

/// Formats remaining session seconds as `MM:SS`.
pub fn format_duration_mmss(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// Formats byte sizes concisely (`B`, `KB`, `MB`, `GB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Formats transfer speed concisely (`B/s`, `KB/s`, `MB/s`).
pub fn format_speed(bps: f64) -> String {
    let v = if bps.is_finite() && bps > 0.0 { bps } else { 0.0 };
    if v >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", v / (1024.0 * 1024.0))
    } else if v >= 1024.0 {
        format!("{:.0} KB/s", v / 1024.0)
    } else {
        format!("{:.0} B/s", v)
    }
}

/// Escapes HTML special characters for safe embedding inside text nodes and attributes.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Returns whether the selected files can be streamed as a single 32-bit STORE ZIP archive.
pub fn can_zip(files: &[SharedFile]) -> bool {
    if files.len() < 2 {
        return false;
    }
    let mut total = 0u64;
    for f in files {
        total = total.saturating_add(f.size).saturating_add(256);
        if f.size >= MAX_ZIP_BYTES || total >= MAX_ZIP_BYTES {
            return false;
        }
    }
    true
}

/// Incremental IEEE CRC-32 update for streaming ZIP generation.
pub fn crc32_update(crc: u32, data: &[u8]) -> u32 {
    let mut c = !crc;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            let mask = (c & 1).wrapping_neg();
            c = (c >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !c
}

/// Builds a ZIP local file header using STORE (method 0), UTF-8 flag (bit 11), and data descriptor (bit 3).
pub fn zip_local_header(name: &str) -> Vec<u8> {
    let nb = name.as_bytes();
    let mut out = Vec::with_capacity(30 + nb.len());
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes()); // local header signature
    out.extend_from_slice(&20u16.to_le_bytes()); // version needed (2.0)
    out.extend_from_slice(&(0x0008u16 | 0x0800u16).to_le_bytes()); // data descriptor + UTF-8
    out.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
    out.extend_from_slice(&0u16.to_le_bytes()); // mod time
    out.extend_from_slice(&0u16.to_le_bytes()); // mod date
    out.extend_from_slice(&0u32.to_le_bytes()); // crc32 (in descriptor)
    out.extend_from_slice(&0u32.to_le_bytes()); // compressed size (in descriptor)
    out.extend_from_slice(&0u32.to_le_bytes()); // uncompressed size (in descriptor)
    out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    out.extend_from_slice(nb);
    out
}

/// Builds the 16-byte ZIP data descriptor appended after a streamed file entry.
pub fn zip_data_descriptor(crc: u32, size: u32) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&0x0807_4b50u32.to_le_bytes());
    out[4..8].copy_from_slice(&crc.to_le_bytes());
    out[8..12].copy_from_slice(&size.to_le_bytes());
    out[12..16].copy_from_slice(&size.to_le_bytes());
    out
}

/// Builds a ZIP central directory record for one streamed STORE entry.
pub fn zip_central_header(name: &str, crc: u32, size: u32, local_offset: u32) -> Vec<u8> {
    let nb = name.as_bytes();
    let mut out = Vec::with_capacity(46 + nb.len());
    out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes()); // version made by
    out.extend_from_slice(&20u16.to_le_bytes()); // version needed
    out.extend_from_slice(&(0x0008u16 | 0x0800u16).to_le_bytes()); // data descriptor + UTF-8
    out.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
    out.extend_from_slice(&0u16.to_le_bytes()); // mod time
    out.extend_from_slice(&0u16.to_le_bytes()); // mod date
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
    out.extend_from_slice(&0u32.to_le_bytes()); // external attrs
    out.extend_from_slice(&local_offset.to_le_bytes());
    out.extend_from_slice(nb);
    out
}

/// Builds the 22-byte End of Central Directory (EOCD) record.
pub fn zip_end_record(count: u16, cd_size: u32, cd_offset: u32) -> [u8; 22] {
    let mut out = [0u8; 22];
    out[0..4].copy_from_slice(&0x0605_4b50u32.to_le_bytes());
    out[8..10].copy_from_slice(&count.to_le_bytes());
    out[10..12].copy_from_slice(&count.to_le_bytes());
    out[12..16].copy_from_slice(&cd_size.to_le_bytes());
    out[16..20].copy_from_slice(&cd_offset.to_le_bytes());
    out
}

/// Renders the lightweight, responsive, framework-free mobile receiving page.
/// Pairing tokens arrive in the URL fragment (`#t=<token>&c=<code>`) so they are not sent
/// in plain query strings or referrer headers.
pub fn mobile_page_html() -> &'static str {
    MOBILE_PAGE_HTML
}

const MOBILE_PAGE_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<meta name="referrer" content="no-referrer">
<title>Smooth Quick Share</title>
<style>
:root{
  color-scheme:dark light;
  --bg:#0e1118;--panel:rgba(28,33,46,.78);--card:rgba(255,255,255,.06);--rim:rgba(255,255,255,.12);
  --text:#eef1f6;--dim:#a1a8b8;--accent:#7aa2f7;--on-accent:#0c111d;--good:#5bd18a;--warn:#f5b95d;--bad:#f07178;--track:rgba(255,255,255,.12);
}
@media(prefers-color-scheme:light){:root{
  --bg:#eef1f6;--panel:rgba(255,255,255,.82);--card:rgba(15,23,42,.045);--rim:rgba(15,23,42,.1);
  --text:#141821;--dim:#5a6273;--accent:#2f6fed;--on-accent:#fff;--good:#198754;--warn:#b76e00;--bad:#c62828;--track:rgba(15,23,42,.1);
}}
*{box-sizing:border-box;-webkit-tap-highlight-color:transparent}
html,body{margin:0;padding:0;min-height:100%;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,system-ui,sans-serif;background:var(--bg);color:var(--text)}
body{display:flex;align-items:center;justify-content:center;padding:20px 14px}
.shell{width:100%;max-width:440px;background:var(--panel);border:1px solid var(--rim);border-radius:26px;padding:22px 18px;backdrop-filter:blur(24px);-webkit-backdrop-filter:blur(24px);box-shadow:0 24px 60px rgba(0,0,0,.35)}
.head{display:flex;align-items:center;justify-content:space-between;gap:12px;margin-bottom:16px}
.brand{display:flex;align-items:center;gap:10px}
.mark{width:34px;height:34px;border-radius:11px;background:var(--accent);color:var(--on-accent);display:grid;place-items:center;font-weight:800;font-size:17px}
h1{font-size:18px;line-height:1.2;margin:0;font-weight:650}
.sub{font-size:12.5px;color:var(--dim);margin:2px 0 0}
.pill{font-size:12px;font-weight:600;padding:5px 10px;border-radius:999px;background:var(--card);border:1px solid var(--rim);white-space:nowrap;font-variant-numeric:tabular-nums}
.box{background:var(--card);border:1px solid var(--rim);border-radius:18px;padding:16px;margin-bottom:12px}
.status{display:flex;align-items:center;gap:10px;font-size:14px;font-weight:550}
.dot{width:9px;height:9px;border-radius:50%;background:var(--accent);flex:none}
.dot.good{background:var(--good)}.dot.warn{background:var(--warn)}.dot.bad{background:var(--bad)}
.desc{font-size:13px;color:var(--dim);line-height:1.45;margin:8px 0 0}
label{display:block;font-size:12px;color:var(--dim);margin:12px 0 6px}
input[type=text]{width:100%;font-size:20px;letter-spacing:.22em;text-align:center;font-variant-numeric:tabular-nums;padding:11px 12px;border-radius:13px;border:1px solid var(--rim);background:var(--bg);color:var(--text);outline:none}
input[type=text]:focus{border-color:var(--accent)}
.btn{width:100%;border:0;border-radius:13px;padding:12px 14px;font-size:14px;font-weight:600;cursor:pointer;display:inline-flex;align-items:center;justify-content:center;gap:8px;text-decoration:none;background:var(--accent);color:var(--on-accent);margin-top:12px}
.btn.soft{background:var(--card);color:var(--text);border:1px solid var(--rim)}
.btn:disabled{opacity:.5;cursor:default}
.files{display:flex;flex-direction:column;gap:8px}
.file{background:var(--card);border:1px solid var(--rim);border-radius:16px;padding:12px;display:flex;flex-direction:column;gap:8px}
.file-top{display:flex;align-items:center;justify-content:space-between;gap:10px}
.file-info{min-width:0;flex:1}
.file-name{font-size:14px;font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.file-meta{font-size:12px;color:var(--dim);margin-top:2px;font-variant-numeric:tabular-nums}
.dl{border:0;border-radius:11px;padding:8px 13px;font-size:13px;font-weight:600;background:var(--accent);color:var(--on-accent);text-decoration:none;cursor:pointer;white-space:nowrap;flex:none}
.bar{height:5px;border-radius:999px;background:var(--track);overflow:hidden;display:none}
.bar>i{display:block;height:100%;width:0;background:var(--accent);border-radius:999px;transition:width .12s linear}
.note{font-size:11.5px;color:var(--dim);line-height:1.4;text-align:center;margin:14px 4px 0}
.hide{display:none!important}
</style>
</head>
<body>
<main class="shell">
  <div class="head">
    <div class="brand">
      <div class="mark">S</div>
      <div>
        <h1>Quick Share</h1>
        <p class="sub">Direct local Wi-Fi transfer</p>
      </div>
    </div>
    <div class="pill" id="timer">--:--</div>
  </div>

  <section class="box" id="pairBox">
    <div class="status"><span class="dot" id="dot"></span><span id="statusTitle">Connecting to PC…</span></div>
    <p class="desc" id="statusDesc">Keep this page open while the PC confirms your phone.</p>
    <div id="codeWrap" class="hide">
      <label for="codeInput">6-digit pairing code shown on your PC</label>
      <input id="codeInput" type="text" inputmode="numeric" maxlength="6" autocomplete="one-time-code" placeholder="000000">
      <button class="btn" id="pairBtn" type="button">Request Access</button>
    </div>
    <button class="btn soft hide" id="retryBtn" type="button">Try Again</button>
  </section>

  <section id="filesWrap" class="hide">
    <div class="files" id="fileList"></div>
    <a class="btn hide" id="zipBtn" href="#">Download all as ZIP</a>
  </section>

  <p class="note">Transfers stay on your local network. Traffic is unencrypted HTTP, so only use Quick Share on a trusted Wi-Fi network.</p>
</main>
<script>
(function(){
  const params = new URLSearchParams(location.hash.replace(/^#/, ''));
  let sessionToken = params.get('t') || '';
  let pairCode = params.get('c') || '';
  let deviceToken = '';
  let pollTimer = null;
  let leftSec = 0;

  const $ = (id) => document.getElementById(id);
  const timerEl = $('timer'), dotEl = $('dot'), titleEl = $('statusTitle'), descEl = $('statusDesc');
  const codeWrap = $('codeWrap'), codeInput = $('codeInput'), pairBtn = $('pairBtn'), retryBtn = $('retryBtn');
  const filesWrap = $('filesWrap'), fileList = $('fileList'), zipBtn = $('zipBtn');

  function fmtBytes(n){
    if(n>=1073741824) return (n/1073741824).toFixed(2)+' GB';
    if(n>=1048576) return (n/1048576).toFixed(1)+' MB';
    if(n>=1024) return Math.round(n/1024)+' KB';
    return n+' B';
  }
  function fmtTime(s){
    s = Math.max(0, Math.floor(s));
    return String(Math.floor(s/60)).padStart(2,'0')+':'+String(s%60).padStart(2,'0');
  }
  function setStatus(kind, title, desc){
    dotEl.className = 'dot' + (kind ? ' '+kind : '');
    titleEl.textContent = title;
    descEl.textContent = desc;
  }
  setInterval(()=>{ if(leftSec>0){ leftSec--; timerEl.textContent = fmtTime(leftSec); } }, 1000);

  async function requestPair(){
    const code = (pairCode || codeInput.value || '').trim();
    if(!sessionToken){
      setStatus('bad', 'Invalid link', 'Scan the QR code displayed on your PC again.');
      return;
    }
    if(!/^\d{6}$/.test(code)){
      codeWrap.classList.remove('hide');
      setStatus('warn', 'Enter pairing code', 'Type the 6-digit code shown inside Smooth on your PC.');
      return;
    }
    pairBtn.disabled = true;
    setStatus('', 'Waiting for approval…', 'Approve this phone inside the Quick Share window on your PC.');
    try{
      const res = await fetch('/api/pair', {
        method:'POST',
        headers:{'Content-Type':'application/json'},
        body:JSON.stringify({token:sessionToken, code})
      });
      const data = await res.json().catch(()=>({}));
      if(!res.ok){
        codeWrap.classList.remove('hide');
        pairBtn.disabled = false;
        setStatus('bad', res.status===429 ? 'Too many attempts' : 'Pairing rejected', data.error || 'Check the code and try again.');
        pairCode = '';
        return;
      }
      deviceToken = data.device_token || '';
      codeWrap.classList.add('hide');
      retryBtn.classList.add('hide');
      leftSec = data.expires_in || 0;
      timerEl.textContent = fmtTime(leftSec);
      poll();
    }catch(_){
      pairBtn.disabled = false;
      retryBtn.classList.remove('hide');
      setStatus('bad', 'Connection lost', 'Make sure your phone is on the same Wi-Fi network as your PC.');
    }
  }

  function renderFiles(files, hasZip){
    fileList.innerHTML = '';
    files.forEach(f=>{
      const card = document.createElement('div'); card.className='file';
      const top = document.createElement('div'); top.className='file-top';
      const info = document.createElement('div'); info.className='file-info';
      const nm = document.createElement('div'); nm.className='file-name'; nm.textContent = f.name;
      const mt = document.createElement('div'); mt.className='file-meta'; mt.textContent = fmtBytes(f.size)+' · '+f.mime;
      info.appendChild(nm); info.appendChild(mt);
      const href = '/download/'+encodeURIComponent(f.id)+'?dt='+encodeURIComponent(deviceToken);
      const a = document.createElement('a'); a.className='dl'; a.textContent='Download'; a.href=href; a.setAttribute('download', f.name);
      const bar = document.createElement('div'); bar.className='bar';
      const fill = document.createElement('i'); bar.appendChild(fill);
      a.addEventListener('click', (ev)=>{
        if(!window.ReadableStream || !window.fetch || !URL.createObjectURL || f.size > 200*1048576) return;
        ev.preventDefault();
        downloadWithProgress(href, f.name, f.size, a, mt, bar, fill);
      });
      top.appendChild(info); top.appendChild(a);
      card.appendChild(top); card.appendChild(bar);
      fileList.appendChild(card);
    });
    if(hasZip && files.length > 1){
      zipBtn.href = '/download-all.zip?dt='+encodeURIComponent(deviceToken);
      zipBtn.classList.remove('hide');
    } else {
      zipBtn.classList.add('hide');
    }
    filesWrap.classList.remove('hide');
  }

  async function downloadWithProgress(url, name, total, btn, meta, bar, fill){
    const origMeta = meta.textContent;
    btn.textContent = '0%'; btn.style.pointerEvents='none';
    bar.style.display='block'; fill.style.width='0%';
    try{
      const res = await fetch(url);
      if(!res.ok || !res.body) throw new Error('HTTP '+res.status);
      const reader = res.body.getReader();
      const chunks = []; let got = 0; const t0 = performance.now();
      while(true){
        const {done, value} = await reader.read();
        if(done) break;
        chunks.push(value); got += value.byteLength;
        const pct = total > 0 ? Math.min(100, Math.round(got*100/total)) : 0;
        const dt = Math.max(0.1, (performance.now()-t0)/1000);
        fill.style.width = pct+'%';
        btn.textContent = pct+'%';
        meta.textContent = fmtBytes(got)+' / '+fmtBytes(total)+' · '+fmtBytes(got/dt)+'/s';
      }
      const blob = new Blob(chunks, {type: res.headers.get('content-type') || 'application/octet-stream'});
      const obj = URL.createObjectURL(blob);
      const tmp = document.createElement('a'); tmp.href = obj; tmp.download = name;
      document.body.appendChild(tmp); tmp.click(); tmp.remove();
      setTimeout(()=>URL.revokeObjectURL(obj), 15000);
      btn.textContent = 'Saved';
      meta.textContent = 'Transfer complete · '+fmtBytes(got);
      fill.style.width='100%';
    }catch(_){
      btn.textContent = 'Retry';
      meta.textContent = origMeta;
      setStatus('warn', 'Transfer interrupted', 'Tap Download again to retry.');
    }finally{
      btn.style.pointerEvents='auto';
    }
  }

  async function poll(){
    clearTimeout(pollTimer);
    if(!deviceToken) return;
    try{
      const res = await fetch('/api/status?dt='+encodeURIComponent(deviceToken), {cache:'no-store'});
      if(res.status === 401 || res.status === 403 || res.status === 410){
        filesWrap.classList.add('hide');
        setStatus('bad', res.status===410 ? 'Session expired' : 'Access denied', 'Start a new Quick Share session on your PC.');
        return;
      }
      const data = await res.json();
      leftSec = data.expires_in || 0;
      timerEl.textContent = fmtTime(leftSec);
      if(data.status === 'pending'){
        setStatus('warn', 'Waiting for PC approval', 'Tap Approve inside the Quick Share window on your PC.');
        pollTimer = setTimeout(poll, 1200);
      } else if(data.status === 'approved'){
        setStatus('good', 'Connected', 'Choose a file below to save it directly to your phone.');
        if(filesWrap.classList.contains('hide')) renderFiles(data.files || [], !!data.has_zip);
      } else if(data.status === 'denied'){
        filesWrap.classList.add('hide');
        setStatus('bad', 'Access denied', 'This device was declined on the PC.');
      } else {
        filesWrap.classList.add('hide');
        setStatus('bad', 'Session ended', 'Sharing has stopped on the PC.');
      }
    }catch(_){
      setStatus('bad', 'Disconnected', 'Could not reach your PC. Sharing may have stopped.');
    }
  }

  pairBtn.addEventListener('click', requestPair);
  retryBtn.addEventListener('click', requestPair);
  codeInput.addEventListener('keydown', (e)=>{ if(e.key==='Enter') requestPair(); });
  if(sessionToken && pairCode){ requestPair(); }
  else if(sessionToken){ codeWrap.classList.remove('hide'); setStatus('warn', 'Enter pairing code', 'Type the 6-digit code shown on your PC.'); }
  else { setStatus('bad', 'Scan QR code', 'Open this page by scanning the QR code in Smooth Quick Share.'); }
})();
</script>
</body>
</html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_best_private_wifi_over_virtual_and_loopback() {
        let c = vec![
            LanCandidate { ip: Ipv4Addr::new(127, 0, 0, 1), name: "Loopback".into(), wireless: false, virtual_if: true },
            LanCandidate { ip: Ipv4Addr::new(172, 20, 16, 1), name: "vEthernet (WSL)".into(), wireless: false, virtual_if: true },
            LanCandidate { ip: Ipv4Addr::new(169, 254, 1, 2), name: "Wi-Fi".into(), wireless: true, virtual_if: false },
            LanCandidate { ip: Ipv4Addr::new(10, 0, 0, 5), name: "Ethernet".into(), wireless: false, virtual_if: false },
            LanCandidate { ip: Ipv4Addr::new(192, 168, 1, 42), name: "Wi-Fi".into(), wireless: true, virtual_if: false },
        ];
        assert_eq!(pick_lan_interface(&c).unwrap().ip, Ipv4Addr::new(192, 168, 1, 42));
        assert!(is_private_ipv4(Ipv4Addr::new(172, 16, 0, 1)));
        assert!(is_private_ipv4(Ipv4Addr::new(172, 31, 255, 255)));
        assert!(!is_private_ipv4(Ipv4Addr::new(172, 32, 0, 1)));
        assert!(!is_private_ipv4(Ipv4Addr::new(8, 8, 8, 8)));
    }

    #[test]
    fn sanitizes_filenames_and_blocks_traversal() {
        assert_eq!(sanitize_filename(r"C:\Secret\..\report:2026?.pdf"), "report_2026_.pdf");
        assert_eq!(sanitize_filename("..."), "file");
        assert_eq!(sanitize_filename("zdjęcie wakacje.jpg"), "zdjęcie wakacje.jpg");
        assert!(has_traversal("/download/../../etc/passwd"));
        assert!(has_traversal("/download/%2e%2e/secret"));
        assert!(has_traversal("/download/a\\b"));
        assert!(!has_traversal("/download/0123abcd"));
        let cd = content_disposition("zdjęcie \"test\".jpg");
        assert!(cd.starts_with("attachment; filename="));
        assert!(cd.contains("filename*=UTF-8''"));
        assert!(!cd.contains("\"\"") && !cd.contains('\n'));
    }

    #[test]
    fn validates_ids_ranges_and_rate_limiter() {
        assert!(is_valid_file_id("0123456789abcdef"));
        assert!(!is_valid_file_id("abc"));
        assert!(!is_valid_file_id("../secret"));
        assert!(!is_valid_file_id("ABCDEF012345"));
        assert_eq!(parse_range("bytes=0-9", 100), Some((0, 9)));
        assert_eq!(parse_range("bytes=50-", 100), Some((50, 99)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=100-120", 100), None);
        assert_eq!(parse_range("bytes=0-1,2-3", 100), None);

        let now = Instant::now();
        let mut rl = RateLimiter::new(3, Duration::from_secs(60));
        rl.record_failure("192.168.1.5", now);
        rl.record_failure("192.168.1.5", now + Duration::from_secs(1));
        assert!(!rl.is_blocked("192.168.1.5", now + Duration::from_secs(2)));
        rl.record_failure("192.168.1.5", now + Duration::from_secs(2));
        assert!(rl.is_blocked("192.168.1.5", now + Duration::from_secs(3)));
        assert!(!rl.is_blocked("192.168.1.5", now + Duration::from_secs(65)));
    }

    #[test]
    fn encodes_qr_matrix_and_crc32_and_zip_headers() {
        let (side, modules) = encode_qr("http://192.168.1.10:51234/#t=0123456789abcdef&c=123456").unwrap();
        assert!(side >= 21 && modules.len() == side * side);
        assert!(modules.iter().any(|&m| m) && modules.iter().any(|&m| !m));
        assert_eq!(crc32_update(0, b"123456789"), 0xCBF4_3926);
        assert_eq!(&zip_local_header("a.txt")[0..4], &0x0403_4b50u32.to_le_bytes());
        assert_eq!(&zip_data_descriptor(1, 2)[0..4], &0x0807_4b50u32.to_le_bytes());
        assert_eq!(&zip_central_header("a.txt", 1, 2, 0)[0..4], &0x0201_4b50u32.to_le_bytes());
        assert_eq!(&zip_end_record(1, 51, 35)[0..4], &0x0605_4b50u32.to_le_bytes());
    }

    #[test]
    fn detects_mobile_device_labels_and_formats() {
        assert_eq!(parse_device_label("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0) Safari/604.1"), "iPhone · Safari");
        assert_eq!(parse_device_label("Mozilla/5.0 (Linux; Android 15) Chrome/131.0 Mobile"), "Android · Chrome");
        assert_eq!(parse_device_label("Mozilla/5.0 (Android 15; Mobile; rv:132.0) Firefox/132.0"), "Android · Firefox");
        assert_eq!(format_duration_mmss(125), "02:05");
        assert_eq!(format_bytes(1536), "2 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_speed(2.5 * 1024.0 * 1024.0), "2.5 MB/s");
        assert_eq!(escape_html("<a&\"b'>"), "&lt;a&amp;&quot;b&#39;&gt;");
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(!constant_time_eq(b"secret", b"secrex"));
        assert!(!constant_time_eq(b"secret", b"sec"));
    }

    #[test]
    fn mobile_page_is_responsive_and_has_no_framework() {
        let html = mobile_page_html();
        assert!(html.contains("viewport"));
        assert!(html.contains("no-referrer"));
        assert!(html.contains("Quick Share"));
        assert!(html.contains("unencrypted HTTP"));
        assert!(!html.contains("https://cdn."));
    }
}
