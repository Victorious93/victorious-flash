//! Core, UI-independent logic for Victorious Flash: catalog, checksums, device filtering, and the
//! three modes (Direct install, USB, SD).
pub mod bootfiles;
pub mod catalog;
pub mod checksum;
pub mod signature;
pub mod devices;
pub mod direct;
pub mod image;
pub mod piserver;
pub mod usblink;
