# Pinned vendor signing keys

Victorious Flash trusts only the keys in this folder, each filed under its full fingerprint, and only for the catalog entries that list that fingerprint in `signing_keys`. The test `keyring_files_match_their_names` fails if a file holds a different key, and the CI job `vendor-signatures.yml` checks each pinned key against the vendor's real, current signature.

The files are minimal exports (the key, its own user ids and self-signatures, no third-party signatures), fetched from keyserver.ubuntu.com and kept only when the fingerprint matched the vendor's own source below. Checked 2026-12-27.

| Fingerprint | Key | Used for | Fingerprint confirmed by |
|---|---|---|---|
| `8439 38DF 228D 22F7 B374  2BC0 D94A A3F0 EFE2 1092` | Ubuntu CD Image Automatic Signing Key (2012) | `ubuntu` (SHA256SUMS.gpg) | ubuntu.com "How to verify your Ubuntu download"; the real 24.04 SHA256SUMS.gpg verifies with it (test fixture) |
| `DF9B 9C49 EAA9 2984 3258  9D76 DA87 E80D 6294 BE9B` | Debian CD signing key | `debian` (SHA256SUMS.sign) | debian.org/CD/verify |
| `1046 0DAD 7616 5AD8 1FBC  0CE9 9880 21A9 64E6 EA7D` | Debian CD signing key (older) | `debian` (SHA256SUMS.sign) | debian.org/CD/verify |
| `27DE B156 44C6 B3CF 3BD7  D291 300F 846B A25B AE09` | Linux Mint ISO Signing Key | `mint` (sha256sum.txt.gpg) | Linux Mint installation guide, "Verify your ISO image" |
| `F4AA DD86 C468 7D69 AE04  543E 796C 114A D12B 2292` | Raspberry Pi Downloads Signing Key | `raspios-*` (`.img.xz.sig`, over the image) | Raspberry Pi does not print this fingerprint on a page we could find. It is pinned because the CI job verifies Raspberry Pi's real image signatures from downloads.raspberrypi.com with it. [Likely] |

To add or rotate a key: export it minimal (`gpg --armor --export --export-options export-minimal <FPR> > <FPR>.asc`), confirm the fingerprint from the vendor's own page, list it in `BUNDLED_KEYS` in `crates/flash-core/src/signature.rs`, add it to the entry's `signing_keys`, and let `vendor-signatures.yml` pass before merging.

---
Victorious Framework
