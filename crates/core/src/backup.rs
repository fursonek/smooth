//! Portable settings backups. Only settings and custom app icons are included.
use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

const FORMAT: &str = "smooth-settings";
const VERSION: u32 = 1;
const MAX_FILE: u64 = 48 * 1024 * 1024;
const MAX_ICON: usize = 4 * 1024 * 1024;
const MAX_ICONS: usize = 128;
const MAX_ICON_BYTES: usize = 16 * 1024 * 1024;

/// Environment variable names and their values on the current PC.
pub type Roots = Vec<(String, String)>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backup {
    format: String,
    version: u32,
    pub settings: Config,
    icons: BTreeMap<String, Icon>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Icon {
    ext: String,
    hex: String,
}

fn portable(s: &str, roots: &Roots) -> String {
    let norm = |s: &str| s.replace('/', "\\").to_ascii_lowercase();
    let n = norm(s);
    let best = roots
        .iter()
        .filter_map(|(key, root)| {
            let root = root.trim_end_matches(['/', '\\']);
            let r = norm(root);
            if !r.is_empty() && (n == r || n.strip_prefix(&r).is_some_and(|tail| tail.starts_with('\\'))) {
                Some((key, root.len()))
            } else {
                None
            }
        })
        .max_by_key(|(_, len)| *len);
    match best {
        Some((key, len)) => format!("%{key}%{}", &s[len..]),
        None => s.to_owned(),
    }
}

fn expand(s: &str, roots: &Roots) -> String {
    for (key, root) in roots {
        let token = format!("%{key}%");
        if s.get(..token.len()).is_some_and(|p| p.eq_ignore_ascii_case(&token)) {
            return format!("{}{}", root.trim_end_matches(['/', '\\']), &s[token.len()..]);
        }
    }
    s.to_owned()
}

/// Only fields that can contain local paths are transformed. URLs and app IDs remain intact.
fn map_paths(c: &mut Config, f: impl Fn(&str) -> String) {
    fn list(v: &mut [String], f: &impl Fn(&str) -> String) {
        for s in v {
            *s = f(s);
        }
    }
    for v in [&mut c.bar.pins, &mut c.bar.start_pins].into_iter().flatten() {
        list(v, &f);
    }
    list(&mut c.bar.hidden_apps, &f);
    list(&mut c.bar.start_sidebar, &f);
    list(&mut c.bar.tray_pins, &f);
    for groups in [&mut c.bar.start_groups, &mut c.bar.start_before_import].into_iter().flatten() {
        for group in groups {
            list(&mut group.apps, &f);
        }
    }
    c.bar.icons = std::mem::take(&mut c.bar.icons).into_iter().map(|(key, value)| (f(&key), f(&value))).collect();
    list(&mut c.games.exes, &f);
    list(&mut c.feeds.calendars, &f);
    list(&mut c.ai.sources, &f);
}

fn valid_image(ext: &str, b: &[u8]) -> bool {
    match ext {
        "png" => b.starts_with(b"\x89PNG\r\n\x1a\n"),
        "ico" => b.starts_with(&[0, 0, 1, 0]),
        "jpg" | "jpeg" => b.starts_with(&[0xff, 0xd8, 0xff]),
        "bmp" => b.starts_with(b"BM"),
        "webp" => b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"),
        _ => false,
    }
}

fn encode(b: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(b.len() * 2);
    for &v in b {
        out.push(HEX[(v >> 4) as usize] as char);
        out.push(HEX[(v & 15) as usize] as char);
    }
    out
}

fn decode(s: &str) -> Result<Vec<u8>, String> {
    if s.len() > MAX_ICON * 2 || !s.len().is_multiple_of(2) {
        return Err("Invalid icon size".into());
    }
    fn digit(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        }
    }
    s.as_bytes().chunks_exact(2).map(|p| Ok(digit(p[0]).ok_or("Invalid icon data")? * 16 + digit(p[1]).ok_or("Invalid icon data")?)).collect()
}

