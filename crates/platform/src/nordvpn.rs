//! Multi-VPN status, country catalog (with coordinates), and one-click control on Windows.
//! Supports NordVPN, Mullvad, Tailscale (exit nodes), Windscribe, Proton VPN, WireGuard,
//! plus universal detection for any active Windows VPN tunnel (Surfshark, ExpressVPN,
//! Cloudflare WARP, OpenVPN, Wintun, IKEv2…).
use crate::sqlite::Db;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};
use windows::core::{w, PCWSTR};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_SZ, REG_VALUE_TYPE};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Provider {
    #[default]
    None,
    NordVpn,
    Mullvad,
    ProtonVpn,
    Tailscale,
    Windscribe,
    WireGuard,
    /// Any other active Windows VPN adapter (Surfshark, ExpressVPN, CyberGhost, WARP, OpenVPN…).
    Generic,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Provider::None => "VPN",
            Provider::NordVpn => "NordVPN",
            Provider::Mullvad => "Mullvad",
            Provider::ProtonVpn => "Proton VPN",
            Provider::Tailscale => "Tailscale",
            Provider::Windscribe => "Windscribe",
            Provider::WireGuard => "WireGuard",
            Provider::Generic => "VPN",
        }
    }

    pub fn can_toggle(self) -> bool {
        matches!(self, Provider::NordVpn | Provider::Mullvad | Provider::Tailscale | Provider::Windscribe)
    }

    pub fn can_pick_country(self) -> bool {
        matches!(self, Provider::NordVpn | Provider::Mullvad | Provider::Tailscale | Provider::Windscribe)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Country {
    pub code: String,
    pub name: String,
    pub lat: f32,
    pub lon: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Disconnected,
    Connecting,
    Connected,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Proxy {
    pub enabled: bool,
    pub server: String,
    pub bypass: String,
}

pub const DEFAULT_PROXY_BYPASS: &str = "localhost;127.*;10.*;172.16.*;192.168.*;<local>";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nord {
    pub installed: bool,
    pub provider: Provider,
    pub provider_label: String,
    pub providers: Vec<Provider>,
    pub can_toggle: bool,
    pub can_pick_country: bool,
    pub state: State,
    pub country: String,
    pub code: String,
    pub city: String,
    pub server: String,
    pub ip: String,
    pub protocol: String,
    pub lat: f32,
    pub lon: f32,
    pub recent: Vec<Country>,
    /// Provider-specific server countries (e.g. Tailscale exit nodes); empty falls back to `countries()`.
    pub countries: Vec<Country>,
    /// Native Windows HKCU system proxy settings (HTTP/HTTPS/SOCKS).
    pub proxy: Proxy,
}

impl Nord {
    pub fn provider_name(&self) -> &str {
        if !self.provider_label.is_empty() {
            &self.provider_label
        } else {
            self.provider.label()
        }
    }
}

#[derive(Clone, Debug)]
struct EndpointMeta {
    code: String,
    country: String,
    city: String,
    server: String,
    lat: f32,
    lon: f32,
}

struct Catalog {
    countries: Vec<Country>,
    by_ip: HashMap<String, EndpointMeta>,
}

const GLOBAL_COUNTRIES: &[(&str, &str, f32, f32)] = &[
    ("DZ", "Algeria", 36.75, 3.06),
    ("AR", "Argentina", -34.60, -58.38),
    ("AU", "Australia", -33.87, 151.21),
    ("AT", "Austria", 48.21, 16.37),
    ("BE", "Belgium", 50.85, 4.35),
    ("BR", "Brazil", -23.55, -46.63),
    ("BG", "Bulgaria", 42.70, 23.32),
    ("CA", "Canada", 43.65, -79.38),
    ("CL", "Chile", -33.45, -70.67),
    ("CO", "Colombia", 4.71, -74.07),
    ("HR", "Croatia", 45.81, 15.98),
    ("CY", "Cyprus", 35.19, 33.38),
    ("CZ", "Czech Republic", 50.08, 14.44),
    ("DK", "Denmark", 55.68, 12.57),
    ("EG", "Egypt", 30.04, 31.24),
    ("EE", "Estonia", 59.44, 24.75),
    ("FI", "Finland", 60.17, 24.94),
    ("FR", "France", 48.86, 2.35),
    ("DE", "Germany", 50.11, 8.68),
    ("GH", "Ghana", 5.60, -0.19),
    ("GR", "Greece", 37.98, 23.73),
    ("HK", "Hong Kong", 22.32, 114.17),
    ("HU", "Hungary", 47.50, 19.04),
    ("IS", "Iceland", 64.15, -21.94),
    ("IN", "India", 19.08, 72.88),
    ("ID", "Indonesia", -6.21, 106.85),
    ("IE", "Ireland", 53.35, -6.26),
    ("IL", "Israel", 32.09, 34.78),
    ("IT", "Italy", 45.46, 9.19),
    ("JP", "Japan", 35.68, 139.69),
    ("KE", "Kenya", -1.29, 36.82),
    ("LV", "Latvia", 56.95, 24.11),
    ("LT", "Lithuania", 54.69, 25.28),
    ("LU", "Luxembourg", 49.61, 6.13),
    ("MY", "Malaysia", 3.139, 101.69),
    ("MX", "Mexico", 19.43, -99.13),
    ("MA", "Morocco", 33.97, -6.85),
    ("NL", "Netherlands", 52.37, 4.90),
    ("NZ", "New Zealand", -36.85, 174.76),
    ("NG", "Nigeria", 6.52, 3.38),
    ("NO", "Norway", 59.91, 10.75),
    ("PK", "Pakistan", 24.86, 67.00),
    ("PE", "Peru", -12.05, -77.04),
    ("PH", "Philippines", 14.60, 120.98),
    ("PL", "Poland", 52.23, 21.01),
    ("PT", "Portugal", 38.72, -9.14),
    ("RO", "Romania", 44.43, 26.10),
    ("SN", "Senegal", 14.72, -17.47),
    ("RS", "Serbia", 44.79, 20.45),
    ("SG", "Singapore", 1.35, 103.82),
    ("SK", "Slovakia", 48.15, 17.11),
    ("SI", "Slovenia", 46.06, 14.51),
    ("ZA", "South Africa", -26.20, 28.05),
    ("KR", "South Korea", 37.57, 126.98),
    ("ES", "Spain", 40.42, -3.70),
    ("SE", "Sweden", 59.33, 18.07),
    ("CH", "Switzerland", 47.37, 8.54),
    ("TW", "Taiwan", 25.03, 121.57),
    ("TH", "Thailand", 13.76, 100.50),
    ("TN", "Tunisia", 36.81, 10.18),
    ("TR", "Turkey", 41.01, 28.98),
    ("UA", "Ukraine", 50.45, 30.52),
    ("AE", "United Arab Emirates", 25.20, 55.27),
    ("GB", "United Kingdom", 51.51, -0.13),
    ("US", "United States", 40.71, -74.01),
    ("VN", "Vietnam", 21.03, 105.85),
];

pub const POPULAR_CODES: &[&str] = &["FR", "CH", "US", "GB", "JP", "DE", "NL", "CA"];

/// Converts an ISO-3166 alpha-2 code (e.g. `"FR"`) to a regional-indicator flag emoji (`"🇫🇷"`).
pub fn flag(code: &str) -> String {
    let b = code.as_bytes();
    if b.len() != 2 || !b[0].is_ascii_alphabetic() || !b[1].is_ascii_alphabetic() {
        return String::new();
    }
    let a = char::from_u32(0x1F1E6 + (b[0].to_ascii_uppercase() - b'A') as u32);
    let c = char::from_u32(0x1F1E6 + (b[1].to_ascii_uppercase() - b'A') as u32);
    match (a, c) {
        (Some(x), Some(y)) => [x, y].into_iter().collect(),
        _ => String::new(),
    }
}

fn program_files() -> Vec<PathBuf> {
    [std::env::var_os("ProgramFiles"), std::env::var_os("ProgramFiles(x86)")].into_iter().flatten().map(PathBuf::from).collect()
}

fn program_data() -> PathBuf {
    std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
}

fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

fn find_in_path(exe: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let p = dir.join(exe);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn find_exe(rel_candidates: &[&str], path_name: Option<&str>) -> Option<PathBuf> {
    for base in program_files() {
        for rel in rel_candidates {
            let p = base.join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    path_name.and_then(find_in_path)
}

pub fn nord_exe() -> Option<PathBuf> {
    find_exe(&[r"NordVPN\NordVPN.exe"], None)
}

fn mullvad_cli() -> Option<PathBuf> {
    find_exe(&[r"Mullvad VPN\resources\mullvad.exe", r"Mullvad VPN\mullvad.exe"], Some("mullvad.exe"))
}

fn mullvad_gui() -> Option<PathBuf> {
    find_exe(&[r"Mullvad VPN\Mullvad VPN.exe"], None)
}

fn proton_gui() -> Option<PathBuf> {
    find_exe(&[r"Proton\VPN\ProtonVPN.Launcher.exe", r"Proton Technologies\ProtonVPN\ProtonVPN.exe"], None)
}

fn tailscale_cli() -> Option<PathBuf> {
    find_exe(&[r"Tailscale\tailscale.exe"], Some("tailscale.exe"))
}

fn tailscale_gui() -> Option<PathBuf> {
    find_exe(&[r"Tailscale\tailscale-ipn.exe"], None)
}

fn windscribe_cli() -> Option<PathBuf> {
    find_exe(&[r"Windscribe\windscribe-cli.exe"], Some("windscribe-cli.exe"))
}

fn windscribe_gui() -> Option<PathBuf> {
    find_exe(&[r"Windscribe\Windscribe.exe"], None)
}

fn wireguard_gui() -> Option<PathBuf> {
    find_exe(&[r"WireGuard\wireguard.exe"], None)
}

pub fn installed_providers() -> Vec<Provider> {
    let mut out = Vec::new();
    if nord_exe().is_some() {
        out.push(Provider::NordVpn);
    }
    if mullvad_cli().is_some() || mullvad_gui().is_some() {
        out.push(Provider::Mullvad);
    }
    if windscribe_cli().is_some() || windscribe_gui().is_some() {
        out.push(Provider::Windscribe);
    }
    if tailscale_cli().is_some() {
        out.push(Provider::Tailscale);
    }
    if proton_gui().is_some() {
        out.push(Provider::ProtonVpn);
    }
    if wireguard_gui().is_some() {
        out.push(Provider::WireGuard);
    }
    out
}

pub fn installed() -> bool {
    !installed_providers().is_empty() || !scan_adapters().is_empty()
}

fn parse_servers_v2(raw: &str) -> Option<Catalog> {
    let v: Value = serde_json::from_str(raw).ok()?;
    let mut loc_map: HashMap<i64, (String, String, String, f32, f32)> = HashMap::new();
    let mut by_name: BTreeMap<String, (String, f32, f32)> = BTreeMap::new();
    if let Some(locs) = v.get("Locations").and_then(Value::as_array) {
        for loc in locs {
            let Some(id) = loc.get("Id").and_then(Value::as_i64) else { continue };
            let Some(c) = loc.get("Country") else { continue };
            let Some(name) = c.get("Name").and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
            let code = c.get("Code").and_then(Value::as_str).unwrap_or("").to_ascii_uppercase();
            let city = c.get("city").and_then(|x| x.get("name")).and_then(Value::as_str).unwrap_or("").to_string();
            let lat = loc.get("latitude").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let lon = loc.get("longitude").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            by_name.entry(name.to_string()).or_insert_with(|| (code.clone(), lat, lon));
            loc_map.insert(id, (code, name.to_string(), city, lat, lon));
        }
    }
    let mut by_ip = HashMap::new();
    if let Some(servers) = v.get("Servers").and_then(Value::as_array) {
        for s in servers {
            let Some(ip) = s.get("Station").and_then(Value::as_str).filter(|x| !x.is_empty()) else { continue };
            let server = s.get("Name").and_then(Value::as_str).unwrap_or("").to_string();
            let loc = s.get("location_ids").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_i64).and_then(|id| loc_map.get(&id));
            if let Some((code, country, city, lat, lon)) = loc {
                by_ip.insert(ip.to_string(), EndpointMeta { code: code.clone(), country: country.clone(), city: city.clone(), server, lat: *lat, lon: *lon });
            }
        }
    }
    if by_name.is_empty() {
        return None;
    }
    let countries = by_name.into_iter().map(|(name, (code, lat, lon))| Country { code, name, lat, lon }).collect();
    Some(Catalog { countries, by_ip })
}

fn catalog() -> &'static Catalog {
    static CACHE: OnceLock<Catalog> = OnceLock::new();
    CACHE.get_or_init(|| {
        let p = local_app_data().join("NordVPN").join("servers_v2.json");
        if let Ok(raw) = std::fs::read_to_string(&p) {
            if let Some(cat) = parse_servers_v2(&raw) {
                return cat;
            }
        }
        Catalog { countries: GLOBAL_COUNTRIES.iter().map(|&(c, n, lat, lon)| Country { code: c.into(), name: n.into(), lat, lon }).collect(), by_ip: HashMap::new() }
    })
}

pub fn countries() -> &'static [Country] {
    &catalog().countries
}

pub fn countries_for(nord: &Nord) -> &[Country] {
    if !nord.countries.is_empty() {
        &nord.countries
    } else {
        countries()
    }
}

pub fn find_country(name: &str) -> Option<&'static Country> {
    let q = name.trim();
    if q.is_empty() {
        return None;
    }
    countries().iter().find(|c| c.name.eq_ignore_ascii_case(q) || c.code.eq_ignore_ascii_case(q)).or_else(|| {
        // Common aliases (UK -> GB, USA -> US, Czechia -> CZ).
        let alias = match q.to_ascii_lowercase().as_str() {
            "uk" | "britain" => "GB",
            "usa" | "america" => "US",
            "czechia" => "CZ",
            "uae" => "AE",
            _ => return None,
        };
        countries().iter().find(|c| c.code.eq_ignore_ascii_case(alias))
    })
}

pub fn country_code(name: &str) -> String {
    find_country(name).map_or_else(String::new, |c| c.code.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActiveTunnel {
    provider: Provider,
    brand: &'static str,
    protocol: &'static str,
    alias: String,
}

fn classify_adapter(alias: &str, desc: &str) -> Option<ActiveTunnel> {
    let a = alias.to_ascii_lowercase();
    let d = desc.to_ascii_lowercase();
    let combined = format!("{a} {d}");
    // Skip virtual machine, container, and Windows transition adapters.
    for skip in ["vethernet", "hyper-v", "wsl", "docker", "virtualbox", "vmware", "teredo", "isatap", "iphttps", "loopback", "bluetooth", "wi-fi", "ethernet"] {
        if a.contains(skip) && !combined.contains("vpn") && !combined.contains("wireguard") && !combined.contains("nordlynx") && !combined.contains("mullvad") && !combined.contains("tailscale") {
            return None;
        }
    }
    let mk = |provider, brand, protocol| Some(ActiveTunnel { provider, brand, protocol, alias: alias.to_string() });
    if combined.contains("nordlynx") {
        return mk(Provider::NordVpn, "NordVPN", "NordLynx");
    }
    if combined.contains("nordvpn") {
        return mk(Provider::NordVpn, "NordVPN", "OpenVPN");
    }
    if combined.contains("mullvad") {
        return mk(Provider::Mullvad, "Mullvad", if combined.contains("openvpn") { "OpenVPN" } else { "WireGuard" });
    }
    if combined.contains("protonvpn")
        || combined.contains("protun")
        || (combined.contains("proton") && (combined.contains("vpn") || combined.contains("wintun") || combined.contains("wireguard") || combined.contains("tun")))
    {
        let proto = if combined.contains("protun") {
            "ProTUN"
        } else if combined.contains("openvpn") || combined.contains("tap") {
            "OpenVPN"
        } else {
            "WireGuard"
        };
        return mk(Provider::ProtonVpn, "Proton VPN", proto);
    }
    if combined.contains("tailscale") {
        return mk(Provider::Tailscale, "Tailscale", "WireGuard");
    }
    if combined.contains("windscribe") {
        return mk(Provider::Windscribe, "Windscribe", if combined.contains("ikev2") { "IKEv2" } else { "WireGuard" });
    }
    if combined.contains("surfshark") {
        return mk(Provider::Generic, "Surfshark", if combined.contains("wireguard") || combined.contains("wintun") { "WireGuard" } else { "OpenVPN" });
    }
    if combined.contains("expressvpn") {
        return mk(Provider::Generic, "ExpressVPN", if combined.contains("lightway") { "Lightway" } else { "OpenVPN" });
    }
    if combined.contains("cyberghost") {
        return mk(Provider::Generic, "CyberGhost", "WireGuard");
    }
    if combined.contains("private internet") || combined.contains("wgpia") {
        return mk(Provider::Generic, "PIA", "WireGuard");
    }
    if combined.contains("cloudflarewarp") || (combined.contains("cloudflare") && combined.contains("warp")) {
        return mk(Provider::Generic, "Cloudflare WARP", "WireGuard");
    }
    if combined.contains("wireguard") {
        return mk(Provider::WireGuard, "WireGuard", "WireGuard");
    }
    if combined.contains("openvpn")
        || combined.contains("tap-windows")
        || combined.contains("wintun")
        || combined.contains("anyconnect")
        || combined.contains("globalprotect")
        || combined.contains("fortinet")
    {
        return mk(Provider::Generic, "VPN", if combined.contains("wintun") { "WireGuard" } else { "OpenVPN" });
    }
    None
}

fn scan_adapters() -> Vec<ActiveTunnel> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let mut out = Vec::new();
    unsafe {
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return out;
        }
        let count = (*table).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), count);
        for row in rows {
            if row.OperStatus != IfOperStatusUp {
                continue;
            }
            let alias = crate::util::text(&row.Alias);
            let desc = crate::util::text(&row.Description);
            if let Some(t) = classify_adapter(&alias, &desc) {
                out.push(t);
            }
        }
        FreeMibTable(table as _);
    }
    out
}

