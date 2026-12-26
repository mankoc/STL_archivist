//! Archive catalogs and members: the first byte picks ZIP, 7z or RAR, the rest is the file.
#![no_main]
use libfuzzer_sys::fuzz_target;
use stl_core::archive;

fuzz_target!(|data: &[u8]| {
    let Some((&kind, file)) = data.split_first() else { return };
    let ext = ["zip", "7z", "rar"][kind as usize % 3];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(format!("f.{ext}"));
    std::fs::write(&path, file).unwrap();
    if let Ok(list) = archive::list_members(&path) {
        let _ = archive::fingerprint_of(&list);
        let names: Vec<String> = list.into_iter().map(|m| m.name).take(50).collect();
        let _ = archive::read_members(&path, &names);
    }
});
