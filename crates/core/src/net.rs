//! Pure selection rules for Wi-Fi adapters.

/// Minimal adapter state needed to choose which Wi-Fi adapter to inspect and control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdapterChoice {
    pub id: u128,
    pub connected: bool,
    pub radio_on: bool,
    pub ready: bool,
}

/// Chooses the active Wi-Fi adapter: keeps the user's explicit choice while that adapter is still
/// present, otherwise prefers a connected adapter, then an enabled ready adapter, then any ready
/// adapter, and finally the first available adapter.
pub fn pick_adapter(adapters: &[AdapterChoice], preferred: Option<u128>) -> Option<u128> {
    if let Some(id) = preferred.filter(|id| adapters.iter().any(|a| a.id == *id)) {
        return Some(id);
    }
    adapters.iter().find(|a| a.connected).or_else(|| adapters.iter().find(|a| a.radio_on && a.ready)).or_else(|| adapters.iter().find(|a| a.ready)).or_else(|| adapters.first()).map(|a| a.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_enabled_adapter_over_first_software_off_adapter() {
        let list = [AdapterChoice { id: 1, connected: false, radio_on: false, ready: true }, AdapterChoice { id: 2, connected: false, radio_on: true, ready: true }];
        assert_eq!(pick_adapter(&list, None), Some(2));
        assert_eq!(pick_adapter(&list, Some(1)), Some(1));
        assert_eq!(pick_adapter(&list, Some(99)), Some(2));
    }

    #[test]
    fn connected_adapter_takes_priority_when_no_preference_is_set() {
        let list = [AdapterChoice { id: 1, connected: false, radio_on: true, ready: true }, AdapterChoice { id: 2, connected: true, radio_on: true, ready: true }];
        assert_eq!(pick_adapter(&list, None), Some(2));
        assert_eq!(pick_adapter(&[], None), None);
    }
}
