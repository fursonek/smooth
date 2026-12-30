//! Live TCP/UDP port & socket snapshot, TOCTOU-safe single-PID termination, and Windows Startup entries.
use crate::util;
use smooth_core::security::{
    analyze_cmdline, evaluate_persistence, extract_exe_path, is_lolbin, is_masquerading, is_suspicious_chain, is_suspicious_path, is_trusted, redact_cmdline, CmdlineFinding, PersistenceFinding,
    PersistenceKind, PostureIssue, ProcessFinding, Proto, Risk, SocketEntry, StartupItem, StartupScope,
};
use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::{Mutex, OnceLock};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS, HANDLE, HWND, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, MIB_UDP6ROW_OWNER_PID, MIB_UDP6TABLE_OWNER_PID,
    MIB_UDPROW_OWNER_PID, MIB_UDPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Security::WinTrust::{
    WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_DATA_PROVIDER_FLAGS, WINTRUST_DATA_UICONTEXT, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
    WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryInfoKeyW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, IsProcessCritical, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE, PROCESS_VM_READ,
};

const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;
/// Hard ceiling on Win32 table allocations to guard against malformed size responses.
const MAX_TABLE_BYTES: usize = 16 * 1024 * 1024;
/// Hard ceiling on registry value buffers when enumerating Run keys.
const MAX_REG_BYTES: usize = 64 * 1024;
const RUN_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

fn tcp_state(state: u32) -> (&'static str, bool) {
    match state {
        2 => ("LISTEN", true),
        3 => ("SYN_SENT", false),
        4 => ("SYN_RCVD", false),
        5 => ("ESTAB", false),
        6 => ("FIN_WAIT1", false),
        7 => ("FIN_WAIT2", false),
        8 => ("CLOSE_WAIT", false),
        9 => ("CLOSING", false),
        10 => ("LAST_ACK", false),
        11 => ("TIME_WAIT", false),
        _ => ("CLOSED", false),
    }
}

fn decode_port(raw: u32) -> u16 {
    u16::from_be((raw & 0xFFFF) as u16)
}

fn query_image_and_started(handle: HANDLE) -> (String, u64) {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let exe =
        if unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_FORMAT(0), PWSTR(buf.as_mut_ptr()), &mut len) }.is_ok() { String::from_utf16_lossy(&buf[..len as usize]) } else { String::new() };
    let (mut c, mut e, mut k, mut u) = Default::default();
    let started = if unsafe { GetProcessTimes(handle, &mut c, &mut e, &mut k, &mut u) }.is_ok() { ((c.dwHighDateTime as u64) << 32) | (c.dwLowDateTime as u64) } else { 0 };
    (exe, started)
}

fn handle_elevated(handle: HANDLE) -> bool {
    let mut tok = HANDLE::default();
    if unsafe { OpenProcessToken(handle, TOKEN_QUERY, &mut tok) }.is_err() {
        return false;
    }
    let mut elev = TOKEN_ELEVATION::default();
    let mut needed = 0u32;
    let ok = unsafe { GetTokenInformation(tok, TokenElevation, Some(&mut elev as *mut _ as *mut _), size_of::<TOKEN_ELEVATION>() as u32, &mut needed) }.is_ok();
    let _ = unsafe { CloseHandle(tok) };
    ok && elev.TokenIsElevated != 0
}

/// Whether a process is running with an elevated (Administrator) token.
pub fn is_elevated_pid(pid: u32) -> bool {
    if pid == 0 || pid == 4 {
        return false;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let elev = handle_elevated(h);
        let _ = CloseHandle(h);
        elev
    }
}

type SigCache = HashMap<(String, u128), Option<bool>>;
static SIG_CACHE: OnceLock<Mutex<SigCache>> = OnceLock::new();

fn file_mtime(path: &str) -> Option<u128> {
    std::fs::metadata(path).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_nanos())
}

/// Fast, non-blocking lookup of cached Authenticode signature verification status for UI rendering.
/// Checks the current nanosecond mtime so a modified binary on disk never returns a stale cached result.
pub fn is_signed_cached(path: &str) -> Option<bool> {
    if !path.contains(['\\', '/']) {
        return None;
    }
    let mtime = file_mtime(path)?;
    let key = (path.to_ascii_lowercase(), mtime);
    let map = SIG_CACHE.get()?.try_lock().ok()?;
    map.get(&key).copied().flatten()
}

