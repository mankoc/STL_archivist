//! A folder's `METADATA.7z` sidecar.
#![no_main]
use libfuzzer_sys::fuzz_target;
use stl_core::storage::sidecar;

fuzz_target!(|data: &[u8]| {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(sidecar::METADATA_FILENAME), data).unwrap();
    let _ = sidecar::read(&dir.path().to_string_lossy());
});
