//! What was copied is sealed on the disk, with the key Windows keeps for this user.
use crate::util::data_dir;
use smooth_core::store::{self, Protected};
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::*;

const MARK: &[u8] = b"Smooth sealed 1\n";
const REPARSE_POINT: u32 = 0x400;

/// Even SMOOTH_HOME is encrypted. Moving that folder to another Windows account
/// does not carry the user's DPAPI key. Never fall back to writing the plaintext.
pub fn seal(plain: Vec<u8>) -> Result<Vec<u8>> {
    seal_bytes(&plain)
}
fn seal_bytes(plain: &[u8]) -> Result<Vec<u8>> {
    let sealed = crypt(plain, true)?;
    Ok([MARK, &sealed].concat())
}
/// Authentication failure (including another user's key) must not become plaintext.
pub fn unseal(b: Vec<u8>) -> Result<Vec<u8>> {
    let sealed = b.strip_prefix(MARK).ok_or_else(|| Error::from(ErrorKind::InvalidData))?;
    crypt(sealed, false)
}

/// Only explicitly recognized legacy files may be migrated by the protected loader.
pub fn open_history(b: Vec<u8>) -> Result<Protected> {
    if b.starts_with(MARK) {
        unseal(b).map(Protected::Sealed)
    } else {
        Ok(Protected::Legacy(b))
    }
}
fn crypt(b: &[u8], seal: bool) -> Result<Vec<u8>> {
    unsafe {
        let from = CRYPT_INTEGER_BLOB { cbData: b.len().try_into().map_err(|_| Error::from(ErrorKind::InvalidInput))?, pbData: b.as_ptr() as _ };
        let mut to = CRYPT_INTEGER_BLOB::default();
        if seal { CryptProtectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to) } else { CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to) }
            .map_err(|_| Error::new(if seal { ErrorKind::Other } else { ErrorKind::InvalidData }, "Windows could not protect clipboard history"))?;
        let out = if to.cbData == 0 {
            vec![]
        } else if to.pbData.is_null() {
            return Err(Error::from(ErrorKind::InvalidData));
        } else {
            std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec()
        };
        if !to.pbData.is_null() {
            LocalFree(Some(HLOCAL(to.pbData as _)));
        }
        Ok(out)
    }
}

fn ordinary(path: &Path, directory: bool) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & REPARSE_POINT == 0 && if directory { m.is_dir() } else { m.is_file() })
}

/// Is this one of the pictures that were copied? Reject relative escape components.
pub fn ours(path: &str) -> bool {
    own_path(Path::new(path))
}
fn own_path(path: &Path) -> bool {
    path.strip_prefix(data_dir().join("stash"))
        .is_ok_and(|relative| path.extension().is_some_and(|e| e == "png") && (1..=2).contains(&relative.components().count()) && relative.components().all(|c| matches!(c, Component::Normal(_))))
}

fn own_safe(path: &Path) -> bool {
    let root = data_dir().join("stash");
    let Some(parent) = path.parent() else { return false };
    ordinary(&root, true) && (parent == root || (parent.parent() == Some(root.as_path()) && ordinary(parent, true))) && ordinary(path, false)
}
/// Create a new encrypted picture without ever replacing an existing one.
pub fn save_picture(path: &Path, plain: Vec<u8>) -> Result<()> {
    if !own_path(path) {
        return Err(Error::from(ErrorKind::InvalidInput));
    }
    let sealed = seal(plain)?;
    let root = data_dir().join("stash");
    std::fs::create_dir_all(&root)?;
    if !ordinary(&root, true) {
        return Err(Error::from(ErrorKind::PermissionDenied));
    }
    let parent = path.parent().ok_or_else(|| Error::from(ErrorKind::InvalidInput))?;
    if parent != root {
        match std::fs::create_dir(parent) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        if !ordinary(parent, true) {
            return Err(Error::from(ErrorKind::PermissionDenied));
        }
    }
    let mut file = match std::fs::OpenOptions::new().create_new(true).write(true).open(path) {
        Ok(file) => file,
        // Another worker may have kept the same picture. Check it rather than
        // replacing bytes protected by a different or unavailable user key.
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return read(path).map(|_| ()),
        Err(e) => return Err(e),
    };
    let done = file.write_all(&sealed).and_then(|_| file.sync_all());
    drop(file);
    if done.is_err() {
        let _ = std::fs::remove_file(path);
    }
    done
}
pub fn remove_picture(path: &str) -> Result<()> {
    let path = Path::new(path);
    if !own_path(path) {
        return Err(Error::from(ErrorKind::InvalidInput));
    }
    if !path.exists() {
        return Ok(());
    }
    if !own_safe(path) {
        return Err(Error::from(ErrorKind::PermissionDenied));
    }
    std::fs::remove_file(path)?;
    if let Some(parent) = path.parent().filter(|p| *p != data_dir().join("stash")) {
        let _ = std::fs::remove_dir(parent);
    }
    Ok(())
}
pub fn read(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    let path = path.as_ref();
    if own_path(path) && path.exists() && !own_safe(path) {
        return Err(Error::from(ErrorKind::PermissionDenied));
    }
    let b = std::fs::read(path)?;
    if b.starts_with(MARK) {
        return unseal(b);
    }
    // Old releases (including portable mode and previously opened pictures)
    // wrote ordinary PNG files. Encrypt in place before using one again. An
    // ordinary picture elsewhere is not ours to change.
    if own_path(path) {
        if !ordinary(path, false) || !b.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(Error::from(ErrorKind::InvalidData));
        }
        store::write_atomic(path, &seal_bytes(&b)?)?;
    }
    Ok(b)
}

