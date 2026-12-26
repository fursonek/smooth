//! The night light of Windows, by way of the records it keeps in the registry. Windows notices a new one at once.
use crate::util::{now, reg_bytes, reg_set_bytes};
use smooth_core::night;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

const STATE: &str = "bluelightreductionstate";
const SETTINGS: &str = "settings";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Night {
    pub on: bool,
    /// From 0 to 1. `None` when Windows has not written down any settings yet.
    pub strength: Option<f32>,
}

fn path(what: &str) -> String {
    let name = format!("windows.data.bluelightreduction.{what}");
    format!(r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default${name}\{name}")
}
fn read(what: &str) -> Option<Vec<u8>> {
    reg_bytes(HKEY_CURRENT_USER, &path(what), "Data")
}
fn write(what: &str, record: Option<Vec<u8>>) {
    if let Some(d) = record {
        let _ = reg_set_bytes(HKEY_CURRENT_USER, &path(what), "Data", &d);
    }
}

/// `None` when night light was never used, or is written down in a way we do not know.
pub fn get() -> Option<Night> {
    Some(Night { on: night::on(&read(STATE)?)?, strength: read(SETTINGS).and_then(|d| night::strength(&d)) })
}
pub fn switch(on: bool) {
    let Some(d) = read(STATE) else { return };
    if night::on(&d) != Some(on) {
        write(STATE, night::switched(&d, on, now() as u64));
    }
}
pub fn set_strength(v: f32, preview: bool) {
    write(SETTINGS, read(SETTINGS).and_then(|d| night::with_strength(&d, v, preview, now() as u64)));
}
