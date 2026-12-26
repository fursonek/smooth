//! Per-user DPAPI protection for the clipboard index. Pictures are separate files.
use crate::app::file;
use smooth_core::{
    stash::{Stash, StashKind},
    store,
};
use std::io::{Error, Result};
use windows::core::PCWSTR;
use windows::Win32::{
    Foundation::{LocalFree, HLOCAL},
    Security::Cryptography::*,
};

fn protect(data: &[u8], seal: bool) -> Result<Vec<u8>> {
    if data.is_empty() || data.len() > u32::MAX as usize {
        return Err(Error::other("Invalid clipboard data"));
    }
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if seal {
            CryptProtectData(&input, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        }
        .map_err(|e| Error::other(e.to_string()))?;
        let data = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(data)
    }
}

pub fn save(stash: &Stash) -> Result<()> {
    save_to(stash, &file("stash.dpapi"))
}
fn save_to(stash: &Stash, path: &std::path::Path) -> Result<()> {
    let mut clean = stash.clone();
    clean.items.retain(|i| !matches!(i.kind, StashKind::Code { .. }));
    let plain = serde_json::to_vec(&clean)?;
    let encrypted = protect(&plain, true)?;
    if protect(&encrypted, false)? != plain {
        return Err(Error::other("Clipboard verification failed"));
    }
    store::write_atomic(path, &encrypted)
}
pub fn load() -> Result<Stash> {
    load_from(&file("stash.json"), &file("stash.dpapi"))
}
fn load_from(old: &std::path::Path, path: &std::path::Path) -> Result<Stash> {
    let mut stash: Stash = if path.try_exists()? {
        serde_json::from_slice(&protect(&std::fs::read(path)?, false)?)?
    } else if old.try_exists()? {
        let data = serde_json::from_slice(&std::fs::read(old)?)?;
        save_to(&data, path)?;
        std::fs::remove_file(old)?;
        data
    } else {
        Stash::default()
    };
    stash.items.retain(|i| !matches!(i.kind, StashKind::Code { .. }));
    Ok(stash)
}
pub fn excluded(from: &str, list: &str) -> bool {
    let name = from.rsplit(['/', '\\']).next().unwrap_or("");
    list.split([',', ';']).map(str::trim).any(|s| !s.is_empty() && s.eq_ignore_ascii_case(name))
}
#[test]
fn exclusions_match_exact_executable() {
    assert!(excluded(r"C:\Program Files\Foo.EXE", "bar.exe, foo.exe"));
    assert!(!excluded("otherfoo.exe", "foo.exe"));
}
#[test]
fn dpapi_roundtrip() {
    let plain = b"Smooth test clipboard";
    let protected = protect(plain, true).unwrap();
    assert_ne!(protected, plain);
    assert_eq!(protect(&protected, false).unwrap(), plain);
}

#[test]
fn migration_preserves_text_and_drops_codes() {
    let dir = std::env::temp_dir().join(format!("smooth-migrate-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let old = dir.join("stash.json");
    let new = dir.join("stash.dpapi");
    let mut stash = Stash::default();
    stash.push(StashKind::Text("example text".into()), 123, None);
    stash.push(StashKind::Code { code: "123456".into(), from: "test".into() }, 124, None);
    store::save(&old, &stash).unwrap();
    let fresh = load_from(&old, &new).unwrap();
    assert!(!old.exists());
    assert_eq!(fresh.items.len(), 1);
    assert_eq!(load_from(&old, &new).unwrap().items[0].kind, StashKind::Text("example text".into()));
    std::fs::write(&new, b"invalid").unwrap();
    assert!(load_from(&old, &new).is_err());
    assert_eq!(std::fs::read(&new).unwrap(), b"invalid");
    std::fs::remove_file(new).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
