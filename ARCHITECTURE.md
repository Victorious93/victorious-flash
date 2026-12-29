# Architecture — Victorious Flash

Victorious Framework · written 2026-12-12 from the code at 9a2c34d. Labels: [Certain] read in the code, [Likely] strong inference, [Guessing] assumption.

## 1. Desktop (Linux)

```
React UI (src/) ──Tauri commands──▶ src-tauri (Rust)
                                     ├─ flash-core: catalog, download + SHA-256 (GNU/BSD sums or pinned), lsblk filtering, GRUB loopback entry
                                     └─ pkexec victorious-flash-helper write <image> <device> <sha256>
                                            re-validates the device against lsblk, writes, fsync, reads back and compares the hash
flash-bridge (stdin/stdout JSON) ── headless node for droidcommand-AI, same safety rules
```

[Certain] The `.deb` installs the helper and its polkit policy; the AppImage does not bundle the helper yet (`VFLASH_HELPER` points at an installed one).

Pi server cards: `flash_core::piserver` renders cloud-init `user-data`/`network-config`/`meta-data` (and embeds `catalog/pi-server/setup.sh`); the helper's `write ... --boot-files <dir>` adds them to the card's first FAT partition through `flash_core::bootfiles` after the read-back, then reads them back. [Certain] in code and CI; [Guessing] on a real Pi until tested. A Pi on a USB cable: `flash_core::usblink` finds its gadget interface in `/sys` (USB `2e8a:0013`); the app shares this PC's internet there with one NetworkManager "shared" connection and finishes over SSH to the Pi's leased address with the pinned host key.

## 2. Android (`android/`)

| Package | Mode | Needs |
|---|---|---|
| `gadget/` | Phone shows a verified ISO to a PC as a USB disk or CD-ROM (configfs or legacy `android_usb`), with a probe, path safety and restore on stop | root |
| `otg/` | Writes an image (`.iso`, `.img` or `.img.xz`, unpacked while writing) to a USB stick or SD card reader over OTG: USB bulk-only transport, SCSI commands, block writer with read-back | no root |
| `netboot/` | HTTP server for an ISO plus EFI boot files, on the phone's USB-tethering, hotspot or Wi-Fi addresses | no root |
| `piserver/` | Pi server cards over OTG: the desktop's card renderer ported byte for byte (golden-tested), keys made on the phone, a small FAT16/FAT32 writer for the boot partition, and reading the Pi's key back after first boot | no root |
| `image/`, `catalog/` | SHA-256 verification and the image list | — |
| `remote/` | Fleet bridge service (`FLEET_BRIDGE`), off by default, pinned controllers, on-phone confirmation | — |

[Certain] 20 unit-test files, including a QEMU netboot test and real `mkfs.fat`/`fsck.fat` FAT checks in CI.

## 3. Surfaces

- Desktop: the polkit action that runs the helper.
- Android: `MainActivity`; `remote.FleetRemoteService` (exported; gated by the off-by-default switch and pinned controller certificates); the netboot HTTP server while serving. [Certain] It binds the tethering, hotspot or Wi-Fi addresses it finds, so on a shared Wi-Fi network anyone there can download the ISO being served; it serves only the chosen image and EFI files.

## 4. Known gaps

1. **[Certain] `docs/ANDROID_PLAN.md` still says "Status: P0 (plan only)"** although gadget (P1), OTG writing (P3), netboot and the remote bridge exist in code.
2. **[Certain] No release published**; the AppImage lacks the helper.
3. **[Certain] Multi-ISO image (P2), Raspberry Pi SD over OTG (P4) and the device test matrix (P6) are not built.**
4. **[Likely]** The netboot server on a shared Wi-Fi network is reachable by other devices there; an option to bind only the USB-tethering address would narrow it.
