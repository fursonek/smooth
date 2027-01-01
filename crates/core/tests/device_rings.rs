use smooth_core::bluetooth::{rings, Bluetooth, DeviceKind};

fn device(name: &str, kind: DeviceKind, connected: bool, battery: Option<u8>) -> Bluetooth {
    Bluetooth { name: name.into(), kind, connected, battery, ..Default::default() }
}

fn shown<'a>(bt: &'a [Bluetooth], lightspeed: &'a [Bluetooth]) -> Vec<(&'a str, u8)> {
    rings(bt, lightspeed).into_iter().map(|(d, pct)| (d.name.as_str(), pct)).collect()
}

#[test]
fn receiver_snapshot_does_not_replace_bluetooth_or_leave_a_stale_ring() {
    let bt = [device("Headphones", DeviceKind::Headphones, true, Some(71))];
    let dex = [device("DEX", DeviceKind::Mouse, true, Some(48))];
    assert_eq!(shown(&bt, &[]), [("Headphones", 71)]);
    assert_eq!(shown(&bt, &dex), [("Headphones", 71), ("DEX", 48)]);
    assert_eq!(shown(&bt, &[]), [("Headphones", 71)]);
}

#[test]
fn unplugged_or_unknown_mouse_is_not_displayed_as_an_empty_battery() {
    let away = device("Asleep", DeviceKind::Mouse, false, Some(48));
    let unknown = device("No reply", DeviceKind::Mouse, true, None);
    let empty = device("Measured empty", DeviceKind::Mouse, true, Some(0));
    assert_eq!(shown(&[], &[away, unknown, empty]), [("Measured empty", 0)]);
}

#[test]
fn adding_the_mouse_preserves_the_three_ring_lowest_charge_rule() {
    let bt = [device("Speaker", DeviceKind::Speaker, true, Some(80)), device("Pad", DeviceKind::Gamepad, true, Some(17)), device("Keys", DeviceKind::Keyboard, true, Some(92))];
    // An urgent new battery displaces only the fullest; a full mouse does not displace a lower BT reading.
    assert_eq!(shown(&bt, &[device("DEX", DeviceKind::Mouse, true, Some(3))]), [("Speaker", 80), ("Pad", 17), ("DEX", 3)]);
    assert_eq!(shown(&bt, &[device("DEX", DeviceKind::Mouse, true, Some(100))]), [("Speaker", 80), ("Pad", 17), ("Keys", 92)]);
}

#[test]
fn usb_battery_does_not_need_bluetooth_radio_or_pairings() {
    let dex = [device("DEX", DeviceKind::Mouse, true, Some(48))];
    assert_eq!(shown(&[], &dex), [("DEX", 48)]);
}
