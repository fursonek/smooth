// Keep the translator-friendly files on disk. Ship one English index and
// a contiguous block of UTF-8 with byte offsets for each language.
mod catalogue;
use std::{env, fs, path::PathBuf};
include!("bucket.rs");

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut errors = Vec::new();
    let mut sources = Vec::new();
    for &(tag, forms) in catalogue::CATALOGUES {
        let path = PathBuf::from(format!("src/{tag}.txt"));
        println!("cargo:rerun-if-changed={}", path.display());
        let source = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        sources.push((tag, forms, path, source));
    }
    let mut tables = Vec::new();
    let mut keys = std::collections::BTreeSet::new();
    for (tag, forms, path, source) in &sources {
        let entries = catalogue::parse(path, source, *forms, &mut errors);
        keys.extend(entries.keys().copied());
        tables.push((tag, path, entries));
    }
    let mut keys: Vec<_> = keys.into_iter().collect();
    keys.sort_by_key(|key| bucket(key));
    let starts: [usize; 257] = std::array::from_fn(|b| keys.partition_point(|key| bucket(key) < b));
    let mut offset = "u16";
    for (tag, path, entries) in tables {
        let mut text = String::new();
        let mut offsets = vec![0];
        for key in &keys {
            if let Some(value) = entries.get(key) {
                text.push_str(value);
                offsets.push(text.len());
            } else {
                errors.push(format!("{}: missing {key}", path.display()));
            }
        }
        if text.len() > u16::MAX as usize {
            offset = "u32";
        }
        fs::write(out.join(tag), text).unwrap();
        fs::write(out.join(format!("{tag}.rs")), format!("&{offsets:?}")).unwrap();
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    let index = format!("type Offset = {offset};\nconst STARTS: &[Offset] = &{starts:?};\nconst KEYS: &[&str] = &{keys:?};");
    fs::write(out.join("keys.rs"), index).unwrap();
}
