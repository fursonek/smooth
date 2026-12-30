//! Pure security classification, port-risk heuristics, process grouping, and startup command parsing.
use std::collections::HashSet;
use std::net::IpAddr;

/// Transport protocol for a socket entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Proto {
    Tcp,
    Udp,
}
impl Proto {
    pub fn as_str(self) -> &'static str {
        match self {
            Proto::Tcp => "TCP",
            Proto::Udp => "UDP",
        }
    }
}

/// Network reachability scope of an endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scope {
    Local,
    Private,
    Exposed,
    External,
}

/// Deterministic heuristic risk level (higher = more urgent).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Risk {
    Safe,
    Low,
    Medium,
    High,
}

/// High-level grouping for processes in Task Manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProcGroup {
    Apps,
    Background,
    System,
}

/// Classify a process into Apps / Background / System without touching the OS.
pub fn classify_process(exe: &str, has_window: bool, windows_dir: &str) -> ProcGroup {
    if has_window {
        return ProcGroup::Apps;
    }
    let low = exe.to_ascii_lowercase();
    let win = windows_dir.trim_end_matches('\\').to_ascii_lowercase();
    let in_win = win.len() >= 3 && (low == win || low.starts_with(&format!("{win}\\")));
    if low.is_empty() || in_win || low == "system" || low == "registry" || low == "idle" {
        return ProcGroup::System;
    }
    ProcGroup::Background
}

/// Raw TCP/UDP socket snapshot entry collected from the OS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocketEntry {
    pub proto: Proto,
    pub local_ip: String,
    pub local_port: u16,
    pub remote_ip: String,
    pub remote_port: u16,
    pub listening: bool,
    pub state: &'static str,
    pub pid: u32,
    pub started: u64,
    pub exe: String,
    /// `Some(true)` = valid Authenticode signature, `Some(false)` = unsigned/invalid, `None` = skipped/unavailable.
    pub signed: Option<bool>,
    /// Whether the process runs with an elevated (Administrator) token.
    pub elevated: bool,
}

/// Stable key for comparing snapshots and spotting newly opened ports/connections.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SocketKey {
    pub proto: Proto,
    pub local_port: u16,
    pub remote_ip: String,
    pub remote_port: u16,
    pub listening: bool,
    pub pid: u32,
}
impl SocketEntry {
    pub fn key(&self) -> SocketKey {
        SocketKey { proto: self.proto, local_port: self.local_port, remote_ip: self.remote_ip.clone(), remote_port: self.remote_port, listening: self.listening, pid: self.pid }
    }
}

/// Socket enriched with reachability scope, baseline diff, and security risk score.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluatedSocket {
    pub entry: SocketEntry,
    pub scope: Scope,
    pub risk: Risk,
    pub is_new: bool,
    pub suspicious_path: bool,
    pub masquerading: bool,
    pub lolbin: bool,
    pub unsigned: bool,
    pub tunnel_tag: Option<&'static str>,
    pub port_tag: Option<&'static str>,
}
impl EvaluatedSocket {
    /// Highest-priority concise security tag for UI badges.
    pub fn badge(&self) -> Option<&'static str> {
        if self.masquerading {
            Some("FAKE")
        } else if let Some(tag) = self.tunnel_tag {
            Some(tag)
        } else if self.lolbin && self.risk >= Risk::Medium {
            Some("LOLBIN")
        } else if self.suspicious_path {
            Some("TEMP")
        } else if let Some(tag) = self.port_tag {
            Some(tag)
        } else if self.unsigned && self.risk >= Risk::Medium {
            Some("UNSIGNED")
        } else if self.is_new {
            Some("NEW")
        } else {
            None
        }
    }
}

fn classify_v4(v4: std::net::Ipv4Addr) -> Scope {
    if v4.is_unspecified() {
        Scope::Exposed
    } else if v4.is_loopback() {
        Scope::Local
    } else if v4.is_private() || v4.is_link_local() || v4.is_broadcast() || v4.is_multicast() {
        Scope::Private
    } else {
        Scope::External
    }
}

/// Classify an IP string (IPv4 or IPv6, including `%zone` suffixes) by reachability.
pub fn classify_ip(ip: &str) -> Scope {
    let clean = ip.trim().split('%').next().unwrap_or("");
    let Ok(addr) = clean.parse::<IpAddr>() else {
        return Scope::Local;
    };
    match addr {
        IpAddr::V4(v4) => classify_v4(v4),
        IpAddr::V6(v6) => {
            if v6.is_unspecified() {
                Scope::Exposed
            } else if v6.is_loopback() {
                Scope::Local
            } else if let Some(v4) = v6.to_ipv4_mapped() {
                classify_v4(v4)
            } else {
                let seg0 = v6.segments()[0];
                if (seg0 & 0xfe00) == 0xfc00 || (seg0 & 0xffc0) == 0xfe80 || v6.is_multicast() {
                    Scope::Private
                } else {
                    Scope::External
                }
            }
        }
    }
}

