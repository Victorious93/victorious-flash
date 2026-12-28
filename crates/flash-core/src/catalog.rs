use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Distro {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub iso_url: String,
    /// URL of the published checksum file (e.g. SHA256SUMS).
    pub checksum_url: String,
    /// File name to look up inside the checksum file.
    pub iso_filename: String,
    /// Optional detached OpenPGP signature published by the vendor.
    pub signature_url: Option<String>,
    /// Fingerprints of the vendor keys allowed to make that signature (shipped in `catalog/keys/`).
    /// Empty = the signature is not checked yet, and the app says so.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signing_keys: Vec<String>,
    /// What the signature covers: the checksum file (most distros) or the image file itself.
    #[serde(default)]
    pub signature_target: SignatureTarget,
    pub homepage: String,
    /// Pinned SHA-256 when the vendor has no checksum file (e.g. Pop!_OS API).
    #[serde(default)]
    pub sha256: Option<String>,
    /// What kind of image this entry is. Defaults to a desktop Linux ISO.
    #[serde(default)]
    pub kind: ImageKind,
    /// Container format of the downloaded file: `iso`, raw `img`, or `img-xz` (decompressed while writing).
    #[serde(default)]
    pub image_format: ImageFormat,
    /// Android "phone as bootable USB" modes this image is known to suit
    /// (`gadget-disk`, `gadget-cdrom`). Empty = not offered in gadget mode.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gadget: Vec<String>,
    /// Optional free-form notes (e.g. "unlock bootloader first").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ImageKind { #[default] LinuxIso, RootforgeOs, RaspberryPiOs }

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ImageFormat { #[default] Iso, Img, ImgXz }

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SignatureTarget { #[default] ChecksumFile, Image }

/// How far an entry can be checked before it is written.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SignaturePolicy {
    /// A signature and pinned keys exist: a missing or bad signature blocks the write.
    Required,
    /// The vendor signs it, but no key is pinned here yet: only the SHA-256 is checked.
    NotPinned,
    /// The vendor publishes no signature: only the SHA-256 is checked.
    Unavailable,
}

/// The three ways to use an image.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Mode { Direct, Usb, Sd }

impl Distro {
    pub fn signature_policy(&self) -> SignaturePolicy {
        match (&self.signature_url, self.signing_keys.is_empty()) {
            (Some(_), false) => SignaturePolicy::Required,
            (Some(_), true) => SignaturePolicy::NotPinned,
            (None, _) => SignaturePolicy::Unavailable,
        }
    }

    /// Every catalog image can be raw-written to USB or SD. Direct install (boot the ISO from
    /// this computer's disk via GRUB loopback) is only offered where we know the loopback recipe.
    pub fn modes(&self) -> Vec<Mode> {
        let mut m = Vec::new();
        if self.image_format == ImageFormat::Iso && crate::direct::loopback_recipe(&self.id).is_some() { m.push(Mode::Direct) }
        m.push(Mode::Usb); m.push(Mode::Sd);
        m
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("catalog JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("catalog entry {0}: {1}")]
    Invalid(String, String),
}

/// Parse and validate a catalog document (embedded or downloaded via catalog.update).
pub fn parse_catalog(json: &str) -> Result<Vec<Distro>, CatalogError> {
    let c: Vec<Distro> = serde_json::from_str(json)?;
    let mut seen = std::collections::HashSet::new();
    for d in &c {
        let bad = |m: &str| CatalogError::Invalid(d.id.clone(), m.into());
        if d.id.is_empty() || !d.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') { return Err(bad("bad id")) }
        if !seen.insert(d.id.clone()) { return Err(bad("duplicate id")) }
        if !d.iso_url.starts_with("https://") || !d.checksum_url.starts_with("https://") { return Err(bad("URLs must be https")) }
        if d.iso_filename.contains('/') || d.iso_filename.is_empty() { return Err(bad("bad iso_filename")) }
        if d.gadget.iter().any(|g| g != "gadget-disk" && g != "gadget-cdrom") { return Err(bad("unknown gadget tag")) }
        if let Some(h) = &d.sha256 { if !(h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())) { return Err(bad("bad sha256")) } }
        if let Some(u) = &d.signature_url { if !u.starts_with("https://") { return Err(bad("signature URL must be https")) } }
        if !d.signing_keys.is_empty() && d.signature_url.is_none() { return Err(bad("signing_keys without a signature_url")) }
        for k in &d.signing_keys {
            if !crate::signature::is_fingerprint(k) { return Err(bad("signing key must be a full fingerprint")) }
            if crate::signature::bundled_key(k).is_none() { return Err(bad("signing key is not shipped in catalog/keys")) }
        }
    }
    Ok(c)
}

pub const CATALOG_JSON: &str = include_str!("../../../catalog/distros.json");

pub fn load_catalog() -> Result<Vec<Distro>, serde_json::Error> {
    serde_json::from_str(CATALOG_JSON)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_parses_and_has_core_distros() {
        let c = load_catalog().unwrap();
        for id in ["ubuntu", "fedora", "mint", "debian", "popos", "opensuse", "arch"] {
            assert!(c.iter().any(|d| d.id == id), "missing {id}");
        }
        for d in &c {
            assert!(d.iso_url.starts_with("https://"), "{}", d.id);
            assert!(d.checksum_url.starts_with("https://"), "{}", d.id);
            if let Some(h) = &d.sha256 { assert!(h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()), "{}", d.id); }
            assert!(d.modes().contains(&Mode::Usb) && d.modes().contains(&Mode::Sd));
        }
        assert!(parse_catalog(CATALOG_JSON).is_ok());
    }

    #[test]
    fn raspberry_pi_os_entries_are_pinned_img_xz() {
        let c = load_catalog().unwrap();
        for id in ["raspios-lite-arm64", "raspios-arm64", "raspios-lite-armhf"] {
            let d = c.iter().find(|d| d.id == id).unwrap_or_else(|| panic!("missing {id}"));
            assert_eq!(d.kind, ImageKind::RaspberryPiOs);
            assert_eq!(d.image_format, ImageFormat::ImgXz);
            assert!(d.iso_url.starts_with("https://downloads.raspberrypi.com/") && d.iso_url.ends_with(&d.iso_filename));
            assert_eq!(d.checksum_url, format!("{}.sha256", d.iso_url));
            assert!(d.sha256.is_some(), "{id} must pin a hash");
            assert!(!d.iso_url.contains("_latest"), "{id} must pin a dated release");
            assert_eq!(d.modes(), vec![Mode::Usb, Mode::Sd]);
        }
    }

    #[test]
    fn pinned_signatures_cover_the_right_files() {
        let c = load_catalog().unwrap();
        let get = |id: &str| c.iter().find(|d| d.id == id).unwrap().clone();
        for id in ["ubuntu", "debian", "mint"] {
            let d = get(id);
            assert_eq!(d.signature_policy(), SignaturePolicy::Required, "{id}");
            assert_eq!(d.signature_target, SignatureTarget::ChecksumFile, "{id}");
        }
        for id in ["raspios-lite-arm64", "raspios-arm64", "raspios-lite-armhf"] {
            let d = get(id);
            assert_eq!(d.signature_policy(), SignaturePolicy::Required, "{id}");
            assert_eq!(d.signature_target, SignatureTarget::Image, "{id}");
            assert_eq!(d.signature_url.as_deref(), Some(format!("{}.sig", d.iso_url).as_str()));
        }
        assert_eq!(get("fedora").signature_policy(), SignaturePolicy::Unavailable);
        assert_eq!(get("arch").signature_policy(), SignaturePolicy::NotPinned);
        // Every pinned key loads and has the fingerprint it is filed under.
        for d in &c { if !d.signing_keys.is_empty() { crate::signature::Keyring::pinned(&d.signing_keys).unwrap(); } }
    }

    #[test]
    fn rejects_bad_signing_keys() {
        let short = format!(r#"[{{"id":"x",{}, "signing_keys":["D94AA3F0EFE21092"]}}]"#, BASE.replace(r#""signature_url":null"#, r#""signature_url":"https://e.test/S.gpg""#));
        assert!(parse_catalog(&short).is_err());
        let unknown = format!(r#"[{{"id":"x",{}, "signing_keys":["0000000000000000000000000000000000000000"]}}]"#, BASE.replace(r#""signature_url":null"#, r#""signature_url":"https://e.test/S.gpg""#));
        assert!(parse_catalog(&unknown).is_err());
        let no_url = format!(r#"[{{"id":"x",{BASE}, "signing_keys":["843938DF228D22F7B3742BC0D94AA3F0EFE21092"]}}]"#);
        assert!(parse_catalog(&no_url).is_err());
        let http = format!(r#"[{{"id":"x",{}}}]"#, BASE.replace(r#""signature_url":null"#, r#""signature_url":"http://e.test/S.gpg""#));
        assert!(parse_catalog(&http).is_err());
    }

    const BASE: &str = r#""name":"X","version":"1","description":"d","iso_url":"https://e.test/a.img","checksum_url":"https://e.test/SUMS","iso_filename":"a.img","signature_url":null,"homepage":"https://e.test""#;

    #[test]
    fn parses_rootforge_entries_and_modes() {
        let j = format!(r#"[{{"id":"rootforge-os",{BASE},"kind":"rootforge-os","image_format":"img"}}]"#);
        let c = parse_catalog(&j).unwrap();
        assert_eq!(c[0].kind, ImageKind::RootforgeOs);
        assert_eq!(c[0].modes(), vec![Mode::Usb, Mode::Sd]);
        let ubuntu = load_catalog().unwrap().into_iter().find(|d| d.id == "ubuntu").unwrap();
        assert_eq!(ubuntu.modes(), vec![Mode::Direct, Mode::Usb, Mode::Sd]);
        // Removed fields/values are rejected rather than silently ignored.
        assert!(parse_catalog(&format!(r#"[{{"id":"a",{BASE},"kind":"android-image"}}]"#)).is_err());
    }

    #[test]
    fn rejects_unsafe_entries() {
        let http = format!(r#"[{{"id":"x",{}}}]"#, BASE.replace("https://e.test/a.img", "http://e.test/a.img"));
        assert!(parse_catalog(&http).is_err());
        let dup = format!(r#"[{{"id":"x",{BASE}}},{{"id":"x",{BASE}}}]"#);
        assert!(parse_catalog(&dup).is_err());
        let badid = format!(r#"[{{"id":"../x",{BASE}}}]"#);
        assert!(parse_catalog(&badid).is_err());
    }
}
