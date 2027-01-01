//! Synthetic HID++ 2.0 fixtures; these exercise the production matcher without opening any device.
use super::{battery_reading, classify_reply, receiver_key, Reply};

const STATUS: [u8; 7] = [0x10, 1, 6, 0x1e, 0, 0, 0];

fn long_status(percent: u8, charging_state: u8) -> [u8; 20] {
    let mut reply = [0u8; 20];
    reply[..7].copy_from_slice(&[0x11, 1, 6, 0x1e, percent, 4, charging_state]);
    reply
}

fn measured(req: &[u8; 7], packet: &[u8]) -> Option<u8> {
    match classify_reply(req, packet) {
        Reply::Data(bytes) => battery_reading(bytes).map(|(percent, _)| percent),
        _ => None,
    }
}

#[test]
fn dex_can_answer_a_short_request_on_the_long_collection() {
    let reply = long_status(48, 0);
    assert_eq!(measured(&STATUS, &reply), Some(48));
    assert_eq!(measured(&STATUS, &[0x10, 1, 6, 0x1e, 75, 8, 0]), Some(75));
}

#[test]
fn charging_does_not_change_the_reported_percentage() {
    // The ring shows the measured percentage (not the coarse level in byte 5).
    for (percent, state) in [(48, 0), (21, 1), (92, 2), (100, 3)] {
        assert_eq!(measured(&STATUS, &long_status(percent, state)), Some(percent));
    }
}

#[test]
fn a_genuine_empty_battery_is_distinct_from_missing_or_invalid_data() {
    assert_eq!(measured(&STATUS, &long_status(0, 0)), Some(0));
    for percent in [101, 255] {
        assert_eq!(measured(&STATUS, &long_status(percent, 0)), None);
    }
    assert_eq!(battery_reading(&[]), None);
    assert_eq!(battery_reading(&[0, 0]), None);
    let long = long_status(0, 0);
    for len in [0, 3, 7, 19] {
        assert!(matches!(classify_reply(&STATUS, &long[..len]), Reply::Ignore));
    }
    let mut illegal = long;
    illegal[0] = 0x10; // A short report cannot be 20 bytes.
    assert!(matches!(classify_reply(&STATUS, &illegal), Reply::Ignore));
    illegal[0] = 0x12;
    assert!(matches!(classify_reply(&STATUS, &illegal), Reply::Ignore));
}

#[test]
fn notifications_other_slots_and_other_clients_do_not_own_this_reply() {
    let reply = long_status(0, 0);
    // Other receiver slot, other feature, different function, update event, and another client's reply.
    for (at, value) in [(1, 2), (2, 5), (3, 0x0e), (3, 0x00), (3, 0x1a), (3, 0x1d)] {
        let mut stray = reply;
        stray[at] = value;
        assert!(matches!(classify_reply(&STATUS, &stray), Reply::Ignore));
    }
    // A link-lost notification is not a 0% status.
    assert!(matches!(classify_reply(&STATUS, &[0x10, 1, 0x41, 0x11, 0x62, 0xb8, 0x40]), Reply::Ignore));
}

#[test]
fn only_an_error_echoing_this_slot_feature_and_function_ends_the_request() {
    for code in [0x8f, 0xff] {
        let err = [0x10, 1, code, 6, 0x1e, 9, 0];
        assert!(matches!(classify_reply(&STATUS, &err), Reply::Error));
        assert_eq!(measured(&STATUS, &err), None);
        for (i, v) in [(1, 3), (3, 4), (4, 0x1a)] {
            let mut other = err;
            other[i] = v;
            assert!(matches!(classify_reply(&STATUS, &other), Reply::Ignore));
        }
    }
}

#[test]
fn collections_are_paired_with_the_same_physical_receiver_only() {
    let short = r"\\?\HID#VID_046D&PID_C54D&MI_02&COL01#8&04A112B3&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    let long = r"\\?\hid#vid_046d&pid_c54d&mi_02&col02#8&04a112b3&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    let sibling = long.replace("04a112b3", "04a112b4");
    let short_key = receiver_key(short).expect("valid HID collection");
    assert_eq!(Some(short_key.clone()), receiver_key(long));
    assert_ne!(Some(short_key), receiver_key(&sibling));
    assert!(receiver_key("").is_none());
}

#[test]
fn reads_discovered_feature_addresses_and_the_paired_mouse_name() {
    // The feature indices are deliberately different from the packet fixtures: they are resolved per device.
    // Unknown commands are fatal for the test, so this transcript permits queries only.
    let reading = super::query_mouse(|feature, function, args| {
        Some(match (feature, function, args) {
            (0, 0, [0x10, 0x04, 0]) => vec![12, 0, 0],
            (0, 0, [0x00, 0x05, 0]) => vec![7, 0, 0],
            (7, 2, [0, 0, 0]) => vec![3, 0, 0],   // paired device is a mouse
            (12, 0, [0, 0, 0]) => vec![15, 2, 0], // state-of-charge is supported
            (12, 1, [0, 0, 0]) => vec![48, 4, 1], // charging at 48%
            (7, 0, [0, 0, 0]) => vec![5, 0, 0],
            (7, 1, [0, 0, 0]) => vec![b'M', b'y', b'D'],
            (7, 1, [3, 0, 0]) => vec![b'E', b'X', 0],
            request => panic!("unexpected command: {request:?}"),
        })
    });
    assert_eq!(reading, Some(("MyDEX".to_string(), 48, true)));
}

#[test]
fn sleeping_or_unpaired_device_and_level_only_battery_do_not_produce_a_measurement() {
    assert!(super::query_mouse(|_, _, _| None).is_none()); // absent or timed out
    assert!(super::query_mouse(|_, _, _| Some(vec![0, 0, 0])).is_none()); // no battery feature
    let result = super::query_mouse(|feature, function, args| {
        Some(match (feature, function, args) {
            (0, 0, [0x10, 0x04, 0]) => vec![12, 0, 0],
            (0, 0, [0x00, 0x05, 0]) => vec![7, 0, 0],
            (7, 2, [0, 0, 0]) => vec![3, 0, 0],
            (12, 0, [0, 0, 0]) => vec![15, 0, 0], // only coarse battery levels, no numeric percent
            request => panic!("unexpected request when percentage not supported: {request:?}"),
        })
    });
    assert!(result.is_none());
}

#[test]
fn a_wireless_keyboard_on_the_same_receiver_is_not_labeled_as_a_mouse() {
    let result = super::query_mouse(|feature, function, args| {
        Some(match (feature, function, args) {
            (0, 0, [0x10, 0x04, 0]) => vec![12, 0, 0],
            (0, 0, [0x00, 0x05, 0]) => vec![7, 0, 0],
            (7, 2, [0, 0, 0]) => vec![0, 0, 0],
            request => panic!("unexpected request for non-mouse device: {request:?}"),
        })
    });
    assert!(result.is_none());
}

#[test]
fn only_active_and_slow_charging_states_enable_charging() {
    for (state, charging) in [(0, false), (1, true), (2, true), (3, false), (4, false), (255, false)] {
        assert_eq!(super::battery_reading(&[48, 4, state]), Some((48, charging)));
    }
    assert_eq!(super::battery_reading(&[101, 4, 1]), None);
    assert_eq!(super::battery_reading(&[48, 4]), None);
}