/// Whether an executable lives in a user-writable drop/temp folder often abused by malware.
pub fn is_suspicious_path(exe: &str) -> bool {
    if exe.is_empty() {
        return false;
    }
    let low = exe.replace('/', "\\").to_ascii_lowercase();
    const PATTERNS: &[&str] = &["\\temp\\", "\\tmp\\", "\\downloads\\", "\\users\\public\\", "\\$recycle.bin\\", "\\appdata\\local\\temp\\", "\\windows\\temp\\"];
    PATTERNS.iter().any(|p| low.contains(p))
}

fn file_name_lower(exe: &str) -> String {
    exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_ascii_lowercase()
}

/// Whether a process pretends to be a core Windows system binary while running outside `windows_dir`.
pub fn is_masquerading(exe: &str, windows_dir: &str) -> bool {
    if !exe.contains(['\\', '/']) {
        return false;
    }
    let win = windows_dir.trim_end_matches(['\\', '/']).to_ascii_lowercase();
    if win.len() < 3 {
        return false;
    }
    let name = file_name_lower(exe);
    const CORE_SYS: &[&str] = &["svchost.exe", "lsass.exe", "csrss.exe", "services.exe", "winlogon.exe", "smss.exe", "wininit.exe", "lsm.exe", "explorer.exe", "taskhostw.exe", "dwm.exe"];
    if !CORE_SYS.contains(&name.as_str()) {
        return false;
    }
    let low = exe.replace('/', "\\").to_ascii_lowercase();
    !(low == win || low.starts_with(&format!("{win}\\")))
}

/// Whether an executable is a Living-off-the-Land Binary (LOLBin) often abused for staging or C2.
pub fn is_lolbin(exe: &str) -> bool {
    if exe.is_empty() {
        return false;
    }
    let name = file_name_lower(exe);
    const LOLBINS: &[&str] = &[
        "powershell.exe",
        "pwsh.exe",
        "cmd.exe",
        "certutil.exe",
        "mshta.exe",
        "rundll32.exe",
        "regsvr32.exe",
        "wscript.exe",
        "cscript.exe",
        "bitsadmin.exe",
        "msiexec.exe",
        "installutil.exe",
        "regasm.exe",
        "regsvcs.exe",
    ];
    LOLBINS.contains(&name.as_str())
}

/// Detect tunneling proxies and Remote Monitoring & Management (RMM) tools often abused for stealth C2,
/// even when digitally signed.
pub fn is_tunnel_or_rmm(exe: &str) -> Option<&'static str> {
    if exe.is_empty() {
        return None;
    }
    let name = file_name_lower(exe);
    const TUNNELS: &[&str] =
        &["ngrok.exe", "cloudflared.exe", "frpc.exe", "frps.exe", "chisel.exe", "ligolo.exe", "agent.exe", "plink.exe", "ncat.exe", "nc.exe", "socat.exe", "rclone.exe", "bore.exe"];
    const RMMS: &[&str] = &["anydesk.exe", "rustdesk.exe", "teamviewer.exe", "teamviewer_service.exe", "screenconnect.clientservice.exe", "splashtop.exe", "ultraviewer_desktop.exe", "supremo.exe"];
    if TUNNELS.contains(&name.as_str()) {
        Some("TUNNEL")
    } else if RMMS.contains(&name.as_str()) {
        Some("RMM")
    } else {
        None
    }
}

/// Whether a listening socket is a normal built-in Windows OS service (avoids noisy false positives on 445/135).
fn is_builtin_windows_listener(entry: &SocketEntry, windows_dir: &str) -> bool {
    if !entry.listening {
        return false;
    }
    if entry.pid == 4 && entry.local_port == 445 {
        return true;
    }
    if entry.local_port == 135 {
        if entry.exe.is_empty() {
            return true;
        }
        let low = entry.exe.replace('/', "\\").to_ascii_lowercase();
        let win = windows_dir.trim_end_matches(['\\', '/']).to_ascii_lowercase();
        if win.len() >= 3 && low.starts_with(&format!("{win}\\")) && file_name_lower(&entry.exe) == "svchost.exe" {
            return true;
        }
    }
    false
}

/// Identify remote-administration or classic C2/backdoor ports. Returns `(tag, is_c2)`.
pub fn sensitive_port(port: u16) -> Option<(&'static str, bool)> {
    match port {
        22 => Some(("SSH", false)),
        23 => Some(("Telnet", false)),
        135 => Some(("RPC", false)),
        445 => Some(("SMB", false)),
        3389 => Some(("RDP", false)),
        5900 => Some(("VNC", false)),
        5985 | 5986 => Some(("WinRM", false)),
        1337 | 4444 | 5555 | 6666 | 6667 | 31337 => Some(("C2?", true)),
        9001 | 9050 => Some(("Tor", true)),
        _ => None,
    }
}

/// Whether an executable is allowed to be added to the Trusted allowlist.
/// Refuses relative paths, Living-off-the-Land / script interpreters, and `scan_cmdlines`-monitored system binaries
/// so trusting one alert never blinds detection for them.
pub fn can_trust(exe: &str) -> bool {
    if !exe.contains(['\\', '/']) || is_lolbin(exe) {
        return false;
    }
    let name = file_name_lower(exe);
    !matches!(
        name.as_str(),
        "python.exe"
            | "pythonw.exe"
            | "node.exe"
            | "wmic.exe"
            | "bash.exe"
            | "wsl.exe"
            | "vssadmin.exe"
            | "wbadmin.exe"
            | "bcdedit.exe"
            | "wevtutil.exe"
            | "reg.exe"
            | "procdump.exe"
            | "procdump64.exe"
    )
}

