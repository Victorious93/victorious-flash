# CLAUDE.md — Victorious Flash

Victorious Framework fleet app. Read this first, then [ARCHITECTURE.md](ARCHITECTURE.md) and [ROADMAP.md](ROADMAP.md). Next build item: ROADMAP F1.

## What it is

Two apps in one repo that get a Linux image onto something bootable after checking it against the vendor's SHA-256:
- **Desktop (Linux):** a Tauri v2 app (Rust + React/TypeScript). It downloads and verifies an image, writes it to a USB stick or SD card through a pkexec helper, or generates a GRUB loopback entry for direct boot.
- **Android (`android/`):** a Kotlin + Compose app that exposes a verified ISO to a PC as a USB disk or CD-ROM (root, USB gadget), writes sticks over OTG with no root, or serves an ISO for network boot.

## Build and test

```bash
npm ci && cargo test -p flash-core -p victorious-flash-bridge   # Rust core and bridge
npx tauri build --bundles appimage,deb                           # desktop bundles
cd android && ./gradlew :app:testDebugUnitTest :app:lintDebug :app:assembleDebug
```

CI: `build.yml` (Rust tests, helper and bridge, Tauri bundles; manual runs must upload verified artifacts), `android.yml` (tests, lint, APK and checksum), `netboot-qemu.yml` (boots a real ISO from the Android netboot server in QEMU).

## Where things live

- `crates/flash-core/` — catalog, checksums, device listing and filtering, direct-boot entries. `crates/flash-helper/` — the privileged writer. `crates/flash-bridge/` — headless JSON-over-stdin bridge for droidcommand-AI.
- `src-tauri/` (Rust commands) and `src/` (React screens). `catalog/distros.json` is the curated image list.
- `android/app/src/main/kotlin/com/victorious/flash/android/`: `gadget/` (root USB gadget), `otg/` (SCSI over USB bulk transport), `netboot/` (ISO HTTP server, EFI boot), `image/`, `catalog/`, `remote/` (fleet bridge).
- `docs/MANUAL.md`, `docs/ANDROID_PLAN.md`, `docs/design/victorlinux-integration.md` (design only).

## Rules for working here

- Never weaken the device safety rules: removable whole disks only; no internal NVMe/SATA, loop, zram, optical, read-only, over-2-TiB or system-mounted disks; no eMMC; the user types the device name; the helper re-validates the target itself and verifies by reading back.
- The app never edits boot configuration; it shows the GRUB entry for the user to add.
- On Android, never expose phone partitions or block devices: only regular image files, read-only, and always restore normal USB on stop.
- Remote (fleet) control is off by default, pinned to known controllers, and any write or USB change needs approval on the phone.
- Keep docs true to the code; label claims [Certain], [Likely] or [Guessing]. Open draft PRs; no releases unless the owner asks.

---
Victorious Framework · written 2026-12-12 from the code at 9a2c34d

## Standing documentation rule

Whenever you add a feature, add new code, or merge a PR that changes behavior in this repo, you MUST:

1. Update this repo's README to mirror the change, so a reader knows what the project does now.
2. Record the change for the Fleet Guide handbook (the offline fleet to-do manual maintained by the Fleet Guide bot), so the handbook stays current.

Shared fleet standard: [victorious-fleet CLAUDE.md](https://github.com/Victorious93/victorious-fleet/blob/main/CLAUDE.md) and [fleet-manifest ROADMAP.md](https://github.com/Victorious93/fleet-manifest/blob/main/ROADMAP.md).
