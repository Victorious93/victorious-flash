//! Check a vendor signature against the keys a catalog entry pins, outside the app.
//! Used by the `vendor-signatures` CI job on the real vendor files, and handy by hand:
//!
//!     cargo run -p flash-core --example check_signature -- <catalog-id> <signature-file> <signed-file>
//!
//! `<signed-file>` is the checksum file or the image, whichever the entry's `signature_target` names.
//! Exits 0 only when the entry pins keys and the signature verifies.
use flash_core::{catalog, signature};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() != 3 { eprintln!("usage: check_signature <catalog-id> <signature-file> <signed-file>"); std::process::exit(2) }
    let c = catalog::load_catalog().expect("catalog");
    let Some(d) = c.iter().find(|d| d.id == a[0]) else { eprintln!("unknown catalog id {}", a[0]); std::process::exit(2) };
    if d.signature_policy() != catalog::SignaturePolicy::Required { eprintln!("{} pins no signing key", d.id); std::process::exit(1) }
    let sig = std::fs::read(&a[1]).expect("signature file");
    let f = std::io::BufReader::new(std::fs::File::open(&a[2]).expect("signed file"));
    match signature::verify_entry(d, Some(&sig), Some(f)) {
        Ok(o) => println!("{}: {}", d.id, o.describe()),
        Err(e) => { eprintln!("{}: signature check FAILED: {e}", d.id); std::process::exit(1) }
    }
}
