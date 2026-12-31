//! Connection, Wi-Fi networks, Bluetooth.
use crate::Post;
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Devices::Radios::*;
use windows::Networking::Connectivity::*;
use windows::Win32::Devices::Properties::{DEVPKEY_DeviceInterface_FriendlyName, DEVPKEY_Device_FriendlyName};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::System::Com::*;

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
    /// Connected to a local network or captive portal without full internet access.
    pub limited: bool,
    /// Marked by Windows as a metered (fixed/variable cost) connection.
    pub metered: bool,
    /// Name of the connection; the network's name on Wi-Fi.
    pub name: String,
    pub wireless: bool,
    /// 0–4.
    pub bars: u8,
    /// 0–100 when connected over Wi-Fi.
    pub signal: Option<u8>,
    /// `"2.4 GHz"`, `"5 GHz"`, or `"6 GHz"` when known.
    pub band: String,
    pub channel: Option<u32>,
    /// `"WPA3"`, `"WPA2"`, `"WPA"`, `"WEP"`, `"Unsecured"`, etc.
    pub security: String,
    pub ip: String,
    pub gateway: String,
    pub dns: String,
    pub adapter: String,
    /// `None`: this computer has no such radio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub networks: Vec<Wifi>,
    /// Windows wants the location permission before it lists networks.
    pub blocked: bool,
    /// The network that could not be joined last time.
    pub failed: Option<String>,
    pub devices: Vec<Bluetooth>,
    /// Bluetooth device currently connecting or disconnecting.
    pub bt_busy: Option<String>,
    /// Bluetooth device whose last connect/disconnect attempt failed.
    pub bt_failed: Option<String>,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    /// Look around for networks and devices.
    Scan,
    WifiPower(bool),
    BluetoothPower(bool),
    BluetoothDevice(String, bool),
    BluetoothResult(String, bool, bool),
    BluetoothCheck(String, bool, u8),
    Connect(String, Option<String>),
    /// See whether joining this network has worked; so many looks are left.
    Check(String, u8),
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

fn band_from_freq(khz: u32) -> &'static str {
    match khz / 1000 {
        2400..=2500 => "2.4 GHz",
        5000..=5900 => "5 GHz",
        5925..=7125 => "6 GHz",
        _ => "",
    }
}

fn band_from_channel(ch: u32) -> &'static str {
    match ch {
        1..=14 => "2.4 GHz",
        32..=177 => "5 GHz",
        _ => "",
    }
}

fn auth_name(secured: bool, algo: i32) -> &'static str {
    if !secured {
        return "Unsecured";
    }
    match algo {
        1 => "WEP",
        2 => "WEP",
        3 => "WPA-Enterprise",
        4 => "WPA",
        6 => "WPA2-Enterprise",
        7 => "WPA2",
        8 => "WPA3-Enterprise",
        9 => "WPA3",
        10 => "OWE",
        11 => "WPA3-Enterprise",
        _ => "",
    }
}

fn ip_list_string(head: &IP_ADDR_STRING, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: *const IP_ADDR_STRING = head;
    unsafe {
        while !cur.is_null() && out.len() < limit {
            let s = std::ffi::CStr::from_ptr((*cur).IpAddress.String.as_ptr().cast()).to_string_lossy().trim().to_string();
            if !s.is_empty() && s != "0.0.0.0" && !out.contains(&s) {
                out.push(s);
            }
            cur = (*cur).Next;
        }
    }
    out
}

