<p align="center"><img src="assets/logo-512.png" width="200" alt="Victorious Flash logo"></p>
<h1 align="center">Victorious Flash</h1>
<p align="center"><strong>Pick a Linux. Verify it. Flash it. Install it.</strong></p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-green"></a>
  <img alt="Platform: Linux" src="https://img.shields.io/badge/platform-Linux-blue">
  <img alt="Built with Rust" src="https://img.shields.io/badge/Rust-2021-orange?logo=rust">
  <img alt="Built with TypeScript" src="https://img.shields.io/badge/TypeScript-React-3178c6?logo=typescript&logoColor=white">
  <img alt="Tauri v2" src="https://img.shields.io/badge/Tauri-v2-24c8db?logo=tauri&logoColor=white">
</p>

## Overview

Victorious Flash is a Linux desktop app that takes you from "I want to try Linux" to a bootable, verified USB stick or SD card, or to a boot entry on your own disk. Choose an image from a curated list, and the app downloads it, checks it against the vendor's checksum, and then writes it to a removable drive or sets it up for direct boot. A built-in guide then walks you through installing it.

Screenshots coming soon.

## Modes

1. **Direct install** (no stick): download and verify the ISO, then boot it from this computer's own disk with a GRUB loopback entry that the app generates. You paste it into `/etc/grub.d/40_custom` and run `update-grub`; the app never edits boot config itself. Currently Ubuntu and Linux Mint only (the casper loopback recipe).
2. **USB**: the safe flasher. It lists only removable/hotplug whole disks from `lsblk` and excludes NVMe/SATA internals, loop/zram/optical, read-only, anything over 2 TiB, and anything hosting `/`, `/boot`, `/home`, swap and so on. You must **type the device name** to confirm. The write happens in a tiny privileged helper launched with **pkexec**, which re-validates the target itself, writes, `fsync`s and **reads back to verify** the SHA-256.
3. **SD card**: the same writer and the same safeguards, filtered to SD cards. The catalog includes **Raspberry Pi OS** (Lite 64-bit, Desktop 64-bit, Lite 32-bit, pinned to the 2026-10-06 trixie release). It is shipped as `.img.xz`, and the helper decompresses it while writing (`mmcblkN` readers, or USB card readers). eMMC internal storage (any `mmcblkN` with `boot0`/`rpmb` siblings) is never offered.

Common to all modes:

- **Distro picker**: a curated catalog (`catalog/distros.json`) with official image and checksum URLs for Ubuntu, Fedora Workstation, Linux Mint Cinnamon, Debian, Pop!_OS, openSUSE Tumbleweed, Arch Linux and Raspberry Pi OS.
- **Verified downloads**: live download progress, then a check of the vendor's OpenPGP signature (Ubuntu, Debian, Linux Mint and Raspberry Pi OS, against vendor keys pinned in [`catalog/keys/`](catalog/keys/)), then a SHA-256 check against the vendor's checksum file (GNU and BSD formats) or a pinned hash. A bad or missing signature, or a wrong hash, deletes the download so it cannot be written. Images whose vendor key is not pinned yet (Arch, openSUSE) or that have no signature (Fedora, Pop!_OS) say so and rely on the SHA-256.
- **Install guide**: backups, dual-boot vs. wipe, boot-menu and BIOS keys by vendor, UEFI vs. legacy, Secure Boot and MOK, and partitioning basics.

