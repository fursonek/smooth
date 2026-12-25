//! Only the current state changes. The schedule and colour temperature live in a separate key.
use smooth_core::night_light::{parse, State};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::HSTRING;
use windows::Win32::System::Registry::*;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";

fn read() -> Option<State> {
    let mut data = [0u8; 64];
    let mut len = data.len() as u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(KEY), &HSTRING::from("Data"), RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut len)).ok().ok()?;
    }
    parse(&data[..len as usize])
}

pub fn active() -> Option<bool> {
    Some(read()?.active)
}

/// Request an explicit state without treating the registry write as confirmation.
pub fn set_active(target: bool) -> Option<()> {
    let state = read()?;
    if state.active == target {
        return Some(());
    }
    let data = state.toggled(SystemTime::now().duration_since(UNIX_EPOCH).ok()?);
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(KEY), &HSTRING::from("Data"), REG_BINARY.0, Some(data.as_ptr().cast()), data.len() as u32).ok().ok()?;
    }
    Some(())
}