fn sanitize_location(raw: &str) -> Option<&str> {
    let s = raw.trim();
    if s.is_empty() || s.starts_with('-') || s.chars().any(char::is_control) {
        return None;
    }
    Some(s)
}

fn run_cli_with_timeout(exe: &Path, args: &[&str], timeout: Duration) -> Option<(bool, String)> {
    let dir = exe.parent().unwrap_or_else(|| Path::new(r"C:\"));
    let mut child = Command::new(exe).args(args).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => break None,
        }
    };
    let bytes = reader.join().unwrap_or_default();
    let st = status?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Some((st.success(), text))
}

fn run_cli_output(exe: &Path, args: &[&str]) -> Option<String> {
    let (ok, text) = run_cli_with_timeout(exe, args, Duration::from_millis(3500))?;
    (ok || !text.is_empty()).then_some(text)
}

fn run_cli_ok(exe: &Path, args: &[&str]) -> bool {
    run_cli_with_timeout(exe, args, Duration::from_millis(4500)).is_some_and(|(ok, _)| ok)
}

fn spawn_detached(exe: &Path, args: &[&str]) -> bool {
    let dir = exe.parent().unwrap_or_else(|| Path::new(r"C:\"));
    Command::new(exe).args(args).current_dir(dir).creation_flags(CREATE_NO_WINDOW.0).spawn().is_ok()
}

// ---------------------------------------------------------------------------
// NordVPN backend
// ---------------------------------------------------------------------------

fn parse_telio_tail(text: &str) -> Option<(String, String)> {
    const MARK: &str = "Telio event raised: ";
    for line in text.lines().rev() {
        let Some(idx) = line.find(MARK) else { continue };
        let json = line[idx + MARK.len()..].trim();
        let Ok(v) = serde_json::from_str::<Value>(json) else { continue };
        if v.get("IsVpn").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let state = v.get("State").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        let ep = v.get("Endpoint").and_then(Value::as_str).unwrap_or("");
        let ip = ep.split(':').next().unwrap_or("").to_string();
        if !state.is_empty() {
            return Some((state, ip));
        }
    }
    None
}

fn read_newest_nord_log() -> Option<(String, String, bool)> {
    let dir = program_data().join("NordVPN").join("logs");
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(&dir).ok()?.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if !s.starts_with("service-connection-") || !s.ends_with(".log") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if meta.len() == 0 {
            continue;
        }
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
            best = Some((mtime, entry.path()));
        }
    }
    let (mtime, path) = best?;
    let recent = SystemTime::now().duration_since(mtime).is_ok_and(|d| d < Duration::from_secs(45));
    let text = read_tail(&path, 256 * 1024)?;
    let (state, ip) = parse_telio_tail(&text)?;
    Some((state, ip, recent))
}

