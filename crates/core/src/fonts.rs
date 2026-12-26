//! The typeface choices: what the settings dropdown lists, and how a choice
//! maps to the stored setting. Empty stored value means the system default.

/// The choices for the dropdown: `""` (the default) first, then every installed
/// family once, sorted alphabetically without regard to case. Hidden
/// vertical-only families (`@…`) and blank names are left out.
pub fn choices(raw: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut names: Vec<String> = raw.into_iter().map(|n| n.trim().to_string()).filter(|n| !n.is_empty() && !n.starts_with('@')).collect();
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    names.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
    let mut out = vec![String::new()];
    out.extend(names);
    out
}

/// The choices with `current` among them: a stored name that is not installed
/// (anymore) still shows, just under the default, so it can be seen and left.
pub fn with_current(choices: &[String], current: &str) -> Vec<String> {
    let current = current.trim();
    if current.is_empty() || choices.iter().any(|c| same(c, current)) {
        return choices.to_vec();
    }
    let mut out = choices.to_vec();
    out.insert(1.min(out.len()), current.to_string());
    out
}

/// Which choice `current` is: index 0 for the empty (default) setting.
pub fn selected(choices: &[String], current: &str) -> Option<usize> {
    let current = current.trim();
    if current.is_empty() {
        return choices.iter().position(|c| c.is_empty());
    }
    choices.iter().position(|c| same(c, current))
}

/// The stored value for a choice, or `""` when there is no such choice.
pub fn value_at(choices: &[String], index: usize) -> &str {
    choices.get(index).map_or("", String::as_str)
}

/// What a choice is called: the given default label for `""`, the name itself otherwise.
pub fn label<'a>(value: &'a str, default: &'a str) -> &'a str {
    if value.is_empty() {
        default
    } else {
        value
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn choices_put_the_default_first_and_sort_without_case() {
        let got = choices(owned(&["consolas", "Arial", "segoe ui", "Bahnschrift"]));
        assert_eq!(got, owned(&["", "Arial", "Bahnschrift", "consolas", "segoe ui"]));
    }

    #[test]
    fn choices_deduplicate_names_differing_only_in_case() {
        let got = choices(owned(&["Segoe UI", "segoe ui", "Arial", "ARIAL", "Arial"]));
        assert_eq!(got.len(), 3);
        assert_eq!(got[0], "");
        assert!(got[1].eq_ignore_ascii_case("arial"));
        assert!(got[2].eq_ignore_ascii_case("segoe ui"));
    }

    #[test]
    fn choices_skip_hidden_vertical_and_blank_names() {
        let got = choices(owned(&["@MS Gothic", "@Arial", "", "  ", "Arial", " Arial "]));
        assert_eq!(got, owned(&["", "Arial"]));
    }

    #[test]
    fn choices_stay_with_the_default_alone_when_nothing_is_installed() {
        assert_eq!(choices(Vec::<String>::new()), owned(&[""]));
        assert_eq!(choices(owned(&["@Only Vertical"])), owned(&[""]));
    }

    #[test]
    fn the_default_maps_to_the_empty_stored_value() {
        let c = choices(owned(&["Arial", "Consolas"]));
        assert_eq!(selected(&c, ""), Some(0));
        assert_eq!(value_at(&c, 0), "");
        assert_eq!(label(value_at(&c, 0), "Default (Segoe UI)"), "Default (Segoe UI)");
        assert_eq!(label("Consolas", "Default (Segoe UI)"), "Consolas");
    }

    #[test]
    fn a_stored_name_finds_its_choice_without_case() {
        let c = choices(owned(&["Arial", "Consolas"]));
        assert_eq!(selected(&c, "consolas"), Some(2));
        assert_eq!(value_at(&c, selected(&c, "consolas").unwrap()), "Consolas");
        assert_eq!(selected(&c, "Not Installed"), None);
        assert_eq!(value_at(&c, 99), "");
    }

    #[test]
    fn an_uninstalled_stored_name_is_offered_under_the_default() {
        let c = choices(owned(&["Arial", "Consolas"]));
        let got = with_current(&c, "Old Faithful");
        assert_eq!(got, owned(&["", "Old Faithful", "Arial", "Consolas"]));
        assert_eq!(selected(&got, "Old Faithful"), Some(1));
        // Already there, or the default itself: nothing changes.
        assert_eq!(with_current(&c, "arial"), c);
        assert_eq!(with_current(&c, ""), c);
        assert_eq!(with_current(&[], "Old Faithful"), owned(&["Old Faithful"]));
    }
}
