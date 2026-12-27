//! Connection, Wi-Fi networks, Bluetooth.
use crate::pair::{self, Near};
use crate::Post;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Devices::Radios::*;
use windows::Networking::Connectivity::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WiFi::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Wifi {
    pub ssid: String,
    /// 0–100.
    pub signal: u32,
    pub secure: bool,
    pub known: bool,
    pub connected: bool,
    /// What Windows calls it; not always the name of the network.
    pub profile: String,
    /// How it is protected, by the number Windows has for it.
    pub auth: i32,
}
impl Wifi {
    pub fn security(&self) -> &'static str {
        match DOT11_AUTH_ALGORITHM(self.auth) {
            DOT11_AUTH_ALGO_80211_SHARED_KEY => "WEP",
            DOT11_AUTH_ALGO_WPA | DOT11_AUTH_ALGO_WPA_PSK => "WPA",
            DOT11_AUTH_ALGO_RSNA => "WPA2 Enterprise",
            DOT11_AUTH_ALGO_RSNA_PSK => "WPA2",
            DOT11_AUTH_ALGO_WPA3_SAE => "WPA3",
            DOT11_AUTH_ALGO_WPA3 | DOT11_AUTH_ALGO_WPA3_ENT => "WPA3 Enterprise",
            _ => "",
        }
    }
}
/// More about one network, for whoever is looking at it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Info {
    pub ssid: String,
    /// Joined whenever it is near; `None` if it is not a saved one.
    pub auto: Option<bool>,
    /// Only once it was asked for. Empty: Windows does not tell.
    pub password: Option<String>,
    /// The rest is known of the network we are in only.
    pub interface: Option<GUID>,
    /// In MHz.
    pub frequency: u32,
    /// Down and up, in Mbit/s.
    pub speed: (u32, u32),
    pub mac: String,
    pub addresses: Vec<String>,
    pub gateway: String,
    /// The servers in use, and those somebody has chosen.
    pub dns: Vec<String>,
    pub chosen: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bluetooth {
    /// The number Windows knows the whole device by.
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    /// Makes sound, so it can be asked to connect.
    pub audio: bool,
    pub address: String,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Net {
    pub online: bool,
    /// Name of the connection; the network's name on Wi-Fi.
    pub name: String,
    pub wireless: bool,
    /// 0–4.
    pub bars: u8,
    /// `None`: this computer has no such radio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub networks: Vec<Wifi>,
    pub scanning: bool,
    /// Windows wants the location permission before it lists networks.
    pub blocked: bool,
    /// The network that could not be joined last time.
    pub failed: Option<String>,
    /// The one that is just being joined.
    pub joining: Option<String>,
    pub info: Option<Box<Info>>,
    pub devices: Vec<Bluetooth>,
    /// The device that is just being connected or let go, and which of the two.
    pub pairing: Option<(String, bool)>,
    /// The device that did not answer last time.
    pub missed: Option<String>,
    /// Devices that could be paired, and whether more are being looked for.
    pub near: Vec<Near>,
    pub seeking: bool,
    /// The number to compare with the one on the device, or, if not asked about, to type there.
    pub pin: Option<(String, bool)>,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    /// Look around for Wi-Fi networks.
    Scan,
    Scanned(Instant),
    /// List paired Bluetooth devices.
    Devices,
    WifiPower(bool),
    BluetoothPower(bool),
    Connect(String, Option<String>),
    /// See whether joining this network has worked, and whether to forget it if not; so many looks are left.
    Check(String, bool, u8),
    Disconnect,
    Forget(String),
    /// Join it unasked, or not.
    Auto(String, bool),
    /// Somebody looks at this network, or at none any more.
    Look(Option<String>),
    /// Tell the password of the network that is being looked at.
    Password,
    /// Connect a paired device, or let it go.
    Device(String, bool),
    /// See whether that has worked; so many looks are left.
    CheckDevice(String, bool, u8),
    /// Look for new devices. Unless somebody asked for it, not while one is connected: music could stumble.
    Seek(bool),
    /// The search is over: it saw everything there is, or nobody looks any more.
    SeekEnd(bool),
    Found(Near),
    Pair(String),
    Pin(String, String, bool),
    /// Whether the numbers are the same.
    Answer(bool),
    Paired(String, bool),
    ForgetDevice(String),
}

fn radio(kind: RadioKind) -> Option<Radio> {
    Radio::GetRadiosAsync().ok()?.join().ok()?.into_iter().find(|r| r.Kind().is_ok_and(|k| k == kind))
}
fn power(kind: RadioKind, on: bool) {
    let _ = Radio::RequestAccessAsync().and_then(|a| a.join());
    if let Some(r) = radio(kind) {
        let _ = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|a| a.join());
    }
}

