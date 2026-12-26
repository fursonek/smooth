//! The plan limits of the Cursor account signed in on this computer. The token stays in memory for one reading.
use crate::sqlite::Db;
use crate::web;
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::*;

const PREFIX: &str = "cursor-safe-storage:v1:";
const USAGE: &str = "https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage";
const PLAN: &str = "https://api2.cursor.sh/aiserver.v1.DashboardService/GetPlanInfo";

pub fn here() -> bool {
    db().is_some_and(|p| p.is_file())
}

pub fn reading() -> Option<(String, String)> {
    let db = Db::open(&db()?)?;
    let token = token(&db)?;
    let membership = db.value("cursorAuth/stripeMembershipType").unwrap_or_default();
    let headers = format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\nConnect-Protocol-Version: 1\r\nx-cursor-client-type: cli\r\n");
    let usage = web::post(USAGE, &headers, "{}").ok()?;
    let plan = web::post(PLAN, &headers, "{}").unwrap_or(membership);
    Some((usage, plan))
}

fn db() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Cursor\User\globalStorage\state.vscdb"))
}
fn local_state() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Cursor\Local State"))
}
fn token(db: &Db) -> Option<String> {
    let raw = db.value("cursorAuth/accessToken")?;
    let token = if let Some(rest) = raw.strip_prefix(PREFIX) { decrypt(rest)? } else { raw };
    token.starts_with("eyJ").then_some(token)
}
fn decrypt(blob: &str) -> Option<String> {
    let packed = base64(blob)?;
    if packed.len() < 3 + 12 + 16 || !packed.starts_with(b"v10") {
        return None;
    }
    let key = oscrypt_key()?;
    let plain = aes_gcm(&key, &packed[3..15], &packed[15..packed.len() - 16], &packed[packed.len() - 16..])?;
    String::from_utf8(plain).ok()
}
fn oscrypt_key() -> Option<Vec<u8>> {
    let text = std::fs::read_to_string(local_state()?).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let wrapped = base64(v.pointer("/os_crypt/encrypted_key")?.as_str()?)?;
    unprotect(wrapped.strip_prefix(b"DPAPI")?)
}
fn base64(s: &str) -> Option<Vec<u8>> {
    unsafe {
        let mut n = 0u32;
        CryptStringToBinaryA(s.as_bytes(), CRYPT_STRING_BASE64, None, &mut n, None, None).ok()?;
        let mut out = vec![0u8; n as usize];
        CryptStringToBinaryA(s.as_bytes(), CRYPT_STRING_BASE64, Some(out.as_mut_ptr()), &mut n, None, None).ok()?;
        out.truncate(n as usize);
        Some(out)
    }
}
fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut output = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&input, None, None, None, None, 0, &mut output).ok()?;
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
        Some(out)
    }
}
fn aes_gcm(key: &[u8], nonce: &[u8], data: &[u8], tag: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let mut alg = BCRYPT_ALG_HANDLE::default();
        BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_AES_ALGORITHM, None, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0)).ok().ok()?;
        let mode = BCRYPT_CHAIN_MODE_GCM;
        let mode = std::slice::from_raw_parts(mode.as_ptr() as *const u8, mode.len() * 2);
        if BCryptSetProperty(alg.into(), BCRYPT_CHAINING_MODE, mode, 0).is_err() {
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
            return None;
        }
        let mut handle = BCRYPT_KEY_HANDLE::default();
        if BCryptGenerateSymmetricKey(alg, &mut handle, None, key, 0).is_err() {
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
            return None;
        }
        let mut nonce = nonce.to_vec();
        let mut tag = tag.to_vec();
        let info = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
            cbSize: size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
            dwInfoVersion: 1,
            pbNonce: nonce.as_mut_ptr(),
            cbNonce: nonce.len() as u32,
            pbTag: tag.as_mut_ptr(),
            cbTag: tag.len() as u32,
            ..Default::default()
        };
        let mut plain = vec![0u8; data.len()];
        let mut n = 0u32;
        let ok = BCryptDecrypt(handle, Some(data), Some(&info as *const _ as *const _), Some(&mut nonce), Some(&mut plain), &mut n, BCRYPT_FLAGS(0)).is_ok();
        let _ = BCryptDestroyKey(handle);
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
        ok.then(|| {
            plain.truncate(n as usize);
            plain
        })
    }
}
