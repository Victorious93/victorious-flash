//! Put setup files on the FAT boot partition of a freshly written Raspberry Pi card, without
//! mounting anything. Used by the pkexec helper right after the image has been written and
//! read back, and by tests on a synthetic disk image.
//!
//! Only the first MBR partition is touched, only if it is FAT, and only the file names in
//! [`ALLOWED`] can be written. Every file is read back and compared after writing.

use sha2::{Digest, Sha256};
use std::io::{self, Read, Seek, SeekFrom, Write};

/// File names (on the boot partition) the helper may write. `victorious/` holds the setup payload.
pub const ALLOWED: &[&str] = &["user-data", "network-config", "meta-data", "victorious/headscale.deb",
    "victorious/rustdesk-hbbs.bin", "victorious/rustdesk-hbbr.bin", "victorious/rustdesk-rustdesk-utils.bin"];
/// Largest single file we write (the Headscale package is the big one).
pub const MAX_FILE: u64 = 200 << 20;

#[derive(Debug, thiserror::Error)]
pub enum BootFilesError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("no MBR partition table on the card")]
    NoMbr,
    #[error("the first partition is not FAT (type {0:#04x})")]
    NotFat(u8),
    #[error("the boot partition lies outside the card")]
    OutOfRange,
    #[error("refusing to write {0}: not a setup file name")]
    NotAllowed(String),
    #[error("{0} is too large")]
    TooLarge(String),
    #[error("read-back of {0} did not match what was written")]
    Mismatch(String),
}

/// Byte offset and length of the first MBR partition, if it is FAT (types 0x0b, 0x0c, 0x0e, 0x06).
pub fn first_fat_partition<R: Read + Seek>(dev: &mut R, device_bytes: u64) -> Result<(u64, u64), BootFilesError> {
    let mut mbr = [0u8; 512];
    dev.seek(SeekFrom::Start(0))?;
    dev.read_exact(&mut mbr)?;
    if mbr[510] != 0x55 || mbr[511] != 0xAA { return Err(BootFilesError::NoMbr) }
    let e = &mbr[446..462];
    let typ = e[4];
    if typ == 0xEE { return Err(BootFilesError::NoMbr) } // protective MBR: a GPT disk, not a Pi OS card
    if ![0x0b, 0x0c, 0x0e, 0x06].contains(&typ) { return Err(BootFilesError::NotFat(typ)) }
    let start = u32::from_le_bytes(e[8..12].try_into().unwrap()) as u64 * 512;
    let len = u32::from_le_bytes(e[12..16].try_into().unwrap()) as u64 * 512;
    if start == 0 || len == 0 || start.checked_add(len).map_or(true, |end| end > device_bytes) { return Err(BootFilesError::OutOfRange) }
    Ok((start, len))
}

/// A window onto `[start, start + len)` of a larger device, so the FAT driver can never reach outside it.
pub struct Slice<'a, D> { dev: &'a mut D, start: u64, len: u64, pos: u64 }

impl<'a, D: Seek> Slice<'a, D> {
    pub fn new(dev: &'a mut D, start: u64, len: u64) -> io::Result<Self> {
        dev.seek(SeekFrom::Start(start))?;
        Ok(Slice { dev, start, len, pos: 0 })
    }
    fn room(&self, want: usize) -> usize { (self.len.saturating_sub(self.pos)).min(want as u64) as usize }
}
impl<D: Read + Seek> Read for Slice<'_, D> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.room(buf.len()); if n == 0 { return Ok(0) }
        let got = self.dev.read(&mut buf[..n])?; self.pos += got as u64; Ok(got)
    }
}
impl<D: Write + Seek> Write for Slice<'_, D> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.room(buf.len());
        if n == 0 && !buf.is_empty() { return Err(io::Error::new(io::ErrorKind::WriteZero, "write past the end of the boot partition")) }
        let put = self.dev.write(&buf[..n])?; self.pos += put as u64; Ok(put)
    }
    fn flush(&mut self) -> io::Result<()> { self.dev.flush() }
}
impl<D: Seek> Seek for Slice<'_, D> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let new = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(d) => (self.len as i128 + d as i128).try_into().ok(),
            SeekFrom::Current(d) => (self.pos as i128 + d as i128).try_into().ok(),
        };
        let new: u64 = new.filter(|n: &u64| *n <= self.len).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek outside the boot partition"))?;
        self.dev.seek(SeekFrom::Start(self.start + new))?; self.pos = new; Ok(new)
    }
}

fn check_name(name: &str) -> Result<(), BootFilesError> {
    if ALLOWED.contains(&name) { Ok(()) } else { Err(BootFilesError::NotAllowed(name.into())) }
}

fn sha(b: &[u8]) -> [u8; 32] { Sha256::digest(b).into() }

/// Write `files` (name, bytes) into the boot partition, replacing files of the same name, then
/// read every one back and compare. Returns the number of files written.
pub fn inject<D: Read + Write + Seek>(dev: &mut D, device_bytes: u64, files: &[(String, Vec<u8>)]) -> Result<usize, BootFilesError> {
    for (n, b) in files {
        check_name(n)?;
        if b.len() as u64 > MAX_FILE { return Err(BootFilesError::TooLarge(n.clone())) }
    }
    let (start, len) = first_fat_partition(dev, device_bytes)?;
    {
        let slice = Slice::new(dev, start, len)?;
        let fs = fatfs::FileSystem::new(slice, fatfs::FsOptions::new())?;
        {
            let root = fs.root_dir();
            for (name, bytes) in files {
                if let Some((dir, _)) = name.split_once('/') { root.create_dir(dir)?; }
                let mut f = root.create_file(name)?;
                f.truncate()?;
                f.write_all(bytes)?;
                f.flush()?;
            }
        }
        fs.unmount()?;
    }
    dev.flush()?;
    // Read back through a fresh mount.
    let slice = Slice::new(dev, start, len)?;
    let fs = fatfs::FileSystem::new(slice, fatfs::FsOptions::new())?;
    let root = fs.root_dir();
    for (name, bytes) in files {
        let mut got = Vec::new();
        root.open_file(name)?.read_to_end(&mut got)?;
        if sha(&got) != sha(bytes) { return Err(BootFilesError::Mismatch(name.clone())) }
    }
    Ok(files.len())
}