fn status(n: &mut Net) {
    (n.online, n.name, n.wireless, n.bars) = (false, String::new(), false, 0);
    let Ok(p) = NetworkInformation::GetInternetConnectionProfile() else { return };
    n.online = p.GetNetworkConnectivityLevel().is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess);
    n.wireless = p.IsWlanConnectionProfile().unwrap_or(false);
    n.name = p.ProfileName().map(|s| s.to_string()).unwrap_or_default();
    n.bars = p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4).min(4);
}

struct Entry {
    wifi: Wifi,
    auth: DOT11_AUTH_ALGORITHM,
    cipher: DOT11_CIPHER_ALGORITHM,
}
struct Wlan {
    handle: HANDLE,
    interface: GUID,
}
impl Wlan {
    fn open() -> Option<Wlan> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
                return None;
            }
            let mut l = std::ptr::null_mut();
            let mut w = Wlan { handle: h, interface: GUID::zeroed() };
            if WlanEnumInterfaces(h, None, &mut l) != 0 || l.is_null() {
                return None;
            }
            let ifaces = std::slice::from_raw_parts((*l).InterfaceInfo.as_ptr(), (*l).dwNumberOfItems as usize);
            let picked = ifaces
                .iter()
                .find(|i| i.isState == wlan_interface_state_connected)
                .or_else(|| ifaces.iter().find(|i| i.isState != wlan_interface_state_not_ready))
                .or_else(|| ifaces.first())
                .map(|i| i.InterfaceGuid);
            WlanFreeMemory(l as _);
            picked.map(|interface| {
                w.interface = interface;
                w
            })
        }
    }
    fn entries(&self) -> std::result::Result<Vec<Entry>, u32> {
        unsafe {
            let mut l = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.handle, &self.interface, 0, None, &mut l);
            if r != 0 || l.is_null() {
                return Err(r);
            }
            let mut out: Vec<Entry> = vec![];
            for n in std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize) {
                let s = &n.dot11Ssid;
                let ssid = String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).into_owned();
                if ssid.is_empty() {
                    continue;
                }
                let w = Wifi {
                    ssid,
                    signal: n.wlanSignalQuality,
                    secure: n.bSecurityEnabled.as_bool(),
                    known: n.dwFlags & 2 != 0,
                    connected: n.dwFlags & 1 != 0,
                    profile: crate::util::text(&n.strProfileName),
                    auth: n.dot11DefaultAuthAlgorithm.0,
                };
                match out.iter_mut().find(|o| o.wifi.ssid == w.ssid) {
                    Some(o) => {
                        if (!o.wifi.secure && w.secure) || (w.secure == o.wifi.secure && w.signal > o.wifi.signal) {
                            o.auth = n.dot11DefaultAuthAlgorithm;
                            o.cipher = n.dot11DefaultCipherAlgorithm;
                        }
                        o.wifi.signal = o.wifi.signal.max(w.signal);
                        o.wifi.known |= w.known;
                        // Two different ones can have the same name. Better to ask for a password in vain.
                        o.wifi.secure |= w.secure;
                        if o.wifi.profile.is_empty() {
                            o.wifi.profile = w.profile;
                        }
                        o.wifi.connected |= w.connected;
                    }
                    None => out.push(Entry { wifi: w, auth: n.dot11DefaultAuthAlgorithm, cipher: n.dot11DefaultCipherAlgorithm }),
                }
            }
            WlanFreeMemory(l as _);
            out.sort_by_key(|e| (!e.wifi.connected, !e.wifi.known, std::cmp::Reverse(e.wifi.signal)));
            Ok(out)
        }
    }
    fn read(&self, net: &mut Net) {
        match self.list() {
            Ok(l) => (net.networks, net.blocked) = (l, false),
            Err(e) => net.blocked = e == ERROR_ACCESS_DENIED.0,
        }
    }
    fn list(&self) -> std::result::Result<Vec<Wifi>, u32> {
        self.entries().map(|v| v.into_iter().map(|e| e.wifi).collect())
    }
    /// `Some(forget_on_fail)` when a connection attempt started.
    fn connect(&self, ssid: &str, password: Option<&str>) -> Option<bool> {
        let entries = self.entries().unwrap_or_default();
        // Gone since the list was shown.
        let e = entries.iter().find(|e| e.wifi.ssid == ssid)?;
        let save = |xml: String, replace: bool| unsafe {
            let mut why = 0;
            WlanSetProfile(self.handle, &self.interface, 0, &HSTRING::from(xml), None, replace, None, &mut why) == 0
        };
        let (name, forget_on_fail) = match password {
            Some(p) => {
                let xml = profile_for(ssid, p, e.auth, e.cipher)?;
                if !save(xml, true) {
                    return None;
                }
                (ssid, !e.wifi.known)
            }
            None if e.wifi.known => (e.wifi.profile.as_str(), false),
            None if !e.wifi.secure => {
                let xml = profile_for(ssid, "", e.auth, e.cipher)?;
                if !save(xml, false) {
                    return None;
                }
                (ssid, false)
            }
            None => return None,
        };
        let name = HSTRING::from(name);
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        if unsafe { WlanConnect(self.handle, &self.interface, &c, None) } != 0 {
            if forget_on_fail {
                self.forget(ssid);
            }
            return None;
        }
        Some(forget_on_fail)
    }
    /// What Windows has saved about a network, with its password in the clear if it may tell.
    fn saved(&self, profile: &str, clear: bool) -> Option<String> {
        unsafe {
            let (mut xml, mut flags) = (PWSTR::null(), if clear { WLAN_PROFILE_GET_PLAINTEXT_KEY } else { 0 });
            if WlanGetProfile(self.handle, &self.interface, &HSTRING::from(profile), None, &mut xml, Some(&mut flags), None) != 0 || xml.is_null() {
                return None;
            }
            let s = xml.to_string().ok();
            WlanFreeMemory(xml.0 as _);
            s
        }
    }
    fn auto(&self, profile: &str, on: bool) {
        let mode = |on| format!("<connectionMode>{}</connectionMode>", if on { "auto" } else { "manual" });
        let Some(xml) = self.saved(profile, false) else { return };
        let mut why = 0;
        unsafe { WlanSetProfile(self.handle, &self.interface, 0, &HSTRING::from(xml.replace(&mode(!on), &mode(on))), None, true, None, &mut why) };
    }
    fn info(&self, ssid: &str, clear: bool) -> Info {
        let mut out = Info { ssid: ssid.into(), ..Default::default() };
        let list = self.list().unwrap_or_default();
        let w = list.iter().find(|w| w.ssid == ssid);
        let profile = w.map(|w| w.profile.as_str()).filter(|p| !p.is_empty()).unwrap_or(ssid);
        if let Some(xml) = self.saved(profile, clear) {
            out.auto = tag(&xml, "connectionMode").map(|m| m == "auto");
            // A protected one is of no use to anybody.
            out.password = clear.then(|| tag(&xml, "keyMaterial").filter(|_| tag(&xml, "protected").as_deref() == Some("false")).unwrap_or_default());
        }
        if !w.is_some_and(|w| w.connected) {
            return out;
        }
        out.interface = Some(self.interface);
        unsafe {
            let (mut size, mut p) = (0, std::ptr::null_mut());
            if WlanQueryInterface(self.handle, &self.interface, wlan_intf_opcode_current_connection, None, &mut size, &mut p, None) == 0 && !p.is_null() {
                let a = (*(p as *const WLAN_CONNECTION_ATTRIBUTES)).wlanAssociationAttributes;
                WlanFreeMemory(p);
                out.speed = (a.ulRxRate / 1000, a.ulTxRate / 1000);
                let mut l = std::ptr::null_mut();
                if WlanGetNetworkBssList(self.handle, &self.interface, None, dot11_BSS_type_any, false, None, &mut l) == 0 && !l.is_null() {
                    let all = std::slice::from_raw_parts((*l).wlanBssEntries.as_ptr(), (*l).dwNumberOfItems as usize);
                    out.frequency = all.iter().find(|b| b.dot11Bssid == a.dot11Bssid).map_or(0, |b| b.ulChCenterFrequency / 1000);
                    WlanFreeMemory(l as _);
                }
            }
        }
        addresses(self.interface, &mut out);
        out.chosen = crate::dns::chosen(self.interface);
        out
    }
    fn forget(&self, profile: &str) {
        unsafe {
            WlanDeleteProfile(self.handle, &self.interface, &HSTRING::from(profile), None);
        }
    }
}
impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.handle, None);
        }
    }
}

