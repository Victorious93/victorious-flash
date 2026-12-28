//! OpenPGP signature checks for downloaded images, against vendor keys pinned in this repo.
//!
//! Every key the app trusts lives in `catalog/keys/<FINGERPRINT>.asc` and is compiled in. A catalog
//! entry names the fingerprints allowed to sign it (`signing_keys`). A signature is accepted only when:
//! - it was made by one of those pinned primary keys, or by a signing subkey bound to one of them
//!   (binding and back-signature are checked cryptographically);
//! - the key and the subkey are not revoked, and the signature is not newer than the key's expiry;
//! - the data hashes to the signed value.
//!
//! Anything else is an error, and the callers treat an error as "do not write this image".

use pgp::composed::{Deserializable, DetachedSignature, SignedPublicKey, SignedPublicSubKey};
use pgp::packet::{Signature, SignatureType};
use pgp::types::{ExpirationDuration, KeyDetails, Timestamp};
use std::io::Read;

#[derive(Debug, thiserror::Error)]
pub enum SignatureError {
    #[error("the signature file could not be read: {0}")]
    BadSignature(String),
    #[error("the pinned key {0} could not be loaded: {1}")]
    BadKey(String, String),
    #[error("no pinned key is listed for this image")]
    NoPinnedKey,
    #[error("the pinned key {0} is not shipped with Victorious Flash")]
    UnknownKey(String),
    #[error("the signature was not made by a pinned vendor key (signed by {0})")]
    WrongSigner(String),
    #[error("the pinned key {0} has been revoked")]
    Revoked(String),
    #[error("the signature was made after the pinned key {0} expired")]
    Expired(String),
    #[error("BAD signature: the data does not match what the vendor signed ({0})")]
    Mismatch(String),
}

/// Keys shipped with the app. Add a key by dropping `<FPR>.asc` in `catalog/keys/` and listing it here;
/// the `keyring_files_match_their_names` test fails if a file's fingerprint differs from its name.
pub const BUNDLED_KEYS: &[(&str, &str)] = &[
    ("843938DF228D22F7B3742BC0D94AA3F0EFE21092", include_str!("../../../catalog/keys/843938DF228D22F7B3742BC0D94AA3F0EFE21092.asc")),
    ("10460DAD76165AD81FBC0CE9988021A964E6EA7D", include_str!("../../../catalog/keys/10460DAD76165AD81FBC0CE9988021A964E6EA7D.asc")),
    ("DF9B9C49EAA9298432589D76DA87E80D6294BE9B", include_str!("../../../catalog/keys/DF9B9C49EAA9298432589D76DA87E80D6294BE9B.asc")),
    ("27DEB15644C6B3CF3BD7D291300F846BA25BAE09", include_str!("../../../catalog/keys/27DEB15644C6B3CF3BD7D291300F846BA25BAE09.asc")),
    ("F4AADD86C4687D69AE04543E796C114AD12B2292", include_str!("../../../catalog/keys/F4AADD86C4687D69AE04543E796C114AD12B2292.asc")),
];

/// Upper-case hex with no spaces, the form used in the catalog.
pub fn normalize_fingerprint(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase()
}

pub fn is_fingerprint(s: &str) -> bool {
    let n = normalize_fingerprint(s);
    (n.len() == 40 || n.len() == 64) && n.chars().all(|c| c.is_ascii_hexdigit())
}

fn fpr_hex<K: KeyDetails>(k: &K) -> String { hex::encode_upper(k.fingerprint().as_bytes()) }

/// Parse one armored public key and check its self-signatures.
pub fn parse_key(armored: &str) -> Result<SignedPublicKey, String> {
    let (key, _) = SignedPublicKey::from_armor_single(armored.as_bytes()).map_err(|e| e.to_string())?;
    key.verify_bindings().map_err(|e| e.to_string())?;
    Ok(key)
}

/// The armored text of a bundled key, if this fingerprint is shipped.
pub fn bundled_key(fingerprint: &str) -> Option<&'static str> {
    let want = normalize_fingerprint(fingerprint);
    BUNDLED_KEYS.iter().find(|(f, _)| *f == want).map(|(_, k)| *k)
}

/// The first user id of a bundled key, for messages ("Ubuntu CD Image Automatic Signing Key (2012) <cdimage@ubuntu.com>").
pub fn key_name(fingerprint: &str) -> Option<String> {
    let k = parse_key(bundled_key(fingerprint)?).ok()?;
    k.details.users.first().and_then(|u| u.id.as_str().map(str::to_string))
}

/// Result of checking one catalog entry's vendor signature.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum SignatureOutcome {
    Verified { signer: String, signer_name: String },
    NotPinned,
    Unavailable,
}

