//! Connection, Wi-Fi networks, Bluetooth.
use crate::pair::{self, Near};
use crate::Post;
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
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
    /// Look around for networks and devices.
    Scan,
    WifiPower(bool),
    BluetoothPower(bool),
    Connect(String, Option<String>),
    /// See whether joining this network has worked, with a new password or not; so many looks are left.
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
            let found = (*l).dwNumberOfItems > 0;
            if found {
                w.interface = (*l).InterfaceInfo[0].InterfaceGuid;
            }
            WlanFreeMemory(l as _);
            found.then_some(w)
        }
    }
    fn list(&self) -> std::result::Result<Vec<Wifi>, u32> {
        unsafe {
            let mut l = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.handle, &self.interface, 0, None, &mut l);
            if r != 0 || l.is_null() {
                return Err(r);
            }
            let mut out: Vec<Wifi> = vec![];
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
                match out.iter_mut().find(|o| o.ssid == w.ssid) {
                    Some(o) => {
                        o.signal = o.signal.max(w.signal);
                        o.known |= w.known;
                        // Two different ones can have the same name. Better to ask for a password in vain.
                        o.secure |= w.secure;
                        if o.profile.is_empty() {
                            o.profile = w.profile;
                        }
                        o.connected |= w.connected;
                    }
                    None => out.push(w),
                }
            }
            WlanFreeMemory(l as _);
            out.sort_by_key(|w| (!w.connected, !w.known, std::cmp::Reverse(w.signal)));
            Ok(out)
        }
    }
    /// Whether it was worth a try.
    fn connect(&self, ssid: &str, password: Option<&str>) -> bool {
        let list = self.list().unwrap_or_default();
        // Gone since the list was shown.
        let Some(w) = list.iter().find(|w| w.ssid == ssid) else { return false };
        let wpa3 = w.auth == DOT11_AUTH_ALGO_WPA3_SAE.0;
        let save = |xml: String, replace: bool| unsafe {
            let mut why = 0;
            WlanSetProfile(self.handle, &self.interface, 0, &HSTRING::from(xml), None, replace, None, &mut why);
        };
        let name = match password {
            Some(p) => {
                save(profile(ssid, p, wpa3), true);
                ssid
            }
            None if w.known => &w.profile,
            None if !w.secure => {
                save(profile(ssid, "", false), false);
                ssid
            }
            None => return false,
        };
        let name = HSTRING::from(name);
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        unsafe { WlanConnect(self.handle, &self.interface, &c, None) == 0 }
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
fn profile(ssid: &str, password: &str, wpa3: bool) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let security = if password.is_empty() {
        "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string()
    } else {
        format!("<authEncryption><authentication>{}</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", if wpa3 { "WPA3SAE" } else { "WPA2PSK" }, esc(password))
    };
    // Anybody can put up an open network with the same name, so those are never joined unasked.
    let mode = if password.is_empty() { "manual" } else { "auto" };
    let s = esc(ssid);
    format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{s}</name><SSIDConfig><SSID><name>{s}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security>{security}</security></MSM></WLANProfile>")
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
            // They come by the dozen, and change nothing else.
            let small = matches!(cmd, Cmd::Found(_) | Cmd::Pin(..) | Cmd::Answer(_) | Cmd::SeekEnd(_));
            match cmd {
                Cmd::WifiPower(on) => power(RadioKind::WiFi, on),
                Cmd::BluetoothPower(on) => power(RadioKind::Bluetooth, on),
                Cmd::Connect(ssid, pw) => {
                    // The shell shows it as under way already, so it has to hear how it went in any case.
                    last = None;
                    (net.failed, net.joining) = (None, None);
                    if Wlan::open().is_some_and(|w| w.connect(&ssid, pw.as_deref())) {
                        net.joining = Some(ssid.clone());
                        later(&own, 700, Cmd::Check(ssid, pw.is_some(), 21));
                    } else {
                        net.failed = Some(ssid);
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
            if scan {
                if let Some(w) = Wlan::open() {
                    unsafe { WlanScan(w.handle, &w.interface, None, None, None) };
                    match w.list() {
                        Ok(l) => (net.networks, net.blocked) = (l, false),
                        Err(e) => net.blocked = e == ERROR_ACCESS_DENIED.0,
                    }
                }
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
            cmd = match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            };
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
        let p = super::profile("a<b>&\"c", "p&<w", false);
        assert_eq!((super::tag(&p, "keyMaterial").as_deref(), super::tag(&p, "authentication").as_deref()), (Some("p&<w"), Some("WPA2PSK")));
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;c</name>") && p.contains("<keyMaterial>p&amp;&lt;w</keyMaterial>"));
        let open = super::profile("open", "", false);
        assert!(!open.contains("sharedKey") && open.contains(">manual<") && p.contains(">auto<"));
    }
}