fn read_tail(path: &Path, max_bytes: u64) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len > max_bytes {
        let _ = f.seek(SeekFrom::End(-(max_bytes as i64)));
    }
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn read_nord_heartbeat() -> (Option<(String, String, String)>, Vec<Country>) {
    let path = program_data().join("NordVPN").join("connections").join("vpn_state_heartbeat.db");
    let Some(db) = Db::open(&path) else { return (None, vec![]) };
    let last_connected = db
        .rows(c"SELECT CountryCode, CountryName, CityName FROM VpnStateHeartbeatHistory WHERE CountryName IS NOT NULL AND CountryName != '' ORDER BY Id DESC LIMIT 1", 0)
        .and_then(|mut r| r.pop())
        .filter(|cols| cols.len() >= 3)
        .map(|cols| (cols[0].to_ascii_uppercase(), cols[1].clone(), cols[2].clone()));
    let recent = db
        .rows(c"SELECT CountryCode, CountryName, MAX(Id) AS m FROM VpnStateHeartbeatHistory WHERE CountryName IS NOT NULL AND CountryName != '' GROUP BY CountryName ORDER BY m DESC LIMIT 6", 0)
        .unwrap_or_default()
        .into_iter()
        .filter(|cols| cols.len() >= 2 && !cols[1].is_empty())
        .map(|cols| {
            let (lat, lon) = find_country(&cols[1]).map_or((0.0, 0.0), |c| (c.lat, c.lon));
            Country { code: cols[0].to_ascii_uppercase(), name: cols[1].clone(), lat, lon }
        })
        .collect();
    (last_connected, recent)
}

