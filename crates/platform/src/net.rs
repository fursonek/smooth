//! Connection, Wi-Fi networks, Bluetooth.
use crate::Post;
use smooth_core::net::{self as info, Security};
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
    pub security: Security,
    pub known: bool,
    pub connected: bool,
    /// What Windows calls it; not always the name of the network.
    pub profile: String,
}
/// The Wi-Fi connection that is up now.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Link {
    /// Rates in Mbps.
    pub rx_mbps: u32,
    pub tx_mbps: u32,
    pub band: Option<&'static str>,
    pub channel: Option<u32>,
    pub security: Security,
    /// 0–100.
    pub signal: u32,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bluetooth {
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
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
    /// A look for networks is in progress.
    pub scanning: bool,
    /// The network being joined now, if any.
    pub connecting: Option<String>,
    /// The network that could not be joined last time.
    pub failed: Option<String>,
    pub devices: Vec<Bluetooth>,
    /// Details of the Wi-Fi connection that is up, if any.
    pub link: Option<Link>,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    /// Look around for networks and devices.
    Scan,
    /// Read the list once the scan has had time to finish.
    List,
    WifiPower(bool),
    BluetoothPower(bool),
    Connect(String, Option<String>),
    /// Forget the saved profile with this name.
    Forget(String),
    /// See whether joining this network has worked; the flag says a fresh profile
    /// was saved for it, and so many looks are left.
    Check(String, bool, u8),
    Disconnect,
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

/// Every Wi-Fi adapter this computer has.
struct Wlan {
    handle: HANDLE,
    interfaces: Vec<GUID>,
}
impl Wlan {
    fn open() -> Option<Wlan> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
                return None;
            }
            let mut l = std::ptr::null_mut();
            if WlanEnumInterfaces(h, None, &mut l) != 0 || l.is_null() {
                WlanCloseHandle(h, None);
                return None;
            }
            let count = (*l).dwNumberOfItems as usize;
            let interfaces: Vec<GUID> = std::slice::from_raw_parts((*l).InterfaceInfo.as_ptr(), count).iter().map(|i| i.InterfaceGuid).collect();
            WlanFreeMemory(l as _);
            if interfaces.is_empty() {
                WlanCloseHandle(h, None);
                return None;
            }
            Some(Wlan { handle: h, interfaces })
        }
    }
    fn list_on(&self, i: usize) -> std::result::Result<Vec<Wifi>, u32> {
        unsafe {
            let mut l = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.handle, &self.interfaces[i], 0, None, &mut l);
            if r != 0 || l.is_null() {
                return Err(r);
            }
            let mut out: Vec<Wifi> = vec![];
            for n in std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize) {
                let s = &n.dot11Ssid;
                let ssid = ssid_name(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]);
                if ssid.is_empty() {
                    continue;
                }
                let w = Wifi {
                    ssid,
                    signal: n.wlanSignalQuality,
                    security: if n.bSecurityEnabled.as_bool() { info::Security::from_windows(n.dot11DefaultAuthAlgorithm.0 as u32, n.dot11DefaultCipherAlgorithm.0 as u32) } else { Security::Open },
                    known: n.dwFlags & 2 != 0,
                    connected: n.dwFlags & 1 != 0,
                    profile: crate::util::text(&n.strProfileName),
                };
                match out.iter_mut().find(|o| o.ssid == w.ssid) {
                    Some(o) => {
                        o.signal = o.signal.max(w.signal);
                        o.known |= w.known;
                        // Two different ones can have the same name. Better to ask for a password in vain.
                        if w.security.secure() {
                            o.security = w.security;
                        }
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
    /// All networks of all adapters, as one list.
    fn list(&self) -> std::result::Result<Vec<Wifi>, u32> {
        let mut out: Vec<Wifi> = vec![];
        let mut err = 0;
        for i in 0..self.interfaces.len() {
            match self.list_on(i) {
                Ok(l) => {
                    for w in l {
                        match out.iter_mut().find(|o| o.ssid == w.ssid) {
                            Some(o) => {
                                o.signal = o.signal.max(w.signal);
                                o.known |= w.known;
                                if w.security.secure() {
                                    o.security = w.security;
                                }
                                if o.profile.is_empty() {
                                    o.profile = w.profile;
                                }
                                o.connected |= w.connected;
                            }
                            None => out.push(w),
                        }
                    }
                }
                Err(e) => {
                    if err == 0 {
                        err = e;
                    }
                }
            }
        }
        if out.is_empty() && err != 0 {
            return Err(err);
        }
        out.sort_by_key(|w| (!w.connected, !w.known, std::cmp::Reverse(w.signal)));
        Ok(out)
    }
    /// The connection that is up, with its speed, band and security.
    fn link(&self) -> Option<Link> {
        for iface in &self.interfaces {
            unsafe {
                let mut size = 0u32;
                let mut data = std::ptr::null_mut();
                let r = WlanQueryInterface(self.handle, iface, wlan_intf_opcode_current_connection, None, &mut size, &mut data, None);
                if r != 0 || data.is_null() {
                    continue;
                }
                let a = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                // wlan_interface_state_connected is 1.
                let connected = a.isState.0 == 1;
                let (assoc, sec) = (&a.wlanAssociationAttributes, &a.wlanSecurityAttributes);
                let out = connected.then(|| {
                    let (band, channel) = self.bss_frequency(iface, &assoc.dot11Bssid).and_then(info::band).map_or((None, None), |(b, c)| (Some(b), Some(c)));
                    Link {
                        rx_mbps: assoc.ulRxRate / 1000,
                        tx_mbps: assoc.ulTxRate / 1000,
                        band,
                        channel,
                        security: if sec.bSecurityEnabled.as_bool() { Security::from_windows(sec.dot11AuthAlgorithm.0 as u32, sec.dot11CipherAlgorithm.0 as u32) } else { Security::Open },
                        signal: assoc.wlanSignalQuality,
                    }
                });
                WlanFreeMemory(data);
                if out.is_some() {
                    return out;
                }
            }
        }
        None
    }
    /// Centre frequency in kHz of the basic service set this adapter is on.
    fn bss_frequency(&self, iface: &GUID, bssid: &[u8; 6]) -> Option<u32> {
        unsafe {
            let mut l = std::ptr::null_mut();
            if WlanGetNetworkBssList(self.handle, iface, None, dot11_BSS_type_any, false, None, &mut l) != 0 || l.is_null() {
                return None;
            }
            let entries = std::slice::from_raw_parts((*l).wlanBssEntries.as_ptr(), (*l).dwNumberOfItems as usize);
            let f = entries.iter().find(|e| &e.dot11Bssid == bssid).map(|e| e.ulChCenterFrequency);
            WlanFreeMemory(l as _);
            f
        }
    }
    /// `true` when a new password is being tried.
    fn connect(&self, ssid: &str, password: Option<&str>) -> bool {
        let found = self.interfaces.iter().enumerate().find_map(|(i, _)| self.list_on(i).ok().and_then(|l| l.into_iter().find(|w| w.ssid == ssid)).map(|w| (i, w)));
        // A hidden network is in no list; a password there means the usual kind of security.
        let (idx, security) = match &found {
            Some((i, w)) => (*i, w.security),
            None => (0, if password.is_some() { Security::Wpa2 } else { Security::Open }),
        };
        // An enterprise network needs an account in the settings of Windows, not a password here.
        if security == Security::Enterprise && found.as_ref().is_none_or(|(_, w)| !w.known) {
            return false;
        }
        let save = |xml: String, replace: bool| unsafe {
            let mut why = 0;
            WlanSetProfile(self.handle, &self.interfaces[idx], 0, &HSTRING::from(xml), None, replace, None, &mut why);
        };
        let name: String = match password {
            Some(p) => {
                save(profile(ssid, p, security), true);
                ssid.to_string()
            }
            None if found.as_ref().is_some_and(|(_, w)| w.known) => found.as_ref().map(|(_, w)| w.profile.clone()).unwrap_or_default(),
            None if !security.secure() => {
                save(profile(ssid, "", security), false);
                ssid.to_string()
            }
            None => return false,
        };
        let name = HSTRING::from(name);
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        unsafe { WlanConnect(self.handle, &self.interfaces[idx], &c, None) };
        true
    }
    fn forget(&self, profile: &str) {
        for iface in &self.interfaces {
            unsafe {
                WlanDeleteProfile(self.handle, iface, &HSTRING::from(profile), None);
            }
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
/// An SSID is arbitrary bytes, not always UTF-8. Keep a readable name where there is one.
fn ssid_name(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => String::from_utf8_lossy(bytes).replace('\u{FFFD}', "?"),
    }
}
fn profile(ssid: &str, password: &str, security: Security) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let (auth, cipher, key) = match security {
        Security::Open => ("open", "none", None),
        Security::Wep => ("open", "WEP", Some("networkKey")),
        Security::Wpa => ("WPAPSK", "TKIP", Some("passPhrase")),
        Security::Wpa3 => ("WPA3SAE", "AES", Some("passPhrase")),
        Security::Owe => ("OWE", "AES", None),
        Security::Wpa2 | Security::Enterprise => ("WPA2PSK", "AES", Some("passPhrase")),
    };
    let security = match key {
        Some(k) if !password.is_empty() => format!(
            "<authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>{k}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            esc(password)
        ),
        _ if matches!(security, Security::Owe) => format!("<authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption>"),
        _ => "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string(),
    };
    // Anybody can put up an open network with the same name, so those are never joined unasked.
    let mode = if password.is_empty() { "manual" } else { "auto" };
    let s = esc(ssid);
    format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{s}</name><SSIDConfig><SSID><name>{s}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security>{security}</security></MSM></WLANProfile>")
}

fn paired() -> Vec<Bluetooth> {
    const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
    const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
    let ask = |selector: Result<HSTRING>| -> Result<Vec<Bluetooth>> {
        let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone()].into();
        let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector?, &props)?.join()?;
        Ok(all
            .into_iter()
            .filter_map(|d| {
                let on = d.Properties().ok()?.Lookup(CONNECTED).ok().and_then(|v| v.cast::<windows::Foundation::IReference<bool>>().ok()?.Value().ok()).unwrap_or(false);
                Some(Bluetooth { name: d.Name().ok()?.to_string(), connected: on, battery: None })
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
        let mut cmd = Cmd::Refresh;
        loop {
            let scan = matches!(cmd, Cmd::Scan);
            let listing = matches!(cmd, Cmd::List);
            match cmd {
                Cmd::WifiPower(on) => {
                    if !on {
                        net.connecting = None;
                    }
                    power(RadioKind::WiFi, on);
                }
                Cmd::BluetoothPower(on) => power(RadioKind::Bluetooth, on),
                Cmd::Connect(ssid, pw) => {
                    net.failed = None;
                    let fresh = pw.is_some();
                    let started = Wlan::open().is_some_and(|w| w.connect(&ssid, pw.as_deref()));
                    net.connecting = started.then_some(ssid.clone());
                    if started {
                        later(&own, 1500, Cmd::Check(ssid, fresh, 10));
                    } else {
                        net.connecting = None;
                        net.failed = Some(ssid);
                    }
                    later(&own, 2500, Cmd::Scan);
                }
                Cmd::Forget(profile) => {
                    if let Some(w) = Wlan::open() {
                        w.forget(&profile);
                    }
                    later(&own, 0, Cmd::Scan);
                }
                Cmd::Check(ssid, fresh, left) if net.connecting.as_deref() == Some(ssid.as_str()) => match Wlan::open() {
                    Some(w) => {
                        let on = w.list().is_ok_and(|l| l.iter().any(|w| w.ssid == ssid && w.connected));
                        if on {
                            net.connecting = None;
                            later(&own, 0, Cmd::Scan);
                        } else if left > 0 {
                            later(&own, 1500, Cmd::Check(ssid, fresh, left - 1));
                        } else {
                            if fresh {
                                // A wrong password must not stay, or nobody would be asked for the right one.
                                w.forget(&ssid);
                            }
                            net.failed = Some(ssid);
                            net.connecting = None;
                            later(&own, 0, Cmd::Scan);
                        }
                    }
                    None => net.connecting = None,
                },
                // A later attempt or a cancel replaced this one.
                Cmd::Check(..) => {}
                Cmd::Disconnect => {
                    net.connecting = None;
                    unsafe {
                        if let Some(w) = Wlan::open() {
                            for iface in &w.interfaces {
                                WlanDisconnect(w.handle, iface, None);
                            }
                        }
                    }
                }
                _ => {}
            }
            status(&mut net);
            let on = |k| radio(k).map(|r| r.State().is_ok_and(|s| s == RadioState::On));
            (net.wifi, net.bluetooth) = (on(RadioKind::WiFi), on(RadioKind::Bluetooth));
            // The same source of signal for the bar and the panel.
            net.link = if net.wireless { Wlan::open().and_then(|w| w.link()) } else { None };
            if let Some(l) = &net.link {
                net.bars = info::bars(l.signal);
            }
            if scan {
                net.scanning = true;
                match Wlan::open() {
                    Some(w) => {
                        for iface in &w.interfaces {
                            unsafe { WlanScan(w.handle, iface, None, None, None) };
                        }
                        // A scan is not ready at once; read the list when it has had time.
                        later(&own, 1200, Cmd::List);
                    }
                    None => net.scanning = false,
                }
            }
            if listing {
                net.scanning = false;
                if let Some(w) = Wlan::open() {
                    match w.list() {
                        Ok(l) => {
                            net.networks = l;
                            net.blocked = false;
                        }
                        Err(e) => net.blocked = e == ERROR_ACCESS_DENIED.0,
                    }
                }
                net.devices = if net.bluetooth == Some(true) { paired() } else { vec![] };
            }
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
    fn names_cannot_break_the_profile() {
        use smooth_core::net::Security;
        let p = super::profile("a<b>&\"c", "p&<w", Security::Wpa2);
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;c</name>") && p.contains("<keyMaterial>p&amp;&lt;w</keyMaterial>"));
        let open = super::profile("open", "", Security::Open);
        assert!(!open.contains("sharedKey") && open.contains(">manual<") && p.contains(">auto<"));
        assert!(p.contains("<authentication>WPA2PSK</authentication><encryption>AES</encryption>"));
    }
    #[test]
    fn newer_security_gets_its_own_profile() {
        use smooth_core::net::Security;
        let wpa3 = super::profile("home", "secret123", Security::Wpa3);
        assert!(wpa3.contains("<authentication>WPA3SAE</authentication><encryption>AES</encryption>") && wpa3.contains("<keyType>passPhrase</keyType>"));
        let wep = super::profile("old", "12345", Security::Wep);
        assert!(wep.contains("<encryption>WEP</encryption>") && wep.contains("<keyType>networkKey</keyType>"));
        let owe = super::profile("openish", "", Security::Owe);
        assert!(owe.contains("<authentication>OWE</authentication>") && !owe.contains("sharedKey"));
    }
    #[test]
    fn odd_ssid_bytes_stay_readable() {
        assert_eq!(super::ssid_name(b"Cafe"), "Cafe");
        assert!(!super::ssid_name(&[b'A', 0xff, b'B']).contains('\u{FFFD}'));
    }
}