/// Verify a Windows executable's Authenticode digital signature offline (no network CRL/OCSP), cached by `(path, mtime_nanos)`.
/// Distinguishes definite unsigned/untrusted errors (`Some(false)`) from IO/access errors (`None`).
pub fn is_signed(path: &str) -> Option<bool> {
    if !path.contains(['\\', '/']) {
        return None;
    }
    let mtime = file_mtime(path)?;
    let key = (path.to_ascii_lowercase(), mtime);
    let cache = SIG_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(&v) = map.get(&key) {
            return v;
        }
    }

    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut file_info = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(wide.as_ptr()), hFile: HANDLE::default(), pgKnownSubject: std::ptr::null_mut() };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        pPolicyCallbackData: std::ptr::null_mut(),
        pSIPClientData: std::ptr::null_mut(),
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file_info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        hWVTStateData: HANDLE::default(),
        pwszURLReference: PWSTR::null(),
        dwProvFlags: WINTRUST_DATA_PROVIDER_FLAGS(WTD_CACHE_ONLY_URL_RETRIEVAL.0),
        dwUIContext: WINTRUST_DATA_UICONTEXT(0),
        pSignatureSettings: std::ptr::null_mut(),
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let status = unsafe { WinVerifyTrust(HWND::default(), &mut action, &mut data as *mut _ as *mut _) };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    let _ = unsafe { WinVerifyTrust(HWND::default(), &mut action, &mut data as *mut _ as *mut _) };

    // Official Microsoft WinVerifyTrust status codes:
    // 0 = ERROR_SUCCESS
    // 0x800B0100 = TRUST_E_NOSIGNATURE, 0x800B0111 = TRUST_E_EXPLICIT_DISTRUST,
    // 0x800B0004 = TRUST_E_SUBJECT_NOT_TRUSTED, 0x80096010 = TRUST_E_BAD_DIGEST,
    // 0x800B0101 = CERT_E_EXPIRED, 0x800B0109 = CERT_E_UNTRUSTEDROOT.
    let result = match status as u32 {
        0 => Some(true),
        0x800B_0100 | 0x800B_0111 | 0x800B_0004 | 0x8009_6010 | 0x800B_0101 | 0x800B_0109 => Some(false),
        _ => None,
    };

    if let Ok(mut map) = cache.lock() {
        if map.len() >= 512 {
            map.clear();
        }
        map.insert(key, result);
    }
    result
}

fn process_identity(pid: u32) -> (String, u64, bool) {
    if pid == 0 {
        return ("Idle".into(), 0, false);
    }
    if pid == 4 {
        return ("System".into(), 0, false);
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (String::new(), 0, false);
        };
        let (exe, started) = query_image_and_started(h);
        let elevated = handle_elevated(h);
        let _ = CloseHandle(h);
        (exe, started, elevated)
    }
}

fn query_table(mut fetch: impl FnMut(*mut u8, &mut u32) -> u32) -> Option<Vec<u8>> {
    let mut size = 0u32;
    let first = fetch(std::ptr::null_mut(), &mut size);
    if first != ERROR_INSUFFICIENT_BUFFER.0 && first != NO_ERROR.0 {
        return None;
    }
    for _ in 0..4 {
        let alloc = (size as usize).min(MAX_TABLE_BYTES);
        if alloc == 0 {
            return None;
        }
        let mut buf = vec![0u8; alloc];
        let mut len = alloc as u32;
        let rc = fetch(buf.as_mut_ptr(), &mut len);
        if rc == NO_ERROR.0 {
            buf.truncate((len as usize).min(buf.len()));
            return Some(buf);
        }
        if rc == ERROR_INSUFFICIENT_BUFFER.0 && (len as usize) <= MAX_TABLE_BYTES {
            size = len.saturating_add(4096);
            continue;
        }
        break;
    }
    None
}

/// Safely read a Win32 `[dwNumEntries, table[..]]` buffer with strict bounds checking and unaligned reads.
fn parse_rows<T: Copy>(buf: &[u8], table_offset: usize) -> Vec<T> {
    if buf.len() < 4 || table_offset > buf.len() {
        return vec![];
    }
    let count = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    let row_size = size_of::<T>();
    if row_size == 0 {
        return vec![];
    }
    let avail = (buf.len() - table_offset) / row_size;
    let n = count.min(avail);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let off = table_offset + i * row_size;
        // SAFETY: `off + row_size <= buf.len()` is guaranteed by `i < avail`.
        let row = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off) as *const T) };
        out.push(row);
    }
    out
}

