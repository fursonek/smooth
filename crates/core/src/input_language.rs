//! The short label on the language indicator, independent of how Windows reports it.

/// Use recognisable labels for English and Russian; other known languages use their ISO code.
/// A locale can be custom or unavailable; carry its language ID rather than claim another language.
pub fn label(lang: u16, iso: &str) -> String {
    match lang & 0x03ff {
        0x09 => "ENG".into(),
        0x19 => "РУС".into(),
        _ if !iso.is_empty() => iso.to_uppercase(),
        _ => format!("{lang:04X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_language_labels() {
        assert_eq!(label(0x0409, "en"), "ENG");
        assert_eq!(label(0x0809, "en"), "ENG");
        assert_eq!(label(0x0419, "ru"), "РУС");
        assert_eq!(label(0x0415, "pl"), "PL");
        assert_eq!(label(0xe400, ""), "E400");
    }
}