There is also an [Android app](#android-phone-as-a-bootable-usb) and a [headless fleet bridge](#fleet-bridge-droidcommand-ai).

## Install

The Victorious Flash desktop app runs on Linux only. Windows and macOS are not planned. The catalog ships x86_64 ISOs, plus the Raspberry Pi OS images for SD cards.

There is no published release yet. Until there is one, get a build in one of two ways:

- **From CI**: open the latest successful run of the [Build Linux bundles](.github/workflows/build.yml) workflow on the repository's Actions tab and download the `victorious-flash-linux` artifact. It contains an AppImage, a `.deb`, and `SHA256SUMS`. From the extracted artifact directory, run `sha256sum --check SHA256SUMS` before installing. If the download expired, manually run **Build Linux bundles** again; a successful manual run must upload the artifact, which is kept for seven days.
- **From source**: follow [Build from source](#build-from-source).

Then install one of the bundles:

```bash
# Debian / Ubuntu: installs the app, the polkit policy and the helper
sudo apt install ./path/to/victorious-flash*.deb
```

The `.deb` depends on `pkexec` (polkit) and `util-linux`, and installs the helper at `/usr/lib/victorious-flash/victorious-flash-helper`.

The AppImage does not bundle the helper yet. To flash from an AppImage, point it at a helper you have installed:

```bash
VFLASH_HELPER=/usr/lib/victorious-flash/victorious-flash-helper ./Victorious*.AppImage
```

## Usage

1. **Choose distro**: select a Linux from the list and click **Download & verify SHA-256**. The ISO is saved to `~/Downloads/victorious-flash/` (or your system's download folder) and checked against the vendor's checksum.
2. **Flash USB or SD card**: plug in the drive and click **Refresh** if it is not listed. Select it, type its device name to confirm, and click **Erase & flash**. Everything on the drive is erased. Authenticate when the polkit prompt appears. (For Ubuntu and Linux Mint you can instead use **Direct install** to boot the ISO from this computer's own disk, as described in [Modes](#modes).)
3. **Install guide**: step through the in-app guide, then reboot from the USB stick or SD card to install.

## Build from source

The project is a Cargo workspace (`flash-core`, `flash-helper`, `flash-bridge`, and the Tauri app in `src-tauri`) with a React + TypeScript + Vite frontend. You need Rust (stable), Node.js 20 and npm.

```bash
# System dependencies (Debian / Ubuntu)
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libssl-dev

npm install
cargo test -p flash-core -p victorious-flash-bridge
cargo build -p victorious-flash-helper
VFLASH_HELPER=$PWD/target/debug/victorious-flash-helper npm run tauri dev
```

To build the AppImage and `.deb`:

```bash
cargo build --release -p victorious-flash-helper
npx tauri build --bundles appimage,deb
```

Bundles are written to `target/release/bundle/`. CI builds both on every push to `main` and on pull requests.

## Project layout

```
crates/flash-core     catalog, checksum parsing/verification, lsblk device filter (unit-tested)
crates/flash-helper   victorious-flash-helper: root helper run via pkexec (write + read-back verify)
crates/flash-bridge   victorious-flash-bridge: headless DroidCommand AI fleet bridge (JSON lines over SSH)
src-tauri             Tauri v2 app: list_distros, list_devices, download_iso, flash commands
src                   React UI: DistroPicker, Flasher, Guide screens
catalog               distro catalog (distros.json)
android               Android app: phone as a bootable USB (see android/README.md)
docs                  design notes (ANDROID_PLAN.md)
packaging             polkit policy for the helper
```

## Roadmap

- [x] SHA-256 verification of downloads and read-back verification after flashing
- [x] OpenPGP signature verification with pinned vendor keys (Ubuntu, Debian, Linux Mint, Raspberry Pi OS); a bad signature blocks the write
- [ ] Pin keys for Arch Linux and openSUSE; signature checks in the Android app
- [ ] Bundle the helper in the AppImage
- [ ] Download resume, mirror selection, catalog auto-update

## Pi server cards (WireGuard VPN, Headscale and RustDesk server)

**Private RustDesk server, including on a Pi Zero.** Tick **RustDesk server** to have the Pi run your own remote-desktop server (rustdesk-server 1.1.16). Pick **Pi Zero, Zero W or Pi 1** to write the 32-bit image; the official 32-bit server needs ARMv7, so CI builds it from the unmodified upstream source for ARMv6 and runs it on an emulated ARM1176 before bundling it. The server key is made on the Pi and both servers require it; only private network addresses can reach them (its own nftables table plus `IPAddressDeny`), so do not forward router ports to it; use the WireGuard option to reach it from outside. A Pi Zero without W has no network of its own: it needs a USB Ethernet or Wi-Fi adapter on an OTG cable. After first boot, **Get the RustDesk address and key** on the Finish step. `victorious-flash --pi-server --rustdesk --pi-zero` opens straight here. rustdesk-server is AGPL-3.0; its source is at github.com/rustdesk/rustdesk-server (tag 1.1.16). [Certain] the setup script is tested against a fake root. [Guessing] not yet run on a real Pi Zero; whether your USB adapter works with Raspberry Pi OS is not checked.

Mode **Pi server** makes a Raspberry Pi SD card that sets itself up as a **WireGuard VPN server**, a **Headscale** server (your own Tailscale control server), or both, on its first boot. [Certain] built and tested in CI as described below. [Guessing] not yet run on a real Pi.

1. Pick WireGuard, Headscale or both, a name for the Pi, a user name, optional Wi-Fi, and the devices that may use the VPN.
2. The app downloads Raspberry Pi OS Lite (64-bit), checks Raspberry Pi's signature and the pinned SHA-256, and makes the keys.
3. You pick the SD card and **type its device name**; the card is written, read back, and the setup files are added to its boot partition and read back too.
4. Put the card in the Pi (Pi 5, 4, 3 or Zero 2 W) and power it on. On first boot it installs WireGuard and/or Headscale, starts them, and writes `victorious-setup-result.txt` to the card's boot partition.
5. Back in the app, **Get the device configs from the Pi** fetches the Pi's WireGuard public key over SSH and saves one `wg-<device>.conf` per device.

Start it straight in this mode with `victorious-flash --pi-server [--device /dev/sdX]` (VictorLinux's "Set up a Pi server" button and its SD card prompt do this). `--device` only preselects an eligible card; you still type its name.

How it works: Raspberry Pi OS Trixie runs cloud-init from `user-data`, `network-config` and `meta-data` on its FAT boot partition. Victorious Flash writes those files (`flash_core::piserver`) without mounting anything (`flash_core::bootfiles`, only those names, only the first FAT partition). The embedded script `catalog/pi-server/setup.sh` (shared with the Android app) does the setup.

Keys and secrets:
- The **WireGuard server key is made on the Pi** and never leaves it. Only its public key is copied back.
- Device keys and the SSH login key are made on this PC and saved under `~/.local/share/victorious-flash/pi-servers/<name>/keys/`, created owner-only (0600 files, 0700 folders). They are never logged or committed.
- The Pi's SSH host key is made on this PC so the app can pin it (no "trust this host?" step). It and the Wi-Fi password travel on the card once: the Pi wipes them from the card after first boot, and the app deletes its copy of the card files after a successful write. Flash memory may keep old copies of wiped blocks, so treat the card as private.
- SSH is key-only (no password login).

Limits:
- WireGuard from outside your home needs one UDP port forwarded on your router and an address that reaches it (a public IP or a dynamic DNS name).
- Headscale from outside your home needs your own domain with HTTPS in front of it. At home, `http://<name>.local:8080` works for Tailscale apps on the same network. [Likely]
- Headscale is installed from the project's GitHub release package for version `HEADSCALE_VERSION` in `crates/flash-core/src/piserver.rs`, checked against the release's `checksums.txt` on this PC and again on the Pi. It is not signature-checked.
- First boot needs internet to install WireGuard from Debian's archive.
- First boot needs internet. With no Wi-Fi or network cable, plug the Pi into this PC by USB cable instead (Pi 4/5: the USB-C port; Pi Zero: the micro-USB port next to HDMI; a Pi 5 may need more power than a PC port gives) and use **Share this PC's internet with the Pi** on the Finish step. Raspberry Pi's `rpi-usb-gadget` makes the Pi a USB network device (`2e8a:0013`); this PC adds a NetworkManager "shared" connection on that interface only (`victorious-pi-usb-<interface>`, `flash_core::usblink`), the Pi's own watcher sees the 10.42.N.1 gateway and takes an address, and setup reaches Debian's archive through this PC. Finishing then works over the cable too (the pinned host key is checked with `HostKeyAlias`). If setup found no internet, the Pi waits about 10 minutes and then tries again at every boot until every part has worked (`victorious-pi-setup.service`), so unplug and plug the Pi in once after you start sharing. **Stop sharing** removes the connection. `victorious-flash --pi-server --finish` opens straight on this step. [Certain] tested with a fake `/sys` and the setup harness. [Guessing] not yet tried with a real Pi on a cable.

**From the Android app (no root, over OTG):** in *Write to USB stick*, pick Raspberry Pi OS Lite (`.img.xz`, its SHA-256 is pinned in the catalog), plug an SD card reader into the phone, turn on **Pi server setup**, fill in the same form and tap **Prepare setup files**. The phone unpacks the image while writing, reads it back, then adds the same three setup files (and the Headscale package) to the boot partition with its own FAT writer and reads them back. Every key is made on the phone (BouncyCastle) and kept in the app's no-backup storage; the WireGuard server key is still made on the Pi. After the Pi's first boot, plug the card into the phone again and use **Finish a Pi server**: the phone reads the Pi's WireGuard public key from the card and shows each device's config as a QR code. The phone's renderer must match the desktop's byte for byte: `PiServerFilesTest` checks both against `crates/flash-core/tests/golden-pi-server/` (regenerate with `VF_UPDATE_GOLDEN=1 cargo test -p flash-core golden`). The phone checks the image's SHA-256 only, not Raspberry Pi's signature (the weekly online job checks that signature against the same pinned hash). [Certain] tested in CI against FAT16/FAT32 images made by `mkfs.fat` and checked with `fsck.fat` and mtools, and against the real Pi OS Lite image. [Guessing] not yet run on a real phone or Pi.

Tests: `cargo test -p flash-core` (rendering, input checks, key formats, writing into a synthetic FAT boot partition and reading it back); CI also validates the files with `cloud-init schema`, runs `shellcheck`, and runs `setup.sh` against a fake root with stub commands (`pi-server/test_setup_sh.py`). The online job checks that the pinned Headscale package exists, matches its checksum and has the config keys the script edits.

## Android: phone as a bootable USB

For people with a phone but no USB stick, `android/` holds a Kotlin + Jetpack Compose app that turns a **rooted** phone into a read-only USB disk or CD-ROM holding one verified ISO/IMG, so a PC can boot it. Root is needed because Android has no non-root API for acting as a USB disk, and some kernels have no `mass_storage` function at all, in which case the app says so. See [android/README.md](android/README.md) for how it works and its safety rules, and [docs/ANDROID_PLAN.md](docs/ANDROID_PLAN.md) for the plan and later phases.

## Fleet bridge (DroidCommand AI)
`crates/flash-bridge` builds `victorious-flash-bridge`, a headless node that DroidCommand AI's `core-flash` module drives over SSH with a **pinned host key**. It uses the same newline-delimited JSON contract (protocol major **1**) as the RootForge bridge:

```
request : {"protocol_major":1,"request_id":"…","target_node_id":"vf-<32hex>","operation":"flash.devices.list","timeout_ms":10000,"parameters":{}}
response: {"protocol_major":1,"request_id":"…","node_id":"vf-<32hex>","ok":true,"result":{…}}   | "ok":false,"error":{"category","message"}
progress: {"protocol_major":1,"request_id":"…","node_id":"…","ok":true,"progress":{"phase":"write","done":N,"total":M}}   (never final)
```

| Operation | Parameters | Notes |
|---|---|---|
| `flash.capabilities.get` | – | version, node id, operation list |
| `flash.catalog.list` | – | embedded catalog, or the last verified update |
| `flash.catalog.update` | `url` (https), `sha256` | pinned hash required; validated before it is stored |
| `flash.devices.list` | – | same lsblk safety filter as the GUI |
| `flash.verify` | `image`, `sha256` | hashes an image file on the node |
| `flash.readback.verify` | `device`, `sha256`, `length` | via `pkexec victorious-flash-helper verify`; streams progress |
| `flash.image.write` | `image`, `device`, `sha256`, **`confirm`**, optional `catalog_id` | `confirm` must equal the device name (e.g. `sdb`) or path. The image hash is checked first, and the write goes **only** through the pkexec helper, which re-validates and reads back. Streams progress |

Error categories: `malformed_request`, `protocol_mismatch`, `node_mismatch`, `unsupported_operation`, `invalid_parameters`, `safety_refused`, `verify_failed`, `internal`.

Node setup: `victorious-flash-bridge node-id` prints the node id, creating it under `$XDG_STATE_HOME/victorious-flash-bridge/` on first run. Then add the controller's key to `~/.ssh/authorized_keys` with a forced command:
`command="/usr/bin/victorious-flash-bridge serve",no-pty,no-port-forwarding,no-agent-forwarding,no-X11-forwarding ssh-ed25519 AAAA…`
SSH sessions have no polkit agent, so remote writes need a polkit rule that authorises `com.victorious.flash` for that user. That rule is deliberately not shipped by default.

### Catalog: RootForge OS images
Entries accept an optional `kind` (`linux-iso` by default, `rootforge-os`, or `raspberry-pi-os`), an optional `image_format` (`iso` by default, a raw `img`, or `img-xz`) and optional `notes`.

**`.img.xz` writes** (`flash_core::image::write_verified`, used by the pkexec helper on a single open file):
1. The SHA-256 of the *compressed* file, which is what vendors publish, is checked before any byte is written.
2. The size check uses the decompressed size from the xz index, not the download size. An image that expands past the card is refused.
3. The image is stream-decompressed (`xz2`, statically linked liblzma) while it is written, and the *decompressed* stream is hashed as it goes.
4. The device read-back must match that decompressed hash.

The bridge applies the same rules for `flash.image.write`. Its result reports `image_sha256` (compressed) and `written_sha256` (decompressed). Use those two for `flash.readback.verify` later. Any entry can be written in USB or SD mode. Direct install is offered only for ISOs with a known loopback recipe. No RootForge OS entry ships yet, because `Victorious93/rootforge-os` has no published release with an image and checksum. Its `release.yml` is meant to produce one: it attaches the ISO with SHA-256 sums to a draft release, which a maintainer then publishes.

## Victorious fleet

Victorious Flash is part of the [Victorious Framework](https://victorious-framework.pages.dev), a family of Android and PC tools by Victorious. **It works standalone; fleet integrations are optional.** Related: [droidcommand-AI](https://github.com/Victorious93/droidcommand-AI) (fleet controller), [VictorLinux](https://github.com/Victorious93/VictorLinux), [VictorRecovery](https://github.com/Victorious93/VictorRecovery). The roster is in [victorious-fleet](https://github.com/Victorious93/victorious-fleet) and live status is in [fleet-manifest](https://github.com/Victorious93/fleet-manifest).

## Contributing

Issues and pull requests are welcome. Keep changes focused, match the existing code style, never commit secrets or release keys, and keep fleet integrations optional. Open a PR against the default branch and wait for CI to pass.


## License

MIT, see [LICENSE](LICENSE). Copyright (c) 2026 Victorious.

## Security checks

`.github/workflows/security-scan.yml` scans for committed secrets (gitleaks, full git history) and known-vulnerable dependencies (osv-scanner, plus direct Gradle dependencies) on every pull request, on pushes to `main` and weekly. It is report-only: findings show as warnings and in the run summary, with secret values redacted, and never block a merge.
