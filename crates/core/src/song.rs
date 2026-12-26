//! What a song is called, without everything that is written after it.

/// `Midnight City (feat. Someone) - Remastered 2011` → `Midnight City`. Videos often have the artist in front.
pub fn short<'a>(title: &'a str, artist: &str) -> &'a str {
    let t = title.trim();
    for dash in [" - ", " – ", " — ", ": "] {
        if let Some((by, name)) = t.split_once(dash) {
            if same(by, artist) && !name.trim().is_empty() {
                return cut(name.trim());
            }
        }
    }
    cut(t)
}
fn cut(t: &str) -> &str {
    let marks = [" (", " [", " - ", " – ", " — ", " | ", " // ", " feat.", " ft.", " Feat.", " Ft."];
    let end = marks.iter().filter_map(|m| t.find(m)).filter(|n| *n > 0).min().unwrap_or(t.len());
    t[..end].trim_end()
}
/// Whether two names are of the same artist: `Lord Huron` and `LordHuronVEVO` are.
fn same(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let (a, b) = (plain(a), plain(b));
    a.chars().count() > 1 && b.chars().count() > 1 && (a.contains(&b) || b.contains(&a))
}

#[cfg(test)]
mod tests {
    use super::short;
    #[test]
    fn only_the_name_stays() {
        let of = |t| short(t, "");
        assert_eq!(of("Midnight City (feat. Someone) - Remastered 2011"), "Midnight City");
        assert_eq!(of("Kesariya | Brahmāstra | Official Video"), "Kesariya");
        assert_eq!(of("  Łódź – live [HD]"), "Łódź");
        assert_eq!(of("One Dance ft. Wizkid"), "One Dance");
        // Nothing to cut, or nothing would be left.
        assert_eq!((of("Twenty-One"), of("(What's the Story) Morning Glory"), of("")), ("Twenty-One", "(What's the Story) Morning Glory", ""));
    }
    #[test]
    fn the_artist_in_front_goes_too() {
        assert_eq!(short("Lord Huron - The Night We Met (Official Audio)", "LordHuronVEVO"), "The Night We Met");
        assert_eq!(short("Lord Huron - The Night We Met", "Lord Huron"), "The Night We Met");
        assert_eq!(short("Hello - Live", "Adele"), "Hello");
        assert_eq!(short("Adele - ", "Adele"), "Adele -");
    }
}
