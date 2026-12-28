//! Read the layout records in a Start11 settings export without importing registry values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub targets: Vec<String>,
}

fn quoted(s: &str) -> Option<(String, &str)> {
    let mut it = s.trim_start().strip_prefix('"')?.char_indices().peekable();
    let mut out = String::new();
    while let Some((i, c)) = it.next() {
        match c {
            '"' => return Some((out, &s.trim_start()[i + 2..])),
            '\\' => match it.peek().map(|(_, c)| *c) {
                Some('\\' | '"') => {
                    out.push(it.next()?.1);
                }
                _ => out.push(c),
            },
            _ => out.push(c),
        }
    }
    None
}

fn decode(bytes: &[u8]) -> Result<String, &'static str> {
    if bytes.starts_with(&[0xff, 0xfe]) {
        let bytes = &bytes[2..];
        if !bytes.len().is_multiple_of(2) {
            return Err("Invalid encoding");
        }
        let words: Vec<_> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        String::from_utf16(&words).map_err(|_| "Invalid encoding")
    } else {
        std::str::from_utf8(bytes).map(|s| s.trim_start_matches('\u{feff}').to_owned()).map_err(|_| "Invalid encoding")
    }
}

/// Only numbered strings in the Start11 layout sections are read. No registry operations occur.
pub fn parse(bytes: &[u8]) -> Result<Vec<Group>, &'static str> {
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("Backup is too large");
    }
    let text = decode(bytes)?;
    if !text.starts_with("Windows Registry Editor Version 5.00") {
        return Err("Unsupported backup format");
    }
    const ROOT: &str = r"HKEY_CURRENT_USER\Software\Stardock\Start8\Start8.ini\";
    let mut section = String::new();
    let mut sections: std::collections::BTreeMap<String, Vec<(String, String)>> = Default::default();
    for line in text.lines().map(str::trim) {
        if let Some(s) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = s.strip_prefix(ROOT).unwrap_or("").to_string();
        } else if !section.is_empty() {
            if let Some((key, rest)) = quoted(line) {
                if let Some((value, _)) = rest.trim_start().strip_prefix('=').and_then(quoted) {
                    sections.entry(section.clone()).or_default().push((key, value));
                }
            }
        }
    }
    let mut order = sections.get("Groups").cloned().unwrap_or_default();
    order.sort_by_key(|(k, _)| k.parse::<usize>().unwrap_or(usize::MAX));
    let mut groups = Vec::new();
    for (_, value) in order {
        let fields: Vec<_> = value.split('|').collect();
        let Some(id) = fields.first().filter(|s| s.starts_with("GRP") && s[3..].chars().all(|c| c.is_ascii_digit())) else { continue };
        let name = fields.get(1).filter(|s| !s.is_empty()).copied().unwrap_or("Group").to_string();
        let key = format!(r"GroupContents\{id}");
        let mut tiles = Vec::new();
        for (index, value) in sections.get(&key).into_iter().flatten() {
            let Some(index) = index.parse::<usize>().ok() else { continue };
            let parts: Vec<_> = value.split('|').collect();
            if parts.len() < 5 || parts[0].is_empty() {
                continue;
            }
            let x = parts[3].parse::<i32>().unwrap_or(0);
            let y = parts[4].parse::<i32>().unwrap_or(0);
            tiles.push((y, x, index, parts[0].to_string()));
        }
        tiles.sort_by_key(|(y, x, i, _)| (*y, *x, *i));
        groups.push(Group { name, targets: tiles.into_iter().map(|(_, _, _, t)| t).collect() });
    }
    if groups.is_empty() {
        let mut pins = sections.get("Pinned").cloned().unwrap_or_default();
        pins.sort_by_key(|(_, v)| v.parse::<usize>().unwrap_or(usize::MAX));
        if !pins.is_empty() {
            groups.push(Group { name: "Pinned".into(), targets: pins.into_iter().map(|(k, _)| k).collect() });
        }
    }
    if groups.is_empty() {
        return Err("No Start11 groups found");
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_only_layout_and_orders_tiles() {
        let s = r#"Windows Registry Editor Version 5.00

[HKEY_CURRENT_USER\Software\Stardock\Start8\Start8.ini\Groups]
"1"="GRP10|Design|0|"
[HKEY_CURRENT_USER\Software\Stardock\Start8\Start8.ini\GroupContents\GRP10]
"0"="C:\\b.exe|-1|1|2|0|-1||1"
"1"="App.Id|-1|1|0|0|-1||2"
[HKEY_CURRENT_USER\Software\Other]
"0"="ignored"
"#;
        let bytes: Vec<_> = [0xff, 0xfe].into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let g = parse(&bytes).unwrap();
        assert_eq!(g, vec![Group { name: "Design".into(), targets: vec!["App.Id".into(), r"C:\b.exe".into()] }]);
    }
    #[test]
    fn rejects_unrelated_and_broken_files() {
        assert!(parse(b"not a backup").is_err());
        assert!(parse(&[0xff, 0xfe, 1]).is_err());
    }
}
