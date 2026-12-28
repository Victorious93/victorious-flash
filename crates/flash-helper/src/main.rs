//! Privileged helper, run via `pkexec victorious-flash-helper write <image> <device> <sha256-of-image-file>`.
//! `<image>` may be .iso/.img or .img.xz (detected by magic bytes, decompressed while writing).
//! Re-validates the target against lsblk (never trusts the GUI), writes the image with
//! O_SYNC-style flushing, then reads back and compares SHA-256.
//! Also: `victorious-flash-helper verify <device> <expected-sha256> <length>` — read-back only.
//! Pi server cards: `write <image> <device> <sha256> --boot-files <dir>` then puts the setup files
//! from `<dir>` (only the names in `flash_core::bootfiles::ALLOWED`) on the card's FAT boot
//! partition, after the image was written and read back, and reads each file back.
//! Progress is printed to stdout as `PROGRESS <phase> <done> <total>` lines.
use flash_core::{bootfiles, checksum, devices, image};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::process::{exit, Command};

fn die(msg: &str) -> ! { eprintln!("ERROR {msg}"); exit(1) }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() == 5 && a[1] == "verify" { return verify_only(&a[2], &a[3].to_lowercase(), &a[4]) }
    let boot_dir = match a.len() {
        5 if a[1] == "write" => None,
        7 if a[1] == "write" && a[5] == "--boot-files" => Some(a[6].clone()),
        _ => die("usage: victorious-flash-helper write <iso> <device> <sha256> [--boot-files <dir>]"),
    };
    // Read the setup files before anything is erased, so a bad folder never leaves a half-made card.
    let boot_files = boot_dir.as_deref().map(read_boot_files);
    let (iso, dev, expected) = (&a[2], &a[3], a[4].to_lowercase());
    if !devices::is_safe_device_path(dev) { die("invalid device path") }

    let out = Command::new("lsblk").args(devices::LSBLK_ARGS).output().unwrap_or_else(|e| die(&format!("lsblk: {e}")));
    let list = devices::parse_and_filter(&String::from_utf8_lossy(&out.stdout)).unwrap_or_else(|e| die(&format!("lsblk parse: {e}")));
    let target = list.iter().find(|d| &d.path == dev).unwrap_or_else(|| die("device is not an eligible removable disk"));
    if !target.mounted.is_empty() {
        // Unmount user-media partitions (never system mounts; filter already excluded those).
        for m in &target.mounted { let _ = Command::new("umount").arg(m).status(); }
    }

    // One open file for hash, size check and write. For .img.xz the file's SHA-256 (what the
    // vendor publishes) is checked before anything is written, the size check uses the xz index's
    // decompressed size, and the bytes are decompressed as they are written.
    let mut src = File::open(iso).unwrap_or_else(|e| die(&format!("open image: {e}")));
    if !src.metadata().map(|m| m.is_file()).unwrap_or(false) { die("image is not a regular file") }
    let mut dst = OpenOptions::new().write(true).open(dev).unwrap_or_else(|e| die(&format!("open device: {e}")));
    let written = image::write_verified(&mut src, &mut dst, &expected, target.size, |ph, d, t| println!("PROGRESS {ph} {d} {t}"))
        .unwrap_or_else(|e| die(&e.to_string()));
    dst.sync_all().unwrap_or_else(|e| die(&format!("sync: {e}")));
    drop(dst);

    let total = written.bytes;
    let mut rd = File::open(dev).unwrap_or_else(|e| die(&format!("reopen: {e}")));
    rd.seek(SeekFrom::Start(0)).ok();
    let got = checksum::sha256_reader(rd.take(total), |d| println!("PROGRESS verify {d} {total}"))
        .unwrap_or_else(|e| die(&format!("readback: {e}")));
    if got != written.sha256 { die(&format!("verify mismatch: expected {} got {got}", written.sha256)) }
    if let Some(files) = boot_files {
        let mut d = OpenOptions::new().read(true).write(true).open(dev).unwrap_or_else(|e| die(&format!("reopen for setup files: {e}")));
        let n = bootfiles::inject(&mut d, target.size, &files).unwrap_or_else(|e| die(&format!("setup files: {e}")));
        d.sync_all().unwrap_or_else(|e| die(&format!("sync: {e}")));
        println!("BOOTFILES {n}");
    }
    println!("DONE {got}");
}

/// Only the allowed names, only regular files (no symlinks), each under the size limit.
fn read_boot_files(dir: &str) -> Vec<(String, Vec<u8>)> {
    use std::os::unix::fs::OpenOptionsExt;
    let base = std::path::Path::new(dir);
    if !base.is_absolute() { die("--boot-files needs an absolute folder") }
    let mut out = Vec::new();
    for name in bootfiles::ALLOWED {
        let p = base.join(name);
        let f = match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(&p) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => die(&format!("setup file {name}: {e}")),
        };
        let m = f.metadata().unwrap_or_else(|e| die(&format!("setup file {name}: {e}")));
        if !m.is_file() { die(&format!("setup file {name} is not a regular file")) }
        if m.len() > bootfiles::MAX_FILE { die(&format!("setup file {name} is too large")) }
        let mut b = Vec::with_capacity(m.len() as usize);
        f.take(bootfiles::MAX_FILE + 1).read_to_end(&mut b).unwrap_or_else(|e| die(&format!("setup file {name}: {e}")));
        out.push((name.to_string(), b));
    }
    if !out.iter().any(|(n, _)| n == "user-data") { die("the setup folder has no user-data") }
    out
}

fn verify_only(dev: &str, expected: &str, len: &str) {
    if !devices::is_safe_device_path(dev) { die("invalid device path") }
    if !(expected.len() == 64 && expected.chars().all(|c| c.is_ascii_hexdigit())) { die("invalid sha256") }
    let total: u64 = len.parse().unwrap_or_else(|_| die("invalid length"));
    let out = Command::new("lsblk").args(devices::LSBLK_ARGS).output().unwrap_or_else(|e| die(&format!("lsblk: {e}")));
    let list = devices::parse_and_filter(&String::from_utf8_lossy(&out.stdout)).unwrap_or_else(|e| die(&format!("lsblk parse: {e}")));
    let target = list.iter().find(|d| d.path == dev).unwrap_or_else(|| die("device is not an eligible removable disk"));
    if total == 0 || total > target.size { die("length out of range for device") }
    let rd = File::open(dev).unwrap_or_else(|e| die(&format!("open: {e}")));
    let got = checksum::sha256_reader(rd.take(total), |d| println!("PROGRESS verify {d} {total}"))
        .unwrap_or_else(|e| die(&format!("readback: {e}")));
    if got != expected { die(&format!("verify mismatch: expected {expected} got {got}")) }
    println!("DONE {got}");
}