fn adapter_details(n: &mut Net) {
    (n.ip, n.gateway, n.dns, n.adapter) = (String::new(), String::new(), String::new(), String::new());
    unsafe {
        let mut if_index = 0u32;
        if GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut if_index) != 0 || if_index == 0 {
            return;
        }
        let mut row = MIB_IF_ROW2 { InterfaceIndex: if_index, ..Default::default() };
        if GetIfEntry2(&mut row).is_ok() {
            n.adapter = crate::util::text(&row.Description);
        }
        let mut size = 0u32;
        let rc = GetAdaptersInfo(None, &mut size);
        if (rc == ERROR_BUFFER_OVERFLOW.0 || rc == 0) && size > 0 {
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            if GetAdaptersInfo(Some(buf.as_mut_ptr().cast()), &mut size) == 0 {
                let mut cur: *const IP_ADAPTER_INFO = buf.as_ptr().cast();
                while !cur.is_null() {
                    if (*cur).Index == if_index {
                        n.ip = ip_list_string(&(*cur).IpAddressList, 1).into_iter().next().unwrap_or_default();
                        n.gateway = ip_list_string(&(*cur).GatewayList, 1).into_iter().next().unwrap_or_default();
                        if n.adapter.is_empty() {
                            n.adapter = std::ffi::CStr::from_ptr((*cur).Description.as_ptr().cast()).to_string_lossy().trim().to_string();
                        }
                        break;
                    }
                    cur = (*cur).Next;
                }
            }
        }
        let mut dsize = 0u32;
        let rc = GetPerAdapterInfo(if_index, None, &mut dsize);
        if (rc == ERROR_BUFFER_OVERFLOW.0 || rc == 0) && dsize > 0 {
            let mut buf = vec![0u64; (dsize as usize).div_ceil(8)];
            if GetPerAdapterInfo(if_index, Some(buf.as_mut_ptr().cast()), &mut dsize) == 0 {
                let info: &IP_PER_ADAPTER_INFO_W2KSP1 = &*buf.as_ptr().cast();
                n.dns = ip_list_string(&info.DnsServerList, 2).join(", ");
            }
        }
    }
}