/// Normalize an executable path for trust comparisons.
pub fn norm_exe(exe: &str) -> String {
    exe.replace('/', "\\").to_ascii_lowercase()
}

/// Build a hash-pinned trust entry (`path|sha256`) so overwriting a binary on disk automatically invalidates trust.
pub fn trust_entry(exe: &str, hash: &str) -> Option<String> {
    if !can_trust(exe) || hash.len() != 64 {
        return None;
    }
    Some(format!("{}|{}", norm_exe(exe), hash.to_ascii_lowercase()))
}

/// Whether an executable path is in the user's trusted allowlist.
/// Hash-pinned entries (`path|sha256`) require an exact SHA-256 match (computed lazily if `known_hash` is `None`).
pub fn is_trusted_with_hash(exe: &str, known_hash: Option<&str>, trusted: &[String]) -> bool {
    if !can_trust(exe) || trusted.is_empty() {
        return false;
    }
    let low = norm_exe(exe);
    let mut computed: Option<Option<String>> = None;
    for entry in trusted {
        if let Some((path, expected_hash)) = entry.split_once('|') {
            if norm_exe(path) == low {
                let actual = match known_hash {
                    Some(h) => Some(h),
                    None => computed.get_or_insert_with(|| sha256_file_cached(exe)).as_deref(),
                };
                if actual.is_some_and(|h| h.eq_ignore_ascii_case(expected_hash)) {
                    return true;
                }
            }
        } else if norm_exe(entry) == low {
            return true;
        }
    }
    false
}

/// Whether an executable path is in the user's trusted allowlist (verifies SHA-256 for hash-pinned entries).
pub fn is_trusted(exe: &str, trusted: &[String]) -> bool {
    is_trusted_with_hash(exe, None, trusted)
}

/// Whether a path appears in the trusted list (for UI toggle state).
pub fn has_trust_entry(exe: &str, trusted: &[String]) -> bool {
    if exe.is_empty() {
        return false;
    }
    let low = norm_exe(exe);
    trusted.iter().any(|e| norm_exe(e.split_once('|').map_or(e.as_str(), |(p, _)| p)) == low)
}

/// Detect suspicious parent → child launch chains (e.g., Office/PDF/LSASS spawning a shell or LOLBin).
pub fn is_suspicious_chain(parent_exe: &str, child_exe: &str) -> bool {
    if parent_exe.is_empty() || child_exe.is_empty() {
        return false;
    }
    let p = file_name_lower(parent_exe);
    let c = file_name_lower(child_exe);
    const DOC_PARENTS: &[&str] = &["winword.exe", "excel.exe", "powerpnt.exe", "outlook.exe", "msaccess.exe", "acrobat.exe", "acrord32.exe", "foxitpdfreader.exe"];
    const SYS_PARENTS: &[&str] = &["lsass.exe", "spoolsv.exe", "wmiprvse.exe", "searchindexer.exe"];
    const SHELLS: &[&str] = &["cmd.exe", "powershell.exe", "pwsh.exe", "mshta.exe", "wscript.exe", "cscript.exe", "rundll32.exe", "regsvr32.exe", "certutil.exe", "bitsadmin.exe"];
    (DOC_PARENTS.contains(&p.as_str()) || SYS_PARENTS.contains(&p.as_str())) && SHELLS.contains(&c.as_str())
}

/// Pure security risk evaluation for a running process in the Processes tab.
pub fn process_risk(exe: &str, windows_dir: &str, signed: Option<bool>, suspicious_chain: bool, trusted: &[String]) -> (Risk, Option<&'static str>) {
    if is_trusted(exe, trusted) {
        return (Risk::Safe, None);
    }
    if is_masquerading(exe, windows_dir) {
        (Risk::High, Some("FAKE"))
    } else if suspicious_chain {
        (Risk::High, Some("CHAIN"))
    } else if is_suspicious_path(exe) {
        (Risk::Medium, Some("TEMP"))
    } else if signed == Some(false) {
        (Risk::Low, Some("UNSIGNED"))
    } else {
        (Risk::Safe, None)
    }
}