fn read_nord(adapters: &[ActiveTunnel], log: Option<(String, String, bool)>, out: &mut Nord) {
    let proto = adapters.iter().find(|t| t.provider == Provider::NordVpn).map(|t| t.protocol);
    let (hb_last, recent) = read_nord_heartbeat();
    out.recent = recent;

    let fill_from_ip = |out: &mut Nord, ip: &str| {
        if let Some(meta) = catalog().by_ip.get(ip) {
            out.code = meta.code.clone();
            out.country = meta.country.clone();
            out.city = meta.city.clone();
            out.server = meta.server.clone();
            out.ip = ip.to_string();
            out.lat = meta.lat;
            out.lon = meta.lon;
            true
        } else {
            false
        }
    };

    if let Some(p) = proto {
        out.state = State::Connected;
        out.protocol = p.into();
        let filled = log.as_ref().is_some_and(|(_, ip, _)| fill_from_ip(out, ip));
        if !filled {
            if let Some((code, country, city)) = hb_last {
                if let Some(c) = find_country(&country) {
                    (out.lat, out.lon) = (c.lat, c.lon);
                }
                out.code = code;
                out.country = country;
                out.city = city;
            }
        }
    } else if let Some((state, ip, recent_log)) = log {
        if state == "connecting" && recent_log {
            out.state = State::Connecting;
            let _ = fill_from_ip(out, &ip);
        }
    }
}

// ---------------------------------------------------------------------------
// Mullvad backend
// ---------------------------------------------------------------------------

fn parse_mullvad_status(text: &str) -> (State, String, String, String, String) {
    let trimmed = text.trim();
    let low = trimmed.to_ascii_lowercase();
    let state = if low.starts_with("connected") {
        State::Connected
    } else if low.starts_with("connecting") || low.starts_with("reconnecting") {
        State::Connecting
    } else {
        State::Disconnected
    };
    let mut server = String::new();
    let mut city = String::new();
    let mut country = String::new();
    let mut ip = String::new();

    for line in trimmed.lines() {
        let l = line.trim();
        let ll = l.to_ascii_lowercase();
        if let Some(rest) = l.strip_prefix("Relay:").or_else(|| l.strip_prefix("Connected to ")) {
            server = rest.split_whitespace().next().unwrap_or("").trim().to_string();
        }
        if let Some(idx) = ll.find(" in ") {
            let loc = l[idx + 4..].trim().trim_end_matches('.');
            if let Some((ci, co)) = loc.split_once(',') {
                city = ci.trim().to_string();
                country = co.trim().to_string();
            } else if country.is_empty() {
                country = loc.to_string();
            }
        }
        if let Some(rest) = l.strip_prefix("Visible location:") {
            let loc = rest.split(". IPv4:").next().unwrap_or(rest).trim();
            if let Some((co, ci)) = loc.split_once(',') {
                country = co.trim().to_string();
                city = ci.trim().to_string();
            }
            if let Some(v4) = rest.split("IPv4:").nth(1) {
                ip = v4.split_whitespace().next().unwrap_or("").trim_end_matches('.').to_string();
            }
        }
    }
    (state, country, city, server, ip)
}

fn read_mullvad(adapters: &[ActiveTunnel], out: &mut Nord) {
    if let Some(cli) = mullvad_cli() {
        if let Some(text) = run_cli_output(&cli, &["status", "-v"]) {
            let (state, country, city, server, ip) = parse_mullvad_status(&text);
            out.state = state;
            out.country = country.clone();
            out.city = city;
            out.server = server;
            out.ip = ip;
            out.protocol = "WireGuard".into();
            if let Some(c) = find_country(&country) {
                out.code = c.code.clone();
                out.country = c.name.clone();
                (out.lat, out.lon) = (c.lat, c.lon);
            }
            return;
        }
    }
    if let Some(t) = adapters.iter().find(|t| t.provider == Provider::Mullvad) {
        out.state = State::Connected;
        out.protocol = t.protocol.into();
    }
}

// ---------------------------------------------------------------------------
// Tailscale (Exit Nodes) backend
// ---------------------------------------------------------------------------

fn parse_tailscale_status(raw: &str) -> (State, String, String, String, String, Vec<Country>) {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return (State::Disconnected, String::new(), String::new(), String::new(), String::new(), vec![]);
    };
    let active_id = v.get("ExitNodeStatus").and_then(|e| e.get("ID")).and_then(Value::as_str).unwrap_or("");
    let active_online = v.get("ExitNodeStatus").and_then(|e| e.get("Online")).and_then(Value::as_bool).unwrap_or(false);
    let active_ip =
        v.get("ExitNodeStatus").and_then(|e| e.get("TailscaleIPs")).and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str).unwrap_or("").split('/').next().unwrap_or("").to_string();

    let mut country_map: BTreeMap<String, Country> = BTreeMap::new();
    let mut active_country = String::new();
    let mut active_code = String::new();
    let mut active_city = String::new();

    if let Some(peers) = v.get("Peer").and_then(Value::as_object) {
        for peer in peers.values() {
            let is_exit_opt = peer.get("ExitNodeOption").and_then(Value::as_bool).unwrap_or(false);
            let is_active = !active_id.is_empty() && peer.get("ID").and_then(Value::as_str) == Some(active_id);
            if !is_exit_opt && !is_active {
                continue;
            }
            let loc = peer.get("Location");
            let cname = loc.and_then(|l| l.get("Country")).and_then(Value::as_str).unwrap_or("");
            let ccode = loc.and_then(|l| l.get("CountryCode")).and_then(Value::as_str).unwrap_or("").to_ascii_uppercase();
            let city = loc.and_then(|l| l.get("City")).and_then(Value::as_str).unwrap_or("");
            let host = peer.get("HostName").and_then(Value::as_str).unwrap_or("");

            if !cname.is_empty() {
                let (lat, lon) = find_country(cname).or_else(|| find_country(&ccode)).map_or((0.0, 0.0), |c| (c.lat, c.lon));
                country_map.entry(cname.to_string()).or_insert_with(|| Country { code: ccode.clone(), name: cname.to_string(), lat, lon });
            }
            if is_active {
                active_country = if !cname.is_empty() { cname.to_string() } else { host.to_string() };
                active_code = ccode;
                active_city = city.to_string();
            }
        }
    }

    let state = if !active_id.is_empty() {
        if active_online {
            State::Connected
        } else {
            State::Connecting
        }
    } else {
        State::Disconnected
    };
    (state, active_country, active_code, active_city, active_ip, country_map.into_values().collect())
}

fn find_tailscale_exit_target(country: &str) -> Option<String> {
    let cli = tailscale_cli()?;
    let raw = run_cli_output(&cli, &["status", "--json"])?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let peers = v.get("Peer")?.as_object()?;
    for peer in peers.values() {
        if !peer.get("ExitNodeOption").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let loc = peer.get("Location");
        let cname = loc.and_then(|l| l.get("Country")).and_then(Value::as_str).unwrap_or("");
        let ccode = loc.and_then(|l| l.get("CountryCode")).and_then(Value::as_str).unwrap_or("");
        let host = peer.get("HostName").and_then(Value::as_str).unwrap_or("");
        if country.is_empty() || cname.eq_ignore_ascii_case(country) || ccode.eq_ignore_ascii_case(country) || host.eq_ignore_ascii_case(country) {
            if let Some(ip) = peer.get("TailscaleIPs").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str) {
                return Some(ip.to_string());
            }
        }
    }
    None
}