// WlanScan returns before Windows has a new list. Keep the handle until the
// answer, without holding up requests to join a network or switch Wi-Fi off.
struct Scan {
    // Dropped first: WlanCloseHandle waits for callbacks using `notice`.
    wlan: Wlan,
    notice: Arc<Notice>,
}
struct Notice {
    interface: GUID,
    until: Instant,
    tx: Sender<Cmd>,
}
unsafe extern "system" fn scanned(data: *mut L2_NOTIFICATION_DATA, context: *mut std::ffi::c_void) {
    let (Some(d), Some(n)) = (unsafe { data.as_ref() }, unsafe { context.cast::<Notice>().as_ref() }) else { return };
    if d.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM || d.InterfaceGuid != n.interface {
        return;
    }
    let code = WLAN_NOTIFICATION_ACM(d.NotificationCode as i32);
    if code == wlan_notification_acm_scan_complete || code == wlan_notification_acm_scan_fail {
        let _ = n.tx.send(Cmd::Scanned(n.until));
    }
}
impl Scan {
    fn start(wlan: Wlan, tx: Sender<Cmd>) -> Option<Self> {
        let notice = Arc::new(Notice { interface: wlan.interface, until: Instant::now() + Duration::from_secs(4), tx });
        let scan = Self { wlan, notice };
        let w = &scan.wlan;
        unsafe {
            // If notifications are unavailable the deadline still gives us one fresh read.
            WlanRegisterNotification(w.handle, WLAN_NOTIFICATION_SOURCE_ACM, false, Some(scanned), Some(Arc::as_ptr(&scan.notice).cast()), None, None);
            (WlanScan(w.handle, &w.interface, None, None, None) == 0).then_some(scan)
        }
    }
    fn next(rx: &Receiver<Cmd>, until: Option<Instant>) -> Option<Cmd> {
        let Some(until) = until else { return rx.recv().ok() };
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => Some(Cmd::Scanned(until)),
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }
}