/// Evaluate a snapshot of sockets against an optional baseline of previously seen sockets.
/// Returns entries sorted with highest risk and newest alerts first.
pub fn evaluate(entries: Vec<SocketEntry>, baseline: Option<&HashSet<SocketKey>>, windows_dir: &str, alert_unsigned: bool, trusted: &[String]) -> Vec<EvaluatedSocket> {
    let mut out: Vec<EvaluatedSocket> = entries
        .into_iter()
        .map(|entry| {
            let scope = if entry.listening { classify_ip(&entry.local_ip) } else { classify_ip(&entry.remote_ip) };
            let trusted_exe = is_trusted(&entry.exe, trusted);
            let builtin_ok = is_builtin_windows_listener(&entry, windows_dir);
            let is_new = !trusted_exe && !builtin_ok && baseline.is_some_and(|b| !b.contains(&entry.key()));
            let suspicious_path = !trusted_exe && is_suspicious_path(&entry.exe);
            let masquerading = !trusted_exe && is_masquerading(&entry.exe, windows_dir);
            let lolbin = !trusted_exe && is_lolbin(&entry.exe);
            let unsigned = !trusted_exe && entry.signed == Some(false);
            let exposed_listen = entry.listening && matches!(scope, Scope::Exposed | Scope::External);
            let external_conn = !entry.listening && scope == Scope::External;
            let active_port = if entry.listening { entry.local_port } else { entry.remote_port };
            let port_info = sensitive_port(active_port);
            let c2_port = !trusted_exe && port_info.is_some_and(|(_, c2)| c2) && scope != Scope::Local;
            let exposed_sensitive = !trusted_exe && !builtin_ok && exposed_listen && port_info.is_some();
            let port_tag = if c2_port || exposed_sensitive { port_info.map(|(t, _)| t) } else { None };
            let tunnel_tag = if !trusted_exe && (exposed_listen || external_conn) { is_tunnel_or_rmm(&entry.exe) } else { None };

            let risk = if trusted_exe || builtin_ok {
                Risk::Safe
            } else if masquerading
                || c2_port
                || tunnel_tag == Some("TUNNEL")
                || (suspicious_path && (exposed_listen || external_conn || is_new))
                || (lolbin && (exposed_listen || external_conn))
                || (alert_unsigned && unsigned && is_new && (exposed_listen || external_conn))
            {
                Risk::High
            } else if suspicious_path
                || tunnel_tag == Some("RMM")
                || exposed_sensitive
                || (is_new && (exposed_listen || external_conn))
                || (alert_unsigned && unsigned && (exposed_listen || external_conn))
            {
                Risk::Medium
            } else if exposed_listen || is_new || (alert_unsigned && unsigned) {
                Risk::Low
            } else {
                Risk::Safe
            };

            EvaluatedSocket { entry, scope, risk, is_new, suspicious_path, masquerading, lolbin, unsigned, tunnel_tag, port_tag }
        })
        .collect();

    out.sort_by(|a, b| {
        b.risk
            .cmp(&a.risk)
            .then_with(|| b.is_new.cmp(&a.is_new))
            .then_with(|| b.entry.listening.cmp(&a.entry.listening))
            .then_with(|| a.entry.local_port.cmp(&b.entry.local_port))
            .then_with(|| a.entry.pid.cmp(&b.entry.pid))
    });
    out
}

/// Deduplicate noisy network alerts by `(exe, target_endpoint, badge)` keeping the highest risk and count.
pub fn dedup_network_alerts(sockets: &[EvaluatedSocket]) -> Vec<(&EvaluatedSocket, usize)> {
    let mut order: Vec<(String, usize)> = Vec::new();
    let mut map: std::collections::HashMap<String, (&EvaluatedSocket, usize)> = std::collections::HashMap::new();
    for s in sockets.iter().filter(|s| s.risk >= Risk::Medium || s.suspicious_path || s.masquerading) {
        let endpoint =
            if s.entry.listening { format!("L:{}:{}", s.entry.proto.as_str(), s.entry.local_port) } else { format!("R:{}:{}:{}", s.entry.proto.as_str(), s.entry.remote_ip, s.entry.remote_port) };
        let k = format!("{}|{}|{}", s.entry.exe.to_ascii_lowercase(), endpoint, s.badge().unwrap_or(""));
        if let Some(slot) = map.get_mut(&k) {
            slot.1 += 1;
            if s.risk > slot.0.risk {
                slot.0 = s;
            }
        } else {
            order.push((k.clone(), order.len()));
            map.insert(k, (s, 1));
        }
    }
    let mut out: Vec<(&EvaluatedSocket, usize)> = order.into_iter().filter_map(|(k, _)| map.remove(&k)).collect();
    out.sort_by(|a, b| b.0.risk.cmp(&a.0.risk).then_with(|| b.1.cmp(&a.1)));
    out
}

/// Detect malicious/fileless command-line indicators (encoded PowerShell, shadow-copy deletion, credential dumping, LOLBin staging).
pub fn analyze_cmdline(cmdline: &str) -> Option<(&'static str, &'static str)> {
    let low = cmdline.to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    const RULES: &[(&[&str], &str, &str)] = &[
        (&["vssadmin", "delete shadows"], "RANSOM", "T1490"),
        (&["wbadmin", "delete catalog"], "RANSOM", "T1490"),
        (&["bcdedit", "recoveryenabled no"], "RANSOM", "T1490"),
        (&["wevtutil", " cl "], "EVASION", "T1070.001"),
        (&["reg", "save", "hklm\\sam"], "CRED", "T1003.002"),
        (&["sekurlsa"], "CRED", "T1003.001"),
        (&["procdump", "lsass"], "CRED", "T1003.001"),
        (&[" -enc "], "FILELESS", "T1059.001"),
        (&[" -encodedcommand "], "FILELESS", "T1059.001"),
        (&["frombase64string"], "FILELESS", "T1059.001"),
        (&["downloadstring("], "FILELESS", "T1059.001"),
        (&[" -w hidden"], "HIDDEN", "T1564.003"),
        (&[" -windowstyle hidden"], "HIDDEN", "T1564.003"),
        (&["certutil", "-urlcache"], "STAGER", "T1105"),
        (&["bitsadmin", "/transfer"], "STAGER", "T1105"),
        (&["mshta", "http"], "STAGER", "T1218.005"),
    ];
    for &(needles, tag, mitre) in RULES {
        if needles.iter().all(|n| low.contains(n)) {
            return Some((tag, mitre));
        }
    }
    None
}

