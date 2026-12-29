# Pi server golden files

What `flash_core::piserver::render` writes for a fixed request (`request.json`), checked by the Rust test
`golden_files_match` and by the Android test `PiServerFilesTest`, so the desktop and the phone write the same card.

All keys here are **test keys made from fixed seeds** (bytes 1, 2, 3, 4 and 9 repeated). They are public on purpose,
guard nothing, and must never be used for a real Pi. Regenerate after changing the renderer or `catalog/pi-server/setup.sh`:

    VF_UPDATE_GOLDEN=1 cargo test -p flash-core golden_files_match
