// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Client TLS configuration and optional Apple ID identity loading for AirDrop sending.
//!
//! When an Apple ID software identity (`certificate.der`, `key.pk8.der`, `validation_record.cms`)
//! is present via `NEKODROP_IDENTITY` or `%LOCALAPPDATA%\nekodrop\appleid`, the sender presents
//! it so iPhone/iPad receivers in "Contacts Only" mode recognize the account. Otherwise it sends
//! anonymously for "Everyone for 10 Minutes" mode.

use regex::bytes::Regex;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::pem::{self, PemObject};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{ClientConfig, DigitallySignedStruct, DistinguishedName, ServerConfig, SignatureScheme};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

const CERTIFICATE: &str = "certificate.self-signed.pem";
const KEY: &str = "key.self-signed.pem";

pub fn default_keys_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("nekodrop").join("keys")
}

#[derive(Debug)]
pub struct IdentityError(pub String);

impl std::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for IdentityError {}

#[allow(deprecated)]
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub struct AppleId {
    dir: PathBuf,
}

fn find_apple_identity_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("NEKODROP_IDENTITY").map(PathBuf::from) {
        if is_complete_identity(&dir) {
            return Some(dir);
        }
    }
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let root = local.join("nekodrop").join("appleid");
    let direct = root.join("identity");
    if is_complete_identity(&direct) {
        return Some(direct);
    }
    // Check profile subdirectories under %LOCALAPPDATA%\nekodrop\appleid\*
    let entries = std::fs::read_dir(&root).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join("identity");
        if is_complete_identity(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_complete_identity(dir: &Path) -> bool {
    ["certificate.der", "key.pk8.der", "validation_record.cms"]
        .iter()
        .all(|n| dir.join(n).is_file())
}

static APPLE: OnceLock<Option<AppleId>> = OnceLock::new();

pub fn apple() -> Option<&'static AppleId> {
    APPLE
        .get_or_init(|| find_apple_identity_dir().map(|dir| AppleId { dir }))
        .as_ref()
}

pub fn apple_status() -> Option<String> {
    let id = apple()?;
    let account = std::fs::read_to_string(id.dir.join("account.txt"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Some(account.unwrap_or_else(|| id.dir.display().to_string()))
}

impl AppleId {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.dir.join(name)).ok()
    }

    pub fn record(&self) -> Option<Vec<u8>> {
        self.read("validation_record.cms")
    }

    fn certificates(&self) -> Option<Vec<CertificateDer<'static>>> {
        let mut certs = vec![CertificateDer::from(self.read("certificate.der")?)];
        if let Some(i) = self.read("intermediate.der") {
            certs.push(CertificateDer::from(i));
        }
        Some(certs)
    }

    fn chain(&self) -> Option<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
        let key_bytes = self.read("key.pk8.der")?;
        let key = if key_bytes.starts_with(b"-----") {
            PrivateKeyDer::from_pem_slice(&key_bytes).ok()?
        } else {
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_bytes))
        };
        Some((self.certificates()?, key))
    }

    pub fn ble_hashes(&self) -> String {
        let (emails, phones) = record_hashes(&self.record().unwrap_or_default());
        let first2 = |v: &Vec<String>, i: usize| {
            v.get(i)
                .map(|h| h[..4].to_string())
                .unwrap_or_else(|| "0000".into())
        };
        format!(
            "{}{}{}{}",
            first2(&emails, 0),
            first2(&phones, 0),
            first2(&emails, 0),
            first2(&emails, 1)
        )
    }

    pub fn contacts(&self) -> HashSet<String> {
        let Some(text) = self.read("contact_hashes.txt") else {
            return HashSet::new();
        };
        String::from_utf8_lossy(&text)
            .lines()
            .map(|l| l.trim().to_lowercase())
            .filter(|l| l.len() == 64)
            .collect()
    }

    pub fn is_contact(&self, sender_record: Option<&[u8]>) -> bool {
        self.contact_with(self.record().as_deref(), sender_record)
    }

    fn contact_with(&self, own_record: Option<&[u8]>, sender_record: Option<&[u8]>) -> bool {
        let Some(sr) = sender_record.filter(|r| !r.is_empty()) else {
            return false;
        };
        if let (Some(own), Some(theirs)) = (own_record.and_then(alt_dsid), alt_dsid(sr)) {
            if own == theirs {
                return true;
            }
        }
        let (emails, phones) = record_hashes(sr);
        let known = self.contacts();
        emails.iter().chain(phones.iter()).any(|h| known.contains(h))
    }
}

type Chain = (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>);

fn load_pem(cert: &Path, key: &Path) -> Result<Chain, IdentityError> {
    let e = |x: pem::Error| IdentityError(x.to_string());
    let certs = CertificateDer::pem_file_iter(cert)
        .map_err(e)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(e)?;
    let key = PrivateKeyDer::from_pem_file(key).map_err(e)?;
    if certs.is_empty() {
        return Err(IdentityError("no certificate".into()));
    }
    Ok((certs, key))
}