/// A flagged running process whose live PEB command line matched a Blue Team rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CmdlineFinding {
    pub pid: u32,
    pub started: u64,
    pub exe: String,
    pub cmdline: String,
    pub tag: &'static str,
    pub mitre: &'static str,
}

/// A Windows defense posture weakness (Defender disabled, Firewall off, dangerous Exclusion, UAC off, hosts hijack).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostureIssue {
    pub tag: &'static str,
    pub mitre: &'static str,
    pub title: String,
    pub detail: String,
    pub risk: Risk,
}

/// A timestamped entry in the live Blue Team security event timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityEvent {
    pub time: String,
    pub risk: Risk,
    pub tag: &'static str,
    pub title: String,
    pub detail: String,
}

/// A flagged running process discovered by the independent full-system security scanner (decoupled from UI top-80/GPU sorting).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessFinding {
    pub pid: u32,
    pub started: u64,
    pub exe: String,
    pub risk: Risk,
    pub tag: &'static str,
    pub mitre: &'static str,
}

/// Redact likely secrets, tokens, passwords, and JWTs from a command line before displaying or storing in the timeline.
pub fn redact_cmdline(cmdline: &str) -> String {
    let mut out = Vec::new();
    let mut mask_next = false;
    for tok in cmdline.split_whitespace() {
        let low = tok.to_ascii_lowercase();
        if mask_next {
            out.push("[REDACTED]".to_string());
            mask_next = false;
            continue;
        }
        if matches!(low.as_str(), "--token" | "-token" | "--password" | "-password" | "--secret" | "--api-key" | "--apikey" | "-p" | "bearer") {
            out.push(tok.to_string());
            mask_next = true;
            continue;
        }
        if let Some((k, _)) = tok.split_once('=') {
            let kl = k.to_ascii_lowercase();
            if kl.contains("token") || kl.contains("pass") || kl.contains("secret") || kl.contains("key") || kl.contains("auth") {
                out.push(format!("{k}=[REDACTED]"));
                continue;
            }
        }
        if tok.starts_with("ghp_") || tok.starts_with("sk-") || tok.starts_with("AIza") || (tok.starts_with("eyJ") && tok.len() > 24 && tok.contains('.')) {
            out.push("[REDACTED]".to_string());
        } else {
            out.push(tok.to_string());
        }
    }
    out.join(" ")
}

/// Generate a safe PowerShell `New-NetFirewallRule` command using strictly literal single-quoted strings
/// (zero variable/subexpression/backtick expansion per PowerShell `about_Quoting_Rules`, and rejects control chars
/// plus PowerShell Unicode single-quote delimiters `U+2018`–`U+201B`).
pub fn firewall_block_cmd(exe: &str) -> Option<String> {
    if !exe.contains(['\\', '/']) || exe.chars().any(|c| c.is_control() || matches!(c, '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}')) {
        return None;
    }
    let escaped = exe.replace('\'', "''");
    let name: String = file_name_lower(exe).chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_' || *c == '-').collect();
    let rule = if name.is_empty() { "SmoothBlock".to_string() } else { format!("SmoothBlock-{name}") };
    Some(format!("New-NetFirewallRule -DisplayName '{rule}' -Direction Outbound -Action Block -Program '{escaped}'"))
}

/// MITRE ATT&CK persistence mechanism category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistenceKind {
    RunOnce,
    StartupFolder,
    IfeoDebugger,
    AppInitDll,
    Winlogon,
}

/// A flagged Windows persistence finding from deep security auditing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersistenceFinding {
    pub kind: PersistenceKind,
    pub mitre: &'static str,
    pub name: String,
    pub target: String,
    pub risk: Risk,
    pub tag: &'static str,
}

/// Evaluate a raw persistence entry and return a finding if it is suspicious.
pub fn evaluate_persistence(kind: PersistenceKind, name: String, target: String, trusted: &[String]) -> Option<PersistenceFinding> {
    let clean = target.trim();
    if clean.is_empty() {
        return None;
    }
    let exe = extract_exe_path(clean);
    if is_trusted(&exe, trusted) {
        return None;
    }
    match kind {
        PersistenceKind::IfeoDebugger => Some(PersistenceFinding { kind, mitre: "T1546.012", name, target: clean.into(), risk: Risk::High, tag: "IFEO" }),
        PersistenceKind::AppInitDll => Some(PersistenceFinding { kind, mitre: "T1546.010", name, target: clean.into(), risk: Risk::High, tag: "APPINIT" }),
        PersistenceKind::Winlogon => {
            let low = clean.to_ascii_lowercase();
            let normal = (name.eq_ignore_ascii_case("Shell") && low == "explorer.exe")
                || (name.eq_ignore_ascii_case("Userinit") && (low == r"c:\windows\system32\userinit.exe," || low == r"c:\windows\system32\userinit.exe"));
            if normal {
                None
            } else {
                Some(PersistenceFinding { kind, mitre: "T1547.004", name, target: clean.into(), risk: Risk::High, tag: "WINLOGON" })
            }
        }
        PersistenceKind::RunOnce | PersistenceKind::StartupFolder => {
            let dummy = StartupItem { name: name.clone(), command: clean.into(), path: exe, scope: StartupScope::User, enabled: true };
            let (risk, tag) = startup_risk(&dummy);
            let tag = tag?;
            Some(PersistenceFinding { kind, mitre: "T1547.001", name, target: clean.into(), risk, tag })
        }
    }
}