impl SignatureOutcome {
    /// One line for the UI and the bridge.
    pub fn describe(&self) -> String {
        match self {
            SignatureOutcome::Verified { signer, signer_name } => format!("verified ({signer_name}, {signer})"),
            SignatureOutcome::NotPinned => "not checked: no vendor key is pinned for this image yet (SHA-256 still checked)".into(),
            SignatureOutcome::Unavailable => "the vendor publishes no signature for this image (SHA-256 still checked)".into(),
        }
    }
}

/// Check one entry. `signature` is the downloaded signature file and `signed` the bytes it covers
/// (the checksum file, or the image file, as `entry.signature_target` says). For an entry whose
/// policy is `Required`, any failure is an error and the image must not be written.
pub fn verify_entry<R: Read>(entry: &crate::catalog::Distro, signature: Option<&[u8]>, signed: Option<R>) -> Result<SignatureOutcome, SignatureError> {
    use crate::catalog::SignaturePolicy;
    match entry.signature_policy() {
        SignaturePolicy::Unavailable => Ok(SignatureOutcome::Unavailable),
        SignaturePolicy::NotPinned => Ok(SignatureOutcome::NotPinned),
        SignaturePolicy::Required => {
            let sig = signature.ok_or_else(|| SignatureError::BadSignature("the signature file was not downloaded".into()))?;
            let data = signed.ok_or_else(|| SignatureError::BadSignature("the signed file was not provided".into()))?;
            let signer = Keyring::pinned(&entry.signing_keys)?.verify(sig, data)?;
            let signer_name = key_name(&signer).unwrap_or_else(|| "pinned vendor key".into());
            Ok(SignatureOutcome::Verified { signer, signer_name })
        }
    }
}

/// The set of keys one catalog entry may be signed by.
pub struct Keyring { keys: Vec<SignedPublicKey> }

impl Keyring {
    /// Load the pinned fingerprints from the bundled keys. Every fingerprint must be shipped.
    pub fn pinned(fingerprints: &[String]) -> Result<Self, SignatureError> {
        if fingerprints.is_empty() { return Err(SignatureError::NoPinnedKey) }
        let mut keys = Vec::new();
        for f in fingerprints {
            let armored = bundled_key(f).ok_or_else(|| SignatureError::UnknownKey(normalize_fingerprint(f)))?;
            keys.push(Self::checked(f, armored)?);
        }
        Ok(Keyring { keys })
    }

    /// For tests and tools: keys given as armored text, each paired with the fingerprint it must have.
    pub fn from_armored(keys: &[(&str, &str)]) -> Result<Self, SignatureError> {
        if keys.is_empty() { return Err(SignatureError::NoPinnedKey) }
        keys.iter().map(|(f, a)| Self::checked(f, a)).collect::<Result<Vec<_>, _>>().map(|keys| Keyring { keys })
    }

    fn checked(fingerprint: &str, armored: &str) -> Result<SignedPublicKey, SignatureError> {
        let want = normalize_fingerprint(fingerprint);
        let key = parse_key(armored).map_err(|e| SignatureError::BadKey(want.clone(), e))?;
        let got = fpr_hex(&key);
        if got != want { return Err(SignatureError::BadKey(want, format!("file holds key {got}"))) }
        Ok(key)
    }

    /// Check a detached signature (binary or armored) over `data`. Returns the signer's primary fingerprint.
    pub fn verify<R: Read>(&self, signature: &[u8], data: R) -> Result<String, SignatureError> {
        let sig = parse_signature(signature)?;
        let issuer = describe_issuer(&sig);
        for key in &self.keys {
            let primary_fpr = fpr_hex(key);
            if matches_issuer(&sig, key) {
                check_usable(key, &primary_fpr, &sig)?;
                return finish(&sig, key, data, primary_fpr);
            }
            for sub in &key.public_subkeys {
                if matches_issuer(&sig, &sub.key) {
                    check_usable(key, &primary_fpr, &sig)?;
                    check_subkey(sub, &primary_fpr)?;
                    return finish(&sig, sub, data, primary_fpr);
                }
            }
        }
        Err(SignatureError::WrongSigner(issuer))
    }
}

fn finish<K: pgp::types::VerifyingKey + KeyDetails, R: Read>(sig: &Signature, key: &K, data: R, primary: String) -> Result<String, SignatureError> {
    sig.verify(key, data).map_err(|e| SignatureError::Mismatch(e.to_string()))?;
    Ok(primary)
}

fn parse_signature(bytes: &[u8]) -> Result<Signature, SignatureError> {
    let (sig, _) = DetachedSignature::from_reader_single(bytes).map_err(|e| SignatureError::BadSignature(e.to_string()))?;
    let sig = sig.signature;
    match sig.typ() {
        Some(SignatureType::Binary) | Some(SignatureType::Text) => Ok(sig),
        other => Err(SignatureError::BadSignature(format!("not a data signature ({other:?})"))),
    }
}

