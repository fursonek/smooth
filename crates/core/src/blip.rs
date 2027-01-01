pub const NAME: &str = "Blip";
pub const FAMILY: &str = "BlipStudioInc.BlipApp_eydxbjyejh39j";

pub fn installed(id: &str, name: &str) -> bool {
    id.split_once('!').is_some_and(|(family, _)| family.eq_ignore_ascii_case(FAMILY)) || name.eq_ignore_ascii_case(NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_name_can_change() {
        assert!(installed("BlipStudioInc.BlipApp_eydxbjyejh39j!App", "Blip: Send Files in a Click"));
        assert!(installed("Blip.lnk", "Blip"));
        assert!(!installed("BlipStudioInc.BlipApp_other!App", "Blipper"));
    }
}