/// Protect legacy history remnants, including old .bad and interrupted writes.
/// The caller only runs this after the history list has opened successfully.
/// No reparse-point directories or files are followed.
pub fn migrate_legacy() -> Result<()> {
    let root = data_dir();
    let stash = root.join("stash");
    let mut first = None;
    let mut protect = |path: &Path| {
        if let Err(e) = protect_file(path) {
            first.get_or_insert(e);
        }
    };
    let bad = root.join("stash.bad");
    if bad.exists() {
        protect(&bad);
    }
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("stash.json.") && name.ends_with(".tmp") && stale(&entry.path()) {
                protect(&entry.path());
            }
        }
    }
    // An interrupted legacy write may be plaintext; leave all recent temporary
    // files alone because another instance could still be writing them.
    let is_picture = |path: &Path| path.extension().is_some_and(|e| e == "png" || (e == "tmp" && stale(path)));
    if ordinary(&stash, true) {
        if let Ok(entries) = std::fs::read_dir(&stash) {
            for entry in entries.flatten() {
                let path = entry.path();
                if ordinary(&path, true) {
                    if let Ok(pictures) = std::fs::read_dir(&path) {
                        for picture in pictures.flatten().map(|e| e.path()).filter(|p| is_picture(p)) {
                            protect(&picture);
                        }
                    }
                } else if is_picture(&path) {
                    protect(&path);
                }
            }
        }
    }
    first.map_or(Ok(()), Err)
}
fn stale(path: &Path) -> bool {
    std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).is_some_and(|age| age.as_secs() >= 3600)
}
fn protect_file(path: &Path) -> Result<()> {
    if !ordinary(path, false) {
        return Err(Error::from(ErrorKind::InvalidData));
    }
    let mut file = std::fs::File::open(path)?;
    let mut prefix = [0; 16];
    let n = file.read(&mut prefix)?;
    if prefix[..n].starts_with(MARK) {
        return Ok(());
    }
    let mut bytes = prefix[..n].to_vec();
    file.read_to_end(&mut bytes)?;
    drop(file);
    if bytes.starts_with(MARK) {
        return Ok(());
    }
    store::write_atomic(path, &seal(bytes)?)
}

fn exports() -> PathBuf {
    std::env::temp_dir().join("Smooth-clipboard-exports")
}

/// Explicit user action: give another application an ordinary temporary file.
/// The encrypted history file is never replaced by a readable copy.
pub fn lend(path: &str) -> Result<String> {
    if !ours(path) {
        return Ok(path.to_owned());
    }
    let source = Path::new(path);
    let plain = read(source)?;
    let root = exports();
    std::fs::create_dir_all(&root)?;
    if !ordinary(&root, true) {
        return Err(Error::from(ErrorKind::PermissionDenied));
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = loop {
        let dir = root.join(format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed)));
        match std::fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let name = source.file_name().ok_or_else(|| Error::from(ErrorKind::InvalidInput))?;
    let target = dir.join(name);
    let result = std::fs::OpenOptions::new().create_new(true).write(true).open(&target).and_then(|mut f| f.write_all(&plain));
    if let Err(e) = result {
        let _ = std::fs::remove_file(&target);
        let _ = std::fs::remove_dir(&dir);
        return Err(e);
    }
    Ok(target.to_string_lossy().into_owned())
}

/// A program may still be reading an exported file. Keep it for a day; on
/// startup retire old ordinary files in our own export directories only.
pub fn tidy_exports() {
    let root = exports();
    if !ordinary(&root, true) {
        return;
    }
    for dir in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        let path = dir.path();
        let name = dir.file_name().to_string_lossy().into_owned();
        if !ordinary(&path, true) || !name.split_once('-').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && b.bytes().all(|c| c.is_ascii_digit())) {
            continue;
        }
        for file in std::fs::read_dir(&path).into_iter().flatten().flatten() {
            let p = file.path();
            if ordinary(&p, false)
                && p.extension().is_some_and(|e| e == "png")
                && file.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > 86_400)
            {
                let _ = std::fs::remove_file(p);
            }
        }
        let _ = std::fs::remove_dir(path);
    }
    let _ = std::fs::remove_dir(root);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_authenticated_data_is_opened() {
        let sealed = seal(b"a secret".to_vec()).unwrap();
        assert!(sealed.starts_with(MARK) && !sealed.windows(6).any(|w| w == b"secret"));
        assert_eq!(unseal(sealed.clone()).unwrap(), b"a secret");
        assert!(unseal(b"[]".to_vec()).is_err());
        assert!(matches!(open_history(b"[]".to_vec()).unwrap(), Protected::Legacy(_)));
        assert!(open_history(sealed[..sealed.len() - 4].to_vec()).is_err());
        let file = std::env::temp_dir().join(format!("smooth-vault-{}", std::process::id()));
        std::fs::write(&file, &sealed).unwrap();
        assert_eq!(read(&file).unwrap(), b"a secret");
        assert_eq!(std::fs::read(&file).unwrap(), sealed);
        let _ = std::fs::remove_file(file);
    }
}