/// Pure-Rust FIPS 180-4 SHA-256 hex digest (zero external crates).
pub fn sha256_bytes(data: &[u8]) -> String {
    let mut s = Sha256::new();
    s.update(data);
    s.finalize_hex()
}

/// Cached SHA-256 lookup keyed by `(norm_exe, mtime_nanos)` so repeated trust checks never block the UI thread
/// with redundant disk reads while immediately invalidating if the binary is modified on disk.
pub fn sha256_file_cached(path: &str) -> Option<String> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    type HashCache = HashMap<(String, u128), Option<String>>;
    static HASH_CACHE: OnceLock<Mutex<HashCache>> = OnceLock::new();

    let mtime = std::fs::metadata(path).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let key = (norm_exe(path), mtime);
    let cache = HASH_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(hit) = map.get(&key) {
            return hit.clone();
        }
    }
    let hash = sha256_file(path);
    if let Ok(mut map) = cache.lock() {
        if map.len() >= 512 {
            map.clear();
        }
        map.insert(key, hash.clone());
    }
    hash
}

/// Compute the SHA-256 hex digest of a file on disk (streaming in 64 KiB chunks, hard-capped at 256 MiB during read).
pub fn sha256_file(path: &str) -> Option<String> {
    use std::io::Read;
    const MAX_BYTES: u64 = 256 * 1024 * 1024;
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_BYTES {
            return None;
        }
        h.update(&buf[..n]);
    }
    Some(h.finalize_hex())
}

struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}
impl Sha256 {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    fn new() -> Self {
        Self { h: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19], buf: [0; 64], buf_len: 0, total_len: 0 }
    }
    fn compress(h: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
        for (&k, &wi) in Self::K.iter().zip(&w) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(k).wrapping_add(wi);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, val) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(val);
        }
    }
    fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let blk = self.buf;
                Self::compress(&mut self.h, &blk);
                self.buf_len = 0;
            }
        }
        let (chunks, rem) = data.as_chunks::<64>();
        for chunk in chunks {
            Self::compress(&mut self.h, chunk);
        }
        if !rem.is_empty() {
            self.buf[..rem.len()].copy_from_slice(rem);
            self.buf_len = rem.len();
        }
    }
    fn finalize_hex(mut self) -> String {
        let bits = self.total_len.wrapping_mul(8);
        self.update(&[0x80]);
        if self.buf_len > 56 {
            let pad = [0u8; 64];
            let need = 64 - self.buf_len;
            self.update(&pad[..need]);
        }
        let zeros = 56 - self.buf_len;
        if zeros > 0 {
            let pad = [0u8; 56];
            self.update(&pad[..zeros]);
        }
        self.update(&bits.to_be_bytes());
        let mut out = String::with_capacity(64);
        for word in self.h {
            use std::fmt::Write;
            let _ = write!(&mut out, "{word:08x}");
        }
        out
    }
}

/// Scope of a Windows Startup registry entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupScope {
    User,
    Machine,
}

/// A Windows Startup application entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    pub path: String,
    pub scope: StartupScope,
    pub enabled: bool,
}

/// Extract and sanitize the executable file path from a Windows Run registry command line.
pub fn extract_exe_path(command: &str) -> String {
    let s = command.trim();
    if s.is_empty() {
        return String::new();
    }
    if let Some(rest) = s.strip_prefix('"') {
        let inner = rest.split_once('"').map_or(rest, |(p, _)| p).trim();
        return inner.replace('"', "");
    }
    let low = s.to_ascii_lowercase();
    for ext in [".exe", ".bat", ".cmd", ".vbs", ".ps1", ".lnk"] {
        for (idx, _) in low.match_indices(ext) {
            let end = idx + ext.len();
            if s.len() == end || s.as_bytes().get(end).is_some_and(|b| b.is_ascii_whitespace()) {
                return s[..end].trim().replace('"', "");
            }
        }
    }
    s.split_whitespace().next().unwrap_or("").replace('"', "")
}