impl Backup {
    pub fn icon_count(&self) -> usize {
        self.icons.len()
    }
    /// Missing or unsupported custom icons are omitted and counted.
    pub fn collect(config: &Config, roots: &Roots) -> (Self, usize) {
        let mut settings = config.clone();
        let mut icons = BTreeMap::new();
        let mut skipped = 0;
        let mut total = 0;
        let original = std::mem::take(&mut settings.bar.icons);
        for (id, path) in original {
            let image = (|| {
                if icons.len() >= MAX_ICONS {
                    return None;
                }
                let p = Path::new(&path);
                let ext = p.extension()?.to_str()?.to_ascii_lowercase();
                let mut bytes = Vec::new();
                std::fs::File::open(p).ok()?.take((MAX_ICON + 1) as u64).read_to_end(&mut bytes).ok()?;
                if bytes.len() > MAX_ICON || total + bytes.len() > MAX_ICON_BYTES || !valid_image(&ext, &bytes) {
                    return None;
                }
                Some((ext, bytes))
            })();
            if let Some((ext, bytes)) = image {
                total += bytes.len();
                let id = portable(&id, roots);
                icons.insert(id.clone(), Icon { ext, hex: encode(&bytes) });
                settings.bar.icons.insert(id, "embedded".into());
            } else {
                skipped += 1;
            }
        }
        // Icon IDs have already been made portable.
        let saved_icons = std::mem::take(&mut settings.bar.icons);
        map_paths(&mut settings, |s| portable(s, roots));
        settings.bar.icons = saved_icons;
        (Self { format: FORMAT.into(), version: VERSION, settings, icons }, skipped)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.format != FORMAT || self.version != VERSION {
            return Err("Unsupported Smooth backup format or version".into());
        }
        if self.icons.len() > MAX_ICONS || self.settings.bar.icons.len() != self.icons.len() {
            return Err("Invalid icon list".into());
        }
        let mut total = 0;
        for (id, icon) in &self.icons {
            if !self.settings.bar.icons.contains_key(id) {
                return Err("Unknown icon entry".into());
            }
            let b = decode(&icon.hex)?;
            total += b.len();
            if total > MAX_ICON_BYTES || !valid_image(&icon.ext, &b) {
                return Err("Invalid or oversized icon".into());
            }
        }
        Ok(())
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let mut bytes = Vec::new();
        std::fs::File::open(path).map_err(|e| e.to_string())?.take(MAX_FILE + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_FILE {
            return Err("Backup is too large".into());
        }
        let b: Self = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        b.validate()?;
        Ok(b)
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let b = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        if b.len() as u64 > MAX_FILE {
            return Err("Backup is too large".into());
        }
        // A user-selected filename may share its stem with an unrelated .tmp file.
        for n in 0..100 {
            let tmp = path.with_file_name(format!(".smooth-backup-{}-{n}.tmp", std::process::id()));
            let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
                Ok(f) => f,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            };
            let result = f.write_all(&b).and_then(|_| f.sync_all());
            drop(f);
            let result = result.and_then(|_| std::fs::rename(&tmp, path));
            if result.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            return result.map_err(|e| e.to_string());
        }
        Err("Could not create a temporary backup file".into())
    }

    /// Restore icons into Smooth's data folder. Never overwrite an existing different file.
    pub fn unpack(&self, roots: &Roots, icon_dir: &Path) -> Result<Config, String> {
        self.validate()?;
        let mut settings = self.settings.clone();
        map_paths(&mut settings, |s| expand(s, roots));
        settings.bar.icons.clear();
        if !self.icons.is_empty() {
            std::fs::create_dir_all(icon_dir).map_err(|e| e.to_string())?;
        }
        for (id, icon) in &self.icons {
            let bytes = decode(&icon.hex)?;
            let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
            let mut found = None;
            for n in 0..100 {
                let path = icon_dir.join(format!("{hash:016x}-{n}.{}", icon.ext));
                match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                    Ok(mut f) => {
                        if let Err(e) = f.write_all(&bytes).and_then(|_| f.sync_all()) {
                            drop(f);
                            let _ = std::fs::remove_file(&path);
                            return Err(e.to_string());
                        }
                        found = Some(path);
                        break;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        if std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64) && std::fs::read(&path).is_ok_and(|b| b == bytes) {
                            found = Some(path);
                            break;
                        }
                    }
                    Err(e) => return Err(e.to_string()),
                }
            }
            let path = found.ok_or("Could not allocate an icon file")?;
            settings.bar.icons.insert(expand(id, roots), path.to_string_lossy().into_owned());
        }
        settings.repair();
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_use_the_longest_root_and_relocate() {
        let old = vec![("USERPROFILE".into(), r"C:\Users\Old".into()), ("APPDATA".into(), r"C:\Users\Old\AppData\Roaming".into())];
        let new = vec![("USERPROFILE".into(), r"D:\Users\New".into()), ("APPDATA".into(), r"D:\Users\New\Roaming".into())];
        let p = portable(r"c:\users\old\AppData\Roaming\app.lnk", &old);
        assert_eq!(p, r"%APPDATA%\app.lnk");
        assert_eq!(expand(&p, &new), r"D:\Users\New\Roaming\app.lnk");
        assert_eq!(portable(r"C:\Users\Older\x", &old), r"C:\Users\Older\x");
        assert_eq!(portable("https://example.com/a", &old), "https://example.com/a");
    }
    #[test]
    fn backup_round_trip_and_invalid_data() {
        let dir = std::env::temp_dir().join(format!("smooth-backup-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let image = dir.join("icon.png");
        std::fs::write(&image, b"\x89PNG\r\n\x1a\nexample").unwrap();
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), image.to_string_lossy().into_owned());
        c.bar.icons.insert("missing".into(), dir.join("missing.png").to_string_lossy().into_owned());
        let (b, skipped) = Backup::collect(&c, &vec![]);
        assert_eq!(skipped, 1);
        let file = dir.join("settings.json");
        b.write(&file).unwrap();
        let b = Backup::read(&file).unwrap();
        let restored = b.unpack(&vec![], &dir.join("restored")).unwrap();
        assert_eq!(std::fs::read(&restored.bar.icons["app"]).unwrap(), b"\x89PNG\r\n\x1a\nexample");
        assert_eq!(b.unpack(&vec![], &dir.join("restored")).unwrap(), restored);
        let mut bad = b.clone();
        bad.version = 99;
        assert!(bad.validate().is_err());
        bad = b;
        bad.icons.get_mut("app").unwrap().ext = "../exe".into();
        assert!(bad.validate().is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