/// Collect all active TCP & UDP sockets (IPv4 and IPv6) mapped to owning process paths, creation timestamps,
/// optional Authenticode signature status, and elevation state.
pub fn sockets(verify_signatures: bool) -> Vec<SocketEntry> {
    let mut id_cache: HashMap<u32, (String, u64, bool, Option<bool>)> = HashMap::new();
    let mut resolve = |pid: u32| -> (String, u64, bool, Option<bool>) {
        id_cache
            .entry(pid)
            .or_insert_with(|| {
                let (exe, started, elevated) = process_identity(pid);
                let signed = if verify_signatures { is_signed(&exe) } else { None };
                (exe, started, elevated, signed)
            })
            .clone()
    };

    let mut out = Vec::new();

    // TCP IPv4
    if let Some(buf) = query_table(|ptr, len| unsafe { GetExtendedTcpTable(Some(ptr as _), len, false, AF_INET, TCP_TABLE_OWNER_PID_ALL, 0) }) {
        let offset = std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table);
        for row in parse_rows::<MIB_TCPROW_OWNER_PID>(&buf, offset) {
            let (state, listening) = tcp_state(row.dwState);
            if state == "CLOSED" {
                continue;
            }
            let local_ip = Ipv4Addr::from(u32::from_be(row.dwLocalAddr)).to_string();
            let remote_ip = if listening { String::new() } else { Ipv4Addr::from(u32::from_be(row.dwRemoteAddr)).to_string() };
            let local_port = decode_port(row.dwLocalPort);
            let remote_port = if listening { 0 } else { decode_port(row.dwRemotePort) };
            let pid = row.dwOwningPid;
            let (exe, started, elevated, signed) = resolve(pid);
            out.push(SocketEntry { proto: Proto::Tcp, local_ip, local_port, remote_ip, remote_port, listening, state, pid, started, exe, signed, elevated });
        }
    }

    // TCP IPv6
    if let Some(buf) = query_table(|ptr, len| unsafe { GetExtendedTcpTable(Some(ptr as _), len, false, AF_INET6, TCP_TABLE_OWNER_PID_ALL, 0) }) {
        let offset = std::mem::offset_of!(MIB_TCP6TABLE_OWNER_PID, table);
        for row in parse_rows::<MIB_TCP6ROW_OWNER_PID>(&buf, offset) {
            let (state, listening) = tcp_state(row.dwState);
            if state == "CLOSED" {
                continue;
            }
            let local_ip = Ipv6Addr::from(row.ucLocalAddr).to_string();
            let remote_ip = if listening { String::new() } else { Ipv6Addr::from(row.ucRemoteAddr).to_string() };
            let local_port = decode_port(row.dwLocalPort);
            let remote_port = if listening { 0 } else { decode_port(row.dwRemotePort) };
            let pid = row.dwOwningPid;
            let (exe, started, elevated, signed) = resolve(pid);
            out.push(SocketEntry { proto: Proto::Tcp, local_ip, local_port, remote_ip, remote_port, listening, state, pid, started, exe, signed, elevated });
        }
    }

    // UDP IPv4
    if let Some(buf) = query_table(|ptr, len| unsafe { GetExtendedUdpTable(Some(ptr as _), len, false, AF_INET, UDP_TABLE_OWNER_PID, 0) }) {
        let offset = std::mem::offset_of!(MIB_UDPTABLE_OWNER_PID, table);
        for row in parse_rows::<MIB_UDPROW_OWNER_PID>(&buf, offset) {
            let local_ip = Ipv4Addr::from(u32::from_be(row.dwLocalAddr)).to_string();
            let local_port = decode_port(row.dwLocalPort);
            let pid = row.dwOwningPid;
            let (exe, started, elevated, signed) = resolve(pid);
            out.push(SocketEntry { proto: Proto::Udp, local_ip, local_port, remote_ip: String::new(), remote_port: 0, listening: true, state: "UDP", pid, started, exe, signed, elevated });
        }
    }

    // UDP IPv6
    if let Some(buf) = query_table(|ptr, len| unsafe { GetExtendedUdpTable(Some(ptr as _), len, false, AF_INET6, UDP_TABLE_OWNER_PID, 0) }) {
        let offset = std::mem::offset_of!(MIB_UDP6TABLE_OWNER_PID, table);
        for row in parse_rows::<MIB_UDP6ROW_OWNER_PID>(&buf, offset) {
            let local_ip = Ipv6Addr::from(row.ucLocalAddr).to_string();
            let local_port = decode_port(row.dwLocalPort);
            let pid = row.dwOwningPid;
            let (exe, started, elevated, signed) = resolve(pid);
            out.push(SocketEntry { proto: Proto::Udp, local_ip, local_port, remote_ip: String::new(), remote_port: 0, listening: true, state: "UDP", pid, started, exe, signed, elevated });
        }
    }

    out
}

