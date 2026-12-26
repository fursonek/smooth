//! Keyboard layout labels for the status island.

/// Short uppercase label for a Windows BCP-47 locale tag (e.g. `"en-US"` -> `"EN"`, `"ar-EG"` -> `"AR"`).
pub fn layout_code(locale: &str) -> Option<String> {
    let primary = locale.trim().split(['-', '_']).next()?;
    if !(2..=3).contains(&primary.len()) || !primary.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Some(primary.to_ascii_uppercase())
}

/// Show the indicator only when the user has more than one distinct keyboard language installed.
pub fn has_multiple_layouts(installed: &[String]) -> bool {
    let mut first: Option<String> = None;
    for tag in installed {
        let Some(code) = layout_code(tag) else { continue };
        match &first {
            None => first = Some(code),
            Some(prev) if *prev != code => return true,
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_uppercase_primary_language_code() {
        assert_eq!(layout_code("en-US").as_deref(), Some("EN"));
        assert_eq!(layout_code("en-GB").as_deref(), Some("EN"));
        assert_eq!(layout_code("ar-EG").as_deref(), Some("AR"));
        assert_eq!(layout_code("pl-PL").as_deref(), Some("PL"));
        assert_eq!(layout_code("de-DE").as_deref(), Some("DE"));
        assert_eq!(layout_code("fr_FR").as_deref(), Some("FR"));
        assert_eq!(layout_code("ru-RU").as_deref(), Some("RU"));
        assert_eq!(layout_code("zh-CN").as_deref(), Some("ZH"));
        assert_eq!(layout_code("ja-JP").as_deref(), Some("JA"));
        assert_eq!(layout_code("ko-KR").as_deref(), Some("KO"));
        assert_eq!(layout_code(""), None);
        assert_eq!(layout_code("x"), None);
        assert_eq!(layout_code("1234"), None);
    }

    #[test]
    fn hides_indicator_for_a_single_language() {
        assert!(!has_multiple_layouts(&[]));
        assert!(!has_multiple_layouts(&["en-US".into()]));
        assert!(!has_multiple_layouts(&["en-US".into(), "en-GB".into()]));
        assert!(has_multiple_layouts(&["en-US".into(), "ar-EG".into()]));
        assert!(has_multiple_layouts(&["en-US".into(), "pl-PL".into()]));
    }
}