/// Read one file from the boot partition (for tests and for checking a card later).
pub fn read_file<D: Read + Write + Seek>(dev: &mut D, device_bytes: u64, name: &str) -> Result<Vec<u8>, BootFilesError> {
    let (start, len) = first_fat_partition(dev, device_bytes)?;
    let fs = fatfs::FileSystem::new(Slice::new(dev, start, len)?, fatfs::FsOptions::new())?;
    let mut out = Vec::new();
    fs.root_dir().open_file(name)?.read_to_end(&mut out)?;
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    /// A 40 MiB disk: MBR, FAT32 partition from 1 MiB to 33 MiB, then a "root" area of 0xAB bytes.
    pub(crate) fn pi_like_disk() -> Cursor<Vec<u8>> {
        let mut disk = vec![0u8; 40 << 20];
        let (start, len) = (1u64 << 20, 32u64 << 20);
        disk[446 + 4] = 0x0c;
        disk[446 + 8..446 + 12].copy_from_slice(&((start / 512) as u32).to_le_bytes());
        disk[446 + 12..446 + 16].copy_from_slice(&((len / 512) as u32).to_le_bytes());
        disk[510] = 0x55; disk[511] = 0xAA;
        for b in &mut disk[(33 << 20)..] { *b = 0xAB; }
        let mut c = Cursor::new(disk);
        {
            let mut s = Slice::new(&mut c, start, len).unwrap();
            fatfs::format_volume(&mut s, fatfs::FormatVolumeOptions::new().fat_type(fatfs::FatType::Fat32)).unwrap();
            let fs = fatfs::FileSystem::new(s, fatfs::FsOptions::new()).unwrap();
            {
                // What a fresh Raspberry Pi OS card already holds.
                fs.root_dir().create_file("user-data").unwrap().write_all(b"#cloud-config\n# default\n").unwrap();
                fs.root_dir().create_file("config.txt").unwrap().write_all(b"arm_64bit=1\n").unwrap();
            }
            fs.unmount().unwrap();
        }
        c
    }

    #[test]
    fn writes_replaces_and_reads_back_without_touching_anything_else() {
        let mut d = pi_like_disk();
        let size = d.get_ref().len() as u64;
        let before_tail = d.get_ref()[(33 << 20)..].to_vec();
        let files = vec![
            ("user-data".to_string(), b"#cloud-config\nhostname: \"pi\"\n".to_vec()),
            ("meta-data".to_string(), b"instance-id: x\n".to_vec()),
            ("victorious/headscale.deb".to_string(), vec![7u8; 3 << 20]),
        ];
        assert_eq!(inject(&mut d, size, &files).unwrap(), 3);
        assert_eq!(read_file(&mut d, size, "user-data").unwrap(), b"#cloud-config\nhostname: \"pi\"\n");
        assert_eq!(read_file(&mut d, size, "config.txt").unwrap(), b"arm_64bit=1\n");
        assert_eq!(read_file(&mut d, size, "victorious/headscale.deb").unwrap().len(), 3 << 20);
        assert_eq!(&d.get_ref()[(33 << 20)..], &before_tail[..], "bytes after the boot partition changed");
        // Writing again replaces rather than appends.
        inject(&mut d, size, &[("user-data".to_string(), b"short".to_vec())]).unwrap();
        assert_eq!(read_file(&mut d, size, "user-data").unwrap(), b"short");
    }

    #[test]
    fn refuses_other_names_and_non_fat_disks() {
        let mut d = pi_like_disk();
        let size = d.get_ref().len() as u64;
        for bad in ["config.txt", "../x", "cmdline.txt", "victorious/run.sh"] {
            assert!(matches!(inject(&mut d, size, &[(bad.to_string(), vec![1])]), Err(BootFilesError::NotAllowed(_))), "{bad}");
        }
        let mut blank = Cursor::new(vec![0u8; 1 << 20]);
        assert!(matches!(inject(&mut blank, 1 << 20, &[("user-data".into(), vec![1])]), Err(BootFilesError::NoMbr)));
        let mut linux = pi_like_disk(); linux.get_mut()[446 + 4] = 0x83;
        assert!(matches!(first_fat_partition(&mut linux, size), Err(BootFilesError::NotFat(0x83))));
        // A partition that claims to run past the end of the card.
        assert!(matches!(first_fat_partition(&mut pi_like_disk(), 20 << 20), Err(BootFilesError::OutOfRange)));
    }

    #[test]
    fn slice_cannot_reach_outside_its_window() {
        let mut c = Cursor::new(vec![0u8; 100]);
        let mut s = Slice::new(&mut c, 10, 20).unwrap();
        assert!(s.seek(SeekFrom::Start(21)).is_err());
        s.seek(SeekFrom::Start(15)).unwrap();
        assert_eq!(s.write(&[1u8; 10]).unwrap(), 5);
        assert!(s.write(&[1u8]).is_err());
        assert_eq!(c.get_ref()[30], 0);
        assert_eq!(c.get_ref()[29], 1);
    }
}
