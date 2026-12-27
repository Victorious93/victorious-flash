//! Core, UI-independent logic for Victorious Flash: catalog, checksums, device filtering, and the
//! three modes (Direct install, USB, SD).
pub mod catalog;
pub mod checksum;
pub mod signature;
pub mod devices;
pub mod direct;
pub mod image;
