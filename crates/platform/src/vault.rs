//! What was copied is sealed on the disk, with the key Windows keeps for this user.
use crate::util::data_dir;
use std::io::{Error, ErrorKind, Result};
use std::path::Path;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::*;

/// In front of everything sealed. Whatever comes without it is read as it is.
const MARK: &[u8] = b"Smooth sealed 1\n";

/// Not in a folder somebody chose: that may be on a stick, and another computer does not have the key.
pub fn seal(plain: Vec<u8>) -> Vec<u8> {
    let sealed = std::env::var_os("SMOOTH_HOME").is_none().then(|| crypt(&plain, true)).flatten();
    sealed.map_or(plain, |s| [MARK, &s].concat())
}
/// An error if it was sealed by another user, or on another computer.
pub fn unseal(b: Vec<u8>) -> Result<Vec<u8>> {
    match b.strip_prefix(MARK) {
        Some(s) => crypt(s, false).ok_or(Error::from(ErrorKind::InvalidData)),
        None => Ok(b),
    }
}
fn crypt(b: &[u8], seal: bool) -> Option<Vec<u8>> {
    unsafe {
        let from = CRYPT_INTEGER_BLOB { cbData: b.len().try_into().ok()?, pbData: b.as_ptr() as _ };
        let mut to = CRYPT_INTEGER_BLOB::default();
        if seal { CryptProtectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to) } else { CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to) }
            .ok()?;
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(to.pbData as _)));
        Some(out)
    }
}

pub fn read(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    unseal(std::fs::read(path)?)
}

const GITHUB_TOKEN: &str = "github.token";

/// Whether a GitHub token is saved on this PC.
pub fn has_github_token() -> bool {
    data_dir().join(GITHUB_TOKEN).is_file()
}
/// The saved GitHub token, unsealed with Windows' key for this user.
pub fn github_token() -> Option<String> {
    read_secret(&data_dir().join(GITHUB_TOKEN))
}
/// Keep a GitHub token sealed on this PC, or remove it when empty.
pub fn set_github_token(token: &str) -> Result<()> {
    write_secret(&data_dir().join(GITHUB_TOKEN), token)
}
fn read_secret(path: &Path) -> Option<String> {
    let text = String::from_utf8(read(path).ok()?).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}
fn write_secret(path: &Path, secret: &str) -> Result<()> {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            r => r,
        };
    }
    smooth_core::store::write_atomic(path, &seal(trimmed.as_bytes().to_vec()))
}
/// Is this one of the pictures that were copied?
pub fn ours(path: &str) -> bool {
    Path::new(path).starts_with(data_dir().join("stash"))
}
/// Before another program gets to see a file. One of ours becomes an ordinary picture then, and stays one:
/// nobody knows how long the other program comes back to it.
pub fn lend(path: &str) {
    if ours(path) {
        open_up(Path::new(path));
    }
}
fn open_up(path: &Path) {
    if let Some(plain) = std::fs::read(path).ok().filter(|b| b.starts_with(MARK)).and_then(|b| unseal(b).ok()) {
        let _ = smooth_core::store::write_atomic(path, &plain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_is_sealed_is_opened() {
        let sealed = seal(b"a secret".to_vec());
        assert!(sealed.starts_with(MARK) && !sealed.windows(6).any(|w| w == b"secret"));
        assert_eq!(unseal(sealed.clone()).unwrap(), b"a secret");
        assert_eq!(unseal(b"[]".to_vec()).unwrap(), b"[]");
        assert!(unseal(sealed[..sealed.len() - 4].to_vec()).is_err());
        let file = std::env::temp_dir().join(format!("smooth-vault-{}", std::process::id()));
        std::fs::write(&file, &sealed).unwrap();
        assert_eq!(read(&file).unwrap(), b"a secret");
        open_up(&file);
        assert_eq!(std::fs::read(&file).unwrap(), b"a secret");
        write_secret(&file, "ghp_test123").unwrap();
        assert_eq!(read_secret(&file).as_deref(), Some("ghp_test123"));
        write_secret(&file, "   ").unwrap();
        assert!(read_secret(&file).is_none());
        let _ = std::fs::remove_file(file);
    }
}