fn read_tailscale(out: &mut Nord) {
    let Some(cli) = tailscale_cli() else { return };
    let Some(raw) = run_cli_output(&cli, &["status", "--json"]) else { return };
    let (state, country, code, city, ip, exit_countries) = parse_tailscale_status(&raw);
    out.state = state;
    out.country = country.clone();
    out.code = code.clone();
    out.city = city;
    out.ip = ip;
    out.protocol = "WireGuard".into();
    if let Some(c) = find_country(&country).or_else(|| find_country(&code)) {
        if out.code.is_empty() {
            out.code = c.code.clone();
        }
        (out.lat, out.lon) = (c.lat, c.lon);
    }
    out.countries = exit_countries;
    out.can_pick_country = !out.countries.is_empty();
}

// ---------------------------------------------------------------------------
// Windscribe backend (supports both 2.26.9+ and legacy CLI output formats)
// ---------------------------------------------------------------------------

struct WindscribeLocations {
    countries: Vec<Country>,
    city_to_country: HashMap<String, String>,
}

fn normalize_windscribe_region(region: &str) -> &str {
    let r = region.trim();
    let low = r.to_ascii_lowercase();
    if low.starts_with("us ") || low == "us" {
        "United States"
    } else if low.starts_with("canada ") {
        "Canada"
    } else if low.starts_with("uk ") || low == "uk" {
        "United Kingdom"
    } else if low.starts_with("germany ") {
        "Germany"
    } else if low.starts_with("france ") {
        "France"
    } else {
        r
    }
}

fn parse_windscribe_locations(text: &str) -> WindscribeLocations {
    let mut country_map: BTreeMap<String, Country> = BTreeMap::new();
    let mut city_to_country: HashMap<String, String> = HashMap::new();

    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || !l.contains(" - ") {
            continue;
        }
        let low = l.to_ascii_lowercase();
        if low.contains("(pro)") || low.contains("(disabled)") || low.contains("(offline)") {
            continue;
        }
        let mut parts = l.split(" - ");
        let Some(region_raw) = parts.next() else { continue };
        let Some(city_raw) = parts.next() else { continue };
        let cname = normalize_windscribe_region(region_raw);
        let city = city_raw.split('(').next().unwrap_or(city_raw).trim();
        if let Some(c) = find_country(cname) {
            country_map.entry(c.name.clone()).or_insert_with(|| c.clone());
            if !city.is_empty() {
                city_to_country.entry(city.to_ascii_lowercase()).or_insert_with(|| c.name.clone());
            }
        }
    }
    WindscribeLocations { countries: country_map.into_values().collect(), city_to_country }
}

fn windscribe_locations() -> &'static WindscribeLocations {
    static CACHE: OnceLock<WindscribeLocations> = OnceLock::new();
    CACHE.get_or_init(|| {
        if let Some(cli) = windscribe_cli() {
            if let Some(raw) = run_cli_output(&cli, &["locations"]) {
                return parse_windscribe_locations(&raw);
            }
        }
        WindscribeLocations { countries: Vec::new(), city_to_country: HashMap::new() }
    })
}

fn parse_windscribe_status(text: &str) -> (State, String, String, String) {
    let mut state = State::Disconnected;
    let mut loc_a = String::new();
    let mut loc_b = String::new();
    let mut proto = String::new();

    for line in text.lines() {
        let l = line.trim();
        let low = l.to_ascii_lowercase();
        if let Some(rest) = low.strip_prefix("protocol:") {
            let p = l[l.len() - rest.len()..].trim();
            proto = p.split(':').next().unwrap_or(p).trim().to_string();
        } else if let Some(rest) = low.strip_prefix("connection:") {
            let val = l[l.len() - rest.len()..].trim();
            let vlow = val.to_ascii_lowercase();
            if let Some(after) = vlow.strip_prefix("connected to ") {
                state = State::Connected;
                let loc = val[val.len() - after.len()..].trim();
                let (a, b) = loc.split_once('-').map_or((loc, ""), |(x, y)| (x.trim(), y.trim()));
                (loc_a, loc_b) = (a.to_string(), b.to_string());
            } else if vlow.starts_with("connected") {
                state = State::Connected;
            } else if vlow.starts_with("connecting") {
                state = State::Connecting;
            }
        } else if let Some(rest) = low.strip_prefix("connect state:") {
            let val = l[l.len() - rest.len()..].trim();
            let vlow = val.to_ascii_lowercase();
            if let Some(after) = vlow.strip_prefix("connected:") {
                state = State::Connected;
                let loc = val[val.len() - after.len()..].trim();
                let (a, b) = loc.split_once('-').map_or((loc, ""), |(x, y)| (x.trim(), y.trim()));
                (loc_a, loc_b) = (a.to_string(), b.to_string());
            } else if vlow.starts_with("connected") {
                state = State::Connected;
            } else if vlow.starts_with("connecting") {
                state = State::Connecting;
            }
        }
    }
    (state, loc_a, loc_b, proto)
}

fn read_windscribe(adapters: &[ActiveTunnel], out: &mut Nord) {
    let locs = windscribe_locations();
    if !locs.countries.is_empty() {
        out.countries = locs.countries.clone();
    }
    if let Some(cli) = windscribe_cli() {
        if let Some(text) = run_cli_output(&cli, &["status"]) {
            let (state, loc_a, loc_b, proto) = parse_windscribe_status(&text);
            out.state = state;
            out.protocol = if proto.is_empty() { "WireGuard".into() } else { proto };
            let resolved = find_country(&loc_a)
                .or_else(|| find_country(&loc_b))
                .or_else(|| locs.city_to_country.get(&loc_a.to_ascii_lowercase()).and_then(|n| find_country(n)))
                .or_else(|| locs.city_to_country.get(&loc_b.to_ascii_lowercase()).and_then(|n| find_country(n)));
            if let Some(c) = resolved {
                out.code = c.code.clone();
                out.country = c.name.clone();
                out.city = if loc_a.eq_ignore_ascii_case(&c.name) { loc_b } else { loc_a };
                (out.lat, out.lon) = (c.lat, c.lon);
            } else {
                out.country = loc_a;
                out.city = loc_b;
            }
            return;
        }
    }
    if let Some(t) = adapters.iter().find(|t| t.provider == Provider::Windscribe) {
        out.state = State::Connected;
        out.protocol = t.protocol.into();
    }
}

// ---------------------------------------------------------------------------
// Proton VPN backend (live adapter + client log status detection)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProtonLog {
    state: State,
    code: String,
    server: String,
    ip: String,
}

fn is_ipv4(tok: &str) -> bool {
    tok.split('.').count() == 4 && tok.split('.').all(|p| p.parse::<u8>().is_ok())
}

fn parse_proton_server_code(server: &str) -> Option<String> {
    let (prefix, num) = server.trim().split_once('#')?;
    if num.is_empty() || !num.bytes().take(1).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let parts: Vec<&str> = prefix.split('-').filter(|s| !s.is_empty()).collect();
    let first = *parts.first()?;
    if first.len() != 2 || !first.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    // Proton Secure Core servers use `<ENTRY>-<EXIT>#<N>` where ENTRY is CH, IS, or SE.
    if matches!(first, "CH" | "IS" | "SE") {
        if let Some(&second) = parts.get(1) {
            if second.len() == 2 && second.bytes().all(|b| b.is_ascii_uppercase()) {
                return Some(second.to_string());
            }
        }
    }
    Some(first.to_string())
}

