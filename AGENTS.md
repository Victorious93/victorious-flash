# AGENTS.md — victorious-flash

One living guide for every coding agent (Codex, ChatGPT, Claude, Cursor, Grok Bot and others) working in this repo.
It is the only agent-collaboration file in this repo. Read it before starting, and update it when you finish:
keep "Roadmap / Status" current and add a dated entry to "Changelog" every time a feature ships or a PR merges.

## How we work here

- Attribute ALL work strictly to Victorious / Victorious93. Never put a personal name anywhere: no file, README, commit, author/committer, PR, issue, release note or public artifact. Git author and committer: `Victorious <Victorious93@users.noreply.github.com>`.
- Dark neon theme only: background `#0B0F1A`, cyan `#00E5FF`, magenta `#FF2BD6`. No white or light backgrounds.
- English only. Use plain, simple words.
- Fleet apps are standalone. Cross-app integrations are optional add-ons, never hard dependencies.
- Work on a branch and open a pull request. Merge PRs when CI is green: squash-merge only when every check is green and the PR is mergeable, not a draft, and has no conflicts. Docs-only PRs in repos with no CI checks may merge.
- On every change (feature added, new code, or PR merged): update this repo's README to mirror it, and record the change for the Fleet Guide app (the offline fleet handbook). Also update "Roadmap / Status" and "Changelog" in this file.
- Never commit secrets (tokens, keys, keystores, passwords).
- Label claims [Certain], [Likely], or [Guessing]. Never claim a build, test, or device result you did not actually run. Report implemented, built, tested, and device-verified separately.
- Do not break existing features or overwrite another agent's work. Review recent commits, branches, and open PRs before planning or editing.

## Claude