/// Whether a single PID is safe to offer "End task" for (refuses kernel, Explorer, Smooth itself, and non-temp Windows system binaries).
pub fn may_end_pid(pid: u32, exe: &str) -> bool {
    if pid == 0 || pid == 4 || pid == std::process::id() || crate::wins::is_shell(pid) {
        return false;
    }
    let own = std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned();
    let win = crate::util::explorer();
    let win_dir = win.trim_end_matches("explorer.exe").trim_end_matches('\\').to_ascii_lowercase();
    let low = exe.to_ascii_lowercase();
    if low.is_empty() || low.eq_ignore_ascii_case(&own) {
        return false;
    }
    let in_win = win_dir.len() >= 3 && (low == win_dir || low.starts_with(&format!("{win_dir}\\")));
    !in_win || is_suspicious_path(exe)
}

/// Safely terminate a single non-critical process by PID, verifying image path, non-zero start timestamp,
/// and `IsProcessCritical` on the **same** process handle to prevent PID-reuse TOCTOU races.
pub fn end_pid(pid: u32, expected_started: u64) -> bool {
    if pid == 0 || pid == 4 || expected_started == 0 || pid == std::process::id() || crate::wins::is_shell(pid) {
        return false;
    }
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let (exe, started) = query_image_and_started(p);
        let matches_start = started != 0 && started == expected_started;
        let mut critical = BOOL(1);
        let ok = matches_start && may_end_pid(pid, &exe) && IsProcessCritical(p, &mut critical).is_ok() && !critical.as_bool() && TerminateProcess(p, 1).is_ok();
        let _ = CloseHandle(p);
        ok
    }
}

fn read_run_key(root: HKEY, scope: StartupScope) -> Vec<StartupItem> {
    let mut out = Vec::new();
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, &HSTRING::from(RUN_PATH), Some(0), KEY_READ, &mut hkey) }.is_err() {
        return out;
    }
    let (mut max_name, mut max_data) = (256u32, 4096u32);
    let _ = unsafe { RegQueryInfoKeyW(hkey, None, None, None, None, None, None, None, Some(&mut max_name), Some(&mut max_data), None, None) };
    let name_cap = ((max_name as usize) + 1).clamp(256, MAX_REG_BYTES / 2);
    let data_cap = (max_data as usize).clamp(4096, MAX_REG_BYTES);
    let mut name_buf = vec![0u16; name_cap];
    let mut data_buf = vec![0u8; data_cap];
    let mut idx = 0u32;
    loop {
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut kind = 0u32;
        let rc = unsafe { RegEnumValueW(hkey, idx, Some(PWSTR(name_buf.as_mut_ptr())), &mut name_len, None, Some(&mut kind), Some(data_buf.as_mut_ptr()), Some(&mut data_len)) };
        if rc == ERROR_NO_MORE_ITEMS {
            break;
        }
        idx += 1;
        if rc.is_err() {
            continue;
        }
        let vt = REG_VALUE_TYPE(kind);
        if vt != REG_SZ && vt != REG_EXPAND_SZ {
            continue;
        }
        let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let raw = &data_buf[..(data_len as usize).min(data_buf.len())];
        let words: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&w| w != 0).collect();
        let command = String::from_utf16_lossy(&words);
        let path = extract_exe_path(&command);
        let disabled = util::reg_bytes(root, APPROVED_PATH, &name).is_some_and(|b| b.first().is_some_and(|v| v & 1 != 0));
        out.push(StartupItem { name, command, path, scope, enabled: !disabled });
    }
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    out
}

/// Enumerate Windows Startup entries from both HKCU and HKLM Run keys.
pub fn startup_items() -> Vec<StartupItem> {
    let mut all = read_run_key(HKEY_CURRENT_USER, StartupScope::User);
    all.extend(read_run_key(HKEY_LOCAL_MACHINE, StartupScope::Machine));
    all.sort_by_key(|a| a.name.to_ascii_lowercase());
    all
}

/// Safely suspend or resume a single non-critical process by PID (Blue Team containment)
/// with same-handle `may_end_pid`, non-zero `expected_started`, and `IsProcessCritical` checks.
pub fn suspend_pid(pid: u32, expected_started: u64, suspend: bool) -> bool {
    if pid == 0 || pid == 4 || expected_started == 0 || pid == std::process::id() || crate::wins::is_shell(pid) {
        return false;
    }
    windows_core::link!("ntdll.dll" "system" fn NtSuspendProcess(h: HANDLE) -> i32);
    windows_core::link!("ntdll.dll" "system" fn NtResumeProcess(h: HANDLE) -> i32);
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SUSPEND_RESUME | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let (exe, started) = query_image_and_started(p);
        let matches_start = started != 0 && started == expected_started;
        let mut critical = BOOL(1);
        let ok = matches_start && may_end_pid(pid, &exe) && IsProcessCritical(p, &mut critical).is_ok() && !critical.as_bool() && (if suspend { NtSuspendProcess(p) } else { NtResumeProcess(p) }) >= 0;
        let _ = CloseHandle(p);
        ok
    }
}