fn parse_proton_log_tail(text: &str) -> Option<ProtonLog> {
    let mut ip = String::new();
    for line in text.lines().rev() {
        if ip.is_empty() {
            if let Some(rest) = line.split("IPv4 '").nth(1) {
                if let Some(cand) = rest.split('\'').next().filter(|s| is_ipv4(s)) {
                    ip = cand.to_string();
                }
            }
        }
        if line.contains("Status updated to Disconnected") {
            return Some(ProtonLog { state: State::Disconnected, code: String::new(), server: String::new(), ip: String::new() });
        }
        if line.contains("Status updated to Connecting") {
            return Some(ProtonLog { state: State::Connecting, code: String::new(), server: String::new(), ip: String::new() });
        }
        if let Some(after) = line.split("Connected to server ").nth(1) {
            let server = after.split(|c: char| c.is_whitespace() || c == '|').next().unwrap_or("").trim().to_string();
            let code = parse_proton_server_code(&server).unwrap_or_default();
            return Some(ProtonLog { state: State::Connected, code, server, ip });
        }
        // Fallback for older v3/v4 log format (`Connected to CH#42 (185.159.157.1)`).
        if line.contains('#') {
            for tok in line.split(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | '(' | ')' | ',' | '[' | ']')) {
                if let Some(code) = parse_proton_server_code(tok) {
                    if ip.is_empty() {
                        ip = line.split(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | '(' | ')' | ',' | ':')).find(|t| is_ipv4(t)).unwrap_or("").to_string();
                    }
                    return Some(ProtonLog { state: State::Connected, code, server: tok.to_string(), ip });
                }
            }
        }
    }
    None
}

fn read_newest_proton_log() -> Option<(ProtonLog, bool)> {
    let candidates = [local_app_data().join("Proton").join("Proton VPN").join("Logs").join("client-logs.txt"), local_app_data().join("ProtonVPN").join("Logs").join("app-logs.txt")];
    for p in candidates {
        let Ok(meta) = std::fs::metadata(&p) else { continue };
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let recent = SystemTime::now().duration_since(mtime).is_ok_and(|d| d < Duration::from_secs(45));
        if let Some(text) = read_tail(&p, 64 * 1024) {
            if let Some(parsed) = parse_proton_log_tail(&text) {
                return Some((parsed, recent));
            }
        }
    }
    None
}

fn read_proton(adapters: &[ActiveTunnel], out: &mut Nord) {
    let up = adapters.iter().find(|t| t.provider == Provider::ProtonVpn);
    let generic_tun = adapters.iter().find(|t| matches!(t.provider, Provider::Generic | Provider::WireGuard) && t.protocol == "WireGuard");
    let log = read_newest_proton_log();

    let fill_meta = |out: &mut Nord, ls: &ProtonLog| {
        out.ip = ls.ip.clone();
        out.server = ls.server.clone();
        if let Some(c) = find_country(&ls.code) {
            out.code = c.code.clone();
            out.country = c.name.clone();
            (out.lat, out.lon) = (c.lat, c.lon);
        } else {
            out.code = ls.code.clone();
        }
    };

    if let Some(t) = up {
        out.state = State::Connected;
        out.protocol = t.protocol.into();
        if let Some((ref ls, _)) = log {
            if ls.state == State::Connected {
                fill_meta(out, ls);
            }
        }
    } else if let Some((ref ls, recent)) = log {
        if ls.state == State::Connected && generic_tun.is_some() {
            out.state = State::Connected;
            out.protocol = "ProTUN".into();
            fill_meta(out, ls);
        } else if ls.state == State::Connecting && recent {
            out.state = State::Connecting;
        }
    }
}

// ---------------------------------------------------------------------------
// Native Windows System Proxy (HKCU Internet Settings + WinINet live refresh)
// ---------------------------------------------------------------------------

/// Normalizes user-entered proxy URLs into Windows WinINet `ProxyServer` syntax.
pub fn parse_proxy_input(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let low = s.to_ascii_lowercase();
    for p in ["socks5h://", "socks5://", "socks4://", "socks://"] {
        if low.starts_with(p) {
            let rest = s[p.len()..].trim().trim_end_matches('/');
            return if rest.is_empty() { String::new() } else { format!("socks={rest}") };
        }
    }
    for p in ["https://", "http://"] {
        if low.starts_with(p) {
            return s[p.len()..].trim().trim_end_matches('/').to_string();
        }
    }
    s.trim_end_matches('/').to_string()
}

fn reg_read_string(key: HKEY, name: PCWSTR) -> String {
    unsafe {
        let mut ty = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        if RegQueryValueExW(key, name, None, Some(&mut ty), None, Some(&mut size)).is_err() || size < 2 {
            return String::new();
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        if RegQueryValueExW(key, name, None, Some(&mut ty), Some(buf.as_mut_ptr().cast()), Some(&mut size)).is_err() {
            return String::new();
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }
}

fn reg_read_dword(key: HKEY, name: PCWSTR) -> u32 {
    unsafe {
        let mut ty = REG_VALUE_TYPE::default();
        let mut val = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        if RegQueryValueExW(key, name, None, Some(&mut ty), Some((&mut val as *mut u32).cast()), Some(&mut size)).is_ok() {
            val
        } else {
            0
        }
    }
}

fn reg_write_string(key: HKEY, name: PCWSTR, value: &str) -> bool {
    let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
    unsafe { RegSetValueExW(key, name, Some(0), REG_SZ, Some(bytes)).is_ok() }
}

fn notify_wininet_proxy_change() {
    type InternetSetOptionFn = unsafe extern "system" fn(*mut std::ffi::c_void, u32, *mut std::ffi::c_void, u32) -> i32;
    unsafe {
        if let Ok(module) = LoadLibraryW(w!("wininet.dll")) {
            if let Some(proc) = GetProcAddress(module, windows::core::s!("InternetSetOptionW")) {
                let set_opt: InternetSetOptionFn = std::mem::transmute(proc);
                // INTERNET_OPTION_SETTINGS_CHANGED (39) + INTERNET_OPTION_REFRESH (37)
                let _ = set_opt(std::ptr::null_mut(), 39, std::ptr::null_mut(), 0);
                let _ = set_opt(std::ptr::null_mut(), 37, std::ptr::null_mut(), 0);
            }
        }
    }
}

pub fn read_proxy() -> Proxy {
    const SUBKEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, SUBKEY, Some(0), KEY_READ, &mut key).is_err() {
            return Proxy::default();
        }
        let enabled = reg_read_dword(key, w!("ProxyEnable")) != 0;
        let server = reg_read_string(key, w!("ProxyServer"));
        let bypass = reg_read_string(key, w!("ProxyOverride"));
        let _ = RegCloseKey(key);
        Proxy { enabled, server, bypass }
    }
}

/// Validates WinINet `ProxyServer` syntax (`host:port` or `scheme=host:port;...`).
pub fn validate_proxy_server(clean: &str) -> bool {
    if clean.is_empty() || clean.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    clean.split(';').all(|entry| {
        let addr = entry.split_once('=').map_or(entry, |(_, rhs)| rhs);
        let Some((host, port)) = addr.rsplit_once(':') else { return false };
        !host.is_empty() && port.parse::<u16>().is_ok_and(|p| p > 0)
    })
}