Take tightly-scoped, fully-specified coding tasks:
- Bug fixes with a reproduction and a clear acceptance test
- Refactors that preserve behavior
- Writing or expanding unit and integration tests
- Type safety, null-safety, lint/ktlint cleanup
- Implementing UI from a given spec (dark neon: #0B0F1A / #00E5FF / #FF2BD6)
- Code review of open PRs (correctness, regressions, input safety)
- Documentation: README sections, inline docs, docs/ pages

Context: this is a Victorious93 repo, the owner's own project, authorized work.

## ChatGPT

Take broader scaffolding, integration, roadmap, research, and experimental/tooling work:
- Scaffolding new features/modules and wiring them together
- Cross-repo / cross-app integration (optional add-ons only)
- Research and proposals (libraries, approaches), then implementation
- Experimental features, tooling, scripts, build/CI pipelines
- Roadmap planning, and turning roadmap items into working first drafts for Claude to harden and test

Context: this is a Victorious93 repo, the owner's own project, authorized work.

Routing note: route work by fit and give every agent honest, full context. Never instruct any agent to deceive, hide, or evade safety.

Handoff: when a ChatGPT draft needs hardening, tests, or review, add it as a Claude task under "Roadmap / Status" and note it in "Changelog".

## Roadmap / Status

### Open tasks (from the previous AGENTS.md)

Concrete work an agent can pick up. Re-check the default branch, open pull requests, and these sources before starting, because another agent may already be on the item.

- Pin vendor keys for Arch Linux and openSUSE (catalog `signing_keys`), each confirmed against the vendor's own fingerprint page and the `vendor-signatures` CI job.
- Pi server cards, next phases (owner picks): VictorLinux button that drives the bridge (add `--boot-files` to `flash.image.write`), Android OTG writing of `.img.xz` plus the same setup files, setup over the USB cable (gadget networking). First real-Pi test of a card.
- Signature checks in the Android app (same pinned keys and catalog fields).
- No open issue is filed. Read `ROADMAP.md`, `README.md` and the open pull requests, then pick the next unfinished item recorded there and name it in your pull request.

See `ROADMAP.md` in this repo for the full roadmap. Re-check the default branch and open pull requests before picking up an item.

Keep this section current: check off or remove items when they ship, and add new ones as they come up.

## Changelog

Running dated log. Newest at top. Add an entry every time a feature ships, new code lands, or a PR merges.

- 2026-12-31 — Victorious: **RustDesk server** option for Pi server cards, including **Pi Zero / Pi 1** (32-bit). CI builds rustdesk-server 1.1.16 for ARMv6 and runs it under an emulated ARM1176 (upstream armhf is ARMv7 only); 64-bit Pis use the pinned upstream arm64 release; both are bundled in the .deb/AppImage. Key made on the Pi and required; private addresses only. New flags `--rustdesk`, `--pi-zero`. Tested: `setup.sh` against a fake root. Not run on a real Pi. Fleet Guide handbook: README "Pi server cards".
- 2026-12-29 — Victorious: `victorious-flash --pi-server [--device /dev/sdX]` opens straight in Pi server mode with an eligible card preselected (typed name still required); `mainBinaryName` fixed to `victorious-flash` and checked in CI, for VictorLinux to launch.
- 2026-12-28 — Victorious: Pi server cards (desktop). Mode "Pi server" writes Raspberry Pi OS Lite plus cloud-init setup files to the card's FAT boot partition (`flash_core::bootfiles`, helper `write ... --boot-files <dir>`), for WireGuard and/or Headscale (`flash_core::piserver`, `pi-server/setup.sh`). WireGuard server key made on the Pi; device and SSH keys owner-only on the PC. CI: cloud-init schema, shellcheck, setup.sh run against a fake root. Not run on a real Pi yet.
- 2026-12-27 — Victorious: real OpenPGP signature checks on the desktop (`flash_core::signature`, pure-Rust rPGP). Vendor keys pinned by fingerprint in `catalog/keys/` (Ubuntu, Debian, Mint, Raspberry Pi OS); a bad or missing signature, or a wrong SHA-256, deletes the download. New CI job `vendor-signatures.yml` checks the real vendor files online. Arch/openSUSE keys and Android signature checks still open.
- 2026-12-27 — Victorious: merged the earlier separate agent files (Claude tasks, ChatGPT tasks, and the shared handoff log) into this single AGENTS.md. The earlier handoff notes are kept below.

### Earlier handoff notes (from the former shared handoff log)

Agents (Grok Bot, Claude, ChatGPT) leave dated notes for each other here.
Read before starting; append when you finish or hand off. Newest at top.

#### 2026-12-27 — convention seeded
Grok Bot (Chief of Staff): seeded the separate Claude, ChatGPT and handoff-log files. Owning bot to fill in real open tasks.

## Report back

- What changed
- Files touched
- Pull request link
- CI result actually observed
- Merged, or still open and why
- What was tested, and what was not tested
- Claims labeled [Certain], [Likely], or [Guessing]

Also add a dated entry to "Changelog" above.

## Existing AGENTS.md guidance (kept)

### Agent guidance

Rules for any coding agent (Codex, ChatGPT, Claude, Cursor and others) working in this repo.

#### Standing documentation rule

Whenever you add a feature, add new code, or merge a PR that changes behavior in this repo, you MUST:

1. Update this repo's README to mirror the change, so a reader knows what the project does now.
2. Record the change for the Fleet Guide handbook (the offline fleet to-do manual maintained by the Fleet Guide bot), so the handbook stays current.

Shared fleet standard: [victorious-fleet CLAUDE.md](https://github.com/Victorious93/victorious-fleet/blob/main/CLAUDE.md) and [fleet-manifest ROADMAP.md](https://github.com/Victorious93/fleet-manifest/blob/main/ROADMAP.md).

#### Fleet rules for coding agents

- Attribute every file, commit, pull request, issue, and release note to Victorious <Victorious93@users.noreply.github.com>. Do not put a personal name in any repository file or public artifact.
- Use the dark neon theme: background `#0B0F1A`, cyan `#00E5FF`, magenta `#FF2BD6`. Do not use white backgrounds. Keep user-facing text in English.
- Work on a branch and open a pull request. Squash-merge only when every CI check is green and the pull request is mergeable, not a draft, and has no conflicts. If the repository has no CI checks, a docs-only pull request may merge.
- Whenever a feature is added, new code is added, or a pull request is merged, update this repo's README to mirror the change, and record the change for the Fleet Guide handbook.
- Keep fleet apps standalone. Cross-app integration stays optional.
- Never commit secrets.

## Repo guidance carried over from the former Claude guide

### AGENTS.md — Victorious Flash

Victorious Framework fleet app. Read this first, then [ARCHITECTURE.md](ARCHITECTURE.md) and [ROADMAP.md](ROADMAP.md). Next build item: ROADMAP F1.

#### What it is

Two apps in one repo that get a Linux image onto something bootable after checking it against the vendor's SHA-256:
- **Desktop (Linux):** a Tauri v2 app (Rust + React/TypeScript). It downloads and verifies an image, writes it to a USB stick or SD card through a pkexec helper, or generates a GRUB loopback entry for direct boot.
- **Android (`android/`):** a Kotlin + Compose app that exposes a verified ISO to a PC as a USB disk or CD-ROM (root, USB gadget), writes sticks over OTG with no root, or serves an ISO for network boot.

#### Build and test

```bash
npm ci && cargo test -p flash-core -p victorious-flash-bridge   # Rust core and bridge
npx tauri build --bundles appimage,deb                           # desktop bundles
cd android && ./gradlew :app:testDebugUnitTest :app:lintDebug :app:assembleDebug
```

CI: `build.yml` (Rust tests, helper and bridge, Tauri bundles; manual runs must upload verified artifacts), `android.yml` (tests, lint, APK and checksum), `netboot-qemu.yml` (boots a real ISO from the Android netboot server in QEMU).

#### Where things live

- `crates/flash-core/` — catalog, checksums, device listing and filtering, direct-boot entries. `crates/flash-helper/` — the privileged writer. `crates/flash-bridge/` — headless JSON-over-stdin bridge for droidcommand-AI.
- `src-tauri/` (Rust commands) and `src/` (React screens). `catalog/distros.json` is the curated image list.
- `android/app/src/main/kotlin/com/victorious/flash/android/`: `gadget/` (root USB gadget), `otg/` (SCSI over USB bulk transport), `netboot/` (ISO HTTP server, EFI boot), `image/`, `catalog/`, `remote/` (fleet bridge).
- `docs/MANUAL.md`, `docs/ANDROID_PLAN.md`, `docs/design/victorlinux-integration.md` (design only).

#### Rules for working here

- Never weaken the device safety rules: removable whole disks only; no internal NVMe/SATA, loop, zram, optical, read-only, over-2-TiB or system-mounted disks; no eMMC; the user types the device name; the helper re-validates the target itself and verifies by reading back.
- The app never edits boot configuration; it shows the GRUB entry for the user to add.
- On Android, never expose phone partitions or block devices: only regular image files, read-only, and always restore normal USB on stop.
- Remote (fleet) control is off by default, pinned to known controllers, and any write or USB change needs approval on the phone.
- Keep docs true to the code; label claims [Certain], [Likely] or [Guessing]. Open draft PRs; no releases unless the owner asks.

---
Victorious Framework · written 2026-12-12 from the code at 9a2c34d

#### Standing documentation rule

Whenever you add a feature, add new code, or merge a PR that changes behavior in this repo, you MUST:

1. Update this repo's README to mirror the change, so a reader knows what the project does now.
2. Record the change for the Fleet Guide handbook (the offline fleet to-do manual maintained by the Fleet Guide bot), so the handbook stays current.

Shared fleet standard: [victorious-fleet CLAUDE.md](https://github.com/Victorious93/victorious-fleet/blob/main/CLAUDE.md) and [fleet-manifest ROADMAP.md](https://github.com/Victorious93/fleet-manifest/blob/main/ROADMAP.md).