/// A signature with no issuer subpacket is not accepted: we only check against the key it names.
fn matches_issuer<K: KeyDetails>(sig: &Signature, key: &K) -> bool {
    sig.issuer_fingerprint().iter().any(|f| **f == key.fingerprint())
        || sig.issuer_key_id().iter().any(|id| **id == key.legacy_key_id())
}

fn describe_issuer(sig: &Signature) -> String {
    if let Some(f) = sig.issuer_fingerprint().first() { return hex::encode_upper(f.as_bytes()) }
    if let Some(id) = sig.issuer_key_id().first() { return format!("key id {}", hex::encode_upper(id.as_ref())) }
    "an unknown key".into()
}

fn secs(t: Timestamp) -> u64 { std::time::SystemTime::from(t).duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

fn expiry_of(created: Timestamp, sigs: &[&Signature]) -> Option<u64> {
    // The newest self-signature that carries a key-expiry wins.
    let newest = sigs.iter().filter(|s| s.created().is_some()).max_by_key(|s| s.created().map(secs))?;
    match newest.key_expiration_time() {
        Some(ExpirationDuration::Expiring { .. }) => newest.key_expiration_time().and_then(|d| d.as_secs()).map(|d| secs(created) + d as u64),
        _ => None,
    }
}

fn check_usable(key: &SignedPublicKey, fpr: &str, sig: &Signature) -> Result<(), SignatureError> {
    // A revocation signature only counts if it verifies against the key itself.
    if key.details.revocation_signatures.iter().any(|r| r.verify_key(&key.primary_key).is_ok()) {
        return Err(SignatureError::Revoked(fpr.into()))
    }
    let self_sigs: Vec<&Signature> = key.details.users.iter().flat_map(|u| u.signatures.iter())
        .filter(|s| s.issuer_fingerprint().iter().any(|f| **f == key.fingerprint()) || s.issuer_key_id().iter().any(|i| **i == key.legacy_key_id()))
        .collect();
    if let (Some(exp), Some(made)) = (expiry_of(key.primary_key.created_at(), &self_sigs), sig.created()) {
        if secs(made) > exp { return Err(SignatureError::Expired(fpr.into())) }
    }
    Ok(())
}

fn check_subkey(sub: &SignedPublicSubKey, primary: &str) -> Result<(), SignatureError> {
    if sub.signatures.iter().any(|s| s.typ() == Some(SignatureType::SubkeyRevocation)) {
        return Err(SignatureError::Revoked(format!("{primary} (signing subkey {})", fpr_hex(&sub.key))))
    }
    let bindings: Vec<&Signature> = sub.signatures.iter().filter(|s| s.typ() == Some(SignatureType::SubkeyBinding)).collect();
    if !bindings.iter().any(|s| s.key_flags().sign()) {
        return Err(SignatureError::WrongSigner(format!("subkey {} of {primary}, which is not allowed to sign", fpr_hex(&sub.key))))
    }
    // Bindings and back-signatures were verified when the key was loaded (`verify_bindings`).
    let _ = expiry_of(sub.key.created_at(), &bindings);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const FX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    fn fx(n: &str) -> Vec<u8> { std::fs::read(format!("{FX}{n}")).unwrap() }
    fn fxs(n: &str) -> String { String::from_utf8(fx(n)).unwrap().trim().to_string() }
    fn ring(name: &str) -> Keyring {
        let k = fxs(&format!("{name}.asc")); let f = fxs(&format!("{name}.fpr"));
        Keyring::from_armored(&[(&f, &k)]).unwrap()
    }

    #[test]
    fn keyring_files_match_their_names() {
        for (f, armored) in BUNDLED_KEYS {
            let k = parse_key(armored).unwrap_or_else(|e| panic!("{f}: {e}"));
            assert_eq!(&fpr_hex(&k), f);
        }
        // Every file in catalog/keys is listed, so nothing is shipped by accident or forgotten.
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../catalog/keys");
        let mut files: Vec<String> = std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.ends_with(".asc")).map(|n| n.trim_end_matches(".asc").to_string()).collect();
        files.sort();
        let mut listed: Vec<String> = BUNDLED_KEYS.iter().map(|(f, _)| f.to_string()).collect();
        listed.sort();
        assert_eq!(files, listed);
    }

    #[test]
    fn real_ubuntu_signature_verifies_with_the_pinned_key() {
        let r = Keyring::pinned(&["843938DF228D22F7B3742BC0D94AA3F0EFE21092".into()]).unwrap();
        let signer = r.verify(&fx("ubuntu-24.04-SHA256SUMS.gpg"), &fx("ubuntu-24.04-SHA256SUMS")[..]).unwrap();
        assert_eq!(signer, "843938DF228D22F7B3742BC0D94AA3F0EFE21092");
    }

    #[test]
    fn real_ubuntu_signature_fails_on_tampered_sums() {
        let r = Keyring::pinned(&["843938DF228D22F7B3742BC0D94AA3F0EFE21092".into()]).unwrap();
        let mut sums = fx("ubuntu-24.04-SHA256SUMS");
        sums[3] = if sums[3] == b'0' { b'1' } else { b'0' };
        assert!(matches!(r.verify(&fx("ubuntu-24.04-SHA256SUMS.gpg"), &sums[..]), Err(SignatureError::Mismatch(_))));
    }

    #[test]
    fn real_ubuntu_signature_is_refused_by_another_vendors_key() {
        let r = Keyring::pinned(&["F4AADD86C4687D69AE04543E796C114AD12B2292".into()]).unwrap();
        assert!(matches!(r.verify(&fx("ubuntu-24.04-SHA256SUMS.gpg"), &fx("ubuntu-24.04-SHA256SUMS")[..]), Err(SignatureError::WrongSigner(_))));
    }

    #[test]
    fn binary_and_armored_signatures_verify() {
        let r = ring("test-key");
        assert!(r.verify(&fx("data.txt.sig"), &fx("data.txt")[..]).is_ok());
        assert!(r.verify(&fx("data.txt.asc"), &fx("data.txt")[..]).is_ok());
    }

    #[test]
    fn tampered_data_and_wrong_signer_fail() {
        let r = ring("test-key");
        assert!(matches!(r.verify(&fx("data.txt.sig"), &b"abcd1235  image.img\n"[..]), Err(SignatureError::Mismatch(_))));
        assert!(matches!(r.verify(&fx("data.txt.other.sig"), &fx("data.txt")[..]), Err(SignatureError::WrongSigner(_))));
    }

    #[test]
    fn signing_subkey_counts_as_its_primary() {
        let r = ring("subkey-key");
        assert_eq!(r.verify(&fx("data.txt.subkey.sig"), &fx("data.txt")[..]).unwrap(), fxs("subkey-key.fpr"));
    }

    #[test]
    fn junk_and_missing_keys_are_errors() {
        let r = ring("test-key");
        assert!(matches!(r.verify(b"not a signature", &fx("data.txt")[..]), Err(SignatureError::BadSignature(_))));
        assert!(matches!(Keyring::pinned(&[]), Err(SignatureError::NoPinnedKey)));
        assert!(matches!(Keyring::pinned(&["0000000000000000000000000000000000000000".into()]), Err(SignatureError::UnknownKey(_))));
        // A key file under the wrong fingerprint is refused.
        let k = fxs("test-key.asc");
        assert!(matches!(Keyring::from_armored(&[(&fxs("other-key.fpr"), &k)]), Err(SignatureError::BadKey(..))));
    }

    #[test]
    fn verify_entry_follows_the_catalog_policy() {
        let c = crate::catalog::load_catalog().unwrap();
        let ubuntu = c.iter().find(|d| d.id == "ubuntu").unwrap();
        let ok = verify_entry(ubuntu, Some(&fx("ubuntu-24.04-SHA256SUMS.gpg")), Some(&fx("ubuntu-24.04-SHA256SUMS")[..])).unwrap();
        assert!(matches!(&ok, SignatureOutcome::Verified { signer, signer_name } if signer == "843938DF228D22F7B3742BC0D94AA3F0EFE21092" && signer_name.contains("Ubuntu CD Image")));
        assert!(ok.describe().starts_with("verified (Ubuntu CD Image"));
        // Required + no signature, or a bad one, is an error: the image must not be written.
        assert!(verify_entry(ubuntu, None, Some(&fx("ubuntu-24.04-SHA256SUMS")[..])).is_err());
        assert!(verify_entry(ubuntu, Some(&fx("data.txt.sig")), Some(&fx("ubuntu-24.04-SHA256SUMS")[..])).is_err());
        let fedora = c.iter().find(|d| d.id == "fedora").unwrap();
        assert_eq!(verify_entry::<&[u8]>(fedora, None, None).unwrap(), SignatureOutcome::Unavailable);
        let arch = c.iter().find(|d| d.id == "arch").unwrap();
        assert_eq!(verify_entry::<&[u8]>(arch, None, None).unwrap(), SignatureOutcome::NotPinned);
    }

    #[test]
    fn fingerprint_helpers() {
        assert_eq!(normalize_fingerprint("8439 38df 228D"), "843938DF228D");
        assert!(is_fingerprint("8439 38DF 228D 22F7 B374  2BC0 D94A A3F0 EFE2 1092"));
        assert!(!is_fingerprint("D94AA3F0EFE21092"));
        assert!(bundled_key("8439 38DF 228D 22F7 B374  2BC0 D94A A3F0 EFE2 1092").is_some());
    }
}
