//! Keys and ciphers, all of them from Windows.
use windows::core::{Error, Owned, Result};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Security::Cryptography::*;

pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok()?;
    Ok(b)
}
fn hash<const N: usize>(kind: BCRYPT_ALG_HANDLE, key: Option<&[u8]>, b: &[u8]) -> Result<[u8; N]> {
    let mut sum = [0; N];
    unsafe { BCryptHash(kind, key, b, &mut sum) }.ok()?;
    Ok(sum)
}
pub fn sha256(b: &[u8]) -> Result<[u8; 32]> {
    hash(BCRYPT_SHA256_ALG_HANDLE, None, b)
}
pub fn sha512(b: &[u8]) -> Result<[u8; 64]> {
    hash(BCRYPT_SHA512_ALG_HANDLE, None, b)
}
pub fn hmac(key: &[u8], b: &[u8]) -> Result<[u8; 32]> {
    hash(BCRYPT_HMAC_SHA256_ALG_HANDLE, Some(key), b)
}
/// HKDF with SHA-256, for keys no longer than one sum.
pub fn derive(secret: &[u8], salt: &[u8], info: &[u8]) -> Result<[u8; 32]> {
    let salt = if salt.is_empty() { &[0; 32] } else { salt };
    hmac(&hmac(salt, secret)?, &[info, &[1]].concat())
}
/// Whether two sums are the same, without telling by the time it takes where they differ.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

/// A pair of keys on the curve P-256.
pub struct Pair {
    key: Owned<BCRYPT_KEY_HANDLE>,
    pub x: [u8; 32],
    pub y: [u8; 32],
}
// Windows allows the use of a key from any thread.
unsafe impl Send for Pair {}
unsafe impl Sync for Pair {}
impl Pair {
    fn new(kind: BCRYPT_ALG_HANDLE) -> Result<Pair> {
        unsafe {
            let mut k = BCRYPT_KEY_HANDLE::default();
            BCryptGenerateKeyPair(kind, &mut k, 256, 0).ok()?;
            let key = Owned::new(k);
            BCryptFinalizeKeyPair(*key, 0).ok()?;
            let (mut b, mut n) = ([0; 72], 0);
            BCryptExportKey(*key, None, BCRYPT_ECCPUBLIC_BLOB, Some(&mut b), &mut n, 0).ok()?;
            let part = |i: usize| b[i..i + 32].try_into().unwrap_or_default();
            Ok(Pair { key, x: part(8), y: part(40) })
        }
    }
    pub fn to_agree() -> Result<Pair> {
        Self::new(BCRYPT_ECDH_P256_ALG_HANDLE)
    }
    pub fn to_sign() -> Result<Pair> {
        Self::new(BCRYPT_ECDSA_P256_ALG_HANDLE)
    }
    /// The secret shared with the owner of a public key, which Windows checks to be on the curve.
    pub fn agree(&self, theirs: &[u8; 64]) -> Result<[u8; 32]> {
        unsafe {
            let blob = [&BCRYPT_ECDH_PUBLIC_P256_MAGIC.to_le_bytes()[..], &32u32.to_le_bytes(), theirs].concat();
            let mut k = BCRYPT_KEY_HANDLE::default();
            BCryptImportKeyPair(BCRYPT_ECDH_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut k, &blob, 0).ok()?;
            let k = Owned::new(k);
            let mut s = BCRYPT_SECRET_HANDLE::default();
            BCryptSecretAgreement(*self.key, *k, &mut s, 0).ok()?;
            let s = Owned::new(s);
            let (mut b, mut n) = ([0; 32], 0);
            BCryptDeriveKey(*s, BCRYPT_KDF_RAW_SECRET, None, Some(&mut b), &mut n, 0).ok()?;
            // Everybody else begins with the other end.
            b.reverse();
            Ok(b)
        }
    }
    pub fn sign(&self, b: &[u8]) -> Result<[u8; 64]> {
        let (mut s, mut n) = ([0; 64], 0);
        unsafe { BCryptSignHash(*self.key, None, &sha256(b)?, Some(&mut s), &mut n, BCRYPT_FLAGS(0)) }.ok()?;
        Ok(s)
    }
}

