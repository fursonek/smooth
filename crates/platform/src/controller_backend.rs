//! Windows virtual Xbox controller backend abstraction, ViGEmBus implementation,
//! driver diagnostics, and XInput verification.
//!
//! No keyboard or mouse emulation is ever performed. No drivers are ever installed
//! silently. When ViGEmBus is absent, `NoopBackend` keeps diagnostics and pairing
//! usable while reporting `DriverStatus::Missing`.

use controller_core::GamepadState;
use std::path::Path;
use vigem_rust::{Client, Ready, TargetHandle, X360Button, X360Report, Xbox360};
use windows::core::PCSTR;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

/// High-level state of the virtual gamepad kernel driver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DriverStatus {
    /// Driver is present and accessible; `retired_upstream` notes ViGEmBus's 2023 archival.
    Available { name: String, version: Option<String>, retired_upstream: bool },
    /// Driver is not installed or its bus service is stopped.
    Missing { reason: String },
    /// Driver exists on disk but failed to open.
    Error(String),
}

impl DriverStatus {
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available { .. })
    }

    pub fn summary(&self) -> String {
        match self {
            Self::Available { name, version: Some(v), .. } => format!("{name} {v}"),
            Self::Available { name, version: None, .. } => name.clone(),
            Self::Missing { reason } => format!("Missing ({reason})"),
            Self::Error(e) => format!("Error: {e}"),
        }
    }
}

/// Connectivity status of the virtual Xbox 360 device itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceStatus {
    #[default]
    Unplugged,
    Plugging,
    Ready {
        xinput_slot: Option<u32>,
    },
    Failed,
}

impl DeviceStatus {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }
}

/// Combined diagnostic snapshot for the Windows Controller dashboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverDiagnostics {
    pub driver: DriverStatus,
    pub device: DeviceStatus,
    pub xinput_slots_connected: [bool; 4],
    pub note: String,
}

/// Backend trait decoupling virtual Xbox submission from any specific driver.
pub trait VirtualGamepadBackend: Send {
    fn name(&self) -> &'static str;
    fn driver_status(&self) -> DriverStatus;
    fn device_status(&self) -> DeviceStatus;
    fn plug(&mut self) -> Result<DeviceStatus, String>;
    fn submit(&mut self, state: &GamepadState) -> Result<(), String>;
    fn neutralize(&mut self) -> Result<(), String> {
        self.submit(&GamepadState::neutral())
    }
    fn unplug(&mut self);
}

/// Detects ViGEmBus driver presence without modifying system state.
pub fn probe_vigembus() -> DriverStatus {
    let sys_path = Path::new(r"C:\Windows\System32\drivers\ViGEmBus.sys");
    if !sys_path.exists() {
        return DriverStatus::Missing { reason: "ViGEmBus.sys not installed".into() };
    }
    let version = read_file_version(sys_path);
    match Client::connect() {
        Ok(_client) => DriverStatus::Available { name: "ViGEmBus".into(), version, retired_upstream: true },
        Err(e) => DriverStatus::Error(format!("ViGEmBus present but unreachable: {e}")),
    }
}

/// Queries Windows `xinput1_4.dll` directly for connected Xbox controller slots (0..=3).
pub fn probe_xinput_slots() -> [bool; 4] {
    #[repr(C)]
    #[derive(Default)]
    struct XInputGamepad {
        buttons: u16,
        left_trigger: u8,
        right_trigger: u8,
        lx: i16,
        ly: i16,
        rx: i16,
        ry: i16,
    }
    #[repr(C)]
    #[derive(Default)]
    struct XInputState {
        packet_number: u32,
        gamepad: XInputGamepad,
    }
    type GetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

    let mut slots = [false; 4];
    unsafe {
        let Ok(module) = LoadLibraryA(PCSTR(c"xinput1_4.dll".as_ptr().cast())) else {
            return slots;
        };
        let Some(proc) = GetProcAddress(module, PCSTR(c"XInputGetState".as_ptr().cast())) else {
            return slots;
        };
        let get_state: GetStateFn = std::mem::transmute(proc);
        for (idx, slot) in slots.iter_mut().enumerate() {
            let mut st = XInputState::default();
            // ERROR_SUCCESS (0) means an XInput controller is recognized by Windows.
            *slot = get_state(idx as u32, &mut st) == 0;
        }
    }
    slots
}

/// Returns a full diagnostic report separating driver availability from XInput visibility.
pub fn diagnostics(device: DeviceStatus) -> DriverDiagnostics {
    let driver = probe_vigembus();
    let xinput_slots_connected = probe_xinput_slots();
    let note = match &driver {
        DriverStatus::Available { retired_upstream: true, .. } => "ViGEmBus is active (note: archived upstream in Nov 2023; no silent install or modification performed).".into(),
        DriverStatus::Available { .. } => "Virtual gamepad driver ready.".into(),
        DriverStatus::Missing { .. } => "Install a signed virtual gamepad driver manually (e.g. ViGEmBus 1.22.0 or successor) to expose an XInput device.".into(),
        DriverStatus::Error(e) => e.clone(),
    };
    DriverDiagnostics { driver, device, xinput_slots_connected, note }
}

/// Real virtual Xbox 360 backend powered by `vigem-rust` over ViGEmBus.
pub struct ViGEmBackend {
    client: Option<Client>,
    pad: Option<TargetHandle<Xbox360, Ready>>,
    device: DeviceStatus,
    driver: DriverStatus,
}

impl Default for ViGEmBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl ViGEmBackend {
    pub fn new() -> Self {
        let driver = probe_vigembus();
        Self { client: None, pad: None, device: DeviceStatus::Unplugged, driver }
    }
}

