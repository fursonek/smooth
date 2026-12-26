//! Windows Night Light. Keep a single writer so successive clicks have distinct timestamps.
use std::sync::LazyLock;
use win_nightlight_lib::Nightlight;

static NIGHT: LazyLock<Nightlight> = LazyLock::new(Nightlight::new);

pub fn active() -> Option<bool> {
    NIGHT.read_state().ok().filter(|s| s.is_usable()).map(|s| s.is_active())
}

/// Change only the current state. Leave colour temperature and scheduling to Windows.
pub fn toggle() -> Option<bool> {
    active()?;
    NIGHT.toggle().ok()
}

#[cfg(test)]
#[test]
#[ignore = "requires a Windows account with Night Light configured"]
fn read_live_state() {
    let on = active().expect("could not read Night Light");
    println!("Windows Night Light active = {on}");
}

#[cfg(test)]
#[test]
#[ignore = "requires a Windows account with Night Light configured"]
fn live_format_roundtrip_in_memory() {
    let mut snapshot = NIGHT.read_state().unwrap();
    let original = snapshot.is_active();
    for value in [!original, original] {
        snapshot.set_active(value);
        let encoded = snapshot.to_bytes().unwrap();
        snapshot = win_nightlight_lib::State::from_bytes(&encoded).unwrap();
        assert_eq!(snapshot.is_active(), value);
    }
}