/// AES in blocks that hang together, the key made ready once.
pub struct Aes(Owned<BCRYPT_KEY_HANDLE>);
unsafe impl Send for Aes {}
impl Aes {
    fn with(kind: BCRYPT_ALG_HANDLE, key: &[u8]) -> Result<Aes> {
        let mut k = BCRYPT_KEY_HANDLE::default();
        unsafe {
            BCryptGenerateSymmetricKey(kind, &mut k, None, key, 0).ok()?;
            Ok(Aes(Owned::new(k)))
        }
    }
    pub fn new(key: &[u8; 32]) -> Result<Aes> {
        Self::with(BCRYPT_AES_CBC_ALG_HANDLE, key)
    }
    pub fn lock(&self, iv: &[u8; 16], b: &[u8]) -> Result<Vec<u8>> {
        // Windows writes into it.
        let (mut iv, mut out, mut n) = (*iv, vec![0; b.len() / 16 * 16 + 16], 0);
        unsafe { BCryptEncrypt(*self.0, Some(b), None, Some(&mut iv), Some(&mut out), &mut n, BCRYPT_BLOCK_PADDING) }.ok()?;
        out.truncate(n as usize);
        Ok(out)
    }
    pub fn unlock(&self, iv: &[u8; 16], b: &[u8]) -> Result<Vec<u8>> {
        let (mut iv, mut out, mut n) = (*iv, vec![0; b.len()], 0);
        unsafe { BCryptDecrypt(*self.0, Some(b), None, Some(&mut iv), Some(&mut out), &mut n, BCRYPT_BLOCK_PADDING) }.ok()?;
        out.truncate(n as usize);
        Ok(out)
    }
}
/// Opens AES-GCM: twelve bytes to begin with, what was locked, sixteen to check it by.
pub fn open(key: &[u8], also: &[u8], b: &[u8]) -> Result<Vec<u8>> {
    let bad = || Error::from_hresult(E_INVALIDARG);
    let (nonce, rest) = b.split_at_checked(12).ok_or_else(bad)?;
    let (body, tag) = rest.split_at_checked(rest.len().checked_sub(16).ok_or_else(bad)?).ok_or_else(bad)?;
    let k = Aes::with(BCRYPT_AES_GCM_ALG_HANDLE, key)?;
    let how = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        pbNonce: nonce.as_ptr().cast_mut(),
        cbNonce: 12,
        pbAuthData: also.as_ptr().cast_mut(),
        cbAuthData: also.len() as u32,
        pbTag: tag.as_ptr().cast_mut(),
        cbTag: 16,
        ..Default::default()
    };
    let (mut out, mut n) = (vec![0; body.len()], 0);
    unsafe { BCryptDecrypt(*k.0, Some(body), Some((&raw const how).cast()), None, Some(&mut out), &mut n, BCRYPT_FLAGS(0)) }.ok()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }
    /// The examples of RFC 5869, the first cut to one sum.
    #[test]
    fn keys_are_derived_as_everywhere() {
        let info = hex("f0f1f2f3f4f5f6f7f8f9");
        let a = derive(&[0x0b; 22], &hex("000102030405060708090a0b0c"), &info).unwrap();
        assert_eq!(a[..], hex("3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf"));
        let b = derive(&[0x0b; 22], &[], &[]).unwrap();
        assert_eq!(b[..], hex("8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d"));
    }
    /// The first block of the example in NIST SP 800-38A, F.2.5.
    #[test]
    fn aes_as_everywhere() {
        let key: [u8; 32] = hex("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4").try_into().unwrap();
        let iv = std::array::from_fn(|i| i as u8);
        let a = Aes::new(&key).unwrap();
        let l = a.lock(&iv, &hex("6bc1bee22e409f96e93d7e117393172a")).unwrap();
        assert_eq!(l[..16], hex("f58c4c04d6e5f1ba779eabfb5f7bfbd6"));
        for n in [0, 1, 15, 16, 17, 70000] {
            let b = vec![7; n];
            assert_eq!(a.unlock(&iv, &a.lock(&iv, &b).unwrap()).unwrap(), b);
        }
        assert!(a.unlock(&iv, &[1; 15]).is_err());
    }
    /// Test case 2 of the paper on GCM: a block of zeros.
    #[test]
    fn gcm_as_everywhere() {
        let mut b = [&[0; 12][..], &hex("0388dace60b6a392f328c2b971b2fe78ab6e47d42cec13bdf53a67b21257bddf")].concat();
        assert_eq!(open(&[0; 16], &[], &b).unwrap(), [0; 16]);
        b[20] ^= 1;
        assert!(open(&[0; 16], &[], &b).is_err());
        assert!(open(&[0; 16], &[], &[0; 20]).is_err());
    }
    #[test]
    fn both_sides_agree() {
        let (a, b) = (Pair::to_agree().unwrap(), Pair::to_agree().unwrap());
        let of = |p: &Pair| [p.x, p.y].concat().try_into().unwrap();
        assert_eq!(a.agree(&of(&b)).unwrap(), b.agree(&of(&a)).unwrap());
        // Not a point of the curve.
        assert!(a.agree(&[1; 64]).is_err());
        assert_ne!(Pair::to_sign().unwrap().sign(b"x").unwrap(), [0; 64]);
        assert!(same(&[1, 2], &[1, 2]) && !same(&[1, 2], &[1, 3]) && !same(&[1], &[1, 1]));
    }
}