pub fn set_proxy(enabled: bool, server: &str, bypass: &str) -> bool {
    const SUBKEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
    let clean = parse_proxy_input(server);
    if enabled && !validate_proxy_server(&clean) {
        return false;
    }
    let enable_val: u32 = u32::from(enabled);
    let bypass_val = if bypass.trim().is_empty() { DEFAULT_PROXY_BYPASS } else { bypass.trim() };
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, SUBKEY, Some(0), KEY_SET_VALUE, &mut key).is_err() {
            return false;
        }
        let mut ok = RegSetValueExW(key, w!("ProxyEnable"), Some(0), REG_DWORD, Some(&enable_val.to_le_bytes())).is_ok();
        // Preserve saved proxy server when merely toggling the system proxy off.
        if !clean.is_empty() {
            ok &= reg_write_string(key, w!("ProxyServer"), &clean);
        }
        if !bypass.trim().is_empty() || enabled {
            ok &= reg_write_string(key, w!("ProxyOverride"), bypass_val);
        }
        let _ = RegCloseKey(key);
        if ok {
            notify_wininet_proxy_change();
        }
        ok
    }
}

// ---------------------------------------------------------------------------
// Unified multi-VPN reader & controller
// ---------------------------------------------------------------------------

pub fn read() -> Nord {
    read_preferred(None)
}

/// Reads the live state for `preferred` provider, or auto-selects the active/best installed VPN.
pub fn read_preferred(preferred: Option<Provider>) -> Nord {
    let mut providers = installed_providers();
    let mut adapters = scan_adapters();
    let proxy = read_proxy();

    // NordVPN 8.18+ can leave its NordLynx NIC in `IfOperStatusUp` (standby/Meshnet) even after
    // disconnecting; drop that idle adapter whenever Telio explicitly reports non-connected state.
    let nord_log = if providers.contains(&Provider::NordVpn) || adapters.iter().any(|t| t.provider == Provider::NordVpn) { read_newest_nord_log() } else { None };
    if nord_log.as_ref().is_some_and(|(st, _, _)| st != "connected") {
        adapters.retain(|t| !(t.provider == Provider::NordVpn && t.protocol == "NordLynx"));
    }

    // Proton VPN v5's ProTUN engine creates an ephemeral WinTUN interface that may report a generic alias.
    if providers.contains(&Provider::ProtonVpn) && !adapters.iter().any(|t| t.provider == Provider::ProtonVpn) {
        if let Some(t) = adapters.iter_mut().find(|t| matches!(t.provider, Provider::Generic | Provider::WireGuard) && t.protocol == "WireGuard") {
            if read_newest_proton_log().is_some_and(|(ls, _)| ls.state == State::Connected) {
                t.provider = Provider::ProtonVpn;
                t.brand = "Proton VPN";
                t.protocol = "ProTUN";
            }
        }
    }

    // Ensure any active adapter's provider is represented in the detected provider list.
    for t in &adapters {
        if t.provider != Provider::None && !providers.contains(&t.provider) {
            providers.push(t.provider);
        }
    }

    if providers.is_empty() {
        return Nord {
            installed: proxy.enabled || !proxy.server.is_empty(),
            provider: Provider::None,
            provider_label: if proxy.enabled { "Proxy".into() } else { "VPN".into() },
            proxy,
            ..Default::default()
        };
    }

    let chosen = preferred.filter(|p| providers.contains(p)).or_else(|| adapters.first().map(|t| t.provider)).unwrap_or(providers[0]);

    let brand = adapters.iter().find(|t| t.provider == chosen).map(|t| t.brand).unwrap_or_else(|| chosen.label());
    let mut out = Nord {
        installed: true,
        provider: chosen,
        provider_label: brand.to_string(),
        providers,
        can_toggle: chosen.can_toggle(),
        can_pick_country: chosen.can_pick_country(),
        proxy,
        ..Default::default()
    };

    match chosen {
        Provider::NordVpn => read_nord(&adapters, nord_log, &mut out),
        Provider::Mullvad => read_mullvad(&adapters, &mut out),
        Provider::Tailscale => read_tailscale(&mut out),
        Provider::Windscribe => read_windscribe(&adapters, &mut out),
        Provider::ProtonVpn => read_proton(&adapters, &mut out),
        Provider::WireGuard | Provider::Generic => {
            if let Some(t) = adapters.iter().find(|t| t.provider == chosen) {
                out.state = State::Connected;
                out.protocol = t.protocol.into();
                out.server = t.alias.clone();
            }
        }
        Provider::None => {}
    }
    out
}

pub fn connect_quick_for(provider: Provider) -> bool {
    match provider {
        Provider::NordVpn => nord_exe().is_some_and(|e| spawn_detached(&e, &["-c"])),
        Provider::Mullvad => mullvad_cli().is_some_and(|e| spawn_detached(&e, &["connect"])),
        Provider::Windscribe => windscribe_cli().is_some_and(|e| spawn_detached(&e, &["connect", "best"])),
        Provider::Tailscale => {
            let Some(cli) = tailscale_cli() else { return false };
            if let Some(target) = find_tailscale_exit_target("") {
                spawn_detached(&cli, &["set", &format!("--exit-node={target}")])
            } else {
                spawn_detached(&cli, &["up"])
            }
        }
        _ => open_app_for(provider),
    }
}

pub fn connect_country_for(provider: Provider, country: &str) -> bool {
    let Some(clean_country) = sanitize_location(country) else {
        return connect_quick_for(provider);
    };
    match provider {
        Provider::NordVpn => nord_exe().is_some_and(|e| spawn_detached(&e, &["-c", "-g", clean_country])),
        Provider::Mullvad => {
            let Some(cli) = mullvad_cli() else { return false };
            let code = find_country(clean_country).map(|c| c.code.to_ascii_lowercase()).unwrap_or_else(|| clean_country.to_ascii_lowercase());
            let Some(safe_code) = sanitize_location(&code) else { return false };
            if !run_cli_ok(&cli, &["relay", "set", "location", safe_code]) {
                return false;
            }
            spawn_detached(&cli, &["connect"])
        }
        Provider::Windscribe => windscribe_cli().is_some_and(|e| spawn_detached(&e, &["connect", clean_country])),
        Provider::Tailscale => {
            let Some(cli) = tailscale_cli() else { return false };
            let Some(target) = find_tailscale_exit_target(clean_country) else { return false };
            spawn_detached(&cli, &["set", &format!("--exit-node={target}")])
        }
        _ => open_app_for(provider),
    }
}

pub fn disconnect_for(provider: Provider) -> bool {
    match provider {
        Provider::NordVpn => nord_exe().is_some_and(|e| spawn_detached(&e, &["-d"])),
        Provider::Mullvad => mullvad_cli().is_some_and(|e| spawn_detached(&e, &["disconnect"])),
        Provider::Windscribe => windscribe_cli().is_some_and(|e| spawn_detached(&e, &["disconnect"])),
        Provider::Tailscale => tailscale_cli().is_some_and(|e| spawn_detached(&e, &["set", "--exit-node="])),
        _ => open_app_for(provider),
    }
}