pub fn self_signed(keys_dir: &Path) -> Result<Chain, IdentityError> {
    let cert_path = keys_dir.join(CERTIFICATE);
    let key_path = keys_dir.join(KEY);
    if cert_path.is_file() && key_path.is_file() {
        if let Ok(pair) = load_pem(&cert_path, &key_path) {
            return Ok(pair);
        }
        log::warn!("stored self-signed cert unreadable; regenerating");
    }
    std::fs::create_dir_all(keys_dir)
        .map_err(|e| IdentityError(format!("{}: {e}", keys_dir.display())))?;
    let kp = rcgen::KeyPair::generate().map_err(|e| IdentityError(e.to_string()))?;
    let mut params = rcgen::CertificateParams::new(Vec::<String>::new())
        .map_err(|e| IdentityError(e.to_string()))?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "AirDrop receiver");
    let cert = params
        .self_signed(&kp)
        .map_err(|e| IdentityError(e.to_string()))?;
    let pem = kp.serialize_pem();
    std::fs::write(&cert_path, cert.pem()).map_err(|e| IdentityError(e.to_string()))?;
    std::fs::write(&key_path, pem.as_bytes()).map_err(|e| IdentityError(e.to_string()))?;
    Ok((
        vec![cert.der().clone()],
        PrivateKeyDer::from_pem_slice(pem.as_bytes()).map_err(|e| IdentityError(e.to_string()))?,
    ))
}

fn tune_server(mut c: ServerConfig) -> ServerConfig {
    c.max_fragment_size = None;
    c.send_tls13_tickets = 0;
    c
}

pub fn server_config(keys_dir: &Path) -> Result<Arc<ServerConfig>, IdentityError> {
    let builder = ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| IdentityError(e.to_string()))?
        .with_client_cert_verifier(Arc::new(AirDropVerifier));
    if let Some((certs, key)) = apple().and_then(|a| a.chain()) {
        match builder.clone().with_single_cert(certs, key) {
            Ok(c) => {
                log::info!("AirDrop receiver using Apple ID TLS certificate");
                return Ok(Arc::new(tune_server(c)));
            }
            Err(e) => log::warn!("Apple ID identity unusable for receiving, staying anonymous: {e}"),
        }
    }
    let (certs, key) = self_signed(keys_dir)?;
    let c = builder
        .with_single_cert(certs, key)
        .map_err(|e| IdentityError(e.to_string()))?;
    Ok(Arc::new(tune_server(c)))
}

#[derive(Default)]
pub(crate) struct Snapshot {
    pub(crate) record: Option<Vec<u8>>,
    pub(crate) contact: bool,
    pub(crate) account: Option<String>,
    pub(crate) proven_contact: bool,
}

pub(crate) fn snapshot(sender: Option<&[u8]>, chain: &[CertificateDer<'_>]) -> Option<Snapshot> {
    let proven = crate::proof::sender(chain, sender);
    let account = proven.as_ref().map(|p| p.id.clone());
    let Some(id) = apple() else {
        return Some(Snapshot { account, ..Snapshot::default() });
    };
    let record = id.record();
    let contact = id.contact_with(record.as_deref(), sender);
    let proven_contact = proven.is_some_and(|p| id.contact_with(record.as_deref(), Some(&p.record)));
    Some(Snapshot { record, contact, account, proven_contact })
}

pub fn allowed(sender_record: Option<&[u8]>) -> bool {
    let _ = sender_record;
    true
}

pub fn is_contact(sender_record: Option<&[u8]>) -> bool {
    apple().is_some_and(|a| a.is_contact(sender_record))
}

pub fn record() -> Option<Vec<u8>> {
    apple().and_then(|a| a.record())
}

pub fn client_config() -> Result<Arc<ClientConfig>, IdentityError> {
    let b = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| IdentityError(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AirDropVerifier));
    if let Some((certs, key)) = apple().and_then(|a| a.chain()) {
        match b.clone().with_client_auth_cert(certs, key) {
            Ok(c) => {
                log::info!("AirDrop sender using Apple ID TLS client certificate");
                return Ok(Arc::new(c));
            }
            Err(e) => log::warn!("Apple ID identity unusable for sending, falling back to anonymous: {e}"),
        }
    }
    Ok(Arc::new(b.with_no_client_auth()))
}

#[derive(Debug)]
struct AirDropVerifier;

impl ServerCertVerifier for AirDropVerifier {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let standard = rustls::crypto::verify_tls12_signature(
            msg,
            cert,
            sig,
            &provider().signature_verification_algorithms,
        );
        match standard {
            Ok(valid) => Ok(valid),
            Err(error) => {
                verify_legacy_rsa_signature(msg, cert, sig.scheme, sig.signature(), false)
                    .ok_or(error)
            }
        }
    }

    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let standard = rustls::crypto::verify_tls13_signature(
            msg,
            cert,
            sig,
            &provider().signature_verification_algorithms,
        );
        match standard {
            Ok(valid) => Ok(valid),
            Err(error) => verify_legacy_rsa_signature(msg, cert, sig.scheme, sig.signature(), true)
                .ok_or(error),
        }
    }

    #[allow(deprecated)]
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

