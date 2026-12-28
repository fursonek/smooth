//! Icon packs are folders of pictures. Index names on a worker and decode pictures only on demand.
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Pack {
    names: BTreeMap<String, String>,
    // Only unambiguous names can ignore differences in spacing and punctuation.
    compact: BTreeMap<String, Option<String>>,
}

#[derive(Deserialize)]
struct Manifest {
    icons: BTreeMap<String, String>,
}

fn compact(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, ' ' | '-' | '_')).collect()
}

fn rank(path: &Path) -> Option<usize> {
    let ext = path.extension()?.to_str()?;
    ["png", "ico", "webp", "jpg", "jpeg", "bmp"].iter().position(|e| ext.eq_ignore_ascii_case(e))
}

impl Pack {
    /// Read the root and one level of groups. Never follow links or open paths from the manifest.
    pub fn read(folder: &Path) -> io::Result<Self> {
        let root = std::path::absolute(folder)?;
        const MAX_MANIFEST: u64 = 512 * 1024;
        let mut left = 20_000usize;
        let mut files = Vec::new();
        let mut manifest = None;
        let mut dirs = vec![root.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir)? {
                left = left.checked_sub(1).ok_or(io::ErrorKind::InvalidData)?;
                let entry = entry?;
                let kind = entry.file_type()?;
                let path = entry.path();
                if kind.is_dir() && dir == root {
                    dirs.push(path);
                } else if kind.is_file() && rank(&path).is_some() {
                    files.push(path);
                } else if kind.is_file() && dir == root && entry.file_name().eq_ignore_ascii_case("icons.toml") {
                    let mut text = String::new();
                    std::fs::File::open(path)?.take(MAX_MANIFEST + 1).read_to_string(&mut text)?;
                    if text.len() as u64 > MAX_MANIFEST {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    manifest = Some(toml::from_str::<Manifest>(text.trim_start_matches('\u{feff}')).map_err(|_| io::ErrorKind::InvalidData)?);
                }
            }
        }
        Ok(Self::index(&root, files, manifest))
    }

    fn index(root: &Path, mut files: Vec<PathBuf>, manifest: Option<Manifest>) -> Self {
        // Prefer a top-level file, then PNG over ICO, then lexical order, even on a refresh.
        files.sort_by_cached_key(|p| (p.parent() != Some(root), rank(p), p.clone()));
        let mut pack = Self::default();
        let mut paths = BTreeMap::new();
        for file in &files {
            let (Some(stem), Some(path)) = (file.file_stem().and_then(|s| s.to_str()), file.to_str()) else { continue };
            pack.names.entry(stem.to_lowercase()).or_insert_with(|| path.to_owned());
            if manifest.is_some() {
                if let Ok(relative) = file.strip_prefix(root) {
                    paths.insert(relative.to_string_lossy().replace('\\', "/").to_lowercase(), path);
                }
            }
        }
        if let Some(m) = manifest {
            for (key, relative) in m.icons {
                if let Some(path) = paths.get(&relative.replace('\\', "/").to_lowercase()) {
                    pack.names.insert(key.to_lowercase(), (*path).to_owned());
                }
            }
        }
        for (key, path) in &pack.names {
            let slot = pack.compact.entry(compact(key)).or_insert_with(|| Some(path.clone()));
            if slot.as_ref() != Some(path) {
                *slot = None;
            }
        }
        pack
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn find(&self, id: &str, name: &str, target: &str) -> Option<&str> {
        if self.is_empty() {
            return None;
        }
        let by_name = |s: &str| {
            if s.is_empty() {
                return None;
            }
            let key = s.to_lowercase();
            self.names.get(&key).map(String::as_str)
        };
        let program = |s: &str| {
            let (stem, ext) = s.rsplit(['/', '\\']).next()?.rsplit_once('.')?;
            if !ext.eq_ignore_ascii_case("exe") && !ext.eq_ignore_ascii_case("lnk") {
                return None;
            }
            by_name(stem)
        };
        by_name(id).or_else(|| by_name(name)).or_else(|| program(target)).or_else(|| program(id)).or_else(|| {
            let key = compact(&name.to_lowercase());
            if key.is_empty() {
                return None;
            }
            self.compact.get(&key)?.as_deref()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_id_then_name_then_program() {
        let pack = Pack::index(Path::new(""), ["APP.ID.ico", "Заметки.png", "Code.webp"].map(PathBuf::from).into(), None);
        assert_eq!(pack.find("app.id", "Заметки", "code.exe"), Some("APP.ID.ico"));
        assert_eq!(pack.find("other", "ЗАМЕТКИ", "Code.exe"), Some("Заметки.png"));
        assert_eq!(pack.find("other", "Editor", r"C:\Bin\CODE.EXE"), Some("Code.webp"));
        assert_eq!(pack.find(r"C:\Bin\Code.lnk", "", ""), Some("Code.webp"));
        assert_eq!(pack.find("none", "Unknown", ""), None);
    }

    #[test]
    fn punctuation_is_optional_only_for_unique_matches() {
        let files = ["Visual-Studio-Code.png", "E-dit.ico", "E_dit.png", "E-dit.png", "C.png"];
        for order in [files, [files[4], files[3], files[2], files[1], files[0]]] {
            let pack = Pack::index(Path::new(""), order.map(PathBuf::from).into(), None);
            assert_eq!(pack.find("", "Visual Studio Code", ""), Some("Visual-Studio-Code.png"));
            assert_eq!(pack.find("", "E-dit", ""), Some("E-dit.png"));
            assert_eq!(pack.find("", "Edit", ""), None);
            assert_eq!(pack.find("", "C++", ""), None);
        }
    }

    #[test]
    fn folder_groups_aliases_and_refresh() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("smooth-pack-{}-{:?}", std::process::id(), std::thread::current().id()));
        fs::create_dir(&root).unwrap();
        let group = root.join("Apps");
        fs::create_dir(&group).unwrap();
        let icon = group.join("Notes.png");
        let top = root.join("Notes.ico");
        fs::write(&icon, []).unwrap();
        fs::write(&top, []).unwrap();
        fs::write(group.join("fake.png.exe"), []).unwrap();
        let manifest = root.join("icons.toml");
        fs::write(&manifest, "[icons]\nAppID = 'apps/notes.png'\nBad = '../private.png'\nOther = 'fake.png.exe'\n").unwrap();
        let pack = Pack::read(&root).unwrap();
        assert_eq!(pack.find("AppID", "Notes", ""), icon.to_str());
        assert_eq!(pack.find("Notes", "", ""), top.to_str());
        assert_eq!(pack.find("Bad", "", ""), None);
        assert_eq!(pack.find("Other", "", ""), None);
        assert_eq!(pack.find("fake.png", "", ""), None);
        fs::remove_file(&top).unwrap();
        assert_eq!(Pack::read(&root).unwrap().find("Notes", "", ""), icon.to_str());
        fs::write(&manifest, "[icons").unwrap();
        assert!(Pack::read(&root).is_err());
        fs::remove_file(&manifest).unwrap();
        fs::remove_file(&icon).unwrap();
        fs::remove_file(group.join("fake.png.exe")).unwrap();
        fs::remove_dir(&group).unwrap();
        assert!(Pack::read(&root).unwrap().is_empty());
        fs::remove_dir(&root).unwrap();
        assert!(Pack::read(&root).is_err());
    }
}