/// What is between `<name>` and `</name>` the first time.
fn tag(xml: &str, name: &str) -> Option<String> {
    let s = xml.split_once(&format!("<{name}>"))?.1.split_once(&format!("</{name}>"))?.0;
    Some(s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"))
}
fn addresses(interface: GUID, out: &mut Info) {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    use windows::Win32::NetworkManagement::IpHelper::*;
    use windows::Win32::Networking::WinSock::*;
    let read = |s: &SOCKET_ADDRESS| unsafe {
        let p = s.lpSockaddr;
        if p.is_null() {
            return None;
        }
        match (*p).sa_family {
            AF_INET => Some(IpAddr::from(Ipv4Addr::from((*(p as *const SOCKADDR_IN)).sin_addr.S_un.S_addr.to_ne_bytes()))),
            AF_INET6 => Some(IpAddr::from(Ipv6Addr::from((*(p as *const SOCKADDR_IN6)).sin6_addr.u.Byte))),
            _ => None,
        }
    };
    let name = format!("{{{interface:?}}}");
    unsafe {
        let mut size = 16 * 1024u32;
        for _ in 0..3 {
            let mut buf = vec![0u64; size.div_ceil(8) as usize];
            let first = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
            let r = GetAdaptersAddresses(AF_UNSPEC.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST, None, Some(first), &mut size);
            if r == ERROR_BUFFER_OVERFLOW.0 {
                continue;
            }
            if r != 0 {
                return;
            }
            let mut a = first as *const IP_ADAPTER_ADDRESSES_LH;
            while let Some(x) = a.as_ref() {
                a = x.Next;
                if !x.AdapterName.to_string().is_ok_and(|n| n.eq_ignore_ascii_case(&name)) {
                    continue;
                }
                out.mac = x.PhysicalAddress[..(x.PhysicalAddressLength as usize).min(8)].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":");
                let mut u = x.FirstUnicastAddress as *const IP_ADAPTER_UNICAST_ADDRESS_LH;
                while let Some(v) = u.as_ref() {
                    u = v.Next;
                    // Every adapter has a local one, which says nothing.
                    out.addresses.extend(read(&v.Address).filter(|i| !matches!(i, IpAddr::V6(v) if v.segments()[0] & 0xffc0 == 0xfe80)).map(|i| i.to_string()));
                }
                let mut d = x.FirstDnsServerAddress as *const IP_ADAPTER_DNS_SERVER_ADDRESS_XP;
                while let Some(v) = d.as_ref() {
                    d = v.Next;
                    out.dns.extend(read(&v.Address).map(|i| i.to_string()));
                }
                out.gateway = x.FirstGatewayAddress.as_ref().and_then(|g| read(&g.Address)).map(|i| i.to_string()).unwrap_or_default();
            }
            return;
        }
    }
}
fn profile_for(ssid: &str, password: &str, auth: DOT11_AUTH_ALGORITHM, cipher: DOT11_CIPHER_ALGORITHM) -> Option<String> {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let enc = if cipher == DOT11_CIPHER_ALGO_TKIP { "TKIP" } else { "AES" };
    let (auth_name, enc_name, mode, has_key) = match auth {
        DOT11_AUTH_ALGO_80211_OPEN => ("open", "none", "manual", false),
        DOT11_AUTH_ALGO_WPA3_SAE => ("WPA3SAE", "AES", "auto", true),
        DOT11_AUTH_ALGO_RSNA_PSK => ("WPA2PSK", enc, "auto", true),
        DOT11_AUTH_ALGO_WPA_PSK => ("WPAPSK", enc, "auto", true),
        _ => return None,
    };
    if has_key && password.is_empty() {
        return None;
    }
    let key = if has_key { format!("<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", esc(password)) } else { String::new() };
    // Anybody can put up an open network with the same name, so those are never joined unasked.
    let s = esc(ssid);
    Some(format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{s}</name><SSIDConfig><SSID><name>{s}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security><authEncryption><authentication>{auth_name}</authentication><encryption>{enc_name}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"))
}

fn paired() -> Vec<Bluetooth> {
    const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
    const CONTAINER: &HSTRING = h!("System.Devices.Aep.ContainerId");
    const ADDRESS: &HSTRING = h!("System.Devices.Aep.DeviceAddress");
    const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
    let ask = |selector: Result<HSTRING>| -> Result<Vec<Bluetooth>> {
        let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone(), CONTAINER.clone(), ADDRESS.clone()].into();
        let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector?, &props)?.join()?;
        Ok(all
            .into_iter()
            .filter_map(|d| {
                let p = d.Properties().ok()?;
                let on = p.Lookup(CONNECTED).ok().and_then(|v| v.cast::<windows::Foundation::IReference<bool>>().ok()?.Value().ok()).unwrap_or(false);
                let address = p.Lookup(ADDRESS).ok().and_then(|v| v.cast::<windows::Foundation::IReference<HSTRING>>().ok()?.Value().ok()).unwrap_or_default().to_string().to_uppercase();
                Some(Bluetooth { id: pair::container(&d), name: d.Name().ok()?.to_string(), connected: on, battery: None, audio: false, address })
            })
            .collect())
    };
    let mut out = ask(BluetoothDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default();
    for d in ask(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default() {
        match out.iter_mut().find(|o| o.name == d.name) {
            Some(o) => o.connected |= d.connected,
            None => out.push(d),
        }
    }
    // Battery levels hang on a driver-level device with a similar name.
    if out.iter().any(|d| d.connected) {
        let levels = || -> Result<Vec<(String, u8)>> {
            let props: windows_collections::IIterable<HSTRING> = vec![BATTERY.clone()].into();
            let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(h!("System.Devices.DeviceInstanceId:~<\"BTH\""), &props, DeviceInformationKind::Device)?.join()?;
            Ok(all
                .into_iter()
                .filter_map(|d| {
                    let v = d.Properties().ok()?.Lookup(BATTERY).ok()?.cast::<windows::Foundation::IReference<u8>>().ok()?.Value().ok()?;
                    Some((d.Name().ok()?.to_string(), v))
                })
                .collect())
        };
        for (name, v) in levels().unwrap_or_default() {
            if let Some(d) = out.iter_mut().find(|d| d.connected && name.starts_with(&d.name)) {
                d.battery = Some(v.min(100));
            }
        }
    }
    let audio = crate::headset::list();
    for d in &mut out {
        d.audio = audio.contains(&d.id);
    }
    out.retain(|d| !d.name.is_empty());
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    out
}

pub fn start(post: Post<Net>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("network", move || {
        let send = own.clone();
        let _ = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
            let _ = send.send(Cmd::Refresh);
            Ok(())
        }));
        for kind in [RadioKind::WiFi, RadioKind::Bluetooth] {
            if let Some(r) = radio(kind) {
                let send = own.clone();
                let _ = r.StateChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| {
                    let _ = send.send(Cmd::Refresh);
                    Ok(())
                }));
                // Keep it: the event dies with the object.
                std::mem::forget(r);
            }
        }
        let mut net = Net::default();
        let mut pending: Option<Scan> = None;
        let mut last = None;
        // The network somebody is looking at, and whether its password is to be seen.
        let mut look: Option<(String, bool)> = None;
        // The search for new devices, everything it has found, and what one of them asks.
        let (mut search, mut near, question): (Option<pair::Search>, Vec<Near>, _) = (None, vec![], pair::Question::default());
        // What this search has seen. Devices come and go while it runs; the list only changes at its end.
        let mut seen: Vec<String> = vec![];
        let mut cmd = Cmd::Refresh;
        loop {
            let scan = matches!(cmd, Cmd::Scan | Cmd::Forget(_));
            let devices = scan || matches!(cmd, Cmd::Devices);
            // They come by the dozen, and change nothing else.
            let small = matches!(cmd, Cmd::Found(_) | Cmd::Pin(..) | Cmd::Answer(_) | Cmd::SeekEnd(_));
            match cmd {
                Cmd::Scanned(until) => {
                    // An answer can arrive just after its timeout, even during another scan.
                    if let Some(done) = pending.take_if(|s| s.notice.until == until) {
                        done.wlan.read(&mut net);
                    }
                }
                Cmd::WifiPower(on) => power(RadioKind::WiFi, on),
                Cmd::BluetoothPower(on) => power(RadioKind::Bluetooth, on),
                Cmd::Connect(ssid, pw) => {
                    // The shell shows it as under way already, so it has to hear how it went in any case.
                    last = None;
                    (net.failed, net.joining) = (None, None);
                    match Wlan::open().and_then(|w| w.connect(&ssid, pw.as_deref())) {
                        Some(forget_on_fail) => {
                            net.joining = Some(ssid.clone());
                            later(&own, 700, Cmd::Check(ssid, forget_on_fail, 21));
                        }
                        None => net.failed = Some(ssid),
                    }
                }
                Cmd::Check(ssid, new, left) if net.joining.as_ref() == Some(&ssid) => {
                    if let Some(w) = Wlan::open() {
                        let on = w.list().is_ok_and(|l| l.iter().any(|w| w.ssid == ssid && w.connected));
                        if !on && left > 0 {
                            later(&own, 700, Cmd::Check(ssid, new, left - 1));
                        } else {
                            net.joining = None;
                            if !on {
                                if new {
                                    // A wrong password must not stay, or nobody would be asked for the right one.
                                    w.forget(&ssid);
                                }
                                net.failed = Some(ssid);
                            }
                            later(&own, 0, Cmd::Scan);
                        }
                    } else {
                        net.joining = None;
                    }
                }
                Cmd::Forget(ssid) => {
                    if let Some(w) = Wlan::open() {
                        let name = w.list().ok().and_then(|l| l.into_iter().find(|n| n.ssid == ssid && !n.profile.is_empty())).map_or(ssid, |n| n.profile);
                        w.forget(&name);
                    }
                    // Leaving it takes a moment.
                    later(&own, 800, Cmd::Scan);
                }
                Cmd::Auto(ssid, on) => {
                    if let Some(w) = Wlan::open() {
                        let name = w.list().ok().and_then(|l| l.into_iter().find(|n| n.ssid == ssid && !n.profile.is_empty())).map_or(ssid, |n| n.profile);
                        w.auto(&name, on);
                    }
                    last = None;
                }
                Cmd::Look(ssid) => look = ssid.map(|s| (s, false)),
                Cmd::Password => look = look.map(|(s, seen)| (s, !seen)),
                Cmd::Disconnect => unsafe {
                    if let Some(w) = Wlan::open() {
                        WlanDisconnect(w.handle, &w.interface, None);
                    }
                    net.joining = None;
                    later(&own, 500, Cmd::Scan);
                },
                Cmd::Device(id, on) => {
                    // The shell shows it as under way already, so it has to hear how it went in any case.
                    last = None;
                    (net.missed, net.pairing) = (None, None);
                    if crate::headset::ask(&id, on) {
                        net.pairing = Some((id.clone(), on));
                        later(&own, 700, Cmd::CheckDevice(id, on, 14));
                    } else {
                        net.missed = Some(id);
                    }
                }
                Cmd::CheckDevice(id, on, left) if net.pairing.as_ref() == Some(&(id.clone(), on)) => {
                    net.devices = paired();
                    if net.devices.iter().any(|d| d.id == id && d.connected == on) {
                        net.pairing = None;
                    } else if left > 0 {
                        later(&own, 900, Cmd::CheckDevice(id, on, left - 1));
                    } else {
                        (net.pairing, net.missed) = (None, Some(id));
                    }
                }
                Cmd::Seek(asked) => {
                    last = None;
                    if asked || !paired().iter().any(|d| d.connected) {
                        seen.clear();
                        search = pair::Search::start(&own).ok();
                    }
                }
                // One that was let go before its end has nothing to say.
                Cmd::SeekEnd(all) => {
                    if search.take().is_some() && all {
                        near.retain(|n| seen.contains(&n.id));
                    }
                }
                Cmd::Found(n) => {
                    seen.push(n.id.clone());
                    pair::add(&mut near, n);
                }
                Cmd::Pair(id) => {
                    last = None;
                    // Looking around gets in the way of it.
                    search = None;
                    (net.missed, net.pin, net.pairing) = (None, None, Some((id.clone(), true)));
                    pair::pair(&own, id, &question);
                }
                Cmd::Pin(id, pin, ask) if net.pairing.as_ref().is_some_and(|p| p.0 == id) => net.pin = Some((pin, ask)),
                Cmd::Answer(yes) => {
                    net.pin = None;
                    question.answer(yes);
                }
                Cmd::Paired(id, ok) => {
                    last = None;
                    if net.pairing.as_ref().is_some_and(|p| p.0 == id) {
                        (net.pairing, net.pin) = (None, None);
                    }
                    if ok {
                        near.retain(|n| n.id != id);
                        // It connects by itself, a little later.
                        for ms in [300, 2500, 6000] {
                            later(&own, ms, Cmd::Scan);
                        }
                    } else {
                        net.missed = Some(id);
                    }
                }
                Cmd::ForgetDevice(id) => {
                    let tx = own.clone();
                    crate::util::thread("forget", move || {
                        pair::forget(&id);
                        let _ = tx.send(Cmd::Scan);
                    });
                }
                _ => {}
            }
            net.seeking = search.is_some();
            if small {
                net.near = pair::worth(&near, &net.devices);
                if last.as_ref() != Some(&net) {
                    last = Some(net.clone());
                    post(net.clone());
                }
                cmd = match rx.recv() {
                    Ok(c) => c,
                    Err(_) => break,
                };
                continue;
            }
            status(&mut net);
            let on = |k| radio(k).map(|r| r.State().is_ok_and(|s| s == RadioState::On));
            (net.wifi, net.bluetooth) = (on(RadioKind::WiFi), on(RadioKind::Bluetooth));
            if net.wifi != Some(true) {
                pending = None;
            } else if scan {
                if let Some(w) = Wlan::open() {
                    w.read(&mut net);
                    if !net.blocked && pending.is_none() {
                        pending = Scan::start(w, own.clone());
                    }
                }
            }
            net.scanning = pending.is_some();
            if devices {
                net.devices = if net.bluetooth == Some(true) { paired() } else { vec![] };
            }
            if net.bluetooth != Some(true) {
                (search, net.seeking) = (None, false);
                near.clear();
            }
            net.near = pair::worth(&near, &net.devices);
            net.info = look.as_ref().and_then(|(s, clear)| Some(Box::new(Wlan::open()?.info(s, *clear))));
            if last.as_ref() != Some(&net) {
                last = Some(net.clone());
                post(net.clone());
            }
            let Some(c) = Scan::next(&rx, pending.as_ref().map(|s| s.notice.until)) else { break };
            cmd = c;
        }
    });
    tx
}
fn later(tx: &Sender<Cmd>, ms: u64, c: Cmd) {
    let tx = tx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        let _ = tx.send(c);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_again_only_when_our_adapter_finishes_scanning() {
        let (tx, rx) = channel();
        let n = Notice { interface: GUID::from_u128(1), until: Instant::now(), tx };
        let notify = |interface, code: WLAN_NOTIFICATION_ACM| {
            let mut data = L2_NOTIFICATION_DATA { NotificationSource: WLAN_NOTIFICATION_SOURCE_ACM, NotificationCode: code.0 as u32, InterfaceGuid: interface, ..Default::default() };
            unsafe { scanned(&mut data, std::ptr::from_ref(&n).cast_mut().cast()) };
        };
        notify(GUID::from_u128(2), wlan_notification_acm_scan_complete);
        notify(n.interface, wlan_notification_acm_connection_complete);
        assert!(rx.try_recv().is_err());
        for code in [wlan_notification_acm_scan_complete, wlan_notification_acm_scan_fail] {
            notify(n.interface, code);
            assert!(matches!(rx.try_recv(), Ok(Cmd::Scanned(t)) if t == n.until));
        }
    }

    #[test]
    fn a_missing_notification_leaves_other_requests_free_and_still_updates_the_list() {
        let (tx, rx) = channel();
        tx.send(Cmd::Disconnect).unwrap();
        assert!(matches!(Scan::next(&rx, Some(Instant::now() + Duration::from_secs(4))), Some(Cmd::Disconnect)));
        let until = Instant::now();
        assert!(matches!(Scan::next(&rx, Some(until)), Some(Cmd::Scanned(t)) if t == until));
    }
    #[test]
    fn open_profile() {
        let p = profile_for("open", "", DOT11_AUTH_ALGO_80211_OPEN, DOT11_CIPHER_ALGO_NONE).unwrap();
        assert!(
            p.contains("<authentication>open</authentication>") && p.contains("<encryption>none</encryption>") && p.contains("<connectionMode>manual</connectionMode>") && !p.contains("sharedKey")
        );
    }
    #[test]
    fn wpa2_and_wpa_profiles() {
        let wpa2_aes = profile_for("home", "secret", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(
            wpa2_aes.contains("<authentication>WPA2PSK</authentication>")
                && wpa2_aes.contains("<encryption>AES</encryption>")
                && wpa2_aes.contains("<connectionMode>auto</connectionMode>")
                && wpa2_aes.contains("<keyMaterial>secret</keyMaterial>")
        );
        let wpa2_tkip = profile_for("home", "secret", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_TKIP).unwrap();
        assert!(wpa2_tkip.contains("<authentication>WPA2PSK</authentication>") && wpa2_tkip.contains("<encryption>TKIP</encryption>"));
        let wpa_aes = profile_for("old", "secret", DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(wpa_aes.contains("<authentication>WPAPSK</authentication>") && wpa_aes.contains("<encryption>AES</encryption>"));
        let wpa_tkip = profile_for("old", "secret", DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_TKIP).unwrap();
        assert!(wpa_tkip.contains("<authentication>WPAPSK</authentication>") && wpa_tkip.contains("<encryption>TKIP</encryption>"));
    }
    #[test]
    fn wpa3_sae_profile() {
        let p = profile_for("modern", "secret", DOT11_AUTH_ALGO_WPA3_SAE, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(
            p.contains("<authentication>WPA3SAE</authentication>") && p.contains("<encryption>AES</encryption>") && p.contains("<connectionMode>auto</connectionMode>") && p.contains("<sharedKey>")
        );
    }
    #[test]
    #[ignore = "shows the network this computer is in, without its password"]
    fn where_we_are() {
        let w = super::Wlan::open().unwrap();
        let on = w.list().unwrap().into_iter().find(|w| w.connected).unwrap();
        let i = w.info(&on.ssid, true);
        println!("{} {:?}, password told: {}", on.security(), super::Info { password: None, ..i.clone() }, i.password.is_some_and(|p| !p.is_empty()));
    }
    #[test]
    #[ignore = "shows what is paired with this computer"]
    fn what_is_paired() {
        unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).unwrap() };
        println!("{:#?}\n{:?}", super::paired(), crate::headset::list());
    }
    #[test]
    fn names_cannot_break_the_profile() {
        let p = profile_for("a<b>&\"c", "p&<w\">", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert_eq!((tag(&p, "keyMaterial").as_deref(), tag(&p, "authentication").as_deref()), (Some("p&<w\">"), Some("WPA2PSK")));
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;c</name>") && p.contains("<keyMaterial>p&amp;&lt;w&quot;&gt;</keyMaterial>"));
    }
    #[test]
    fn enterprise_and_empty_password_rejected() {
        for auth in [DOT11_AUTH_ALGO_RSNA, DOT11_AUTH_ALGO_WPA, DOT11_AUTH_ALGO_WPA3, DOT11_AUTH_ALGO_WPA3_ENT, DOT11_AUTH_ALGO_WPA3_ENT_192] {
            assert!(profile_for("corp", "secret", auth, DOT11_CIPHER_ALGO_CCMP).is_none());
        }
        for auth in [DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA_PSK, DOT11_AUTH_ALGO_WPA3_SAE] {
            assert!(profile_for("home", "", auth, DOT11_CIPHER_ALGO_CCMP).is_none());
        }
    }
}