/// Read the live command line of a 64-bit process from its PEB (capped at 4096 UTF-16 chars).
fn read_cmdline(pid: u32) -> Option<(String, u64, String)> {
    #[repr(C)]
    #[derive(Default)]
    struct Pbi {
        exit_status: isize,
        peb_base: usize,
        affinity: usize,
        base_prio: isize,
        unique_pid: usize,
        inherited_pid: usize,
    }
    #[repr(C)]
    #[derive(Default)]
    struct UnicodeStr {
        len: u16,
        max_len: u16,
        _pad: u32,
        buf: usize,
    }
    windows_core::link!("ntdll.dll" "system" fn NtQueryInformationProcess(h: HANDLE, cls: u32, info: *mut Pbi, len: u32, ret: *mut u32) -> i32);
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
        let (exe, started) = query_image_and_started(h);
        let mut pbi = Pbi::default();
        let mut ret = 0u32;
        if NtQueryInformationProcess(h, 0, &mut pbi, size_of::<Pbi>() as u32, &mut ret) < 0 || pbi.peb_base == 0 {
            let _ = CloseHandle(h);
            return None;
        }
        // x64 PEB + 0x20 = ProcessParameters; RTL_USER_PROCESS_PARAMETERS + 0x70 = CommandLine (UNICODE_STRING)
        let mut params_ptr = 0usize;
        let mut read = 0usize;
        let ok_p = ReadProcessMemory(h, (pbi.peb_base + 0x20) as *const _, &mut params_ptr as *mut _ as *mut _, size_of::<usize>(), Some(&mut read)).is_ok() && params_ptr != 0;
        let mut us = UnicodeStr::default();
        let ok_u = ok_p && ReadProcessMemory(h, (params_ptr + 0x70) as *const _, &mut us as *mut _ as *mut _, size_of::<UnicodeStr>(), Some(&mut read)).is_ok() && us.buf != 0 && us.len > 0;
        let cmd = if ok_u {
            let chars = ((us.len as usize) / 2).min(4096);
            let mut wbuf = vec![0u16; chars];
            if ReadProcessMemory(h, us.buf as *const _, wbuf.as_mut_ptr() as *mut _, chars * 2, Some(&mut read)).is_ok() {
                let got = (read / 2).min(chars);
                Some(String::from_utf16_lossy(&wbuf[..got]))
            } else {
                None
            }
        } else {
            None
        };
        let _ = CloseHandle(h);
        cmd.map(|c| (exe, started, c))
    }
}

/// Scan running script interpreters, LOLBins, and high-risk system utilities for fileless/malicious command lines.
pub fn scan_cmdlines(trusted: &[String]) -> Vec<CmdlineFinding> {
    let mut findings = Vec::new();
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return findings;
    };
    let mut pe = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut ok = unsafe { Process32FirstW(snap, &mut pe) }.is_ok();
    while ok {
        let pid = pe.th32ProcessID;
        if pid > 4 && pid != std::process::id() {
            let end = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
            let name = String::from_utf16_lossy(&pe.szExeFile[..end]);
            let low = name.to_ascii_lowercase();
            let interesting = is_lolbin(&low)
                || matches!(low.as_str(), "vssadmin.exe" | "wbadmin.exe" | "bcdedit.exe" | "wevtutil.exe" | "reg.exe" | "procdump.exe" | "procdump64.exe" | "python.exe" | "pythonw.exe");
            if interesting {
                if let Some((exe, started, cmdline)) = read_cmdline(pid) {
                    if !is_trusted(&exe, trusted) {
                        if let Some((tag, mitre)) = analyze_cmdline(&cmdline) {
                            findings.push(CmdlineFinding { pid, started, exe, cmdline: redact_cmdline(&cmdline), tag, mitre });
                        }
                    }
                }
            }
        }
        ok = unsafe { Process32NextW(snap, &mut pe) }.is_ok();
    }
    unsafe {
        let _ = CloseHandle(snap);
    }
    findings
}

