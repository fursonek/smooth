//! The wired network adapters, switched off and on as a whole, which Windows only lets an administrator do.
use crate::util::{reg_keys, reg_text, reg_u32};
use windows::core::{GUID, HSTRING};
use windows::Win32::Devices::DeviceAndDriverInstallation::{CM_Locate_DevNodeW, CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS};
use windows::Win32::NetworkManagement::IpHelper::{ConvertInterfaceGuidToLuid, GetIfEntry2, MIB_IF_ROW2};
use windows::Win32::NetworkManagement::Ndis::{IfOperStatusNotPresent, NET_IF_ADMIN_STATUS_UP};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

pub const PAGE: &str = "ms-settings:network-ethernet";

/// Where the network adapters are listed, also those that are switched off and missing everywhere else.
const ADAPTERS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}";

/// The identifier of the adapter under this key, if it is a wired one that is in this computer.
fn wired(key: &str) -> Option<u128> {
    let path = format!(r"{ADAPTERS}\{key}");
    let number = |name| reg_u32(HKEY_LOCAL_MACHINE, &path, name);
    let text = |name| reg_text(HKEY_LOCAL_MACHINE, &path, name);
    // Ethernet on a cable (6 and 14), and hardware rather than something a program made up (4).
    if number("*IfType") != Some(6) || number("*PhysicalMediaType") != Some(14) || number("Characteristics")? & 4 == 0 {
        return None;
    }
    // Windows remembers adapters that have been pulled out.
    let mut node = 0;
    if unsafe { CM_Locate_DevNodeW(&mut node, &HSTRING::from(text("DeviceInstanceID")?), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
        return None;
    }
    u128::from_str_radix(&text("NetCfgInstanceId")?.replace(['{', '}', '-'], ""), 16).ok()
}

fn enabled(id: u128) -> bool {
    let mut row = MIB_IF_ROW2::default();
    unsafe {
        ConvertInterfaceGuidToLuid(&GUID::from_u128(id), &mut row.InterfaceLuid).is_ok()
            && GetIfEntry2(&mut row).is_ok()
            && row.OperStatus != IfOperStatusNotPresent
            && row.AdminStatus == NET_IF_ADMIN_STATUS_UP
    }
}

/// Whether any wired adapter is switched on. `None`: there is none.
pub fn get() -> Option<bool> {
    reg_keys(HKEY_LOCAL_MACHINE, ADAPTERS).iter().filter_map(|k| wired(k)).map(enabled).reduce(|a, b| a || b)
}

/// Ask to switch all of them. Waits until Windows has its answer about the rights; `false` if that was no.
pub fn switch(on: bool) -> bool {
    let verb = if on { "Enable" } else { "Disable" };
    // Nothing of this computer goes into what is run with more rights.
    let script = format!("Get-NetAdapter -Physical | Where-Object PhysicalMediaType -eq '802.3' | {verb}-NetAdapter -Confirm:$false");
    let args = format!("-NoProfile -NonInteractive -Command \"{script}\"");
    crate::util::run_unseen(&crate::util::system(r"WindowsPowerShell\v1.0\powershell.exe"), &args)
}

#[test]
#[ignore = "reads the adapters of this computer"]
fn show_ethernet() {
    println!("{:?}", get());
}