fn status(n: &mut Net) {
    (n.online, n.limited, n.metered, n.name, n.wireless, n.bars) = (false, false, false, String::new(), false, 0);
    (n.signal, n.band, n.channel, n.security) = (None, String::new(), None, String::new());
    adapter_details(n);
    let Ok(p) = NetworkInformation::GetInternetConnectionProfile() else { return };
    if let Ok(level) = p.GetNetworkConnectivityLevel() {
        n.online = level == NetworkConnectivityLevel::InternetAccess;
        n.limited = matches!(level, NetworkConnectivityLevel::LocalAccess | NetworkConnectivityLevel::ConstrainedInternetAccess);
    }
    if let Ok(cost) = p.GetConnectionCost() {
        if let Ok(kind) = cost.NetworkCostType() {
            n.metered = matches!(kind, NetworkCostType::Fixed | NetworkCostType::Variable);
        }
    }
    n.wireless = p.IsWlanConnectionProfile().unwrap_or(false);
    n.name = p.ProfileName().map(|s| s.to_string()).unwrap_or_default();
    n.bars = p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4).min(4);
    if n.wireless {
        if let Some(w) = Wlan::open() {
            w.fill_current(n);
        }
    }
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
    /// `true` when a new password is being tried.
    fn connect(&self, ssid: &str, password: Option<&str>) -> bool {
        let list = self.list().unwrap_or_default();
        // Gone since the list was shown.
        let Some(w) = list.iter().find(|w| w.ssid == ssid) else { return false };
        let save = |xml: String, replace: bool| unsafe {
            let mut why = 0;
            WlanSetProfile(self.handle, &self.interface, 0, &HSTRING::from(xml), None, replace, None, &mut why);
        };
        let name = match password {
            Some(p) => {
                save(profile(ssid, p), true);
                ssid
            }
            None if w.known => &w.profile,
            None if !w.secure => {
                save(profile(ssid, ""), false);
                ssid
            }
            None => return false,
        };
        let name = HSTRING::from(name);
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        unsafe { WlanConnect(self.handle, &self.interface, &c, None) };
        password.is_some()
    }
    fn forget(&self, profile: &str) {
        unsafe {
            WlanDeleteProfile(self.handle, &self.interface, &HSTRING::from(profile), None);
        }
    }
    fn fill_current(&self, n: &mut Net) {
        unsafe {
            let mut size = 0u32;
            let mut data = std::ptr::null_mut();
            let mut bssid = None;
            if WlanQueryInterface(self.handle, &self.interface, wlan_intf_opcode_current_connection, None, &mut size, &mut data, None) == 0 && !data.is_null() {
                if size as usize >= size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
                    let attrs = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                    let assoc = &attrs.wlanAssociationAttributes;
                    n.signal = Some(assoc.wlanSignalQuality.min(100) as u8);
                    bssid = Some(assoc.dot11Bssid);
                    let sec = &attrs.wlanSecurityAttributes;
                    n.security = auth_name(sec.bSecurityEnabled.as_bool(), sec.dot11AuthAlgorithm.0).into();
                }
                WlanFreeMemory(data);
            }
            let (mut csize, mut cdata) = (0u32, std::ptr::null_mut());
            if WlanQueryInterface(self.handle, &self.interface, wlan_intf_opcode_channel_number, None, &mut csize, &mut cdata, None) == 0 && !cdata.is_null() {
                if csize as usize >= size_of::<u32>() {
                    let ch = *(cdata as *const u32);
                    if ch > 0 {
                        n.channel = Some(ch);
                    }
                }
                WlanFreeMemory(cdata);
            }
            if let Some(mac) = bssid {
                let mut list: *mut WLAN_BSS_LIST = std::ptr::null_mut();
                if WlanGetNetworkBssList(self.handle, &self.interface, None, dot11_BSS_type_any, false, None, &mut list) == 0 && !list.is_null() {
                    let entries = std::slice::from_raw_parts((*list).wlanBssEntries.as_ptr(), (*list).dwNumberOfItems as usize);
                    if let Some(e) = entries.iter().find(|e| e.dot11Bssid == mac) {
                        n.band = band_from_freq(e.ulChCenterFrequency).into();
                    }
                    WlanFreeMemory(list.cast());
                }
            }
            if n.band.is_empty() {
                if let Some(ch) = n.channel {
                    n.band = band_from_channel(ch).into();
                }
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
fn profile(ssid: &str, password: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let security = if password.is_empty() {
        "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string()
    } else {
        format!("<authEncryption><authentication>WPA2PSK</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", esc(password))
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

fn matches_bt_name(endpoint: &str, device: &str) -> bool {
    let (e, d) = (endpoint.trim().to_lowercase(), device.trim().to_lowercase());
    if e.is_empty() || d.is_empty() {
        return false;
    }
    let is_device = |s: &str| s == d || s.strip_prefix(&d).is_some_and(|rest| rest.starts_with(" hands-free") || rest.starts_with(" stereo") || rest.starts_with(" ag audio"));
    if is_device(&e) {
        return true;
    }
    e.split_once('(').and_then(|(_, r)| r.rsplit_once(')').map(|(x, _)| x.trim())).is_some_and(is_device)
}

fn dev_prop(d: &IMMDevice, key: &PROPERTYKEY) -> String {
    unsafe {
        let Ok(store) = d.OpenPropertyStore(STGM_READ) else { return String::new() };
        store.GetValue(key).map(|v| v.to_string()).unwrap_or_default()
    }
}

fn bt_audio_toggle(name: &str, connect: bool) -> bool {
    const PKEY_FRIENDLY: PROPERTYKEY = PROPERTYKEY { fmtid: DEVPKEY_Device_FriendlyName.fmtid, pid: DEVPKEY_Device_FriendlyName.pid };
    const PKEY_IFACE: PROPERTYKEY = PROPERTYKEY { fmtid: DEVPKEY_DeviceInterface_FriendlyName.fmtid, pid: DEVPKEY_DeviceInterface_FriendlyName.pid };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(en): Result<IMMDeviceEnumerator> = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return false };
        let prop = KSIDENTIFIER {
            Anonymous: KSIDENTIFIER_0 {
                Anonymous: KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: (if connect { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT }).0 as u32, Flags: KSPROPERTY_TYPE_GET },
            },
        };
        let mut ok = false;
        for flow in [eRender, eCapture] {
            let Ok(list) = en.EnumAudioEndpoints(flow, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0)) else { continue };
            for i in 0..list.GetCount().unwrap_or(0) {
                let Ok(dev) = list.Item(i) else { continue };
                if !matches_bt_name(&dev_prop(&dev, &PKEY_IFACE), name) && !matches_bt_name(&dev_prop(&dev, &PKEY_FRIENDLY), name) {
                    continue;
                }
                let Ok(topo): Result<IDeviceTopology> = dev.Activate(CLSCTX_ALL, None) else { continue };
                let Ok(conn) = topo.GetConnector(0) else { continue };
                let Ok(remote_id) = conn.GetDeviceIdConnectedTo() else { continue };
                let remote = en.GetDevice(PCWSTR(remote_id.0));
                CoTaskMemFree(Some(remote_id.0.cast()));
                let Ok(remote) = remote else { continue };
                let Ok(ks): Result<IKsControl> = remote.Activate(CLSCTX_ALL, None) else { continue };
                let mut returned = 0u32;
                if ks.KsProperty(&prop, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut returned).is_ok() {
                    ok = true;
                }
            }
        }
        ok
    }
}