/// Independent full-system process security scan (decoupled from UI top-80/GPU sorting).
/// Inspects every live OS process for Masquerading (`FAKE`), suspicious parent-child chains (`CHAIN`), and drop-folder execution (`TEMP`).
pub fn scan_processes(trusted: &[String]) -> Vec<ProcessFinding> {
    let mut raw: Vec<(u32, u32, String, u64)> = Vec::new();
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return vec![];
    };
    let mut pe = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut ok = unsafe { Process32FirstW(snap, &mut pe) }.is_ok();
    while ok {
        let pid = pe.th32ProcessID;
        if pid > 4 {
            let (exe, started, _) = process_identity(pid);
            if !exe.is_empty() {
                raw.push((pid, pe.th32ParentProcessID, exe, started));
            }
        }
        ok = unsafe { Process32NextW(snap, &mut pe) }.is_ok();
    }
    unsafe {
        let _ = CloseHandle(snap);
    }

    let by_pid: HashMap<u32, (&str, u64)> = raw.iter().map(|(pid, _, exe, started)| (*pid, (exe.as_str(), *started))).collect();
    let win_dir = util::explorer().trim_end_matches("explorer.exe").to_string();
    let mut findings = Vec::new();

    for (pid, ppid, exe, started) in &raw {
        if is_trusted(exe, trusted) {
            continue;
        }
        if is_masquerading(exe, &win_dir) {
            findings.push(ProcessFinding { pid: *pid, started: *started, exe: exe.clone(), risk: Risk::High, tag: "FAKE", mitre: "T1036.005" });
        } else if let Some(&(pexe, pstart)) = by_pid.get(ppid) {
            if pstart != 0 && *started != 0 && pstart <= *started && is_suspicious_chain(pexe, exe) {
                findings.push(ProcessFinding { pid: *pid, started: *started, exe: exe.clone(), risk: Risk::High, tag: "CHAIN", mitre: "T1059" });
            } else if is_suspicious_path(exe) {
                findings.push(ProcessFinding { pid: *pid, started: *started, exe: exe.clone(), risk: Risk::Medium, tag: "TEMP", mitre: "T1036" });
            }
        } else if is_suspicious_path(exe) {
            findings.push(ProcessFinding { pid: *pid, started: *started, exe: exe.clone(), risk: Risk::Medium, tag: "TEMP", mitre: "T1036" });
        }
    }

    findings.sort_by(|a, b| b.risk.cmp(&a.risk).then_with(|| a.pid.cmp(&b.pid)));
    findings
}

/// Enumerate all registry value names under a key regardless of value type (needed for Defender `REG_DWORD` exclusions).
fn read_value_names(root: HKEY, subkey: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, &HSTRING::from(subkey), Some(0), KEY_READ, &mut hkey) }.is_err() {
        return out;
    }
    let mut max_name = 256u32;
    let _ = unsafe { RegQueryInfoKeyW(hkey, None, None, None, None, None, None, None, Some(&mut max_name), None, None, None) };
    let mut name_buf = vec![0u16; ((max_name as usize) + 1).clamp(256, MAX_REG_BYTES / 2)];
    let mut idx = 0u32;
    loop {
        let mut name_len = name_buf.len() as u32;
        let rc = unsafe { RegEnumValueW(hkey, idx, Some(PWSTR(name_buf.as_mut_ptr())), &mut name_len, None, None, None, None) };
        if rc == ERROR_NO_MORE_ITEMS {
            break;
        }
        idx += 1;
        if rc.is_ok() && name_len > 0 {
            out.push(String::from_utf16_lossy(&name_buf[..name_len as usize]));
        }
    }
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    out
}

