//! A model's web page ("Import from a web page"), read as each site adapter would.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let html = String::from_utf8_lossy(data);
    for url in ["https://cults3d.com/en/x", "https://www.cgtrader.com/x", "https://www.gambody.com/x", "https://example.org/x"] {
        let _ = stl_core::webpage::read(url, &html);
    }
});
