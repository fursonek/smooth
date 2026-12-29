//! Resolve the physical device again on click. The list may have changed since the last poll.
use crate::{headset, util};
use smooth_core::bluetooth::DeviceKind;
use windows::core::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_Devices_ContainerId;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Shell extensions expect a single-threaded apartment. Keep them off the bar's thread.
pub fn open_settings(kind: DeviceKind, container: u128) {
    std::thread::spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
            // Mouse, keyboard and game controller settings apply to the whole category.
            if matches!(kind, DeviceKind::Mouse | DeviceKind::Keyboard | DeviceKind::Gamepad) || container == 0 || !open_device(kind, GUID::from_u128(container)) {
                open_category(kind);
            }
            CoUninitialize();
        }
    });
}

fn open_device(kind: DeviceKind, container: GUID) -> bool {
    if matches!(kind, DeviceKind::Headphones | DeviceKind::Speaker) {
        if let Ok(Some(id)) = headset::output_for_container(container) {
            if util::open(&format!("ms-settings:sound-properties?endpointId={id}")) {
                return true;
            }
        }
    }
    properties(container).is_ok()
}

/// Use the Devices and Printers item, which groups all the HID collections of one receiver.
fn properties(container: GUID) -> Result<()> {
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:::{A8A91A66-3A7D-4424-8D24-04E180695C7A}"), None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut slot = [None];
            items.Next(&mut slot, None)?;
            let Some(item) = slot[0].take() else { return Err(windows::Win32::Foundation::E_FAIL.into()) };
            let id = item.cast::<IShellItem2>().and_then(|i| i.GetCLSID(&PKEY_Devices_ContainerId));
            if id.ok() != Some(container) {
                continue;
            }
            let pidl = SHGetIDListFromObject(&item)?;
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
                lpVerb: w!("properties"),
                lpIDList: pidl.cast(),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            let result = ShellExecuteExW(&mut info);
            CoTaskMemFree(Some(pidl.cast()));
            return result;
        }
    }
}

fn open_category(kind: DeviceKind) {
    let target = match kind {
        DeviceKind::Mouse => "ms-settings:mousetouchpad",
        DeviceKind::Keyboard => "ms-settings:devices-keyboard",
        DeviceKind::Headphones | DeviceKind::Speaker => "ms-settings:sound-devices",
        DeviceKind::Gamepad => {
            if let Ok(root) = std::env::var("SystemRoot") {
                // A .cpl file uses the cplopen verb. Pass it to Control Panel explicitly.
                if util::run(&format!(r"{root}\System32\control.exe"), "joy.cpl", false) {
                    return;
                }
            }
            "ms-settings:bluetooth"
        }
        DeviceKind::Phone | DeviceKind::Other => "ms-settings:bluetooth",
    };
    util::open(target);
}