fn bt_toggle(name: &str, connect: bool) -> bool {
    bt_audio_toggle(name, connect)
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
            match cmd {
                Cmd::WifiPower(on) => power(RadioKind::WiFi, on),
                Cmd::BluetoothPower(on) => {
                    if !on {
                        net.bt_busy = None;
                        net.bt_failed = None;
                    }
                    power(RadioKind::Bluetooth, on);
                }
                Cmd::BluetoothDevice(name, connect) => {
                    net.bt_busy = Some(name.clone());
                    net.bt_failed = None;
                    let tx = own.clone();
                    crate::util::thread("bluetooth", move || {
                        let ok = bt_toggle(&name, connect);
                        let _ = tx.send(Cmd::BluetoothResult(name, connect, ok));
                    });
                }
                Cmd::BluetoothResult(name, connect, ok) => {
                    if ok {
                        later(&own, 1000, Cmd::BluetoothCheck(name, connect, 6));
                    } else {
                        if net.bt_busy.as_deref() == Some(&name) {
                            net.bt_busy = None;
                        }
                        net.bt_failed = Some(name);
                    }
                }
                Cmd::BluetoothCheck(name, want, left) => {
                    net.devices = if net.bluetooth == Some(true) { paired() } else { vec![] };
                    let done = net.devices.iter().any(|d| d.name == name && d.connected == want);
                    if done {
                        if net.bt_busy.as_deref() == Some(&name) {
                            net.bt_busy = None;
                        }
                    } else if left > 0 && net.bluetooth == Some(true) {
                        later(&own, 1000, Cmd::BluetoothCheck(name, want, left - 1));
                    } else {
                        if net.bt_busy.as_deref() == Some(&name) {
                            net.bt_busy = None;
                        }
                        net.bt_failed = Some(name);
                    }
                }
                Cmd::Connect(ssid, pw) => {
                    net.failed = None;
                    if Wlan::open().is_some_and(|w| w.connect(&ssid, pw.as_deref())) {
                        later(&own, 1500, Cmd::Check(ssid, 10));
                    }
                    later(&own, 2500, Cmd::Scan);
                }
                Cmd::Check(ssid, left) => {
                    if let Some(w) = Wlan::open() {
                        let on = w.list().is_ok_and(|l| l.iter().any(|w| w.ssid == ssid && w.connected));
                        if on {
                            later(&own, 0, Cmd::Scan);
                        } else if left > 0 {
                            later(&own, 1500, Cmd::Check(ssid, left - 1));
                        } else {
                            // A wrong password must not stay, or nobody would be asked for the right one.
                            w.forget(&ssid);
                            net.failed = Some(ssid);
                            later(&own, 0, Cmd::Scan);
                        }
                    }
                }
                Cmd::Disconnect => unsafe {
                    if let Some(w) = Wlan::open() {
                        WlanDisconnect(w.handle, &w.interface, None);
                    }
                },
                _ => {}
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
        let p = super::profile("a<b>&\"c", "p&<w");
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;c</name>") && p.contains("<keyMaterial>p&amp;&lt;w</keyMaterial>"));
        let open = super::profile("open", "");
        assert!(!open.contains("sharedKey") && open.contains(">manual<") && p.contains(">auto<"));
    }
    #[test]
    fn wifi_band_and_auth_labels() {
        assert_eq!(super::band_from_freq(2_437_000), "2.4 GHz");
        assert_eq!(super::band_from_freq(5_745_000), "5 GHz");
        assert_eq!(super::band_from_freq(6_115_000), "6 GHz");
        assert_eq!(super::band_from_freq(0), "");
        assert_eq!(super::band_from_channel(6), "2.4 GHz");
        assert_eq!(super::band_from_channel(149), "5 GHz");
        assert_eq!(super::auth_name(false, 1), "Unsecured");
        assert_eq!(super::auth_name(true, 7), "WPA2");
        assert_eq!(super::auth_name(true, 9), "WPA3");
    }
    #[test]
    fn matches_bluetooth_audio_endpoints_precisely() {
        assert!(super::matches_bt_name("Headphones (Sony WH-1000XM5)", "Sony WH-1000XM5"));
        assert!(super::matches_bt_name("Headset (Sony WH-1000XM5 Hands-Free)", "Sony WH-1000XM5"));
        assert!(super::matches_bt_name("sony wh-1000xm5 stereo", "Sony WH-1000XM5"));
        assert!(super::matches_bt_name("AirPods Pro", "AirPods Pro"));
        assert!(!super::matches_bt_name("Headphones (Sony WH-1000XM5)", "Sony WH-1000"));
        assert!(!super::matches_bt_name("Speakers (Realtek Audio)", "Sony WH-1000XM5"));
        assert!(!super::matches_bt_name("Speakers", ""));
    }
}
