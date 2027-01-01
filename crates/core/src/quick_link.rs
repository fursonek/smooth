//! Windows Quick Link access keys, independent of translated menu labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Tool(&'static str),
    Terminal(bool),
    Tasks,
    Settings,
    Files,
    Search,
    Run,
    Desktop,
    Power,
    Sleep,
    Hibernate,
    SignOut,
    Restart,
    ShutDown,
}

pub fn command(key: u16, power: bool, can_hibernate: bool, repeat: bool) -> Option<Command> {
    use Command::*;
    if repeat {
        return None;
    }
    let key = u8::try_from(key).ok()?;
    Some(match (power, key) {
        (false, b'F') => Tool("Installed apps"),
        (false, b'O') => Tool("Power options"),
        (false, b'V') => Tool("Event Viewer"),
        (false, b'Y') => Tool("About this PC"),
        (false, b'M') => Tool("Device Manager"),
        (false, b'W') => Tool("Network connections"),
        (false, b'K') => Tool("Disk Management"),
        (false, b'G') => Tool("Computer Management"),
        (false, b'I') => Terminal(false),
        (false, b'A') => Terminal(true),
        (false, b'T') => Tasks,
        (false, b'N') => Settings,
        (false, b'E') => Files,
        (false, b'S') => Search,
        (false, b'R') => Run,
        (false, b'D') => Desktop,
        (false, b'U') => Power,
        (true, b'S') => Sleep,
        (true, b'H') if can_hibernate => Hibernate,
        (true, b'I') => SignOut,
        (true, b'R') => Restart,
        (true, b'U') => ShutDown,
        _ => return None,
    })
}

#[test]
fn holding_u_cannot_shut_down() {
    use Command::*;
    let press = |key: u8, power, repeat| command(key.into(), power, false, repeat);
    assert_eq!(press(b'U', false, false), Some(Power));
    assert_eq!(press(b'U', true, true), None);
    assert_eq!(press(b'U', true, false), Some(ShutDown));
    assert_eq!(press(b'S', false, false), Some(Search));
    assert_eq!(press(b'S', true, false), Some(Sleep));
    assert_eq!(press(b'R', false, false), Some(Run));
    assert_eq!(press(b'R', true, false), Some(Restart));
    assert_eq!(press(b'H', true, false), None);
    assert_eq!(command(b'H'.into(), true, true, false), Some(Hibernate));
    assert_eq!(press(b'E', true, false), None);
}