/// Audit Windows endpoint defense posture (Defender Real-Time, dangerous Exclusions incl. REG_DWORD & Policy, Firewall, UAC, hosts file).
pub fn posture_issues() -> Vec<PostureIssue> {
    let mut out = Vec::new();

    // 1. Windows Defender Real-Time Protection (local + Group Policy)
    for key in [r"SOFTWARE\Microsoft\Windows Defender\Real-Time Protection", r"SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection"] {
        if util::reg_u32(HKEY_LOCAL_MACHINE, key, "DisableRealtimeMonitoring") == Some(1) {
            out.push(PostureIssue { tag: "DEFENDER", mitre: "T1562.001", title: "Windows Defender Real-Time".into(), detail: "DisableRealtimeMonitoring = 1".into(), risk: Risk::High });
            break;
        }
    }

    // 2. Dangerous Defender Exclusions (reads ALL value types including REG_DWORD from both local & Policy keys)
    let mut seen_ex = std::collections::HashSet::new();
    for key in [r"SOFTWARE\Microsoft\Windows Defender\Exclusions\Paths", r"SOFTWARE\Policies\Microsoft\Windows Defender\Exclusions\Paths"] {
        for path in read_value_names(HKEY_LOCAL_MACHINE, key) {
            let low = path.replace('/', "\\").to_ascii_lowercase();
            let risky = low.len() <= 3 || low.contains("\\temp") || low.contains("\\downloads") || low.contains("\\users\\public") || low.contains("\\appdata");
            if risky && seen_ex.insert(low) {
                out.push(PostureIssue { tag: "EXCLUSION", mitre: "T1562.001", title: "Defender Exclusion".into(), detail: path, risk: Risk::High });
            }
        }
    }

    // 3. Windows Firewall Profiles
    const FW_PROFILES: &[(&str, &str)] = &[
        ("Domain", r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\DomainProfile"),
        ("Private", r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\StandardProfile"),
        ("Public", r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\PublicProfile"),
    ];
    for &(label, key) in FW_PROFILES {
        if util::reg_u32(HKEY_LOCAL_MACHINE, key, "EnableFirewall") == Some(0) {
            out.push(PostureIssue { tag: "FIREWALL", mitre: "T1562.004", title: format!("Windows Firewall ({label})"), detail: "EnableFirewall = 0".into(), risk: Risk::High });
        }
    }

    // 4. UAC disabled
    const UAC_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
    if util::reg_u32(HKEY_LOCAL_MACHINE, UAC_KEY, "EnableLUA") == Some(0) {
        out.push(PostureIssue { tag: "UAC", mitre: "T1548.002", title: "User Account Control (UAC)".into(), detail: "EnableLUA = 0".into(), risk: Risk::High });
    }

    // 5. Hosts file non-loopback redirects
    let hosts_path = format!(r"{}\System32\drivers\etc\hosts", util::explorer().trim_end_matches("explorer.exe").trim_end_matches('\\'));
    if let Ok(text) = std::fs::read_to_string(&hosts_path) {
        let mut custom = 0usize;
        let mut sample = String::new();
        for line in text.lines() {
            let trimmed = line.split('#').next().unwrap_or("").trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut parts = trimmed.split_whitespace();
            let Some(ip) = parts.next() else { continue };
            let Some(host) = parts.next() else { continue };
            if ip != "127.0.0.1" && ip != "::1" && ip != "0.0.0.0" {
                custom += 1;
                if sample.is_empty() {
                    sample = format!("{host} → {ip}");
                }
            }
        }
        if custom > 0 {
            out.push(PostureIssue { tag: "HOSTS", mitre: "T1565.001", title: format!("hosts ({custom})"), detail: sample, risk: Risk::Medium });
        }
    }

    out
}

/// Enable or disable a current-user (`HKCU`) startup entry via `StartupApproved\Run` without deleting its Run key.
pub fn set_startup_enabled(name: &str, enabled: bool) -> bool {
    if name.trim().is_empty() || util::reg_text(HKEY_CURRENT_USER, RUN_PATH, name).is_none() {
        return false;
    }
    let mut blob = [0u8; 12];
    blob[0] = if enabled { 0x02 } else { 0x03 };
    util::reg_set_bytes(HKEY_CURRENT_USER, APPROVED_PATH, name, &blob).is_ok()
}

fn read_string_values(root: HKEY, subkey: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, &HSTRING::from(subkey), Some(0), KEY_READ, &mut hkey) }.is_err() {
        return out;
    }
    let (mut max_name, mut max_data) = (256u32, 4096u32);
    let _ = unsafe { RegQueryInfoKeyW(hkey, None, None, None, None, None, None, None, Some(&mut max_name), Some(&mut max_data), None, None) };
    let mut name_buf = vec![0u16; ((max_name as usize) + 1).clamp(256, MAX_REG_BYTES / 2)];
    let mut data_buf = vec![0u8; (max_data as usize).clamp(4096, MAX_REG_BYTES)];
    let mut idx = 0u32;
    loop {
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut kind = 0u32;
        let rc = unsafe { RegEnumValueW(hkey, idx, Some(PWSTR(name_buf.as_mut_ptr())), &mut name_len, None, Some(&mut kind), Some(data_buf.as_mut_ptr()), Some(&mut data_len)) };
        if rc == ERROR_NO_MORE_ITEMS {
            break;
        }
        idx += 1;
        if rc.is_err() {
            continue;
        }
        let vt = REG_VALUE_TYPE(kind);
        if vt != REG_SZ && vt != REG_EXPAND_SZ {
            continue;
        }
        let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let raw = &data_buf[..(data_len as usize).min(data_buf.len())];
        let words: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&w| w != 0).collect();
        out.push((name, String::from_utf16_lossy(&words)));
    }
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    out
}