impl VirtualGamepadBackend for ViGEmBackend {
    fn name(&self) -> &'static str {
        "ViGEmBus (Xbox 360)"
    }

    fn driver_status(&self) -> DriverStatus {
        self.driver.clone()
    }

    fn device_status(&self) -> DeviceStatus {
        self.device
    }

    fn plug(&mut self) -> Result<DeviceStatus, String> {
        if self.pad.is_some() {
            return Ok(self.device);
        }
        self.device = DeviceStatus::Plugging;
        let before = probe_xinput_slots();
        let client = Client::connect().map_err(|e| {
            self.device = DeviceStatus::Failed;
            self.driver = DriverStatus::Error(e.to_string());
            format!("ViGEmBus connect failed: {e}")
        })?;
        let pad = client
            .new_x360_target()
            .plug()
            .map_err(|e| {
                self.device = DeviceStatus::Failed;
                format!("virtual Xbox 360 plug failed: {e}")
            })?
            .wait_for_ready()
            .map_err(|e| {
                self.device = DeviceStatus::Failed;
                format!("virtual Xbox 360 ready wait failed: {e}")
            })?;

        // Give Windows a brief window to enumerate the XInput slot and identify it honestly.
        let mut xinput_slot = None;
        for _ in 0..8 {
            let after = probe_xinput_slots();
            if let Some(i) = (0..4).find(|&i| !before[i] && after[i]) {
                xinput_slot = Some(i as u32);
                break;
            }
            if let Some(i) = (0..4).find(|&i| after[i]) {
                xinput_slot = Some(i as u32);
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }

        self.client = Some(client);
        self.pad = Some(pad);
        self.device = DeviceStatus::Ready { xinput_slot };
        self.driver = probe_vigembus();
        Ok(self.device)
    }

    fn submit(&mut self, state: &GamepadState) -> Result<(), String> {
        let Some(pad) = &self.pad else {
            return Err("virtual controller is not plugged in".into());
        };
        let raw = state.to_raw();
        let report = X360Report {
            buttons: X360Button::from_bits_truncate(raw.buttons),
            left_trigger: raw.left_trigger,
            right_trigger: raw.right_trigger,
            thumb_lx: raw.left_x,
            thumb_ly: raw.left_y,
            thumb_rx: raw.right_x,
            thumb_ry: raw.right_y,
        };
        // Ignore transient TargetNotReady if a game is not actively polling this tick.
        if let Err(e) = pad.update(&report) {
            let msg = e.to_string();
            if !msg.contains("TargetNotReady") {
                return Err(msg);
            }
        }
        Ok(())
    }

    fn unplug(&mut self) {
        if let Some(pad) = self.pad.take() {
            let _ = pad.update(&X360Report::default());
            drop(pad);
        }
        self.client.take();
        self.device = DeviceStatus::Unplugged;
    }
}

impl Drop for ViGEmBackend {
    fn drop(&mut self) {
        self.unplug();
    }
}

/// Safe fallback backend used when no virtual gamepad driver is installed.
pub struct NoopBackend {
    reason: String,
}

impl NoopBackend {
    pub fn new(reason: impl Into<String>) -> Self {
        Self { reason: reason.into() }
    }
}

impl VirtualGamepadBackend for NoopBackend {
    fn name(&self) -> &'static str {
        "None (Driver Missing)"
    }

    fn driver_status(&self) -> DriverStatus {
        DriverStatus::Missing { reason: self.reason.clone() }
    }

    fn device_status(&self) -> DeviceStatus {
        DeviceStatus::Unplugged
    }

    fn plug(&mut self) -> Result<DeviceStatus, String> {
        Err(format!("virtual gamepad unavailable: {}", self.reason))
    }

    fn submit(&mut self, _state: &GamepadState) -> Result<(), String> {
        Ok(())
    }

    fn unplug(&mut self) {}
}

fn read_file_version(path: &Path) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    #[repr(C)]
    struct VsFixedFileInfo {
        signature: u32,
        struc_version: u32,
        file_version_ms: u32,
        file_version_ls: u32,
    }
    let wide = HSTRING::from(path.as_os_str());
    unsafe {
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(&wide, Some(&mut handle));
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(&wide, Some(handle), size, buf.as_mut_ptr().cast()).is_err() {
            return None;
        }
        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let root = HSTRING::from(r"\");
        if !VerQueryValueW(buf.as_ptr().cast(), &root, &mut ptr, &mut len).as_bool() || ptr.is_null() {
            return None;
        }
        let info = &*(ptr as *const VsFixedFileInfo);
        if info.signature != 0xFEEF_04BD {
            return None;
        }
        Some(format!("{}.{}.{}.{}", info.file_version_ms >> 16, info.file_version_ms & 0xFFFF, info.file_version_ls >> 16, info.file_version_ls & 0xFFFF))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_driver_and_xinput_do_not_panic() {
        let status = probe_vigembus();
        let slots = probe_xinput_slots();
        let _ = slots;
        println!("ViGEmBus status: {status:?}");
    }

    #[test]
    fn plug_neutral_and_unplug_on_real_driver_if_present() {
        let mut backend = ViGEmBackend::new();
        if !backend.driver_status().is_available() {
            return;
        }
        let dev = backend.plug().expect("plug virtual Xbox 360");
        assert!(dev.is_ready());
        backend.submit(&GamepadState::neutral()).unwrap();
        let d = diagnostics(dev);
        assert!(d.xinput_slots_connected.iter().any(|&c| c), "expected XInput slot to appear");
        backend.unplug();
        assert_eq!(backend.device_status(), DeviceStatus::Unplugged);
    }
}
