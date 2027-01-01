// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Windows PnP Wi-Fi card discovery and driver binding across supported PCIe and USB adapters.

use crate::catalog::{match_adapter, AdapterSpec, ProxyKind, RadioBus};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use thiserror::Error;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Foundation::{GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    REG_EXPAND_SZ, REG_SZ,
};

pub const RTL8852CE_VEN: &str = "10EC";
pub const RTL8852CE_DEV: &str = "C852";
pub const PROXY_SERVICE: &str = "WUDFRd";
pub const PROXY_PROVIDER: &str = "winairdrop project";
pub const PROXY_INF_STEM: &str = "winawdl_regproxy";
pub const WINUSB_PROXY_SERVICE: &str = "WinUSB";
pub const WINUSB_PROXY_PROVIDER: &str = "nekodrop project";
pub const WINUSB_PROXY_INF_STEM: &str = "nekodrop_winusb";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DIIDFLAG_NOFINISHINSTALLUI: u32 = 0x2;
const ZERO_GUID: windows_sys::core::GUID = windows_sys::core::GUID {
    data1: 0,
    data2: 0,
    data3: 0,
    data4: [0; 8],
};

#[derive(Debug, Clone, Error)]
pub enum CardError {
    #[error("{0}")]
    Message(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardInfo {
    pub instance_id: String,
    pub hardware_id: String,
    pub vendor_id: String,
    pub device_id: String,
    pub family_name: String,
    pub bus: RadioBus,
    pub proxy_kind: ProxyKind,
    pub spec: AdapterSpec,
    pub service: String,
    pub inf_path: String,
    pub provider: String,
    pub problem: u32,
    pub started: bool,
}

impl CardInfo {
    pub fn bound_to_proxy(&self) -> bool {
        match self.proxy_kind {
            ProxyKind::RegProxy => {
                self.service.eq_ignore_ascii_case(PROXY_SERVICE)
                    || self.provider.eq_ignore_ascii_case(PROXY_PROVIDER)
            }
            ProxyKind::WinUsb => {
                self.service.eq_ignore_ascii_case(WINUSB_PROXY_SERVICE)
                    || self.provider.eq_ignore_ascii_case(WINUSB_PROXY_PROVIDER)
                    || self.provider.eq_ignore_ascii_case(PROXY_PROVIDER)
                    || self.provider.to_ascii_lowercase().contains("nekodrop")
            }
        }
    }

    pub fn vendor_driver_ready(&self, expected_inf: &str) -> bool {
        self.started
            && self.problem == 0
            && !self.service.is_empty()
            && !self.bound_to_proxy()
            && (expected_inf.is_empty()
                || file_name_str(&self.inf_path).eq_ignore_ascii_case(file_name_str(expected_inf)))
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn windows_dir() -> String {
    std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())
}

pub fn file_name_str(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

pub fn is_elevated() -> bool {
    use windows_sys::Win32::Security::{
        AllocateAndInitializeSid, CheckTokenMembership, FreeSid, SECURITY_NT_AUTHORITY,
    };
    const DOMAIN_ALIAS_RID_ADMINS: u32 = 0x0000_0220;
    const SECURITY_BUILTIN_DOMAIN_RID: u32 = 0x0000_0020;

    let mut sid = std::ptr::null_mut();
    let ok = unsafe {
        AllocateAndInitializeSid(
            &SECURITY_NT_AUTHORITY,
            2,
            SECURITY_BUILTIN_DOMAIN_RID,
            DOMAIN_ALIAS_RID_ADMINS,
            0,
            0,
            0,
            0,
            0,
            0,
            &mut sid,
        )
    };
    if ok == 0 {
        return false;
    }
    let mut is_member = 0i32;
    let check = unsafe { CheckTokenMembership(std::ptr::null_mut(), sid, &mut is_member) };
    unsafe {
        FreeSid(sid);
    }
    check != 0 && is_member != 0
}

fn parse_device_ids(bus: RadioBus, instance_id: &str) -> Option<(String, String, String)> {
    let upper = instance_id.to_ascii_uppercase();
    match bus {
        RadioBus::Pci => {
            if !upper.starts_with("PCI\\") {
                return None;
            }
            let ven_pos = upper.find("VEN_")?;
            let dev_pos = upper.find("DEV_")?;
            let ven = upper.get(ven_pos + 4..ven_pos + 8)?;
            let dev = upper.get(dev_pos + 4..dev_pos + 8)?;
            Some((
                ven.to_string(),
                dev.to_string(),
                format!(r"PCI\VEN_{ven}&DEV_{dev}"),
            ))
        }
        RadioBus::Usb => {
            if !upper.starts_with("USB\\") {
                return None;
            }
            let vid_pos = upper.find("VID_")?;
            let pid_pos = upper.find("PID_")?;
            let vid = upper.get(vid_pos + 4..vid_pos + 8)?;
            let pid = upper.get(pid_pos + 4..pid_pos + 8)?;
            Some((
                vid.to_string(),
                pid.to_string(),
                format!(r"USB\VID_{vid}&PID_{pid}"),
            ))
        }
    }
}

fn dev_instance_id(set: HDEVINFO, data: &mut SP_DEVINFO_DATA) -> String {
    let mut buf = [0u16; 512];
    let mut req = 0u32;
    let ok = unsafe {
        SetupDiGetDeviceInstanceIdW(set, data, buf.as_mut_ptr(), buf.len() as u32, &mut req)
    };
    if ok == 0 {
        return String::new();
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn registry_property(set: HDEVINFO, data: &mut SP_DEVINFO_DATA, property: u32) -> String {
    let mut buf = [0u8; 1024];
    let mut reg_type = 0u32;
    let mut required = 0u32;
    let ok = unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            set,
            data,
            property,
            &mut reg_type,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut required,
        )
    };
    if ok == 0 || required < 2 {
        return String::new();
    }
    let byte_len = (required as usize).min(buf.len()) & !1;
    let u16s: Vec<u16> = buf[..byte_len]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
    String::from_utf16_lossy(&u16s[..end])
}

fn read_reg_string(subkey: &str, value_name: &str) -> Option<String> {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value_name);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey_w.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if status != 0 {
        return None;
    }
    struct KeyGuard(HKEY);
    impl Drop for KeyGuard {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
    let _guard = KeyGuard(hkey);

    let mut reg_type = 0u32;
    let mut size = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if status != 0 || size == 0 || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ) {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            buf.as_mut_ptr(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let byte_len = (size as usize).min(buf.len()) & !1;
    let u16s: Vec<u16> = buf[..byte_len]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
    Some(String::from_utf16_lossy(&u16s[..end]))
}

fn driver_info(instance_id: &str) -> (String, String) {
    let enum_key = format!(r"SYSTEM\CurrentControlSet\Enum\{instance_id}");
    let Some(driver) = read_reg_string(&enum_key, "Driver") else {
        return (String::new(), String::new());
    };
    let class_key = format!(r"SYSTEM\CurrentControlSet\Control\Class\{driver}");
    let inf = read_reg_string(&class_key, "InfPath")
        .filter(|s| !s.is_empty())
        .map(|inf_name| {
            Path::new(&windows_dir())
                .join("INF")
                .join(inf_name)
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_default();
    let provider = read_reg_string(&class_key, "ProviderName").unwrap_or_default();
    (inf, provider)
}

fn card_priority(card: &CardInfo) -> u8 {
    if card.bound_to_proxy() {
        return 0;
    }
    if card.vendor_id == RTL8852CE_VEN && card.device_id == RTL8852CE_DEV {
        return 1;
    }
    if card.spec.concurrent_wifi {
        return 2;
    }
    if card.bus == RadioBus::Pci {
        return 3;
    }
    4
}

fn find_cards_on_bus(bus: RadioBus, instance_id: Option<&str>, out: &mut Vec<CardInfo>) {
    let enumerator = match bus {
        RadioBus::Pci => "PCI",
        RadioBus::Usb => "USB",
    };
    let bus_w = to_wide(enumerator);
    let set = unsafe {
        SetupDiGetClassDevsW(
            std::ptr::null(),
            bus_w.as_ptr(),
            std::ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_ALLCLASSES,
        )
    };
    if set == 0 || set == INVALID_HANDLE_VALUE as isize {
        return;
    }
    struct SetGuard(HDEVINFO);
    impl Drop for SetGuard {
        fn drop(&mut self) {
            unsafe {
                SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }
    let _guard = SetGuard(set);

    let mut idx = 0u32;
    loop {
        let mut data = SP_DEVINFO_DATA {
            cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
            ClassGuid: ZERO_GUID,
            DevInst: 0,
            Reserved: 0,
        };
        if unsafe { SetupDiEnumDeviceInfo(set, idx, &mut data) } == 0 {
            break;
        }
        idx += 1;

        let id = dev_instance_id(set, &mut data);
        if let Some(target) = instance_id {
            if !id.eq_ignore_ascii_case(target) {
                continue;
            }
        }
        let Some((ven, dev, hardware_id)) = parse_device_ids(bus, &id) else {
            continue;
        };
        let Some(spec) = match_adapter(bus, &ven, &dev, &id) else {
            continue;
        };
        // Composite USB devices expose per-interface MI_XX devnodes; skip child interfaces
        // unless explicitly matched by instance ID or parent composite node is present.
        if bus == RadioBus::Usb && id.to_ascii_uppercase().contains("&MI_") && instance_id.is_none()
        {
            continue;
        }
        let service = registry_property(set, &mut data, SPDRP_SERVICE);
        let (inf_path, provider) = driver_info(&id);
        let mut status = 0u32;
        let mut problem = 0u32;
        let has_status =
            unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, data.DevInst, 0) } == 0;
        out.push(CardInfo {
            instance_id: id,
            hardware_id,
            vendor_id: ven,
            device_id: dev,
            family_name: spec.family.to_string(),
            bus,
            proxy_kind: spec.proxy,
            spec,
            service,
            inf_path,
            provider,
            problem,
            started: has_status && (status & DN_STARTED) != 0,
        });
    }
}

/// Finds the best supported Wi-Fi adapter across PCIe and USB buses.
pub fn find_card(instance_id: Option<&str>) -> Option<CardInfo> {
    let mut cards = Vec::new();
    find_cards_on_bus(RadioBus::Pci, instance_id, &mut cards);
    find_cards_on_bus(RadioBus::Usb, instance_id, &mut cards);
    cards.into_iter().min_by_key(card_priority)
}

/// Scans `%SystemRoot%\INF\oem*.inf` for the vendor driver INF matching `hardware_id`.
pub fn find_vendor_inf_in_store(hardware_id: &str, vendor_patterns: &[&str]) -> Option<String> {
    find_oem_inf_in_store(hardware_id, false, ProxyKind::RegProxy, vendor_patterns)
}

/// Scans `%SystemRoot%\INF\oem*.inf` for an already-staged, trusted proxy INF (`winawdl_regproxy` or `nekodrop_winusb`).
pub fn find_proxy_inf_in_store(hardware_id: &str, proxy_kind: ProxyKind) -> Option<String> {
    find_oem_inf_in_store(hardware_id, true, proxy_kind, &[])
}

fn find_oem_inf_in_store(
    hardware_id: &str,
    want_proxy: bool,
    proxy_kind: ProxyKind,
    vendor_patterns: &[&str],
) -> Option<String> {
    let inf_dir = Path::new(&windows_dir()).join("INF");
    let entries = std::fs::read_dir(&inf_dir).ok()?;
    let hw_lower = hardware_id.to_ascii_lowercase();
    let mut best: Option<(std::time::SystemTime, String)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.to_ascii_lowercase().starts_with("oem")
            || !name.to_ascii_lowercase().ends_with(".inf")
        {
            continue;
        }
        let Ok(raw) = std::fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&raw)
            .replace('\0', "")
            .to_ascii_lowercase();
        let is_reg_proxy = text.contains(PROXY_INF_STEM) || text.contains(PROXY_PROVIDER);
        let is_usb_proxy = text.contains(WINUSB_PROXY_INF_STEM)
            || text.contains(WINUSB_PROXY_PROVIDER)
            || (text.contains("winusb") && text.contains("nekodrop"));
        let is_any_proxy = is_reg_proxy || is_usb_proxy;
        if want_proxy {
            let matches_kind = match proxy_kind {
                ProxyKind::RegProxy => is_reg_proxy,
                ProxyKind::WinUsb => is_usb_proxy,
            };
            if !matches_kind || !text.contains(&hw_lower) {
                continue;
            }
        } else {
            let vendor_ok = vendor_patterns.is_empty()
                || vendor_patterns.iter().any(|p| text.contains(p));
            if is_any_proxy || !text.contains(&hw_lower) || !vendor_ok {
                continue;
            }
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
            best = Some((mtime, path.to_string_lossy().into_owned()));
        }
    }
    best.map(|(_, p)| p)
}

type DiInstallDeviceFn = unsafe extern "system" fn(
    isize,
    HDEVINFO,
    *mut SP_DEVINFO_DATA,
    *mut SP_DRVINFO_DATA_V2_W,
    u32,
    *mut i32,
) -> i32;

fn load_di_install_device() -> Result<DiInstallDeviceFn, CardError> {
    let dll = to_wide("newdev.dll");
    let h = unsafe { LoadLibraryW(dll.as_ptr()) };
    if h.is_null() {
        return Err(CardError::Message("failed to load newdev.dll".into()));
    }
    let sym = unsafe { GetProcAddress(h, c"DiInstallDevice".as_ptr().cast()) };
    match sym {
        Some(f) => Ok(unsafe { std::mem::transmute(f) }),
        None => Err(CardError::Message(
            "newdev.dll missing DiInstallDevice".into(),
        )),
    }
}

pub fn bind_driver_instance(instance_id: &str, inf: &str) -> Result<(), CardError> {
    let di_install_device = load_di_install_device()?;
    struct DevSetGuard(HDEVINFO);
    impl Drop for DevSetGuard {
        fn drop(&mut self) {
            unsafe {
                SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }

    let set = unsafe { SetupDiCreateDeviceInfoList(std::ptr::null(), std::ptr::null_mut()) };
    if set == 0 || set == INVALID_HANDLE_VALUE as isize {
        let err = unsafe { GetLastError() };
        return Err(CardError::Message(format!(
            "SetupDiCreateDeviceInfoList failed: 0x{err:08x}"
        )));
    }
    let _set_guard = DevSetGuard(set);

    let inst_w = to_wide(instance_id);
    let mut devinfo = SP_DEVINFO_DATA {
        cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
        ClassGuid: ZERO_GUID,
        DevInst: 0,
        Reserved: 0,
    };
    if unsafe { SetupDiOpenDeviceInfoW(set, inst_w.as_ptr(), std::ptr::null_mut(), 0, &mut devinfo) }
        == 0
    {
        let err = unsafe { GetLastError() };
        return Err(CardError::Message(format!(
            "device {instance_id} not found: 0x{err:08x}"
        )));
    }

    let mut params: SP_DEVINSTALL_PARAMS_W = unsafe { std::mem::zeroed() };
    params.cbSize = std::mem::size_of::<SP_DEVINSTALL_PARAMS_W>() as u32;
    if unsafe { SetupDiGetDeviceInstallParamsW(set, &mut devinfo, &mut params) } == 0 {
        let err = unsafe { GetLastError() };
        return Err(CardError::Message(format!(
            "SetupDiGetDeviceInstallParamsW failed: 0x{err:08x}"
        )));
    }

    let inf_w = to_wide(inf);
    if inf_w.len() > params.DriverPath.len() {
        return Err(CardError::Message("INF path too long".into()));
    }
    params.DriverPath.fill(0);
    params.DriverPath[..inf_w.len()].copy_from_slice(&inf_w);
    params.Flags |= DI_ENUMSINGLEINF | DI_QUIETINSTALL;
    params.FlagsEx |= DI_FLAGSEX_ALLOWEXCLUDEDDRVS;
    if unsafe { SetupDiSetDeviceInstallParamsW(set, &mut devinfo, &params) } == 0 {
        let err = unsafe { GetLastError() };
        return Err(CardError::Message(format!(
            "SetupDiSetDeviceInstallParamsW failed: 0x{err:08x}"
        )));
    }

    if unsafe { SetupDiBuildDriverInfoList(set, &mut devinfo, SPDIT_COMPATDRIVER) } == 0 {
        let err = unsafe { GetLastError() };
        return Err(CardError::Message(format!(
            "SetupDiBuildDriverInfoList failed for {}: 0x{err:08x}",
            file_name_str(inf)
        )));
    }

    let mut drvinfo: SP_DRVINFO_DATA_V2_W = unsafe { std::mem::zeroed() };
    drvinfo.cbSize = std::mem::size_of::<SP_DRVINFO_DATA_V2_W>() as u32;
    let has_drv =
        unsafe { SetupDiEnumDriverInfoW(set, &mut devinfo, SPDIT_COMPATDRIVER, 0, &mut drvinfo) }
            != 0;
    let result = if !has_drv {
        let err = unsafe { GetLastError() };
        Err(CardError::Message(format!(
            "INF {} has no compatible entry for {instance_id}: 0x{err:08x}",
            file_name_str(inf)
        )))
    } else {
        let mut reboot = 0i32;
        let ok = unsafe {
            di_install_device(
                0,
                set,
                &mut devinfo,
                &mut drvinfo,
                DIIDFLAG_NOFINISHINSTALLUI,
                &mut reboot,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            let io_err = std::io::Error::from_raw_os_error(err as i32);
            Err(CardError::Message(format!(
                "binding {} failed: 0x{err:08x} ({io_err})",
                file_name_str(inf)
            )))
        } else {
            Ok(())
        }
    };
    unsafe {
        SetupDiDestroyDriverInfoList(set, &mut devinfo, SPDIT_COMPATDRIVER);
    }
    result
}

pub fn wait_for_driver(instance_id: &str, proxy: bool, expected_inf: &str) -> Result<(), CardError> {
    let attempts = if proxy { 600 } else { 300 };
    for _ in 0..attempts {
        if let Some(c) = find_card(Some(instance_id)) {
            if proxy {
                if c.started && c.problem == 0 && c.bound_to_proxy() {
                    return Ok(());
                }
            } else if c.vendor_driver_ready(expected_inf) {
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(CardError::Message(if proxy {
        "register proxy driver did not start in time".into()
    } else {
        "Windows Wi-Fi driver did not start in time".into()
    }))
}

pub fn restart_device(instance_id: &str) -> Result<(), CardError> {
    use std::os::windows::process::CommandExt;
    let pnputil = Path::new(&windows_dir())
        .join("System32")
        .join("pnputil.exe");
    let mut child = Command::new(&pnputil)
        .args(["/restart-device", instance_id])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| CardError::Message(e.to_string()))?;

    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                if st.success() {
                    return Ok(());
                }
                let out = child.wait_with_output().ok();
                let msg = out
                    .map(|o| {
                        format!(
                            "{} {}",
                            String::from_utf8_lossy(&o.stdout),
                            String::from_utf8_lossy(&o.stderr)
                        )
                    })
                    .unwrap_or_default();
                return Err(CardError::Message(format!(
                    "pnputil /restart-device failed: {}",
                    msg.trim()
                )));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(CardError::Message("pnputil /restart-device timed out".into()));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(CardError::Message(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_adapters_and_detects_proxies() {
        let rtl_id = r"PCI\VEN_10EC&DEV_C852&SUBSYS_585217AA&REV_01\00E04CFFFEC8520100";
        assert_eq!(
            parse_device_ids(RadioBus::Pci, rtl_id),
            Some(("10EC".into(), "C852".into(), r"PCI\VEN_10EC&DEV_C852".into()))
        );
        let spec = match_adapter(RadioBus::Pci, "10EC", "C852", rtl_id).unwrap();
        assert_eq!(spec.family, "Realtek RTL8852CE");

        let vendor_card = CardInfo {
            instance_id: r"PCI\VEN_10EC&DEV_C852".into(),
            hardware_id: r"PCI\VEN_10EC&DEV_C852".into(),
            vendor_id: "10EC".into(),
            device_id: "C852".into(),
            family_name: spec.family.into(),
            bus: RadioBus::Pci,
            proxy_kind: ProxyKind::RegProxy,
            spec,
            service: "rtwlane602".into(),
            inf_path: r"C:\Windows\INF\oem12.inf".into(),
            provider: "Realtek Semiconductor Corp.".into(),
            problem: 0,
            started: true,
        };
        assert!(!vendor_card.bound_to_proxy());
        assert!(vendor_card.vendor_driver_ready(r"C:\Windows\INF\oem12.inf"));

        let proxy_card = CardInfo {
            service: PROXY_SERVICE.into(),
            provider: PROXY_PROVIDER.into(),
            ..vendor_card
        };
        assert!(proxy_card.bound_to_proxy());
        assert!(!proxy_card.vendor_driver_ready(""));

        let usb_id = r"USB\VID_0BDA&PID_C811\00E04C000001";
        assert_eq!(
            parse_device_ids(RadioBus::Usb, usb_id),
            Some(("0BDA".into(), "C811".into(), r"USB\VID_0BDA&PID_C811".into()))
        );
        let usb_spec = match_adapter(RadioBus::Usb, "0BDA", "C811", usb_id).unwrap();
        let usb_proxy = CardInfo {
            instance_id: usb_id.into(),
            hardware_id: r"USB\VID_0BDA&PID_C811".into(),
            vendor_id: "0BDA".into(),
            device_id: "C811".into(),
            family_name: usb_spec.family.into(),
            bus: RadioBus::Usb,
            proxy_kind: ProxyKind::WinUsb,
            spec: usb_spec,
            service: WINUSB_PROXY_SERVICE.into(),
            inf_path: r"C:\Windows\INF\oem33.inf".into(),
            provider: WINUSB_PROXY_PROVIDER.into(),
            problem: 0,
            started: true,
        };
        assert!(usb_proxy.bound_to_proxy());
        assert!(!usb_proxy.vendor_driver_ready(""));
    }
}