/// Security risk audit for a Windows Startup registry entry.
pub fn startup_risk(item: &StartupItem) -> (Risk, Option<&'static str>) {
    if is_suspicious_path(&item.path) {
        return (Risk::High, Some("TEMP"));
    }
    let low_cmd = item.command.to_ascii_lowercase();
    let low_path = item.path.to_ascii_lowercase();
    let script_ext = [".vbs", ".ps1", ".bat", ".cmd", ".hta", ".js"].iter().any(|e| low_path.ends_with(e));
    let encoded_ps = low_cmd.contains(" -enc ") || low_cmd.contains(" -encodedcommand ") || is_lolbin(&item.path);
    if script_ext || encoded_ps {
        return (Risk::Medium, Some("SCRIPT"));
    }
    (Risk::Safe, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_ips_correctly() {
        assert_eq!(classify_ip("127.0.0.1"), Scope::Local);
        assert_eq!(classify_ip("::1"), Scope::Local);
        assert_eq!(classify_ip("0.0.0.0"), Scope::Exposed);
        assert_eq!(classify_ip("::"), Scope::Exposed);
        assert_eq!(classify_ip("192.168.1.5"), Scope::Private);
        assert_eq!(classify_ip("10.0.0.2"), Scope::Private);
        assert_eq!(classify_ip("fe80::1"), Scope::Private);
        assert_eq!(classify_ip("fe80::1%12"), Scope::Private);
        assert_eq!(classify_ip("1.1.1.1"), Scope::External);
        assert_eq!(classify_ip("2606:4700:4700::1111"), Scope::External);
    }

    #[test]
    fn detects_suspicious_paths_and_scores_risk() {
        assert!(is_suspicious_path(r"C:\Users\Alice\AppData\Local\Temp\dropper.exe"));
        assert!(is_suspicious_path(r"C:\Users\Alice\Downloads\tool.exe"));
        assert!(!is_suspicious_path(r"C:\Program Files\App\app.exe"));

        let safe_local = SocketEntry {
            proto: Proto::Tcp,
            local_ip: "127.0.0.1".into(),
            local_port: 3000,
            remote_ip: "0.0.0.0".into(),
            remote_port: 0,
            listening: true,
            state: "LISTEN",
            pid: 100,
            started: 1,
            exe: r"C:\Program Files\Node\node.exe".into(),
            signed: Some(true),
            elevated: false,
        };
        let high_temp = SocketEntry {
            proto: Proto::Tcp,
            local_ip: "192.168.1.5".into(),
            local_port: 54000,
            remote_ip: "45.33.32.156".into(),
            remote_port: 4444,
            listening: false,
            state: "ESTAB",
            pid: 200,
            started: 2,
            exe: r"C:\Users\Alice\AppData\Local\Temp\agent.exe".into(),
            signed: Some(false),
            elevated: false,
        };
        let new_exposed = SocketEntry {
            proto: Proto::Tcp,
            local_ip: "0.0.0.0".into(),
            local_port: 8080,
            remote_ip: "0.0.0.0".into(),
            remote_port: 0,
            listening: true,
            state: "LISTEN",
            pid: 300,
            started: 3,
            exe: r"C:\Program Files\Server\srv.exe".into(),
            signed: Some(true),
            elevated: false,
        };

        let mut base = HashSet::new();
        base.insert(safe_local.key());

        let ranked = evaluate(vec![safe_local, new_exposed, high_temp], Some(&base), r"C:\Windows", true, &[]);
        assert_eq!(ranked[0].entry.pid, 200);
        assert_eq!(ranked[0].risk, Risk::High);
        assert!(ranked[0].suspicious_path && ranked[0].is_new);
        assert_eq!(ranked[0].port_tag, Some("C2?"));

        assert_eq!(ranked[1].entry.pid, 300);
        assert_eq!(ranked[1].risk, Risk::Medium);
        assert!(ranked[1].is_new && ranked[1].scope == Scope::Exposed);

        assert_eq!(ranked[2].entry.pid, 100);
        assert_eq!(ranked[2].risk, Risk::Safe);
    }

    #[test]
    fn detects_masquerading_lolbins_and_startup_risks() {
        assert!(is_masquerading(r"C:\Users\Bob\svchost.exe", r"C:\Windows"));
        assert!(!is_masquerading(r"C:\Windows\System32\svchost.exe", r"C:\Windows"));
        assert!(!is_masquerading("svchost.exe", r"C:\Windows"));

        assert!(is_lolbin(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"));
        assert!(is_lolbin(r"C:\Windows\System32\certutil.exe"));
        assert!(!is_lolbin(r"C:\Program Files\Code\Code.exe"));

        assert_eq!(sensitive_port(3389), Some(("RDP", false)));
        assert_eq!(sensitive_port(4444), Some(("C2?", true)));
        assert_eq!(sensitive_port(443), None);

        assert!(is_suspicious_chain(r"C:\Program Files\Office\WINWORD.EXE", r"C:\Windows\System32\powershell.exe"));
        assert!(is_suspicious_chain(r"C:\Windows\System32\lsass.exe", r"C:\Windows\System32\cmd.exe"));
        assert!(!is_suspicious_chain(r"C:\Windows\explorer.exe", r"C:\Windows\System32\cmd.exe"));

        let fake_sock = SocketEntry {
            proto: Proto::Tcp,
            local_ip: "127.0.0.1".into(),
            local_port: 8888,
            remote_ip: String::new(),
            remote_port: 0,
            listening: true,
            state: "LISTEN",
            pid: 500,
            started: 5,
            exe: r"C:\Users\Public\lsass.exe".into(),
            signed: Some(false),
            elevated: true,
        };
        let res = evaluate(vec![fake_sock.clone()], None, r"C:\Windows", true, &[]);
        assert_eq!(res[0].risk, Risk::High);
        assert_eq!(res[0].badge(), Some("FAKE"));
        let trusted = evaluate(vec![fake_sock], None, r"C:\Windows", true, &[r"c:\users\public\lsass.exe".into()]);
        assert_eq!(trusted[0].risk, Risk::Safe);

        assert!(evaluate_persistence(PersistenceKind::IfeoDebugger, "sethc.exe".into(), r"C:\Windows\System32\cmd.exe".into(), &[]).is_some());
        assert!(evaluate_persistence(PersistenceKind::Winlogon, "Shell".into(), "explorer.exe".into(), &[]).is_none());
        assert!(evaluate_persistence(PersistenceKind::Winlogon, "Shell".into(), "explorer.exe, evil.exe".into(), &[]).is_some());

        assert_eq!(sha256_bytes(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_bytes(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");

        assert_eq!(is_tunnel_or_rmm(r"C:\Tools\ngrok.exe"), Some("TUNNEL"));
        assert_eq!(is_tunnel_or_rmm(r"C:\Program Files\AnyDesk\AnyDesk.exe"), Some("RMM"));
        assert_eq!(is_tunnel_or_rmm(r"C:\Program Files\Code\Code.exe"), None);

        assert_eq!(analyze_cmdline("powershell.exe -w hidden -enc SQBFAFgA"), Some(("FILELESS", "T1059.001")));
        assert_eq!(analyze_cmdline("vssadmin.exe delete shadows /all /quiet"), Some(("RANSOM", "T1490")));
        assert_eq!(analyze_cmdline("notepad.exe readme.txt"), None);

        let sys_smb = SocketEntry {
            proto: Proto::Tcp,
            local_ip: "0.0.0.0".into(),
            local_port: 445,
            remote_ip: String::new(),
            remote_port: 0,
            listening: true,
            state: "LISTEN",
            pid: 4,
            started: 0,
            exe: "System".into(),
            signed: None,
            elevated: false,
        };
        let eval_smb = evaluate(vec![sys_smb], None, r"C:\Windows", true, &[]);
        assert_eq!(eval_smb[0].risk, Risk::Safe);

        let cmd = firewall_block_cmd(r"C:\Users\A\Temp\it's $(calc).exe").unwrap();
        assert!(cmd.starts_with("New-NetFirewallRule -DisplayName 'SmoothBlock-"));
        assert!(cmd.contains("-Program 'C:\\Users\\A\\Temp\\it''s $(calc).exe'"));
        assert!(firewall_block_cmd("C:\\evil\ncalc.exe").is_none());
        assert!(firewall_block_cmd("C:\\Users\\A\\evil\u{2019};calc.exe").is_none());
        assert!(!can_trust(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"));
        assert!(!can_trust(r"C:\Windows\System32\vssadmin.exe"));
        assert!(can_trust(r"C:\Tools\xray.exe"));
        let entry = trust_entry(r"C:\Tools\xray.exe", &"a".repeat(64)).unwrap();
        assert!(is_trusted_with_hash(r"C:\Tools\xray.exe", Some(&"a".repeat(64)), std::slice::from_ref(&entry)));
        assert!(!is_trusted_with_hash(r"C:\Tools\xray.exe", Some(&"b".repeat(64)), &[entry]));
        let redacted = redact_cmdline("tool.exe --token secret123 api_key=xyz999 ghp_abcdef123456");
        assert!(!redacted.contains("secret123") && !redacted.contains("xyz999") && !redacted.contains("ghp_abcdef123456"));

        let temp_startup = StartupItem {
            name: "Updater".into(),
            command: r"C:\Users\A\AppData\Local\Temp\upd.exe".into(),
            path: r"C:\Users\A\AppData\Local\Temp\upd.exe".into(),
            scope: StartupScope::User,
            enabled: true,
        };
        assert_eq!(startup_risk(&temp_startup), (Risk::High, Some("TEMP")));

        let ps_startup = StartupItem {
            name: "Task".into(),
            command: r"powershell.exe -enc SQBFAFgA".into(),
            path: r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe".into(),
            scope: StartupScope::User,
            enabled: true,
        };
        assert_eq!(startup_risk(&ps_startup), (Risk::Medium, Some("SCRIPT")));
    }

    #[test]
    fn classifies_processes_and_startup_commands() {
        assert_eq!(classify_process(r"C:\Windows\System32\svchost.exe", false, r"C:\Windows"), ProcGroup::System);
        assert_eq!(classify_process(r"C:\WindowsApps\MyApp\app.exe", false, r"C:\Windows"), ProcGroup::Background);
        assert_eq!(classify_process(r"C:\Program Files\Code\Code.exe", true, r"C:\Windows"), ProcGroup::Apps);
        assert_eq!(classify_process(r"C:\Program Files\Discord\Discord.exe", false, r"C:\Windows"), ProcGroup::Background);

        assert_eq!(extract_exe_path(r#""C:\Program Files\App\app.exe" --silent"#), r"C:\Program Files\App\app.exe");
        assert_eq!(extract_exe_path(r"C:\Program Files\App\app.exe /background"), r"C:\Program Files\App\app.exe");
        assert_eq!(extract_exe_path(r"C:\Program Files\my.exe.dir\app.exe /bg"), r"C:\Program Files\my.exe.dir\app.exe");
        assert_eq!(extract_exe_path(r#""C:\Program Files\App\unclosed.exe"#), r"C:\Program Files\App\unclosed.exe");
    }
}
