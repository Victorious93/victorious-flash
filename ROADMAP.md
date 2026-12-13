# Roadmap — Victorious Flash

Victorious Framework · 2026-12-12. Android phases follow `docs/ANDROID_PLAN.md`; status here is from the code. One PR per item, draft only; no release without the owner's word.

| # | Item | Status / why | Done when |
|---|---|---|---|
| F1 | Resync `docs/ANDROID_PLAN.md` | Says P0 only; P1, P3, netboot and P5 exist in code. | Each phase marked built, partial or not started, with the code that backs it. |
| F2 | Netboot on USB tethering only (option) | On shared Wi-Fi the served ISO is reachable by others. | A setting (default on) to bind only the USB-tethering address, with a test. |
| F3 | AppImage helper | AppImage can't flash without an installed helper. | AppImage ships or installs the helper with its polkit policy. |
| F4 | P2 multi-ISO image | Not built. | One disk image with GRUB loopback entries, exposed through the gadget. |
| F5 | P4 Raspberry Pi over OTG | Not built. | `.img.xz` streamed to an SD reader over OTG with read-back. |
| F6 | P6 device matrix | No device results recorded. | Results for several rooted phones, PCs (UEFI/BIOS, Secure Boot) and sticks in `docs/`. |
| F7 | First release | None published. | Signed desktop bundles and APK from CI, only when the owner asks. |
