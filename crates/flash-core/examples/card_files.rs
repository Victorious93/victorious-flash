//! Put Pi server setup files into a Raspberry Pi OS image file (not a device), as the helper does on
//! a card, and read them back. Used by CI on the real Raspberry Pi OS Lite image:
//!
//!     cargo run -p flash-core --example card_files -- <decompressed.img> <folder with user-data etc.>
use flash_core::bootfiles;
use std::fs::OpenOptions;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() != 2 { eprintln!("usage: card_files <image> <folder>"); std::process::exit(2) }
    let mut img = OpenOptions::new().read(true).write(true).open(&a[0]).expect("image");
    let size = img.metadata().expect("size").len();
    let files: Vec<(String, Vec<u8>)> = bootfiles::ALLOWED.iter()
        .filter_map(|n| std::fs::read(format!("{}/{n}", a[1])).ok().map(|b| (n.to_string(), b))).collect();
    let (start, len) = bootfiles::first_fat_partition(&mut img, size).expect("boot partition");
    println!("boot partition at {start} ({len} bytes)");
    let n = bootfiles::inject(&mut img, size, &files).expect("inject");
    println!("wrote and read back {n} files");
    // Files the image already had must still be there.
    for keep in ["config.txt", "cmdline.txt"] {
        let b = bootfiles::read_file(&mut img, size, keep).unwrap_or_else(|e| panic!("{keep}: {e}"));
        println!("{keep} still present ({} bytes)", b.len());
    }
}
