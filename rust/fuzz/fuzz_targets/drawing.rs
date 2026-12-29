//! An STL file drawn for its archive's thumbnail.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = stl_core::render::picture_of("m.stl", data.to_vec(), 64);
});