pub fn open_app_for(provider: Provider) -> bool {
    let exe = match provider {
        Provider::NordVpn => nord_exe(),
        Provider::Mullvad => mullvad_gui().or_else(mullvad_cli),
        Provider::ProtonVpn => proton_gui(),
        Provider::Tailscale => tailscale_gui().or_else(tailscale_cli),
        Provider::Windscribe => windscribe_gui(),
        Provider::WireGuard => wireguard_gui(),
        Provider::Generic | Provider::None => return false,
    };
    exe.is_some_and(|e| spawn_detached(&e, &[]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_converts_iso_codes() {
        assert_eq!(flag("FR"), "🇫🇷");
        assert_eq!(flag("ch"), "🇨🇭");
        assert_eq!(flag("US"), "🇺🇸");
        assert_eq!(flag(""), "");
        assert_eq!(flag("12"), "");
    }

    #[test]
    fn parses_telio_event_and_strips_port() {
        let log = r#"[22:06:30.817] [INF] [78] [TelioCallbacks] Telio event raised: {"State":"connecting","IsExit":true,"IsVpn":true,"Endpoint":"187.15.173.71:51820"}
[22:06:35.940] [INF] [78] [TelioCallbacks] Telio event raised: {"State":"connected","IsExit":true,"IsVpn":true,"Endpoint":"187.15.173.71:51820"}"#;
        assert_eq!(parse_telio_tail(log), Some(("connected".into(), "187.15.173.71".into())));
    }

    #[test]
    fn parses_servers_v2_locations_and_ips() {
        let sample = r#"{"Servers":[{"Name":"Switzerland #101","Station":"187.15.173.71","location_ids":[12]}],"Locations":[{"Id":12,"latitude":47.37,"longitude":8.54,"Country":{"Name":"Switzerland","Code":"CH","city":{"name":"Zurich"}}}]}"#;
        let cat = parse_servers_v2(sample).unwrap();
        assert_eq!(cat.countries, vec![Country { code: "CH".into(), name: "Switzerland".into(), lat: 47.37, lon: 8.54 }]);
        let m = cat.by_ip.get("187.15.173.71").unwrap();
        assert_eq!((m.code.as_str(), m.country.as_str(), m.city.as_str(), m.server.as_str()), ("CH", "Switzerland", "Zurich", "Switzerland #101"));
    }

    #[test]
    fn classifies_multi_vpn_adapters_and_skips_virtual_dev_nics() {
        assert_eq!(classify_adapter("NordLynx", "NordLynx Tunnel").map(|t| t.provider), Some(Provider::NordVpn));
        assert_eq!(classify_adapter("Mullvad", "Mullvad Tunnel").map(|t| t.provider), Some(Provider::Mullvad));
        assert_eq!(classify_adapter("ProtonVPN", "ProtonVPN Tunnel").map(|t| t.provider), Some(Provider::ProtonVpn));
        assert_eq!(classify_adapter("ProTUN", "Wintun Userspace Tunnel").map(|t| (t.provider, t.protocol)), Some((Provider::ProtonVpn, "ProTUN")));
        assert_eq!(classify_adapter("Tailscale", "Tailscale Tunnel").map(|t| t.provider), Some(Provider::Tailscale));
        assert_eq!(classify_adapter("SurfsharkWireGuard", "Wintun").map(|t| t.brand), Some("Surfshark"));
        assert_eq!(classify_adapter("CloudflareWARP", "Cloudflare WARP").map(|t| t.brand), Some("Cloudflare WARP"));
        assert_eq!(classify_adapter("vEthernet (WSL)", "Hyper-V Virtual Ethernet Adapter"), None);
    }

    #[test]
    fn parses_mullvad_windscribe_proton_and_tailscale() {
        let mv = "Connected\nRelay: ch-zrh-wg-001\nVisible location: Switzerland, Zurich. IPv4: 185.213.154.10\n";
        let (st, co, ci, srv, ip) = parse_mullvad_status(mv);
        assert_eq!((st, co.as_str(), ci.as_str(), srv.as_str(), ip.as_str()), (State::Connected, "Switzerland", "Zurich", "ch-zrh-wg-001", "185.213.154.10"));

        let ws = "Connect state: Connected: France - Paris\n";
        assert_eq!(parse_windscribe_status(ws), (State::Connected, "France".into(), "Paris".into(), String::new()));

        let ws_new = "Connection: Connected to Paris\nProtocol: WireGuard:443\n";
        assert_eq!(parse_windscribe_status(ws_new), (State::Connected, "Paris".into(), String::new(), "WireGuard".into()));

        let ws_locs = "France - Paris - Seine (10 Gbps)\nUS East - New York - Empire\nUS West - Seattle - Cobain (Pro)\nSpain - Madrid - Example (Disabled)\n";
        let parsed = parse_windscribe_locations(ws_locs);
        assert_eq!(parsed.countries.iter().map(|c| c.code.as_str()).collect::<Vec<_>>(), vec!["FR", "US"]);
        assert_eq!(parsed.city_to_country.get("paris").map(String::as_str), Some("France"));

        let pr = "2026-12-31 INFO Connected to CH#42 (185.159.157.1)";
        assert_eq!(parse_proton_log_tail(pr), Some(ProtonLog { state: State::Connected, code: "CH".into(), server: "CH#42".into(), ip: "185.159.157.1".into() }));

        let pr_v5 = "2027-01-01T00:04:09.056Z | INFO | CONN.CONNECT:TRIGGER | [CONNECTION_PROCESS] Status updated to Connected. Connected to server NL-FREE#228\n2027-01-01T00:04:09.065Z | INFO | PROCESS.COMM | Received connection details change while connected to server with IPv4 '80.79.6.92' IPv6 '-''";
        assert_eq!(parse_proton_log_tail(pr_v5), Some(ProtonLog { state: State::Connected, code: "NL".into(), server: "NL-FREE#228".into(), ip: "80.79.6.92".into() }));
        assert_eq!(parse_proton_server_code("US-CA#12"), Some("US".into()));
        assert_eq!(parse_proton_server_code("CH-US#1"), Some("US".into()));
        assert_eq!(parse_proton_server_code("CH-FREE#10"), Some("CH".into()));

        let pr_disc = format!("{pr_v5}\n2027-01-01T00:04:48.850Z | INFO | CONN.CONNECT:TRIGGER | [CONNECTION_PROCESS] Status updated to Disconnected.");
        assert_eq!(parse_proton_log_tail(&pr_disc).map(|l| l.state), Some(State::Disconnected));

        let ts = r#"{"ExitNodeStatus":{"ID":"n1","Online":true,"TailscaleIPs":["100.64.0.1/32"]},"Peer":{"k":{"ID":"n1","HostName":"jp-tyo","ExitNodeOption":true,"TailscaleIPs":["100.64.0.1"],"Location":{"Country":"Japan","CountryCode":"JP","City":"Tokyo"}}}}"#;
        let (st, co, code, ci, ip, list) = parse_tailscale_status(ts);
        assert_eq!((st, co.as_str(), code.as_str(), ci.as_str(), ip.as_str(), list.len()), (State::Connected, "Japan", "JP", "Tokyo", "100.64.0.1", 1));
    }

    #[test]
    fn normalizes_proxy_urls_and_validates_inputs() {
        assert_eq!(parse_proxy_input("http://127.0.0.1:7890/"), "127.0.0.1:7890");
        assert_eq!(parse_proxy_input("https://proxy.corp:8080"), "proxy.corp:8080");
        assert_eq!(parse_proxy_input("socks5://127.0.0.1:1080"), "socks=127.0.0.1:1080");
        assert_eq!(parse_proxy_input("socks=127.0.0.1:1080"), "socks=127.0.0.1:1080");
        assert_eq!(parse_proxy_input(" 127.0.0.1:8080 "), "127.0.0.1:8080");
        assert_eq!(parse_proxy_input(""), "");
        assert!(validate_proxy_server("127.0.0.1:7890"));
        assert!(validate_proxy_server("socks=127.0.0.1:1080"));
        assert!(!validate_proxy_server("127.0.0.1"));
        assert!(!validate_proxy_server("127.0.0.1:0"));
        assert!(!validate_proxy_server("bad host:8080"));
        assert_eq!(sanitize_location("France"), Some("France"));
        assert_eq!(sanitize_location("-c"), None);
        assert_eq!(sanitize_location("FR\n--evil"), None);
    }
}