impl ClientCertVerifier for AirDropVerifier {
    fn client_auth_mandatory(&self) -> bool {
        false
    }
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        ServerCertVerifier::verify_tls12_signature(self, msg, cert, sig)
    }
    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        ServerCertVerifier::verify_tls13_signature(self, msg, cert, sig)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        ServerCertVerifier::supported_verify_schemes(self)
    }
}

fn verify_legacy_rsa_signature(
    msg: &[u8],
    cert: &CertificateDer<'_>,
    scheme: SignatureScheme,
    signature: &[u8],
    tls13: bool,
) -> Option<HandshakeSignatureValid> {
    use rsa::pkcs8::DecodePublicKey;
    use rsa::signature::Verifier;
    use rsa::traits::PublicKeyParts;

    let parsed = rustls::server::ParsedCertificate::try_from(cert).ok()?;
    let spki = parsed.subject_public_key_info();
    let key = rsa::PublicKey::from_public_key_der(spki.as_ref()).ok()?;
    if key.size() != 128 {
        return None;
    }
    let valid = match scheme {
        SignatureScheme::RSA_PSS_SHA256 => verify_pss::<rsa::sha2::Sha256>(&key, msg, signature),
        SignatureScheme::RSA_PSS_SHA384 => verify_pss::<rsa::sha2::Sha384>(&key, msg, signature),
        SignatureScheme::RSA_PSS_SHA512 => verify_pss::<rsa::sha2::Sha512>(&key, msg, signature),
        SignatureScheme::RSA_PKCS1_SHA256 if !tls13 => {
            rsa::pkcs1v15::Signature::try_from(signature)
                .map(|signed| {
                    rsa::pkcs1v15::VerifyingKey::<rsa::sha2::Sha256>::new(key.clone())
                        .verify(msg, &signed)
                        .is_ok()
                })
                .unwrap_or(false)
        }
        SignatureScheme::RSA_PKCS1_SHA384 if !tls13 => {
            rsa::pkcs1v15::Signature::try_from(signature)
                .map(|signed| {
                    rsa::pkcs1v15::VerifyingKey::<rsa::sha2::Sha384>::new(key.clone())
                        .verify(msg, &signed)
                        .is_ok()
                })
                .unwrap_or(false)
        }
        SignatureScheme::RSA_PKCS1_SHA512 if !tls13 => {
            rsa::pkcs1v15::Signature::try_from(signature)
                .map(|signed| {
                    rsa::pkcs1v15::VerifyingKey::<rsa::sha2::Sha512>::new(key.clone())
                        .verify(msg, &signed)
                        .is_ok()
                })
                .unwrap_or(false)
        }
        _ => false,
    };
    valid.then(HandshakeSignatureValid::assertion)
}

fn verify_pss<D>(key: &rsa::PublicKey, msg: &[u8], signature: &[u8]) -> bool
where
    D: rsa::sha2::digest::Digest + rsa::sha2::digest::FixedOutputReset,
{
    use rsa::signature::Verifier;
    let Ok(signature) = rsa::pss::Signature::try_from(signature) else {
        return false;
    };
    rsa::pss::VerifyingKey::<D>::new(key.clone())
        .verify(msg, &signature)
        .is_ok()
}

fn hex_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"<string>\s*([0-9A-Fa-f]{64})\s*</string>").unwrap())
}

fn data_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"<data>\s*([A-Za-z0-9+/=\s]+?)\s*</data>").unwrap())
}

fn array<'a>(blob: &'a [u8], key: &[u8]) -> &'a [u8] {
    let needle = [b"<key>".as_slice(), key, b"</key>"].concat();
    let Some(at) = find(blob, &needle, 0) else {
        return b"";
    };
    let Some(start) = find(blob, b"<array>", at) else {
        return b"";
    };
    let Some(end) = find(blob, b"</array>", start) else {
        return b"";
    };
    &blob[start..end]
}

fn find(h: &[u8], n: &[u8], from: usize) -> Option<usize> {
    h.get(from..)?
        .windows(n.len())
        .position(|w| w == n)
        .map(|p| p + from)
}

fn hashes(body: &[u8]) -> Vec<String> {
    use base64::Engine;
    let mut out: Vec<String> = hex_re()
        .captures_iter(body)
        .map(|c| String::from_utf8_lossy(&c[1]).to_lowercase())
        .collect();
    for c in data_re().captures_iter(body) {
        let compact: Vec<u8> = c[1]
            .iter()
            .copied()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        if let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(compact) {
            if raw.len() == 32 {
                out.push(hex::encode(raw));
            }
        }
    }
    out
}

pub fn record_hashes(blob: &[u8]) -> (Vec<String>, Vec<String>) {
    if blob.is_empty() {
        return (vec![], vec![]);
    }
    (
        hashes(array(blob, b"ValidatedEmailHashes")),
        hashes(array(blob, b"ValidatedPhoneHashes")),
    )
}

pub fn alt_dsid(blob: &[u8]) -> Option<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| {
        Regex::new(r"<key>altDsID</key>\s*<string>\s*([^<]+?)\s*</string>").unwrap()
    });
    re.captures(blob)
        .map(|c| String::from_utf8_lossy(&c[1]).into_owned())
}