/// Deep MITRE ATT&CK persistence audit: RunOnce, Startup folders, IFEO Debugger hijacks, AppInit_DLLs, and Winlogon.
pub fn persistence_findings(trusted: &[String]) -> Vec<PersistenceFinding> {
    let mut findings = Vec::new();

    // 1. RunOnce (HKCU & HKLM)
    const RUN_ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for (name, cmd) in read_string_values(root, RUN_ONCE) {
            if let Some(f) = evaluate_persistence(PersistenceKind::RunOnce, name, cmd, trusted) {
                findings.push(f);
            }
        }
    }

    // 2. Startup folders (User & All Users) — resolve `.lnk` shortcuts to their real target & arguments
    let _com = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
    let dirs = [
        std::env::var("APPDATA").ok().map(|a| format!(r"{a}\Microsoft\Windows\Start Menu\Programs\Startup")),
        std::env::var("ProgramData").ok().map(|p| format!(r"{p}\Microsoft\Windows\Start Menu\Programs\Startup")),
    ];
    for dir in dirs.into_iter().flatten() {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_file() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.eq_ignore_ascii_case("desktop.ini") {
                        continue;
                    }
                    let raw_path = p.to_string_lossy().into_owned();
                    let target = if raw_path.to_ascii_lowercase().ends_with(".lnk") {
                        let (exe, args) = crate::apps::shortcut_target(&raw_path);
                        if !exe.is_empty() {
                            if args.trim().is_empty() {
                                exe
                            } else {
                                format!("\"{exe}\" {args}")
                            }
                        } else {
                            raw_path
                        }
                    } else {
                        raw_path
                    };
                    if let Some(f) = evaluate_persistence(PersistenceKind::StartupFolder, name, target, trusted) {
                        findings.push(f);
                    }
                }
            }
        }
    }
    if _com.is_ok() {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }

    // 3. IFEO Debugger hijacking (T1546.012)
    const IFEO: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";
    let mut hifeo = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(IFEO), Some(0), KEY_READ, &mut hifeo) }.is_ok() {
        let mut buf = [0u16; 260];
        for idx in 0..2048u32 {
            let mut len = buf.len() as u32;
            let rc = unsafe { RegEnumKeyExW(hifeo, idx, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) };
            if rc == ERROR_NO_MORE_ITEMS {
                break;
            }
            if rc.is_err() {
                continue;
            }
            let sub = String::from_utf16_lossy(&buf[..len as usize]);
            if let Some(dbg) = util::reg_text(HKEY_LOCAL_MACHINE, &format!(r"{IFEO}\{sub}"), "Debugger") {
                if let Some(f) = evaluate_persistence(PersistenceKind::IfeoDebugger, sub, dbg, trusted) {
                    findings.push(f);
                }
            }
        }
        unsafe {
            let _ = RegCloseKey(hifeo);
        }
    }

    // 4. AppInit_DLLs (T1546.010)
    const WIN_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Windows";
    if let Some(dlls) = util::reg_text(HKEY_LOCAL_MACHINE, WIN_KEY, "AppInit_DLLs") {
        if let Some(f) = evaluate_persistence(PersistenceKind::AppInitDll, "AppInit_DLLs".into(), dlls, trusted) {
            findings.push(f);
        }
    }

    // 5. Winlogon Shell & Userinit (T1547.004)
    const WINLOGON: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon";
    for val in ["Shell", "Userinit"] {
        if let Some(v) = util::reg_text(HKEY_LOCAL_MACHINE, WINLOGON, val) {
            if let Some(f) = evaluate_persistence(PersistenceKind::Winlogon, val.into(), v, trusted) {
                findings.push(f);
            }
        }
    }

    findings.sort_by(|a, b| b.risk.cmp(&a.risk).then_with(|| a.name.cmp(&b.name)));
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rows_handles_bounds_and_unaligned_buffers() {
        // Claim 100 rows in a buffer that only fits 1 u32 row
        let mut buf = vec![0u8; 8];
        buf[0..4].copy_from_slice(&100u32.to_le_bytes());
        buf[4..8].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        let rows: Vec<u32> = parse_rows(&buf, 4);
        assert_eq!(rows, vec![0x1234_5678]);
        assert!(parse_rows::<u32>(&[1, 2], 4).is_empty());
    }

    #[test]
    fn end_and_suspend_refuse_zero_timestamp_and_protected_pids() {
        assert!(!may_end_pid(0, "Idle"));
        assert!(!may_end_pid(4, "System"));
        assert!(!may_end_pid(std::process::id(), r"C:\Tools\smooth.exe"));
        assert!(!may_end_pid(9999, r"C:\Windows\System32\svchost.exe"));
        assert!(may_end_pid(9999, r"C:\Windows\Temp\dropper.exe"));
        assert!(!end_pid(9999, 0));
        assert!(!suspend_pid(9999, 0, true));
    }

    #[test]
    fn verifies_signed_windows_binary_and_rejects_missing_file() {
        let exp = crate::util::explorer();
        assert_eq!(is_signed(&exp), Some(true));
        assert_eq!(is_signed_cached(&exp), Some(true));
        assert_eq!(is_signed(r"C:\nonexistent_smooth_test_binary.exe"), None);
    }
}
